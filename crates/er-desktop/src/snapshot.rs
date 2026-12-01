use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use er_engine::ai::{CommentRef, RiskLevel};
use er_engine::app::{
    AgentLogSource, App, CommandStatus, DiffMode, InputMode, StackState, TabState,
};
use er_engine::arena::{ArenaRunSnapshot, ArenaRunSummary};
use er_engine::git::{DiffFile, FileStatus, LineType};
use serde::{Deserialize, Serialize};

use crate::inbox::InboxHandle;
use crate::projects::{self, normalize_remote_slug};

fn load_ui_annotations_cached(comments_dir: &str) -> Vec<er_engine::ai::UiAnnotation> {
    type Key = Option<(std::time::SystemTime, u64)>;
    type AnnCache = HashMap<String, (Key, Vec<er_engine::ai::UiAnnotation>)>;
    static CACHE: std::sync::LazyLock<Mutex<AnnCache>> =
        std::sync::LazyLock::new(|| Mutex::new(HashMap::new()));

    let path = std::path::Path::new(comments_dir).join("ui-annotations.json");
    let key: Key = std::fs::metadata(&path)
        .ok()
        .and_then(|m| m.modified().ok().map(|t| (t, m.len())));

    let mut cache = match CACHE.lock() {
        Ok(g) => g,
        Err(_) => return er_engine::ai::load_ui_annotations(comments_dir),
    };
    if let Some((cached_key, anns)) = cache.get(comments_dir) {
        if *cached_key == key {
            return anns.clone();
        }
    }
    let anns = er_engine::ai::load_ui_annotations(comments_dir);
    if cache.len() > 64 {
        cache.clear();
    }
    cache.insert(comments_dir.to_string(), (key, anns.clone()));
    anns
}

const SENT_FILES_VIEW_CAP: usize = 8;

#[derive(Default)]
pub struct SentFilesState {
    views: HashMap<u64, HashMap<String, u64>>,
    order: Vec<u64>,
}

impl SentFilesState {
    pub fn reset(&mut self) {
        self.views.clear();
        self.order.clear();
    }

    fn activate(&mut self, token: u64) -> &mut HashMap<String, u64> {
        if let Some(i) = self.order.iter().position(|&t| t == token) {
            self.order.remove(i);
        }
        self.order.push(token);
        while self.order.len() > SENT_FILES_VIEW_CAP {
            let old = self.order.remove(0);
            if old != token {
                self.views.remove(&old);
            }
        }
        self.views.entry(token).or_default()
    }
}

pub type SentFilesHandle = Arc<Mutex<SentFilesState>>;

fn file_lines_key(f: &DiffFile) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    f.path.hash(&mut h);
    f.compacted.hash(&mut h);
    f.hunks.len().hash(&mut h);
    for hunk in &f.hunks {
        hunk.header.hash(&mut h);
        hunk.old_start.hash(&mut h);
        hunk.new_start.hash(&mut h);
        hunk.lines.len().hash(&mut h);
        for line in &hunk.lines {
            match line.line_type {
                LineType::Add => 1u8.hash(&mut h),
                LineType::Delete => 2u8.hash(&mut h),
                LineType::Context => 3u8.hash(&mut h),
                LineType::Fold(hidden) => {
                    4u8.hash(&mut h);
                    hidden.hash(&mut h);
                }
            }
            line.old_num.hash(&mut h);
            line.new_num.hash(&mut h);
            line.content.hash(&mut h);
        }
    }
    h.finish()
}

fn file_delta_key(lines_key: u64, threads_by_hunk: &[Vec<ThreadSnapshot>]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    lines_key.hash(&mut h);
    if threads_by_hunk.iter().any(|t| !t.is_empty()) {
        if let Ok(json) = serde_json::to_string(threads_by_hunk) {
            json.hash(&mut h);
        }
    }
    h.finish()
}

