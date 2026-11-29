use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
#[cfg(not(target_os = "macos"))]
use tauri_plugin_notification::NotificationExt;

pub use crate::state::DesktopState;
use er_engine::config::InboxConfig;
use er_service::app_records::auto_triage::AutoTriageContext;
use er_service::app_records::inbox::InboxItem;
use er_service::app_records::AppOwner;

#[derive(Debug, Clone, serde::Serialize)]
pub struct ReviewRevisionSummary {
    pub revision_id: String,
    pub created_at: String,
    pub scope: String,
    pub diff_hash: String,
    pub active: bool,
    pub agents: Vec<String>,
}

fn show_native_notification(app: Option<&tauri::AppHandle>, title: &str, body: &str) -> bool {
    #[cfg(target_os = "macos")]
    {
        let _ = app;
        crate::native_notify::show(title, body)
    }
    #[cfg(not(target_os = "macos"))]
    {
        match app {
            Some(app) => app
                .notification()
                .builder()
                .title(title)
                .body(body)
                .show()
                .is_ok(),
            None => {
                log::debug!("native notification skipped (no AppHandle yet)");
                false
            }
        }
    }
}

/// The owner's notifier: shows an item the owner decided to notify, through
/// the app handle once setup has stored it.
pub fn native_notifier(
    app_handle_state: Arc<Mutex<Option<tauri::AppHandle>>>,
) -> impl Fn(&InboxItem) -> bool + Send + Sync + 'static {
    move |item| maybe_send_native_notification(&app_handle_state, item)
}

/// Shows `item`, and answers whether it was shown.
fn maybe_send_native_notification(
    app_handle_state: &Arc<Mutex<Option<tauri::AppHandle>>>,
    item: &InboxItem,
) -> bool {
    let handle = app_handle_state.lock().ok().and_then(|g| g.clone());
    show_native_notification(handle.as_ref(), &item.title, &item.body)
}

#[cfg(test)]
fn own_pr_approval_error() -> String {
    "GitHub does not allow approving your own pull request.".to_string()
}

#[cfg(test)]
fn is_own_pr_approval_error(raw: &str) -> bool {
    let lower = raw.to_lowercase();
    lower.contains("can not approve your own pull request")
        || lower.contains("cannot approve your own pull request")
}

#[cfg(test)]
fn is_one_pending_review_error(raw: &str) -> bool {
    raw.to_lowercase().contains("one pending review")
}

/// Kick off an async meta-cache refresh so the *next* poll reflects the
/// mutation that just happened. The refresh runs on a background thread and
/// does NOT block the caller.
pub(crate) fn kick_meta_refresh(state: &DesktopState, root: String) {
    let owner = Arc::clone(&state.app_owner);
    let desktop_revision = Arc::clone(&state.desktop_revision);
    let ports = state.ports.clone();
    desktop_revision.fetch_add(1, Ordering::Relaxed);
    std::thread::spawn(move || {
        owner.refresh_meta(&*ports.git, &root);
        desktop_revision.fetch_add(1, Ordering::Relaxed);
    });
}

// ── Navigation ────────────────────────────────────────────────────────────────

pub(crate) fn image_data_url(mime: &str, bytes: &[u8]) -> String {
    use base64::Engine as _;
    format!(
        "data:{mime};base64,{}",
        base64::engine::general_purpose::STANDARD.encode(bytes)
    )
}

// ── Hunk navigation ──────────────────────────────────────────────────────────

// ── Mode ──────────────────────────────────────────────────────────────────────

pub(crate) fn feature_allows_mode_str(
    features: &er_engine::config::FeatureFlags,
    mode: &str,
) -> bool {
    match mode {
        "unstaged" => features.view_unstaged,
        "staged" => features.view_staged,
        "history" => features.view_history,
        "conflicts" => features.view_conflicts,
        "hidden" => features.view_hidden,
        "tour" => features.view_tour,
        "pr" | "pr_diff" => features.view_branch,
        _ => features.view_branch,
    }
}

