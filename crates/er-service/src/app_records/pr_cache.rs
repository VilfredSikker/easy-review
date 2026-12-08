use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use crate::app_records::app_owner::ChangeHook;
use crate::app_records::projects;
use crate::app_records::sidebar::{GithubStatusRecord, PrInfo};
use anyhow::Result;
use er_store::{Artifact, Loaded};

pub type PrCacheMap = Arc<Mutex<HashMap<String, Vec<PrInfo>>>>;
pub type PrCacheFetchedAtMap = Arc<Mutex<HashMap<String, u64>>>;

/// If every configured remote was fetched within this window, skip the startup
/// full multi-remote sweep (the active project's remote is still refreshed first).
const PR_CACHE_STARTUP_MAX_AGE_MS: u64 = 10 * 60 * 1000;

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
struct PersistedPrCacheFile {
    entries: Vec<PersistedPrCacheEntry>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
struct PersistedPrCacheEntry {
    remote: String,
    fetched_at_epoch_ms: u64,
    prs: Vec<PrInfo>,
}

impl Artifact for PersistedPrCacheFile {
    const KIND: &'static str = "pr-cache";
    const VERSION: u32 = 1;
    const FILE: &'static str = "pr-cache.json";
    type Slot = ();
}

pub(crate) fn register(registry: &mut er_store::Registry) -> Result<(), er_store::StoreError> {
    registry.register::<PersistedPrCacheFile>()
}

pub type PersistedPrCache = (HashMap<String, Vec<PrInfo>>, HashMap<String, u64>);

pub fn load_persisted_pr_cache() -> Result<Option<PersistedPrCache>> {
    let key = er_store::layout::app_key::<PersistedPrCacheFile>()?;
    let parsed = match er_store::layout::store().read(&key)? {
        Loaded::Found(stored) => stored.value,
        Loaded::Absent | Loaded::Unreadable(_) => return Ok(None),
    };
    let mut pr_map: HashMap<String, Vec<PrInfo>> = HashMap::new();
    let mut fetched_map: HashMap<String, u64> = HashMap::new();
    for entry in parsed.entries {
        pr_map.insert(entry.remote.clone(), entry.prs);
        fetched_map.insert(entry.remote, entry.fetched_at_epoch_ms);
    }
    Ok(Some((pr_map, fetched_map)))
}

pub fn save_persisted_pr_cache(cache: &PrCacheMap, fetched_at: &PrCacheFetchedAtMap) {
    let Ok(key) = er_store::layout::app_key::<PersistedPrCacheFile>() else {
        return;
    };
    let cache_map = cache.lock().ok().map(|g| g.clone()).unwrap_or_default();
    let fetched_map = fetched_at
        .lock()
        .ok()
        .map(|g| g.clone())
        .unwrap_or_default();
    let entries: Vec<PersistedPrCacheEntry> = cache_map
        .into_iter()
        .map(|(remote, prs)| PersistedPrCacheEntry {
            fetched_at_epoch_ms: fetched_map.get(&remote).copied().unwrap_or(0),
            remote,
            prs,
        })
        .collect();
    let payload = PersistedPrCacheFile { entries };
    if let Err(e) = er_store::layout::store().write(&key, &payload) {
        log::error!("[pr-cache] failed to persist PR cache: {e}");
    }
}

/// Merge fresh fetch results into the existing cache.
///
/// Successful remotes replace their old entries; failed remotes keep stale data.
/// This is a pure function — no I/O, no locks — making it straightforward to test.
pub(crate) fn merge_pr_results(
    existing: &mut HashMap<String, Vec<PrInfo>>,
    results: Vec<(String, Option<Vec<PrInfo>>)>,
) {
    for (remote, prs) in results {
        if let Some(prs) = prs {
            existing.insert(remote, prs);
        }
        // On failure: leave the existing entry untouched (stale is better than gone)
    }
}

/// Patch a single PR's `head_oid` in place. Used by the 30s per-PR head probe
/// (`main.rs`, through the app owner) so the stale pill can light without
/// waiting for the 10-min `pr_cache` sweep. Returns `true` iff the oid
/// actually changed (caller bumps the desktop revision only then, to avoid
/// churning polls on every tick).
///
/// Does NOT persist to disk — the next full `refresh_pr_cache` sweep persists.
/// Keeps the probe off the disk-write path so a 30s cadence is cheap.
pub(crate) fn patch_pr_head_oid(
    cache: &PrCacheMap,
    remote: &str,
    pr_number: u64,
    head_oid: &str,
) -> bool {
    let Some(mut guard) = cache.lock().ok() else {
        return false;
    };
    let Some(prs) = guard.get_mut(remote) else {
        return false;
    };
    let Some(pr) = prs.iter_mut().find(|p| p.number == pr_number) else {
        return false;
    };
    if pr.head_oid == head_oid {
        return false;
    }
    pr.head_oid = head_oid.to_string();
    true
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ListedFacts {
    slug: String,
    number: u64,
    state: String,
    is_draft: bool,
    review_decision: Option<String>,
    my_review: Option<(String, String)>,
}

impl ListedFacts {
    pub(crate) fn of(status: &GithubStatusRecord, me: Option<&str>) -> Self {
        let my_review = me.and_then(|login| {
            status
                .reviewers
                .iter()
                .find(|r| !r.is_team && r.reviewer.eq_ignore_ascii_case(login))
                .and_then(|r| r.state.clone())
                .map(|state| (login.to_string(), state))
        });
        Self {
            slug: projects::normalize_remote_slug(&format!("{}/{}", status.owner, status.repo)),
            number: status.number,
            state: status.state.clone(),
            is_draft: status.is_draft,
            review_decision: status.review_decision.clone(),
            my_review,
        }
    }
}

// ADR 0126
pub(crate) fn patch_listed_facts(
    cache: &PrCacheMap,
    fetched_at: &PrCacheFetchedAtMap,
    facts: &ListedFacts,
    began_ms: u64,
) -> bool {
    let listed_at = fetched_at.lock().map(|g| g.clone()).unwrap_or_default();
    let changed = {
        let Ok(mut cache) = cache.lock() else {
            return false;
        };
        let rows = cache
            .iter_mut()
            .filter(|(remote, _)| projects::normalize_remote_slug(remote) == facts.slug)
            .filter(|(remote, _)| listed_at.get(*remote).is_none_or(|at| *at <= began_ms))
            .flat_map(|(_, prs)| prs.iter_mut())
            .filter(|pr| pr.number == facts.number);
        let mut changed = false;
        for pr in rows {
            changed |= patch_row(pr, facts);
        }
        changed
    };
    if changed {
        save_persisted_pr_cache(cache, fetched_at);
    }
    changed
}

fn patch_row(pr: &mut PrInfo, facts: &ListedFacts) -> bool {
    let row = |pr: &PrInfo| {
        (
            pr.state.clone(),
            pr.is_draft,
            pr.review_decision.clone(),
            pr.merged_at.clone(),
            pr.latest_reviewer_states.clone(),
            pr.approved_by_me,
        )
    };
    let before = row(pr);
    if !facts.state.is_empty() {
        pr.state.clone_from(&facts.state);
    }
    if pr.state == "MERGED" && pr.merged_at.is_none() {
        pr.merged_at = Some(er_core::clock::now_rfc3339());
    }
    pr.is_draft = facts.is_draft;
    pr.review_decision.clone_from(&facts.review_decision);
    if let Some((login, state)) = &facts.my_review {
        let states = &mut pr.latest_reviewer_states;
        match states.iter().position(|(reviewer, _)| reviewer == login) {
            Some(at) => states[at].1.clone_from(state),
            None => states.push((login.clone(), state.clone())),
        }
        pr.approved_by_me = state == "APPROVED";
    }
    before != row(pr)
}

pub(crate) fn cache_pr(
    cache: &PrCacheMap,
    fetched_at: &PrCacheFetchedAtMap,
    remote: &str,
    pr: PrInfo,
) {
    if let Ok(mut cache) = cache.lock() {
        let entry = cache.entry(remote.to_string()).or_default();
        match entry.iter().position(|cached| cached.number == pr.number) {
            Some(idx) => entry[idx] = pr,
            None => entry.push(pr),
        }
    }
    if let Ok(mut fetched) = fetched_at.lock() {
        fetched.insert(remote.to_string(), er_core::clock::now_epoch_ms());
    }
    save_persisted_pr_cache(cache, fetched_at);
}

pub(crate) fn forget_remote(cache: &PrCacheMap, fetched_at: &PrCacheFetchedAtMap, remote: &str) {
    let target = projects::normalize_remote_slug(remote);
    if let Ok(mut cache) = cache.lock() {
        cache.retain(|r, _| projects::normalize_remote_slug(r) != target);
    }
    if let Ok(mut fetched_at) = fetched_at.lock() {
        fetched_at.retain(|r, _| projects::normalize_remote_slug(r) != target);
    }
    save_persisted_pr_cache(cache, fetched_at);
}

pub fn startup_full_refresh_due(fetched_at: &PrCacheFetchedAtMap) -> bool {
    let file = projects::load();
    let remotes = refreshable_remotes(&file);
    if remotes.is_empty() {
        return false;
    }
    let now = er_core::clock::now_epoch_ms();
    let guard = fetched_at.lock().ok();
    remotes
        .iter()
        .any(|remote| match guard.as_ref().and_then(|g| g.get(remote)) {
            None => true,
            Some(ts) => now.saturating_sub(*ts) > PR_CACHE_STARTUP_MAX_AGE_MS,
        })
}

pub fn active_project_remote() -> Option<String> {
    let file = projects::load();
    let active_id = file.active_id.as_ref()?;
    file.projects
        .iter()
        .find(|p| &p.id == active_id)
        .and_then(|p| p.remote.clone())
        .filter(|s| !s.is_empty())
}

/// Refresh a single remote and merge into the cache. Used at startup so the
/// active project's PR list is hot before the full multi-remote sweep runs.
pub(crate) fn refresh_pr_cache_for_remote(
    github: Arc<dyn er_github::GitHub>,
    remote: &str,
    cache: &PrCacheMap,
    fetched_at: &PrCacheFetchedAtMap,
    on_change: &ChangeHook,
) -> Result<(), String> {
    let t = std::time::Instant::now();
    let result = fetch_prs_for_remote(github, remote, cache);
    let ms = t.elapsed().as_millis();
    let (prs, outcome) = match result {
        Ok(prs) => {
            on_change(
                "pr_list_fetch",
                &[
                    ("count", prs.len().to_string()),
                    ("remote", remote.to_string()),
                    ("ms", ms.to_string()),
                ],
            );
            (Some(prs), Ok(()))
        }
        Err(error) => {
            log::warn!("pr_list fetch failed for {remote} after {ms}ms: {error}");
            (None, Err(error))
        }
    };
    if let Ok(mut guard) = cache.lock() {
        merge_pr_results(&mut guard, vec![(remote.to_string(), prs)]);
    }
    if outcome.is_ok() {
        if let Ok(mut fetched_guard) = fetched_at.lock() {
            fetched_guard.insert(remote.to_string(), er_core::clock::now_epoch_ms());
        }
    }
    save_persisted_pr_cache(cache, fetched_at);
    outcome
}

fn refreshable_remotes(file: &projects::ProjectsFile) -> Vec<String> {
    file.projects
        .iter()
        .filter(|p| !p.root_path.is_empty())
        .filter_map(|p| p.remote.clone())
        .collect()
}

/// Refresh PRs for every project with a remote, two remotes at a time.
/// Preserves stale cache entries for remotes that fail.
pub(crate) fn refresh_pr_cache(
    github: Arc<dyn er_github::GitHub>,
    cache: &PrCacheMap,
    fetched_at: &PrCacheFetchedAtMap,
    on_change: &ChangeHook,
) -> Vec<(String, String)> {
    let file = projects::load();
    let remotes = refreshable_remotes(&file);

    if remotes.is_empty() {
        return Vec::new();
    }

    let t = std::time::Instant::now();

    let next = std::sync::atomic::AtomicUsize::new(0);
    let mut fetched: Vec<RemoteFetch> = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..PR_LIST_CONCURRENCY.min(remotes.len()))
            .map(|_| {
                let github = Arc::clone(&github);
                let (next, remotes) = (&next, &remotes);
                scope.spawn(move || {
                    let mut done = Vec::new();
                    loop {
                        let index = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        let Some(remote) = remotes.get(index) else {
                            break done;
                        };
                        let rt = std::time::Instant::now();
                        let result = fetch_prs_for_remote(Arc::clone(&github), remote, cache);
                        done.push((index, remote.clone(), result, rt.elapsed().as_millis()));
                    }
                })
            })
            .collect();
        workers
            .into_iter()
            .filter_map(|worker| worker.join().ok())
            .flatten()
            .collect()
    });
    fetched.sort_by_key(|(index, ..)| *index);

    let mut results: Vec<(String, Option<Vec<PrInfo>>)> = Vec::new();
    let mut refreshed_remotes: Vec<String> = Vec::new();
    let mut failed_remotes: Vec<(String, String)> = Vec::new();
    for (_, remote, result, ms) in fetched {
        let prs = match result {
            Ok(prs) => {
                on_change(
                    "pr_list_fetch",
                    &[
                        ("count", prs.len().to_string()),
                        ("remote", remote.clone()),
                        ("ms", ms.to_string()),
                    ],
                );
                refreshed_remotes.push(remote.clone());
                Some(prs)
            }
            Err(error) => {
                log::warn!("pr_list fetch failed for {remote} after {ms}ms: {error}");
                failed_remotes.push((remote.clone(), error));
                None
            }
        };
        results.push((remote, prs));
    }

    if let Ok(mut guard) = cache.lock() {
        merge_pr_results(&mut guard, results);
    }
    if let Ok(mut fetched_guard) = fetched_at.lock() {
        let ts = er_core::clock::now_epoch_ms();
        for remote in refreshed_remotes {
            fetched_guard.insert(remote, ts);
        }
    }
    save_persisted_pr_cache(cache, fetched_at);
    on_change(
        "pr_list_refresh_done",
        &[
            ("remotes", remotes.len().to_string()),
            ("ms", t.elapsed().as_millis().to_string()),
        ],
    );
    failed_remotes
}

