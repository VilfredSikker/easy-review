use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use crate::app_records::app_owner::ChangeHook;
use crate::app_records::projects;
use crate::app_records::sidebar::PrInfo;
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

/// Refresh PRs for every project with a remote. Fetches all remotes in parallel,
/// one thread each. Preserves stale cache entries for remotes that fail.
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

    let handles: Vec<_> = remotes
        .iter()
        .map(|remote| {
            let remote = remote.clone();
            let cache = Arc::clone(cache);
            let github = Arc::clone(&github);
            std::thread::spawn(move || {
                let rt = std::time::Instant::now();
                let result = fetch_prs_for_remote(github, &remote, &cache);
                (remote, result, rt.elapsed().as_millis())
            })
        })
        .collect();

    let mut results: Vec<(String, Option<Vec<PrInfo>>)> = Vec::new();
    let mut refreshed_remotes: Vec<String> = Vec::new();
    let mut failed_remotes: Vec<(String, String)> = Vec::new();
    for handle in handles {
        if let Ok((remote, result, ms)) = handle.join() {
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
    let open = run_pr_list(&*github, remote, "open", OPEN_PR_LIMIT)?;

    let last_closed = CLOSED_FETCHED_AT
        .lock()
        .ok()
        .and_then(|g| g.get(remote).copied());
    let now = er_core::clock::now_epoch_ms();
    let fetched_closed = if closed_fetch_needed(&previous, &open, last_closed, now) {
        run_pr_list(&*github, remote, "closed", CLOSED_PR_LIMIT).ok()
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

/// Fields the cache lists. `statusCheckRollup` is intentionally excluded — it
/// forces GitHub to aggregate CI checks for every PR and is the dominant cause
/// of latency (adds ~5s per fetch). Icon colors use reviewDecision, which is
/// cheap.
const PR_LIST_FIELDS: &str = "number,title,headRefName,baseRefName,headRefOid,updatedAt,state,isDraft,author,assignees,reviewRequests,reviewDecision,mergedAt,latestReviews";

fn run_pr_list(
    github: &dyn er_github::GitHub,
    remote: &str,
    state: &str,
    limit: usize,
) -> Result<Vec<PrInfo>, String> {
    let out = gh_call(|| github.pr_list_json(remote, state, limit, PR_LIST_FIELDS))?;
    parse_pr_list(&out).ok_or_else(|| format!("gh pr list for {remote} answered unreadable JSON"))
}

/// One `gh` call's output. A call that panics answers None, as a failed
/// call does, so its remote counts as failed and the inbox hears of it.
fn gh_call(call: impl FnOnce() -> Result<Vec<u8>, er_github::GhError>) -> Result<Vec<u8>, String> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(call))
        .map_err(|_| "gh pr list panicked".to_string())?
        .map_err(|error| error.to_string())
}

fn parse_pr_list(stdout: &[u8]) -> Option<Vec<PrInfo>> {
    #[derive(serde::Deserialize)]
    struct Raw {
        number: u64,
        title: String,
        #[serde(rename = "headRefName")]
        head_ref_name: String,
        #[serde(default, rename = "baseRefName")]
        base_ref_name: String,
        #[serde(default, rename = "headRefOid")]
        head_ref_oid: String,
        #[serde(default, rename = "updatedAt")]
        updated_at: String,
        state: String,
        #[serde(rename = "isDraft")]
        is_draft: bool,
        author: RawAuthor,
        #[serde(default)]
        assignees: Vec<RawLogin>,
        #[serde(default, rename = "reviewRequests")]
        review_requests: Vec<RawReviewRequest>,
        #[serde(default, rename = "reviewDecision")]
        review_decision: Option<String>,
        #[serde(default, rename = "mergedAt")]
        merged_at: Option<String>,
        #[serde(default, rename = "latestReviews")]
        latest_reviews: Vec<RawReview>,
    }
    #[derive(serde::Deserialize)]
    struct RawAuthor {
        login: Option<String>,
    }
    #[derive(serde::Deserialize)]
    struct RawLogin {
        login: String,
    }
    #[derive(serde::Deserialize)]
    struct RawReviewRequest {
        #[serde(default)]
        login: Option<String>,
    }
    #[derive(serde::Deserialize)]
    struct RawReview {
        author: RawAuthor,
        state: String,
    }

    let raw: Vec<Raw> = serde_json::from_slice(stdout).ok()?;
    Some(
        raw.into_iter()
            .map(|r| {
                let latest_reviewer_states = r
                    .latest_reviews
                    .into_iter()
                    .filter_map(|rv| rv.author.login.map(|l| (l, rv.state)))
                    .collect();
                PrInfo {
                    number: r.number,
                    title: r.title,
                    head_ref: r.head_ref_name,
                    state: r.state,
                    is_draft: r.is_draft,
                    author: r.author.login.unwrap_or_default(),
                    assignees: r.assignees.into_iter().map(|a| a.login).collect(),
                    reviewers: r
                        .review_requests
                        .into_iter()
                        .filter_map(|rr| rr.login)
                        .collect(),
                    checks_state: None,
                    review_decision: r.review_decision,
                    merged_at: r.merged_at,
                    approved_by_me: false, // computed in build_projects()
                    base_ref: r.base_ref_name,
                    head_oid: r.head_ref_oid,
                    updated_at: r.updated_at,
                    latest_reviewer_states,
                }
            })
            .collect(),
    )
}

pub(crate) fn fetch_single_pr_for_remote(
    github: &dyn er_github::GitHub,
    remote: &str,
    pr_number: u64,
) -> Result<PrInfo, String> {
    #[derive(serde::Deserialize)]
    struct RawAuthor {
        login: Option<String>,
    }
    #[derive(serde::Deserialize)]
    struct RawLogin {
        login: String,
    }
    #[derive(serde::Deserialize)]
    struct RawReviewRequest {
        #[serde(default)]
        login: Option<String>,
    }
    #[derive(serde::Deserialize)]
    struct RawReview {
        author: RawAuthor,
        state: String,
    }
    #[derive(serde::Deserialize)]
    struct RawPr {
        number: u64,
        title: String,
        #[serde(rename = "headRefName")]
        head_ref_name: String,
        #[serde(default, rename = "baseRefName")]
        base_ref_name: String,
        #[serde(default, rename = "headRefOid")]
        head_ref_oid: String,
        #[serde(default, rename = "updatedAt")]
        updated_at: String,
        state: String,
        #[serde(rename = "isDraft")]
        is_draft: bool,
        author: RawAuthor,
        #[serde(default)]
        assignees: Vec<RawLogin>,
        #[serde(default, rename = "reviewRequests")]
        review_requests: Vec<RawReviewRequest>,
        #[serde(default, rename = "reviewDecision")]
        review_decision: Option<String>,
        #[serde(default, rename = "mergedAt")]
        merged_at: Option<String>,
        #[serde(default, rename = "latestReviews")]
        latest_reviews: Vec<RawReview>,
    }

    let out = github
        .pr_view_json(
            Some(remote),
            None,
            pr_number,
            "number,title,headRefName,baseRefName,headRefOid,updatedAt,state,isDraft,author,assignees,reviewRequests,reviewDecision,mergedAt,latestReviews",
        )
        .map_err(|e| format!("Failed to fetch PR #{pr_number} for {remote}: {e}"))?;
    let raw: RawPr = serde_json::from_slice(&out)
        .map_err(|e| format!("Failed to parse gh pr view output for {remote}#{pr_number}: {e}"))?;
    let latest_reviewer_states = raw
        .latest_reviews
        .into_iter()
        .filter_map(|rv| rv.author.login.map(|l| (l, rv.state)))
        .collect();
    Ok(PrInfo {
        number: raw.number,
        title: raw.title,
        head_ref: raw.head_ref_name,
        state: raw.state,
        is_draft: raw.is_draft,
        author: raw.author.login.unwrap_or_default(),
        assignees: raw.assignees.into_iter().map(|a| a.login).collect(),
        reviewers: raw
            .review_requests
            .into_iter()
            .filter_map(|rr| rr.login)
            .collect(),
        checks_state: None,
        review_decision: raw.review_decision,
        merged_at: raw.merged_at,
        approved_by_me: false,
        base_ref: raw.base_ref_name,
        head_oid: raw.head_ref_oid,
        updated_at: raw.updated_at,
        latest_reviewer_states,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn github_pr_json() -> &'static [u8] {
        br#"{"number":7,"title":"Tidy up","headRefName":"feat/x","baseRefName":"main","headRefOid":"abc123","updatedAt":"2026-01-02T03:04:05Z","state":"OPEN","isDraft":false,"author":{"login":"alice"},"assignees":[{"login":"bob"}],"reviewRequests":[{"login":"carol"}],"reviewDecision":"APPROVED","mergedAt":null,"latestReviews":[{"author":{"login":"dan"},"state":"APPROVED"}]}"#
    }

    #[test]
    fn fetch_single_pr_for_remote_parses_the_handle_output() {
        let github =
            er_github::FakeGitHub::default().with_pr_view_json(Ok(github_pr_json().to_vec()));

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
            vec![format!(
                "pr_view_json(repo_slug=Some({:?}), dir=None, number=7, fields={:?})",
                "o/r",
                "number,title,headRefName,baseRefName,headRefOid,updatedAt,state,isDraft,author,assignees,reviewRequests,reviewDecision,mergedAt,latestReviews"
            )]
        );
    }

    #[test]
    fn fetch_single_pr_for_remote_prefixes_a_gh_error() {
        let github =
            er_github::FakeGitHub::default().with_pr_view_json(Err(er_github::GhError::NotFound {
                message: "nope".into(),
            }));

        let error = fetch_single_pr_for_remote(&github, "o/r", 7).unwrap_err();

        assert_eq!(error, "Failed to fetch PR #7 for o/r: nope");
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
    fn run_pr_list_parses_a_scripted_list() {
        let json = br#"[{"number":1506,"title":"Stack bottom","headRefName":"a","baseRefName":"main","headRefOid":"abc","updatedAt":"2026-09-10T12:30:43Z","state":"OPEN","isDraft":false,"author":{"login":"will"},"assignees":[],"reviewRequests":[],"reviewDecision":null,"mergedAt":null,"latestReviews":[{"author":{"login":"bo"},"state":"APPROVED"}]}]"#;
        let github =
            Arc::new(er_github::FakeGitHub::default().with_pr_list_json(Ok(json.to_vec())));

        let prs = run_pr_list(&*github, "o/r", "open", 30).expect("a scripted list");

        assert_eq!(prs.len(), 1);
        assert_eq!(prs[0].number, 1506);
        assert_eq!(prs[0].author, "will");
        let call = &github.calls()[0];
        assert!(
            call.starts_with("pr_list_json(repo_slug=\"o/r\", state=\"open\", limit=30"),
            "{call}"
        );
    }

    #[test]
    fn a_gh_call_that_panics_answers_none() {
        assert_eq!(gh_call(|| Ok(b"[]".to_vec())), Ok(b"[]".to_vec()));
        assert!(gh_call(|| panic!("gh died")).is_err());
    }

    #[test]
    fn run_pr_list_passes_the_handles_error_through() {
        let github = Arc::new(er_github::FakeGitHub::default().with_pr_list_json(Err(
            er_github::GhError::RateLimited {
                reset_epoch_secs: None,
                message: String::new(),
            },
        )));

        assert_eq!(
            run_pr_list(&*github, "o/r", "closed", 10).err(),
            Some("GitHub rate limit reached, try again in about a minute.".to_string())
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
    fn parse_pr_list_reads_gh_json() {
        let json = br#"[{"number":1506,"title":"Stack bottom","headRefName":"a","baseRefName":"main","headRefOid":"abc","updatedAt":"2026-09-10T12:30:43Z","state":"OPEN","isDraft":false,"author":{"login":"will"},"assignees":[],"reviewRequests":[],"reviewDecision":null,"mergedAt":null,"latestReviews":[{"author":{"login":"bo"},"state":"APPROVED"}]}]"#;
        let prs = parse_pr_list(json).expect("parses");
        assert_eq!(prs.len(), 1);
        assert_eq!(prs[0].head_ref, "a");
        assert_eq!(prs[0].base_ref, "main");
        assert_eq!(prs[0].author, "will");
        assert_eq!(
            prs[0].latest_reviewer_states,
            vec![("bo".to_string(), "APPROVED".to_string())]
        );
        assert!(parse_pr_list(b"not json").is_none());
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