// ── Reviewed state ────────────────────────────────────────────────────────────

/// Result of comparing the running desktop build to GitHub Releases latest.
#[derive(Debug, Clone, serde::Serialize)]
pub struct AppUpdateInfo {
    pub current: String,
    pub latest: Option<String>,
    pub update_available: bool,
    pub release_url: Option<String>,
}

const UPDATE_CACHE_TTL: std::time::Duration = std::time::Duration::from_hours(1);

fn fetch_latest_release() -> Result<er_engine::release_update::LatestRelease, String> {
    let config = ureq::Agent::config_builder()
        .timeout_global(Some(std::time::Duration::from_secs(8)))
        .build();
    let agent = ureq::Agent::new_with_config(config);
    let mut response = agent
        .get(er_engine::release_update::RELEASES_LATEST_API)
        .header("User-Agent", "easy-review-desktop")
        .header("Accept", "application/vnd.github+json")
        .call()
        .map_err(|e| format!("GitHub releases request failed: {e}"))?;
    let text = response
        .body_mut()
        .read_to_string()
        .map_err(|e| format!("GitHub releases body read failed: {e}"))?;
    er_engine::release_update::parse_latest_release(&text).map_err(|e| e.to_string())
}

fn check_app_update_inner() -> AppUpdateInfo {
    let current = env!("CARGO_PKG_VERSION").to_string();
    match fetch_latest_release() {
        Ok(release) => {
            let latest = release.version().to_string();
            let update_available = er_engine::release_update::version_is_newer(&latest, &current);
            AppUpdateInfo {
                current,
                latest: Some(latest),
                update_available,
                release_url: Some(release.html_url),
            }
        }
        Err(err) => {
            log::debug!("check_app_update: {err}");
            AppUpdateInfo {
                current,
                latest: None,
                update_available: false,
                release_url: None,
            }
        }
    }
}

/// The update check behind a 1 h cache, shared by the command and the wire's
/// `check_app_update`. Blocking: a miss asks GitHub.
pub(crate) fn app_update_cached() -> AppUpdateInfo {
    use std::sync::Mutex;
    use std::time::Instant;

    struct Cache {
        at: Instant,
        info: AppUpdateInfo,
    }
    static CACHE: Mutex<Option<Cache>> = Mutex::new(None);

    if let Ok(guard) = CACHE.lock() {
        if let Some(c) = guard.as_ref() {
            if c.at.elapsed() < UPDATE_CACHE_TTL {
                return c.info.clone();
            }
        }
    }

    let info = check_app_update_inner();

    if let Ok(mut guard) = CACHE.lock() {
        *guard = Some(Cache {
            at: Instant::now(),
            info: info.clone(),
        });
    }
    info
}

/// Runs the owner's inbox sweep after a PR-list refresh, and bumps the
/// desktop revision for each change it reports.
pub fn sweep_inbox(
    owner: &AppOwner,
    desktop_revision: &Arc<AtomicU64>,
    prefs: &InboxConfig,
    refresh_failed_remote: Option<String>,
) {
    for reason in owner.sweep_inbox(prefs, refresh_failed_remote) {
        crate::profile_log::bump_desktop_revision(desktop_revision, reason);
    }
}

/// Sidebar triage: queued on the task host, with the
/// request set shown in `jobs`.
pub(crate) fn triage_ctx(desktop: &DesktopState) -> AutoTriageContext {
    let desktop_revision = Arc::clone(&desktop.desktop_revision);
    AutoTriageContext {
        host: desktop.service.tasks().clone(),
        hooks: crate::task_hooks::hooks(desktop),
        in_flight: Arc::clone(&desktop.auto_triage_in_flight),
        started: Arc::new(move || {
            crate::profile_log::bump_desktop_revision(&desktop_revision, "manual_triage_started");
        }),
    }
}