const PR_LIST_CONCURRENCY: usize = 2;

type RemoteFetch = (usize, String, Result<Vec<PrInfo>, String>, u128);

/// Every open PR is fetched, however old. A stack's lower layers are often
/// the oldest open PRs, and a single `--state all` window of the newest PRs
/// dropped them from My PRs.
const OPEN_PR_LIMIT: usize = 200;
/// Closed/merged PRs only feed Recently merged and the inbox transitions, so
/// the newest few are enough.
const CLOSED_PR_LIMIT: usize = 50;
/// Upper bound on how stale the closed list may get when no open PR has left
/// the open list (a PR closed elsewhere that was never cached as open).
const CLOSED_PR_MAX_AGE_MS: u64 = 15 * 60 * 1000;

/// When each remote's closed list was last fetched. In memory only: after a
/// restart the first refresh fetches it again.
static CLOSED_FETCHED_AT: std::sync::LazyLock<Mutex<HashMap<String, u64>>> =
    std::sync::LazyLock::new(|| Mutex::new(HashMap::new()));

/// Refresh one remote's PR list. The open list is fetched every time; the
/// closed list only when it can have changed, so a routine refresh costs one
/// `gh` call. When the closed call is skipped or fails, the cached closed
/// entries are kept, so only a failed open call fails the refresh.
pub fn fetch_prs_for_remote(
    github: Arc<dyn er_github::GitHub>,
    remote: &str,
    cache: &PrCacheMap,
) -> Result<Vec<PrInfo>, String> {
    let previous: Vec<PrInfo> = cache
        .lock()
        .ok()
        .and_then(|g| g.get(remote).cloned())
        .unwrap_or_default();
    let open = run_pr_list(
        &*github,
        remote,
        er_github::PrListState::Open,
        OPEN_PR_LIMIT,
    )?;

    let last_closed = CLOSED_FETCHED_AT
        .lock()
        .ok()
        .and_then(|g| g.get(remote).copied());
    let now = er_core::clock::now_epoch_ms();
    let fetched_closed = if closed_fetch_needed(&previous, &open, last_closed, now) {
        run_pr_list(
            &*github,
            remote,
            er_github::PrListState::Closed,
            CLOSED_PR_LIMIT,
        )
        .ok()
    } else {
        None
    };
    let closed = match fetched_closed {
        Some(closed) => {
            if let Ok(mut g) = CLOSED_FETCHED_AT.lock() {
                g.insert(remote.to_string(), now);
            }
            closed
        }
        None => cached_closed(previous, &open),
    };
    Ok(merge_open_and_closed(open, closed))
}

