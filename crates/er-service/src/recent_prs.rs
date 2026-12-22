// ADR 0121
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use er_core::diff::DiffFileHeader;
use er_core::tab_identity::{DiffMode, ResolvedTab};
use er_core::tabs_record::TabDescriptor;

use crate::actor::{reload_input, WorkspaceDeps};
use crate::app_records::pr_cache::PrCacheMap;
use crate::app_records::projects::normalize_remote_slug;
use crate::app_registry::AppRegistry;
use crate::content::{DiffMeta, TabContent};
use crate::diff_reuse::{DiffFetch, KeptDiff};
use crate::effect::{first_load, LoadInput};
use crate::handle::WorkspaceError;
use crate::tab_key::TabKey;

pub(crate) const RECENT_PR_LIMIT: usize = 6;
pub(crate) const RECENT_PR_BYTES: usize = 64 * 1024 * 1024;
pub(crate) const RECENT_PR_TTL: Duration = Duration::from_secs(90);

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RecentPrKey {
    root: String,
    remote: Option<String>,
    number: u64,
}

impl RecentPrKey {
    pub(crate) fn of(tab: &ResolvedTab) -> Option<Self> {
        let number = tab.pr_number?;
        let remote = tab
            .remote_repo
            .as_deref()
            .filter(|_| tab.identity().is_remote())
            .map(normalize_remote_slug);
        let root = if remote.is_some() {
            String::new()
        } else {
            tab.repo_root.clone()
        };
        Some(Self {
            root,
            remote,
            number,
        })
    }
}

pub(crate) struct RecentPr {
    pub content: Arc<TabContent>,
    pub built: Option<String>,
    pub at: Instant,
}

#[derive(Default)]
struct Filing {
    head: Option<String>,
    pending: Option<(Option<String>, Arc<DiffMeta>)>,
}

impl Filing {
    fn settle(&mut self, content: &TabContent) {
        let landed = self
            .pending
            .as_ref()
            .is_some_and(|(_, meta)| !Arc::ptr_eq(meta, &content.diff.meta));
        if landed {
            if let Some((head, _)) = self.pending.take() {
                self.head = head;
            }
        }
    }
}

struct Held {
    key: RecentPrKey,
    pr: RecentPr,
    bytes: usize,
}

pub(crate) struct RecentPrs {
    held: Mutex<VecDeque<Held>>,
    opened: Mutex<HashMap<TabKey, Filing>>,
    list: Mutex<Option<PrCacheMap>>,
    budget: usize,
}

impl Default for RecentPrs {
    fn default() -> Self {
        Self::with_budget(RECENT_PR_BYTES)
    }
}

impl RecentPrs {
    pub(crate) fn with_budget(budget: usize) -> Self {
        Self {
            held: Mutex::default(),
            opened: Mutex::default(),
            list: Mutex::default(),
            budget,
        }
    }

    pub(crate) fn opened(&self, tab: TabKey, head: Option<String>) {
        lock(&self.opened).insert(
            tab,
            Filing {
                head,
                pending: None,
            },
        );
    }

    pub(crate) fn refile(&self, tab: TabKey, head: Option<String>, content: &TabContent) {
        let mut opened = lock(&self.opened);
        let filing = opened.entry(tab).or_default();
        filing.settle(content);
        filing
            .pending
            .get_or_insert_with(|| (head, Arc::clone(&content.diff.meta)));
    }

    pub(crate) fn remember(&self, tab: TabKey, content: Option<Arc<TabContent>>) {
        let filing = lock(&self.opened).remove(&tab);
        let Some(content) = content else {
            return;
        };
        let opened = filing.and_then(|mut filing| {
            filing.settle(&content);
            filing.head
        });
        let Some(key) = RecentPrKey::of(&content.tab) else {
            return;
        };
        let built = opened.or_else(|| content.pr.head_oid.clone());
        let bytes = held_bytes(&content);
        let mut held = lock(&self.held);
        held.retain(|entry| entry.key != key);
        if bytes > self.budget / 2 {
            return;
        }
        held.push_front(Held {
            key,
            pr: RecentPr {
                content,
                built,
                at: Instant::now(),
            },
            bytes,
        });
        while held.len() > RECENT_PR_LIMIT
            || held.iter().map(|entry| entry.bytes).sum::<usize>() > self.budget
        {
            held.pop_back();
        }
    }

    pub(crate) fn take(&self, key: &RecentPrKey) -> Option<RecentPr> {
        let mut held = lock(&self.held);
        let idx = held.iter().position(|entry| &entry.key == key)?;
        held.remove(idx).map(|entry| entry.pr)
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        lock(&self.held).len()
    }

    #[cfg(test)]
    pub(crate) fn age(&self, by: Duration) {
        for entry in lock(&self.held).iter_mut() {
            entry.pr.at = entry.pr.at.checked_sub(by).unwrap_or(entry.pr.at);
        }
    }

    pub(crate) fn read_list(&self, list: PrCacheMap) {
        *lock(&self.list) = Some(list);
    }

    pub(crate) fn listed(&self, slug: &str, number: u64) -> Option<Listed> {
        let list = lock(&self.list).clone()?;
        let cache = list.lock().ok()?;
        let want = normalize_remote_slug(slug);
        cache
            .iter()
            .filter(|(remote, _)| normalize_remote_slug(remote) == want)
            .flat_map(|(_, prs)| prs.iter())
            .find(|pr| pr.number == number)
            .map(|pr| Listed {
                head_oid: Some(pr.head_oid.clone()).filter(|oid| !oid.is_empty()),
                state: Some(pr.state.clone()).filter(|state| !state.is_empty()),
            })
    }
}