/// The one revision a bucket with a review holds; none without one.
pub(crate) fn review_revisions(
    repo_root: &str,
    er_dir: &str,
    branch_diff_hash: &str,
) -> Vec<ReviewRevisionSummary> {
    if repo_root.is_empty() || !er_engine::ai::review_file_exists(er_dir) {
        return Vec::new();
    }
    vec![ReviewRevisionSummary {
        revision_id: "current".to_string(),
        created_at: String::new(),
        scope: String::new(),
        diff_hash: branch_diff_hash.to_string(),
        active: true,
        agents: vec!["claude".to_string()],
    }]
}

// ── Filter / search ───────────────────────────────────────────────────────────

// The file-tree filter applies live while the user types (debounced in
// FileTree.svelte). Sync commands run on the main thread, and re-filtering +
// rebuilding the snapshot on a large diff is heavy enough to visibly freeze
// the window per apply — so both commands run via `run_blocking`.

// ── Threads ───────────────────────────────────────────────────────────────────

/// Remove all question/github threads linked to a finding (`finding_ref`), keeping the finding.
pub(crate) fn finding_linked_thread_ids(
    ai: &er_engine::ai::AiState,
    finding_id: &str,
) -> Vec<String> {
    let mut ids = Vec::new();
    if let Some(qs) = ai.questions.as_ref() {
        for q in &qs.questions {
            if q.finding_ref.as_deref() == Some(finding_id) {
                ids.push(q.id.clone());
            }
        }
    }
    if let Some(ns) = ai.notes.as_ref() {
        for n in &ns.notes {
            if n.finding_ref.as_deref() == Some(finding_id) {
                ids.push(n.id.clone());
            }
        }
    }
    if let Some(gc) = ai.github_comments.as_ref() {
        for c in &gc.comments {
            if c.finding_ref.as_deref() == Some(finding_id) {
                ids.push(c.id.clone());
            }
        }
    }
    ids
}

// ── GitHub sync ───────────────────────────────────────────────────────────────

// Sync commands run on the main thread; `refresh_diff` shells out to git and
// rebuilds the snapshot — heavy enough to freeze the window from ⌘K.

/// Latest known PR `head_oid` for `pr_number` from the PR-list cache. This is
/// the exact source the stale-pill compares against (see `build_snapshot`), so
/// callers can align a tab's `last_diff_head_oid` with it to clear the pill.
pub(crate) fn pr_cache_head_oid_for_pr(state: &DesktopState, pr_number: u64) -> Option<String> {
    state.app_owner.pr_cache().lock().ok().and_then(|cache| {
        cache
            .values()
            .flat_map(|prs| prs.iter())
            .find(|p| p.number == pr_number)
            .map(|p| p.head_oid.clone())
            .filter(|s| !s.is_empty())
    })
}

/// The branch pill compares the ls-remote probe cache with the local
/// `origin/<base>` oid. A sync has just fetched `origin/<base>`, so its oid
/// becomes the probed value and the two agree.
pub(crate) fn align_branch_base_probe(state: &DesktopState, repo_root: &str, base_branch: &str) {
    let base_short = base_branch.trim_start_matches("origin/");
    if let Some(oid) = er_engine::github::rev_parse_oid(&*state.ports.git, repo_root, base_branch) {
        let key = format!("{repo_root}\u{0}{base_short}");
        if let Ok(mut cache) = state.branch_base_remote_oid.lock() {
            cache.insert(key, oid);
        }
    }
}

pub(crate) fn refresh_status_after_sync(state: &DesktopState, key: Option<(String, String, u64)>) {
    if let Some((owner, repo, number)) = key {
        state
            .app_owner
            .kick_github_status_refresh(owner, repo, number);
    }
}

#[cfg(test)]
fn gh_review_submit_err(e: anyhow::Error) -> String {
    let raw = e.to_string();
    if is_own_pr_approval_error(&raw) {
        return own_pr_approval_error();
    }
    // Typed, not textual: a PR number or SHA containing "422" used to earn
    // these hints for a failure GitHub never called unprocessable.
    let unprocessable = matches!(
        e.downcast_ref::<er_engine::github::GhError>(),
        Some(er_engine::github::GhError::Unprocessable { .. })
    );
    er_service::with_review_hints(raw, unprocessable)
}

