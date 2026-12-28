// ADR 0121
use std::sync::Arc;

use er_core::tab_identity::{DiffMode, ResolvedTab};
use er_core::tabs_record::TabDescriptor;

use super::{RecentPr, RecentPrKey, RECENT_PR_TTL};
use crate::app_registry::AppRegistry;
use crate::content::TabContent;
use crate::deps::WorkspaceDeps;
use crate::diff_reuse::{DiffFetch, KeptDiff};
use crate::effect::{first_load, reload_input, LoadInput};
use crate::error::WorkspaceError;
use crate::tab_key::TabKey;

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
