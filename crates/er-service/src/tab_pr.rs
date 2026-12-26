//! A PR tab's overview, commits and head, as its content publishes them.
//!
//! A tab fills its PR section once, from the app registry's open cache when
//! a prefetch warmed it and from GitHub otherwise, and carries it across later
//! loads; a sync (`force`) reads it again. Every read is best effort: a PR
//! GitHub cannot describe still shows its diff.

use er_core::pr_open_entry::PR_COMMIT_CACHE_LIMIT;
use er_core::tab_identity::ResolvedTab;
use er_git::CommitInfo;
use er_github::gh_stack::StackSource;
use er_github::PrOverviewData;

use crate::app_registry::CachedPr;
use crate::content::{LoadedPr, PrSection};
use crate::deps::WorkspaceDeps;
use crate::pr_stack::stack_source;

pub(crate) struct PrLoad<'a> {
    pub prev: Option<&'a PrSection>,
    pub force: bool,
    pub fetched_commits: Option<Vec<CommitInfo>>,
    pub fetched_head: Option<String>,
    pub preview_head_oid: Option<&'a str>,
    pub adopt_head_oid: Option<String>,
}

/// Where `content`'s tab reads its stack, as `RefreshStack` finds it; none
/// for a tab with nowhere to read one. Front ends pick their stack rows by it.
pub fn stack_source_of(content: &crate::TabContent) -> Option<StackSource> {
    stack_source(&content.tab, content.pr.overview.as_ref())
}

/// The overview of the PR `tab`'s branch has, through the GitHub port.
/// Blocking; none when GitHub cannot describe it.
pub(crate) fn branch_overview(
    deps: &WorkspaceDeps,
    tab: &ResolvedTab,
    number: u64,
) -> Option<PrOverviewData> {
    let github = &deps.ports().github;
    github.overview(&tab.repo_root, Some(number)).ok().flatten()
}

/// One stack lookup from `source`, through the GitHub port. Blocking.
pub(crate) fn read_stack(
    deps: &WorkspaceDeps,
    source: &StackSource,
) -> er_github::gh_stack::StackInfo {
    er_github::gh_stack::load_from_with(&*deps.ports().github, source)
}

pub(crate) fn load_pr(deps: &WorkspaceDeps, tab: &ResolvedTab, load: PrLoad<'_>) -> LoadedPr {
    let Some(number) = tab.pr_number else {
        return LoadedPr::default();
    };
    let remote = remote_parts(tab);
    // A branch PR's section holds no commits, so a PR tab reads its own.
    let prev = load
        .prev
        .filter(|prev| prev.pr_number == Some(number) && prev.branch.is_none());
    let cached = || {
        deps.app_registry()
            .and_then(|registry| registry.cached_pr(remote, &tab.repo_root, number))
            .unwrap_or_default()
    };
    let (overview, commits, cached_head) = match prev {
        Some(prev) if !load.force => (prev.overview.clone(), prev.commits.clone(), None),
        _ => {
            let CachedPr {
                overview,
                commits,
                head_oid,
            } = if load.force {
                CachedPr::default()
            } else {
                cached()
            };
            let overview = overview.or_else(|| fetch_overview(deps, tab, remote, number));
            let commits = commits.unwrap_or_else(|| fetch_commits(deps, tab, remote, number));
            (overview, commits, head_oid)
        }
    };
    // An empty fetch keeps the list the tab had, as a sync does.
    let commits = match load.fetched_commits {
        Some(fetched) if !fetched.is_empty() => fetched,
        _ => commits,
    };
    // The head this load's diff was taken at comes first. The cache's head
    // describes the cached diff, which this load did not read, so it is the
    // last resort.
    let head_oid = load
        .adopt_head_oid
        .or(load.fetched_head)
        .or_else(|| load.preview_head_oid.map(str::to_string))
        .or_else(|| prev.and_then(|prev| prev.head_oid.clone()))
        .or_else(|| local_head(deps, tab, number))
        .or(cached_head);
    LoadedPr {
        pr_number: Some(number),
        overview,
        commits,
        head_oid,
        ..LoadedPr::default()
    }
}

fn remote_parts(tab: &ResolvedTab) -> Option<(&str, &str)> {
    if !tab.identity().is_remote() {
        return None;
    }
    tab.remote_repo.as_deref()?.split_once('/')
}

fn fetch_overview(
    deps: &WorkspaceDeps,
    tab: &ResolvedTab,
    remote: Option<(&str, &str)>,
    number: u64,
) -> Option<PrOverviewData> {
    let github = &deps.ports().github;
    match remote {
        Some((owner, repo)) => github.overview_remote(owner, repo, number),
        None => github.overview(&tab.repo_root, Some(number)),
    }
    .ok()
    .flatten()
}

fn fetch_commits(
    deps: &WorkspaceDeps,
    tab: &ResolvedTab,
    remote: Option<(&str, &str)>,
    number: u64,
) -> Vec<CommitInfo> {
    let github = &deps.ports().github;
    match remote {
        Some((owner, repo)) => github.commits_remote(owner, repo, number, PR_COMMIT_CACHE_LIMIT),
        None => github.pr_commits(&tab.repo_root, number, PR_COMMIT_CACHE_LIMIT),
    }
    .unwrap_or_default()
}

fn local_head(deps: &WorkspaceDeps, tab: &ResolvedTab, number: u64) -> Option<String> {
    if tab.identity().is_remote() {
        return None;
    }
    let ref_name = format!("refs/er/pr/{number}/head");
    er_github::rev_parse_oid(&*deps.ports().git, &tab.repo_root, &ref_name)
}