// ── Pending review ───────────────────────────────────────────────────────────
//
// The composer's "Start a review" collects line comments in the reviewer's
// GitHub pending review; the Review popover submits them with one decision.
// GitHub holds the draft, so every command here is a `gh` round trip and runs
// off the lock, which is held only to read which PR the tab is on (ADR 0015).

pub(crate) fn review_comment_body(text: &str) -> Result<String, String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err("Comment body cannot be empty".to_string());
    }
    Ok(trimmed.to_string())
}

/// A posted or submitted comment changes what `pull_github_comments` should
/// return, so drop its cache and let the status card recount.
pub(crate) fn after_github_write(state: &DesktopState, owner: String, repo: String, number: u64) {
    er_engine::github::invalidate_pr_comments_cache();
    state
        .app_owner
        .kick_github_status_refresh(owner, repo, number);
}

// ── AI integration ───────────────────────────────────────────────────────────

pub(crate) use er_service::runs::resolve_review_scope_in;

// ── AI provider / model selection ───────────────────────────────────────────

// ── Promote question to GitHub comment ──────────────────────────────────────

// ── Finding promotions sidecar ───────────────────────────────────────────────
// Map of `finding_id -> comment_id`. Stored alongside `.er/review.json` so
// `er` does not have to write into AI-owned files.

// ── PR URL open ──────────────────────────────────────────────────────────────

/// Starts a PR-list fetch through the sidebar's owner, of every project
/// remote or of `remote` alone, and runs the inbox over the result before
/// the fetch ends. A fetch already running absorbs it. `prefs` reads the
/// inbox prefs once the fetch is done.
pub(crate) fn kick_pr_list_refresh(
    desktop: &DesktopState,
    remote: Option<String>,
    prefs: impl FnOnce() -> InboxConfig + Send + 'static,
) -> Result<(), String> {
    let reason = if remote.is_some() {
        "pr_cache_refresh_project_manual"
    } else {
        "pr_cache_refresh_manual"
    };
    let github = Arc::clone(&desktop.ports.github);
    let owner = Arc::clone(&desktop.app_owner);
    let desktop = desktop.clone();
    owner.kick_pr_list_refresh(github, remote, move |failed| {
        let prefs = prefs();
        let (owner, revision) = (&desktop.app_owner, &desktop.desktop_revision);
        for remote in failed {
            sweep_inbox(owner, revision, &prefs, Some(remote));
        }
        sweep_inbox(owner, revision, &prefs, None);
        crate::profile_log::bump_desktop_revision(&desktop.desktop_revision, reason);
    });
    Ok(())
}