const fn mode_str(mode: DiffMode) -> &'static str {
    match mode {
        DiffMode::Branch => "branch",
        DiffMode::Unstaged => "unstaged",
        DiffMode::Staged => "staged",
        DiffMode::History => "history",
        DiffMode::Conflicts => "conflicts",
        DiffMode::Hidden => "hidden",
        DiffMode::PrDiff => "pr",
        DiffMode::Tour => "tour",
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct OptimisticView {
    pub active_tab: usize,
    pub repo_root: String,
    pub pr_number: Option<u64>,
    pub branch: String,
    pub mode: String,
}

pub fn optimistic_view_matches(app: &App, expected: &OptimisticView) -> bool {
    let tab = app.tab();
    let branch = tab.local_branch_view.as_deref().unwrap_or("");
    app.active_tab == expected.active_tab
        && tab.repo_root == expected.repo_root
        && tab.pr_number == expected.pr_number
        && branch == expected.branch
        && mode_str(tab.mode) == expected.mode
}

pub fn record_sent_file(
    app: &App,
    tab: &TabState,
    snap: &FileSnapshot,
    sent_files: &SentFilesHandle,
) {
    if matches!(tab.mode, DiffMode::History) || snap.hunks.is_empty() {
        return;
    }
    let Ok(mut guard) = sent_files.lock() else {
        return;
    };
    let token = snapshot_view_token(app, tab, mode_str(tab.mode));
    if let Ok(key) = u64::from_str_radix(&snap.delta_key, 16) {
        guard.activate(token).insert(snap.path.clone(), key);
    }
}

fn snapshot_view_token(app: &App, tab: &TabState, mode: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    app.active_tab.hash(&mut h);
    tab.repo_root.hash(&mut h);
    let mode = match mode {
        "tour" => {
            if tab.tour_context_is_pr() {
                "pr"
            } else {
                "branch"
            }
        }
        m => m,
    };
    mode.hash(&mut h);
    tab.current_branch.hash(&mut h);
    tab.base_branch.hash(&mut h);
    tab.pr_number.hash(&mut h);
    tab.local_branch_view.hash(&mut h);
    tab.filter_expr.hash(&mut h);
    tab.show_unreviewed_only.hash(&mut h);
    h.finish()
}

pub type ArenaRunSnapshotWire = ArenaRunSnapshot;

pub type ArenaRunSummaryWire = ArenaRunSummary;

#[derive(Debug, Clone, Default, Serialize)]
pub struct LoadingFlags {
    pub pr_list: bool,
    pub gh_status: bool,
    pub gh_comments: bool,
    #[serde(default)]
    pub remote_pr_diff: bool,
    #[serde(default)]
    pub tab_diff: bool,
}

pub type LoadingState = Arc<Mutex<LoadingFlags>>;
pub type PrCacheFetchedAt = Arc<Mutex<HashMap<String, u64>>>;

#[derive(Debug, Clone, Default, Serialize)]
pub struct WatchStatusSnapshot {
    pub active: bool,
    pub branch: Option<String>,
    pub root_path: Option<String>,
}

pub type WatchStatusState = Arc<Mutex<WatchStatusSnapshot>>;

const SNAPSHOT_DIFF_LINE_BUDGET: usize = 15_000;

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct FeatureFlagsSnapshot {
    pub view_branch: bool,
    pub view_unstaged: bool,
    pub view_staged: bool,
    pub view_history: bool,
    pub view_conflicts: bool,
    pub view_hidden: bool,
    pub view_tour: bool,
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct DisplayConfigSnapshot {
    pub line_numbers: bool,
    pub wrap_lines: bool,
    pub split_diff: bool,
    pub tab_width: u8,
}

impl From<&er_engine::config::FeatureFlags> for FeatureFlagsSnapshot {
    fn from(f: &er_engine::config::FeatureFlags) -> Self {
        Self {
            view_branch: f.view_branch,
            view_unstaged: f.view_unstaged,
            view_staged: f.view_staged,
            view_history: f.view_history,
            view_conflicts: f.view_conflicts,
            view_hidden: f.view_hidden,
            view_tour: f.view_tour,
        }
    }
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct TourFileRef {
    pub path: String,
    pub reason: String,
    pub finding_ids: Vec<String>,
    pub related: Vec<RelatedFileRef>,
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct RelatedFileRef {
    pub path: String,
    pub kind: String,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct PillarSnapshot {
    pub id: String,
    pub title: String,
    pub description_markdown: String,
    pub summary_markdown: String,
    pub importance: u32,
    pub foundation: bool,
    pub files: Vec<TourFileRef>,
    pub reviewed_count: usize,
    pub total_count: usize,
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct TourSnapshot {
    pub available: bool,
    pub fresh: bool,
    pub scope: String,
    pub title: String,
    pub overview_markdown: String,
    pub pillars: Vec<PillarSnapshot>,
    pub created_at: String,
    pub diff_hash: String,
}

impl From<&er_engine::config::DisplayConfig> for DisplayConfigSnapshot {
    fn from(d: &er_engine::config::DisplayConfig) -> Self {
        Self {
            line_numbers: d.line_numbers,
            wrap_lines: d.wrap_lines,
            split_diff: d.split_diff,
            tab_width: d.tab_width,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
pub struct OtherBucketSnapshot {
    pub view: String,
    pub has_triage: bool,
    pub has_review: bool,
    pub finding_count: usize,
    pub pillar_count: usize,
    pub tour_shared: bool,
    pub same_diff: bool,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct ScopeStat {
    pub files: usize,
    pub additions: usize,
    pub deletions: usize,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct DiffLineStatsSnapshot {
    pub total: ScopeStat,
    pub code: ScopeStat,
}

impl From<&er_engine::git::ProdDiffStats> for DiffLineStatsSnapshot {
    fn from(stats: &er_engine::git::ProdDiffStats) -> Self {
        let stat = |k: &er_engine::git::DiffKindStats| ScopeStat {
            files: k.files,
            additions: k.additions,
            deletions: k.deletions,
        };
        Self {
            total: stat(&stats.total),
            code: stat(&stats.production),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct AppSnapshot {
    pub preview_context_key: String,
    #[serde(default)]
    pub review_bucket_er_dir: String,
    #[serde(default)]
    pub review_flow: Option<ReviewFlowSnapshot>,
    pub mode: String,
    pub branch: String,
    pub base: String,
    pub input_mode: String,
    pub files: Vec<FileSnapshot>,
    pub selected_file: usize,
    pub current_hunk: Option<usize>,
    pub filter: Option<String>,
    pub reviewed_count: usize,
    pub total_count: usize,
    pub diff_stats: DiffLineStatsSnapshot,
    pub ai: AiSnapshot,
    pub pr: Option<PrSnapshot>,
    pub panels: Panels,
    pub theme: String,
    #[serde(default)]
    pub features: FeatureFlagsSnapshot,
    #[serde(default)]
    pub display: DisplayConfigSnapshot,
    pub watch_active: bool,
    pub watch_status: WatchStatusSnapshot,
    pub worktrees: Vec<WorktreeSnapshot>,
    pub projects: Vec<ProjectSnapshot>,
    pub notification: Option<er_engine::app::Notification>,
    #[serde(default)]
    pub config_load_error: Option<String>,
    pub local_branch: Option<String>,
    #[serde(default)]
    pub local_branch_checked_out: bool,
    pub tabs: Vec<TabSummary>,
    pub active_tab: usize,
    #[serde(default)]
    pub ui_annotations: Vec<UiAnnotationSnapshot>,
    #[serde(default)]
    pub browser: BrowserSnapshot,
    pub github: Option<GithubStatusSnapshot>,
    #[serde(default)]
    pub stack: Option<StackSnapshot>,
    #[serde(default)]
    pub detected_pr_number: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diff_stale: Option<DiffStaleSnapshot>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pr_diff_head_oid: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local_branch_divergence: Option<LocalBranchDivergenceSnapshot>,
    pub bg_loading: LoadingFlags,
    #[serde(default)]
    pub agent_commands: Vec<AgentCommandSnapshot>,
    #[serde(default)]
    pub agent_log: Vec<AgentLogSnapshot>,
    #[serde(default)]
    pub active_ai_label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_ai_provider_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_ai_model_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_ai_effort: Option<String>,
    #[serde(default)]
    pub filter_suggestions: Vec<FilterSuggestionSnapshot>,
    #[serde(default)]
    pub commits: Vec<CommitSummary>,
    #[serde(default)]
    pub selected_commit_sha: Option<String>,
    #[serde(default)]
    pub unstaged_stat: ScopeStat,
    #[serde(default)]
    pub staged_stat: ScopeStat,
    #[serde(default)]
    pub background_tasks: Vec<BackgroundTaskSnapshotWire>,
    #[serde(default)]
    pub inbox_items: Vec<InboxItemSnapshot>,
    #[serde(default)]
    pub inbox_unread_count: usize,
    #[serde(default)]
    pub inbox_last_refresh_ms: u64,
    #[serde(default)]
    pub arena_enabled: bool,
    #[serde(default)]
    pub active_arena_run: Option<String>,
    #[serde(default)]
    pub arena_runs: Vec<ArenaRunSummaryWire>,
    #[serde(default)]
    pub tour: TourSnapshot,
    #[serde(default)]
    pub other_bucket: Option<OtherBucketSnapshot>,
    #[serde(default)]
    pub background_arena_runs: Vec<ArenaRunSummaryWire>,
    #[serde(default)]
    pub app_version: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ReviewFlowSnapshot {
    pub state: String,
    pub tasks: Vec<er_engine::ai::review_flow::FlowTaskProgress>,
    pub depth: Option<String>,
    pub diff_hash: String,
    pub lenses: Vec<String>,
    pub pending_finders: Vec<String>,
    pub failed_finders: Vec<FailedReviewFlowFinderSnapshot>,
    pub arena_run_id: Option<String>,
    pub successful_finder_providers: Vec<String>,
    pub successful_arbiter_provider: Option<String>,
    pub providers_used: Vec<String>,
    pub estimated_cost: Option<f64>,
    pub estimated_latency_seconds: Option<f64>,
    pub kept: usize,
    pub dropped: usize,
    pub awaiting_accept: usize,
    pub reason: Option<String>,
    pub draining: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct FailedReviewFlowFinderSnapshot {
    pub lens: String,
    pub reason: String,
}

impl ReviewFlowSnapshot {
    fn from_app(app: &App, er_dir: &str) -> Option<Self> {
        let flow = app.review_flow_for(er_dir)?;
        Some(Self::from_flow(flow, app.review_flow_is_draining(er_dir)))
    }

    fn from_flow(flow: &er_engine::ai::review_flow::ReviewFlow, draining: bool) -> Self {
        use er_engine::ai::review_flow::{FlowDepth, FlowState};

        let (state, kept, dropped, awaiting_accept, reason) = match &flow.state {
            FlowState::Triaging => ("triaging", 0, 0, 0, None),
            FlowState::Skipped => ("skipped", 0, 0, 0, None),
            FlowState::AwaitingConfirmation => ("awaiting_confirmation", 0, 0, 0, None),
            FlowState::Finding => ("finding", 0, 0, 0, None),
            FlowState::Verifying => ("verifying", 0, 0, 0, None),
            FlowState::Done {
                kept,
                dropped,
                awaiting_accept,
            } => ("done", *kept, *dropped, *awaiting_accept, None),
            FlowState::Failed { reason } => ("failed", 0, 0, 0, Some(reason.clone())),
            FlowState::Cancelled => ("cancelled", 0, 0, 0, None),
        };

        Self {
            state: state.to_string(),
            tasks: flow.tasks.clone(),
            depth: flow.depth.map(|depth| {
                match depth {
                    FlowDepth::Quick => "quick",
                    FlowDepth::Standard => "standard",
                    FlowDepth::Deep => "deep",
                }
                .to_string()
            }),
            diff_hash: flow.diff_hash.clone(),
            lenses: flow.lenses.clone(),
            pending_finders: flow.pending_finders.clone(),
            failed_finders: flow
                .failed_finders
                .iter()
                .map(|(lens, reason)| FailedReviewFlowFinderSnapshot {
                    lens: lens.clone(),
                    reason: reason.clone(),
                })
                .collect(),
            arena_run_id: flow.arena_run_id.clone(),
            successful_finder_providers: flow.successful_finder_providers.clone(),
            successful_arbiter_provider: flow.successful_arbiter_provider.clone(),
            providers_used: flow.providers_used.clone(),
            estimated_cost: flow.estimated_cost,
            estimated_latency_seconds: flow.estimated_latency_seconds,
            kept,
            dropped,
            awaiting_accept,
            reason,
            draining,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct DiffStaleSnapshot {
    pub kind: String,
    pub message: String,
    pub built_from_oid: String,
    pub latest_oid: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commits_behind: Option<usize>,
}

pub fn compute_oid_staleness(
    latest_oid: Option<&str>,
    used_oid: Option<&str>,
    kind: &str,
    message: &str,
) -> Option<DiffStaleSnapshot> {
    match (latest_oid, used_oid) {
        (Some(latest), Some(used)) if !latest.is_empty() && !used.is_empty() && latest != used => {
            Some(DiffStaleSnapshot {
                kind: kind.to_string(),
                message: message.to_string(),
                built_from_oid: used.to_string(),
                latest_oid: latest.to_string(),
                commits_behind: None,
            })
        }
        _ => None,
    }
}

fn rev_list_count(repo_root: &str, from: &str, to: &str) -> Option<usize> {
    let range = format!("{from}..{to}");
    let out = std::process::Command::new("git")
        .args(["rev-list", "--count", &range])
        .env("GIT_NO_LAZY_FETCH", "1")
        .current_dir(repo_root)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    String::from_utf8_lossy(&out.stdout).trim().parse().ok()
}

type CommitsBehindKey = (String, String, String);

static COMMITS_BEHIND_CACHE: Mutex<Vec<(CommitsBehindKey, std::time::Instant, Option<usize>)>> =
    Mutex::new(Vec::new());

const COMMITS_BEHIND_CACHE_CAP: usize = 8;

const COMMITS_BEHIND_TTL: std::time::Duration = std::time::Duration::from_secs(30);

fn commits_behind_cached(repo_root: &str, built_from: &str, latest: &str) -> Option<usize> {
    let key = (
        repo_root.to_string(),
        built_from.to_string(),
        latest.to_string(),
    );
    if let Ok(guard) = COMMITS_BEHIND_CACHE.lock() {
        if let Some((_, _, count)) = guard
            .iter()
            .find(|(k, at, _)| *k == key && at.elapsed() < COMMITS_BEHIND_TTL)
        {
            return *count;
        }
    }
    let count = rev_list_count(repo_root, built_from, latest);
    if let Ok(mut guard) = COMMITS_BEHIND_CACHE.lock() {
        guard.retain(|(k, at, _)| *k != key && at.elapsed() < COMMITS_BEHIND_TTL);
        if guard.len() >= COMMITS_BEHIND_CACHE_CAP {
            guard.remove(0);
        }
        guard.push((key, std::time::Instant::now(), count));
    }
    count
}

#[derive(Debug, Clone, Serialize)]
pub struct LocalBranchDivergenceSnapshot {
    pub pr_head_oid: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ahead: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unstaged_files: Option<usize>,
}

fn tab_pr_head_oid(
    tab: &TabState,
    detected_pr_number: Option<u64>,
    cache: Option<&HashMap<String, Vec<PrInfo>>>,
) -> Option<String> {
    let cache = cache?;
    let pr = if tab.pr_number.is_some() {
        pr_info_for_tab(tab, cache)
    } else {
        let number = detected_pr_number?;
        cache
            .values()
            .flat_map(|prs| prs.iter())
            .find(|p| p.number == number)
    };
    pr.map(|p| p.head_oid.clone()).filter(|s| !s.is_empty())
}

fn pr_tab_is_stale(tab: &TabState, cache: Option<&HashMap<String, Vec<PrInfo>>>) -> bool {
    if tab.pr_number.is_none() {
        return false;
    }
    let latest = tab_pr_head_oid(tab, None, cache);
    compute_oid_staleness(
        latest.as_deref(),
        tab.last_diff_head_oid.as_deref(),
        "pr_head",
        "",
    )
    .is_some()
}

fn local_branch_divergence_for(
    tab: &TabState,
    pr_head: &str,
    unstaged_stat: Option<&ScopeStat>,
) -> Option<LocalBranchDivergenceSnapshot> {
    if tab.is_remote()
        || matches!(tab.mode, DiffMode::PrDiff | DiffMode::Tour)
        || pr_head.is_empty()
    {
        return None;
    }
    let root = match (&tab.local_branch_view, &tab.local_branch_checkout_root) {
        (None, _) => tab.repo_root.as_str(),
        (Some(_), Some(checkout)) => checkout.as_str(),
        (Some(_), None) => return None,
    };
    let unstaged_files = unstaged_stat.map(|stat| {
        if root == tab.repo_root {
            stat.files
        } else {
            er_engine::git::diff_shortstat(root, false).0
        }
    });
    let ahead = er_engine::github::rev_parse_oid(root, "HEAD")
        .and_then(|head| commits_behind_cached(root, pr_head, &head));
    Some(LocalBranchDivergenceSnapshot {
        pr_head_oid: pr_head.to_string(),
        ahead,
        unstaged_files,
    })
}

#[derive(Debug, Clone, Serialize)]
pub struct InboxItemSnapshot {
    pub id: String,
    pub kind: String,
    pub severity: String,
    pub title: String,
    pub body: String,
    pub source: String,
    pub target: serde_json::Value,
    pub created_at_ms: u64,
    pub read_at_ms: Option<u64>,
    pub dedupe_key: String,
    pub category: String,
}

fn snapshot_inbox(
    inbox: Option<&InboxHandle>,
    prefs: &er_engine::config::InboxConfig,
) -> (Vec<InboxItemSnapshot>, usize, u64) {
    let Some(guard) = inbox.and_then(|h| h.lock().ok()) else {
        return (Vec::new(), 0, 0);
    };
    let last_refresh_ms = guard.last_refresh_ms;
    let items: Vec<InboxItemSnapshot> = guard
        .items
        .iter()
        .filter(|i| prefs.shows(&i.kind))
        .map(|i| InboxItemSnapshot {
            id: i.id.clone(),
            kind: i.kind.clone(),
            severity: i.severity.clone(),
            title: i.title.clone(),
            body: i.body.clone(),
            source: i.source.clone(),
            target: serde_json::to_value(&i.target).unwrap_or(serde_json::Value::Null),
            created_at_ms: i.created_at_ms,
            read_at_ms: i.read_at_ms,
            dedupe_key: i.dedupe_key.clone(),
            category: crate::inbox::category_for_kind(&i.kind)
                .as_str()
                .to_string(),
        })
        .collect();
    let unread = items.iter().filter(|i| i.read_at_ms.is_none()).count();
    (items, unread, last_refresh_ms)
}

#[derive(Debug, Clone, Serialize)]
pub struct BackgroundTaskSnapshotWire {
    pub id: String,
    pub kind: String,
    pub label: String,
    pub target_label: String,
    pub scope: String,
    pub repo_root: String,
    pub branch_label: String,
    pub pr_number: Option<u64>,
    pub remote_repo: Option<String>,
    pub status: String,
    pub error: Option<String>,
    pub started_at_ms: u128,
    pub finished_at_ms: Option<u128>,
    #[serde(default)]
    pub recent_log: Vec<AgentLogSnapshot>,
    #[serde(default)]
    pub debug_log_path: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AgentCommandSnapshot {
    pub name: String,
    pub status: String,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AgentLogSnapshot {
    pub command_name: String,
    pub source: String,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct BrowserSnapshot {
    pub url: String,
    pub layout: String,
    pub split_ratio: f32,
    pub annotate_mode: bool,
    pub show_tooltips: bool,
}

fn browser_snapshot_from_tab(tab: &TabState) -> BrowserSnapshot {
    BrowserSnapshot {
        url: tab.browser_url.clone(),
        layout: tab.browser_layout.as_str().to_string(),
        split_ratio: tab.browser_split_ratio.clamp(0.35, 0.65),
        annotate_mode: tab.browser_annotate_mode,
        show_tooltips: tab.browser_show_tooltips,
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct UiAnnotationSnapshot {
    pub id: String,
    pub url: String,
    pub selector: Option<String>,
    pub box_x: f64,
    pub box_y: f64,
    pub box_w: f64,
    pub box_h: f64,
    pub viewport_w: u32,
    pub viewport_h: u32,
    pub text: String,
    pub timestamp: String,
    pub author: String,
    pub screenshot_path: Option<String>,
    pub stale: bool,
    pub element_context: Option<String>,
    pub dom_context: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Serialize)]
pub struct TabSummary {
    pub idx: usize,
    pub label: String,
    pub kind: String,
    pub branch: Option<String>,
    pub pr_number: Option<u64>,
    #[serde(default)]
    pub remote: Option<String>,
    pub repo_root: String,
    pub is_active: bool,
    pub change_token: String,
    pub stale: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct ProjectSnapshot {
    pub id: String,
    pub name: String,
    pub root_path: String,
    pub remote: Option<String>,
    #[serde(default)]
    pub remote_only: bool,
    pub is_active: bool,
    pub local_branches: Vec<BranchInfo>,
    pub auto_branches: Vec<BranchInfo>,
    #[serde(default)]
    pub saved_prs: Vec<PrInfo>,
    pub my_prs: Vec<PrInfo>,
    pub prs_to_review: Vec<PrInfo>,
    #[serde(default)]
    pub recent_prs: Vec<PrInfo>,
    pub recently_merged: Vec<PrInfo>,
    #[serde(default)]
    pub pr_cache_stale: bool,
    #[serde(default)]
    pub pr_cache_age_ms: Option<u64>,
    #[serde(default)]
    pub auto_triage: bool,
    #[serde(default)]
    pub auto_triage_own_prs: bool,
    pub auto_triage_when: String,
    #[serde(default)]
    pub auto_triage_max_diff_kb: u32,
    #[serde(default)]
    pub review_ignore_globs: Vec<String>,
    #[serde(default)]
    pub dismissed_prs: Vec<u64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct BranchInfo {
    pub name: String,
    pub upstream: Option<String>,
    pub is_current: bool,
    pub is_merged: bool,
    #[serde(default)]
    pub worktree_path: Option<String>,
    #[serde(default)]
    pub pr_number: Option<u64>,
}

#[derive(Debug, Clone, Serialize, serde::Deserialize)]
pub struct PrInfo {
    pub number: u64,
    pub title: String,
    pub head_ref: String,
    pub state: String,
    pub is_draft: bool,
    pub author: String,
    #[serde(default)]
    pub assignees: Vec<String>,
    #[serde(default)]
    pub reviewers: Vec<String>,
    #[serde(default)]
    pub checks_state: Option<String>,
    #[serde(default)]
    pub review_decision: Option<String>,
    #[serde(default)]
    pub merged_at: Option<String>,
    #[serde(default)]
    pub approved_by_me: bool,
    #[serde(default)]
    pub base_ref: String,
    #[serde(default)]
    pub head_oid: String,
    #[serde(default)]
    pub updated_at: String,
    #[serde(skip)]
    pub latest_reviewer_states: Vec<(String, String)>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Panels {
    pub left: bool,
    pub tree: bool,
    pub right: bool,
}

fn first_non_empty<'a, I>(vals: I) -> String
where
    I: IntoIterator<Item = &'a str>,
{
    vals.into_iter()
        .find(|s| !s.is_empty())
        .unwrap_or("")
        .to_string()
}

fn pr_info_for_tab<'a>(
    tab: &TabState,
    cache: &'a HashMap<String, Vec<PrInfo>>,
) -> Option<&'a PrInfo> {
    let number = tab.pr_number?;
    if let Some(slug) = tab.remote_repo.as_deref() {
        if let Some(pr) = cache
            .iter()
            .find(|(s, _)| s.eq_ignore_ascii_case(slug))
            .and_then(|(_, prs)| prs.iter().find(|p| p.number == number))
        {
            return Some(pr);
        }
    }
    cache
        .values()
        .flat_map(|prs| prs.iter())
        .find(|p| p.number == number)
}

pub fn resolve_context_identity(
    tab: &TabState,
    github: Option<&GithubStatusSnapshot>,
    cached_pr: Option<&PrInfo>,
) -> (String, String) {
    let pr_data = tab.pr_data.as_ref();
    let branch = first_non_empty([
        tab.local_branch_view.as_deref().unwrap_or(""),
        tab.current_branch.as_str(),
        pr_data.map(|p| p.head_branch.as_str()).unwrap_or(""),
        github.map(|g| g.head_ref.as_str()).unwrap_or(""),
        cached_pr.map(|p| p.head_ref.as_str()).unwrap_or(""),
    ]);
    let tab_base = if er_engine::github::is_pinned_pr_base(&tab.base_branch) {
        ""
    } else {
        tab.base_branch.as_str()
    };
    let base = first_non_empty([
        tab_base,
        pr_data.map(|p| p.base_branch.as_str()).unwrap_or(""),
        github.map(|g| g.base_ref.as_str()).unwrap_or(""),
        cached_pr.map(|p| p.base_ref.as_str()).unwrap_or(""),
    ]);
    (branch, base)
}

fn pr_diff_head_oid(tab: &TabState) -> Option<String> {
    if tab.mode == DiffMode::PrDiff || tab.is_remote() {
        tab.preview_head_oid.clone().filter(|s| !s.is_empty())
    } else {
        None
    }
}

pub fn resolve_github_status_key(
    tab: &TabState,
    pr_cache: &HashMap<String, Vec<PrInfo>>,
) -> Option<(String, String, u64)> {
    if let (Some(slug), Some(number)) = (tab.remote_repo.as_ref(), tab.pr_number) {
        return slug
            .split_once('/')
            .map(|(o, r)| (o.to_string(), r.to_string(), number));
    }

    let branch = tab
        .local_branch_view
        .as_deref()
        .unwrap_or(&tab.current_branch);

    if let Some(number) = tab.pr_number {
        let matches = |slug: &str, prs: &[PrInfo]| {
            let in_repo = tab
                .remote_repo
                .as_deref()
                .map(|r| r.eq_ignore_ascii_case(slug))
                .unwrap_or(true);
            in_repo && prs.iter().any(|p| p.number == number)
        };
        return pr_cache
            .iter()
            .find(|(slug, prs)| matches(slug, prs))
            .or_else(|| {
                pr_cache
                    .iter()
                    .filter(|(slug, _)| {
                        tab.remote_repo
                            .as_deref()
                            .map(|r| r.eq_ignore_ascii_case(slug))
                            .unwrap_or(true)
                    })
                    .find(|(_, prs)| prs.iter().any(|p| p.head_ref == branch))
            })
            .and_then(|(slug, _)| {
                slug.split_once('/')
                    .map(|(o, r)| (o.to_string(), r.to_string(), number))
            });
    }

    pr_cache
        .iter()
        .filter(|(slug, _)| {
            tab.remote_repo
                .as_deref()
                .map(|r| r.eq_ignore_ascii_case(slug))
                .unwrap_or(true)
        })
        .find_map(|(slug, prs)| {
            prs.iter()
                .filter(|p| p.head_ref == branch)
                .min_by_key(|p| if p.state == "OPEN" { 0 } else { 1 })
                .and_then(|p| {
                    slug.split_once('/')
                        .map(|(o, r)| (o.to_string(), r.to_string(), p.number))
                })
        })
}

#[derive(Debug, Clone, Serialize)]
pub struct FileSnapshot {
    pub preview_key: String,
    pub path: String,
    pub status: String,
    pub old_path: Option<String>,
    pub similarity: Option<u8>,
    pub kind: &'static str,
    pub additions: usize,
    pub deletions: usize,
    pub reviewed: bool,
    pub compacted: bool,
    pub risk: Option<String>,
    pub risk_tier: &'static str,
    pub risk_rule: Option<er_engine::config::MatchedRiskRule>,
    pub finding_count: usize,
    pub comment_count: usize,
    pub question_count: usize,
    pub hunks: Vec<HunkSnapshot>,
    pub is_lazy_stub: bool,
    pub source_index: usize,
    pub cache_key: String,
    pub delta_key: String,
    pub hunks_omitted: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct CommitSummary {
    pub sha: String,
    pub title: String,
    pub author: String,
    pub committed_at: String,
    pub additions: Option<usize>,
    pub deletions: Option<usize>,
    pub unpushed: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct FilterSuggestionSnapshot {
    pub kind: String,
    pub name: String,
    pub expr: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub files: Option<usize>,
}

#[derive(Debug, Clone, Serialize)]
pub struct HunkSnapshot {
    pub header: String,
    pub old_start: usize,
    pub old_count: usize,
    pub new_start: usize,
    pub new_count: usize,
    pub lines: Vec<LineSnapshot>,
    pub threads: Vec<ThreadSnapshot>,
}

#[derive(Debug, Clone, Serialize)]
pub struct LineSnapshot {
    pub old_num: Option<usize>,
    pub new_num: Option<usize>,
    pub kind: String,
    pub text: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ThreadSnapshot {
    pub id: String,
    pub kind: String,
    pub file: String,
    pub line: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line_end: Option<usize>,
    #[serde(default = "default_thread_side")]
    pub side: String,
    pub source: String,
    pub synced: bool,
    pub stale: bool,
    pub resolved: bool,
    pub root: ThreadMessage,
    pub replies: Vec<ThreadMessage>,
    pub promoted_to: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ThreadMessage {
    pub id: String,
    pub author: String,
    pub kind: String,
    pub timestamp: String,
    pub body_markdown: String,
    #[serde(default)]
    pub origin: Option<String>,
    #[serde(default)]
    pub source: Option<String>,
    #[serde(default)]
    pub synced: Option<bool>,
    #[serde(default)]
    pub editable: Option<bool>,
    #[serde(default)]
    pub deletable: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ai_action: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct FindingResponseSnapshot {
    pub id: String,
    pub author: String,
    pub kind: String,
    pub timestamp: String,
    pub body_markdown: String,
    pub origin: String,
    pub editable: bool,
    pub deletable: bool,
}

fn confidence_str(c: er_engine::ai::Confidence) -> &'static str {
    match c {
        er_engine::ai::Confidence::Confirmed => "confirmed",
        er_engine::ai::Confidence::Tentative => "tentative",
        er_engine::ai::Confidence::Informational => "informational",
        er_engine::ai::Confidence::Dropped => "dropped",
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct FlatFinding {
    pub id: String,
    pub file: String,
    pub line: Option<usize>,
    pub hunk_index: Option<usize>,
    pub severity: String,
    #[serde(default)]
    pub confidence: String,
    pub arbiter_verdict: Option<String>,
    pub arbiter_rationale: Option<String>,
    #[serde(default)]
    pub lens_category: String,
    #[serde(default)]
    pub resolved: bool,
    pub expert_label: Option<String>,
    pub agent_label: String,
    #[serde(default)]
    pub raised_by: Vec<String>,
    #[serde(default)]
    pub providers: Vec<String>,
    #[serde(default)]
    pub security_stage: bool,
    pub title: String,
    pub message_markdown: String,
    pub promoted_to: Option<String>,
    pub thread_id: Option<String>,
    #[serde(default)]
    pub responses: Vec<FindingResponseSnapshot>,
}

#[derive(Debug, Clone, Serialize)]
pub struct FileRiskSnapshot {
    pub path: String,
    pub risk: String,
    pub risk_reason: String,
    pub summary: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct AiSnapshot {
    pub fresh: bool,
    pub stale_reason: Option<String>,
    pub summary_markdown: Option<String>,
    pub agent_summaries: std::collections::HashMap<String, String>,
    pub high: usize,
    pub med: usize,
    pub low: usize,
    pub local_comment_count: usize,
    pub github_comment_count: usize,
    pub comments: usize,
    pub questions: usize,
    pub notes: usize,
    pub unpushed: usize,
    pub threads: Vec<ThreadSnapshot>,
    pub findings: Vec<FlatFinding>,
    #[serde(default)]
    pub arbiter_dropped: usize,
    #[serde(default)]
    pub arbiter_merged: usize,
    #[serde(default)]
    pub arbiter_unmatched: usize,
    #[serde(default)]
    pub arbiter_regraded: usize,
    #[serde(default)]
    pub file_risks: Vec<FileRiskSnapshot>,
    #[serde(default)]
    pub resolved_findings: Vec<FlatFinding>,
    #[serde(default)]
    pub dropped_findings: Vec<FlatFinding>,
    #[serde(default)]
    pub min_trust_default: String,
    pub review_created_at: Option<String>,
    pub review_diff_hash: Option<String>,
    pub has_review_json: bool,
    pub eligible_comment_count: usize,
    pub triage: Option<TriageSnapshot>,
    #[serde(default)]
    pub checklist: Option<ChecklistSnapshot>,
    pub diagrams: Vec<DiagramSnapshot>,
    #[serde(default)]
    pub diagram_presets: Vec<DiagramPresetSnapshot>,
}

#[derive(Debug, Clone, Serialize)]
pub struct DiagramPresetSnapshot {
    pub kind: String,
    pub label: String,
    pub description: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct DiagramSnapshot {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub prompt: String,
    pub mermaid: String,
    pub fresh: bool,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct TriagePriorityFileSnapshot {
    pub path: String,
    pub reason: String,
    pub risk: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ChecklistSnapshot {
    pub items: Vec<ChecklistItemSnapshot>,
    pub fresh: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct ChecklistItemSnapshot {
    pub id: String,
    pub text: String,
    pub category: String,
    pub checked: bool,
    pub related_findings: Vec<String>,
    pub related_files: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct TriageSnapshot {
    pub fresh: bool,
    pub first_impression: String,
    pub verdict_primary: String,
    pub experts: Vec<String>,
    pub rationale: String,
    pub confidence: String,
    pub priority_files: Vec<TriagePriorityFileSnapshot>,
    pub files_changed: u32,
    pub approx_risk: String,
    pub domains: Vec<String>,
    pub reach: String,
    pub reach_reason: String,
    pub touch_points: Vec<String>,
    pub guard: Option<TriageGuardSnapshot>,
    #[serde(default)]
    pub sensitive: Vec<TriageSensitiveReasonSnapshot>,
    pub created_at: String,
    pub diff_hash: String,
    pub review_update: Option<crate::triage_update::TriageReviewUpdateSnapshot>,
}

#[derive(Debug, Clone, Serialize)]
pub struct TriageSensitiveReasonSnapshot {
    pub kind: String,
    pub evidence: String,
    pub note: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct TriageGuardSnapshot {
    pub kind: String,
    pub name: String,
    pub evidence: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CheckSummary {
    pub name: String,
    pub status: String,
    pub conclusion: String,
    pub url: Option<String>,
    #[serde(default)]
    pub started_at: Option<String>,
    #[serde(default)]
    pub completed_at: Option<String>,
    #[serde(default)]
    pub duration_secs: Option<u64>,
    #[serde(default)]
    pub description: Option<String>,
}

impl From<er_engine::github::CheckRun> for CheckSummary {
    fn from(c: er_engine::github::CheckRun) -> Self {
        let duration_secs = c.duration_secs();
        Self {
            name: c.name,
            status: c.status,
            conclusion: c.conclusion,
            url: c.url,
            started_at: c.started_at,
            completed_at: c.completed_at,
            duration_secs,
            description: c.description,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GhReviewerSummary {
    pub reviewer: String,
    pub is_team: bool,
    pub requested: bool,
    pub state: Option<String>,
}

pub fn github_reviewers(
    overview: &er_engine::github::PrOverviewFull,
    reviews: &[er_engine::github::PrReview],
) -> Vec<GhReviewerSummary> {
    er_engine::github::pr_reviewers(&overview.author, &overview.review_requests, reviews)
        .into_iter()
        .map(|r| GhReviewerSummary {
            reviewer: r.reviewer,
            is_team: r.is_team,
            requested: r.requested,
            state: r.state,
        })
        .collect()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GhCommentSummary {
    pub author: String,
    pub body: String,
    pub created_at: String,
    pub url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GhReviewSummary {
    pub author: String,
    pub state: String,
    pub body: String,
    pub submitted_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GithubStatusSnapshot {
    pub owner: String,
    pub repo: String,
    pub number: u64,
    pub url: String,
    pub state: String,
    pub is_draft: bool,
    pub title: String,
    pub body: String,
    pub author: String,
    pub head_ref: String,
    pub base_ref: String,
    pub review_decision: Option<String>,
    pub mergeable: Option<String>,
    pub labels: Vec<String>,
    pub checks: Vec<CheckSummary>,
    pub comments_count: usize,
    pub reviews_count: usize,
    pub recent_comments: Vec<GhCommentSummary>,
    pub recent_reviews: Vec<GhReviewSummary>,
    pub last_updated: Option<String>,
    #[serde(default)]
    pub is_authored_by_me: bool,
    #[serde(default)]
    pub merge_state_status: Option<String>,
    #[serde(default)]
    pub head_oid: String,
    #[serde(default)]
    pub is_cross_repository: bool,
    #[serde(default)]
    pub auto_merge_method: Option<String>,
    #[serde(default)]
    pub head_branch_exists: Option<bool>,
    #[serde(default)]
    pub repo_merge: Option<RepoMergeSnapshot>,
    #[serde(default)]
    pub in_merge_queue: bool,
    #[serde(default)]
    pub base_has_merge_queue: bool,
    #[serde(default)]
    pub can_bypass_rules: bool,
    #[serde(default)]
    pub created_at: Option<String>,
    #[serde(default)]
    pub commit_count: usize,
    #[serde(default)]
    pub reviewers: Vec<GhReviewerSummary>,
    #[serde(skip)]
    pub fetch_ticket: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Hash)]
pub struct RepoMergeSnapshot {
    pub merge_commit_allowed: bool,
    pub squash_merge_allowed: bool,
    pub rebase_merge_allowed: bool,
    pub delete_branch_on_merge: bool,
    #[serde(default)]
    pub auto_merge_allowed: bool,
    pub viewer_permission: Option<String>,
}

impl From<er_engine::gh_pr_actions::RepoMergeSettings> for RepoMergeSnapshot {
    fn from(s: er_engine::gh_pr_actions::RepoMergeSettings) -> Self {
        Self {
            merge_commit_allowed: s.merge_commit_allowed,
            squash_merge_allowed: s.squash_merge_allowed,
            rebase_merge_allowed: s.rebase_merge_allowed,
            delete_branch_on_merge: s.delete_branch_on_merge,
            auto_merge_allowed: s.auto_merge_allowed,
            viewer_permission: s.viewer_permission,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct StackSnapshot {
    pub trunk: String,
    pub layers: Vec<StackLayerSnapshot>,
    pub position: Option<usize>,
    pub size: usize,
    pub unavailable: Option<String>,
    #[serde(default)]
    pub retryable: bool,
    #[serde(default)]
    pub loading: bool,
    #[serde(default)]
    pub likely_stacked: bool,
}

const TRUNK_BRANCHES: [&str; 4] = ["main", "master", "develop", "dev"];

fn branch_in_pr_stack(
    branch: &str,
    remote: Option<&str>,
    cache: &HashMap<String, Vec<PrInfo>>,
) -> bool {
    if branch.is_empty() || TRUNK_BRANCHES.contains(&branch) {
        return false;
    }
    cache
        .iter()
        .filter(|(slug, _)| remote.is_none_or(|r| r.eq_ignore_ascii_case(slug)))
        .any(|(_, prs)| {
            let open = || prs.iter().filter(|p| p.state == "OPEN");
            let based_on_this = open().any(|p| p.base_ref == branch);
            let this_on_a_pr = open().filter(|p| p.head_ref == branch).any(|own| {
                !TRUNK_BRANCHES.contains(&own.base_ref.as_str())
                    && open().any(|p| p.head_ref == own.base_ref)
            });
            based_on_this || this_on_a_pr
        })
}

#[derive(Debug, Clone, Serialize)]
pub struct StackLayerSnapshot {
    pub branch: String,
    pub pr_number: Option<u64>,
    pub pr_url: Option<String>,
    pub state: String,
    pub is_current: bool,
    pub enabled: bool,
    pub needs_rebase: bool,
}

fn snapshot_stack(tab: &TabState) -> Option<StackSnapshot> {
    snapshot_stack_state(tab.stack_source().is_some(), &tab.stack)
}

fn snapshot_stack_state(eligible: bool, state: &StackState) -> Option<StackSnapshot> {
    if !eligible {
        return None;
    }

    let loading = state.loading;
    let Some(info) = state.info.as_ref() else {
        return Some(StackSnapshot {
            trunk: String::new(),
            layers: Vec::new(),
            position: None,
            size: 0,
            unavailable: None,
            retryable: false,
            loading,
            likely_stacked: false,
        });
    };

    match info {
        er_engine::gh_stack::StackInfo::Unavailable(reason) => Some(StackSnapshot {
            trunk: String::new(),
            layers: Vec::new(),
            position: None,
            size: 0,
            unavailable: Some(reason.clone()),
            retryable: false,
            loading,
            likely_stacked: false,
        }),
        er_engine::gh_stack::StackInfo::Failed(reason) => Some(StackSnapshot {
            trunk: String::new(),
            layers: Vec::new(),
            position: None,
            size: 0,
            unavailable: Some(reason.clone()),
            retryable: true,
            loading,
            likely_stacked: false,
        }),
        er_engine::gh_stack::StackInfo::Stack(stack) => Some(StackSnapshot {
            trunk: stack.trunk.clone(),
            layers: stack
                .entries
                .iter()
                .map(|entry| StackLayerSnapshot {
                    branch: entry.branch.clone(),
                    pr_number: entry.pr_number,
                    pr_url: entry.pr_url.clone(),
                    state: entry.status_label(),
                    is_current: entry.is_current,
                    enabled: entry.is_openable(),
                    needs_rebase: entry.needs_rebase,
                })
                .collect(),
            position: stack
                .entries
                .iter()
                .position(|entry| entry.is_current)
                .map(|index| index + 1),
            size: stack.entries.len(),
            unavailable: None,
            retryable: false,
            loading,
            likely_stacked: false,
        }),
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct PrSnapshot {
    pub number: u64,
    pub title: String,
    pub state: String,
    pub base: String,
    pub head: String,
    pub url: String,
    pub author: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct WorktreeSnapshot {
    pub path: String,
    pub branch: String,
    pub is_current: bool,
    pub is_pr: bool,
    pub pr_number: Option<u64>,
    pub is_merged: bool,
    #[serde(default)]
    pub remote: Option<String>,
}

fn default_thread_side() -> String {
    "RIGHT".to_string()
}

const fn severity_str(r: RiskLevel) -> &'static str {
    match r {
        RiskLevel::High => "high",
        RiskLevel::Medium => "med",
        RiskLevel::Low | RiskLevel::Info => "low",
    }
}

const fn risk_sort_ord(r: RiskLevel) -> u8 {
    match r {
        RiskLevel::High => 0,
        RiskLevel::Medium => 1,
        RiskLevel::Low => 2,
        RiskLevel::Info => 3,
    }
}

fn build_file_risks(review: &er_engine::ai::ErReview) -> Vec<FileRiskSnapshot> {
    let mut entries: Vec<_> = review.files.iter().collect();
    entries.sort_by(|(pa, fa), (pb, fb)| {
        risk_sort_ord(fa.risk)
            .cmp(&risk_sort_ord(fb.risk))
            .then_with(|| pa.cmp(pb))
    });
    entries
        .into_iter()
        .map(|(path, fr)| FileRiskSnapshot {
            path: path.clone(),
            risk: severity_str(fr.risk).to_string(),
            risk_reason: fr.risk_reason.clone(),
            summary: fr.summary.clone(),
        })
        .collect()
}

fn comment_ref_to_thread(
    c: &CommentRef<'_>,
    file: &str,
    _hunk_idx: usize,
    tab: &TabState,
    pending: Option<&PendingAiReplies>,
) -> ThreadSnapshot {
    let kind = match c.comment_type() {
        er_engine::ai::CommentType::Question => "question",
        er_engine::ai::CommentType::Note => "note",
        er_engine::ai::CommentType::GitHubComment => "comment",
    };
    let source = match c {
        CommentRef::GitHubComment(gc) => gc.source.clone(),
        _ => "local".to_string(),
    };
    let line = match c {
        CommentRef::Question(q) | CommentRef::Note(q) => q.line_start.unwrap_or(0),
        CommentRef::GitHubComment(gc) => gc.line_start.unwrap_or(0),
        CommentRef::Legacy(lc) => lc.line_start.unwrap_or(0),
    };
    let line_end = c.line_end();
    let side = c
        .side()
        .map(str::to_string)
        .unwrap_or_else(default_thread_side);
    let author_kind = if c.author() == "You" { "you" } else { "human" };
    ThreadSnapshot {
        id: c.id().to_string(),
        kind: kind.to_string(),
        file: file.to_string(),
        line,
        line_end,
        side,
        source,
        synced: c.is_synced(),
        stale: match c {
            CommentRef::Question(q) | CommentRef::Note(q) => q.stale,
            CommentRef::GitHubComment(gc) => gc.stale || gc.outdated,
            CommentRef::Legacy(_) => false,
        },
        resolved: c.is_resolved(),
        root: ThreadMessage {
            id: c.id().to_string(),
            author: c.author().to_string(),
            kind: author_kind.to_string(),
            timestamp: c.timestamp().to_string(),
            body_markdown: c.text().to_string(),
            origin: None,
            source: None,
            synced: None,
            editable: None,
            deletable: None,
            ai_action: None,
        },
        replies: build_replies(c, tab, pending),
        promoted_to: match c {
            CommentRef::Question(q) | CommentRef::Note(q) => q.promoted_to.clone(),
            _ => None,
        },
    }
}

fn display_author(raw: &str) -> String {
    if raw.is_empty() {
        "You".to_string()
    } else {
        raw.to_string()
    }
}

fn reply_kind(author: &str) -> &'static str {
    if author == "You" {
        "you"
    } else if author == "ai" {
        "ai"
    } else {
        "human"
    }
}

fn build_replies(
    root: &CommentRef<'_>,
    tab: &TabState,
    pending: Option<&PendingAiReplies>,
) -> Vec<ThreadMessage> {
    let root_id = root.id();
    let mut replies: Vec<ThreadMessage> = Vec::new();

    if let Some(qs) = &tab.ai.questions {
        for q in &qs.questions {
            if q.in_reply_to.as_deref() == Some(root_id) {
                let author = display_author(&q.author);
                let kind = reply_kind(&author);
                replies.push(ThreadMessage {
                    id: q.id.clone(),
                    author,
                    kind: kind.to_string(),
                    timestamp: q.timestamp.clone(),
                    body_markdown: q.text.clone(),
                    origin: Some("thread_reply".to_string()),
                    source: Some("question".to_string()),
                    synced: None,
                    editable: Some(kind == "you"),
                    deletable: Some(true),
                    ai_action: q.ai_action.clone(),
                });
            }
        }
    }
    if let Some(ns) = &tab.ai.notes {
        for n in &ns.notes {
            if n.in_reply_to.as_deref() == Some(root_id) {
                let author = display_author(&n.author);
                let kind = reply_kind(&author);
                replies.push(ThreadMessage {
                    id: n.id.clone(),
                    author,
                    kind: kind.to_string(),
                    timestamp: n.timestamp.clone(),
                    body_markdown: n.text.clone(),
                    origin: Some("thread_reply".to_string()),
                    source: Some("note".to_string()),
                    synced: None,
                    editable: Some(kind == "you"),
                    deletable: Some(true),
                    ai_action: n.ai_action.clone(),
                });
            }
        }
    }
    if let Some(gc) = &tab.ai.github_comments {
        for c in &gc.comments {
            if c.in_reply_to.as_deref() == Some(root_id) {
                let author = display_author(&c.author);
                let kind = reply_kind(&author);
                replies.push(ThreadMessage {
                    id: c.id.clone(),
                    author,
                    kind: kind.to_string(),
                    timestamp: c.timestamp.clone(),
                    body_markdown: c.comment.clone(),
                    origin: Some("thread_reply".to_string()),
                    source: Some(c.source.clone()),
                    synced: Some(c.synced),
                    editable: Some(kind == "you"),
                    deletable: Some(true),
                    ai_action: None,
                });
            }
        }
    }

    replies.sort_by(|a, b| a.timestamp.cmp(&b.timestamp));

    let in_flight = pending.and_then(|pmap| pmap.lock().ok()?.get(root.id()).copied());
    if let Some(reply) = in_flight {
        replies.push(ThreadMessage {
            id: String::new(),
            author: "ai".to_string(),
            kind: "ai".to_string(),
            timestamp: String::new(),
            body_markdown: "…thinking".to_string(),
            origin: Some("thread_reply".to_string()),
            source: None,
            synced: None,
            editable: None,
            deletable: None,
            ai_action: reply.ai_action.map(str::to_string),
        });
    }

    replies
}

pub type PrCache = Arc<Mutex<HashMap<String, Vec<PrInfo>>>>;
pub type GhUser = Arc<Mutex<Option<String>>>;
pub type BranchBaseRemoteOid = Arc<Mutex<HashMap<String, String>>>;

pub type GhStatusCache = Arc<Mutex<HashMap<(String, String, u64), GithubStatusSnapshot>>>;

pub type PendingAiReplies = Arc<Mutex<HashMap<String, PendingAiReply>>>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PendingAiReply {
    pub started_at_ms: u64,
    pub ai_action: Option<&'static str>,
}

#[derive(Clone, Default)]
pub struct ProjectMeta {
    pub current_branch: String,
    pub base_branch: String,
    pub local_branches: Vec<BranchInfo>,
    pub auto_branches: Vec<BranchInfo>,
}

pub type MetaCache = std::sync::Arc<Mutex<HashMap<String, ProjectMeta>>>;

pub fn refresh_meta_cache(active_root: &str, cache: &MetaCache) -> bool {
    refresh_meta_cache_filtered(active_root, cache, None)
}

pub fn refresh_meta_cache_for_project(project_id: &str, cache: &MetaCache) -> bool {
    refresh_meta_cache_filtered("", cache, Some(project_id))
}

pub fn meta_cache_fingerprint(cache: &MetaCache) -> u64 {
    use std::hash::Hash;
    let Ok(g) = cache.lock() else {
        return 0;
    };
    let mut h = std::collections::hash_map::DefaultHasher::new();
    g.len().hash(&mut h);
    for (id, m) in g.iter() {
        id.hash(&mut h);
        m.current_branch.hash(&mut h);
        m.local_branches.len().hash(&mut h);
        m.auto_branches.len().hash(&mut h);
    }
    crate::profile_log::finish_hash(h)
}

fn refresh_meta_cache_filtered(
    active_root: &str,
    cache: &MetaCache,
    only_project_id: Option<&str>,
) -> bool {
    let t0 = std::time::Instant::now();
    let fp_before = meta_cache_fingerprint(cache);
    let file = projects::load();
    let updates: Vec<(String, ProjectMeta)> = file
        .projects
        .iter()
        .filter(|p| !p.root_path.is_empty())
        .filter(|p| only_project_id.is_none_or(|id| p.id == id))
        .map(|p| {
            let current_branch = detect_current_branch(&p.root_path);
            let base_branch = detect_base_branch(&p.root_path);
            let raw_worktrees = er_engine::git::list_worktrees(&p.root_path).unwrap_or_default();
            let local_branches = build_tracked_branches(
                &p.root_path,
                &base_branch,
                &current_branch,
                &p.tracked_branches,
                &p.dismissed_branches,
                &raw_worktrees,
            );
            let auto_branches = build_auto_branches(
                &p.root_path,
                &base_branch,
                &current_branch,
                &p.tracked_branches,
                &p.dismissed_branches,
                10,
                &raw_worktrees,
            );
            (
                p.id.clone(),
                ProjectMeta {
                    current_branch,
                    base_branch,
                    local_branches,
                    auto_branches,
                },
            )
        })
        .collect();
    let _ = active_root;
    if let Ok(mut g) = cache.lock() {
        if only_project_id.is_some() {
            for (id, meta) in updates {
                g.insert(id, meta);
            }
        } else {
            let mut next: HashMap<String, ProjectMeta> = HashMap::new();
            for (id, meta) in updates {
                next.insert(id, meta);
            }
            *g = next;
        }
    }
    let fp_after = meta_cache_fingerprint(cache);
    let projects_count = file
        .projects
        .iter()
        .filter(|p| !p.root_path.is_empty())
        .filter(|p| only_project_id.is_none_or(|id| p.id == id))
        .count();
    crate::profile_log::profile_log(
        "meta_refresh",
        &[
            ("refresh_ms", t0.elapsed().as_millis().to_string()),
            ("projects", projects_count.to_string()),
            (
                "changed",
                if fp_before != fp_after {
                    "1".to_string()
                } else {
                    "0".to_string()
                },
            ),
            (
                "full_sweep",
                if only_project_id.is_none() {
                    "1".to_string()
                } else {
                    "0".to_string()
                },
            ),
        ],
    );
    fp_before != fp_after
}

type PrFingerprintEntry<'a> = (&'a String, usize, Vec<(u64, &'a str)>);

pub fn pr_cache_fingerprint(
    pr_cache: Option<&PrCache>,
    pr_cache_fetched_at: Option<&PrCacheFetchedAt>,
) -> u64 {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::Hash;

    let mut h = DefaultHasher::new();
    if let Some(cache) = pr_cache.and_then(|m| m.lock().ok()) {
        let mut entries: Vec<PrFingerprintEntry<'_>> = cache
            .iter()
            .map(|(k, v)| {
                (
                    k,
                    v.len(),
                    v.iter().map(|p| (p.number, p.head_oid.as_str())).collect(),
                )
            })
            .collect();
        entries.sort_by(|a, b| a.0.cmp(b.0));
        for (k, n, mut oids) in entries {
            k.hash(&mut h);
            n.hash(&mut h);
            oids.sort_by_key(|(number, _)| *number);
            for (number, head_oid) in oids {
                number.hash(&mut h);
                head_oid.hash(&mut h);
            }
        }
    }
    if let Some(fetched) = pr_cache_fetched_at.and_then(|m| m.lock().ok()) {
        let mut entries: Vec<(&String, u64)> = fetched.iter().map(|(k, v)| (k, *v)).collect();
        entries.sort_by(|a, b| a.0.cmp(b.0));
        for (k, ts) in entries {
            k.hash(&mut h);
            ts.hash(&mut h);
        }
    }
    crate::profile_log::finish_hash(h)
}

fn finding_is_escalated(
    ai: &er_engine::ai::AiState,
    path: &str,
    finding: &er_engine::ai::Finding,
) -> bool {
    matches!(
        ai.arbiter_verdicts.get(&er_engine::ai::finding_key(
            path,
            finding.line_start,
            &finding.title
        )),
        Some((er_engine::ai::ArbiterRuling::Escalated, _))
    )
}

fn active_finding_count(ai: &er_engine::ai::AiState, file: Option<&str>) -> usize {
    let Some(review) = &ai.review else { return 0 };
    let files: Box<dyn Iterator<Item = (&String, &er_engine::ai::ErFileReview)> + '_> = match file {
        Some(file) => Box::new(review.files.get_key_value(file).into_iter()),
        None => Box::new(review.files.iter()),
    };
    let rows = files.flat_map(|(path, review)| {
        review.findings.iter().filter_map(move |finding| {
            (!finding.resolved && (finding.is_active() || finding_is_escalated(ai, path, finding)))
                .then_some((path.as_str(), finding))
        })
    });
    er_engine::ai::project_visible_findings(rows, &ai.arbiter_graded_keys).len()
}

pub fn build_file_snapshot(
    source_index: usize,
    f: &DiffFile,
    tab: &TabState,
    pending_ai: Option<&PendingAiReplies>,
    include_hunks: bool,
) -> FileSnapshot {
    build_file_snapshot_with_keys(source_index, f, tab, pending_ai, include_hunks, None)
}

fn build_file_snapshot_with_keys(
    source_index: usize,
    f: &DiffFile,
    tab: &TabState,
    pending_ai: Option<&PendingAiReplies>,
    include_hunks: bool,
    precomputed: Option<(u64, u64)>,
) -> FileSnapshot {
    let budget_omitted = !f.compacted && !include_hunks;
    let hunks = if include_hunks {
        build_hunks(f, tab, pending_ai)
    } else {
        vec![]
    };

    let finding_count = active_finding_count(&tab.ai, Some(&f.path));
    let comment_count = tab.ai.file_github_comment_count(&f.path);
    let question_count = tab.ai.file_question_count(&f.path);

    let risk = tab
        .ai
        .review
        .as_ref()
        .and_then(|r| r.files.get(&f.path))
        .map(|fr| severity_str(fr.risk).to_string());

    let declared = tab.risk_rules.resolve(&f.path);

    let (lines_key, delta_key) = match precomputed {
        Some(keys) => keys,
        None => {
            let lines_key = file_lines_key(f);
            let delta_key = file_delta_key(lines_key, &build_hunk_threads(f, tab, pending_ai));
            (lines_key, delta_key)
        }
    };

    FileSnapshot {
        preview_key: tab.file_preview_key(&f.path),
        path: f.path.clone(),
        status: status_str(&f.status),
        old_path: match &f.status {
            FileStatus::Renamed(old) | FileStatus::Copied(old) => Some(old.clone()),
            _ => None,
        },
        similarity: f.similarity,
        kind: tab.file_kinds.classify(&f.path).as_str(),
        additions: f.adds,
        deletions: f.dels,
        reviewed: tab.reviewed.contains_key(&f.path),
        compacted: f.compacted,
        risk,
        risk_tier: declared.tier.as_str(),
        risk_rule: declared.rule,
        finding_count,
        comment_count,
        question_count,
        is_lazy_stub: (tab.lazy_mode && f.hunks.is_empty() && !f.compacted && f.adds + f.dels > 0)
            || budget_omitted,
        hunks,
        source_index,
        cache_key: format!("{lines_key:016x}"),
        delta_key: format!("{delta_key:016x}"),
        hunks_omitted: false,
    }
}

fn build_tour_snapshot(tab: &TabState) -> TourSnapshot {
    let scope = tour_scope(tab);
    let Some(tour) = tab.ai.tour.as_ref().filter(|t| !t.pillars.is_empty()) else {
        return TourSnapshot {
            scope,
            ..TourSnapshot::default()
        };
    };

    let branch_scope = matches!(
        tab.mode,
        DiffMode::Branch | DiffMode::Tour | DiffMode::PrDiff
    );

    let make_file = |f: &er_engine::ai::TourFile| TourFileRef {
        path: f.path.clone(),
        reason: f.reason.clone(),
        finding_ids: f.finding_ids.clone(),
        related: f
            .related
            .iter()
            .map(|r| RelatedFileRef {
                path: r.path.clone(),
                kind: r.kind.clone(),
                reason: r.reason.clone(),
            })
            .collect(),
    };
    let count_reviewed = |files: &[TourFileRef]| {
        files
            .iter()
            .flat_map(|f| std::iter::once(&f.path).chain(f.related.iter().map(|r| &r.path)))
            .filter(|p| tab.reviewed.contains_key(p.as_str()))
            .count()
    };
    let count_total =
        |files: &[TourFileRef]| files.iter().map(|f| 1 + f.related.len()).sum::<usize>();

    let mut pillars: Vec<PillarSnapshot> = Vec::new();

    if branch_scope {
        let diff_paths: std::collections::HashSet<&str> =
            tab.files.iter().map(|f| f.path.as_str()).collect();
        let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
        for p in tour.ordered_pillars() {
            let mut files: Vec<TourFileRef> = Vec::new();
            for f in &p.files {
                if !diff_paths.contains(f.path.as_str()) || !seen.insert(f.path.clone()) {
                    continue;
                }
                let related: Vec<RelatedFileRef> = f
                    .related
                    .iter()
                    .filter(|r| diff_paths.contains(r.path.as_str()) && seen.insert(r.path.clone()))
                    .map(|r| RelatedFileRef {
                        path: r.path.clone(),
                        kind: r.kind.clone(),
                        reason: r.reason.clone(),
                    })
                    .collect();
                files.push(TourFileRef {
                    related,
                    ..make_file(f)
                });
            }
            if files.is_empty() {
                continue;
            }
            let reviewed_count = count_reviewed(&files);
            let total_count = count_total(&files);
            pillars.push(PillarSnapshot {
                id: p.id.clone(),
                title: p.title.clone(),
                description_markdown: p.description.clone(),
                summary_markdown: p.summary.clone(),
                importance: p.importance,
                foundation: p.foundation,
                files,
                reviewed_count,
                total_count,
            });
        }
        let other: Vec<TourFileRef> = tab
            .files
            .iter()
            .filter(|f| !seen.contains(&f.path))
            .map(|f| TourFileRef {
                path: f.path.clone(),
                reason: String::new(),
                finding_ids: Vec::new(),
                related: Vec::new(),
            })
            .collect();
        if !other.is_empty() {
            let reviewed_count = count_reviewed(&other);
            let total_count = count_total(&other);
            pillars.push(PillarSnapshot {
                id: "__other__".to_string(),
                title: "Other changes".to_string(),
                description_markdown: "Files not assigned to a tour pillar.".to_string(),
                summary_markdown: "Files not assigned to a tour pillar.".to_string(),
                importance: 0,
                foundation: false,
                files: other,
                reviewed_count,
                total_count,
            });
        }
    } else {
        for p in tour.ordered_pillars() {
            let files: Vec<TourFileRef> = p
                .files
                .iter()
                .map(|f| TourFileRef {
                    related: Vec::new(),
                    ..make_file(f)
                })
                .collect();
            let reviewed_count = count_reviewed(&files);
            let total_count = count_total(&files);
            pillars.push(PillarSnapshot {
                id: p.id.clone(),
                title: p.title.clone(),
                description_markdown: p.description.clone(),
                summary_markdown: p.summary.clone(),
                importance: p.importance,
                foundation: p.foundation,
                files,
                reviewed_count,
                total_count,
            });
        }
    }

    TourSnapshot {
        available: true,
        fresh: !tab.ai.tour_stale,
        scope,
        title: tour.title.clone(),
        overview_markdown: tour.overview.clone(),
        pillars,
        created_at: tour.created_at.clone(),
        diff_hash: tour.diff_hash.clone(),
    }
}

fn tour_scope(tab: &TabState) -> String {
    if tab.tour_context_is_pr() {
        "pr"
    } else {
        "branch"
    }
    .to_string()
}

pub(crate) fn other_bucket_dir(tab: &TabState) -> Option<(&'static str, String)> {
    if tab.is_remote() || tab.pr_number.is_none() {
        return None;
    }
    let on_pr = tab.tour_context_is_pr();
    if !matches!(
        tab.mode,
        DiffMode::PrDiff | DiffMode::Branch | DiffMode::Tour
    ) {
        return None;
    }
    let (view, dir) = if on_pr {
        ("branch", tab.branch_bucket_er_dir()?)
    } else {
        ("pr", tab.github_comments_dir())
    };
    (dir != tab.er_dir()).then_some((view, dir))
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct OtherBucketFacts {
    triage_hash: Option<String>,
    review_hash: Option<String>,
    finding_count: usize,
    tour: Option<(String, String, usize)>,
}

impl OtherBucketFacts {
    #[cfg(test)]
    fn read(dir: &str) -> Self {
        let overlay = er_engine::ai::arbiter_overlay_stamp(dir);
        Self::read_with_arbiter(dir, overlay.as_deref())
    }

    fn read_with_arbiter(dir: &str, overlay: Option<&[u8]>) -> Self {
        let ai = er_engine::ai::load_ai_state_with_arbiter(
            dir,
            &bucket_generation_hash(dir),
            None,
            overlay,
        );
        let tour = er_engine::ai::load_tour_sidecar(dir, "tour.json");
        Self {
            triage_hash: ai.triage.as_ref().map(|t| t.diff_hash.clone()),
            review_hash: ai.review.as_ref().map(|r| r.diff_hash.clone()),
            finding_count: active_finding_count(&ai, None),
            tour: tour.map(|t| (t.diff_hash, t.created_at, t.pillars.len())),
        }
    }
}

fn bucket_generation_hash(dir: &str) -> String {
    #[derive(serde::Deserialize)]
    struct HashOnly {
        diff_hash: String,
    }
    let review_hash = std::fs::read_to_string(std::path::Path::new(dir).join("review.json"))
        .ok()
        .and_then(|content| serde_json::from_str::<HashOnly>(&content).ok())
        .map(|review| review.diff_hash)
        .filter(|hash| !hash.is_empty());
    if let Some(hash) = review_hash {
        return hash;
    }
    let experts = er_engine::ai::load_expert_reviews(dir)
        .into_iter()
        .map(|e| (e.created_at, e.diff_hash));
    let professor = er_engine::ai::load_professor_review(dir).map(|p| (p.created_at, p.diff_hash));
    let triage = er_engine::ai::load_triage_review(dir).map(|t| (t.created_at, t.diff_hash));
    experts
        .chain(professor)
        .chain(triage)
        .filter(|(_, hash)| !hash.is_empty())
        .max_by(|a, b| a.0.cmp(&b.0))
        .map(|(_, hash)| hash)
        .unwrap_or_default()
}

fn summarize_other_bucket(
    view: &str,
    other: &OtherBucketFacts,
    shown_tour: Option<&er_engine::ai::ErTour>,
    active_hashes: &[&str],
) -> OtherBucketSnapshot {
    let matches = |hash: &str| !hash.is_empty() && active_hashes.contains(&hash);
    let tour_shared = match (&other.tour, shown_tour) {
        (Some((hash, created, _)), Some(shown)) => {
            *hash == shown.diff_hash && *created == shown.created_at
        }
        _ => false,
    };
    let same_diff = [&other.triage_hash, &other.review_hash]
        .into_iter()
        .flatten()
        .chain(other.tour.as_ref().map(|(hash, _, _)| hash))
        .any(|hash| matches(hash));
    OtherBucketSnapshot {
        view: view.to_string(),
        has_triage: other.triage_hash.is_some(),
        has_review: other.review_hash.is_some(),
        finding_count: other.finding_count,
        pillar_count: other.tour.as_ref().map_or(0, |(_, _, n)| *n),
        tour_shared,
        same_diff,
    }
}

fn other_bucket_facts_cached(dir: &str, overlay: Option<&[u8]>) -> OtherBucketFacts {
    type Key = (Option<std::time::SystemTime>, Option<Vec<u8>>);
    static CACHE: std::sync::LazyLock<Mutex<HashMap<String, (Key, OtherBucketFacts)>>> =
        std::sync::LazyLock::new(|| Mutex::new(HashMap::new()));
    let key: Key = (
        er_engine::ai::latest_er_mtime(dir),
        overlay.map(<[u8]>::to_vec),
    );
    if let Some((_, facts)) = CACHE
        .lock()
        .ok()
        .and_then(|c| c.get(dir).filter(|(k, _)| *k == key).cloned())
    {
        return facts;
    }
    let facts = OtherBucketFacts::read_with_arbiter(dir, key.1.as_deref());
    if let Ok(mut cache) = CACHE.lock() {
        if cache.len() > 32 {
            cache.clear();
        }
        cache.insert(dir.to_string(), (key, facts.clone()));
    }
    facts
}

#[expect(
    clippy::option_option,
    reason = "distinguishes an absent captured overlay from no capture"
)]
fn build_other_bucket_snapshot(
    tab: &TabState,
    captured: Option<Option<&[u8]>>,
) -> Option<OtherBucketSnapshot> {
    let (view, dir) = other_bucket_dir(tab)?;
    let live;
    let overlay = match captured {
        Some(stamp) => stamp,
        None => {
            live = er_engine::ai::arbiter_overlay_stamp(&dir);
            live.as_deref()
        }
    };
    let active_hashes = [tab.branch_diff_hash.as_str(), tab.diff_hash.as_str()];
    Some(summarize_other_bucket(
        view,
        &other_bucket_facts_cached(&dir, overlay),
        tab.ai.tour.as_ref(),
        &active_hashes,
    ))
}

#[derive(Clone, Copy, Default)]
pub struct SnapshotSources<'a> {
    pub other_bucket_arbiter: Option<Option<&'a [u8]>>,
    pub pr_cache: Option<&'a PrCache>,
    pub pr_cache_fetched_at: Option<&'a PrCacheFetchedAt>,
    pub meta_cache: Option<&'a MetaCache>,
    pub gh_user: Option<&'a GhUser>,
    pub pending_ai: Option<&'a PendingAiReplies>,
    pub gh_status_cache: Option<&'a GhStatusCache>,
    pub loading: Option<&'a LoadingState>,
    pub watch_status: Option<&'a WatchStatusState>,
    pub inbox: Option<&'a InboxHandle>,
    pub sent_files: Option<&'a SentFilesHandle>,
    pub branch_base_remote_oid: Option<&'a BranchBaseRemoteOid>,
}

pub fn build_snapshot_with_delta(app: &App, sources: &SnapshotSources<'_>) -> AppSnapshot {
    build_snapshot_inner(app, sources, false)
}

pub fn build_chrome_snapshot(app: &App, sources: &SnapshotSources<'_>) -> AppSnapshot {
    build_snapshot_inner(
        app,
        &SnapshotSources {
            sent_files: None,
            ..*sources
        },
        true,
    )
}

fn build_snapshot_inner(
    app: &App,
    sources: &SnapshotSources<'_>,
    chrome_only: bool,
) -> AppSnapshot {
    let SnapshotSources {
        other_bucket_arbiter,
        pr_cache,
        pr_cache_fetched_at,
        meta_cache,
        gh_user,
        pending_ai,
        gh_status_cache,
        loading,
        watch_status,
        inbox,
        sent_files,
        branch_base_remote_oid,
    } = *sources;
    let t0 = std::time::Instant::now();
    let tab = app.tab();
    let review_bucket_er_dir = tab.er_dir();
    let review_flow = ReviewFlowSnapshot::from_app(app, &review_bucket_er_dir);

    let mode = mode_str(tab.mode);

    let input_mode = match &app.input_mode {
        InputMode::Normal => "normal",
        InputMode::Search => "search",
        InputMode::Comment => "comment",
        InputMode::Filter => "filter",
        InputMode::Commit => "commit",
        InputMode::Confirm(_) => "confirm",
        InputMode::RemoteUrl => "remoteurl",
        InputMode::BaseBranch => "basebranch",
    };

    let (reviewed_count, total_count) = tab.active_reviewed_count();
    let active_selected = tab.active_selected_file_index();

    let visible = tab.visible_files();
    let mut diff_line_budget = std::env::var("ER_DESKTOP_SNAPSHOT_LINE_BUDGET")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(SNAPSHOT_DIFF_LINE_BUDGET);
    let mut sent_guard = if chrome_only || matches!(tab.mode, DiffMode::History) {
        None
    } else {
        sent_files.and_then(|h| h.lock().ok())
    };
    if let Some(guard) = sent_guard.as_mut() {
        let token = snapshot_view_token(app, tab, mode);
        guard.activate(token);
    }
    let files: Vec<FileSnapshot> = if chrome_only {
        Vec::new()
    } else {
        visible
            .iter()
            .map(|(source_index, f)| {
                let source_index = *source_index;

                if let Some(guard) = sent_guard.as_mut() {
                    if !f.compacted && !f.hunks.is_empty() {
                        let lines_key = file_lines_key(f);
                        let delta_key =
                            file_delta_key(lines_key, &build_hunk_threads(f, tab, pending_ai));
                        let token = snapshot_view_token(app, tab, mode);
                        if guard.views.get(&token).and_then(|m| m.get(&f.path)) == Some(&delta_key)
                        {
                            let mut snap = build_file_snapshot_with_keys(
                                source_index,
                                f,
                                tab,
                                pending_ai,
                                false,
                                Some((lines_key, delta_key)),
                            );
                            snap.is_lazy_stub = false;
                            snap.hunks_omitted = true;
                            return snap;
                        }
                    }
                }

                let line_count = f.hunks.iter().map(|h| h.lines.len()).sum::<usize>();
                let is_large = f.adds + f.dels > tab.compaction_config.max_lines_before_compact;
                let include_hunks = !f.compacted
                    && (!is_large || source_index == active_selected || diff_line_budget > 0);
                if include_hunks && is_large {
                    diff_line_budget = diff_line_budget.saturating_sub(line_count);
                }
                let snap = build_file_snapshot(source_index, f, tab, pending_ai, include_hunks);
                if let Some(guard) = sent_guard.as_mut() {
                    let token = snapshot_view_token(app, tab, mode);
                    let keys = guard.activate(token);
                    if include_hunks && !snap.hunks.is_empty() {
                        if let Ok(key) = u64::from_str_radix(&snap.delta_key, 16) {
                            keys.insert(snap.path.clone(), key);
                        }
                    } else {
                        keys.remove(&snap.path);
                    }
                }
                snap
            })
            .collect()
    };

    let selected_file = visible
        .iter()
        .position(|(idx, _)| *idx == active_selected)
        .unwrap_or(0);

    let filter_suggestions: Vec<FilterSuggestionSnapshot> = {
        use er_engine::app::filter::FILTER_PRESETS;
        let mut out: Vec<FilterSuggestionSnapshot> = tab
            .kind_file_counts()
            .into_iter()
            .map(|(kind, files)| {
                let name = match kind {
                    er_engine::git::FileKind::Production => "code",
                    other => other.as_str(),
                };
                FilterSuggestionSnapshot {
                    kind: "kind".to_string(),
                    name: name.to_string(),
                    expr: format!("kind:{name}"),
                    files: Some(files),
                }
            })
            .collect();
        out.extend(FILTER_PRESETS.iter().map(|p| FilterSuggestionSnapshot {
            kind: "preset".to_string(),
            name: p.name.to_string(),
            expr: p.expr.to_string(),
            files: None,
        }));
        for expr in &tab.filter_history {
            out.push(FilterSuggestionSnapshot {
                kind: "history".to_string(),
                name: expr.clone(),
                expr: expr.clone(),
                files: None,
            });
        }
        out
    };

    let ai = if chrome_only {
        empty_ai_snapshot()
    } else {
        build_ai_snapshot(tab, pending_ai)
    };
    let pr = if chrome_only {
        None
    } else {
        build_pr_snapshot(tab)
    };
    let commits = if chrome_only {
        Vec::new()
    } else {
        build_commits_snapshot(tab)
    };
    let selected_commit_sha = if !chrome_only && matches!(tab.mode, DiffMode::History) {
        tab.history
            .as_ref()
            .and_then(|h| h.commits.get(h.selected_commit))
            .map(|c| c.hash.clone())
    } else {
        None
    };

    let active_tab = app.active_tab;
    let pr_cache_guard = pr_cache.and_then(|pc| pc.lock().ok());
    let mut tabs: Vec<TabSummary> = app
        .tabs
        .iter()
        .enumerate()
        .map(|(i, t)| {
            let kind = if t.is_remote() {
                "remote_pr"
            } else if t.is_local_branch_view() {
                "local_branch"
            } else {
                "working"
            };
            TabSummary {
                idx: i,
                label: t.tab_name(),
                kind: kind.to_string(),
                branch: t.local_branch_view.clone(),
                pr_number: t.pr_number,
                remote: t.remote_repo.clone(),
                repo_root: t.repo_root.clone(),
                is_active: i == active_tab,
                change_token: t.branch_diff_hash.clone(),
                stale: i != active_tab && pr_tab_is_stale(t, pr_cache_guard.as_deref()),
            }
        })
        .collect();
    drop(pr_cache_guard);

    let filter = if tab.filter_expr.is_empty() {
        None
    } else {
        Some(tab.filter_expr.clone())
    };

    let ui_annotations: Vec<UiAnnotationSnapshot> = if chrome_only {
        Vec::new()
    } else {
        load_ui_annotations_cached(&tab.comments_dir())
            .into_iter()
            .map(|a| UiAnnotationSnapshot {
                id: a.id,
                url: a.url,
                selector: a.selector,
                box_x: a.box_x,
                box_y: a.box_y,
                box_w: a.box_w,
                box_h: a.box_h,
                viewport_w: a.viewport_w,
                viewport_h: a.viewport_h,
                text: a.text,
                timestamp: a.timestamp,
                author: a.author,
                screenshot_path: a.screenshot_path,
                stale: a.stale,
                element_context: a.element_context,
                dom_context: a.dom_context,
            })
            .collect()
    };

    let github = pr_cache
        .and_then(|pc| pc.lock().ok())
        .and_then(|cache| resolve_github_status_key(tab, &cache))
        .and_then(|key| {
            gh_status_cache
                .and_then(|c| c.lock().ok())
                .and_then(|g| g.get(&key).cloned())
        })
        .map(|mut status| {
            if let Some(login) = gh_user.and_then(|g| g.lock().ok().and_then(|v| v.clone())) {
                status.is_authored_by_me = status.author.eq_ignore_ascii_case(&login);
            }
            status
        });

    let (branch, base) = {
        let guard = pr_cache.and_then(|pc| pc.lock().ok());
        let cached = guard.as_ref().and_then(|cache| pr_info_for_tab(tab, cache));
        resolve_context_identity(tab, github.as_ref(), cached)
    };

    let detected_pr_number: Option<u64> = if let Some(n) = tab.pr_number {
        Some(n)
    } else if tab.is_remote() {
        None
    } else {
        let branch = tab
            .local_branch_view
            .as_deref()
            .unwrap_or(&tab.current_branch);
        pr_cache.and_then(|pc| pc.lock().ok()).and_then(|cache| {
            cache
                .values()
                .flat_map(|prs| prs.iter())
                .filter(|p| p.head_ref == branch)
                .min_by_key(|p| if p.state == "OPEN" { 0 } else { 1 })
                .map(|p| p.number)
        })
    };

    let cached_pr_head = {
        let guard = pr_cache.and_then(|pc| pc.lock().ok());
        tab_pr_head_oid(tab, detected_pr_number, guard.as_deref())
    };
    let diff_stale: Option<DiffStaleSnapshot> = {
        let pr_showing =
            tab.pr_number.is_some() || tab.is_remote() || matches!(tab.mode, DiffMode::PrDiff);
        if pr_showing {
            compute_oid_staleness(
                cached_pr_head.as_deref(),
                tab.last_diff_head_oid.as_deref(),
                "pr_head",
                "PR head updated on origin — Sync to refresh",
            )
        } else if tab.shows_branch_base_diff() {
            let base_short = tab.base_branch.trim_start_matches("origin/");
            let key = format!("{}\u{0}{}", tab.repo_root, base_short);
            let latest = branch_base_remote_oid
                .and_then(|c| c.lock().ok())
                .and_then(|cache| cache.get(&key).cloned());
            let used = er_engine::github::rev_parse_oid(&tab.repo_root, &tab.base_branch);
            compute_oid_staleness(
                latest.as_deref(),
                used.as_deref(),
                "base",
                &format!("{base_short} has new commits on origin — Sync to refresh"),
            )
        } else {
            None
        }
    };
    let diff_stale = diff_stale.map(|mut stale| {
        if !tab.is_remote() {
            stale.commits_behind =
                commits_behind_cached(&tab.repo_root, &stale.built_from_oid, &stale.latest_oid);
        }
        stale
    });
    if let Some(summary) = tabs.get_mut(active_tab) {
        summary.stale = diff_stale.is_some();
    }

    let (unstaged_stat, staged_stat) = if !chrome_only
        && !tab.is_remote()
        && (tab.local_branch_view.is_none() || tab.local_branch_checkout_root.is_some())
    {
        let stat = |staged| {
            let (files, additions, deletions) =
                er_engine::git::diff_shortstat(&tab.repo_root, staged);
            ScopeStat {
                files,
                additions,
                deletions,
            }
        };
        (stat(false), stat(true))
    } else {
        (ScopeStat::default(), ScopeStat::default())
    };

    let local_branch_divergence = cached_pr_head.as_deref().and_then(|pr_head| {
        local_branch_divergence_for(tab, pr_head, (!chrome_only).then_some(&unstaged_stat))
    });

    let (inbox_items, inbox_unread_count, inbox_last_refresh_ms) =
        snapshot_inbox(inbox, &app.config.inbox);

    let stack = snapshot_stack(tab).map(|mut s| {
        let branch = tab
            .local_branch_view
            .as_deref()
            .unwrap_or(&tab.current_branch);
        s.likely_stacked = pr_cache
            .and_then(|pc| pc.lock().ok())
            .is_some_and(|cache| branch_in_pr_stack(branch, tab.remote_repo.as_deref(), &cache));
        s
    });

    let out = AppSnapshot {
        preview_context_key: tab.preview_context_key(),
        review_bucket_er_dir,
        review_flow,
        mode: mode.to_string(),
        branch,
        base,
        input_mode: input_mode.to_string(),
        files,
        selected_file,
        current_hunk: Some(tab.current_hunk),
        filter,
        reviewed_count,
        total_count,
        diff_stats: DiffLineStatsSnapshot::from(&tab.diff_line_stats()),
        ai,
        pr,
        panels: Panels {
            left: app.panels_visible.left,
            tree: app.panels_visible.tree,
            right: app.panels_visible.right,
        },
        theme: app.config.display.theme.clone(),
        features: FeatureFlagsSnapshot::from(&app.config.features),
        display: DisplayConfigSnapshot::from(&app.config.display),
        watch_active: {
            let ws = watch_status
                .and_then(|w| w.lock().ok().map(|g| g.clone()))
                .unwrap_or_default();
            ws.active || app.watching
        },
        watch_status: watch_status
            .and_then(|w| w.lock().ok().map(|g| g.clone()))
            .unwrap_or_default(),
        worktrees: if chrome_only {
            Vec::new()
        } else {
            build_worktrees(&tab.repo_root, &tab.base_branch, &tab.repo_root)
        },
        projects: build_projects(tab, pr_cache, pr_cache_fetched_at, meta_cache, gh_user),
        notification: app.notification.clone(),
        config_load_error: app.config_load_error.clone(),
        local_branch: tab.local_branch_view.clone(),
        local_branch_checked_out: tab.local_branch_checkout_root.is_some(),
        unstaged_stat,
        staged_stat,
        tabs,
        active_tab,
        ui_annotations,
        browser: browser_snapshot_from_tab(tab),
        github,
        stack,
        detected_pr_number,
        diff_stale,
        pr_diff_head_oid: pr_diff_head_oid(tab),
        local_branch_divergence,
        bg_loading: loading
            .and_then(|l| l.lock().ok().map(|g| g.clone()))
            .unwrap_or_default(),
        agent_commands: build_agent_commands(app, tab),
        agent_log: build_agent_log(tab),
        active_ai_label: app.active_ai_selection_label(),
        active_ai_provider_label: app.active_ai_provider_label(),
        active_ai_model_label: app.active_ai_model_label(),
        active_ai_effort: app.current_ai_effort.clone(),
        filter_suggestions,
        commits,
        selected_commit_sha,
        background_tasks: app
            .background_task_snapshots()
            .into_iter()
            .map(|t| BackgroundTaskSnapshotWire {
                recent_log: t
                    .recent_log
                    .iter()
                    .map(|e| AgentLogSnapshot {
                        command_name: e.command_name.to_string(),
                        source: match &e.source {
                            AgentLogSource::Stdout => "stdout".to_string(),
                            AgentLogSource::Stderr => "stderr".to_string(),
                            AgentLogSource::Status => "status".to_string(),
                        },
                        text: e.text.clone(),
                    })
                    .collect(),
                debug_log_path: None,
                id: t.id,
                kind: t.kind,
                label: t.label,
                target_label: t.target_label,
                scope: t.scope,
                repo_root: t.repo_root,
                branch_label: t.branch_label,
                pr_number: t.pr_number,
                remote_repo: t.remote_repo,
                status: t.status,
                error: t.error,
                started_at_ms: t.started_at_ms,
                finished_at_ms: t.finished_at_ms,
            })
            .collect(),
        inbox_items,
        inbox_unread_count,
        inbox_last_refresh_ms,
        arena_enabled: true,
        active_arena_run: app.active_arena_run(),
        arena_runs: {
            let branch = app.arena_branch_ref();
            app.arena_list_summaries(Some(&branch)).unwrap_or_default()
        },
        tour: build_tour_snapshot(tab),
        other_bucket: if chrome_only {
            None
        } else {
            build_other_bucket_snapshot(tab, other_bucket_arbiter)
        },
        background_arena_runs: app.background_arena_runs(),
        app_version: env!("CARGO_PKG_VERSION").to_string(),
    };
    if crate::profile_log::profile_enabled() {
        let total_lines: usize = out
            .files
            .iter()
            .flat_map(|f| f.hunks.iter())
            .map(|h| h.lines.len())
            .sum();
        let max_file_lines: usize = out
            .files
            .iter()
            .map(|f| f.hunks.iter().map(|h| h.lines.len()).sum::<usize>())
            .max()
            .unwrap_or(0);
        let budget_omitted = out
            .files
            .iter()
            .filter(|f| f.is_lazy_stub && !f.compacted)
            .count();
        let rendered_hunks = out.files.iter().map(|f| f.hunks.len()).sum::<usize>();
        let meta_fp = meta_cache.map(meta_cache_fingerprint).unwrap_or(0);
        crate::profile_log::profile_log(
            "build_snapshot",
            &[
                ("build_ms", t0.elapsed().as_millis().to_string()),
                ("files", out.files.len().to_string()),
                ("rendered_hunks", rendered_hunks.to_string()),
                ("lines_in_ipc", total_lines.to_string()),
                ("max_file_lines", max_file_lines.to_string()),
                ("budget_omitted", budget_omitted.to_string()),
                ("meta_fp", meta_fp.to_string()),
                (
                    "chrome_only",
                    if chrome_only { "1" } else { "0" }.to_string(),
                ),
            ],
        );
    }
    out
}

fn empty_ai_snapshot() -> AiSnapshot {
    AiSnapshot {
        fresh: true,
        stale_reason: None,
        summary_markdown: None,
        agent_summaries: std::collections::HashMap::new(),
        high: 0,
        med: 0,
        low: 0,
        local_comment_count: 0,
        github_comment_count: 0,
        comments: 0,
        questions: 0,
        notes: 0,
        unpushed: 0,
        threads: Vec::new(),
        findings: Vec::new(),
        arbiter_dropped: 0,
        arbiter_merged: 0,
        arbiter_unmatched: 0,
        arbiter_regraded: 0,
        file_risks: Vec::new(),
        resolved_findings: Vec::new(),
        dropped_findings: Vec::new(),
        min_trust_default: String::new(),
        review_created_at: None,
        review_diff_hash: None,
        has_review_json: false,
        eligible_comment_count: 0,
        triage: None,
        checklist: None,
        diagrams: Vec::new(),
        diagram_presets: diagram_preset_snapshots(),
    }
}

fn diagram_preset_snapshots() -> Vec<DiagramPresetSnapshot> {
    er_engine::ai::diagram_presets()
        .into_iter()
        .map(|p| DiagramPresetSnapshot {
            kind: p.kind,
            label: p.label,
            description: p.description,
        })
        .collect()
}

fn build_commits_snapshot(tab: &TabState) -> Vec<CommitSummary> {
    const LIMIT: usize = 10;

    let log_root = tab.commit_log_root();

    let listed_by_github =
        tab.pr_number.is_some() && (tab.history.is_none() || tab.local_branch_view.is_some());

    let raw: Vec<er_engine::git::CommitInfo> = if let Some(history) = tab.history.as_ref() {
        history.commits.iter().take(LIMIT).cloned().collect()
    } else if tab.pr_number.is_some() {
        tab.pr_commits.iter().take(LIMIT).cloned().collect()
    } else {
        let head_ref = tab.commit_head_ref();
        let ranged = er_engine::git::git_log_range(&tab.base_branch, head_ref, log_root, LIMIT, 0)
            .unwrap_or_default();
        if ranged.is_empty() {
            er_engine::git::git_log_head(log_root, LIMIT).unwrap_or_default()
        } else {
            ranged
        }
    };

    let meta = if raw.is_empty() || tab.is_remote() {
        CommitMeta::default()
    } else {
        let key = CommitMetaKey {
            log_root: log_root.to_string(),
            head_ref: tab.commit_head_ref().to_string(),
            pr_head_ref: tab.pr_head_ref.clone(),
            listed_by_github,
            shas: raw.iter().map(|c| c.hash.clone()).collect(),
        };
        commit_meta_cached(key, || {
            let missing: Vec<&str> = raw
                .iter()
                .filter(|c| !c.diffstat_known)
                .map(|c| c.hash.as_str())
                .collect();
            let stats = er_engine::git::git_commit_shortstats(log_root, &missing);
            let unpushed = if listed_by_github {
                std::collections::HashSet::new()
            } else {
                let pushed_refs: Vec<&str> = tab.pr_head_ref.as_deref().into_iter().collect();
                er_engine::git::git_unpushed_shas(
                    log_root,
                    tab.commit_head_ref(),
                    &pushed_refs,
                    LIMIT,
                )
            };
            CommitMeta { stats, unpushed }
        })
    };

    raw.into_iter()
        .map(|c| {
            let (additions, deletions) = if c.diffstat_known {
                (Some(c.adds), Some(c.dels))
            } else {
                meta.stats
                    .get(&c.hash)
                    .map_or((None, None), |s| (Some(s.1), Some(s.2)))
            };
            CommitSummary {
                unpushed: meta.unpushed.contains(&c.hash),
                sha: c.hash,
                title: c.subject,
                author: c.author,
                committed_at: c.date,
                additions,
                deletions,
            }
        })
        .collect()
}

#[derive(Clone, PartialEq, Eq)]
struct CommitMetaKey {
    log_root: String,
    head_ref: String,
    pr_head_ref: Option<String>,
    listed_by_github: bool,
    shas: Vec<String>,
}

#[derive(Clone, Default)]
struct CommitMeta {
    stats: HashMap<String, (usize, usize, usize)>,
    unpushed: std::collections::HashSet<String>,
}

static COMMIT_META_CACHE: Mutex<Vec<(CommitMetaKey, std::time::Instant, CommitMeta)>> =
    Mutex::new(Vec::new());

const COMMIT_META_CACHE_CAP: usize = 8;

const COMMIT_META_TTL: std::time::Duration = std::time::Duration::from_secs(30);

fn commit_meta_cached(key: CommitMetaKey, compute: impl FnOnce() -> CommitMeta) -> CommitMeta {
    if let Ok(mut guard) = COMMIT_META_CACHE.lock() {
        if let Some(idx) = guard.iter().position(|(cached_key, computed_at, _)| {
            *cached_key == key && computed_at.elapsed() < COMMIT_META_TTL
        }) {
            let entry = guard.remove(idx);
            let value = entry.2.clone();
            guard.push(entry);
            return value;
        }
    }
    let value = compute();
    if let Ok(mut guard) = COMMIT_META_CACHE.lock() {
        guard.retain(|(cached_key, _, _)| *cached_key != key);
        guard.push((key, std::time::Instant::now(), value.clone()));
        if guard.len() > COMMIT_META_CACHE_CAP {
            guard.remove(0);
        }
    }
    value
}

fn build_agent_commands(app: &App, tab: &TabState) -> Vec<AgentCommandSnapshot> {
    let mut out: Vec<AgentCommandSnapshot> = tab
        .command_status
        .iter()
        .map(|(name, status)| AgentCommandSnapshot {
            name: name.clone(),
            status: match status {
                CommandStatus::Running => "running".to_string(),
                CommandStatus::Done => "done".to_string(),
                CommandStatus::Failed(_) => "failed".to_string(),
            },
            error: match status {
                CommandStatus::Failed(msg) => Some(msg.clone()),
                _ => None,
            },
        })
        .collect();

    for task in app.background_tasks_for_tab(tab) {
        if out.iter().any(|c| c.name == task.kind) {
            continue;
        }
        out.push(AgentCommandSnapshot {
            name: task.kind,
            status: task.status,
            error: task.error,
        });
    }
    out
}

fn build_agent_log(tab: &TabState) -> Vec<AgentLogSnapshot> {
    tab.agent_log
        .iter()
        .rev()
        .take(200)
        .rev()
        .map(|e| AgentLogSnapshot {
            command_name: e.command_name.to_string(),
            source: match &e.source {
                AgentLogSource::Stdout => "stdout".to_string(),
                AgentLogSource::Stderr => "stderr".to_string(),
                AgentLogSource::Status => "status".to_string(),
            },
            text: e.text.clone(),
        })
        .collect()
}

#[derive(PartialEq, Eq)]
struct WorktreesMetaKey {
    repo_root: String,
    base_branch: String,
    fingerprint: u64,
}

type WorktreeMetaMap = HashMap<String, (bool, Option<u64>, bool, Option<String>)>;

static WORKTREES_META_CACHE: Mutex<Vec<(WorktreesMetaKey, std::time::Instant, WorktreeMetaMap)>> =
    Mutex::new(Vec::new());

const WORKTREES_META_CACHE_CAP: usize = 8;

const WORKTREES_META_TTL: std::time::Duration = std::time::Duration::from_secs(300);

fn worktrees_meta_cached(
    key: WorktreesMetaKey,
    compute: impl FnOnce() -> WorktreeMetaMap,
) -> WorktreeMetaMap {
    if let Ok(mut guard) = WORKTREES_META_CACHE.lock() {
        if let Some(idx) = guard.iter().position(|(cached_key, computed_at, _)| {
            *cached_key == key && computed_at.elapsed() < WORKTREES_META_TTL
        }) {
            let entry = guard.remove(idx);
            let value = entry.2.clone();
            guard.push(entry);
            return value;
        }
    }
    let value = compute();
    if let Ok(mut guard) = WORKTREES_META_CACHE.lock() {
        guard.retain(|(cached_key, _, _)| *cached_key != key);
        guard.push((key, std::time::Instant::now(), value.clone()));
        while guard.len() > WORKTREES_META_CACHE_CAP {
            guard.remove(0);
        }
    }
    value
}

fn worktrees_list_and_key(
    repo_root: &str,
    base_branch: &str,
) -> (Vec<er_engine::git::Worktree>, WorktreesMetaKey) {
    let wts = er_engine::git::list_worktrees(repo_root).unwrap_or_default();

    let fingerprint = {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        for wt in &wts {
            wt.path.hash(&mut h);
            wt.branch.hash(&mut h);
            wt.head.hash(&mut h);
        }
        h.finish()
    };
    let key = WorktreesMetaKey {
        repo_root: repo_root.to_string(),
        base_branch: base_branch.to_string(),
        fingerprint,
    };
    (wts, key)
}

fn compute_worktrees_meta(
    wts: &[er_engine::git::Worktree],
    repo_root: &str,
    base_branch: &str,
) -> WorktreeMetaMap {
    let repo_remote = crate::projects::resolve_repo_remote(repo_root);
    let merges = pr_branch_merges(repo_root);
    let merged = merged_branches(repo_root, base_branch, wts.len());
    wts.iter()
        .map(|wt| {
            let (is_pr, pr_number, is_merged) =
                detect_pr_meta(&merges, &merged, &wt.branch, base_branch);
            (
                wt.path.clone(),
                (is_pr, pr_number, is_merged, repo_remote.clone()),
            )
        })
        .collect()
}

static WORKTREES_WARM_IN_FLIGHT: Mutex<Option<(String, String)>> = Mutex::new(None);

pub fn kick_worktrees_warm(repo_root: &str, base_branch: &str) {
    if repo_root.is_empty() {
        return;
    }
    const WARM_AFTER: std::time::Duration = std::time::Duration::from_secs(60);
    let age = WORKTREES_META_CACHE.lock().ok().and_then(|g| {
        g.iter()
            .find(|(k, _, _)| k.repo_root == repo_root && k.base_branch == base_branch)
            .map(|(_, at, _)| at.elapsed())
    });
    if age.is_some_and(|a| a < WARM_AFTER) {
        return;
    }

    let pair = (repo_root.to_string(), base_branch.to_string());
    {
        let Ok(mut g) = WORKTREES_WARM_IN_FLIGHT.lock() else {
            return;
        };
        if g.as_ref() == Some(&pair) {
            return;
        }
        *g = Some(pair.clone());
    }

    std::thread::spawn(move || {
        let (wts, key) = worktrees_list_and_key(&pair.0, &pair.1);
        let _ = worktrees_meta_cached(key, || compute_worktrees_meta(&wts, &pair.0, &pair.1));
        if let Ok(mut g) = WORKTREES_WARM_IN_FLIGHT.lock() {
            if g.as_ref() == Some(&pair) {
                *g = None;
            }
        }
    });
}

fn build_worktrees(
    repo_root: &str,
    base_branch: &str,
    current_root: &str,
) -> Vec<WorktreeSnapshot> {
    let (wts, key) = worktrees_list_and_key(repo_root, base_branch);

    let meta = worktrees_meta_cached(key, || compute_worktrees_meta(&wts, repo_root, base_branch));

    wts.into_iter()
        .map(|wt| {
            let (is_pr, pr_number, is_merged, remote) = meta
                .get(&wt.path)
                .cloned()
                .unwrap_or((false, None, false, None));
            WorktreeSnapshot {
                is_current: wt.path == current_root,
                branch: wt.branch,
                path: wt.path,
                is_pr,
                pr_number,
                is_merged,
                remote,
            }
        })
        .collect()
}

fn merged_into_base(repo_root: &str, base_branch: &str) -> std::collections::HashSet<String> {
    if base_branch.is_empty() {
        return std::collections::HashSet::new();
    }
    std::process::Command::new("git")
        .args([
            "branch",
            "--merged",
            base_branch,
            "--format=%(refname:short)",
        ])
        .current_dir(repo_root)
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| {
            String::from_utf8_lossy(&o.stdout)
                .lines()
                .map(|line| line.trim().to_string())
                .filter(|line| !line.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

const MAX_WORKTREES_FOR_MERGED_CHECK: usize = 10;

fn merged_branches(
    repo_root: &str,
    base_branch: &str,
    worktree_count: usize,
) -> std::collections::HashSet<String> {
    if worktree_count > MAX_WORKTREES_FOR_MERGED_CHECK {
        return std::collections::HashSet::new();
    }
    merged_into_base(repo_root, base_branch)
}

fn build_tracked_branches(
    repo_root: &str,
    base_branch: &str,
    current_branch: &str,
    tracked: &[String],
    dismissed: &[String],
    worktrees: &[er_engine::git::Worktree],
) -> Vec<BranchInfo> {
    let out = std::process::Command::new("git")
        .args([
            "for-each-ref",
            "--format=%(refname:short)|%(upstream:short)",
            "refs/heads/",
        ])
        .current_dir(repo_root)
        .output();
    let Ok(out) = out else {
        return Vec::new();
    };
    if !out.status.success() {
        return Vec::new();
    }
    let text = String::from_utf8_lossy(&out.stdout);

    let merged = merged_branches(repo_root, base_branch, worktrees.len());

    let all: Vec<BranchInfo> = text
        .lines()
        .filter_map(|line| {
            let mut parts = line.splitn(2, '|');
            let name = parts.next()?.trim().to_string();
            if name.is_empty() {
                return None;
            }
            let upstream_raw = parts.next().unwrap_or("").trim().to_string();
            let upstream = if upstream_raw.is_empty() {
                None
            } else {
                Some(upstream_raw)
            };
            let is_current = name == current_branch;
            let is_merged = name != base_branch && merged.contains(&name);
            let worktree_path = worktrees
                .iter()
                .find(|w| w.branch == name)
                .map(|w| w.path.clone());
            Some(BranchInfo {
                name,
                upstream,
                is_current,
                is_merged,
                worktree_path,
                pr_number: None,
            })
        })
        .collect();

    let worktree_branches: std::collections::HashSet<&str> =
        worktrees.iter().map(|w| w.branch.as_str()).collect();
    let dismissed_set: std::collections::HashSet<&str> =
        dismissed.iter().map(|s| s.as_str()).collect();

    let mut visible: Vec<BranchInfo> = Vec::new();
    let mut seen = std::collections::HashSet::<String>::new();

    if let Some(cur) = all.iter().find(|b| b.is_current) {
        visible.push(cur.clone());
        seen.insert(cur.name.clone());
    }
    for b in &all {
        if seen.contains(&b.name) {
            continue;
        }
        if dismissed_set.contains(b.name.as_str()) {
            continue;
        }
        let in_tracked = tracked.iter().any(|t| t == &b.name);
        let has_worktree = worktree_branches.contains(b.name.as_str());
        if in_tracked || has_worktree {
            visible.push(b.clone());
            seen.insert(b.name.clone());
        }
    }
    visible
}

fn build_auto_branches(
    repo_root: &str,
    base_branch: &str,
    current_branch: &str,
    tracked: &[String],
    dismissed: &[String],
    limit: usize,
    worktrees: &[er_engine::git::Worktree],
) -> Vec<BranchInfo> {
    let out = std::process::Command::new("git")
        .args([
            "for-each-ref",
            "--sort=-committerdate",
            "--format=%(refname:short)|%(upstream:short)",
            "refs/heads/",
        ])
        .current_dir(repo_root)
        .output();
    let Ok(out) = out else {
        return Vec::new();
    };
    if !out.status.success() {
        return Vec::new();
    }
    let text = String::from_utf8_lossy(&out.stdout);

    let merged = merged_branches(repo_root, base_branch, worktrees.len());

    let tracked_set: std::collections::HashSet<&str> = tracked.iter().map(|s| s.as_str()).collect();
    let dismissed_set: std::collections::HashSet<&str> =
        dismissed.iter().map(|s| s.as_str()).collect();

    let mut result: Vec<BranchInfo> = Vec::new();
    for line in text.lines() {
        if result.len() >= limit {
            break;
        }
        let mut parts = line.splitn(2, '|');
        let Some(name) = parts.next().map(|s| s.trim().to_string()) else {
            continue;
        };
        if name.is_empty() {
            continue;
        }
        if name == current_branch {
            continue;
        }
        if dismissed_set.contains(name.as_str()) {
            continue;
        }
        if tracked_set.contains(name.as_str()) {
            continue;
        }
        let upstream_raw = parts.next().unwrap_or("").trim().to_string();
        let upstream = if upstream_raw.is_empty() {
            None
        } else {
            Some(upstream_raw)
        };
        let is_merged = name != base_branch && merged.contains(&name);
        let worktree_path = worktrees
            .iter()
            .find(|w| w.branch == name)
            .map(|w| w.path.clone());
        result.push(BranchInfo {
            name,
            upstream,
            is_current: false,
            is_merged,
            worktree_path,
            pr_number: None,
        });
    }
    result
}

pub(crate) fn minimal_pr_info(number: u64, title: &str) -> PrInfo {
    PrInfo {
        number,
        title: title.to_string(),
        head_ref: String::new(),
        state: String::new(),
        is_draft: false,
        author: String::new(),
        assignees: Vec::new(),
        reviewers: Vec::new(),
        checks_state: None,
        review_decision: None,
        merged_at: None,
        approved_by_me: false,
        base_ref: String::new(),
        head_oid: String::new(),
        updated_at: String::new(),
        latest_reviewer_states: Vec::new(),
    }
}

fn resolve_saved_prs(
    entries: &[projects::SavedPrEntry],
    cache_prs: Option<&[PrInfo]>,
) -> Vec<PrInfo> {
    let mut out = Vec::new();
    let mut sorted: Vec<&projects::SavedPrEntry> = entries.iter().collect();
    sorted.sort_by_key(|entry| std::cmp::Reverse(entry.saved_at_ms));
    for entry in sorted {
        if let Some(cache) = cache_prs {
            if let Some(pr) = cache.iter().find(|p| p.number == entry.number) {
                out.push(pr.clone());
                continue;
            }
        }
        if !entry.title.is_empty() {
            out.push(minimal_pr_info(entry.number, &entry.title));
        }
    }
    out
}

fn resolve_recent_prs(
    entries: &[projects::RecentPrEntry],
    cache_prs: Option<&[PrInfo]>,
) -> Vec<PrInfo> {
    let mut out = Vec::new();
    let mut sorted: Vec<&projects::RecentPrEntry> = entries.iter().collect();
    sorted.sort_by_key(|entry| std::cmp::Reverse(entry.viewed_at_ms));
    for entry in sorted {
        if let Some(cache) = cache_prs {
            if let Some(pr) = cache.iter().find(|p| p.number == entry.number) {
                out.push(pr.clone());
                continue;
            }
        }
        if !entry.title.is_empty() {
            out.push(minimal_pr_info(entry.number, &entry.title));
        }
    }
    out
}

const RECENTLY_MERGED_LIMIT: usize = 25;

fn recently_merged_prs(mut prs: Vec<PrInfo>) -> Vec<PrInfo> {
    prs.retain(|pr| pr.state == "MERGED");
    prs.sort_by_key(|pr| std::cmp::Reverse(pr.merged_at.clone()));
    prs.truncate(RECENTLY_MERGED_LIMIT);
    prs
}

fn build_projects(
    tab: &TabState,
    pr_cache: Option<&PrCache>,
    pr_cache_fetched_at: Option<&PrCacheFetchedAt>,
    meta_cache: Option<&MetaCache>,
    gh_user: Option<&GhUser>,
) -> Vec<ProjectSnapshot> {
    let key = build_projects_cache_key(tab, pr_cache, pr_cache_fetched_at, meta_cache, gh_user);
    if let Some(cached) = projects_cache_lookup(&key) {
        return cached;
    }
    let file = projects::load();
    let value = build_projects_from_file(
        &file,
        tab,
        pr_cache,
        pr_cache_fetched_at,
        meta_cache,
        gh_user,
    );
    projects_cache_store(key, &value);
    value
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ProjectsCacheKey {
    projects_mtime_ns: u128,
    projects_gen: u64,
    pr_cache_fingerprint: u64,
    meta_cache_fingerprint: u64,
    active_root: String,
    active_remote: Option<String>,
    viewed_branch: String,
    gh_user: Option<String>,
}

fn build_projects_cache_key(
    tab: &TabState,
    pr_cache: Option<&PrCache>,
    pr_cache_fetched_at: Option<&PrCacheFetchedAt>,
    meta_cache: Option<&MetaCache>,
    gh_user: Option<&GhUser>,
) -> ProjectsCacheKey {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};

    let projects_mtime_ns = std::fs::metadata(projects::config_path())
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_nanos())
        .unwrap_or(0);

    let mut h = DefaultHasher::new();
    if let Some(cache) = pr_cache.and_then(|m| m.lock().ok()) {
        let mut entries: Vec<(&String, usize)> = cache.iter().map(|(k, v)| (k, v.len())).collect();
        entries.sort_by(|a, b| a.0.cmp(b.0));
        for (k, n) in entries {
            k.hash(&mut h);
            n.hash(&mut h);
        }
    }
    if let Some(fetched) = pr_cache_fetched_at.and_then(|m| m.lock().ok()) {
        let mut entries: Vec<(&String, u64)> = fetched.iter().map(|(k, v)| (k, *v)).collect();
        entries.sort_by(|a, b| a.0.cmp(b.0));
        for (k, ts) in entries {
            k.hash(&mut h);
            ts.hash(&mut h);
        }
    }
    let pr_cache_fingerprint = h.finish();

    let mut h = DefaultHasher::new();
    if let Some(meta) = meta_cache.and_then(|m| m.lock().ok()) {
        let mut entries: Vec<(&String, &ProjectMeta)> = meta.iter().collect();
        entries.sort_by(|a, b| a.0.cmp(b.0));
        for (k, v) in entries {
            k.hash(&mut h);
            v.current_branch.hash(&mut h);
            v.base_branch.hash(&mut h);
            v.local_branches.len().hash(&mut h);
            v.auto_branches.len().hash(&mut h);
        }
    }
    let meta_cache_fingerprint = h.finish();

    let me: Option<String> = gh_user.and_then(|g| g.lock().ok().and_then(|v| v.clone()));
    let viewed_branch = tab
        .local_branch_view
        .clone()
        .unwrap_or_else(|| tab.current_branch.clone());

    ProjectsCacheKey {
        projects_mtime_ns,
        projects_gen: projects::content_generation(),
        pr_cache_fingerprint,
        meta_cache_fingerprint,
        active_root: tab.repo_root.clone(),
        active_remote: tab.remote_repo.clone(),
        viewed_branch,
        gh_user: me,
    }
}

static PROJECTS_CACHE: Mutex<Option<(ProjectsCacheKey, Vec<ProjectSnapshot>)>> = Mutex::new(None);

fn projects_cache_lookup(key: &ProjectsCacheKey) -> Option<Vec<ProjectSnapshot>> {
    let guard = PROJECTS_CACHE.lock().ok()?;
    let (cached_key, value) = guard.as_ref()?;
    if cached_key == key {
        Some(value.clone())
    } else {
        None
    }
}

fn projects_cache_store(key: ProjectsCacheKey, value: &[ProjectSnapshot]) {
    if let Ok(mut guard) = PROJECTS_CACHE.lock() {
        *guard = Some((key, value.to_vec()));
    }
}

fn build_projects_from_file(
    file: &projects::ProjectsFile,
    tab: &TabState,
    pr_cache: Option<&PrCache>,
    pr_cache_fetched_at: Option<&PrCacheFetchedAt>,
    meta_cache: Option<&MetaCache>,
    gh_user: Option<&GhUser>,
) -> Vec<ProjectSnapshot> {
    let active_root = &tab.repo_root;
    let active_remote = tab.remote_repo.as_deref().map(normalize_remote_slug);

    let pr_map: Option<HashMap<String, Vec<PrInfo>>> =
        pr_cache.and_then(|m| m.lock().ok().map(|g| g.clone()));
    let pr_fetched_map: HashMap<String, u64> = pr_cache_fetched_at
        .and_then(|m| m.lock().ok().map(|g| g.clone()))
        .unwrap_or_default();

    let meta_map: HashMap<String, ProjectMeta> = meta_cache
        .and_then(|m| m.lock().ok().map(|g| g.clone()))
        .unwrap_or_default();

    let me: Option<String> = gh_user.and_then(|g| g.lock().ok().and_then(|v| v.clone()));

    let viewed_branch: String = tab
        .local_branch_view
        .clone()
        .unwrap_or_else(|| tab.current_branch.clone());

    file.projects
        .iter()
        .map(|p| {
            let remote_only = p.root_path.is_empty() && p.remote.is_some();
            let project_remote = p.remote.as_deref().map(normalize_remote_slug);
            let is_active = if remote_only {
                active_remote.as_deref().is_some()
                    && active_remote.as_deref() == project_remote.as_deref()
            } else {
                &p.root_path == active_root
            };
            let mut meta = if remote_only {
                ProjectMeta::default()
            } else {
                meta_map.get(&p.id).cloned().unwrap_or_default()
            };

            if is_active {
                for b in meta.local_branches.iter_mut() {
                    b.is_current = b.name == viewed_branch;
                }
                for b in meta.auto_branches.iter_mut() {
                    b.is_current = b.name == viewed_branch;
                }
            }

            let cache_slice = p.remote.as_ref().and_then(|remote| {
                pr_map
                    .as_ref()
                    .and_then(|m| m.get(remote).map(|v| v.as_slice()))
            });

            let saved_prs = resolve_saved_prs(&p.saved_prs, cache_slice);
            let recent_prs = resolve_recent_prs(&p.recent_prs, cache_slice);

            let (my_prs, prs_to_review, recently_merged, pr_cache_stale, pr_cache_age_ms) =
                if remote_only {
                    (Vec::new(), Vec::new(), Vec::new(), false, None)
                } else if let (Some(remote), Some(ref cache)) = (&p.remote, &pr_map) {
                    let all: Vec<PrInfo> = cache
                        .get(remote)
                        .cloned()
                        .unwrap_or_default()
                        .into_iter()
                        .filter(|pr| !p.dismissed_prs.contains(&pr.number))
                        .map(|mut pr| {
                            if let Some(ref login) = me {
                                pr.approved_by_me = pr
                                    .latest_reviewer_states
                                    .iter()
                                    .any(|(l, s)| l == login && s == "APPROVED");
                            }
                            pr
                        })
                        .collect();

                    let my: Vec<PrInfo> = all
                        .iter()
                        .filter(|pr| {
                            pr.state == "OPEN"
                                && me.as_deref().is_some_and(|login| pr.author == login)
                        })
                        .cloned()
                        .collect();

                    let to_review: Vec<PrInfo> = all
                        .iter()
                        .filter(|pr| {
                            pr.state == "OPEN"
                                && !pr.is_draft
                                && me.as_deref().is_none_or(|login| pr.author != login)
                                && !pr.approved_by_me
                                && me.as_deref().is_none_or(|login| {
                                    !pr.latest_reviewer_states.iter().any(|(l, s)| {
                                        l == login && (s == "APPROVED" || s == "CHANGES_REQUESTED")
                                    })
                                })
                        })
                        .cloned()
                        .collect();

                    let all = recently_merged_prs(all);

                    let now_ms = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.as_millis() as u64)
                        .unwrap_or(0);
                    let age_ms = pr_fetched_map
                        .get(remote)
                        .copied()
                        .map(|fetched| now_ms.saturating_sub(fetched));
                    let stale = age_ms.map(|age| age > 10 * 60 * 1000).unwrap_or(true);
                    (my, to_review, all, stale, age_ms)
                } else {
                    (Vec::new(), Vec::new(), Vec::new(), false, None)
                };

            let all_open_prs: Vec<&PrInfo> = my_prs
                .iter()
                .chain(prs_to_review.iter())
                .filter(|p| p.state == "OPEN")
                .collect();

            for b in meta.local_branches.iter_mut() {
                if let Some(pr) = all_open_prs.iter().find(|p| p.head_ref == b.name) {
                    b.pr_number = Some(pr.number);
                }
            }
            for b in meta.auto_branches.iter_mut() {
                if let Some(pr) = all_open_prs.iter().find(|p| p.head_ref == b.name) {
                    b.pr_number = Some(pr.number);
                }
            }

            ProjectSnapshot {
                id: p.id.clone(),
                name: p.name.clone(),
                root_path: p.root_path.clone(),
                remote: p.remote.clone(),
                remote_only,
                is_active,
                local_branches: meta.local_branches,
                auto_branches: meta.auto_branches,
                saved_prs,
                my_prs,
                prs_to_review,
                recent_prs,
                recently_merged,
                pr_cache_stale,
                pr_cache_age_ms,
                auto_triage: p.auto_triage,
                auto_triage_own_prs: p.auto_triage_own_prs,
                auto_triage_when: p.auto_triage_when.clone(),
                auto_triage_max_diff_kb: p.auto_triage_max_diff_kb,
                review_ignore_globs: p.review_ignore_globs.clone(),
                dismissed_prs: p.dismissed_prs.clone(),
            }
        })
        .collect()
}

fn detect_current_branch(repo_root: &str) -> String {
    std::process::Command::new("git")
        .args(["rev-parse", "--abbrev-ref", "HEAD"])
        .current_dir(repo_root)
        .output()
        .ok()
        .and_then(|o| {
            if o.status.success() {
                Some(String::from_utf8_lossy(&o.stdout).trim().to_string())
            } else {
                None
            }
        })
        .unwrap_or_default()
}

fn detect_base_branch(repo_root: &str) -> String {
    for candidate in ["main", "master", "develop", "dev"] {
        let out = std::process::Command::new("git")
            .args([
                "rev-parse",
                "--verify",
                &format!("refs/heads/{}", candidate),
            ])
            .current_dir(repo_root)
            .output();
        if let Ok(o) = out {
            if o.status.success() {
                return candidate.to_string();
            }
        }
    }
    String::new()
}

fn hunk_line_counts(hunk: &er_engine::git::DiffHunk) -> (usize, usize) {
    let old_count = hunk
        .lines
        .iter()
        .filter(|l| matches!(l.line_type, LineType::Context | LineType::Delete))
        .count();
    let new_count = hunk
        .lines
        .iter()
        .filter(|l| matches!(l.line_type, LineType::Context | LineType::Add))
        .count();
    (old_count, new_count)
}

fn build_hunk_threads(
    file: &DiffFile,
    tab: &TabState,
    pending: Option<&PendingAiReplies>,
) -> Vec<Vec<ThreadSnapshot>> {
    file.hunks
        .iter()
        .enumerate()
        .map(|(hunk_idx, hunk)| {
            tab.ai
                .comments_for_diff_hunk(&file.path, hunk_idx, hunk)
                .iter()
                .filter(|c| {
                    c.in_reply_to().is_none()
                        && !(matches!(c, CommentRef::Question(_) | CommentRef::Note(_))
                            && c.is_resolved())
                })
                .map(|c| comment_ref_to_thread(c, &file.path, hunk_idx, tab, pending))
                .collect()
        })
        .collect()
}

fn build_hunks(
    file: &DiffFile,
    tab: &TabState,
    pending: Option<&PendingAiReplies>,
) -> Vec<HunkSnapshot> {
    let threads_by_hunk = build_hunk_threads(file, tab, pending);
    file.hunks
        .iter()
        .zip(threads_by_hunk)
        .map(|(hunk, threads)| {
            let lines = hunk
                .lines
                .iter()
                .map(|line| {
                    let (kind, text) = match line.line_type {
                        LineType::Add => ("add", line.content.clone()),
                        LineType::Delete => ("del", line.content.clone()),
                        LineType::Context => ("context", line.content.clone()),
                        LineType::Fold(hidden) => {
                            ("fold", format!("··· {hidden} unchanged lines ···"))
                        }
                    };
                    LineSnapshot {
                        old_num: line.old_num,
                        new_num: line.new_num,
                        kind: kind.to_string(),
                        text,
                    }
                })
                .collect();

            let (old_count, new_count) = hunk_line_counts(hunk);

            HunkSnapshot {
                header: hunk.header.clone(),
                old_start: hunk.old_start,
                old_count,
                new_start: hunk.new_start,
                new_count,
                lines,
                threads,
            }
        })
        .collect()
}

fn build_ai_snapshot(tab: &TabState, pending: Option<&PendingAiReplies>) -> AiSnapshot {
    let ai = &tab.ai;
    let stale_reason = if !ai.is_stale {
        None
    } else if tab.branch_diff_hash.is_empty() {
        Some("Current diff hash is unavailable; refresh the diff.".to_string())
    } else {
        let review_mismatch = ai
            .review
            .as_ref()
            .map(|r| r.diff_hash != tab.branch_diff_hash)
            .unwrap_or(false);
        let order_mismatch = ai
            .order
            .as_ref()
            .map(|o| o.diff_hash != tab.branch_diff_hash)
            .unwrap_or(false);
        let checklist_mismatch = ai
            .checklist
            .as_ref()
            .map(|c| c.diff_hash != tab.branch_diff_hash)
            .unwrap_or(false);
        if review_mismatch {
            Some(
                "Review was generated for an older diff. Re-run or validate the review."
                    .to_string(),
            )
        } else if order_mismatch || checklist_mismatch {
            Some("Review metadata is out of date for the current diff.".to_string())
        } else {
            Some("Review artifacts do not match the current diff.".to_string())
        }
    };

    let (projected_findings, projected_resolved_findings, projected_dropped_findings) =
        if let Some(review) = &ai.review {
            let mut active = Vec::new();
            let mut resolved = Vec::new();
            let mut dropped = Vec::new();
            for (path, file_review) in &review.files {
                for finding in &file_review.findings {
                    let row = (path.as_str(), finding);
                    let escalated = finding_is_escalated(ai, path, finding);
                    if matches!(finding.confidence, er_engine::ai::Confidence::Dropped)
                        && !escalated
                    {
                        dropped.push(row);
                    } else if finding.resolved {
                        resolved.push(row);
                    } else {
                        active.push(row);
                    }
                }
            }
            (
                er_engine::ai::project_visible_findings(active, &ai.arbiter_graded_keys),
                er_engine::ai::project_visible_findings(resolved, &ai.arbiter_graded_keys),
                er_engine::ai::project_visible_findings(dropped, &ai.arbiter_graded_keys),
            )
        } else {
            (Vec::new(), Vec::new(), Vec::new())
        };

    let (high, med, low) = if ai.review.is_some() {
        let mut h = 0usize;
        let mut m = 0usize;
        let mut l = 0usize;
        for (_, finding) in &projected_findings {
            match finding.severity {
                RiskLevel::High => h += 1,
                RiskLevel::Medium => m += 1,
                RiskLevel::Low | RiskLevel::Info => l += 1,
            }
        }
        (h, m, l)
    } else {
        (0, 0, 0)
    };

    let questions = ai
        .questions
        .as_ref()
        .map(|q| q.questions.len())
        .unwrap_or(0);
    let notes = ai.notes.as_ref().map(|n| n.notes.len()).unwrap_or(0);
    let comments = ai
        .github_comments
        .as_ref()
        .map(|c| c.comments.len())
        .unwrap_or(0);
    let unpushed = ai
        .github_comments
        .as_ref()
        .map(|c| c.comments.iter().filter(|c| !c.synced).count())
        .unwrap_or(0);
    let local_comment_count = ai
        .github_comments
        .as_ref()
        .map(|c| {
            c.comments
                .iter()
                .filter(|comment| {
                    comment.in_reply_to.is_none() && comment.source == "local" && !comment.synced
                })
                .count()
        })
        .unwrap_or(0);
    let github_comment_count = ai
        .github_comments
        .as_ref()
        .map(|c| {
            c.comments
                .iter()
                .filter(|comment| {
                    comment.in_reply_to.is_none() && (comment.source == "github" || comment.synced)
                })
                .count()
        })
        .unwrap_or(0);

    let threads: Vec<ThreadSnapshot> = {
        let mut result = Vec::new();
        if let Some(qs) = &ai.questions {
            for q in &qs.questions {
                if q.in_reply_to.is_none() && !q.resolved {
                    let qref = CommentRef::Question(q);
                    result.push(ThreadSnapshot {
                        id: q.id.clone(),
                        kind: "question".to_string(),
                        file: q.file.clone(),
                        line: q.line_start.unwrap_or(0),
                        line_end: q.line_end,
                        side: q.side.clone(),
                        source: "local".to_string(),
                        synced: false,
                        stale: q.stale,
                        resolved: q.resolved,
                        root: ThreadMessage {
                            id: q.id.clone(),
                            author: display_author(&q.author),
                            kind: "you".to_string(),
                            timestamp: q.timestamp.clone(),
                            body_markdown: q.text.clone(),
                            origin: None,
                            source: None,
                            synced: None,
                            editable: None,
                            deletable: None,
                            ai_action: None,
                        },
                        replies: build_replies(&qref, tab, pending),
                        promoted_to: q.promoted_to.clone(),
                    });
                }
            }
        }
        if let Some(ns) = &ai.notes {
            for n in &ns.notes {
                if n.in_reply_to.is_none() && !n.resolved {
                    let nref = CommentRef::Note(n);
                    result.push(ThreadSnapshot {
                        id: n.id.clone(),
                        kind: "note".to_string(),
                        file: n.file.clone(),
                        line: n.line_start.unwrap_or(0),
                        line_end: n.line_end,
                        side: n.side.clone(),
                        source: "local".to_string(),
                        synced: false,
                        stale: n.stale,
                        resolved: n.resolved,
                        root: ThreadMessage {
                            id: n.id.clone(),
                            author: display_author(&n.author),
                            kind: "you".to_string(),
                            timestamp: n.timestamp.clone(),
                            body_markdown: n.text.clone(),
                            origin: None,
                            source: None,
                            synced: None,
                            editable: None,
                            deletable: None,
                            ai_action: None,
                        },
                        replies: build_replies(&nref, tab, pending),
                        promoted_to: n.promoted_to.clone(),
                    });
                }
            }
        }
        if let Some(gc) = &ai.github_comments {
            for c in &gc.comments {
                if c.in_reply_to.is_none() {
                    let author_kind = if c.author.is_empty() || c.author == "You" {
                        "you"
                    } else {
                        "human"
                    };
                    let cref = CommentRef::GitHubComment(c);
                    result.push(ThreadSnapshot {
                        id: c.id.clone(),
                        kind: "comment".to_string(),
                        file: c.file.clone(),
                        line: c.line_start.unwrap_or(0),
                        line_end: c.line_end,
                        side: c.side.clone(),
                        source: c.source.clone(),
                        synced: c.synced,
                        stale: c.stale || c.outdated,
                        resolved: c.resolved,
                        root: ThreadMessage {
                            id: c.id.clone(),
                            author: display_author(&c.author),
                            kind: author_kind.to_string(),
                            timestamp: c.timestamp.clone(),
                            body_markdown: c.comment.clone(),
                            origin: None,
                            source: None,
                            synced: None,
                            editable: None,
                            deletable: None,
                            ai_action: None,
                        },
                        replies: build_replies(&cref, tab, pending),
                        promoted_to: None,
                    });
                }
            }
        }
        result
    };

    let promotions = crate::commands::load_finding_promotions(&tab.er_dir());
    let mut findings: Vec<FlatFinding> = Vec::new();
    let mut resolved_findings: Vec<FlatFinding> = Vec::new();
    let mut dropped_findings: Vec<FlatFinding> = Vec::new();
    if ai.review.is_some() {
        let to_flat = |path: &str, f: &er_engine::ai::Finding| -> FlatFinding {
            let promotions = &promotions;
            let gh = ai.github_comments.as_ref();
            let thread_id = gh
                .and_then(|gc| {
                    gc.comments
                        .iter()
                        .find(|c| {
                            c.finding_ref.as_deref() == Some(f.id.as_str())
                                && c.in_reply_to.is_none()
                        })
                        .map(|c| c.id.clone())
                })
                .or_else(|| {
                    ai.questions.as_ref().and_then(|qs| {
                        qs.questions
                            .iter()
                            .find(|q| {
                                q.finding_ref.as_deref() == Some(f.id.as_str())
                                    && q.in_reply_to.is_none()
                            })
                            .map(|q| q.id.clone())
                    })
                });
            let mut responses: Vec<FindingResponseSnapshot> = f
                .responses
                .iter()
                .map(|r| FindingResponseSnapshot {
                    id: r.id.clone(),
                    author: "AI".to_string(),
                    kind: "ai".to_string(),
                    timestamp: r.timestamp.clone(),
                    body_markdown: r.text.clone(),
                    origin: if er_engine::ai::is_arbiter_ruling(r) {
                        "arbiter".to_string()
                    } else {
                        "finding_response".to_string()
                    },
                    editable: false,
                    deletable: true,
                })
                .collect();
            if let Some(pmap) = pending {
                let pending_key = format!("finding:{}", f.id);
                let is_pending = pmap
                    .lock()
                    .map(|g| g.contains_key(&pending_key))
                    .unwrap_or(false);
                if is_pending {
                    responses.push(FindingResponseSnapshot {
                        id: String::new(),
                        author: "AI".to_string(),
                        kind: "ai".to_string(),
                        timestamp: String::new(),
                        body_markdown: "…thinking".to_string(),
                        origin: "finding_response".to_string(),
                        editable: false,
                        deletable: false,
                    });
                }
            }
            let arbiter =
                ai.arbiter_verdicts
                    .get(&er_engine::ai::finding_key(path, f.line_start, &f.title));
            FlatFinding {
                id: f.id.clone(),
                file: path.to_owned(),
                line: f.line_start,
                hunk_index: f.hunk_index,
                severity: severity_str(f.severity).to_string(),
                confidence: confidence_str(f.confidence).to_string(),
                arbiter_verdict: arbiter.map(|(verdict, _)| {
                    match verdict {
                        er_engine::ai::ArbiterRuling::Kept => "kept",
                        er_engine::ai::ArbiterRuling::Escalated => "escalated",
                        er_engine::ai::ArbiterRuling::Merged => "merged",
                        er_engine::ai::ArbiterRuling::Dropped => "dropped",
                    }
                    .to_string()
                }),
                arbiter_rationale: arbiter.and_then(|(_, rationale)| {
                    (!rationale.trim().is_empty()).then(|| rationale.clone())
                }),
                lens_category: f.lens_category_tag(),
                resolved: f.resolved,
                expert_label: er_engine::ai::expert_label_for_id(&f.lens).map(|s| s.to_string()),
                agent_label: er_engine::ai::agent_label_for_id(&f.lens).to_string(),
                raised_by: f.named_raisers().iter().map(|s| s.to_string()).collect(),
                providers: f.providers.clone(),
                security_stage: f.is_security_stage(),
                title: f.title.clone(),
                message_markdown: f.description.clone(),
                promoted_to: promotions
                    .get(&f.id)
                    .cloned()
                    .or_else(|| f.promoted_to.clone()),
                thread_id,
                responses,
            }
        };
        for (path, f) in &projected_findings {
            let built = to_flat(path, f);
            findings.push(built);
        }
        for (path, f) in &projected_resolved_findings {
            resolved_findings.push(to_flat(path, f));
        }
        for (path, f) in &projected_dropped_findings {
            dropped_findings.push(to_flat(path, f));
        }
    }

    let file_risks: Vec<FileRiskSnapshot> =
        ai.review.as_ref().map(build_file_risks).unwrap_or_default();

    let er_dir = tab.er_dir();
    let has_review_json = std::path::Path::new(&er_dir).join("review.json").exists();
    let eligible_comment_count = ai
        .github_comments
        .as_ref()
        .map(er_engine::ai::count_eligible_github_comments)
        .unwrap_or(0);

    let triage = ai.triage.as_ref().map(|t| {
        let fresh = er_engine::ai::triage_is_fresh(t, &tab.branch_diff_hash);
        TriageSnapshot {
            fresh,
            first_impression: t.first_impression.clone(),
            verdict_primary: er_engine::ai::verdict_primary_str(&t.verdict.primary).to_string(),
            experts: t.verdict.experts.clone(),
            rationale: t.verdict.rationale.clone(),
            confidence: t.verdict.confidence.clone(),
            priority_files: t
                .priority_files
                .iter()
                .map(|pf| TriagePriorityFileSnapshot {
                    path: pf.path.clone(),
                    reason: pf.reason.clone(),
                    risk: pf.risk.as_str().to_string(),
                })
                .collect(),
            files_changed: t.diff_stats.files_changed,
            approx_risk: t.diff_stats.approx_risk.as_str().to_string(),
            domains: t.diff_stats.domains.clone(),
            reach: t.reach.level.as_str().to_string(),
            reach_reason: t.reach.reason.clone(),
            touch_points: t.reach.touch_points.clone(),
            guard: t
                .reach
                .guard
                .as_ref()
                .filter(|g| g.is_evidenced())
                .map(|g| TriageGuardSnapshot {
                    kind: g.kind.clone(),
                    name: g.name.clone(),
                    evidence: g.evidence.clone(),
                }),
            sensitive: t
                .sensitive
                .reasons
                .iter()
                .map(|reason| TriageSensitiveReasonSnapshot {
                    kind: reason.kind.clone(),
                    evidence: reason.evidence.clone(),
                    note: reason.note.clone(),
                })
                .collect(),
            created_at: t.created_at.clone(),
            diff_hash: t.diff_hash.clone(),
            review_update: None,
        }
    });
    let triage = triage.map(|mut t| {
        let review = ai.review.as_ref();
        t.review_update = crate::triage_update::triage_review_update(
            review.is_some_and(|r| r.diff_hash == tab.branch_diff_hash),
            review.map_or("", |r| r.created_at.as_str()),
            &t.priority_files,
            &findings,
            &resolved_findings,
            &dropped_findings,
            &file_risks,
        );
        t
    });

    let checklist = ai.checklist.as_ref().map(|c| ChecklistSnapshot {
        fresh: c.diff_hash == tab.branch_diff_hash,
        items: c
            .items
            .iter()
            .map(|i| ChecklistItemSnapshot {
                id: i.id.clone(),
                text: i.text.clone(),
                category: i.category.clone(),
                checked: i.checked,
                related_findings: i.related_findings.clone(),
                related_files: i.related_files.clone(),
            })
            .collect(),
    });

    let diagrams = ai
        .diagrams
        .iter()
        .map(|d| DiagramSnapshot {
            id: d.id.clone(),
            kind: d.kind.clone(),
            title: d.title.clone(),
            prompt: d.prompt.clone(),
            mermaid: d.mermaid.clone(),
            fresh: d.diff_hash == tab.branch_diff_hash
                || (!tab.diff_hash.is_empty() && d.diff_hash == tab.diff_hash),
            created_at: d.created_at.clone(),
        })
        .collect();

    AiSnapshot {
        fresh: !ai.is_stale,
        stale_reason,
        summary_markdown: ai.summary.clone(),
        agent_summaries: ai.agent_summaries.clone(),
        high,
        med,
        low,
        local_comment_count,
        github_comment_count,
        comments,
        questions,
        notes,
        unpushed,
        threads,
        findings,
        arbiter_dropped: ai.arbiter_effect.dropped,
        arbiter_merged: ai.arbiter_effect.merged,
        arbiter_unmatched: ai.arbiter_effect.unmatched,
        arbiter_regraded: ai.arbiter_effect.regraded,
        file_risks,
        resolved_findings,
        dropped_findings,
        min_trust_default: confidence_str(er_engine::ai::min_trust_for(&ai.arbiter_effect))
            .to_string(),
        review_created_at: ai.review.as_ref().map(|r| r.created_at.clone()),
        review_diff_hash: ai.review.as_ref().map(|r| r.diff_hash.clone()),
        has_review_json,
        eligible_comment_count,
        triage,
        checklist,
        diagrams,
        diagram_presets: diagram_preset_snapshots(),
    }
}

pub fn build_pr_snapshot(tab: &TabState) -> Option<PrSnapshot> {
    let pr = tab.pr_data.as_ref()?;
    Some(PrSnapshot {
        number: pr.number,
        title: pr.title.clone(),
        state: pr.state.clone(),
        base: pr.base_branch.clone(),
        head: pr.head_branch.clone(),
        url: pr.url.clone(),
        author: pr.author.clone(),
    })
}

fn pr_branch_merges(repo_root: &str) -> HashMap<String, String> {
    let Ok(out) = std::process::Command::new("git")
        .args(["config", "--local", "--get-regexp", r"^branch\..*\.merge$"])
        .current_dir(repo_root)
        .output()
    else {
        return HashMap::new();
    };
    if !out.status.success() {
        return HashMap::new();
    }
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|line| {
            let (key, value) = line.split_once(' ')?;
            let name = key.strip_prefix("branch.")?.strip_suffix(".merge")?;
            Some((name.to_string(), value.trim().to_string()))
        })
        .collect()
}

fn detect_pr_meta(
    merges: &HashMap<String, String>,
    merged: &std::collections::HashSet<String>,
    branch: &str,
    base: &str,
) -> (bool, Option<u64>, bool) {
    let pr_number = merges
        .get(branch)
        .and_then(|val| val.strip_prefix("refs/pull/"))
        .and_then(|rest| rest.strip_suffix("/head"))
        .and_then(|n| n.parse::<u64>().ok());

    let is_merged = !base.is_empty() && branch != base && merged.contains(branch);

    (pr_number.is_some(), pr_number, is_merged)
}

fn status_str(status: &FileStatus) -> String {
    match status {
        FileStatus::Added => "added",
        FileStatus::Modified => "modified",
        FileStatus::Deleted => "deleted",
        FileStatus::Renamed(_) => "renamed",
        FileStatus::Copied(_) => "copied",
        FileStatus::Unmerged => "unmerged",
    }
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use er_engine::ai::{ErGitHubComments, GitHubReviewComment};

    #[test]
    fn review_flow_snapshot_keeps_captured_task_identity_and_wire_status() {
        use er_engine::ai::review_flow::{
            FlowState, FlowTaskProgress, FlowTaskStage, FlowTaskStatus, ReviewFlow,
        };

        let mut flow = ReviewFlow::new("captured-hash");
        flow.state = FlowState::Failed {
            reason: "provider failed".into(),
        };
        flow.tasks.push(FlowTaskProgress {
            id: "finder:security".into(),
            stage: FlowTaskStage::Finding,
            lens: Some("security".into()),
            label: "Security review".into(),
            purpose: "Check permissions and sensitive data".into(),
            provider_id: "captured-provider".into(),
            provider_label: "Captured provider".into(),
            model_id: "captured-model".into(),
            model_label: "Captured model".into(),
            status: FlowTaskStatus::Failed,
            error: Some("provider failed".into()),
            background_task_id: Some("exact-background-task".into()),
            round: None,
            total_rounds: None,
        });
        let snapshot = ReviewFlowSnapshot::from_flow(&flow, false);
        let wire = serde_json::to_value(snapshot).unwrap();
        assert_eq!(wire["tasks"][0]["provider_id"], "captured-provider");
        assert_eq!(wire["tasks"][0]["model_id"], "captured-model");
        assert_eq!(wire["tasks"][0]["stage"], "finding");
        assert_eq!(wire["tasks"][0]["status"], "failed");
        assert_eq!(wire["tasks"][0]["error"], "provider failed");
        assert_eq!(
            wire["tasks"][0]["background_task_id"],
            "exact-background-task"
        );
    }
    #[test]
    fn snapshot_inbox_hides_disabled_kinds_and_drops_them_from_unread() {
        use crate::inbox::{InboxItem, InboxTarget};

        let mut state = crate::inbox::InboxState {
            last_refresh_ms: 42,
            ..Default::default()
        };
        state.items.push(InboxItem {
            id: "ci".into(),
            kind: "ci_failed".into(),
            severity: "warning".into(),
            title: "CI failed".into(),
            body: "fail".into(),
            source: "github".into(),
            target: InboxTarget {
                project_id: None,
                repo_root: None,
                remote: None,
                pr_number: None,
                branch: None,
                url: None,
            },
            created_at_ms: 1,
            read_at_ms: None,
            dedupe_key: "ci".into(),
        });
        state.items.push(InboxItem {
            id: "merged".into(),
            kind: "pr_merged".into(),
            severity: "success".into(),
            title: "PR merged".into(),
            body: "ok".into(),
            source: "github".into(),
            target: InboxTarget {
                project_id: None,
                repo_root: None,
                remote: None,
                pr_number: None,
                branch: None,
                url: None,
            },
            created_at_ms: 2,
            read_at_ms: None,
            dedupe_key: "merged".into(),
        });
        let handle = std::sync::Arc::new(std::sync::Mutex::new(state));
        let mut prefs = er_engine::config::InboxConfig::default();
        prefs.show.ci_failed = false;

        let (items, unread, last) = snapshot_inbox(Some(&handle), &prefs);
        assert_eq!(last, 42);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].kind, "pr_merged");
        assert_eq!(items[0].category, "lifecycle");
        assert_eq!(unread, 1);
    }

    #[test]
    fn compute_oid_staleness_rules() {
        assert!(compute_oid_staleness(Some("abc"), Some("abc"), "base", "m").is_none());
        assert!(compute_oid_staleness(None, Some("abc"), "base", "m").is_none());
        assert!(compute_oid_staleness(Some("abc"), None, "base", "m").is_none());
        assert!(compute_oid_staleness(Some(""), Some("abc"), "base", "m").is_none());
        assert!(compute_oid_staleness(Some("abc"), Some(""), "base", "m").is_none());
        let stale = compute_oid_staleness(
            Some("newsha"),
            Some("oldsha"),
            "base",
            "main has new commits on origin — Sync to refresh",
        )
        .expect("differing oids must be stale");
        assert_eq!(stale.kind, "base");
        assert_eq!(
            stale.message,
            "main has new commits on origin — Sync to refresh"
        );

        let pr_stale = compute_oid_staleness(Some("head2"), Some("head1"), "pr_head", "msg")
            .expect("differing oids must be stale");
        assert_eq!(pr_stale.kind, "pr_head");
        assert_eq!(pr_stale.built_from_oid, "head1");
        assert_eq!(pr_stale.latest_oid, "head2");
        assert_eq!(pr_stale.commits_behind, None);
    }

    fn rev_parse(root: &std::path::Path, rev: &str) -> String {
        let out = std::process::Command::new("git")
            .args(["rev-parse", rev])
            .current_dir(root)
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    #[test]
    fn commits_behind_counts_local_commits_and_never_guesses() {
        let tmp = init_repo_with_feature_commit();
        let root = tmp.path().to_string_lossy().to_string();
        let main = rev_parse(tmp.path(), "main");
        let feature = rev_parse(tmp.path(), "feature");

        assert_eq!(commits_behind_cached(&root, &main, &feature), Some(1));
        assert_eq!(commits_behind_cached(&root, &feature, &main), Some(0));
        let missing = "0123456789abcdef0123456789abcdef01234567";
        assert_eq!(commits_behind_cached(&root, &main, missing), None);
    }

    #[test]
    fn local_branch_divergence_counts_unpushed_commits_and_unstaged_files() {
        let tmp = init_repo_with_feature_commit();
        let pr_head = rev_parse(tmp.path(), "main");
        std::fs::write(tmp.path().join("file.txt"), "edited\n").unwrap();
        let mut tab = TabState::new_for_test(vec![]);
        tab.repo_root = tmp.path().to_string_lossy().to_string();
        tab.pr_number = Some(42);
        tab.mode = DiffMode::Branch;
        let unstaged = ScopeStat {
            files: 1,
            additions: 1,
            deletions: 2,
        };

        let div =
            local_branch_divergence_for(&tab, &pr_head, Some(&unstaged)).expect("local PR tab");
        assert_eq!(div.pr_head_oid, pr_head);
        assert_eq!(div.ahead, Some(1));
        assert_eq!(div.unstaged_files, Some(1));

        tab.mode = DiffMode::PrDiff;
        assert!(local_branch_divergence_for(&tab, &pr_head, Some(&unstaged)).is_none());
        tab.mode = DiffMode::Tour;
        assert!(local_branch_divergence_for(&tab, &pr_head, Some(&unstaged)).is_none());

        tab.mode = DiffMode::Branch;
        tab.local_branch_view = Some("feature".to_string());
        assert!(local_branch_divergence_for(&tab, &pr_head, Some(&unstaged)).is_none());
    }

    #[test]
    fn local_branch_divergence_reads_the_checkout_root_of_a_branch_view() {
        let tmp = init_repo_with_feature_commit();
        let pr_head = rev_parse(tmp.path(), "main");
        std::fs::write(tmp.path().join("file.txt"), "edited\n").unwrap();
        let mut tab = TabState::new_for_test(vec![]);
        tab.repo_root = "/nonexistent/project-root".to_string();
        tab.pr_number = Some(42);
        tab.mode = DiffMode::Branch;
        tab.local_branch_view = Some("feature".to_string());
        tab.local_branch_checkout_root = Some(tmp.path().to_string_lossy().to_string());

        let div = local_branch_divergence_for(&tab, &pr_head, Some(&ScopeStat::default()))
            .expect("checked-out branch view");
        assert_eq!(div.ahead, Some(1));
        assert_eq!(div.unstaged_files, Some(1));
    }

    #[test]
    fn pr_diff_head_oid_is_reported_only_while_the_pr_head_is_on_screen() {
        let mut tab = TabState::new_for_test(vec![]);
        tab.preview_head_oid = Some("abc".into());
        tab.last_diff_head_oid = Some("pr-cache-head".into());
        tab.mode = DiffMode::PrDiff;
        assert_eq!(pr_diff_head_oid(&tab).as_deref(), Some("abc"));

        tab.mode = DiffMode::Branch;
        assert_eq!(pr_diff_head_oid(&tab), None);

        tab.remote_repo = Some("o/r".into());
        tab.pr_number = Some(1);
        assert_eq!(pr_diff_head_oid(&tab).as_deref(), Some("abc"));
    }

    #[test]
    fn context_identity_prefers_local_branch_view() {
        let mut tab = TabState::new_for_test(vec![]);
        tab.local_branch_view = Some("feat/a".into());
        tab.current_branch = "other".into();
        tab.base_branch = "origin/main".into();
        let (branch, base) = resolve_context_identity(&tab, None, None);
        assert_eq!(branch, "feat/a");
        assert_eq!(base, "origin/main");
    }

    #[test]
    fn context_identity_falls_back_to_pr_data_when_tab_names_empty() {
        let mut tab = TabState::new_for_test(vec![]);
        tab.current_branch.clear();
        tab.base_branch.clear();
        tab.pr_data = Some(er_engine::github::PrOverviewData {
            number: 1425,
            title: "t".into(),
            body: String::new(),
            state: "OPEN".into(),
            author: "u".into(),
            url: String::new(),
            base_branch: "main".into(),
            head_branch: "feat/from-fork".into(),
            checks: Vec::new(),
            reviewers: Vec::new(),
        });
        let (branch, base) = resolve_context_identity(&tab, None, None);
        assert_eq!(branch, "feat/from-fork");
        assert_eq!(base, "main");
    }

    #[test]
    fn context_identity_falls_back_to_pr_list_cache() {
        let mut tab = TabState::new_for_test(vec![]);
        tab.current_branch.clear();
        tab.base_branch.clear();
        let mut pr = minimal_pr_info(1425, "t");
        pr.head_ref = "feat/from-fork".into();
        pr.base_ref = "main".into();
        let (branch, base) = resolve_context_identity(&tab, None, Some(&pr));
        assert_eq!(branch, "feat/from-fork");
        assert_eq!(base, "main");
    }

    #[test]
    fn context_identity_names_a_pinned_base_by_its_pr_branch() {
        let mut tab = TabState::new_for_test(vec![]);
        tab.base_branch = "refs/er/pr/1507/base".into();
        let mut pr = minimal_pr_info(1507, "t");
        pr.base_ref = "stack-base".into();
        let (_, base) = resolve_context_identity(&tab, None, Some(&pr));
        assert_eq!(base, "stack-base");
    }

    #[test]
    fn pr_info_for_tab_prefers_matching_remote_slug() {
        let mut cache: HashMap<String, Vec<PrInfo>> = HashMap::new();
        let mut own = minimal_pr_info(1425, "own");
        own.head_ref = "feat/own".into();
        own.base_ref = "main".into();
        let mut other = minimal_pr_info(1425, "other");
        other.head_ref = "feat/other".into();
        cache.insert("reshapebiotech/discovery".into(), vec![own]);
        cache.insert("other/repo".into(), vec![other]);

        let mut tab = TabState::new_for_test(vec![]);
        tab.pr_number = Some(1425);
        tab.remote_repo = Some("reshapebiotech/discovery".into());
        let hit = pr_info_for_tab(&tab, &cache).expect("hit");
        assert_eq!(hit.head_ref, "feat/own");
    }

    #[test]
    fn pr_info_for_tab_matches_remote_slug_case_insensitively() {
        let mut cache: HashMap<String, Vec<PrInfo>> = HashMap::new();
        let mut own = minimal_pr_info(1425, "own");
        own.head_ref = "feat/own".into();
        cache.insert("ReshapeBiotech/Discovery".into(), vec![own]);

        let mut tab = TabState::new_for_test(vec![]);
        tab.pr_number = Some(1425);
        tab.remote_repo = Some("reshapebiotech/discovery".into());
        let hit = pr_info_for_tab(&tab, &cache).expect("hit");
        assert_eq!(hit.head_ref, "feat/own");
    }

    fn pr_with(number: u64, head_ref: &str, state: &str) -> PrInfo {
        let mut p = minimal_pr_info(number, "t");
        p.head_ref = head_ref.to_string();
        p.state = state.to_string();
        p
    }

    #[test]
    fn recently_merged_keeps_more_than_the_first_page_newest_first() {
        let mut prs: Vec<PrInfo> = (1..=30)
            .map(|n| {
                let mut p = pr_with(n, "b", "MERGED");
                p.merged_at = Some(format!("2026-09-{n:02}T00:00:00Z"));
                p
            })
            .collect();
        prs.push(pr_with(99, "open", "OPEN"));
        prs.push(pr_with(98, "closed", "CLOSED"));

        let merged = recently_merged_prs(prs);
        let numbers: Vec<u64> = merged.iter().map(|p| p.number).collect();
        assert_eq!(numbers.len(), RECENTLY_MERGED_LIMIT);
        assert!(numbers.len() > 5, "Show more needs more than one page");
        assert_eq!(numbers[0], 30);
        assert!(numbers.windows(2).all(|w| w[0] > w[1]));
    }

    #[test]
    fn tour_token_shares_source_view_token() {
        let app = er_engine::app::App::new_for_test(vec![]);
        let mut tab = TabState::new_for_test(vec![]);

        tab.mode = DiffMode::PrDiff;
        tab.tour_is_pr = false;
        let pr_token = snapshot_view_token(&app, &tab, "pr");
        tab.mode = DiffMode::Tour;
        tab.tour_is_pr = true;
        assert_eq!(
            snapshot_view_token(&app, &tab, "tour"),
            pr_token,
            "tour from PR Diff must share the pr token"
        );

        tab.mode = DiffMode::Branch;
        let branch_token = snapshot_view_token(&app, &tab, "branch");
        tab.mode = DiffMode::Tour;
        tab.tour_is_pr = false;
        assert_eq!(
            snapshot_view_token(&app, &tab, "tour"),
            branch_token,
            "tour from Branch must share the branch token"
        );
        assert_ne!(pr_token, branch_token, "pr and branch views differ");
    }

    #[test]
    fn github_key_prefers_local_pr_number_over_head_ref_collision() {
        let branch = "feature/shell-stores";
        let mut cache: HashMap<String, Vec<PrInfo>> = HashMap::new();
        cache.insert(
            "octo/cat".to_string(),
            vec![pr_with(1308, branch, "OPEN"), pr_with(117, branch, "OPEN")],
        );

        let mut tab = TabState::new_for_test(vec![]);
        tab.local_branch_view = Some(branch.to_string());
        tab.pr_number = Some(117);

        let key = resolve_github_status_key(&tab, &cache);
        assert_eq!(
            key,
            Some(("octo".to_string(), "cat".to_string(), 117)),
            "must resolve the opened PR (#117), not the head_ref collision (#1308)"
        );
    }

    #[test]
    fn github_key_local_pr_tab_restricts_slug_to_own_remote() {
        let branch = "feat/floating-toolbar-design-system";
        let mut cache: HashMap<String, Vec<PrInfo>> = HashMap::new();
        cache.insert(
            "reshapebiotech/design-system".to_string(),
            vec![pr_with(73, branch, "OPEN")],
        );
        cache.insert(
            "VilfredSikker/easy-review".to_string(),
            vec![pr_with(73, "claude/issue-69-reference-highlight", "MERGED")],
        );

        let mut tab = TabState::new_for_test(vec![]);
        tab.local_branch_view = Some(branch.to_string());
        tab.pr_number = Some(73);
        tab.remote_repo = Some("reshapebiotech/design-system".to_string());

        assert_eq!(
            resolve_github_status_key(&tab, &cache),
            Some((
                "reshapebiotech".to_string(),
                "design-system".to_string(),
                73
            )),
            "must resolve the PR in the tab's own repo, not the colliding easy-review#73"
        );
    }

    #[test]
    fn github_key_recovers_slug_when_own_pr_absent_from_cache() {
        let branch = "feature/shell-stores";
        let mut cache: HashMap<String, Vec<PrInfo>> = HashMap::new();
        cache.insert("octo/cat".to_string(), vec![pr_with(1308, branch, "OPEN")]);

        let mut tab = TabState::new_for_test(vec![]);
        tab.local_branch_view = Some(branch.to_string());
        tab.pr_number = Some(117);

        assert_eq!(
            resolve_github_status_key(&tab, &cache),
            Some(("octo".to_string(), "cat".to_string(), 117))
        );
    }

    #[test]
    fn github_key_remote_tab_uses_remote_repo() {
        let cache: HashMap<String, Vec<PrInfo>> = HashMap::new();
        let mut tab = TabState::new_for_test(vec![]);
        tab.remote_repo = Some("octo/cat".to_string());
        tab.pr_number = Some(42);

        assert_eq!(
            resolve_github_status_key(&tab, &cache),
            Some(("octo".to_string(), "cat".to_string(), 42))
        );
    }

    #[test]
    fn github_key_branch_tab_matches_head_ref_preferring_open() {
        let branch = "feature/x";
        let mut cache: HashMap<String, Vec<PrInfo>> = HashMap::new();
        cache.insert(
            "octo/cat".to_string(),
            vec![pr_with(10, branch, "CLOSED"), pr_with(11, branch, "OPEN")],
        );

        let mut tab = TabState::new_for_test(vec![]);
        tab.local_branch_view = Some(branch.to_string());
        tab.pr_number = None;

        assert_eq!(
            resolve_github_status_key(&tab, &cache),
            Some(("octo".to_string(), "cat".to_string(), 11))
        );
    }

    #[test]
    fn github_key_branch_tab_restricts_to_own_remote() {
        let branch = "feature/x";
        let mut cache: HashMap<String, Vec<PrInfo>> = HashMap::new();
        cache.insert("octo/cat".to_string(), vec![pr_with(11, branch, "OPEN")]);
        cache.insert("other/repo".to_string(), vec![pr_with(99, branch, "OPEN")]);

        let mut tab = TabState::new_for_test(vec![]);
        tab.local_branch_view = Some(branch.to_string());
        tab.pr_number = None;
        tab.remote_repo = Some("octo/cat".to_string());

        assert_eq!(
            resolve_github_status_key(&tab, &cache),
            Some(("octo".to_string(), "cat".to_string(), 11)),
            "must match the PR in the tab's own repo, not the colliding repo"
        );
    }

    fn commit_info(hash: &str, subject: &str) -> er_engine::git::CommitInfo {
        er_engine::git::CommitInfo {
            hash: hash.to_string(),
            short_hash: hash.chars().take(7).collect(),
            subject: subject.to_string(),
            author: "octo".to_string(),
            date: "2026-06-01T10:00:00Z".to_string(),
            relative_date: "2026-06-01T10:00:00Z".to_string(),
            file_count: 0,
            adds: 0,
            dels: 0,
            is_merge: false,
            diffstat_known: false,
        }
    }

    fn run_git(dir: &std::path::Path, args: &[&str]) -> String {
        let output = std::process::Command::new("git")
            .args(args)
            .current_dir(dir)
            .output()
            .unwrap_or_else(|e| panic!("failed to run git {args:?}: {e}"));
        assert!(
            output.status.success(),
            "git {:?} failed: {}",
            args,
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).trim().to_string()
    }

    fn init_repo_with_feature_commit() -> tempfile::TempDir {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        run_git(root, &["init", "-b", "main"]);
        run_git(root, &["config", "user.email", "test@example.com"]);
        run_git(root, &["config", "user.name", "Test User"]);
        run_git(root, &["config", "commit.gpgsign", "false"]);
        std::fs::write(root.join("file.txt"), "base\n").unwrap();
        run_git(root, &["add", "file.txt"]);
        run_git(root, &["commit", "-m", "base"]);
        run_git(root, &["checkout", "-b", "feature"]);
        std::fs::write(root.join("file.txt"), "base\nfeature\n").unwrap();
        run_git(root, &["commit", "-am", "feature commit"]);
        tmp
    }

    fn github_comment(outdated: bool, stale: bool) -> GitHubReviewComment {
        GitHubReviewComment {
            id: "gh-1".to_string(),
            timestamp: "2026-01-01T00:00:00Z".to_string(),
            file: "src/foo.rs".to_string(),
            hunk_index: Some(0),
            line_start: Some(10),
            line_end: None,
            line_content: "fn foo() {}".to_string(),
            comment: "This thread is outdated on GitHub".to_string(),
            in_reply_to: None,
            resolved: false,
            source: "github".to_string(),
            github_id: Some(1),
            author: "octo".to_string(),
            synced: true,
            outdated,
            stale,
            context_before: vec![],
            context_after: vec![],
            old_line_start: None,
            hunk_header: String::new(),
            anchor_status: "original".to_string(),
            relocated_at_hash: String::new(),
            finding_ref: None,
            side: "RIGHT".to_string(),
        }
    }

    #[test]
    fn ai_snapshot_marks_github_outdated_comment_stale_for_ui() {
        let mut tab = TabState::new_for_test(vec![]);
        tab.ai.github_comments = Some(ErGitHubComments {
            version: 1,
            diff_hash: "hash".to_string(),
            github: None,
            comments: vec![github_comment(true, false)],
        });

        let snapshot = build_ai_snapshot(&tab, None);

        assert_eq!(snapshot.threads.len(), 1);
        assert!(snapshot.threads[0].stale);
    }

    #[test]
    fn ai_snapshot_includes_diagram_presets_from_engine_catalog() {
        let tab = TabState::new_for_test(vec![]);
        let snapshot = build_ai_snapshot(&tab, None);
        let kinds: Vec<&str> = snapshot
            .diagram_presets
            .iter()
            .map(|p| p.kind.as_str())
            .collect();
        assert_eq!(kinds, vec!["mental-model", "subsystems", "flows"]);
        assert!(snapshot
            .diagram_presets
            .iter()
            .all(|p| !p.label.is_empty() && !p.description.is_empty()));
    }

    #[test]
    fn ai_snapshot_includes_sorted_file_risks_without_findings() {
        use er_engine::ai::{ErFileReview, ErReview, RiskLevel};
        use std::collections::HashMap;

        let mut files = HashMap::new();
        files.insert(
            "z_low.rs".to_string(),
            ErFileReview {
                risk: RiskLevel::Low,
                risk_reason: "minor".into(),
                summary: "low file".into(),
                findings: vec![],
            },
        );
        files.insert(
            "a_high.rs".to_string(),
            ErFileReview {
                risk: RiskLevel::High,
                risk_reason: "critical path".into(),
                summary: "high file".into(),
                findings: vec![],
            },
        );
        files.insert(
            "m_med.rs".to_string(),
            ErFileReview {
                risk: RiskLevel::Medium,
                risk_reason: "touches API".into(),
                summary: "med file".into(),
                findings: vec![],
            },
        );

        let mut tab = TabState::new_for_test(vec![]);
        tab.ai.review = Some(ErReview {
            version: 1,
            diff_hash: "abc".into(),
            created_at: String::new(),
            base_branch: String::new(),
            head_branch: String::new(),
            files,
            file_hashes: HashMap::new(),
        });
        tab.ai.summary = Some("No line findings.".into());

        let snapshot = build_ai_snapshot(&tab, None);

        assert!(snapshot.findings.is_empty());
        assert_eq!(snapshot.high + snapshot.med + snapshot.low, 0);
        assert_eq!(snapshot.file_risks.len(), 3);
        assert_eq!(snapshot.file_risks[0].path, "a_high.rs");
        assert_eq!(snapshot.file_risks[0].risk, "high");
        assert_eq!(snapshot.file_risks[1].path, "m_med.rs");
        assert_eq!(snapshot.file_risks[1].risk, "med");
        assert_eq!(snapshot.file_risks[2].path, "z_low.rs");
        assert_eq!(snapshot.file_risks[2].risk, "low");
        assert_eq!(
            snapshot.summary_markdown.as_deref(),
            Some("No line findings.")
        );
    }

    #[test]
    fn thread_conversion_marks_github_outdated_comment_stale_for_ui() {
        let tab = TabState::new_for_test(vec![]);
        let comment = github_comment(true, false);

        let thread = comment_ref_to_thread(
            &CommentRef::GitHubComment(&comment),
            "src/foo.rs",
            0,
            &tab,
            None,
        );

        assert!(thread.stale);
    }

    #[test]
    fn build_file_snapshot_includes_hunks_only_when_requested() {
        let raw = "diff --git a/src/foo.rs b/src/foo.rs\nindex 0000000..1111111 100644\n--- a/src/foo.rs\n+++ b/src/foo.rs\n@@ -1,2 +1,3 @@\n fn foo() {}\n+fn bar() {}\n fn baz() {}\n";
        let files = er_engine::git::parse_diff(raw);
        assert_eq!(files.len(), 1, "fixture diff should parse one file");
        assert!(!files[0].hunks.is_empty(), "fixture file should have hunks");

        let tab = TabState::new_for_test(files);
        let f = &tab.files[0];

        let with = build_file_snapshot(0, f, &tab, None, true);
        assert_eq!(with.hunks.len(), 1, "fixture has exactly one hunk");
        assert_eq!(with.hunks[0].lines.len(), 3, "context + add + context");
        assert_eq!(with.hunks[0].lines[2].text, "fn baz() {}");
        assert!(!with.is_lazy_stub);
        assert_eq!(with.source_index, 0);

        let without = build_file_snapshot(0, f, &tab, None, false);
        assert!(
            without.hunks.is_empty(),
            "omitted file must not carry hunks"
        );
        assert!(without.is_lazy_stub);
    }

    #[test]
    fn file_snapshot_kind_follows_repo_file_kind_overrides() {
        let file = |path: &str| DiffFile {
            path: path.to_string(),
            status: FileStatus::Modified,
            hunks: Vec::new(),
            adds: 1,
            dels: 0,
            compacted: false,
            raw_hunk_count: 0,
            similarity: None,
        };
        let mut tab = TabState::new_for_test(vec![
            file("src/lib.rs"),
            file("src/lib.test.ts"),
            file("src/api/schema.ts"),
        ]);
        tab.file_kinds =
            er_engine::config::FileKindRepoConfig::new(std::collections::BTreeMap::from([(
                "src/api/schema.ts".to_string(),
                "generated".to_string(),
            )]));

        let kinds: Vec<&str> = tab
            .files
            .iter()
            .enumerate()
            .map(|(i, f)| build_file_snapshot(i, f, &tab, None, false).kind)
            .collect();
        assert_eq!(kinds, vec!["production", "test", "generated"]);
        let plain = build_file_snapshot(0, &tab.files[0], &tab, None, false);
        assert_eq!(plain.old_path, None);
        assert_eq!(plain.similarity, None);
    }

    #[test]
    fn lazy_pure_rename_is_not_a_stub_but_unparsed_content_is() {
        let rename = DiffFile {
            path: "lib/components/qc/ReplicateDeviationSection.svelte".to_string(),
            status: FileStatus::Renamed(
                "routes/quality-control/component/ReplicateDeviationSection.svelte".to_string(),
            ),
            hunks: Vec::new(),
            adds: 0,
            dels: 0,
            compacted: false,
            raw_hunk_count: 0,
            similarity: Some(100),
        };
        let unparsed = DiffFile {
            path: "src/big.rs".to_string(),
            status: FileStatus::Modified,
            hunks: Vec::new(),
            adds: 40,
            dels: 12,
            compacted: false,
            raw_hunk_count: 3,
            similarity: None,
        };

        let mut tab = TabState::new_for_test(vec![rename, unparsed]);
        tab.lazy_mode = true;

        let rename_snap = build_file_snapshot(0, &tab.files[0], &tab, None, true);
        assert!(
            !rename_snap.is_lazy_stub,
            "a pure rename has nothing to load and must not be a perpetual stub"
        );
        assert_eq!(rename_snap.status, "renamed");
        assert_eq!(
            rename_snap.old_path.as_deref(),
            Some("routes/quality-control/component/ReplicateDeviationSection.svelte")
        );
        assert_eq!(rename_snap.similarity, Some(100));

        let unparsed_snap = build_file_snapshot(1, &tab.files[1], &tab, None, true);
        assert!(
            unparsed_snap.is_lazy_stub,
            "an unparsed content file must still be a stub so the loader fetches it"
        );
    }

    #[test]
    fn pr_snapshot_includes_url_and_author_from_pr_data() {
        let mut tab = TabState::new_for_test(vec![]);
        tab.pr_data = Some(er_engine::github::PrOverviewData {
            number: 878,
            title: "Data table sorting".to_string(),
            body: String::new(),
            state: "OPEN".to_string(),
            author: "VilfredSikker".to_string(),
            url: "https://github.com/reshapebiotech/discovery/pull/878".to_string(),
            base_branch: "main".to_string(),
            head_branch: "DEV-3884/data-table-sorting".to_string(),
            checks: Vec::new(),
            reviewers: Vec::new(),
        });

        let pr = build_pr_snapshot(&tab).expect("pr snapshot");

        assert_eq!(pr.number, 878);
        assert_eq!(pr.author, "VilfredSikker");
        assert_eq!(
            pr.url,
            "https://github.com/reshapebiotech/discovery/pull/878"
        );
        assert_eq!(pr.head, "DEV-3884/data-table-sorting");
    }

    #[test]
    fn pr_commit_snapshot_uses_cached_pr_commits() {
        let mut tab = TabState::new_for_test(vec![]);
        tab.pr_number = Some(42);
        tab.local_branch_view = Some("feature".to_string());
        tab.pr_commits = vec![
            commit_info("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", "newest"),
            commit_info("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb", "older"),
        ];

        let commits = build_commits_snapshot(&tab);

        assert_eq!(commits.len(), 2);
        assert_eq!(commits[0].sha, "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        assert_eq!(commits[0].title, "newest");
        assert_eq!(commits[1].sha, "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb");
    }

    #[test]
    fn pr_commit_snapshot_does_not_fallback_to_local_head_history() {
        let tmp = init_repo_with_feature_commit();
        let mut tab = TabState::new_for_test(vec![]);
        tab.repo_root = tmp.path().to_string_lossy().to_string();
        tab.base_branch = "main".to_string();
        tab.current_branch = "feature".to_string();
        tab.local_branch_view = Some("feature".to_string());
        tab.pr_number = Some(42);
        tab.pr_commits = Vec::new();

        let commits = build_commits_snapshot(&tab);

        assert!(commits.is_empty());
    }

    fn pr_tab_app_with_cache(
        pr_number: u64,
        mode: DiffMode,
        last_diff_head_oid: Option<&str>,
        cached_head_oid: &str,
    ) -> (App, PrCache) {
        let mut app = App::new_for_test(vec![]);
        {
            let tab = app.tab_mut();
            tab.repo_root = "/tmp/test".to_string();
            tab.remote_repo = None;
            tab.pr_number = Some(pr_number);
            tab.local_branch_view = Some("feature".to_string());
            tab.mode = mode;
            tab.last_diff_head_oid = last_diff_head_oid.map(str::to_string);
        }
        let mut pr = minimal_pr_info(pr_number, "PR");
        pr.head_ref = "feature".to_string();
        pr.state = "OPEN".to_string();
        pr.head_oid = cached_head_oid.to_string();
        let pr_cache: PrCache = Arc::new(Mutex::new(HashMap::from([(
            "owner/repo".to_string(),
            vec![pr],
        )])));
        (app, pr_cache)
    }

    fn diff_stale_for(app: &App, pr_cache: &PrCache) -> Option<DiffStaleSnapshot> {
        build_snapshot_with_delta(
            app,
            &SnapshotSources {
                pr_cache: Some(pr_cache),
                ..SnapshotSources::default()
            },
        )
        .diff_stale
    }

    #[test]
    fn pr_tab_in_branch_view_lights_pill_when_head_advanced() {
        let (app, pr_cache) = pr_tab_app_with_cache(42, DiffMode::Branch, Some("head1"), "head2");

        let stale = diff_stale_for(&app, &pr_cache).expect("pill should be lit");
        assert_eq!(stale.kind, "pr_head");
        assert_eq!(stale.message, "PR head updated on origin — Sync to refresh");
        assert_eq!(stale.built_from_oid, "head1");
        assert_eq!(stale.latest_oid, "head2");
        assert_eq!(stale.commits_behind, None);
    }

    fn snapshot_with_cache(app: &App, pr_cache: &PrCache) -> AppSnapshot {
        build_snapshot_with_delta(
            app,
            &SnapshotSources {
                pr_cache: Some(pr_cache),
                ..SnapshotSources::default()
            },
        )
    }

    #[test]
    fn active_tab_stale_flag_follows_the_pill() {
        let (app, pr_cache) = pr_tab_app_with_cache(42, DiffMode::Branch, Some("head1"), "head2");
        assert!(snapshot_with_cache(&app, &pr_cache).tabs[0].stale);

        let (app, pr_cache) = pr_tab_app_with_cache(42, DiffMode::Branch, Some("head1"), "head1");
        assert!(!snapshot_with_cache(&app, &pr_cache).tabs[0].stale);
    }

    #[test]
    fn inactive_pr_tab_is_stale_when_its_pr_head_moved() {
        let (mut app, pr_cache) =
            pr_tab_app_with_cache(42, DiffMode::Branch, Some("head1"), "head2");
        let mut working = TabState::new_for_test(vec![]);
        working.repo_root = "/tmp/test".to_string();
        app.tabs.push(working);
        app.tabs.swap(0, 1);
        app.active_tab = 0;

        let snap = snapshot_with_cache(&app, &pr_cache);
        assert!(
            !snap.tabs[0].stale,
            "a working tab without a PR is never PR-stale"
        );
        assert!(snap.tabs[1].stale, "the PR tab's head moved on origin");

        if let Ok(mut cache) = pr_cache.lock() {
            if let Some(prs) = cache.get_mut("owner/repo") {
                prs[0].head_oid = "head1".to_string();
            }
        }
        assert!(!snapshot_with_cache(&app, &pr_cache).tabs[1].stale);
    }

    #[test]
    fn inactive_pr_tab_without_a_baseline_is_not_stale() {
        let (mut app, pr_cache) = pr_tab_app_with_cache(42, DiffMode::Branch, None, "head2");
        app.tabs.push(TabState::new_for_test(vec![]));
        app.active_tab = 1;

        assert!(!snapshot_with_cache(&app, &pr_cache).tabs[0].stale);
    }

    #[test]
    fn pr_tab_stale_flag_agrees_active_and_inactive_across_buckets() {
        let pr = |head: &str| {
            let mut p = minimal_pr_info(42, "PR");
            p.head_oid = head.to_string();
            p
        };
        let pr_cache: PrCache = Arc::new(Mutex::new(HashMap::from([
            ("owner/a".to_string(), vec![pr("headA")]),
            ("owner/b".to_string(), vec![pr("headB")]),
        ])));
        for (built_from, expect_stale) in [("headA", false), ("headB", true)] {
            let mut app = App::new_for_test(vec![]);
            {
                let tab = app.tab_mut();
                tab.repo_root = "/tmp/test".to_string();
                tab.remote_repo = Some("owner/a".to_string());
                tab.pr_number = Some(42);
                tab.mode = DiffMode::PrDiff;
                tab.last_diff_head_oid = Some(built_from.to_string());
            }
            app.tabs.push(TabState::new_for_test(vec![]));

            app.active_tab = 0;
            let active = snapshot_with_cache(&app, &pr_cache);
            app.active_tab = 1;
            let inactive = snapshot_with_cache(&app, &pr_cache).tabs[0].stale;

            assert_eq!(
                active.tabs[0].stale, expect_stale,
                "built from {built_from}"
            );
            assert_eq!(inactive, expect_stale, "built from {built_from}");
            assert_eq!(active.diff_stale.is_some(), expect_stale);
        }
    }

    #[test]
    fn chrome_only_build_recounts_ahead_when_the_pr_head_moves() {
        let tmp = init_repo_with_feature_commit();
        let main = rev_parse(tmp.path(), "main");
        let feature = rev_parse(tmp.path(), "feature");
        let (mut app, pr_cache) = pr_tab_app_with_cache(42, DiffMode::Branch, Some(&main), &main);
        {
            let tab = app.tab_mut();
            tab.repo_root = tmp.path().to_string_lossy().to_string();
            tab.local_branch_view = None;
        }
        let sources = SnapshotSources {
            pr_cache: Some(&pr_cache),
            ..SnapshotSources::default()
        };

        let full = build_snapshot_with_delta(&app, &sources)
            .local_branch_divergence
            .expect("local PR tab in the local branch view");
        assert_eq!(full.ahead, Some(1), "one unpushed commit");
        assert_eq!(full.unstaged_files, Some(0));

        if let Ok(mut cache) = pr_cache.lock() {
            if let Some(prs) = cache.get_mut("owner/repo") {
                prs[0].head_oid = feature.clone();
            }
        }
        let chrome = build_chrome_snapshot(&app, &sources)
            .local_branch_divergence
            .expect("still a local PR tab");
        assert_eq!(chrome.pr_head_oid, feature);
        assert_eq!(chrome.ahead, Some(0), "the push landed");
        assert_eq!(
            chrome.unstaged_files, None,
            "a chrome-only build does not re-read the worktree"
        );
    }

    #[test]
    fn pr_tab_no_pill_when_head_matches() {
        let (app, pr_cache) = pr_tab_app_with_cache(42, DiffMode::Branch, Some("head1"), "head1");

        assert!(diff_stale_for(&app, &pr_cache).is_none());
    }

    #[test]
    fn empty_app_snapshot_matches_the_welcome_condition() {
        let app = App::new_empty();
        let snap = build_snapshot_with_delta(&app, &SnapshotSources::default());
        assert_eq!(snap.branch, "");
        assert!(snap.files.is_empty());
    }

    #[test]
    fn pr_tab_no_pill_when_cache_missing_pr() {
        let (app, _) = pr_tab_app_with_cache(42, DiffMode::Branch, Some("head1"), "head2");
        let mut other = minimal_pr_info(99, "other");
        other.head_oid = "headX".to_string();
        let pr_cache: PrCache = Arc::new(Mutex::new(HashMap::from([(
            "owner/repo".to_string(),
            vec![other],
        )])));

        assert!(diff_stale_for(&app, &pr_cache).is_none());
    }

    #[test]
    fn pr_cache_fingerprint_changes_when_head_oid_changes() {
        let mut pr = minimal_pr_info(42, "PR");
        pr.head_oid = "head1".to_string();
        let cache_v1: PrCache = Arc::new(Mutex::new(HashMap::from([(
            "owner/repo".to_string(),
            vec![pr.clone()],
        )])));

        let mut pr2 = pr;
        pr2.head_oid = "head2".to_string();
        let cache_v2: PrCache = Arc::new(Mutex::new(HashMap::from([(
            "owner/repo".to_string(),
            vec![pr2],
        )])));

        let fp_v1 = pr_cache_fingerprint(Some(&cache_v1), None);
        let fp_v2 = pr_cache_fingerprint(Some(&cache_v2), None);

        assert_ne!(
            fp_v1, fp_v2,
            "a head_oid change with constant PR count must change the fingerprint"
        );
        assert_eq!(fp_v1, pr_cache_fingerprint(Some(&cache_v1), None));
    }

    #[test]
    fn local_branch_commit_snapshot_still_uses_git_log_range() {
        let tmp = init_repo_with_feature_commit();
        let mut tab = TabState::new_for_test(vec![]);
        tab.repo_root = tmp.path().to_string_lossy().to_string();
        tab.base_branch = "main".to_string();
        tab.current_branch = "feature".to_string();
        tab.local_branch_view = Some("feature".to_string());

        let commits = build_commits_snapshot(&tab);

        assert_eq!(commits.len(), 1);
        assert_eq!(commits[0].title, "feature commit");
        assert_eq!(commits[0].additions, Some(1));
        assert_eq!(commits[0].deletions, Some(0));
        assert!(commits[0].unpushed);
    }

    #[test]
    fn local_branch_commit_on_a_remote_ref_is_not_unpushed() {
        let tmp = init_repo_with_feature_commit();
        run_git(
            tmp.path(),
            &["update-ref", "refs/remotes/origin/feature", "feature"],
        );
        let mut tab = TabState::new_for_test(vec![]);
        tab.repo_root = tmp.path().to_string_lossy().to_string();
        tab.base_branch = "main".to_string();
        tab.current_branch = "feature".to_string();
        tab.local_branch_view = Some("feature".to_string());

        let commits = build_commits_snapshot(&tab);

        assert_eq!(commits.len(), 1);
        assert!(!commits[0].unpushed);
    }

    #[test]
    fn pr_commit_snapshot_reads_diffstat_from_the_local_object_db() {
        let tmp = init_repo_with_feature_commit();
        let feature_sha = run_git(tmp.path(), &["rev-parse", "feature"]);
        let mut tab = TabState::new_for_test(vec![]);
        tab.repo_root = tmp.path().to_string_lossy().to_string();
        tab.pr_number = Some(42);
        tab.local_branch_view = Some("feature".to_string());
        tab.pr_commits = vec![
            commit_info(&feature_sha, "feature commit"),
            commit_info("cccccccccccccccccccccccccccccccccccccccc", "not fetched"),
        ];

        let commits = build_commits_snapshot(&tab);

        assert_eq!(commits.len(), 2);
        assert_eq!(commits[0].additions, Some(1));
        assert_eq!(commits[0].deletions, Some(0));
        assert_eq!(commits[1].additions, None);
        assert_eq!(commits[1].deletions, None);
        assert!(commits.iter().all(|c| !c.unpushed));
    }

    #[test]
    fn pr_commit_snapshot_in_history_mode_keeps_unknown_stats_unknown() {
        let tmp = init_repo_with_feature_commit();
        let feature_sha = run_git(tmp.path(), &["rev-parse", "feature"]);
        let mut tab = TabState::new_with_base_unloaded(
            tmp.path().to_string_lossy().to_string(),
            "main".into(),
        )
        .unwrap();
        tab.pr_number = Some(42);
        tab.local_branch_view = Some("feature".to_string());
        tab.pr_commits = vec![
            commit_info(&feature_sha, "feature commit"),
            commit_info("dddddddddddddddddddddddddddddddddddddddd", "not fetched"),
        ];
        tab.set_mode(DiffMode::History);
        assert_eq!(tab.history.as_ref().map(|h| h.commits.len()), Some(2));

        let commits = build_commits_snapshot(&tab);

        assert_eq!(commits.len(), 2);
        assert_eq!(commits[0].additions, Some(1));
        assert_eq!(commits[0].deletions, Some(0));
        assert_eq!(commits[1].additions, None);
        assert_eq!(commits[1].deletions, None);
        assert!(commits.iter().all(|c| !c.unpushed));
    }

    #[test]
    fn pr_commit_snapshot_uses_a_reported_diffstat_without_the_object_db() {
        let mut tab = TabState::new_for_test(vec![]);
        tab.pr_number = Some(42);
        tab.remote_repo = Some("owner/repo".to_string());
        let mut reported = commit_info("eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee", "reported");
        reported.adds = 7;
        reported.dels = 0;
        reported.diffstat_known = true;
        tab.pr_commits = vec![
            reported,
            commit_info("ffffffffffffffffffffffffffffffffffffffff", "unreported"),
        ];

        let commits = build_commits_snapshot(&tab);

        assert_eq!(commits[0].additions, Some(7));
        assert_eq!(commits[0].deletions, Some(0));
        assert_eq!(commits[1].additions, None);
    }

    #[test]
    fn commit_meta_cache_serves_an_unchanged_commit_list_without_recomputing() {
        let key = |shas: &[&str]| CommitMetaKey {
            log_root: "/nonexistent/commit-meta-cache-test".to_string(),
            head_ref: "feature".to_string(),
            pr_head_ref: None,
            listed_by_github: false,
            shas: shas.iter().map(|s| s.to_string()).collect(),
        };
        let calls = std::cell::Cell::new(0);
        let compute = || {
            calls.set(calls.get() + 1);
            CommitMeta::default()
        };
        commit_meta_cached(key(&["a"]), compute);
        commit_meta_cached(key(&["a"]), compute);
        assert_eq!(calls.get(), 1);
        commit_meta_cached(key(&["b", "a"]), compute);
        assert_eq!(calls.get(), 2);
    }

    #[test]
    fn projects_snapshot_includes_remote_only_project_with_recent_pr() {
        let mut tab = TabState::new_for_test(vec![]);
        tab.remote_repo = Some("owner/repo".to_string());
        tab.pr_number = Some(123);

        let file = projects::ProjectsFile {
            projects: vec![projects::ProjectRecord {
                id: "remote-owner-repo".to_string(),
                name: "owner/repo".to_string(),
                root_path: String::new(),
                remote: Some("owner/repo".to_string()),
                dismissed_prs: Vec::new(),
                tracked_prs: Vec::new(),
                tracked_branches: Vec::new(),
                dismissed_branches: Vec::new(),
                recent_prs: vec![projects::RecentPrEntry {
                    number: 123,
                    viewed_at_ms: 10,
                    title: "Cached title fallback".to_string(),
                }],
                saved_prs: Vec::new(),
                auto_triage: false,
                auto_triage_own_prs: false,
                auto_triage_when: "new-and-push".to_string(),
                auto_triage_max_diff_kb: 0,
                review_ignore_globs: Vec::new(),
            }],
            active_id: None,
        };
        let cached_recent = PrInfo {
            number: 123,
            title: "Remote PR title".to_string(),
            head_ref: "feature".to_string(),
            state: "OPEN".to_string(),
            is_draft: false,
            author: "octo".to_string(),
            assignees: Vec::new(),
            reviewers: Vec::new(),
            checks_state: None,
            review_decision: None,
            merged_at: None,
            approved_by_me: false,
            base_ref: "main".to_string(),
            head_oid: "abc123".to_string(),
            updated_at: "2026-05-22T00:00:00Z".to_string(),
            latest_reviewer_states: Vec::new(),
        };
        let pr_cache = Arc::new(Mutex::new(HashMap::from([(
            "owner/repo".to_string(),
            vec![
                cached_recent.clone(),
                PrInfo {
                    number: 456,
                    title: "Another cached repo PR".to_string(),
                    ..cached_recent
                },
            ],
        )])));

        let projects = build_projects_from_file(&file, &tab, Some(&pr_cache), None, None, None);

        assert_eq!(projects.len(), 1);
        assert!(projects[0].remote_only);
        assert!(projects[0].is_active);
        assert!(projects[0].local_branches.is_empty());
        assert!(projects[0].auto_branches.is_empty());
        assert!(projects[0].my_prs.is_empty());
        assert!(projects[0].prs_to_review.is_empty());
        assert!(projects[0].recently_merged.is_empty());
        assert_eq!(projects[0].recent_prs.len(), 1);
        assert_eq!(projects[0].recent_prs[0].title, "Remote PR title");
    }

    #[test]
    fn projects_snapshot_preserves_file_order() {
        let tab = TabState::new_for_test(vec![]);
        let record = |id: &str| projects::ProjectRecord {
            id: id.to_string(),
            name: id.to_string(),
            root_path: format!("/tmp/{id}"),
            remote: None,
            dismissed_prs: Vec::new(),
            tracked_prs: Vec::new(),
            tracked_branches: Vec::new(),
            dismissed_branches: Vec::new(),
            recent_prs: Vec::new(),
            saved_prs: Vec::new(),
            auto_triage: false,
            auto_triage_own_prs: false,
            auto_triage_when: "new-and-push".to_string(),
            auto_triage_max_diff_kb: 0,
            review_ignore_globs: Vec::new(),
        };
        let file = projects::ProjectsFile {
            projects: vec![record("zeta"), record("alpha")],
            active_id: None,
        };
        let snaps = build_projects_from_file(&file, &tab, None, None, None, None);
        let ids: Vec<&str> = snaps.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, vec!["zeta", "alpha"]);
    }

    #[test]
    fn projects_snapshot_includes_review_settings_fields() {
        let tab = TabState::new_for_test(vec![]);
        let file = projects::ProjectsFile {
            projects: vec![projects::ProjectRecord {
                id: "discovery".to_string(),
                name: "discovery".to_string(),
                root_path: "/tmp/discovery".to_string(),
                remote: Some("owner/discovery".to_string()),
                dismissed_prs: Vec::new(),
                tracked_prs: Vec::new(),
                tracked_branches: Vec::new(),
                dismissed_branches: Vec::new(),
                recent_prs: Vec::new(),
                saved_prs: Vec::new(),
                auto_triage: true,
                auto_triage_own_prs: true,
                auto_triage_when: "review-requested".to_string(),
                auto_triage_max_diff_kb: 512,
                review_ignore_globs: vec!["**/*.lock".to_string(), "dist/**".to_string()],
            }],
            active_id: None,
        };

        let projects = build_projects_from_file(&file, &tab, None, None, None, None);

        assert_eq!(projects.len(), 1);
        let p = &projects[0];
        assert!(p.auto_triage);
        assert!(p.auto_triage_own_prs);
        assert_eq!(p.auto_triage_when, "review-requested");
        assert_eq!(p.auto_triage_max_diff_kb, 512);
        assert_eq!(
            p.review_ignore_globs,
            vec!["**/*.lock".to_string(), "dist/**".to_string()]
        );
    }

    fn delta_snap(app: &App, sent: &SentFilesHandle) -> AppSnapshot {
        build_snapshot_with_delta(
            app,
            &SnapshotSources {
                sent_files: Some(sent),
                ..SnapshotSources::default()
            },
        )
    }

    const DELTA_FIXTURE_DIFF: &str = "diff --git a/src/foo.rs b/src/foo.rs\nindex 0000000..1111111 100644\n--- a/src/foo.rs\n+++ b/src/foo.rs\n@@ -1,2 +1,3 @@\n fn foo() {}\n+fn bar() {}\n fn baz() {}\n";
    const DELTA_FIXTURE_DIFF_V2: &str = "diff --git a/src/foo.rs b/src/foo.rs\nindex 0000000..2222222 100644\n--- a/src/foo.rs\n+++ b/src/foo.rs\n@@ -1,2 +1,4 @@\n fn foo() {}\n+fn bar() {}\n+fn qux() {}\n fn baz() {}\n";

    #[test]
    fn precomputed_keys_produce_identical_snapshot() {
        let files = er_engine::git::parse_diff(DELTA_FIXTURE_DIFF);
        let app = er_engine::app::App::new_for_test(files);
        let tab = app.tab();
        let f = &tab.files[0];
        let fresh = build_file_snapshot(0, f, tab, None, true);
        let lines_key = file_lines_key(f);
        let delta_key = file_delta_key(lines_key, &build_hunk_threads(f, tab, None));
        let precomputed =
            build_file_snapshot_with_keys(0, f, tab, None, true, Some((lines_key, delta_key)));
        assert_eq!(fresh.cache_key, precomputed.cache_key);
        assert_eq!(fresh.delta_key, precomputed.delta_key);
        assert_eq!(fresh.hunks.len(), precomputed.hunks.len());
        for (a, b) in fresh.hunks.iter().zip(precomputed.hunks.iter()) {
            assert_eq!(a.header, b.header);
            assert_eq!(a.old_start, b.old_start);
            assert_eq!(a.old_count, b.old_count);
            assert_eq!(a.new_start, b.new_start);
            assert_eq!(a.new_count, b.new_count);
            assert_eq!(a.lines.len(), b.lines.len());
            for (la, lb) in a.lines.iter().zip(b.lines.iter()) {
                assert_eq!(la.old_num, lb.old_num);
                assert_eq!(la.new_num, lb.new_num);
                assert_eq!(la.kind, lb.kind);
                assert_eq!(la.text, lb.text);
            }
        }
        assert_eq!(fresh.is_lazy_stub, precomputed.is_lazy_stub);
    }

    #[test]
    fn differential_snapshot_omits_unchanged_hunks() {
        let files = er_engine::git::parse_diff(DELTA_FIXTURE_DIFF);
        let app = er_engine::app::App::new_for_test(files);
        let sent: SentFilesHandle = Arc::new(Mutex::new(Default::default()));

        let s1 = delta_snap(&app, &sent);
        let f1 = &s1.files[0];
        assert!(!f1.hunks_omitted, "first send must carry hunks");
        assert!(!f1.hunks.is_empty());

        let s2 = delta_snap(&app, &sent);
        let f2 = &s2.files[0];
        assert!(f2.hunks_omitted, "second send should omit unchanged hunks");
        assert!(f2.hunks.is_empty());
        assert!(!f2.is_lazy_stub, "omitted is not a lazy stub");
        assert_eq!(f2.delta_key, f1.delta_key);
        assert_eq!(f2.additions, f1.additions);
        assert_eq!(f2.cache_key, f1.cache_key);
    }

    #[test]
    fn differential_snapshot_resends_on_content_change() {
        let files = er_engine::git::parse_diff(DELTA_FIXTURE_DIFF);
        let mut app = er_engine::app::App::new_for_test(files);
        let sent: SentFilesHandle = Arc::new(Mutex::new(Default::default()));

        let s1 = delta_snap(&app, &sent);
        assert!(delta_snap(&app, &sent).files[0].hunks_omitted);

        app.tab_mut().files = er_engine::git::parse_diff(DELTA_FIXTURE_DIFF_V2);
        let s3 = delta_snap(&app, &sent);
        let f3 = &s3.files[0];
        assert!(!f3.hunks_omitted, "changed file must be resent");
        assert!(!f3.hunks.is_empty());
        assert_ne!(f3.delta_key, s1.files[0].delta_key);
        assert_ne!(f3.cache_key, s1.files[0].cache_key);

        assert!(delta_snap(&app, &sent).files[0].hunks_omitted);
    }

    #[test]
    fn differential_snapshot_resends_when_threads_change() {
        let files = er_engine::git::parse_diff(DELTA_FIXTURE_DIFF);
        let mut app = er_engine::app::App::new_for_test(files);
        let sent: SentFilesHandle = Arc::new(Mutex::new(Default::default()));

        let s1 = delta_snap(&app, &sent);
        assert!(delta_snap(&app, &sent).files[0].hunks_omitted);

        let mut comment = github_comment(false, false);
        comment.file = "src/foo.rs".to_string();
        comment.hunk_index = Some(0);
        comment.line_start = Some(2);
        app.tab_mut().ai.github_comments = Some(ErGitHubComments {
            version: 1,
            diff_hash: "hash".to_string(),
            github: None,
            comments: vec![comment],
        });

        let s3 = delta_snap(&app, &sent);
        let f3 = &s3.files[0];
        assert!(!f3.hunks_omitted, "thread change must resend hunks");
        assert!(
            f3.hunks.iter().any(|h| !h.threads.is_empty()),
            "resent hunks should carry the new thread"
        );
        assert_ne!(f3.delta_key, s1.files[0].delta_key);
        assert_eq!(f3.cache_key, s1.files[0].cache_key);
    }

    #[test]
    fn differential_snapshot_clears_on_view_change_and_reset() {
        let files = er_engine::git::parse_diff(DELTA_FIXTURE_DIFF);
        let mut app = er_engine::app::App::new_for_test(files);
        let sent: SentFilesHandle = Arc::new(Mutex::new(Default::default()));

        let _ = delta_snap(&app, &sent);
        assert!(delta_snap(&app, &sent).files[0].hunks_omitted);

        app.tab_mut().mode = DiffMode::Unstaged;
        let s3 = delta_snap(&app, &sent);
        assert!(
            !s3.files[0].hunks_omitted,
            "new view token must resend hunks"
        );
        assert!(delta_snap(&app, &sent).files[0].hunks_omitted);

        app.tab_mut().mode = DiffMode::Branch;
        assert!(
            delta_snap(&app, &sent).files[0].hunks_omitted,
            "revisit of a remembered view must omit unchanged hunks"
        );

        sent.lock().unwrap().reset();
        assert!(!delta_snap(&app, &sent).files[0].hunks_omitted);
    }

    #[test]
    fn worktrees_meta_cache_recomputes_only_on_key_change() {
        use std::cell::Cell;

        let calls = Cell::new(0u32);
        let compute = || {
            calls.set(calls.get() + 1);
            let mut m = HashMap::new();
            m.insert("/wt".to_string(), (true, Some(7u64), false, None));
            m
        };
        let key = || WorktreesMetaKey {
            repo_root: "/repo".to_string(),
            base_branch: "main".to_string(),
            fingerprint: 0xDEAD_BEEF,
        };

        let v1 = worktrees_meta_cached(key(), compute);
        assert_eq!(calls.get(), 1);
        assert_eq!(v1.get("/wt").cloned(), Some((true, Some(7), false, None)));

        let v2 = worktrees_meta_cached(key(), compute);
        assert_eq!(
            calls.get(),
            1,
            "same worktree set within TTL must reuse cached meta, not respawn git subprocesses"
        );
        assert_eq!(v2.get("/wt").cloned(), Some((true, Some(7), false, None)));

        let changed = WorktreesMetaKey {
            repo_root: "/repo".to_string(),
            base_branch: "main".to_string(),
            fingerprint: 0xFEED_FACE,
        };
        let _ = worktrees_meta_cached(changed, compute);
        assert_eq!(
            calls.get(),
            2,
            "a changed worktree set must invalidate the cache and recompute"
        );
    }

    #[test]
    fn worktrees_meta_cache_holds_entries_for_different_base_branches() {
        use std::cell::Cell;

        let calls = Cell::new(0u32);
        let key_for = |base: &str| WorktreesMetaKey {
            repo_root: "/two-base-repo".to_string(),
            base_branch: base.to_string(),
            fingerprint: 0x0BAD_F00D,
        };

        let _ = worktrees_meta_cached(key_for("main"), || {
            calls.set(calls.get() + 1);
            HashMap::from([("/wt".to_string(), (false, None, false, None))])
        });
        let _ = worktrees_meta_cached(key_for("release/v1"), || {
            calls.set(calls.get() + 1);
            HashMap::from([("/wt".to_string(), (false, None, false, None))])
        });
        assert_eq!(calls.get(), 2);

        let _ = worktrees_meta_cached(key_for("main"), || {
            calls.set(calls.get() + 1);
            HashMap::new()
        });
        let _ = worktrees_meta_cached(key_for("release/v1"), || {
            calls.set(calls.get() + 1);
            HashMap::new()
        });
        assert_eq!(
            calls.get(),
            2,
            "switching between two base branches must not rebuild either entry"
        );
    }

    fn init_repo_with_a_merged_and_an_open_branch() -> tempfile::TempDir {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        run_git(root, &["init", "-b", "main"]);
        run_git(root, &["config", "user.email", "t@example.com"]);
        run_git(root, &["config", "user.name", "t"]);
        run_git(root, &["config", "commit.gpgsign", "false"]);
        std::fs::write(root.join("f.txt"), "one\n").unwrap();
        run_git(root, &["add", "f.txt"]);
        run_git(root, &["commit", "-qm", "base"]);

        run_git(root, &["checkout", "-q", "-b", "merged-branch"]);
        run_git(
            root,
            &["commit", "-q", "--allow-empty", "-m", "merged work"],
        );
        run_git(root, &["checkout", "-q", "main"]);
        run_git(
            root,
            &["merge", "-q", "--no-ff", "-m", "merge", "merged-branch"],
        );

        run_git(root, &["checkout", "-q", "-b", "open-branch"]);
        run_git(root, &["commit", "-q", "--allow-empty", "-m", "open work"]);
        run_git(root, &["checkout", "-q", "main"]);
        tmp
    }

    #[test]
    fn merged_into_base_lists_only_merged_branches() {
        let dir = init_repo_with_a_merged_and_an_open_branch();
        let root = dir.path().to_string_lossy().to_string();

        let merged = merged_into_base(&root, "main");
        assert!(merged.contains("merged-branch"), "got {merged:?}");
        assert!(merged.contains("main"), "the base is merged into itself");
        assert!(
            !merged.contains("open-branch"),
            "an unmerged branch must not be listed: {merged:?}"
        );

        assert!(merged_into_base(&root, "no-such-base").is_empty());
        assert!(merged_into_base(&root, "").is_empty());
    }

    #[test]
    fn merged_branches_skips_the_check_above_the_worktree_threshold() {
        let dir = init_repo_with_a_merged_and_an_open_branch();
        let root = dir.path().to_string_lossy().to_string();

        let at_limit = merged_branches(&root, "main", MAX_WORKTREES_FOR_MERGED_CHECK);
        assert!(
            at_limit.contains("merged-branch"),
            "at the threshold the check still runs: {at_limit:?}"
        );

        let over_limit = merged_branches(&root, "main", MAX_WORKTREES_FOR_MERGED_CHECK + 1);
        assert!(
            over_limit.is_empty(),
            "past the threshold the check is skipped: {over_limit:?}"
        );
        assert!(
            merged_branches(&root, "", 0).is_empty(),
            "an empty base has nothing to compare against"
        );
    }

    #[test]
    fn stack_snapshot_is_none_only_when_there_is_no_checkout() {
        assert!(snapshot_stack_state(false, &StackState::default()).is_none());

        let unknown = snapshot_stack_state(true, &StackState::default())
            .expect("an eligible tab always has a stack snapshot");
        assert!(unknown.layers.is_empty());
        assert!(unknown.unavailable.is_none());
        assert!(!unknown.retryable);
        assert!(!unknown.loading);
        assert!(unknown.trunk.is_empty());
    }

    fn open_pr(number: u64, head: &str, base: &str) -> PrInfo {
        let mut pr = minimal_pr_info(number, "t");
        pr.head_ref = head.to_string();
        pr.base_ref = base.to_string();
        pr.state = "OPEN".to_string();
        pr
    }

    fn pr_list(prs: Vec<PrInfo>) -> HashMap<String, Vec<PrInfo>> {
        HashMap::from([("o/r".to_string(), prs)])
    }

    #[test]
    fn a_pr_with_no_stack_is_not_likely_stacked() {
        let cache = pr_list(vec![
            open_pr(1, "feat/a", "main"),
            open_pr(2, "feat/b", "main"),
        ]);
        assert!(!branch_in_pr_stack("feat/a", Some("o/r"), &cache));
    }

    #[test]
    fn every_layer_of_a_pr_stack_is_likely_stacked() {
        let cache = pr_list(vec![
            open_pr(1, "layer-1", "main"),
            open_pr(2, "layer-2", "layer-1"),
            open_pr(3, "layer-3", "layer-2"),
        ]);
        for branch in ["layer-1", "layer-2", "layer-3"] {
            assert!(branch_in_pr_stack(branch, Some("o/r"), &cache), "{branch}");
        }
    }

    #[test]
    fn closed_prs_trunks_and_other_repos_do_not_make_a_stack() {
        let mut merged_child = open_pr(2, "feat/b", "feat/a");
        merged_child.state = "MERGED".to_string();
        let cache = pr_list(vec![open_pr(1, "feat/a", "main"), merged_child]);
        assert!(!branch_in_pr_stack("feat/a", Some("o/r"), &cache));

        let release = pr_list(vec![
            open_pr(1, "main", "production"),
            open_pr(2, "feat/a", "main"),
        ]);
        assert!(!branch_in_pr_stack("feat/a", Some("o/r"), &release));
        assert!(!branch_in_pr_stack("main", Some("o/r"), &release));

        let stacked = pr_list(vec![open_pr(1, "a", "main"), open_pr(2, "b", "a")]);
        assert!(!branch_in_pr_stack("a", Some("other/repo"), &stacked));
        assert!(branch_in_pr_stack("a", None, &stacked));
    }

    #[test]
    fn stack_snapshot_reports_a_pending_lookup() {
        let state = StackState {
            loading: true,
            ..Default::default()
        };
        let snap = snapshot_stack_state(true, &state).unwrap();
        assert!(snap.loading);
        assert!(snap.layers.is_empty());
    }

    #[test]
    fn stack_snapshot_keeps_the_unavailable_reason() {
        let state = StackState {
            info: Some(er_engine::gh_stack::StackInfo::Unavailable(
                "not in a stack".into(),
            )),
            ..Default::default()
        };
        let snap = snapshot_stack_state(true, &state).unwrap();
        assert_eq!(snap.unavailable.as_deref(), Some("not in a stack"));
        assert!(
            !snap.retryable,
            "a definitive answer must not offer a retry"
        );
        assert!(snap.layers.is_empty());
    }

    #[test]
    fn stack_snapshot_surfaces_a_failed_lookup_reason() {
        let state = StackState {
            info: Some(er_engine::gh_stack::StackInfo::Failed(
                "Failed to run `gh stack view`".into(),
            )),
            ..Default::default()
        };
        let snap = snapshot_stack_state(true, &state).unwrap();
        assert_eq!(
            snap.unavailable.as_deref(),
            Some("Failed to run `gh stack view`")
        );
        assert!(
            snap.retryable,
            "a failed lookup keeps the control retryable"
        );
        assert!(snap.layers.is_empty());
    }

    #[test]
    fn stack_snapshot_numbers_layers_from_the_top() {
        use er_engine::gh_stack::{Stack, StackEntry, StackInfo};

        let entry = |branch: &str, pr: u64, is_current: bool| StackEntry {
            branch: branch.into(),
            pr_number: Some(pr),
            pr_url: Some(format!("https://github.com/o/r/pull/{pr}")),
            pr_state: Some("OPEN".into()),
            is_current,
            is_merged: false,
            is_queued: false,
            needs_rebase: false,
        };
        let stack = Stack {
            trunk: "main".into(),
            current_branch: Some("feat/api".into()),
            entries: vec![entry("feat/ui", 43, false), entry("feat/api", 42, true)],
        };
        let state = StackState {
            info: Some(StackInfo::Stack(stack)),
            ..Default::default()
        };
        let snap = snapshot_stack_state(true, &state).unwrap();
        assert_eq!(snap.size, 2);
        assert_eq!(snap.position, Some(2));
        assert_eq!(snap.trunk, "main");
        assert_eq!(snap.layers[1].branch, "feat/api");
        assert!(snap.layers[1].is_current);
    }

    use er_engine::ai::{ErFileReview, ErReview, Finding};

    fn test_finding(id: &str, resolved: bool, confidence: er_engine::ai::Confidence) -> Finding {
        Finding {
            id: id.to_string(),
            severity: RiskLevel::High,
            lens: "security".to_string(),
            category: "correctness".to_string(),
            raised_by: Vec::new(),
            providers: Vec::new(),
            title: format!("Finding {id}"),
            description: "body".to_string(),
            hunk_index: Some(0),
            line_start: Some(1),
            line_end: None,
            line_content: String::new(),
            stale: false,
            suggestion: String::new(),
            related_files: Vec::new(),
            outside_diff: false,
            confidence,
            verification_plan: String::new(),
            evidence: Vec::new(),
            responses: Vec::new(),
            resolved,
            resolved_note: String::new(),
            resolved_at: String::new(),
            promoted_to: None,
        }
    }

    fn ai_snapshot_with(findings: Vec<Finding>) -> AiSnapshot {
        use std::collections::HashMap;

        let mut files = HashMap::new();
        files.insert(
            "a.rs".to_string(),
            ErFileReview {
                risk: RiskLevel::High,
                risk_reason: "critical".into(),
                summary: String::new(),
                findings,
            },
        );

        let mut tab = TabState::new_for_test(vec![]);
        tab.ai.review = Some(ErReview {
            version: 1,
            diff_hash: "abc".into(),
            created_at: String::new(),
            base_branch: String::new(),
            head_branch: String::new(),
            files,
            file_hashes: HashMap::new(),
        });
        build_ai_snapshot(&tab, None)
    }

    #[test]
    fn ai_snapshot_separates_resolved_and_dropped_findings() {
        let snapshot = ai_snapshot_with(vec![
            test_finding("act", false, er_engine::ai::Confidence::Confirmed),
            test_finding("res", true, er_engine::ai::Confidence::Confirmed),
            test_finding("drp", false, er_engine::ai::Confidence::Dropped),
        ]);

        let ids = |list: &[FlatFinding]| list.iter().map(|f| f.id.clone()).collect::<Vec<_>>();
        assert_eq!(ids(&snapshot.findings), vec!["act"]);
        assert_eq!(ids(&snapshot.resolved_findings), vec!["res"]);
        assert_eq!(ids(&snapshot.dropped_findings), vec!["drp"]);
    }

    #[test]
    fn escalated_dropped_grade_remains_visible_and_respects_resolution() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path();
        std::fs::write(path.join("review.json"), serde_json::to_vec(&serde_json::json!({
            "version": 1, "diff_hash": "hash",
            "files": { "a.rs": { "risk": "medium", "findings": [
                { "id": "open", "severity": "high", "title": "Open", "confidence": "dropped" },
                { "id": "z-open", "severity": "high", "title": "Open", "confidence": "dropped" },
                { "id": "resolved", "severity": "medium", "title": "Resolved", "confidence": "dropped", "resolved": true },
                { "id": "dropped", "severity": "low", "title": "Dropped", "confidence": "dropped" }
            ] } }
        })).unwrap()).unwrap();
        std::fs::write(path.join("arbiter.json"), serde_json::to_vec(&serde_json::json!({
            "version": 1, "diff_hash": "hash", "verdicts": [
                { "id": er_engine::ai::finding_key("a.rs", None, "Open"), "verdict": "escalated" },
                { "id": er_engine::ai::finding_key("a.rs", None, "Resolved"), "verdict": "escalated" }
            ]
        })).unwrap()).unwrap();
        let raw = "diff --git a/a.rs b/a.rs\n--- a/a.rs\n+++ b/a.rs\n@@ -1 +1 @@\n-old\n+new\n";
        let mut tab = TabState::new_for_test(er_engine::git::parse_diff(raw));
        tab.ai = er_engine::ai::load_ai_state(path.to_str().unwrap(), "hash", None);
        let snapshot = build_ai_snapshot(&tab, None);
        assert_eq!(
            snapshot
                .findings
                .iter()
                .map(|f| f.id.as_str())
                .collect::<Vec<_>>(),
            vec!["open"]
        );
        assert_eq!(snapshot.findings[0].confidence, "dropped");
        assert_eq!(
            snapshot.findings[0].arbiter_verdict.as_deref(),
            Some("escalated")
        );
        assert_eq!(
            snapshot
                .resolved_findings
                .iter()
                .map(|f| f.id.as_str())
                .collect::<Vec<_>>(),
            vec!["resolved"]
        );
        assert_eq!(
            snapshot
                .dropped_findings
                .iter()
                .map(|f| f.id.as_str())
                .collect::<Vec<_>>(),
            vec!["dropped"]
        );
        assert_eq!((snapshot.high, snapshot.med, snapshot.low), (1, 0, 0));
        assert_eq!(
            build_file_snapshot(0, &tab.files[0], &tab, None, false).finding_count,
            1
        );
        assert_eq!(
            OtherBucketFacts::read(path.to_str().unwrap()).finding_count,
            1
        );
        let dir = path.to_str().unwrap();
        assert_eq!(
            other_bucket_facts_cached(dir, er_engine::ai::arbiter_overlay_stamp(dir).as_deref())
                .finding_count,
            1
        );
        let arbiter = path.join("arbiter.json");
        let original = std::fs::read(&arbiter).unwrap();
        std::fs::write(
            &arbiter,
            r#"{"version":1,"diff_hash":"older","verdicts":[]}"#,
        )
        .unwrap();
        std::fs::OpenOptions::new()
            .write(true)
            .open(&arbiter)
            .unwrap()
            .set_times(std::fs::FileTimes::new().set_modified(std::time::UNIX_EPOCH))
            .unwrap();
        assert_eq!(
            other_bucket_facts_cached(dir, er_engine::ai::arbiter_overlay_stamp(dir).as_deref())
                .finding_count,
            0
        );
        assert_eq!(
            other_bucket_facts_cached(dir, Some(&original)).finding_count,
            1
        );
        std::fs::write(&arbiter, &original).unwrap();
        assert_eq!(
            other_bucket_facts_cached(dir, er_engine::ai::arbiter_overlay_stamp(dir).as_deref())
                .finding_count,
            1
        );
        std::fs::remove_file(&arbiter).unwrap();
        assert_eq!(
            other_bucket_facts_cached(dir, er_engine::ai::arbiter_overlay_stamp(dir).as_deref())
                .finding_count,
            0
        );
    }

    #[test]
    fn snapshot_carries_matching_escalated_verdict_without_a_line_anchor() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path();
        let key = er_engine::ai::finding_key("a.rs", None, "Needs review");
        std::fs::write(path.join("review.json"), serde_json::to_vec(&serde_json::json!({
            "version": 1, "diff_hash": "hash",
            "files": { "a.rs": { "risk": "medium", "findings": [
                { "id": "f-1", "severity": "medium", "title": "Needs review", "line_start": null, "confidence": "informational" },
                { "id": "f-2", "severity": "medium", "title": "Other", "line_start": null }
            ] } }
        })).unwrap()).unwrap();
        std::fs::write(path.join("arbiter.json"), serde_json::to_vec(&serde_json::json!({
            "version": 1, "diff_hash": "hash", "verdicts": [
                { "id": key, "verdict": "escalated", "confidence": "informational", "rationale": "Evidence conflicts" }
            ]
        })).unwrap()).unwrap();
        let mut tab = TabState::new_for_test(vec![]);
        tab.ai = er_engine::ai::load_ai_state(path.to_str().unwrap(), "hash", None);
        let snapshot = build_ai_snapshot(&tab, None);
        let escalated = snapshot.findings.iter().find(|f| f.id == "f-1").unwrap();
        assert_eq!(escalated.arbiter_verdict.as_deref(), Some("escalated"));
        assert_eq!(
            escalated.arbiter_rationale.as_deref(),
            Some("Evidence conflicts")
        );
        assert_eq!(escalated.confidence, "informational");
        assert_eq!(escalated.severity, "med");
        assert_eq!(escalated.line, None);
        assert_eq!(
            snapshot
                .findings
                .iter()
                .find(|f| f.id == "f-2")
                .unwrap()
                .arbiter_verdict,
            None
        );
    }

    #[test]
    fn projected_active_claim_survives_resolved_general_duplicate() {
        use std::collections::HashMap;

        let mut general = test_finding("general", true, er_engine::ai::Confidence::Confirmed);
        general.lens = "general".into();
        general.title = "same canonical claim".into();
        let mut security = test_finding("security", false, er_engine::ai::Confidence::Confirmed);
        security.lens = "security".into();
        security.title = general.title.clone();

        let mut tab = TabState::new_for_test(vec![]);
        tab.ai.review = Some(ErReview {
            version: 1,
            diff_hash: "abc".into(),
            created_at: String::new(),
            base_branch: String::new(),
            head_branch: String::new(),
            files: HashMap::from([(
                "a.rs".into(),
                ErFileReview {
                    risk: RiskLevel::High,
                    risk_reason: String::new(),
                    summary: String::new(),
                    findings: vec![general, security],
                },
            )]),
            file_hashes: HashMap::new(),
        });
        tab.ai
            .arbiter_graded_keys
            .insert(er_engine::ai::finding_key(
                "a.rs",
                Some(1),
                "same canonical claim",
            ));

        let snapshot = build_ai_snapshot(&tab, None);
        assert_eq!(snapshot.findings.len(), 1);
        assert_eq!(snapshot.findings[0].id, "security");
        assert_eq!(snapshot.resolved_findings.len(), 1);
        assert_eq!(snapshot.resolved_findings[0].id, "general");
        assert_eq!(snapshot.high, 1);
    }

    #[test]
    fn ai_snapshot_carries_the_checklist_items_and_their_freshness() {
        let mut tab = TabState::new_for_test(vec![]);
        tab.branch_diff_hash = "current".into();
        tab.ai.checklist = Some(er_engine::ai::ErChecklist {
            version: 1,
            diff_hash: "older".into(),
            items: vec![
                er_engine::ai::ChecklistItem {
                    id: "c-2".into(),
                    text: "Tests cover the missing severity".into(),
                    category: "tests".into(),
                    checked: true,
                    related_findings: vec!["f-1".into()],
                    related_files: vec!["src/a.rs".into()],
                },
                er_engine::ai::ChecklistItem {
                    id: "c-1".into(),
                    text: "The migration backfills first".into(),
                    category: "schema".into(),
                    checked: false,
                    related_findings: Vec::new(),
                    related_files: Vec::new(),
                },
            ],
        });

        let snapshot = build_ai_snapshot(&tab, None);
        let checklist = snapshot.checklist.expect("the checklist travels");
        assert!(
            !checklist.fresh,
            "written against another diff, so the card marks it stale"
        );
        assert_eq!(
            checklist
                .items
                .iter()
                .map(|i| i.id.as_str())
                .collect::<Vec<_>>(),
            vec!["c-2", "c-1"],
            "file order is the toggle address and must not be re-sorted"
        );
        assert!(checklist.items[0].checked);
        assert_eq!(checklist.items[0].category, "tests");
        assert_eq!(checklist.items[0].related_findings, vec!["f-1".to_string()]);
        assert_eq!(
            checklist.items[0].related_files,
            vec!["src/a.rs".to_string()]
        );

        tab.ai.checklist.as_mut().unwrap().diff_hash = "current".into();
        assert!(build_ai_snapshot(&tab, None).checklist.unwrap().fresh);

        tab.ai.checklist = None;
        assert!(
            build_ai_snapshot(&tab, None).checklist.is_none(),
            "a bucket with no checklist sends null rather than an empty list"
        );
    }

    #[test]
    fn flat_finding_carries_grade_and_lens_category() {
        let snapshot = ai_snapshot_with(vec![test_finding(
            "act",
            false,
            er_engine::ai::Confidence::Informational,
        )]);

        let finding = &snapshot.findings[0];
        assert_eq!(finding.confidence, "informational");
        assert_eq!(finding.lens_category, "security · correctness");
        assert!(!finding.resolved);
    }

    #[test]
    fn flat_finding_carries_provider_and_security_stage_provenance() {
        let mut finding = test_finding("provenance", false, er_engine::ai::Confidence::Confirmed);
        finding.raised_by = vec!["general".into(), "security".into()];
        finding.providers = vec!["provider-a".into(), "provider-b".into()];

        let snapshot = ai_snapshot_with(vec![finding]);
        let finding = &snapshot.findings[0];
        assert_eq!(finding.providers, ["provider-a", "provider-b"]);
        assert!(finding.security_stage);
    }
    fn question_json(
        id: &str,
        author: &str,
        reply_to: Option<&str>,
        action: Option<&str>,
    ) -> er_engine::ai::ReviewQuestion {
        let mut v = serde_json::json!({
            "id": id,
            "timestamp": "2026-10-30T10:00:00Z",
            "file": "src/a.rs",
            "hunk_index": 0,
            "line_start": 3,
            "text": format!("text of {id}"),
            "author": author,
        });
        if let Some(parent) = reply_to {
            v["in_reply_to"] = parent.into();
        }
        if let Some(action) = action {
            v["ai_action"] = action.into();
        }
        serde_json::from_value(v).unwrap()
    }

    fn tab_with_question_thread() -> TabState {
        let mut tab = TabState::new_for_test(vec![]);
        tab.ai.questions = Some(er_engine::ai::ErQuestions {
            version: 1,
            diff_hash: "h".into(),
            questions: vec![
                question_json("q-1", "You", None, None),
                question_json(
                    "q-2",
                    "ai",
                    Some("q-1"),
                    Some(er_engine::ai::AI_ACTION_ELABORATE),
                ),
            ],
        });
        tab
    }

    #[test]
    fn thread_replies_name_the_ai_action_that_wrote_them() {
        let tab = tab_with_question_thread();
        let root = tab.ai.questions.as_ref().unwrap().questions[0].clone();
        let replies = build_replies(&CommentRef::Question(&root), &tab, None);
        assert_eq!(replies.len(), 1);
        assert_eq!(replies[0].kind, "ai");
        assert_eq!(replies[0].ai_action.as_deref(), Some("elaborate"));
        let json = serde_json::to_value(&build_ai_snapshot(&tab, None).threads[0].root).unwrap();
        assert!(json.get("ai_action").is_none(), "{json}");
    }

    #[test]
    fn pending_thinking_reply_carries_the_running_action() {
        let tab = tab_with_question_thread();
        let root = tab.ai.questions.as_ref().unwrap().questions[0].clone();
        let pending: PendingAiReplies = Arc::new(Mutex::new(HashMap::from([(
            "q-1".to_string(),
            PendingAiReply {
                started_at_ms: 1,
                ai_action: Some(er_engine::ai::AI_ACTION_ASK),
            },
        )])));
        let replies = build_replies(&CommentRef::Question(&root), &tab, Some(&pending));
        let thinking = replies.last().unwrap();
        assert_eq!(thinking.body_markdown, "…thinking");
        assert_eq!(thinking.ai_action.as_deref(), Some("ask"));
    }

    #[test]
    fn file_snapshot_carries_the_declared_risk_tier_and_its_rule() {
        let file = |path: &str| DiffFile {
            path: path.to_string(),
            status: FileStatus::Modified,
            hunks: Vec::new(),
            adds: 1,
            dels: 0,
            compacted: false,
            raw_hunk_count: 0,
            similarity: None,
        };
        let mut tab = TabState::new_for_test(vec![file("db/001.sql"), file("src/lib.rs")]);
        tab.risk_rules.project.rules.insert(
            "db/**".to_string(),
            er_engine::config::RiskRule {
                tier: "high".to_string(),
                label: Some("Migrations".to_string()),
            },
        );

        let claimed = build_file_snapshot(0, &tab.files[0], &tab, None, false);
        assert_eq!(claimed.risk_tier, "high");
        let rule = claimed.risk_rule.expect("db/** claims the migration");
        assert_eq!(rule.key, "db/**");
        assert_eq!(rule.label.as_deref(), Some("Migrations"));
        assert_eq!(rule.source.as_str(), "project");

        let unclaimed = build_file_snapshot(1, &tab.files[1], &tab, None, false);
        assert_eq!(unclaimed.risk_tier, "ai");
        assert!(unclaimed.risk_rule.is_none());
    }

    fn tour_json(
        diff_hash: &str,
        created_at: &str,
        summary: Option<&str>,
    ) -> er_engine::ai::ErTour {
        let mut pillar = serde_json::json!({
            "id": "p1",
            "title": "Schema",
            "description": "The migration and its check.",
            "files": [{ "path": "src/a.rs" }],
        });
        if let Some(summary) = summary {
            pillar["summary"] = summary.into();
        }
        serde_json::from_value(serde_json::json!({
            "version": 1,
            "diff_hash": diff_hash,
            "created_at": created_at,
            "pillars": [pillar],
        }))
        .unwrap()
    }

    #[test]
    fn tour_snapshot_without_tour_keeps_source_scope() {
        let mut tab = TabState::new_for_test(vec![]);
        tab.mode = DiffMode::Tour;

        tab.tour_is_pr = true;
        let tour = build_tour_snapshot(&tab);
        assert!(!tour.available);
        assert_eq!(tour.scope, "pr", "local tab entered from PR diff");

        tab.tour_is_pr = false;
        assert_eq!(
            build_tour_snapshot(&tab).scope,
            "branch",
            "entered from branch"
        );

        tab.remote_repo = Some("owner/repo".to_string());
        assert_eq!(
            build_tour_snapshot(&tab).scope,
            "pr",
            "remote tabs are PR-only"
        );
    }

    #[test]
    fn tour_snapshot_carries_pillar_summary_and_provenance() {
        let file = DiffFile {
            path: "src/a.rs".to_string(),
            status: FileStatus::Modified,
            hunks: Vec::new(),
            adds: 1,
            dels: 0,
            compacted: false,
            raw_hunk_count: 0,
            similarity: None,
        };
        let mut tab = TabState::new_for_test(vec![file]);
        tab.mode = DiffMode::Branch;
        tab.ai.tour = Some(tour_json(
            "hash-1",
            "2026-10-30T10:00:00Z",
            Some("Adds the check."),
        ));
        let tour = build_tour_snapshot(&tab);
        assert_eq!(tour.pillars[0].summary_markdown, "Adds the check.");
        assert_eq!(tour.created_at, "2026-10-30T10:00:00Z");
        assert_eq!(tour.diff_hash, "hash-1");

        tab.ai.tour = Some(tour_json("hash-1", "", None));
        assert_eq!(build_tour_snapshot(&tab).pillars[0].summary_markdown, "");
    }

    #[test]
    fn other_bucket_summary_reports_artifacts_and_tour_reuse() {
        let facts = OtherBucketFacts {
            triage_hash: Some("pr-hash".into()),
            review_hash: Some("pr-hash".into()),
            finding_count: 4,
            tour: Some(("pr-hash".into(), "t1".into(), 4)),
        };

        let diverged = summarize_other_bucket("pr", &facts, None, &["local-hash", ""]);
        assert_eq!(
            diverged,
            OtherBucketSnapshot {
                view: "pr".into(),
                has_triage: true,
                has_review: true,
                finding_count: 4,
                pillar_count: 4,
                tour_shared: false,
                same_diff: false,
            }
        );

        let shown = tour_json("pr-hash", "t1", None);
        let reused = summarize_other_bucket("pr", &facts, Some(&shown), &["pr-hash"]);
        assert!(reused.tour_shared);
        assert!(reused.same_diff);

        let own = tour_json("pr-hash", "t2", None);
        assert!(!summarize_other_bucket("pr", &facts, Some(&own), &["pr-hash"]).tour_shared);

        let empty = OtherBucketFacts {
            review_hash: Some(String::new()),
            ..OtherBucketFacts::default()
        };
        assert!(!summarize_other_bucket("pr", &empty, None, &["", "x"]).same_diff);
    }

    #[test]
    fn other_bucket_facts_count_expert_and_professor_findings_without_review_json() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let finding = |id: &str, line: u32| {
            serde_json::json!({
                "id": id, "severity": "medium", "category": "logic",
                "title": format!("finding {id}"), "description": "d",
                "hunk_index": 0, "line_start": line, "line_end": line
            })
        };
        std::fs::create_dir_all(dir.join("experts")).unwrap();
        std::fs::write(
            dir.join("experts/security.json"),
            serde_json::json!({
                "version": 1, "expert_id": "security", "diff_hash": "pr-hash",
                "created_at": "2026-10-30T10:00:00Z",
                "files": {"src/a.rs": {"findings": [finding("s1", 3), finding("s2", 9)]}}
            })
            .to_string(),
        )
        .unwrap();
        std::fs::write(
            dir.join("professor.json"),
            serde_json::json!({
                "version": 1, "diff_hash": "pr-hash",
                "created_at": "2026-10-30T10:05:00Z",
                "files": {"src/b.rs": {"findings": [finding("p1", 5)]}}
            })
            .to_string(),
        )
        .unwrap();

        let facts = OtherBucketFacts::read(dir.to_str().unwrap());
        assert_eq!(facts.review_hash.as_deref(), Some("pr-hash"));
        assert_eq!(facts.finding_count, 3);
        let summary = summarize_other_bucket("pr", &facts, None, &["pr-hash"]);
        assert!(summary.has_review);
        assert!(summary.same_diff);
    }

    #[test]
    fn only_a_local_pr_tabs_review_views_have_an_other_bucket() {
        let mut tab = TabState::new_for_test(vec![]);
        tab.mode = DiffMode::Branch;
        assert!(other_bucket_dir(&tab).is_none(), "no PR, no other view");

        tab.pr_number = Some(7);
        tab.mode = DiffMode::Unstaged;
        assert!(
            other_bucket_dir(&tab).is_none(),
            "Unstaged has its own diff, not the other view's"
        );
    }

    #[test]
    fn check_summary_carries_timing_and_duration() {
        let run = er_engine::github::CheckRun {
            name: "ci".into(),
            status: "COMPLETED".into(),
            conclusion: "SUCCESS".into(),
            url: None,
            started_at: Some("2026-10-30T10:00:00Z".into()),
            completed_at: Some("2026-10-30T10:01:52Z".into()),
            description: None,
        };
        let summary = CheckSummary::from(run);
        assert_eq!(summary.duration_secs, Some(112));
        assert_eq!(summary.started_at.as_deref(), Some("2026-10-30T10:00:00Z"));
    }

    #[test]
    fn triage_and_review_carry_when_and_against_what_they_ran() {
        let mut tab = TabState::new_for_test(vec![]);
        tab.ai.triage = Some(
            serde_json::from_value(serde_json::json!({
                "version": 1,
                "diff_hash": "tri-hash",
                "created_at": "2026-10-30T09:00:00Z",
            }))
            .unwrap(),
        );
        tab.ai.review = Some(er_engine::ai::ErReview {
            version: 1,
            diff_hash: "rev-hash".into(),
            created_at: "2026-10-30T09:30:00Z".into(),
            base_branch: String::new(),
            head_branch: String::new(),
            files: HashMap::new(),
            file_hashes: HashMap::new(),
        });
        let ai = build_ai_snapshot(&tab, None);
        let triage = ai.triage.expect("triage loaded");
        assert_eq!(triage.created_at, "2026-10-30T09:00:00Z");
        assert_eq!(triage.diff_hash, "tri-hash");
        assert_eq!(
            ai.review_created_at.as_deref(),
            Some("2026-10-30T09:30:00Z")
        );
        assert_eq!(ai.review_diff_hash.as_deref(), Some("rev-hash"));

        tab.ai.review = None;
        assert_eq!(build_ai_snapshot(&tab, None).review_created_at, None);
    }

    fn painted_view(snap: &AppSnapshot) -> OptimisticView {
        let tab = snap.tabs.iter().find(|t| t.is_active);
        OptimisticView {
            active_tab: snap.active_tab,
            repo_root: tab.map(|t| t.repo_root.clone()).unwrap_or_default(),
            pr_number: tab.and_then(|t| t.pr_number),
            branch: tab.and_then(|t| t.branch.clone()).unwrap_or_default(),
            mode: snap.mode.clone(),
        }
    }

    #[test]
    fn painted_view_matches_on_working_tab_with_branch() {
        let mut app = App::new_for_test(Vec::new());
        app.tab_mut().current_branch = "feature".into();
        let snap = build_snapshot_with_delta(&app, &SnapshotSources::default());
        assert!(optimistic_view_matches(&app, &painted_view(&snap)));
    }

    #[test]
    fn painted_view_matches_on_local_branch_tab() {
        let mut app = App::new_for_test(Vec::new());
        app.tab_mut().current_branch = "main".into();
        app.tab_mut().local_branch_view = Some("feature".into());
        let snap = build_snapshot_with_delta(&app, &SnapshotSources::default());
        assert!(optimistic_view_matches(&app, &painted_view(&snap)));
    }

    #[test]
    fn painted_view_rejects_a_switched_mode() {
        let mut app = App::new_for_test(Vec::new());
        app.tab_mut().current_branch = "feature".into();
        let snap = build_snapshot_with_delta(&app, &SnapshotSources::default());
        let mut view = painted_view(&snap);
        view.mode = "staged".into();
        assert!(!optimistic_view_matches(&app, &view));
    }
}