pub(crate) fn held_bytes(content: &TabContent) -> usize {
    let parsed: usize = content
        .diff
        .files
        .iter()
        .map(|file| file.held_bytes())
        .sum();
    let headers = content.diff.meta.headers.len() * std::mem::size_of::<DiffFileHeader>();
    content.diff.meta.raw.len() + headers + parsed
}

pub(crate) fn opening_load(
    deps: &WorkspaceDeps,
    key: TabKey,
    tab: &TabDescriptor,
    mode: Option<DiffMode>,
) -> Result<LoadInput, WorkspaceError> {
    let mut input = first_load(deps, tab, mode)?;
    let Some(registry) = deps.app_registry() else {
        return Ok(input);
    };
    let recent = registry.recent_prs();
    let slug = slug_of(tab, &input.tab);
    let listed = match (slug.as_deref(), input.tab.pr_number) {
        (Some(slug), Some(number)) => recent.listed(slug, number).and_then(|l| l.head_oid),
        _ => None,
    };
    recent.opened(key, listed.clone());
    if mode.is_some() {
        return Ok(input);
    }
    let back = RecentPrKey::of(&input.tab).and_then(|held| recent.take(&held));
    if let Some(back) = back {
        let at = Returning {
            resolved: &input.tab,
            descriptor: tab,
            slug: slug.as_deref(),
            listed: listed.as_deref(),
        };
        if at.holds(deps, &back) {
            recent.opened(key, back.built.clone());
            return Ok(returning_input(&back.content));
        }
    }
    input.warmed = warmed(registry, &input.tab, listed.as_deref());
    Ok(input)
}

pub(crate) fn refiling(deps: &WorkspaceDeps, key: TabKey, content: &TabContent) {
    let Some(registry) = deps.app_registry() else {
        return;
    };
    let view = registry.tabs_view();
    let Some(entry) = view.tabs.iter().find(|entry| entry.key == key) else {
        return;
    };
    let listed = match (
        slug_of(&entry.descriptor, &content.tab),
        content.tab.pr_number,
    ) {
        (Some(slug), Some(number)) => registry
            .recent_prs()
            .listed(&slug, number)
            .and_then(|l| l.head_oid),
        _ => None,
    };
    registry.recent_prs().refile(key, listed, content);
}

struct Returning<'a> {
    resolved: &'a ResolvedTab,
    descriptor: &'a TabDescriptor,
    slug: Option<&'a str>,
    listed: Option<&'a str>,
}

impl Returning<'_> {
    fn holds(&self, deps: &WorkspaceDeps, back: &RecentPr) -> bool {
        let (held, now) = (&back.content.tab, self.resolved);
        let base = self
            .descriptor
            .base_ref
            .as_deref()
            .filter(|base| !base.is_empty());
        let same = held.mode == now.mode
            && held.repo_root == now.repo_root
            && held.remote_repo == now.remote_repo
            && held.pr_number == now.pr_number
            && held.local_branch_view == now.local_branch_view
            && base.is_none_or(|base| base == held.base_branch);
        if !same {
            return false;
        }
        let built = back.built.as_deref();
        match self.listed {
            Some(head) if built != Some(head) => false,
            _ if back.at.elapsed() < RECENT_PR_TTL => true,
            _ => built.is_some() && self.checked_head(deps).as_deref() == built,
        }
    }

    fn checked_head(&self, deps: &WorkspaceDeps) -> Option<String> {
        let (owner, repo) = self.slug?.split_once('/')?;
        let number = self.resolved.pr_number?;
        deps.ports()
            .github
            .pr_head_oid_remote(owner, repo, number)
            .ok()
    }
}

fn returning_input(content: &TabContent) -> LoadInput {
    let mut input = reload_input(content, content.tab.mode);
    input.kept = Some(KeptDiff {
        fetch: DiffFetch::of(&content.tab),
        diff: Arc::clone(&content.diff),
    });
    input
}

fn slug_of(descriptor: &TabDescriptor, tab: &ResolvedTab) -> Option<String> {
    match (&descriptor.pr_owner, &descriptor.pr_repo) {
        (Some(owner), Some(repo)) if !owner.is_empty() && !repo.is_empty() => {
            Some(format!("{owner}/{repo}"))
        }
        _ => tab.remote_repo.clone().filter(|slug| slug.contains('/')),
    }
}

fn warmed(
    registry: &AppRegistry,
    tab: &ResolvedTab,
    listed: Option<&str>,
) -> Option<(String, Option<String>)> {
    let head = listed?;
    let number = tab.pr_number?;
    if tab.mode != DiffMode::PrDiff {
        return None;
    }
    if tab.identity().is_remote() {
        let (owner, repo) = tab.remote_repo.as_deref()?.split_once('/')?;
        let entry = registry.remote_pr_open_entry(owner, repo, number)?;
        return (entry.head_oid.as_deref() == Some(head))
            .then_some((entry.raw_diff, entry.head_oid));
    }
    registry
        .warmed_local_diff(&tab.repo_root, number, head)
        .map(|raw| (raw, None))
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Listed {
    pub head_oid: Option<String>,
    pub state: Option<String>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    match mutex.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}