/// Whether the closed list must be re-fetched: never fetched, older than
/// [`CLOSED_PR_MAX_AGE_MS`], or a PR cached as open has left the open list —
/// it was merged or closed, and Recently merged and the inbox transition need
/// its new state now rather than at the next timed fetch.
fn closed_fetch_needed(
    previous: &[PrInfo],
    open: &[PrInfo],
    last_closed_ms: Option<u64>,
    now_ms: u64,
) -> bool {
    let Some(last) = last_closed_ms else {
        return true;
    };
    if now_ms.saturating_sub(last) >= CLOSED_PR_MAX_AGE_MS {
        return true;
    }
    previous
        .iter()
        .filter(|p| p.state == "OPEN")
        .any(|p| !open.iter().any(|o| o.number == p.number))
}

fn cached_closed(previous: Vec<PrInfo>, open: &[PrInfo]) -> Vec<PrInfo> {
    previous
        .into_iter()
        .filter(|p| p.state != "OPEN" && !open.iter().any(|o| o.number == p.number))
        .collect()
}

/// Union of the open and closed lists, one entry per PR number. A PR that
/// changed state between the two calls shows up in both; keep the entry
/// GitHub touched last.
fn merge_open_and_closed(open: Vec<PrInfo>, closed: Vec<PrInfo>) -> Vec<PrInfo> {
    let mut out: Vec<PrInfo> = Vec::with_capacity(open.len() + closed.len());
    for pr in open.into_iter().chain(closed) {
        match out.iter_mut().find(|p| p.number == pr.number) {
            Some(existing) if pr.updated_at > existing.updated_at => *existing = pr,
            Some(_) => {}
            None => out.push(pr),
        }
    }
    out
}

