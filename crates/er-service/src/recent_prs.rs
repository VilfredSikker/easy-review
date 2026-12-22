// ADR 0121
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use er_core::diff::DiffFileHeader;
use er_core::tab_identity::ResolvedTab;

use crate::app_records::pr_cache::PrCacheMap;
use crate::app_records::projects::normalize_remote_slug;
use crate::content::{DiffMeta, TabContent};
use crate::tab_key::TabKey;

pub(crate) mod opening;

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