/// Shows a test banner, or says how to get one when the system would not.
pub(crate) fn show_test_notification(state: &DesktopState) -> Result<(), String> {
    let handle = state.tauri_app_handle.lock().ok().and_then(|g| g.clone());
    if show_native_notification(handle.as_ref(), "Easy Review", "Test notification") {
        Ok(())
    } else {
        Err(
            "Could not send a native notification. Launch the installed Easy Review.app \
             and enable notifications in System Settings."
                .into(),
        )
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use er_engine::tab_identity::DiffMode;
    use std::collections::HashMap;

    mod ai_ask_tests;
    mod annotation_write_tests;
    mod annotations_resource_tests;
    mod arena_resource_tests;
    mod arena_wire_tests;
    mod content_route_tests;
    mod diff_command_tests;
    mod diff_resource_tests;
    mod direct_tests;
    mod finding_write_tests;
    mod flow_resource_tests;
    mod flow_wire_tests;
    mod github_sender_tests;
    mod hunks_tests;
    mod pr_resource_tests;
    mod preview_tests;
    mod resource_tests;
    mod reviewed_resource_tests;
    mod session_resource_tests;
    mod settings_resource_tests;
    mod sidebar_inbox_tests;
    mod sidebar_pr_tests;
    mod sidebar_tests;
    mod sync_command_tests;
    mod tab_key_tests;
    mod tab_load_tests;
    mod tab_resource_tests;
    mod task_tests;
    mod ui_annotation_write_tests;
    mod watcher_tests;
    mod workspace_key_tests;

    pub(crate) struct ReviewFlowTestDir(tempfile::TempDir);

    impl ReviewFlowTestDir {
        pub(crate) fn new() -> Self {
            Self(tempfile::tempdir().expect("review flow test dir"))
        }

        pub(crate) fn path(&self) -> &std::path::Path {
            self.0.path()
        }
    }

    fn git_fixture_command(repo: &std::path::Path, args: &[&str]) {
        let output = std::process::Command::new("git")
            .args(args)
            .current_dir(repo)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "git {:?} failed: {}",
            args,
            String::from_utf8_lossy(&output.stderr)
        );
    }

    pub(crate) fn review_flow_test_state(dir: &ReviewFlowTestDir) -> DesktopState {
        use std::sync::{Arc, Mutex};

        let desktop_revision = Arc::new(AtomicU64::new(0));
        let pr_cache = Arc::new(Mutex::new(HashMap::new()));
        let gh_user = Arc::new(Mutex::new(None));
        let app_owner = Arc::new(er_service::app_records::AppOwner::new(
            Default::default(),
            Arc::clone(&pr_cache),
            Default::default(),
            Arc::clone(&gh_user),
            Default::default(),
        ));
        let watch_status = Arc::new(Mutex::new(crate::page_view::WatchStatusSnapshot::default()));
        let desktop = DesktopState {
            ports: er_engine::ports::Ports::cli(),
            service: crate::service::test_host(
                er_engine::ports::Ports::for_test(),
                dir.path().join("settings").join("config.toml"),
                &app_owner,
            ),
            view: Default::default(),
            branch_base_remote_oid: Arc::new(Mutex::new(HashMap::new())),
            app_owner,
            terminals: Arc::new(Mutex::new(HashMap::new())),
            pending_ai_replies: Default::default(),
            desktop_revision,
            watch_status,
            tauri_app_handle: Arc::new(Mutex::new(None)),
            auto_triage_in_flight: Arc::new(Mutex::new(std::collections::HashSet::new())),
            line_commits_cache: Arc::default(),
            session: Default::default(),
            live_jobs: Default::default(),
            live_tabs: Default::default(),
        };
        crate::app_owner::startup::read_inbox_prefs_from_settings(&desktop);
        desktop
    }

    /// Runs `body` on another thread. A body that blocks trips the deadline
    /// instead of hanging the suite.
    fn on_a_thread<T: Send + 'static>(
        state: &DesktopState,
        what: &str,
        body: impl FnOnce(&DesktopState) -> T + Send + 'static,
    ) -> T {
        use std::time::Duration;

        let (done_tx, done_rx) = std::sync::mpsc::channel();
        let calling_state = state.clone();
        std::thread::spawn(move || {
            let _ = done_tx.send(body(&calling_state));
        });
        let Ok(result) = done_rx.recv_timeout(Duration::from_secs(10)) else {
            panic!("{what} did not return");
        };
        result
    }

    /// The registry's active tab.
    pub(super) fn active_key(state: &DesktopState) -> er_engine::TabKey {
        let active = state.service.registry().tabs_view().active;
        active.unwrap_or_else(|| panic!("no active tab"))
    }

    #[test]
    fn resolve_review_scope_accepts_pr_diff_mode() {
        let mode = DiffMode::PrDiff;
        assert_eq!(resolve_review_scope_in("branch", mode).unwrap(), "branch");
        assert_eq!(resolve_review_scope_in("current", mode).unwrap(), "branch");
        assert_eq!(resolve_review_scope_in("pr", mode).unwrap(), "branch");
    }

    #[test]
    fn resolve_review_scope_accepts_tour_mode() {
        // Guide (tour) reviews the branch diff it was regrouped from.
        let mode = DiffMode::Tour;
        assert_eq!(resolve_review_scope_in("branch", mode).unwrap(), "branch");
        assert_eq!(resolve_review_scope_in("current", mode).unwrap(), "branch");
    }

    #[cfg(unix)]
    fn classified_review_fixture() -> er_engine::github::GhError {
        use std::os::unix::process::ExitStatusExt;
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../er-github/tests/fixtures/gh/api_422_review_string_errors.synthetic");
        let stdout = std::fs::read(dir.join("stdout")).unwrap();
        let stderr = std::fs::read(dir.join("stderr")).unwrap();
        let exit: i32 = std::fs::read_to_string(dir.join("exit"))
            .unwrap()
            .trim()
            .parse()
            .unwrap();
        let output = std::process::Output {
            status: std::process::ExitStatus::from_raw(exit << 8),
            stdout,
            stderr,
        };
        er_engine::github::classify(Ok(output), true, false).unwrap_err()
    }

    #[cfg(unix)]
    #[test]
    fn unprocessable_keeps_githubs_message_for_the_message_checks() {
        let error = classified_review_fixture();
        assert!(matches!(
            error,
            er_engine::github::GhError::Unprocessable { .. }
        ));
        let message = error.to_string();
        assert!(is_one_pending_review_error(&message), "{message}");
        assert!(is_own_pr_approval_error(&message), "{message}");
        assert_eq!(
            gh_review_submit_err(anyhow::Error::from(error)),
            "GitHub does not allow approving your own pull request."
        );
    }

    #[test]
    fn the_422_hint_needs_a_typed_error() {
        let textual = gh_review_submit_err(anyhow::anyhow!("gh: failed on PR #4220 (HTTP 500)"));
        assert!(!textual.contains("Likely causes"), "{textual}");

        let typed = gh_review_submit_err(anyhow::Error::from(
            er_engine::github::GhError::Unprocessable {
                message: "pull_request_review_thread.line must be part of the diff".into(),
            },
        ));
        assert!(typed.contains("Likely causes"), "{typed}");
    }

    #[test]
    fn one_pending_review_refusal_is_detected_from_github_422() {
        let raw = r#"gh: Unprocessable Entity (HTTP 422) ({"message":"Unprocessable Entity","errors":["user_id can only have one pending review per pull request"]})"#;
        assert!(is_one_pending_review_error(raw));
        assert!(!is_one_pending_review_error(
            "gh: Unprocessable Entity (HTTP 422) pull_request_review_thread.line must be part of the diff"
        ));
    }

    #[test]
    fn own_pr_approval_error_is_detected_from_github_422() {
        let raw = r#"Failed to submit review: gh: Unprocessable Entity (HTTP 422) ({"errors":["Review Can not approve your own pull request"]})"#;
        assert!(is_own_pr_approval_error(raw));
        assert_eq!(
            gh_review_submit_err(anyhow::anyhow!(raw)),
            "GitHub does not allow approving your own pull request."
        );
    }

    #[test]
    fn image_data_url_carries_mime_and_exact_bytes() {
        assert_eq!(
            image_data_url("image/png", b"\x89PNG\0"),
            "data:image/png;base64,iVBORwA="
        );
        assert_eq!(
            image_data_url("image/svg+xml", b"<svg/>"),
            "data:image/svg+xml;base64,PHN2Zy8+"
        );
    }

    #[test]
    fn diff_syncs_refresh_the_github_status() {
        // The merge box blocks a merge when the synced diff's head and the
        // cached PR head differ; without a refresh it stays blocked after a
        // Sync and tells the user to sync again. The sync takes its key from
        // the tab's content.
        let src = include_str!("resources/diff.rs");
        let (_, from) = src.split_once("fn refresh(").expect("the diff refresh");
        let (body, _) = from.split_once("\n}\n").expect("function end");
        assert!(
            body.contains("refresh_status_after_sync(desktop, synced.status_key);"),
            "a sync must refresh the GitHub status"
        );
    }
}