fn run_pr_list(
    github: &dyn er_github::GitHub,
    remote: &str,
    state: er_github::PrListState,
    limit: usize,
) -> Result<Vec<PrInfo>, String> {
    let (owner, repo) = split_remote(remote)?;
    let prs = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        github.pr_list_summaries(owner, repo, state, limit)
    }))
    .map_err(|_| "gh pr list panicked".to_string())?
    .map_err(|error| error.to_string())?;
    Ok(prs.into_iter().map(pr_info).collect())
}

fn split_remote(remote: &str) -> Result<(&str, &str), String> {
    remote
        .split_once('/')
        .filter(|(owner, repo)| !owner.is_empty() && !repo.is_empty())
        .ok_or_else(|| format!("{remote} is not an owner/repo remote"))
}

fn pr_info(pr: er_github::PrSummary) -> PrInfo {
    PrInfo {
        number: pr.number,
        title: pr.title,
        head_ref: pr.head_ref,
        state: pr.state,
        is_draft: pr.is_draft,
        author: pr.author,
        assignees: pr.assignees,
        reviewers: pr.requested_reviewers,
        checks_state: None,
        review_decision: pr.review_decision,
        merged_at: pr.merged_at,
        approved_by_me: false,
        base_ref: pr.base_ref,
        head_oid: pr.head_oid,
        updated_at: pr.updated_at,
        latest_reviewer_states: pr.latest_reviews,
    }
}