/// [`projected_review_json`], with none for a bucket that holds no review.
pub(crate) fn review_projection(
    er_dir: &str,
    branch_diff_hash: &str,
    branch_scope: Option<&str>,
) -> Result<Option<String>, String> {
    let overlay = er_engine::ai::arbiter_overlay_stamp(er_dir);
    let ai = er_engine::ai::load_ai_state_with_arbiter(
        er_dir,
        branch_diff_hash,
        branch_scope,
        overlay.as_deref(),
    );
    let Some(review) = ai.review else {
        return Ok(None);
    };
    // Collapse the duplicate rows the display hides, so the copy matches what
    // the reviewer sees; active, resolved and dropped rows all stay.
    let mut visible = review.clone();
    visible.files = review
        .files
        .iter()
        .map(|(path, file)| {
            let rows = er_engine::ai::project_visible_findings(
                file.findings.iter().map(|finding| (path.as_str(), finding)),
                &ai.arbiter_graded_keys,
            );
            (
                path.clone(),
                er_engine::ai::ErFileReview {
                    risk: file.risk,
                    risk_reason: file.risk_reason.clone(),
                    summary: file.summary.clone(),
                    findings: rows
                        .into_iter()
                        .map(|(_, finding)| finding.clone())
                        .collect(),
                },
            )
        })
        .collect();
    serde_json::to_string_pretty(&visible)
        .map(Some)
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod projected_review_tests {
    use super::review_projection;

    #[test]
    fn read_review_json_returns_the_projection() {
        let dir = tempfile::tempdir().unwrap();
        er_engine::storage::with_test_storage_root(dir.path(), || {
            let bucket = dir.path().join("bucket");
            er_engine::test_support::write_sidecar_json::<er_engine::ai::ErReview>(
                &bucket,
                serde_json::json!({
                    "version": 1, "diff_hash": "hash", "created_at": "t0",
                    "files": { "src/a.rs": { "risk": "medium", "findings": [
                        { "id": "a1", "severity": "medium", "title": "Old A", "line_start": 1 }
                    ] },
                    "src/b.rs": { "risk": "medium", "findings": [
                        { "id": "b1", "severity": "medium", "title": "Resolved B", "line_start": 2 }
                    ] }
                }
                }),
            );
            er_engine::test_support::write_sidecar_json::<er_engine::ai::ScopedReview>(
                &bucket,
                serde_json::json!({
                    "version": 1, "diff_hash": "hash", "created_at": "t1",
                    "files": { "src/a.rs": { "risk": "medium", "findings": [
                        { "id": "n1", "severity": "medium", "title": "New A", "line_start": 5 }
                    ] } },
                    "scope_paths": ["src/a.rs"],
                    "base_diff_hash": "hash",
                    "base_created_at": "t0",
                    "host_stamped": true
                }),
            );
            let key = er_engine::ai::identity::finding_key("src/b.rs", Some(2), "Resolved B");
            er_engine::test_support::write_sidecar_json::<er_engine::ai::ValidationReview>(
                &bucket,
                serde_json::json!({
                    "version": 1, "diff_hash": "hash", "review_created_at": "t0",
                    "created_at": "t1",
                    "outcomes": [{ "key": key, "file": "src/b.rs", "result": "resolved" }]
                }),
            );

            let er_dir = bucket.to_string_lossy().to_string();
            let json = review_projection(&er_dir, "hash", None).unwrap().unwrap();
            let review: er_engine::ai::ErReview = serde_json::from_str(&json).unwrap();
            let a_titles: Vec<&str> = review.files["src/a.rs"]
                .findings
                .iter()
                .map(|finding| finding.title.as_str())
                .collect();
            assert_eq!(a_titles, ["New A"], "the overlay replaced its path");
            assert_eq!(
                review.files["src/b.rs"].findings[0].confidence,
                er_engine::ai::Confidence::Dropped,
                "the validation was applied"
            );
        });
    }
}