pub(crate) fn fetch_single_pr_for_remote(
    github: &dyn er_github::GitHub,
    remote: &str,
    pr_number: u64,
) -> Result<PrInfo, String> {
    let (owner, repo) = split_remote(remote)?;
    github
        .pr_summary(owner, repo, pr_number)
        .map(pr_info)
        .map_err(|e| format!("Failed to fetch PR #{pr_number} for {remote}: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn summary() -> er_github::PrSummary {
        er_github::PrSummary {
            number: 7,
            title: "Tidy up".into(),
            head_ref: "feat/x".into(),
            base_ref: "main".into(),
            head_oid: "abc123".into(),
            updated_at: "2026-01-02T03:04:05Z".into(),
            state: "OPEN".into(),
            is_draft: false,
            author: "alice".into(),
            assignees: vec!["bob".into()],
            requested_reviewers: vec!["carol".into()],
            review_decision: Some("APPROVED".into()),
            merged_at: None,
            latest_reviews: vec![("dan".into(), "APPROVED".into())],
        }
    }

    #[test]
    fn fetch_single_pr_for_remote_maps_the_summary() {
        let github = er_github::FakeGitHub::default().with_pr_summary(Ok(summary()));

        let pr = fetch_single_pr_for_remote(&github, "o/r", 7).unwrap();

        assert_eq!(pr.number, 7);
        assert_eq!(pr.title, "Tidy up");
        assert_eq!(pr.head_ref, "feat/x");
        assert_eq!(pr.base_ref, "main");
        assert_eq!(pr.head_oid, "abc123");
        assert_eq!(pr.author, "alice");
        assert_eq!(pr.assignees, vec!["bob".to_string()]);
        assert_eq!(pr.reviewers, vec!["carol".to_string()]);
        assert_eq!(pr.review_decision.as_deref(), Some("APPROVED"));
        assert_eq!(
            pr.latest_reviewer_states,
            vec![("dan".to_string(), "APPROVED".to_string())]
        );
        assert_eq!(
            github.calls(),
            vec![r#"pr_summary(owner="o", repo="r", number=7)"#.to_string()]
        );
    }

    #[test]
    fn fetch_single_pr_for_remote_prefixes_a_gh_error() {
        let github =
            er_github::FakeGitHub::default().with_pr_summary(Err(er_github::GhError::NotFound {
                message: "nope".into(),
            }));

        let error = fetch_single_pr_for_remote(&github, "o/r", 7).unwrap_err();

        assert_eq!(error, "Failed to fetch PR #7 for o/r: nope");
    }

    #[test]
    fn a_remote_that_is_not_owner_repo_is_refused_without_a_call() {
        let github = er_github::FakeGitHub::default();

        assert!(fetch_single_pr_for_remote(&github, "nope", 7).is_err());
        assert!(github.calls().is_empty());
    }

    fn make_pr(number: u64, head_ref: &str) -> PrInfo {
        PrInfo {
            number,
            title: format!("PR #{}", number),
            head_ref: head_ref.to_string(),
            state: "OPEN".to_string(),
            is_draft: false,
            author: "alice".to_string(),
            assignees: vec![],
            reviewers: vec![],
            checks_state: None,
            review_decision: None,
            merged_at: None,
            approved_by_me: false,
            base_ref: "main".to_string(),
            head_oid: String::new(),
            updated_at: String::new(),
            latest_reviewer_states: vec![],
        }
    }

    fn with_state(mut pr: PrInfo, state: &str, updated_at: &str) -> PrInfo {
        pr.state = state.to_string();
        pr.updated_at = updated_at.to_string();
        pr
    }

    #[test]
    fn run_pr_list_asks_for_the_summary_window() {
        let github =
            Arc::new(er_github::FakeGitHub::default().with_pr_list_summaries(Ok(vec![summary()])));

        let prs = run_pr_list(&*github, "o/r", er_github::PrListState::Open, 30)
            .expect("a scripted list");

        assert_eq!(prs.len(), 1);
        assert_eq!(prs[0].number, 7);
        assert_eq!(
            github.calls(),
            vec![r#"pr_list_summaries(owner="o", repo="r", state=Open, limit=30)"#.to_string()]
        );
    }

    #[test]
    fn run_pr_list_passes_the_handles_error_through() {
        let github = Arc::new(er_github::FakeGitHub::default().with_pr_list_summaries(Err(
            er_github::GhError::RateLimited {
                reset_epoch_secs: None,
                kind: er_github::RateKind::Exhausted,
                message: String::new(),
            },
        )));

        assert_eq!(
            run_pr_list(&*github, "o/r", er_github::PrListState::Closed, 10).err(),
            Some("GitHub rate limit reached, try again later.".to_string())
        );
    }

    #[test]
    fn merge_keeps_old_open_prs_next_to_recent_closed_ones() {
        let open = vec![make_pr(1506, "stack-bottom"), make_pr(1512, "stack-top")];
        let closed = vec![
            with_state(make_pr(1609, "merged"), "MERGED", "2026-09-30T08:00:00Z"),
            with_state(make_pr(1600, "closed"), "CLOSED", "2026-09-29T08:00:00Z"),
        ];
        let merged = merge_open_and_closed(open, closed);
        let numbers: Vec<u64> = merged.iter().map(|p| p.number).collect();
        assert_eq!(numbers, vec![1506, 1512, 1609, 1600]);
    }

    #[test]
    fn merge_dedupes_a_pr_that_changed_state_between_calls() {
        let open = vec![with_state(make_pr(7, "f"), "OPEN", "2026-09-30T08:00:00Z")];
        let closed = vec![with_state(
            make_pr(7, "f"),
            "MERGED",
            "2026-09-30T08:00:05Z",
        )];
        let merged = merge_open_and_closed(open, closed);
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].state, "MERGED", "the later update wins");

        let open = vec![with_state(make_pr(8, "g"), "OPEN", "2026-09-30T09:00:00Z")];
        let closed = vec![with_state(
            make_pr(8, "g"),
            "CLOSED",
            "2026-09-30T08:00:00Z",
        )];
        let merged = merge_open_and_closed(open, closed);
        assert_eq!(merged.len(), 1);
        assert_eq!(
            merged[0].state, "OPEN",
            "a reopened PR keeps its newer open entry"
        );
    }

    #[test]
    fn closed_list_is_skipped_while_nothing_left_the_open_list() {
        let previous = vec![
            make_pr(1, "a"),
            with_state(make_pr(9, "m"), "MERGED", "2026-09-30T08:00:00Z"),
        ];
        let open = vec![make_pr(1, "a"), make_pr(2, "new")];
        let now = 10 * 60 * 1000;

        assert!(
            closed_fetch_needed(&previous, &open, None, now),
            "first fetch"
        );
        assert!(!closed_fetch_needed(
            &previous,
            &open,
            Some(now - 1000),
            now
        ));
        assert!(
            closed_fetch_needed(&previous, &open, Some(0), now + CLOSED_PR_MAX_AGE_MS),
            "a stale closed list is re-fetched"
        );
        assert!(closed_fetch_needed(
            &previous,
            &[make_pr(2, "new")],
            Some(now - 1000),
            now
        ));
    }

    #[test]
    fn cached_closed_keeps_closed_entries_but_not_reopened_ones() {
        let previous = vec![
            make_pr(1, "a"),
            with_state(make_pr(9, "m"), "MERGED", ""),
            with_state(make_pr(8, "c"), "CLOSED", ""),
        ];
        let open = vec![make_pr(1, "a"), make_pr(8, "c")];
        let kept: Vec<u64> = cached_closed(previous, &open)
            .iter()
            .map(|p| p.number)
            .collect();
        assert_eq!(
            kept,
            vec![9],
            "open entries come from the fresh list; #8 reopened"
        );
    }

    #[test]
    fn successful_fetch_replaces_remote_entry() {
        let mut cache = HashMap::new();
        cache.insert("org/old".to_string(), vec![make_pr(1, "feature-old")]);

        let results = vec![("org/old".to_string(), Some(vec![make_pr(2, "feature-new")]))];
        merge_pr_results(&mut cache, results);

        assert_eq!(cache["org/old"].len(), 1);
        assert_eq!(cache["org/old"][0].number, 2);
    }

    #[test]
    fn failed_fetch_preserves_stale_entry() {
        let mut cache = HashMap::new();
        cache.insert("org/repo".to_string(), vec![make_pr(10, "main")]);

        let results = vec![("org/repo".to_string(), None)];
        merge_pr_results(&mut cache, results);

        assert_eq!(cache["org/repo"].len(), 1);
        assert_eq!(cache["org/repo"][0].number, 10);
    }

    fn pr_cache_with(pr: PrInfo) -> PrCacheMap {
        Arc::new(Mutex::new(HashMap::from([(
            "org/repo".to_string(),
            vec![pr],
        )])))
    }

    #[test]
    fn patch_pr_head_oid_updates_matching_pr() {
        let mut pr = make_pr(42, "feature");
        pr.head_oid = "oldsha".to_string();
        let cache = pr_cache_with(pr);

        let changed = patch_pr_head_oid(&cache, "org/repo", 42, "newsha");

        assert!(changed, "oid differed → should report changed");
        assert_eq!(cache.lock().unwrap()["org/repo"][0].head_oid, "newsha");
    }

    #[test]
    fn patch_pr_head_oid_noop_when_oid_equal() {
        let mut pr = make_pr(42, "feature");
        pr.head_oid = "same".to_string();
        let cache = pr_cache_with(pr);

        let changed = patch_pr_head_oid(&cache, "org/repo", 42, "same");

        assert!(
            !changed,
            "oid unchanged → should report no change (no revision bump)"
        );
        assert_eq!(cache.lock().unwrap()["org/repo"][0].head_oid, "same");
    }

    #[test]
    fn patch_pr_head_oid_noop_when_remote_missing() {
        let cache: PrCacheMap = Arc::new(Mutex::new(HashMap::new()));

        let changed = patch_pr_head_oid(&cache, "org/repo", 42, "newsha");

        assert!(!changed, "remote not in cache → nothing to patch");
    }

    #[test]
    fn patch_pr_head_oid_noop_when_pr_missing() {
        let cache = pr_cache_with(make_pr(99, "other"));

        let changed = patch_pr_head_oid(&cache, "org/repo", 42, "newsha");

        assert!(!changed, "PR not in cache → nothing to patch (don't guess)");
        assert_eq!(cache.lock().unwrap()["org/repo"][0].number, 99);
        assert_eq!(cache.lock().unwrap()["org/repo"][0].head_oid, "");
    }

    #[test]
    fn new_remote_added_when_successful() {
        let mut cache = HashMap::new();

        let results = vec![("org/new".to_string(), Some(vec![make_pr(5, "branch-5")]))];
        merge_pr_results(&mut cache, results);

        assert_eq!(cache["org/new"].len(), 1);
        assert_eq!(cache["org/new"][0].number, 5);
        assert_eq!(cache["org/new"][0].head_ref, "branch-5");
    }

    #[test]
    fn partial_failure_leaves_other_remotes_intact() {
        let mut cache = HashMap::new();
        cache.insert("org/a".to_string(), vec![make_pr(1, "a")]);
        cache.insert("org/b".to_string(), vec![make_pr(2, "b")]);

        let results = vec![
            ("org/a".to_string(), Some(vec![make_pr(3, "a-new")])),
            ("org/b".to_string(), None),
        ];
        merge_pr_results(&mut cache, results);

        assert_eq!(cache["org/a"][0].number, 3, "a should be updated");
        assert_eq!(cache["org/b"][0].number, 2, "b should be preserved");
    }

    #[test]
    fn refreshable_remotes_excludes_remote_only_projects() {
        let file = projects::ProjectsFile {
            projects: vec![
                projects::ProjectRecord {
                    id: "local".to_string(),
                    name: "local".to_string(),
                    root_path: "/tmp/local".to_string(),
                    remote: Some("owner/local".to_string()),
                    dismissed_prs: Vec::new(),
                    tracked_prs: Vec::new(),
                    tracked_branches: Vec::new(),
                    dismissed_branches: Vec::new(),
                    recent_prs: Vec::new(),
                    saved_prs: Vec::new(),
                    auto_triage_max_diff_kb: 0,
                    review_ignore_globs: Vec::new(),
                    extra: Default::default(),
                },
                projects::ProjectRecord {
                    id: "remote-owner-bun".to_string(),
                    name: "owner/bun".to_string(),
                    root_path: String::new(),
                    remote: Some("owner/bun".to_string()),
                    dismissed_prs: Vec::new(),
                    tracked_prs: Vec::new(),
                    tracked_branches: Vec::new(),
                    dismissed_branches: Vec::new(),
                    recent_prs: Vec::new(),
                    saved_prs: Vec::new(),
                    auto_triage_max_diff_kb: 0,
                    review_ignore_globs: Vec::new(),
                    extra: Default::default(),
                },
            ],
            active_id: None,
        };

        assert_eq!(refreshable_remotes(&file), vec!["owner/local".to_string()]);
    }
}
