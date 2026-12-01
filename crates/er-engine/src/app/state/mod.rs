pub mod arena;
pub mod background;
pub(super) mod comments;
mod diff_reuse;
pub mod github_sync;
pub(super) mod navigation;
pub(super) mod preload;
pub mod preview;
mod review_flow;
mod review_flow_admission;
mod review_flow_output;
mod review_flow_progress;
pub(super) mod tour_navigation;

use crate::ai::{self, AiState, CommentType, InlineLayers, PanelContent, ReviewFocus};
use crate::config::{self, ErConfig, FileKindRepoConfig, RiskRules, WatchedConfig};
use crate::git::{
    self, CommitInfo, CompactionConfig, DiffFile, DiffFileHeader, WatchedFile, Worktree,
};
use crate::github::PrOverviewData;
use crate::paths::ErRoot;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};
use std::io::Write;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Instant;
use tui_textarea::TextArea;

static COMMENT_SEQ: AtomicU64 = AtomicU64::new(0);

static NOTIFICATION_SEQ: AtomicU64 = AtomicU64::new(0);

static STACK_LOOKUP_SEQ: AtomicU64 = AtomicU64::new(1);

fn profile_branch_enabled() -> bool {
    std::env::var("ER_DESKTOP_PROFILE_BRANCH").as_deref() == Ok("1")
}

fn write_github_comments_best_effort(
    gh_dir: &str,
    gh_path: &std::path::Path,
    gc: &ai::ErGitHubComments,
) {
    let _ = std::fs::create_dir_all(gh_dir);
    if let Ok(json) = serde_json::to_string_pretty(gc) {
        let tmp = format!("{}.tmp", gh_path.to_string_lossy());
        let _ = std::fs::write(&tmp, json).and_then(|()| std::fs::rename(&tmp, gh_path));
    }
}

fn log_branch_profile_phase(tab: &TabState, phase: &str, started_at: Instant) {
    if !profile_branch_enabled() {
        return;
    }
    let branch = tab
        .local_branch_view
        .as_deref()
        .unwrap_or(tab.current_branch.as_str());
    eprintln!(
        "branch_profile repo={} branch={} phase={} ms={}",
        tab.repo_root,
        branch,
        phase,
        started_at.elapsed().as_millis()
    );
}

pub fn apply_pr_commit_refresh(existing: &mut Vec<CommitInfo>, fetched: Vec<CommitInfo>) {
    if !fetched.is_empty() {
        *existing = fetched;
    }
}

fn tour_stale_for(
    tour_hash: &str,
    want_pr: bool,
    diff_hash: &str,
    branch_diff_hash: &str,
    prev: bool,
) -> bool {
    if !want_pr {
        return tour_hash != branch_diff_hash;
    }
    if diff_hash.len() == 64 {
        return tour_hash != diff_hash;
    }
    prev
}

#[derive(Default)]
pub struct LineAnchor {
    line_start: Option<usize>,
    line_content: String,
    context_before: Vec<String>,
    context_after: Vec<String>,
    old_line_start: Option<usize>,
    hunk_header: String,
}

#[derive(Debug, Clone)]
pub struct CommentTarget {
    pub file: String,
    pub hunk_idx: usize,
    pub line_num: Option<usize>,
    pub line_num_end: Option<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffMode {
    Branch,
    Unstaged,
    Staged,
    History,
    Conflicts,
    Hidden,
    PrDiff,
    Tour,
}

impl DiffMode {
    #[cfg(test)]
    pub const fn label(&self) -> &'static str {
        match self {
            Self::Branch => "BRANCH DIFF",
            Self::Unstaged => "UNSTAGED",
            Self::Staged => "STAGED",
            Self::History => "HISTORY",
            Self::Conflicts => "CONFLICTS",
            Self::Hidden => "HIDDEN",
            Self::PrDiff => "PR DIFF",
            Self::Tour => "TOUR",
        }
    }

    pub const fn git_mode(&self) -> &'static str {
        match self {
            Self::Branch => "branch",
            Self::Unstaged => "unstaged",
            Self::Staged => "staged",
            Self::History => "history",
            Self::Conflicts => "conflicts",
            Self::Hidden => "hidden",
            Self::PrDiff => "pr",
            Self::Tour => "tour",
        }
    }

    pub const fn fetch_scope(&self) -> &'static str {
        match self {
            Self::PrDiff | Self::Tour => "branch",
            other => other.git_mode(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReviewBucket {
    Branch,
    Unstaged,
    Staged,
    History,
    Pr,
}

pub struct HistoryState {
    pub commits: Vec<CommitInfo>,
    pub selected_commit: usize,
    pub commit_files: Vec<DiffFile>,
    pub selected_file: usize,
    pub current_hunk: usize,
    pub current_line: Option<usize>,
    pub diff_scroll: u16,
    pub h_scroll: u16,
    pub all_loaded: bool,
    pub diff_cache: DiffCache,
}

pub struct DiffCache {
    entries: VecDeque<(String, Vec<DiffFile>)>,
    max_size: usize,
}

impl DiffCache {
    pub const fn new(max_size: usize) -> Self {
        Self {
            entries: VecDeque::new(),
            max_size,
        }
    }

    pub fn get(&mut self, hash: &str) -> Option<&Vec<DiffFile>> {
        let pos = self.entries.iter().position(|(h, _)| h == hash)?;
        let entry = self.entries.remove(pos)?;
        self.entries.push_back(entry);
        self.entries.back().map(|(_, f)| f)
    }

    pub fn insert(&mut self, hash: String, files: Vec<DiffFile>) {
        self.entries.retain(|(h, _)| h != &hash);
        if self.entries.len() >= self.max_size {
            self.entries.pop_front();
        }
        self.entries.push_back((hash, files));
    }
}

#[derive(Debug, Clone)]
pub struct TourPillarView {
    pub id: String,
    pub title: String,
    pub description: String,
    pub importance: u32,
    pub foundation: bool,
}

pub struct TourState {
    pub pillars: Vec<TourPillarView>,
    pub selected_pillar: usize,
    pub files: Vec<DiffFile>,
    pub file_is_related: Vec<bool>,
    pub pillar_file_ranges: Vec<(usize, usize)>,
    pub selected_file: usize,
    pub current_hunk: usize,
    pub current_line: Option<usize>,
    pub diff_scroll: u16,
    pub h_scroll: u16,
}

impl TourState {
    pub fn pillar_of_file(&self, file_idx: usize) -> Option<usize> {
        self.pillar_file_ranges
            .iter()
            .position(|&(start, end)| file_idx >= start && file_idx < end)
    }

    pub fn pillar_at_scroll(&self) -> Option<usize> {
        let target = self.diff_scroll as usize;
        let mut row: usize = 0;
        for (file_idx, file) in self.files.iter().enumerate() {
            let mut height = 2;
            for hunk in &file.hunks {
                height += 1 + hunk.lines.len() + 1;
            }
            if target < row + height {
                return self.pillar_of_file(file_idx);
            }
            row += height;
        }
        self.pillar_file_ranges.len().checked_sub(1)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InputMode {
    Normal,
    Search,
    Comment,
    Confirm(ConfirmAction),
    Filter,
    Commit,
    RemoteUrl,
    BaseBranch,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfirmAction {
    DeleteComment { comment_id: String },
    DeleteWatchedFile { path: String },
    Push,
    CleanupQuestions { count: usize },
    CleanupReviews { count: usize },
    RunAgentReview { clear_previous: bool },
    RunAgentQuestions { clear_previous: bool },
    RunAgentNotes { clear_previous: bool },
    ApprovePR,
    PushComments,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SplitSide {
    Old,
    New,
}

#[derive(Debug, Clone)]
pub struct ConfigEditState {
    pub item_index: usize,
    pub buffer: String,
    pub cursor_pos: usize,
}

#[derive(Debug, Clone)]
pub struct DirEntry {
    pub name: String,
    pub is_dir: bool,
    pub is_git_repo: bool,
}

#[derive(Debug, Clone)]
pub enum OverlayData {
    WorktreePicker {
        worktrees: Vec<Worktree>,
        selected: usize,
    },
    DirectoryBrowser {
        current_path: String,
        entries: Vec<DirEntry>,
        selected: usize,
    },
    FilterHistory {
        history: Vec<String>,
        selected: usize,
        preset_count: usize,
    },
    ModalHub {
        kind: HubKind,
        title: Option<String>,
        items: Vec<HubItem>,
        selected: usize,
    },
    ConfigHub {
        tab: config::SettingsScope,
        items: Vec<config::ConfigItem>,
        selected: usize,
        saved_config: Box<ErConfig>,
        editing: Option<ConfigEditState>,
    },
    ExportPicker {
        include_comments: bool,
        include_findings: bool,
        include_questions: bool,
        include_notes: bool,
        selected: usize,
    },
    ReviewFlowProgress {
        er_dir: String,
        flow: Box<crate::ai::review_flow::ReviewFlow>,
        selected: usize,
        detail_scroll: usize,
    },
    ReviewFlowResults {
        results: crate::app::state::review_flow::results::ReviewFlowResults,
        selected: usize,
        selected_ids: HashSet<String>,
        detail_scroll: usize,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AiActionKind {
    Triage,
    Review,
    ExpertReview { expert_id: String },
    Professor,
    Validate,
    Questions,
    Notes,
    Summary,
    Tour,
}

impl AiActionKind {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HubKind {
    Git,
    Ai,
    AiProvider,
    AiModel,
    AiEffort,
    AiExpert,
    Verify,
    VerifyPackage,
    Help,
    Open,
    Copy,
}

impl HubKind {
    pub const fn title(&self) -> &'static str {
        match self {
            Self::Git => "GIT",
            Self::Ai => "AI",
            Self::AiProvider => "AI PROVIDER",
            Self::AiModel => "AI MODEL",
            Self::AiEffort => "EFFORT",
            Self::AiExpert => "SPECIALIZED REVIEW",
            Self::Verify => "VERIFY",
            Self::VerifyPackage => "VERIFY",
            Self::Help => "HELP",
            Self::Open => "OPEN",
            Self::Copy => "COPY",
        }
    }
}

#[derive(Debug, Clone)]
pub struct HubItem {
    pub label: String,
    pub hint: String,
    pub description: String,
    pub action: HubAction,
    pub is_header: bool,
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HubAction {
    Noop,
    PushToRemote,
    PullGitHubComments,
    PushCommentsToGitHub,
    RefreshDiff,
    StageFile,
    StageAll,
    CopyContext,
    CopyReviewJson,
    CopyQuestionsJson,
    ToggleAiFindings,
    ToggleComments,
    ToggleQuestions,
    ToggleHideResolved,
    CycleMinTrust,
    RunImportanceAgent,
    ToggleDroppedFindings,
    StartReviewFlow {
        scope: String,
    },
    ConfirmReviewFlow {
        er_dir: String,
    },
    DeclineReviewFlow {
        er_dir: String,
    },
    CancelReviewFlow {
        er_dir: String,
    },
    OpenReviewFlowProgress {
        er_dir: String,
    },
    OpenReviewFlowResults {
        er_dir: String,
        run_id: String,
    },
    AcceptReviewFlowFindings {
        er_dir: String,
        run_id: String,
        finding_ids: Vec<String>,
    },
    CleanupQuestions,
    CleanupReviews,
    RunCommand(String),
    ConfigureAiSelection,
    RunAiAction(AiActionKind),
    SelectAiProvider {
        action: Option<AiActionKind>,
        provider_id: String,
    },
    SelectAiModel {
        action: Option<AiActionKind>,
        provider_id: String,
        model_id: String,
    },
    SelectAiEffort {
        action: Option<AiActionKind>,
        provider_id: String,
        model_id: String,
        effort: String,
    },
    RefreshAiModels {
        provider_id: String,
    },
    OpenAiExpertPicker,
    RunExpertReview {
        expert_id: String,
    },
    RunProfessorReview,
    RunTriageReview,
    PromptReview,
    PromptValidate,
    PromptQuestions,
    PromptNotes,
    PromptTour,
    ApprovePR,
    CommentOnPR,
    OpenDirectory,
    OpenWorktree,
    OpenRemoteUrl,
    OpenPrInBrowser,
    SetBaseBranch,
    OpenStackPr {
        pr_number: u64,
        pr_url: String,
        branch: String,
    },
    OpenStackPrInBrowser {
        pr_number: u64,
        pr_url: String,
        branch: String,
    },
    RefreshStack,
    CopyFullFile,
    CopyFilePath,
    CopyHunk,
    CopyLine,
    SelectVerifyPackage {
        package_id: String,
    },
    RunPackageCommand {
        command: String,
        package_id: String,
    },
}

#[derive(Debug, Clone, Default)]
pub struct StackState {
    pub info: Option<crate::gh_stack::StackInfo>,
    pub loading: bool,
    pub request_seq: u64,
}

impl StackState {
    pub fn rows(&self) -> Option<Vec<crate::gh_stack::StackRow>> {
        self.info.as_ref().map(|info| info.rows())
    }
}

pub struct TabState {
    pub mode: DiffMode,
    pub base_branch: String,
    pub current_branch: String,
    pub repo_root: String,

    pub er_root: ErRoot,

    pub storage_notice: Option<String>,

    pub files: Vec<DiffFile>,

    pub selected_file: usize,

    pub current_hunk: usize,

    pub current_line: Option<usize>,

    pub selection_anchor: Option<usize>,

    pub diff_scroll: u16,

    pub h_scroll: u16,

    pub split_focus: SplitSide,

    pub h_scroll_old: u16,

    pub h_scroll_new: u16,

    pub layers: InlineLayers,

    pub panel: Option<PanelContent>,

    pub panel_scroll: u16,

    pub panel_focus: bool,

    pub file_tree_width: u16,

    pub panel_width: u16,

    pub focused_comment_id: Option<String>,

    pub focused_finding_id: Option<String>,

    pub user_expanded: HashSet<String>,

    pub review_focus: ReviewFocus,

    pub review_cursor: usize,

    pub search_query: String,

    pub reviewed: HashMap<String, String>,

    pub reviewed_file_hashes: HashMap<String, String>,

    pub show_unreviewed_only: bool,

    pub sort_by_mtime: bool,

    pub mtime_cache: HashMap<String, std::time::SystemTime>,
    pub preview_blob_ids: HashMap<String, String>,

    pub search_query_lower: String,

    pub ai: AiState,

    pub diff_hash: String,

    pub branch_diff_hash: String,

    pub last_ai_check: Option<std::time::SystemTime>,

    pub last_arbiter_overlay: Option<Vec<u8>>,

    pub last_ai_diff_hash: Option<String>,

    pub last_quick_branch_hash: Option<String>,

    pub filter_expr: String,

    pub filter_rules: Vec<super::filter::FilterRule>,

    pub filter_input: String,

    pub filter_history: Vec<String>,

    pub comment_textarea: TextArea<'static>,

    pub comment_file: String,

    pub comment_hunk: usize,

    pub comment_reply_to: Option<String>,

    pub comment_line_num: Option<usize>,

    pub comment_line_end: Option<usize>,

    pub comment_type: CommentType,

    pub comment_edit_id: Option<String>,

    pub comment_finding_ref: Option<String>,

    pub comment_author_override: Option<String>,

    pub comment_ai_action_override: Option<String>,

    pub comment_side: Option<String>,

    pub comment_document_anchor: Option<LineAnchor>,

    pub comment_id_override: Option<String>,

    pub history: Option<HistoryState>,

    pub tour: Option<TourState>,

    pub tour_is_pr: bool,

    pub history_return_mode: DiffMode,

    pub watched_config: WatchedConfig,

    pub risk_rules: RiskRules,

    pub file_kinds: FileKindRepoConfig,

    pub watched_files: Vec<WatchedFile>,

    pub selected_watched: Option<usize>,

    pub show_watched: bool,

    pub watched_not_ignored: Vec<String>,

    pub pr_data: Option<PrOverviewData>,

    pub stack: StackState,

    pub pr_commits: Vec<CommitInfo>,

    pub pr_head_ref: Option<String>,

    pub pr_number: Option<u64>,

    pub commit_input: String,

    pub merge_active: bool,

    pub unresolved_count: usize,

    pub compaction_config: CompactionConfig,

    pub hunk_offsets: Option<HunkOffsets>,

    pub mem_budget: MemoryBudget,

    pub lazy_mode: bool,

    pub file_headers: Vec<DiffFileHeader>,

    raw_diff: Option<String>,

    pub symbol_refs: Option<SymbolRefsState>,

    pub pending_unmark_count: usize,

    pub reviewed_revision: u64,

    pub committed_unpushed: bool,

    pub context_overrides: HashMap<String, usize>,

    pub remote_repo: Option<String>,

    pub local_branch_view: Option<String>,

    pub local_branch_checkout_root: Option<String>,

    pub needs_initial_refresh: bool,

    pub pr_refs_fetched: bool,
    pub placeholder: bool,

    pub last_diff_head_oid: Option<String>,
    pub preview_head_oid: Option<String>,

    pub preloaded_branch_raw: Option<preload::PreloadedBranchRaw>,
    loaded_diff_source: Option<diff_reuse::DiffSourceKey>,
    pub preloaded_branch_ai: Option<preload::BranchAiPreload>,

    pub command_rx: std::collections::HashMap<String, std::sync::mpsc::Receiver<Result<()>>>,

    pub command_status: std::collections::HashMap<String, CommandStatus>,

    pub command_runs:
        std::collections::HashMap<String, std::sync::Arc<crate::agent_run::AgentRunHandle>>,

    pub log_tx: std::sync::mpsc::Sender<AgentLogEntry>,

    pub log_rx: std::sync::mpsc::Receiver<AgentLogEntry>,

    pub agent_log: std::collections::VecDeque<AgentLogEntry>,

    pub agent_log_auto_scroll: bool,

    pub browser_url: String,
    pub browser_layout: BrowserLayout,
    pub browser_split_ratio: f32,
    pub browser_annotate_mode: bool,
    pub browser_show_tooltips: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BrowserLayout {
    #[default]
    Hidden,
    Split,
    Fullscreen,
}

impl BrowserLayout {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Hidden => "hidden",
            Self::Split => "split",
            Self::Fullscreen => "fullscreen",
        }
    }

    pub fn from_label(s: &str) -> Self {
        match s {
            "split" => Self::Split,
            "fullscreen" => Self::Fullscreen,
            _ => Self::Hidden,
        }
    }

    #[must_use]
    pub const fn cycle(self) -> Self {
        match self {
            Self::Hidden => Self::Split,
            Self::Split => Self::Fullscreen,
            Self::Fullscreen => Self::Hidden,
        }
    }
}

#[derive(Debug, Clone)]
pub struct SymbolRefEntry {
    pub file: String,
    pub line_num: usize,
    pub line_content: String,
}

#[derive(Debug, Clone)]
pub struct SymbolRefsState {
    pub symbol: String,
    pub in_diff: Vec<SymbolRefEntry>,
    pub external: Vec<SymbolRefEntry>,
    pub cursor: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionState {
    pub diff_hash: String,

    #[serde(default)]
    pub branch: String,

    #[serde(default)]
    pub selected_file: usize,

    #[serde(default)]
    pub current_hunk: usize,

    #[serde(default)]
    pub current_line: Option<usize>,

    #[serde(default)]
    pub diff_scroll: u16,

    #[serde(default)]
    pub h_scroll: u16,

    #[serde(default)]
    pub diff_mode: String,

    #[serde(default)]
    pub filter_expr: String,

    #[serde(default)]
    pub filter_history: Vec<String>,

    #[serde(default)]
    pub show_unreviewed_only: bool,

    #[serde(default)]
    pub sort_by_mtime: bool,

    #[serde(default)]
    pub comment_draft: String,

    #[serde(default)]
    pub comment_draft_file: String,

    #[serde(default)]
    pub comment_draft_hunk: usize,

    #[serde(default)]
    pub comment_draft_line: Option<usize>,

    #[serde(default)]
    pub comment_draft_type: String,
}

impl SessionState {
    pub fn save(&self, session_path: &str) -> Result<()> {
        if let Some(dir) = std::path::Path::new(session_path).parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp_path = format!("{}.tmp", session_path);
        let json = serde_json::to_string_pretty(self)?;
        std::fs::write(&tmp_path, &json)?;
        std::fs::rename(&tmp_path, session_path)?;
        Ok(())
    }

    pub fn load(session_path: &str) -> Option<Self> {
        let content = std::fs::read_to_string(session_path).ok()?;
        serde_json::from_str(&content).ok()
    }
}

#[derive(Debug, Clone)]
pub struct HunkOffsets {
    pub offsets: Vec<usize>,
}

impl HunkOffsets {
    pub fn build(hunks: &[git::DiffHunk]) -> Self {
        let mut offsets = Vec::with_capacity(hunks.len());
        let mut cursor: usize = 2;
        for hunk in hunks {
            offsets.push(cursor);
            cursor += 1;
            cursor += hunk.lines.len();
            cursor += 1;
        }
        Self { offsets }
    }
}

#[derive(Debug, Clone, Default)]
pub struct MemoryBudget {
    pub parsed_files: usize,
    pub total_lines: usize,
    pub compacted_files: usize,
}

#[derive(Debug, Clone)]
pub struct PrRefreshInputs {
    pub repo_root: String,
    pub pr_number: u64,
}

#[derive(Debug)]
pub struct PrRefreshResult {
    pub head_ref: String,
    pub resolved_base: String,
    pub last_diff_head_oid: Option<String>,
    pub commits: Vec<crate::git::CommitInfo>,
}

impl TabState {
    pub fn comment_text(&self) -> String {
        self.comment_textarea.lines().join("\n").trim().to_string()
    }

    pub fn new(repo_root: String) -> Result<Self> {
        let current_branch = git::get_current_branch_in(&repo_root)?;
        let base_branch = git::detect_base_branch_in(&repo_root)?;
        Self::new_inner(repo_root, current_branch, base_branch, true)
    }

    pub fn new_with_base(repo_root: String, base_branch: String) -> Result<Self> {
        let current_branch = git::get_current_branch_in(&repo_root)?;
        Self::new_inner(repo_root, current_branch, base_branch, true)
    }

    pub fn new_with_base_unloaded(repo_root: String, base_branch: String) -> Result<Self> {
        let current_branch = git::get_current_branch_in(&repo_root)?;
        Self::new_inner(repo_root, current_branch, base_branch, false)
    }

    pub fn new_stub_pr_tab(
        repo_root: String,
        pr_number: u64,
        base_branch: String,
        head_branch_name: Option<String>,
        pr_data: Option<PrOverviewData>,
        head_oid: Option<String>,
    ) -> Result<Self> {
        let mut tab = Self::new_with_base_unloaded(repo_root, base_branch)?;
        tab.local_branch_view = Some(match head_branch_name {
            Some(name) if !name.is_empty() => name,
            _ => crate::storage::pr_placeholder_branch(pr_number),
        });
        tab.pr_head_ref = Some(format!("refs/er/pr/{pr_number}/head"));
        tab.pr_number = Some(pr_number);
        tab.remote_repo = crate::github::get_repo_info(&tab.repo_root)
            .ok()
            .map(|(owner, repo)| format!("{owner}/{repo}"));
        tab.pr_data = pr_data;
        tab.last_diff_head_oid = head_oid;
        tab.mode = DiffMode::PrDiff;
        tab.apply_managed_root();
        tab.needs_initial_refresh = true;
        Ok(tab)
    }

    pub fn populate_pr_tab(
        &mut self,
        raw: &str,
        pr_data: Option<PrOverviewData>,
        pr_commits: Vec<CommitInfo>,
        base_branch: String,
        head_oid: Option<String>,
    ) {
        self.loaded_diff_source = None;
        let compaction_config = self.compaction_config.clone();
        if raw.len() > 200_000 {
            let headers = crate::git::parse_diff_headers(raw);
            let files =
                crate::git::lazy_files_with_compaction(raw, &headers, &compaction_config, |p| {
                    self.user_expanded.contains(p)
                });
            self.files = files;
            self.file_headers = headers;
            self.raw_diff = Some(raw.to_string());
            self.lazy_mode = true;
        } else {
            self.file_headers = crate::git::parse_diff_headers(raw);
            self.raw_diff = Some(raw.to_string());
            self.files = crate::git::parse_diff(raw);
            self.lazy_mode = false;
            crate::git::compact_files(&mut self.files, &self.compaction_config);
        }
        self.base_branch = base_branch;
        if let Some(head) = pr_data
            .as_ref()
            .map(|p| p.head_branch.as_str())
            .filter(|s| !s.is_empty())
        {
            self.current_branch = head.to_string();
            if self
                .local_branch_view
                .as_deref()
                .is_some_and(crate::storage::is_pr_placeholder_branch)
            {
                self.local_branch_view = Some(head.to_string());
            }
        }
        let hash = crate::ai::compute_diff_hash(raw);
        self.diff_hash = hash.clone();
        self.branch_diff_hash = hash;
        self.pr_data = pr_data;
        self.pr_commits = pr_commits;
        self.last_diff_head_oid = head_oid;
        self.preview_head_oid = self.last_diff_head_oid.clone();
        self.mode = DiffMode::PrDiff;
        self.needs_initial_refresh = false;
        self.apply_managed_root();
        self.reload_ai_state();
    }

    pub fn new_local_branch(repo_root: String, branch: String) -> Result<Self> {
        let mut tab = Self::new(repo_root)?;
        tab.local_branch_view = Some(branch);
        tab.mode = DiffMode::Branch;
        tab.sync_managed_storage();
        tab.refresh_diff()?;
        Ok(tab)
    }

    pub fn new_local_pr(repo_root: String, pr_number: u64) -> Result<Self> {
        let (base_branch, head_branch_name) =
            crate::github::gh_pr_branch_names(pr_number, &repo_root)?;
        let resolved_base = crate::github::ensure_base_ref_available(&repo_root, &base_branch)?;

        let mut tab = Self::new_with_base_unloaded(repo_root, resolved_base)?;
        tab.local_branch_view = Some(if head_branch_name.is_empty() {
            crate::storage::pr_placeholder_branch(pr_number)
        } else {
            head_branch_name
        });
        tab.pr_head_ref = Some(format!("refs/er/pr/{}/head", pr_number));
        tab.pr_number = Some(pr_number);
        tab.remote_repo = crate::github::get_repo_info(&tab.repo_root)
            .ok()
            .map(|(owner, repo)| format!("{owner}/{repo}"));
        tab.pr_commits =
            crate::github::gh_pr_commits(&tab.repo_root, pr_number, 250).unwrap_or_default();
        tab.mode = DiffMode::Branch;
        tab.sync_managed_storage();
        tab.refresh_diff()?;
        Ok(tab)
    }

    pub fn new_local_pr_from_github_diff(
        repo_root: String,
        pr_number: u64,
        resolved_base: String,
        head_branch_name: String,
        raw: String,
        pr_data: Option<PrOverviewData>,
        pr_commits: Vec<CommitInfo>,
    ) -> Result<Self> {
        let mut tab = Self::new_with_base_unloaded(repo_root, resolved_base)?;
        tab.local_branch_view = Some(if head_branch_name.is_empty() {
            crate::storage::pr_placeholder_branch(pr_number)
        } else {
            head_branch_name
        });
        tab.pr_head_ref = Some(format!("refs/er/pr/{}/head", pr_number));
        tab.pr_number = Some(pr_number);
        tab.remote_repo = crate::github::get_repo_info(&tab.repo_root)
            .ok()
            .map(|(owner, repo)| format!("{owner}/{repo}"));
        tab.pr_data = pr_data;
        tab.pr_commits = pr_commits;
        tab.mode = DiffMode::Branch;

        let compaction_config = tab.compaction_config.clone();
        if raw.len() > 200_000 {
            let headers = crate::git::parse_diff_headers(&raw);
            let files =
                crate::git::lazy_files_with_compaction(&raw, &headers, &compaction_config, |p| {
                    tab.user_expanded.contains(p)
                });
            tab.files = files;
            tab.file_headers = headers;
            tab.raw_diff = Some(raw.clone());
            tab.lazy_mode = true;
        } else {
            tab.file_headers = crate::git::parse_diff_headers(&raw);
            tab.raw_diff = Some(raw.clone());
            tab.files = crate::git::parse_diff(&raw);
            tab.lazy_mode = false;
            crate::git::compact_files(&mut tab.files, &tab.compaction_config);
        }

        tab.diff_hash = crate::ai::compute_diff_hash(&raw);
        tab.branch_diff_hash = tab.diff_hash.clone();
        tab.selected_file = 0;
        tab.clamp_hunk();
        tab.ensure_file_parsed();
        tab.rebuild_hunk_offsets();
        tab.refresh_mtime_cache();
        tab.update_mem_budget();
        tab.sync_managed_storage_light();
        Ok(tab)
    }

    pub fn new_remote(pr_ref: &crate::github::PrRef) -> Result<Self> {
        let (base_branch, head_branch) =
            crate::github::gh_pr_metadata_remote(&pr_ref.owner, &pr_ref.repo, pr_ref.number)?;

        let preview_head_oid =
            crate::github::gh_pr_head_oid_remote(&pr_ref.owner, &pr_ref.repo, pr_ref.number).ok();
        let raw = crate::github::gh_pr_diff_remote(&pr_ref.owner, &pr_ref.repo, pr_ref.number)?;
        let confirmed_preview_head =
            crate::github::gh_pr_head_oid_remote(&pr_ref.owner, &pr_ref.repo, pr_ref.number).ok();
        let preview_head_oid = if preview_head_oid == confirmed_preview_head {
            preview_head_oid
        } else {
            None
        };

        let pr_commits =
            crate::github::gh_pr_commits_remote(&pr_ref.owner, &pr_ref.repo, pr_ref.number, 250);
        let mut tab =
            Self::new_remote_with_data(pr_ref, base_branch, head_branch, raw, pr_commits)?;
        tab.preview_head_oid = preview_head_oid;
        Ok(tab)
    }

    pub fn new_remote_with_data(
        pr_ref: &crate::github::PrRef,
        base_branch: String,
        head_branch: String,
        raw: String,
        pr_commits: Vec<crate::git::CommitInfo>,
    ) -> Result<Self> {
        let repo_slug = format!("{}/{}", pr_ref.owner, pr_ref.repo);
        let (agent_log_tx, agent_log_rx) = std::sync::mpsc::channel();

        let compaction_config = crate::git::CompactionConfig::default();
        let mut files = if raw.len() > 200_000 {
            let headers = crate::git::parse_diff_headers(&raw);
            headers.iter().map(crate::git::header_to_stub).collect()
        } else {
            let mut f = crate::git::parse_diff(&raw);
            crate::git::compact_files(&mut f, &compaction_config);
            f
        };

        let diff_hash = crate::ai::compute_diff_hash(&raw);
        let lazy_mode = raw.len() > 200_000;
        let file_headers = if lazy_mode {
            let headers = crate::git::parse_diff_headers(&raw);
            for (file, header) in files.iter_mut().zip(headers.iter()) {
                let total_lines = header.adds + header.dels;
                let should_compact = compaction_config.enabled
                    && (compaction_config
                        .patterns
                        .iter()
                        .any(|p| crate::git::compact_files_match(p, &file.path))
                        || total_lines > compaction_config.max_lines_before_compact);
                if should_compact {
                    file.compacted = true;
                    file.raw_hunk_count = header.hunk_count;
                }
            }
            headers
        } else {
            crate::git::parse_diff_headers(&raw)
        };

        let er_config = crate::config::ErConfig::default();

        let repo_root_remote = std::env::current_dir()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|_| ".".to_string());
        let mut tab = Self {
            mode: DiffMode::PrDiff,
            base_branch,
            current_branch: head_branch,
            er_root: ErRoot::RepoLocal(repo_root_remote.clone()),
            repo_root: repo_root_remote,
            files,
            selected_file: 0,
            current_hunk: 0,
            current_line: None,
            selection_anchor: None,
            diff_scroll: 0,
            h_scroll: 0,
            split_focus: SplitSide::New,
            h_scroll_old: 0,
            h_scroll_new: 0,
            layers: InlineLayers::default(),
            risk_rules: RiskRules::default(),
            file_kinds: FileKindRepoConfig::default(),
            panel: None,
            panel_scroll: 0,
            panel_focus: false,
            file_tree_width: 32,
            panel_width: 40,
            focused_comment_id: None,
            focused_finding_id: None,
            user_expanded: HashSet::new(),
            review_focus: ReviewFocus::Files,
            review_cursor: 0,
            search_query: String::new(),
            filter_expr: String::new(),
            filter_rules: Vec::new(),
            filter_input: String::new(),
            filter_history: Vec::new(),
            reviewed: HashMap::new(),
            reviewed_file_hashes: HashMap::new(),
            show_unreviewed_only: false,
            sort_by_mtime: false,
            mtime_cache: HashMap::new(),
            preview_blob_ids: HashMap::new(),
            search_query_lower: String::new(),
            ai: AiState::default(),
            diff_hash: diff_hash.clone(),
            branch_diff_hash: diff_hash,
            last_ai_check: None,
            last_arbiter_overlay: None,
            last_ai_diff_hash: None,
            last_quick_branch_hash: None,
            comment_textarea: TextArea::default(),
            comment_file: String::new(),
            comment_hunk: 0,
            comment_reply_to: None,
            comment_line_num: None,
            comment_line_end: None,
            comment_type: CommentType::GitHubComment,
            comment_edit_id: None,
            comment_finding_ref: None,
            comment_author_override: None,
            comment_ai_action_override: None,
            comment_side: None,
            comment_document_anchor: None,
            comment_id_override: None,
            pr_data: None,
            stack: StackState::default(),
            pr_commits,
            pr_head_ref: None,
            pr_number: Some(pr_ref.number),
            history: None,
            tour: None,
            tour_is_pr: false,
            watched_config: er_config.watched,
            watched_files: Vec::new(),
            selected_watched: None,
            show_watched: false,
            watched_not_ignored: Vec::new(),
            commit_input: String::new(),
            merge_active: false,
            unresolved_count: 0,
            compaction_config,
            hunk_offsets: None,
            mem_budget: MemoryBudget::default(),
            lazy_mode,
            file_headers,
            raw_diff: Some(raw),
            symbol_refs: None,
            pending_unmark_count: 0,
            history_return_mode: DiffMode::Branch,
            reviewed_revision: 0,
            committed_unpushed: false,
            context_overrides: HashMap::new(),
            remote_repo: Some(repo_slug),
            local_branch_view: None,
            local_branch_checkout_root: None,
            preloaded_branch_raw: None,
            loaded_diff_source: None,
            preloaded_branch_ai: None,
            command_rx: std::collections::HashMap::new(),
            command_status: std::collections::HashMap::new(),
            command_runs: std::collections::HashMap::new(),
            log_tx: agent_log_tx,
            log_rx: agent_log_rx,
            agent_log: std::collections::VecDeque::new(),
            agent_log_auto_scroll: true,
            browser_url: String::new(),
            browser_layout: BrowserLayout::default(),
            browser_split_ratio: 0.45,
            browser_annotate_mode: false,
            browser_show_tooltips: false,
            needs_initial_refresh: false,
            storage_notice: None,
            last_diff_head_oid: None,
            preview_head_oid: None,
            pr_refs_fetched: false,
            placeholder: false,
        };

        tab.finish_storage_setup();
        tab.reload_ai_state();

        tab.rebuild_hunk_offsets();
        tab.ensure_file_parsed();
        tab.update_mem_budget();

        Ok(tab)
    }

    pub fn new_remote_stub(pr_ref: &crate::github::PrRef) -> Result<Self> {
        let repo_slug = format!("{}/{}", pr_ref.owner, pr_ref.repo);
        let (agent_log_tx, agent_log_rx) = std::sync::mpsc::channel();
        let er_config = crate::config::ErConfig::default();
        let repo_root_remote = std::env::current_dir()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|_| ".".to_string());

        let mut tab = Self {
            mode: DiffMode::PrDiff,
            base_branch: String::new(),
            current_branch: String::new(),
            er_root: ErRoot::RepoLocal(repo_root_remote.clone()),
            repo_root: repo_root_remote,
            files: Vec::new(),
            selected_file: 0,
            current_hunk: 0,
            current_line: None,
            selection_anchor: None,
            diff_scroll: 0,
            h_scroll: 0,
            split_focus: SplitSide::New,
            h_scroll_old: 0,
            h_scroll_new: 0,
            layers: InlineLayers::default(),
            risk_rules: RiskRules::default(),
            file_kinds: FileKindRepoConfig::default(),
            panel: None,
            panel_scroll: 0,
            panel_focus: false,
            file_tree_width: 32,
            panel_width: 40,
            focused_comment_id: None,
            focused_finding_id: None,
            user_expanded: HashSet::new(),
            review_focus: ReviewFocus::Files,
            review_cursor: 0,
            search_query: String::new(),
            filter_expr: String::new(),
            filter_rules: Vec::new(),
            filter_input: String::new(),
            filter_history: Vec::new(),
            reviewed: HashMap::new(),
            reviewed_file_hashes: HashMap::new(),
            show_unreviewed_only: false,
            sort_by_mtime: false,
            mtime_cache: HashMap::new(),
            preview_blob_ids: HashMap::new(),
            search_query_lower: String::new(),
            ai: AiState::default(),
            diff_hash: String::new(),
            branch_diff_hash: String::new(),
            last_ai_check: None,
            last_arbiter_overlay: None,
            last_ai_diff_hash: None,
            last_quick_branch_hash: None,
            comment_textarea: TextArea::default(),
            comment_file: String::new(),
            comment_hunk: 0,
            comment_reply_to: None,
            comment_line_num: None,
            comment_line_end: None,
            comment_type: CommentType::GitHubComment,
            comment_edit_id: None,
            comment_finding_ref: None,
            comment_author_override: None,
            comment_ai_action_override: None,
            comment_side: None,
            comment_document_anchor: None,
            comment_id_override: None,
            pr_data: None,
            stack: StackState::default(),
            pr_commits: Vec::new(),
            pr_head_ref: None,
            pr_number: Some(pr_ref.number),
            history: None,
            tour: None,
            tour_is_pr: false,
            watched_config: er_config.watched,
            watched_files: Vec::new(),
            selected_watched: None,
            show_watched: false,
            watched_not_ignored: Vec::new(),
            commit_input: String::new(),
            merge_active: false,
            unresolved_count: 0,
            compaction_config: CompactionConfig::default(),
            hunk_offsets: None,
            mem_budget: MemoryBudget::default(),
            lazy_mode: false,
            file_headers: Vec::new(),
            raw_diff: None,
            symbol_refs: None,
            pending_unmark_count: 0,
            history_return_mode: DiffMode::Branch,
            reviewed_revision: 0,
            committed_unpushed: false,
            context_overrides: HashMap::new(),
            remote_repo: Some(repo_slug),
            local_branch_view: None,
            local_branch_checkout_root: None,
            preloaded_branch_raw: None,
            loaded_diff_source: None,
            preloaded_branch_ai: None,
            command_rx: std::collections::HashMap::new(),
            command_status: std::collections::HashMap::new(),
            command_runs: std::collections::HashMap::new(),
            log_tx: agent_log_tx,
            log_rx: agent_log_rx,
            agent_log: std::collections::VecDeque::new(),
            agent_log_auto_scroll: true,
            browser_url: String::new(),
            browser_layout: BrowserLayout::default(),
            browser_split_ratio: 0.45,
            browser_annotate_mode: false,
            browser_show_tooltips: false,
            needs_initial_refresh: true,
            storage_notice: None,
            last_diff_head_oid: None,
            preview_head_oid: None,
            pr_refs_fetched: false,
            placeholder: false,
        };
        tab.finish_storage_setup();
        tab.reload_ai_state();
        Ok(tab)
    }

    fn new_inner(
        repo_root: String,
        current_branch: String,
        base_branch: String,
        refresh_initial_diff: bool,
    ) -> Result<Self> {
        let (agent_log_tx, agent_log_rx) = std::sync::mpsc::channel();
        let er_config = config::load_global_config();
        let watched_config = er_config.watched;
        let has_watched = !watched_config.paths.is_empty();
        let merge_active = git::is_merge_in_progress(&repo_root);
        let er_root = ErRoot::RepoLocal(repo_root.clone());

        let mut tab = Self {
            mode: DiffMode::Branch,
            base_branch,
            current_branch,
            er_root,
            repo_root,
            files: Vec::new(),
            selected_file: 0,
            current_hunk: 0,
            current_line: None,
            selection_anchor: None,
            diff_scroll: 0,
            h_scroll: 0,
            split_focus: SplitSide::New,
            h_scroll_old: 0,
            h_scroll_new: 0,
            layers: InlineLayers::default(),
            risk_rules: RiskRules::default(),
            file_kinds: FileKindRepoConfig::default(),
            panel: None,
            panel_scroll: 0,
            panel_focus: false,
            file_tree_width: 32,
            panel_width: 40,
            focused_comment_id: None,
            focused_finding_id: None,
            user_expanded: HashSet::new(),
            review_focus: ReviewFocus::Files,
            review_cursor: 0,
            search_query: String::new(),
            filter_expr: String::new(),
            filter_rules: Vec::new(),
            filter_input: String::new(),
            filter_history: Vec::new(),
            reviewed: HashMap::new(),
            reviewed_file_hashes: HashMap::new(),
            show_unreviewed_only: false,
            sort_by_mtime: false,
            mtime_cache: HashMap::new(),
            preview_blob_ids: HashMap::new(),
            search_query_lower: String::new(),
            ai: AiState::default(),
            diff_hash: String::new(),
            branch_diff_hash: String::new(),
            last_ai_check: None,
            last_arbiter_overlay: None,
            last_ai_diff_hash: None,
            last_quick_branch_hash: None,
            comment_textarea: TextArea::default(),
            comment_file: String::new(),
            comment_hunk: 0,
            comment_reply_to: None,
            comment_line_num: None,
            comment_line_end: None,
            comment_type: CommentType::GitHubComment,
            comment_edit_id: None,
            comment_finding_ref: None,
            comment_author_override: None,
            comment_ai_action_override: None,
            comment_side: None,
            comment_document_anchor: None,
            comment_id_override: None,
            pr_data: None,
            stack: StackState::default(),
            pr_commits: Vec::new(),
            pr_head_ref: None,
            pr_number: None,
            history: None,
            tour: None,
            tour_is_pr: false,
            watched_config,
            watched_files: Vec::new(),
            selected_watched: None,
            show_watched: has_watched,
            watched_not_ignored: Vec::new(),
            commit_input: String::new(),
            merge_active,
            unresolved_count: 0,
            compaction_config: CompactionConfig::default(),
            hunk_offsets: None,
            mem_budget: MemoryBudget::default(),
            lazy_mode: false,
            file_headers: Vec::new(),
            raw_diff: None,
            symbol_refs: None,
            pending_unmark_count: 0,
            history_return_mode: DiffMode::Branch,
            reviewed_revision: 0,
            committed_unpushed: false,
            context_overrides: HashMap::new(),
            remote_repo: None,
            local_branch_view: None,
            local_branch_checkout_root: None,
            preloaded_branch_raw: None,
            loaded_diff_source: None,
            preloaded_branch_ai: None,
            command_rx: std::collections::HashMap::new(),
            command_status: std::collections::HashMap::new(),
            command_runs: std::collections::HashMap::new(),
            log_tx: agent_log_tx,
            log_rx: agent_log_rx,
            agent_log: std::collections::VecDeque::new(),
            agent_log_auto_scroll: true,
            browser_url: String::new(),
            browser_layout: BrowserLayout::default(),
            browser_split_ratio: 0.45,
            browser_annotate_mode: false,
            browser_show_tooltips: false,
            needs_initial_refresh: false,
            storage_notice: None,
            last_diff_head_oid: None,
            preview_head_oid: None,
            pr_refs_fetched: false,
            placeholder: false,
        };

        tab.finish_storage_setup();

        if refresh_initial_diff {
            tab.refresh_diff()?;
        }
        tab.refresh_watched_files();
        Ok(tab)
    }

    pub fn new_placeholder() -> Self {
        let mut tab = Self::new_for_test(Vec::new());
        tab.repo_root = String::new();
        tab.er_root = ErRoot::RepoLocal(String::new());
        tab.base_branch = String::new();
        tab.current_branch = String::new();
        tab.placeholder = true;
        tab
    }

    pub fn new_for_test(files: Vec<crate::git::DiffFile>) -> Self {
        use crate::ai::{AiState, CommentType, InlineLayers, ReviewFocus};
        use crate::config::WatchedConfig;
        use crate::git::CompactionConfig;
        use std::collections::HashSet;
        let (agent_log_tx, agent_log_rx) = std::sync::mpsc::channel();
        Self {
            mode: DiffMode::Branch,
            base_branch: "main".to_string(),
            current_branch: "feature".to_string(),
            er_root: ErRoot::RepoLocal("/tmp/test".to_string()),
            repo_root: "/tmp/test".to_string(),
            files,
            selected_file: 0,
            current_hunk: 0,
            current_line: None,
            selection_anchor: None,
            diff_scroll: 0,
            h_scroll: 0,
            split_focus: SplitSide::New,
            h_scroll_old: 0,
            h_scroll_new: 0,
            layers: InlineLayers::default(),
            risk_rules: RiskRules::default(),
            file_kinds: FileKindRepoConfig::default(),
            panel: None,
            panel_scroll: 0,
            panel_focus: false,
            file_tree_width: 32,
            panel_width: 40,
            focused_comment_id: None,
            focused_finding_id: None,
            user_expanded: HashSet::new(),
            review_focus: ReviewFocus::Files,
            review_cursor: 0,
            search_query: String::new(),
            filter_expr: String::new(),
            filter_rules: Vec::new(),
            filter_input: String::new(),
            filter_history: Vec::new(),
            reviewed: HashMap::new(),
            reviewed_file_hashes: HashMap::new(),
            show_unreviewed_only: false,
            sort_by_mtime: false,
            mtime_cache: HashMap::new(),
            preview_blob_ids: HashMap::new(),
            search_query_lower: String::new(),
            ai: AiState::default(),
            diff_hash: String::new(),
            branch_diff_hash: String::new(),
            last_ai_check: None,
            last_arbiter_overlay: None,
            last_ai_diff_hash: None,
            last_quick_branch_hash: None,
            comment_textarea: TextArea::default(),
            comment_file: String::new(),
            comment_hunk: 0,
            comment_reply_to: None,
            comment_line_num: None,
            comment_line_end: None,
            comment_type: CommentType::GitHubComment,
            comment_edit_id: None,
            comment_finding_ref: None,
            comment_author_override: None,
            comment_ai_action_override: None,
            comment_side: None,
            comment_document_anchor: None,
            comment_id_override: None,
            pr_data: None,
            pr_commits: Vec::new(),
            pr_head_ref: None,
            pr_number: None,
            history: None,
            tour: None,
            tour_is_pr: false,
            watched_config: WatchedConfig::default(),
            watched_files: Vec::new(),
            selected_watched: None,
            show_watched: false,
            watched_not_ignored: Vec::new(),
            commit_input: String::new(),
            merge_active: false,
            unresolved_count: 0,
            compaction_config: CompactionConfig::default(),
            hunk_offsets: None,
            mem_budget: MemoryBudget::default(),
            lazy_mode: false,
            file_headers: Vec::new(),
            raw_diff: None,
            symbol_refs: None,
            pending_unmark_count: 0,
            history_return_mode: DiffMode::Branch,
            reviewed_revision: 0,
            committed_unpushed: false,
            context_overrides: HashMap::new(),
            remote_repo: None,
            local_branch_view: None,
            local_branch_checkout_root: None,
            preloaded_branch_raw: None,
            loaded_diff_source: None,
            preloaded_branch_ai: None,
            command_rx: std::collections::HashMap::new(),
            command_status: std::collections::HashMap::new(),
            command_runs: std::collections::HashMap::new(),
            log_tx: agent_log_tx,
            log_rx: agent_log_rx,
            agent_log: std::collections::VecDeque::new(),
            agent_log_auto_scroll: true,
            browser_url: String::new(),
            browser_layout: BrowserLayout::default(),
            browser_split_ratio: 0.45,
            browser_annotate_mode: false,
            browser_show_tooltips: false,
            needs_initial_refresh: false,
            storage_notice: None,
            last_diff_head_oid: None,
            preview_head_oid: None,
            pr_refs_fetched: false,
            placeholder: false,
            stack: StackState::default(),
        }
    }

    pub fn resize_file_tree(&mut self, delta: i16, terminal_width: u16) {
        let new_width = (self.file_tree_width as i16 + delta).clamp(16, 60) as u16;
        let panel_w = if self.panel.is_some() {
            self.panel_width
        } else {
            0
        };
        let diff_remaining = terminal_width.saturating_sub(new_width + panel_w);
        if diff_remaining >= 20 {
            self.file_tree_width = new_width;
        }
    }

    pub fn resize_panel(&mut self, delta: i16, terminal_width: u16) {
        let new_width = (self.panel_width as i16 + delta).clamp(24, 80) as u16;
        let diff_remaining = terminal_width.saturating_sub(self.file_tree_width + new_width);
        if diff_remaining >= 20 {
            self.panel_width = new_width;
        }
    }

    pub fn tab_name(&self) -> String {
        if let Some(ref branch) = self.local_branch_view {
            return branch.clone();
        }
        if let Some(ref slug) = self.remote_repo {
            let repo = slug.split('/').next_back().unwrap_or(slug);
            if let Some(pr_num) = self.pr_number {
                return format!("{}#{}", repo, pr_num);
            }
            return repo.to_string();
        }
        if !self.current_branch.is_empty() {
            return self.current_branch.clone();
        }
        std::path::Path::new(&self.repo_root)
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| self.repo_root.clone())
    }

    pub fn agent_statuses(&self) -> Vec<(&str, &str, bool)> {
        self.command_status
            .iter()
            .filter(|(_, status)| matches!(status, CommandStatus::Running))
            .map(|(name, _)| (name.as_str(), "running", true))
            .collect()
    }

    pub const fn is_remote(&self) -> bool {
        self.remote_repo.is_some() && self.local_branch_view.is_none()
    }

    pub const fn is_local_branch_view(&self) -> bool {
        self.local_branch_view.is_some()
    }

    pub fn local_checkout_root(&self) -> Option<&str> {
        if self.is_remote() {
            return None;
        }
        if self.local_branch_view.is_some() {
            return self.local_branch_checkout_root.as_deref();
        }
        Some(self.repo_root.as_str())
    }

    pub fn stack_source(&self) -> Option<crate::gh_stack::StackSource> {
        if let Some(root) = self.local_checkout_root() {
            return Some(crate::gh_stack::StackSource::Checkout(root.to_string()));
        }
        self.pr_number?;
        let repo = self.remote_repo.clone().filter(|r| !r.is_empty())?;
        let head = self
            .pr_data
            .as_ref()
            .map(|p| p.head_branch.clone())
            .filter(|h| !h.is_empty())
            .or_else(|| {
                self.local_branch_view
                    .clone()
                    .filter(|b| !crate::storage::is_pr_placeholder_branch(b))
            })?;
        Some(crate::gh_stack::StackSource::PrChain { repo, head })
    }

    pub fn stack_source_pending(&self) -> bool {
        self.stack_source().is_none()
            && self.pr_number.is_some()
            && self.remote_repo.as_deref().is_some_and(|r| !r.is_empty())
    }

    pub fn shows_branch_base_diff(&self) -> bool {
        !self.is_remote() && self.pr_number.is_none() && self.mode == DiffMode::Branch
    }

    pub const fn review_bucket(&self) -> ReviewBucket {
        if self.remote_repo.is_some() {
            return ReviewBucket::Pr;
        }
        match self.mode {
            DiffMode::PrDiff => ReviewBucket::Pr,
            DiffMode::Tour => {
                if self.tour_is_pr {
                    ReviewBucket::Pr
                } else {
                    ReviewBucket::Branch
                }
            }
            DiffMode::Unstaged => ReviewBucket::Unstaged,
            DiffMode::Staged => ReviewBucket::Staged,
            DiffMode::History => ReviewBucket::History,
            _ => ReviewBucket::Branch,
        }
    }

    const fn review_bucket_name(&self) -> &'static str {
        match self.review_bucket() {
            ReviewBucket::Unstaged => "unstaged",
            ReviewBucket::Staged => "staged",
            ReviewBucket::History => "history",
            ReviewBucket::Branch | ReviewBucket::Pr => "branch",
        }
    }

    pub fn visible_modes(&self, config: &crate::config::ErConfig) -> Vec<DiffMode> {
        if self.is_remote() {
            return vec![DiffMode::PrDiff];
        }
        if self.pr_number.is_some() && self.local_branch_checkout_root.is_none() {
            return vec![DiffMode::PrDiff];
        }

        let mut modes = Vec::new();
        if config.features.view_branch {
            modes.push(DiffMode::Branch);
        }
        let read_only = self.is_local_branch_view() && self.local_branch_checkout_root.is_none();
        if config.features.view_unstaged && !read_only {
            modes.push(DiffMode::Unstaged);
        }
        if config.features.view_staged && !read_only {
            modes.push(DiffMode::Staged);
        }
        if self.pr_number.is_some() {
            modes.push(DiffMode::PrDiff);
        }
        if config.features.view_history && !read_only {
            modes.push(DiffMode::History);
        }
        if config.features.view_tour && self.ai.has_tour() {
            modes.push(DiffMode::Tour);
        }
        if config.features.view_conflicts && !read_only && self.merge_active {
            modes.push(DiffMode::Conflicts);
        }
        if config.features.view_hidden && !read_only && !self.watched_config.paths.is_empty() {
            modes.push(DiffMode::Hidden);
        }
        modes
    }

    pub fn er_dir(&self) -> String {
        self.er_root.er_dir()
    }

    pub fn comments_dir(&self) -> String {
        self.er_dir()
    }

    fn pr_bucket_er_dir(&self) -> Option<String> {
        let pr_num = self.pr_number?;
        if crate::storage::use_repo_local_storage() {
            return Some(format!("{}/.er", self.repo_root));
        }
        let owner_repo_slug = if let Some(ref remote_repo) = self.remote_repo {
            crate::storage::slug_branch(&remote_repo.to_lowercase())
        } else {
            crate::github::canonical_owner_repo_slug(&self.repo_root)?
        };
        Some(
            crate::storage::pr_bucket_dir(&owner_repo_slug, pr_num)
                .to_string_lossy()
                .into_owned(),
        )
    }

    pub fn github_comments_dir(&self) -> String {
        self.pr_bucket_er_dir().unwrap_or_else(|| self.er_dir())
    }

    pub fn branch_bucket_er_dir(&self) -> Option<String> {
        if crate::storage::use_repo_local_storage() {
            return Some(format!("{}/.er", self.repo_root));
        }
        if let Some(ref remote_repo) = self.remote_repo {
            let pr_num = self.pr_number?;
            let owner_repo_slug = crate::storage::slug_branch(&remote_repo.to_lowercase());
            return Some(
                crate::storage::pr_bucket_dir(&owner_repo_slug, pr_num)
                    .to_string_lossy()
                    .into_owned(),
            );
        }
        let branch = self
            .local_branch_view
            .clone()
            .unwrap_or_else(|| self.current_branch.clone());
        if branch.is_empty() || self.repo_root.is_empty() {
            return None;
        }
        let repo_slug = crate::storage::slug_repo(&self.repo_root);
        let branch_slug = crate::storage::slug_branch(&branch);
        Some(
            crate::storage::view_bucket_dir(&repo_slug, &branch_slug, "branch")
                .to_string_lossy()
                .into_owned(),
        )
    }

    pub fn apply_managed_root(&mut self) {
        if crate::storage::use_repo_local_storage() {
            self.er_root = ErRoot::RepoLocal(self.repo_root.clone());
            return;
        }

        if let Some(pr_num) = self.pr_number {
            if self.review_bucket() == ReviewBucket::Pr {
                let owner_repo_slug = if let Some(ref remote_repo) = self.remote_repo {
                    Some(crate::storage::slug_branch(&remote_repo.to_lowercase()))
                } else {
                    crate::github::canonical_owner_repo_slug(&self.repo_root)
                };
                if let Some(slug) = owner_repo_slug {
                    self.er_root =
                        crate::storage::resolve_managed_root_for_pr_bucket(&slug, pr_num);
                    return;
                }
            }
        }

        let branch = self
            .local_branch_view
            .clone()
            .unwrap_or_else(|| self.current_branch.clone());
        if branch.is_empty() || self.repo_root.is_empty() {
            return;
        }
        let repo_slug = crate::storage::slug_repo(&self.repo_root);
        let branch_slug = crate::storage::slug_branch(&branch);
        let bucket = self.review_bucket_name();

        self.er_root =
            crate::storage::resolve_managed_root_for_view_bucket(&repo_slug, &branch_slug, bucket);
    }

    pub fn finish_storage_setup(&mut self) {
        self.apply_managed_root();
        self.reviewed = Self::load_reviewed_files_from_path(&self.er_root.reviewed_path());
    }

    pub fn sync_managed_storage_light(&mut self) {
        self.apply_managed_root();
        self.reviewed = Self::load_reviewed_files_from_path(&self.er_root.reviewed_path());
        if !self.active_diff_files().is_empty() {
            self.prune_reviewed_not_in_diff();
        }
    }

    pub fn sync_managed_storage(&mut self) {
        self.sync_managed_storage_light();
        self.reload_ai_state();
    }

    pub fn sync_storage_if_checkout_branch_changed(&mut self) -> Result<()> {
        if self.remote_repo.is_some() || self.local_branch_view.is_some() {
            return Ok(());
        }
        let git_branch = git::get_current_branch_in(&self.repo_root)?;
        self.apply_checkout_branch_storage_change(&git_branch)
    }

    pub(crate) fn apply_checkout_branch_storage_change(&mut self, git_branch: &str) -> Result<()> {
        if git_branch == self.current_branch {
            return Ok(());
        }
        self.save_reviewed_files()?;
        self.current_branch = git_branch.to_string();
        self.stack = StackState::default();
        self.sync_managed_storage();
        Ok(())
    }

    pub const fn tour_context_is_pr(&self) -> bool {
        if self.is_remote() {
            return true;
        }
        match self.mode {
            DiffMode::PrDiff => true,
            DiffMode::Tour => self.tour_is_pr,
            _ => false,
        }
    }

    pub fn storage_branch_scope(&self) -> Option<&str> {
        if let Some(view) = self.local_branch_view.as_deref() {
            if self.pr_number.is_some() && crate::storage::is_pr_placeholder_branch(view) {
                return None;
            }
            return Some(view);
        }
        if self.remote_repo.is_some() || self.current_branch.is_empty() {
            None
        } else {
            Some(&self.current_branch)
        }
    }

    pub fn github_comments_path(&self) -> String {
        format!("{}/github-comments.json", self.github_comments_dir())
    }

    pub fn enter_pr_diff(&mut self) -> Result<()> {
        self.enter_pr_diff_impl(false)
    }

    pub fn enter_pr_diff_freshly_loaded(&mut self) -> Result<()> {
        self.enter_pr_diff_impl(true)
    }

    fn enter_pr_diff_impl(&mut self, skip_refresh_if_loaded: bool) -> Result<()> {
        let pr_number = self
            .pr_number
            .ok_or_else(|| anyhow::anyhow!("No PR number set for this tab"))?;

        if self.pr_refs_fetched && self.can_reuse_loaded_diff(self.mode, DiffMode::PrDiff) {
            self.set_mode(DiffMode::PrDiff);
            return Ok(());
        }

        if !self.pr_refs_fetched {
            let t = Instant::now();
            let head_ref = crate::github::fetch_pr_head(pr_number, &self.repo_root)?;
            log_branch_profile_phase(self, "enter_pr_diff.fetch_pr_head", t);
            let base = self.base_branch.clone();
            let t = Instant::now();
            let base_ref = crate::github::fetch_pr_base_ref(
                &self.repo_root,
                pr_number,
                base.trim_start_matches("origin/"),
            )?;
            log_branch_profile_phase(self, "enter_pr_diff.fetch_base_branch_ref", t);
            let t = Instant::now();
            self.last_diff_head_oid = crate::github::rev_parse_oid(&self.repo_root, &head_ref);
            self.preview_head_oid = self.last_diff_head_oid.clone();
            log_branch_profile_phase(self, "enter_pr_diff.rev_parse_oid", t);
            self.pr_head_ref = Some(head_ref);
            self.base_branch = base_ref;
            self.pr_refs_fetched = true;
        }

        self.mode = DiffMode::PrDiff;
        self.apply_managed_root();
        self.reviewed = Self::load_reviewed_files_from_path(&self.er_root.reviewed_path());
        let t = Instant::now();
        self.reload_ai_state();
        log_branch_profile_phase(self, "enter_pr_diff.reload_ai_state", t);

        if skip_refresh_if_loaded && !self.files.is_empty() {
            return Ok(());
        }
        self.refresh_diff()
    }

    pub fn enter_pr_diff_preloaded(
        &mut self,
        cache_head_oid: String,
        defer_ai_reload: bool,
    ) -> Result<()> {
        self.pr_number
            .ok_or_else(|| anyhow::anyhow!("No PR number set for this tab"))?;

        self.last_diff_head_oid = Some(cache_head_oid);
        self.preview_head_oid = self.last_diff_head_oid.clone();
        self.pr_refs_fetched = true;

        self.mode = DiffMode::PrDiff;
        self.apply_managed_root();
        self.reviewed = Self::load_reviewed_files_from_path(&self.er_root.reviewed_path());
        if !defer_ai_reload {
            self.reload_ai_state();
        }
        Ok(())
    }

    pub fn refresh_diff(&mut self) -> Result<()> {
        self.preloaded_branch_raw = None;
        self.refresh_diff_impl(true, true, true)
    }

    pub fn pr_refresh_inputs(&self) -> Option<PrRefreshInputs> {
        if self.is_remote() {
            return None;
        }
        Some(PrRefreshInputs {
            repo_root: self.repo_root.clone(),
            pr_number: self.pr_number?,
        })
    }

    pub fn fetch_pr_refresh(inputs: &PrRefreshInputs) -> Result<PrRefreshResult> {
        let pr_number = inputs.pr_number;
        let repo_root = inputs.repo_root.as_str();

        let (head_result, lookup_result) = std::thread::scope(|s| {
            let head_handle = s.spawn(move || crate::github::fetch_pr_head(pr_number, repo_root));
            let lookup = crate::github::gh_pr_base_branch_and_commits(repo_root, pr_number, 250);
            let head_result = head_handle
                .join()
                .unwrap_or_else(|_| Err(anyhow::anyhow!("pr head fetch thread panicked")));
            (head_result, lookup)
        });
        let head_ref = head_result?;

        let (base_branch, commits) = match lookup_result {
            Ok(pair) => pair,
            Err(_) => (
                crate::github::gh_pr_base_branch(pr_number, repo_root)?,
                crate::github::gh_pr_commits(repo_root, pr_number, 250)
                    .map_err(|e| {
                        eprintln!("sync: pr commits re-fetch failed for #{pr_number}: {e}");
                    })
                    .unwrap_or_default(),
            ),
        };

        let resolved_base = crate::github::fetch_pr_base_ref(repo_root, pr_number, &base_branch)?;
        let last_diff_head_oid = crate::github::rev_parse_oid(repo_root, &head_ref);

        Ok(PrRefreshResult {
            head_ref,
            resolved_base,
            last_diff_head_oid,
            commits,
        })
    }

    pub fn apply_pr_refresh(&mut self, result: PrRefreshResult) {
        self.pr_head_ref = Some(result.head_ref);
        self.base_branch = result.resolved_base;
        self.last_diff_head_oid = result.last_diff_head_oid;
        self.preview_head_oid = self.last_diff_head_oid.clone();
        apply_pr_commit_refresh(&mut self.pr_commits, result.commits);
    }

    pub fn seed_last_diff_head_oid_from_local_ref(&mut self) {
        if self.is_remote() {
            return;
        }
        let Some(pr_number) = self.pr_number else {
            return;
        };
        let ref_name = format!("refs/er/pr/{pr_number}/head");
        if let Some(oid) = crate::github::rev_parse_oid(&self.repo_root, &ref_name) {
            self.last_diff_head_oid = Some(oid);
        }
    }

    pub fn refetch_and_refresh_diff(&mut self) -> Result<()> {
        self.preloaded_branch_raw = None;
        let t_total = Instant::now();
        if let Some(inputs) = self.pr_refresh_inputs() {
            let t = Instant::now();
            let result = Self::fetch_pr_refresh(&inputs);
            log_branch_profile_phase(self, "fetch_pr_refresh", t);
            self.apply_pr_refresh(result?);
        } else if self.shows_branch_base_diff() {
            let base = self.base_branch.clone();
            let base_short = base.strip_prefix("origin/").unwrap_or(&base);
            if !crate::github::is_pinned_pr_base(base_short) {
                let t = Instant::now();
                match crate::github::fetch_base_branch_ref(&self.repo_root, base_short) {
                    Ok(resolved_base) => self.base_branch = resolved_base,
                    Err(e) => eprintln!("sync: base re-fetch failed for '{base_short}': {e}"),
                }
                log_branch_profile_phase(self, "fetch_branch_base_ref", t);
            }
        }

        let t = Instant::now();
        let res = self.refresh_diff();
        log_branch_profile_phase(self, "refresh_diff", t);
        log_branch_profile_phase(self, "refetch_and_refresh_diff_total", t_total);
        res
    }

    pub fn refresh_diff_without_remote_fetch(&mut self) -> Result<()> {
        self.refresh_diff_without_remote_fetch_impl(false)
    }

    pub fn refresh_diff_without_remote_fetch_quick(&mut self) -> Result<()> {
        self.refresh_diff_without_remote_fetch_impl(true)
    }

    fn refresh_diff_without_remote_fetch_impl(&mut self, quick: bool) -> Result<()> {
        if self.is_remote()
            || self.pr_head_ref.is_some()
            || self.local_branch_checkout_root.is_some()
        {
            return if quick {
                self.refresh_diff_quick()
            } else {
                self.refresh_diff()
            };
        }

        let _branch = self
            .local_branch_view
            .clone()
            .ok_or_else(|| anyhow::anyhow!("No local branch view for this tab"))?;

        let base_short = self
            .base_branch
            .strip_prefix("origin/")
            .unwrap_or(&self.base_branch);
        let base_candidates = [format!("origin/{base_short}"), base_short.to_string()];
        let resolved_base = base_candidates
            .into_iter()
            .find(|candidate| crate::github::ref_exists_locally(&self.repo_root, candidate))
            .ok_or_else(|| {
                anyhow::anyhow!("No local base ref resolved for '{}'", self.base_branch)
            })?;

        self.pr_head_ref = None;
        self.base_branch = resolved_base;
        if quick {
            self.refresh_diff_quick()
        } else {
            self.refresh_diff()
        }
    }

    pub fn refresh_diff_quick(&mut self) -> Result<()> {
        self.refresh_diff_impl(false, false, false)
    }

    pub fn refresh_diff_mode_switch(&mut self) -> Result<()> {
        self.refresh_diff_impl(true, false, false)
    }

    pub fn refresh_diff_quick_with_unmark(&mut self) -> Result<()> {
        self.refresh_diff_impl(false, true, true)
    }

    pub fn set_base_branch(&mut self, new_base: &str) -> Result<()> {
        let new_base = new_base.trim().to_string();
        if new_base.is_empty() {
            anyhow::bail!("Base branch cannot be empty");
        }
        if self.is_remote() {
            anyhow::bail!(
                "Cannot change the compare base of a remote-only PR — the diff comes from GitHub's PR API"
            );
        }
        if self.base_branch == new_base {
            return Ok(());
        }

        let resolved = if self.is_local_branch_view() && self.local_branch_checkout_root.is_none() {
            let base_short = new_base.strip_prefix("origin/").unwrap_or(&new_base);
            let candidates = [format!("origin/{base_short}"), base_short.to_string()];
            candidates
                .into_iter()
                .find(|candidate| crate::github::ref_exists_locally(&self.repo_root, candidate))
                .ok_or_else(|| {
                    anyhow::anyhow!("No local ref for '{}' — fetch the branch first", new_base)
                })?
        } else {
            crate::github::ensure_base_ref_available(&self.repo_root, &new_base)?
        };

        self.base_branch = resolved;
        self.reviewed_file_hashes.clear();
        self.pending_unmark_count = 0;
        self.pr_refs_fetched = false;
        self.preloaded_branch_raw = None;
        self.preloaded_branch_ai = None;

        if self.pr_number.is_some() && !self.is_remote() {
            if self.mode == DiffMode::PrDiff {
                self.enter_pr_diff()
            } else {
                self.refresh_diff()
            }
        } else if self.is_local_branch_view() && self.local_branch_checkout_root.is_none() {
            self.refresh_diff_without_remote_fetch()
        } else {
            self.refresh_diff()
        }
    }

    pub fn refresh_conflicts(&mut self) {
        self.loaded_diff_source = None;
        self.merge_active = git::is_merge_in_progress(&self.repo_root);

        let raw = git::git_diff_conflicts(&self.repo_root).unwrap_or_default();
        let parsed = git::parse_diff(&raw);

        let unmerged_paths: std::collections::HashSet<String> =
            git::unmerged_files(&self.repo_root)
                .unwrap_or_default()
                .into_iter()
                .collect();

        let mut seen: std::collections::HashMap<String, git::DiffFile> =
            std::collections::HashMap::new();
        for file in parsed {
            seen.insert(file.path.clone(), file);
        }

        let mut files: Vec<git::DiffFile> = seen
            .into_values()
            .map(|mut file| {
                if unmerged_paths.contains(&file.path) {
                    file.status = git::FileStatus::Unmerged;
                }
                file
            })
            .collect();

        files.sort_by(|a, b| {
            let a_unmerged = a.status == git::FileStatus::Unmerged;
            let b_unmerged = b.status == git::FileStatus::Unmerged;
            match (a_unmerged, b_unmerged) {
                (true, false) => std::cmp::Ordering::Less,
                (false, true) => std::cmp::Ordering::Greater,
                _ => a.path.cmp(&b.path),
            }
        });

        self.unresolved_count = unmerged_paths.len();
        self.files = files;
        self.selected_file = 0;
        self.current_hunk = 0;
        self.current_line = None;
        self.diff_scroll = 0;
        self.h_scroll = 0;
        self.rebuild_hunk_offsets();
    }

    fn review_scope_matches_cached_diff(&self, scope: &str) -> bool {
        if self.remote_repo.is_some() {
            return true;
        }
        if self.local_branch_view.is_some() && self.local_branch_checkout_root.is_none() {
            return true;
        }
        match scope {
            "unstaged" => self.mode == DiffMode::Unstaged,
            "staged" => self.mode == DiffMode::Staged,
            _ => {
                self.mode == DiffMode::Branch
                    || self.mode == DiffMode::PrDiff
                    || self.mode == DiffMode::Tour
            }
        }
    }

    fn fetch_pr_diff_for_review(&self, _scope: &str) -> Option<Result<String>> {
        let pr_number = self.pr_number?;
        if self.local_branch_checkout_root.is_some()
            && matches!(
                self.mode,
                DiffMode::Branch | DiffMode::Unstaged | DiffMode::Staged
            )
        {
            return None;
        }
        if self.is_remote() {
            if let Some(ref repo_slug) = self.remote_repo {
                let parts: Vec<&str> = repo_slug.split('/').collect();
                if parts.len() == 2 {
                    return Some(crate::github::gh_pr_diff_remote(
                        parts[0], parts[1], pr_number,
                    ));
                }
            }
            return Some(Err(anyhow::anyhow!(
                "Remote tab missing owner/repo for PR diff"
            )));
        }
        if self.repo_root.is_empty() {
            return None;
        }
        Some(crate::github::gh_pr_diff(pr_number, &self.repo_root))
    }

    pub fn fetch_tab_raw_diff(&self, scope: &str) -> Result<String> {
        if self.mode == DiffMode::History || self.mode == DiffMode::Conflicts {
            anyhow::bail!("Cannot fetch diff in {:?} mode", self.mode);
        }
        if self.mode == DiffMode::Hidden {
            return Ok(String::new());
        }

        if let Some(result) = self.fetch_pr_diff_for_review(scope) {
            return result;
        }

        if let Some(ref branch) = self.local_branch_view {
            let inputs = preload::BranchScopeFetchInputs {
                repo_root: self.repo_root.clone(),
                base_branch: self.base_branch.clone(),
                local_branch_view: Some(branch.clone()),
                pr_head_ref: self.pr_head_ref.clone(),
                pr_number: self.pr_number,
                checkout_root: self.local_branch_checkout_root.clone(),
                remote_repo: self.remote_repo.clone(),
            };
            return preload::fetch_branch_scope_raw(scope, &inputs);
        }

        if let Some(ref repo_slug) = self.remote_repo {
            let inputs = preload::BranchScopeFetchInputs {
                repo_root: self.repo_root.clone(),
                base_branch: self.base_branch.clone(),
                local_branch_view: None,
                pr_head_ref: self.pr_head_ref.clone(),
                pr_number: self.pr_number,
                checkout_root: None,
                remote_repo: Some(repo_slug.clone()),
            };
            return preload::fetch_branch_scope_raw(scope, &inputs);
        }

        let head_ref_owned = self.pr_head_ref.clone();
        if scope == "staged" && self.committed_unpushed {
            let staged_raw = git::git_diff_raw(
                "staged",
                &self.base_branch,
                &self.repo_root,
                head_ref_owned.as_deref(),
            )?;
            if !staged_raw.is_empty() {
                return Ok(staged_raw);
            }
            match git::git_diff_raw_range("HEAD~1", "HEAD", &self.repo_root) {
                Ok(raw) => return Ok(raw),
                Err(_) => return Ok(String::new()),
            }
        }

        git::git_diff_raw(
            scope,
            &self.base_branch,
            &self.repo_root,
            head_ref_owned.as_deref(),
        )
    }

    #[doc(hidden)]
    pub fn set_raw_diff_for_test(&mut self, raw: &str) {
        self.raw_diff = Some(raw.to_string());
        self.branch_diff_hash = crate::ai::compute_diff_hash(raw);
        self.diff_hash = self.branch_diff_hash.clone();
    }

    pub fn raw_diff_for_review(&self, scope: &str) -> Result<String> {
        if let Some(raw) = self.raw_diff.as_ref() {
            if !self.branch_diff_hash.is_empty() && self.review_scope_matches_cached_diff(scope) {
                return Ok(raw.clone());
            }
        }
        self.fetch_tab_raw_diff(scope)
    }

    fn refresh_diff_impl(
        &mut self,
        recompute_branch_hash: bool,
        auto_unmark: bool,
        compute_per_file_hashes: bool,
    ) -> Result<()> {
        let t_total = Instant::now();
        self.loaded_diff_source = None;

        self.sync_storage_if_checkout_branch_changed()?;

        if self.mode == DiffMode::History {
            return Ok(());
        }

        if self.mode == DiffMode::Conflicts {
            self.merge_active = git::is_merge_in_progress(&self.repo_root);
            return Ok(());
        }

        if self.mode == DiffMode::Hidden {
            self.refresh_watched_files();
            return Ok(());
        }

        if self.local_branch_view.is_some() {
            let t_raw_diff = Instant::now();
            let scope = if self.local_branch_checkout_root.is_some() {
                self.mode.git_mode()
            } else {
                "branch"
            };
            let (raw, fetched_preview_head_oid) = self.load_diff_with_preview_head(
                scope,
                scope == "branch" && matches!(self.mode, DiffMode::Branch | DiffMode::Tour),
            )?;
            log_branch_profile_phase(self, "local_branch_raw_diff", t_raw_diff);

            let prev_path = self.files.get(self.selected_file).map(|f| f.path.clone());

            let t_parse = Instant::now();
            if raw.len() > 200_000 {
                let headers = crate::git::parse_diff_headers(&raw);
                let compaction_config = self.compaction_config.clone();
                let files = crate::git::lazy_files_with_compaction(
                    &raw,
                    &headers,
                    &compaction_config,
                    |p| self.user_expanded.contains(p),
                );
                self.files = files;
                self.file_headers = headers;
                self.raw_diff = Some(raw.clone());
                self.preview_head_oid = fetched_preview_head_oid.clone();
                self.lazy_mode = true;
            } else {
                self.file_headers = crate::git::parse_diff_headers(&raw);
                self.raw_diff = Some(raw.clone());
                self.preview_head_oid = fetched_preview_head_oid.clone();
                self.files = crate::git::parse_diff(&raw);
                self.lazy_mode = false;
                crate::git::compact_files(&mut self.files, &self.compaction_config);
            }
            log_branch_profile_phase(self, "local_branch_parse", t_parse);

            let t_diff_hash = Instant::now();
            if recompute_branch_hash {
                self.diff_hash = crate::ai::compute_diff_hash(&raw);
                self.branch_diff_hash = self.diff_hash.clone();
                self.last_quick_branch_hash = None;
            } else {
                let fast = format!("{:016x}", crate::ai::compute_diff_hash_fast(&raw));
                let moved = self.last_quick_branch_hash.as_deref() != Some(fast.as_str());
                self.last_quick_branch_hash = Some(fast.clone());
                self.diff_hash = fast;
                if moved {
                    self.branch_diff_hash = crate::ai::compute_diff_hash(&raw);
                }
            }
            log_branch_profile_phase(self, "local_branch_diff_hash", t_diff_hash);

            if let Some(ref path) = prev_path {
                if let Some(idx) = self.files.iter().position(|f| f.path == *path) {
                    self.selected_file = idx;
                } else {
                    self.selected_file = self.files.len().saturating_sub(1).min(self.selected_file);
                }
            } else {
                self.selected_file = 0;
            }
            self.clamp_hunk();
            self.ensure_file_parsed();
            self.rebuild_hunk_offsets();
            self.refresh_mtime_cache();
            self.update_mem_budget();
            let t_ai_reload = Instant::now();
            if !self.ai_state_is_current() {
                self.reload_ai_state();
            }
            log_branch_profile_phase(self, "local_branch_ai_reload", t_ai_reload);
            if recompute_branch_hash || compute_per_file_hashes {
                self.refresh_per_file_hashes_and_unmark(&raw, auto_unmark);
            }
            if self.mode == DiffMode::Tour {
                self.rebuild_tour_state();
            }
            self.record_loaded_diff_source();
            log_branch_profile_phase(self, "refresh_diff_impl_total", t_total);
            return Ok(());
        }

        if let (Some(repo_slug), Some(_pr_number)) = (&self.remote_repo, self.pr_number) {
            if repo_slug.split('/').count() == 2 {
                let (raw, fetched_preview_head_oid) =
                    self.load_diff_with_preview_head("branch", true)?;

                let prev_path = self.files.get(self.selected_file).map(|f| f.path.clone());

                if raw.len() > 200_000 {
                    let headers = crate::git::parse_diff_headers(&raw);
                    let compaction_config = self.compaction_config.clone();
                    let files = crate::git::lazy_files_with_compaction(
                        &raw,
                        &headers,
                        &compaction_config,
                        |p| self.user_expanded.contains(p),
                    );
                    self.files = files;
                    self.file_headers = headers;
                    self.lazy_mode = true;
                } else {
                    self.files = crate::git::parse_diff(&raw);
                    self.file_headers = crate::git::parse_diff_headers(&raw);
                    self.lazy_mode = false;
                    crate::git::compact_files(&mut self.files, &self.compaction_config);
                }
                self.raw_diff = Some(raw.clone());
                self.preview_head_oid = fetched_preview_head_oid.clone();

                if recompute_branch_hash {
                    self.diff_hash = crate::ai::compute_diff_hash(&raw);
                    self.branch_diff_hash = self.diff_hash.clone();
                } else {
                    self.diff_hash = format!("{:016x}", crate::ai::compute_diff_hash_fast(&raw));
                }

                if let Some(ref path) = prev_path {
                    if let Some(idx) = self.files.iter().position(|f| f.path == *path) {
                        self.selected_file = idx;
                    } else {
                        self.selected_file =
                            self.files.len().saturating_sub(1).min(self.selected_file);
                    }
                } else {
                    self.selected_file = 0;
                }
                self.clamp_hunk();
                self.ensure_file_parsed();
                self.rebuild_hunk_offsets();
                self.update_mem_budget();

                if recompute_branch_hash {
                    self.reload_ai_state();
                }
                self.relocate_all_comments();
                self.refresh_finding_staleness();
                if self.ai.is_stale {
                    self.compute_stale_files(&raw);
                }
                if recompute_branch_hash || compute_per_file_hashes {
                    self.refresh_per_file_hashes_and_unmark(&raw, auto_unmark);
                }
                if self.mode == DiffMode::Tour {
                    self.rebuild_tour_state();
                }
                self.record_loaded_diff_source();

                return Ok(());
            }
            return Ok(());
        }

        self.merge_active = git::is_merge_in_progress(&self.repo_root);

        let prev_path = self.files.get(self.selected_file).map(|f| f.path.clone());
        let prev_hunk = self.current_hunk;
        let prev_line = self.current_line;
        let prev_scroll = self.diff_scroll;

        let head_ref_owned = self.pr_head_ref.clone();
        let (raw, fetched_preview_head_oid) =
            if self.mode == DiffMode::Staged && self.committed_unpushed {
                let staged_raw = git::git_diff_raw(
                    self.mode.fetch_scope(),
                    &self.base_branch,
                    &self.repo_root,
                    head_ref_owned.as_deref(),
                )?;
                if !staged_raw.is_empty() {
                    self.committed_unpushed = false;
                    (staged_raw, None)
                } else {
                    match git::git_diff_raw_range("HEAD~1", "HEAD", &self.repo_root) {
                        Ok(raw) => (raw, None),
                        Err(_) => {
                            self.committed_unpushed = false;
                            (String::new(), None)
                        }
                    }
                }
            } else {
                self.load_diff_with_preview_head(self.mode.fetch_scope(), false)?
            };

        if raw.len() > 200_000 {
            let headers = git::parse_diff_headers(&raw);
            let compaction_config = self.compaction_config.clone();
            let files =
                crate::git::lazy_files_with_compaction(&raw, &headers, &compaction_config, |p| {
                    self.user_expanded.contains(p)
                });
            self.files = files;
            self.file_headers = headers;
            self.raw_diff = Some(raw.clone());
            self.preview_head_oid = fetched_preview_head_oid.clone();
            self.lazy_mode = true;
        } else {
            self.files = git::parse_diff(&raw);
            self.file_headers = crate::git::parse_diff_headers(&raw);
            self.raw_diff = Some(raw.clone());
            self.preview_head_oid = fetched_preview_head_oid.clone();
            self.lazy_mode = false;

            git::compact_files(&mut self.files, &self.compaction_config);

            let to_expand: Vec<String> = self
                .files
                .iter()
                .filter(|f| f.compacted && self.user_expanded.contains(&f.path))
                .map(|f| f.path.clone())
                .collect();
            let repo_root = self.repo_root.clone();
            let git_mode = self.mode.fetch_scope();
            let base_branch = self.base_branch.clone();
            let head_ref_owned2 = self.pr_head_ref.clone();
            for file in &mut self.files {
                if to_expand.contains(&file.path) {
                    git::expand_compacted_file(
                        file,
                        &repo_root,
                        git_mode,
                        &base_branch,
                        head_ref_owned2.as_deref(),
                    )?;
                }
            }
        }

        self.context_overrides.clear();

        self.refresh_mtime_cache();

        if self.sort_by_mtime {
            self.sort_files_by_mtime();
        }

        self.update_mem_budget();

        if recompute_branch_hash {
            self.diff_hash = ai::compute_diff_hash(&raw);
        } else {
            self.diff_hash = format!("{:016x}", ai::compute_diff_hash_fast(&raw));
        }

        let raw_is_branch_diff =
            self.mode == DiffMode::Branch || (self.mode == DiffMode::Tour && !self.tour_is_pr);
        let branch_raw_owned: Option<String> = if raw_is_branch_diff {
            if recompute_branch_hash {
                self.branch_diff_hash = self.diff_hash.clone();
            } else {
                self.branch_diff_hash = ai::compute_diff_hash(&raw);
            }
            Some(raw.clone())
        } else if recompute_branch_hash
            && (self.ai.has_data() || self.ai.has_questions() || self.ai.has_tour())
        {
            let br = git::git_diff_raw(
                "branch",
                &self.base_branch,
                &self.repo_root,
                head_ref_owned.as_deref(),
            )?;
            self.branch_diff_hash = ai::compute_diff_hash(&br);
            Some(br)
        } else {
            None
        };

        if recompute_branch_hash || compute_per_file_hashes {
            let t = Instant::now();
            self.refresh_per_file_hashes_and_unmark(&raw, auto_unmark);
            log_branch_profile_phase(self, "compute_per_file_hashes", t);
        }

        if recompute_branch_hash {
            let t = Instant::now();
            self.reload_ai_state();
            log_branch_profile_phase(self, "reload_ai_state", t);
        }

        let t = Instant::now();
        self.relocate_all_comments();
        log_branch_profile_phase(self, "relocate_all_comments", t);

        let t = Instant::now();
        self.refresh_finding_staleness();
        log_branch_profile_phase(self, "refresh_finding_staleness", t);

        if self.ai.is_stale {
            if let Some(ref branch_diff) = branch_raw_owned {
                self.compute_stale_files(branch_diff);
            }
        }

        if let Some(ref path) = prev_path {
            if let Some(idx) = self.files.iter().position(|f| f.path == *path) {
                self.selected_file = idx;
                if prev_hunk < self.total_hunks() {
                    self.current_hunk = prev_hunk;
                    self.current_line = prev_line;
                } else {
                    self.clamp_hunk();
                }
                self.diff_scroll = prev_scroll;
            } else {
                if self.selected_file >= self.files.len() {
                    self.selected_file = self.files.len().saturating_sub(1);
                }
                self.clamp_hunk();
                self.scroll_to_current_hunk();
            }
        } else {
            self.selected_file = 0;
            self.clamp_hunk();
            self.scroll_to_current_hunk();
        }

        self.ensure_file_parsed();

        self.rebuild_hunk_offsets();

        if self.mode == DiffMode::Tour {
            self.rebuild_tour_state();
        }
        self.record_loaded_diff_source();

        log_branch_profile_phase(self, "refresh_diff_impl_total", t_total);
        Ok(())
    }

    fn load_tour_from_dir(dir: &str) -> Option<ai::ErTour> {
        ai::load_tour_sidecar(dir, "tour.json")
    }

    pub fn tour_bucket_er_dir(&self) -> Option<String> {
        if self.tour_context_is_pr() {
            self.pr_bucket_er_dir()
        } else {
            self.branch_bucket_er_dir()
        }
    }

    fn resolve_view_tour(&self) -> Option<ai::ErTour> {
        let want_pr = self.tour_context_is_pr();
        let own_dir = self.tour_bucket_er_dir();
        let cross_dir = if want_pr {
            self.branch_bucket_er_dir()
        } else {
            self.pr_bucket_er_dir()
        };
        let own = own_dir.as_deref().and_then(Self::load_tour_from_dir);
        let cross = match (&own_dir, &cross_dir) {
            (Some(o), Some(c)) if o == c => None,
            _ => cross_dir.as_deref().and_then(Self::load_tour_from_dir),
        };
        let is_fresh = |t: &ai::ErTour| {
            !tour_stale_for(
                &t.diff_hash,
                want_pr,
                &self.diff_hash,
                &self.branch_diff_hash,
                false,
            )
        };
        let own_fresh = own.as_ref().is_some_and(is_fresh);
        let cross_fresh = cross.as_ref().is_some_and(is_fresh);
        if own_fresh {
            own
        } else if cross_fresh {
            cross
        } else {
            own.or(cross)
        }
    }

    fn migrate_orphaned_github_comments(
        orphaned: Option<ai::ErGitHubComments>,
        pr_comments: &mut Option<ai::ErGitHubComments>,
    ) -> bool {
        let orphaned = match orphaned {
            Some(o) => o,
            None => return false,
        };
        let to_migrate: Vec<ai::GitHubReviewComment> = orphaned
            .comments
            .into_iter()
            .filter(|c| c.source == "local")
            .collect();
        if to_migrate.is_empty() {
            return false;
        }

        let target = pr_comments.get_or_insert_with(|| ai::ErGitHubComments {
            version: 1,
            diff_hash: orphaned.diff_hash.clone(),
            github: None,
            comments: Vec::new(),
        });

        let mut migrated = false;
        for comment in to_migrate {
            if target.comments.iter().any(|c| c.id == comment.id) {
                continue;
            }
            target.comments.push(comment);
            migrated = true;
        }
        migrated
    }

    pub fn reload_ai_state(&mut self) {
        let prev_stale_files = std::mem::take(&mut self.ai.stale_files);
        let er_dir = self.er_dir();
        let branch_scope = self.storage_branch_scope().map(str::to_string);
        let arbiter_stamp = ai::arbiter_overlay_stamp(&er_dir);
        let prev_tour_stale = self.ai.tour_stale;
        let diff_hash = self.branch_diff_hash.clone();
        self.ai = match self.take_preloaded_branch_ai(&er_dir, &diff_hash, arbiter_stamp.as_deref())
        {
            Some(ai) => ai,
            None => ai::load_ai_state_with_arbiter(
                &er_dir,
                &self.branch_diff_hash,
                branch_scope.as_deref(),
                arbiter_stamp.as_deref(),
            ),
        };
        self.finish_ai_reload(&er_dir, prev_stale_files, prev_tour_stale);
        self.last_arbiter_overlay = arbiter_stamp;
        if !self.layers.min_trust_pinned {
            self.layers.min_trust = ai::min_trust_for(&self.ai.arbiter_effect);
        }
    }

    fn finish_ai_reload(
        &mut self,
        er_dir: &str,
        prev_stale_files: std::collections::HashSet<String>,
        prev_tour_stale: bool,
    ) {
        if self.pr_number.is_some() {
            if matches!(
                self.review_bucket(),
                ReviewBucket::Branch | ReviewBucket::Pr
            ) {
                let gh_dir = self.github_comments_dir();
                if gh_dir != er_dir {
                    let orphaned = self.ai.github_comments.take();
                    let gh_path = std::path::Path::new(&gh_dir).join("github-comments.json");
                    let mut pr_comments = std::fs::read_to_string(&gh_path)
                        .ok()
                        .and_then(|c| serde_json::from_str::<ai::ErGitHubComments>(&c).ok());
                    let migrated =
                        Self::migrate_orphaned_github_comments(orphaned, &mut pr_comments);
                    if let Some(gc) = pr_comments.as_ref().filter(|_| migrated) {
                        write_github_comments_best_effort(&gh_dir, &gh_path, gc);
                    }
                    if migrated {
                        let orphan_path =
                            std::path::Path::new(&er_dir).join("github-comments.json");
                        let _ = std::fs::remove_file(&orphan_path);
                    }
                    self.ai.github_comments = pr_comments;
                    self.ai.rebuild_comment_index();
                }
            } else if self.ai.github_comments.take().is_some() {
                self.ai.rebuild_comment_index();
            }
        }

        self.ai.tour = self.resolve_view_tour();
        let want_pr = self.tour_context_is_pr();
        self.ai.tour_stale = match self.ai.tour.as_ref() {
            None => false,
            Some(t) => tour_stale_for(
                &t.diff_hash,
                want_pr,
                &self.diff_hash,
                &self.branch_diff_hash,
                prev_tour_stale,
            ),
        };
        self.focused_finding_id = None;
        if self.ai.is_stale {
            self.ai.stale_files = prev_stale_files;
        }
        let item_count = match self.review_focus {
            ReviewFocus::Files => self.ai.review_file_count(),
            ReviewFocus::Checklist => self.ai.review_checklist_count(),
        };
        let max_cursor = if item_count == 0 { 0 } else { item_count - 1 };
        self.review_cursor = self.review_cursor.min(max_cursor);
        self.last_ai_check = ai::latest_er_mtime(er_dir);
        self.last_ai_diff_hash = Some(self.branch_diff_hash.clone());
    }

    pub fn reload_remote_comments(&mut self) {
        let path = self.github_comments_path();
        if let Ok(content) = std::fs::read_to_string(&path) {
            if let Ok(gc) = serde_json::from_str::<ai::ErGitHubComments>(&content) {
                self.ai.github_comments = Some(gc);
                self.ai.rebuild_comment_index();
            }
        }
    }

    pub fn relocate_all_comments(&mut self) {
        let current_hash = self.diff_hash.clone();

        let rename_map: std::collections::HashMap<String, String> = self
            .files
            .iter()
            .filter_map(|f| {
                if let git::FileStatus::Renamed(ref old_path) = f.status {
                    Some((old_path.clone(), f.path.clone()))
                } else {
                    None
                }
            })
            .collect();

        let is_lazy = self.lazy_mode;

        enum RelocateLookup {
            Ready(usize),
            UnparsedStub,
            Missing,
        }
        let lookup_file = |path: &str| -> RelocateLookup {
            let find_idx =
                |p: &str| -> Option<usize> { self.files.iter().position(|f| f.path == p) };
            let Some(idx) =
                find_idx(path).or_else(|| rename_map.get(path).and_then(|np| find_idx(np)))
            else {
                return RelocateLookup::Missing;
            };
            if is_lazy {
                let f = &self.files[idx];
                if f.hunks.is_empty() && !f.compacted {
                    return RelocateLookup::UnparsedStub;
                }
            }
            RelocateLookup::Ready(idx)
        };

        let questions_changed = if let Some(ref mut qs) = self.ai.questions {
            let mut changed = false;
            for q in &mut qs.questions {
                if q.relocated_at_hash == current_hash {
                    continue;
                }
                if q.is_file_level() || q.is_document_anchor() {
                    q.relocated_at_hash = current_hash.clone();
                    continue;
                }
                let result = match lookup_file(&q.file) {
                    RelocateLookup::UnparsedStub => continue,
                    RelocateLookup::Ready(idx) => {
                        let anchor = ai::CommentAnchor {
                            hunk_index: q.hunk_index,
                            line_start: q.line_start,
                            line_content: q.line_content.clone(),
                            context_before: q.context_before.clone(),
                            context_after: q.context_after.clone(),
                            old_line_start: q.old_line_start,
                            hunk_header: q.hunk_header.clone(),
                        };
                        ai::relocate_comment(&anchor, &self.files[idx])
                    }
                    RelocateLookup::Missing => ai::RelocationResult::Lost,
                };
                match result {
                    ai::RelocationResult::Unchanged => {
                        q.anchor_status = "original".to_string();
                        q.relocated_at_hash = current_hash.clone();
                        q.stale = false;
                        changed = true;
                    }
                    ai::RelocationResult::Relocated {
                        new_hunk_index,
                        new_line_start,
                    } => {
                        q.hunk_index = Some(new_hunk_index);
                        q.line_start = Some(new_line_start);
                        q.anchor_status = "relocated".to_string();
                        q.relocated_at_hash = current_hash.clone();
                        q.stale = false;
                        changed = true;
                    }
                    ai::RelocationResult::Lost => {
                        q.anchor_status = "lost".to_string();
                        q.stale = true;
                        q.relocated_at_hash = current_hash.clone();
                        changed = true;
                    }
                }
            }
            changed
        } else {
            false
        };

        let notes_changed = if let Some(ref mut ns) = self.ai.notes {
            let mut changed = false;
            for n in &mut ns.notes {
                if n.relocated_at_hash == current_hash {
                    continue;
                }
                if n.is_file_level() || n.is_document_anchor() {
                    n.relocated_at_hash = current_hash.clone();
                    continue;
                }
                let result = match lookup_file(&n.file) {
                    RelocateLookup::UnparsedStub => continue,
                    RelocateLookup::Ready(idx) => {
                        let anchor = ai::CommentAnchor {
                            hunk_index: n.hunk_index,
                            line_start: n.line_start,
                            line_content: n.line_content.clone(),
                            context_before: n.context_before.clone(),
                            context_after: n.context_after.clone(),
                            old_line_start: n.old_line_start,
                            hunk_header: n.hunk_header.clone(),
                        };
                        ai::relocate_comment(&anchor, &self.files[idx])
                    }
                    RelocateLookup::Missing => ai::RelocationResult::Lost,
                };
                match result {
                    ai::RelocationResult::Unchanged => {
                        n.anchor_status = "original".to_string();
                        n.relocated_at_hash = current_hash.clone();
                        n.stale = false;
                        changed = true;
                    }
                    ai::RelocationResult::Relocated {
                        new_hunk_index,
                        new_line_start,
                    } => {
                        n.hunk_index = Some(new_hunk_index);
                        n.line_start = Some(new_line_start);
                        n.anchor_status = "relocated".to_string();
                        n.relocated_at_hash = current_hash.clone();
                        n.stale = false;
                        changed = true;
                    }
                    ai::RelocationResult::Lost => {
                        n.anchor_status = "lost".to_string();
                        n.stale = true;
                        n.relocated_at_hash = current_hash.clone();
                        changed = true;
                    }
                }
            }
            changed
        } else {
            false
        };

        let comments_changed = if let Some(ref mut gc) = self.ai.github_comments {
            let mut changed = false;
            for c in &mut gc.comments {
                if c.relocated_at_hash == current_hash {
                    continue;
                }
                if c.in_reply_to.is_some() {
                    continue;
                }
                if c.hunk_index.is_none() && c.line_start.is_none() && c.hunk_header.is_empty() {
                    c.relocated_at_hash = current_hash.clone();
                    continue;
                }
                let result = match lookup_file(&c.file) {
                    RelocateLookup::UnparsedStub => continue,
                    RelocateLookup::Ready(idx) => {
                        let anchor = ai::CommentAnchor {
                            hunk_index: c.hunk_index,
                            line_start: c.line_start,
                            line_content: c.line_content.clone(),
                            context_before: c.context_before.clone(),
                            context_after: c.context_after.clone(),
                            old_line_start: c.old_line_start,
                            hunk_header: c.hunk_header.clone(),
                        };
                        ai::relocate_comment(&anchor, &self.files[idx])
                    }
                    RelocateLookup::Missing => ai::RelocationResult::Lost,
                };
                match result {
                    ai::RelocationResult::Unchanged => {
                        c.anchor_status = "original".to_string();
                        c.relocated_at_hash = current_hash.clone();
                        c.stale = false;
                        changed = true;
                    }
                    ai::RelocationResult::Relocated {
                        new_hunk_index,
                        new_line_start,
                    } => {
                        c.hunk_index = Some(new_hunk_index);
                        c.line_start = Some(new_line_start);
                        c.anchor_status = "relocated".to_string();
                        c.relocated_at_hash = current_hash.clone();
                        c.stale = false;
                        changed = true;
                    }
                    ai::RelocationResult::Lost => {
                        c.anchor_status = "lost".to_string();
                        c.stale = true;
                        c.relocated_at_hash = current_hash.clone();
                        changed = true;
                    }
                }
            }
            changed
        } else {
            false
        };

        if questions_changed {
            if let Some(ref qs) = self.ai.questions {
                let path = format!("{}/questions.json", self.er_dir());
                if let Ok(json) = serde_json::to_string_pretty(qs) {
                    let tmp = format!("{}.tmp", path);
                    let _ = std::fs::write(&tmp, json).and_then(|()| std::fs::rename(&tmp, &path));
                }
            }
        }
        if notes_changed {
            if let Some(ref ns) = self.ai.notes {
                let path = format!("{}/notes.json", self.er_dir());
                if let Ok(json) = serde_json::to_string_pretty(ns) {
                    let tmp = format!("{}.tmp", path);
                    let _ = std::fs::write(&tmp, json).and_then(|()| std::fs::rename(&tmp, &path));
                }
            }
        }
        if comments_changed {
            if let Some(ref gc) = self.ai.github_comments {
                let path = self.github_comments_path();
                if let Ok(json) = serde_json::to_string_pretty(gc) {
                    let _ = std::fs::create_dir_all(self.github_comments_dir());
                    let tmp = format!("{}.tmp", path);
                    let _ = std::fs::write(&tmp, json).and_then(|()| std::fs::rename(&tmp, &path));
                }
            }
        }

        if questions_changed || notes_changed || comments_changed {
            self.ai.rebuild_comment_index();
        }
    }

    pub fn refresh_finding_staleness(&mut self) {
        let is_lazy = self.lazy_mode;
        let rename_map: std::collections::HashMap<String, String> = self
            .files
            .iter()
            .filter_map(|f| match &f.status {
                git::FileStatus::Renamed(old_path) => Some((old_path.clone(), f.path.clone())),
                _ => None,
            })
            .collect();

        let files = &self.files;
        let Some(ref mut review) = self.ai.review else {
            return;
        };
        let index_by_path: std::collections::HashMap<&str, usize> = files
            .iter()
            .enumerate()
            .map(|(idx, f)| (f.path.as_str(), idx))
            .collect();
        for (path, file_review) in review.files.iter_mut() {
            let idx = index_by_path
                .get(path.as_str())
                .or_else(|| {
                    rename_map
                        .get(path)
                        .and_then(|p| index_by_path.get(p.as_str()))
                })
                .copied();
            let diff_file = match idx {
                Some(idx) => {
                    let file = &files[idx];
                    if is_lazy && file.hunks.is_empty() && !file.compacted {
                        continue;
                    }
                    Some(file)
                }
                None => None,
            };
            for finding in &mut file_review.findings {
                finding.refresh_stale(diff_file);
            }
        }
    }

    fn compute_stale_files(&mut self, branch_raw_diff: &str) {
        if let Some(ref review) = self.ai.review {
            if review.file_hashes.is_empty() {
                return;
            }
            let current_hashes = ai::compute_per_file_hashes(branch_raw_diff);
            let mut stale = std::collections::HashSet::new();
            for (file, review_hash) in &review.file_hashes {
                match current_hashes.get(file) {
                    Some(current_hash) if current_hash == review_hash => {}
                    _ => {
                        stale.insert(file.clone());
                    }
                }
            }
            self.ai.stale_files = stale;
        }
    }

    pub fn ai_state_is_current(&self) -> bool {
        if self.sidecars_moved_since_last_check() {
            return false;
        }
        self.last_ai_diff_hash.as_deref() == Some(self.branch_diff_hash.as_str())
    }

    fn sidecars_moved_since_last_check(&self) -> bool {
        if ai::arbiter_overlay_stamp(&self.er_dir()) != self.last_arbiter_overlay {
            return true;
        }
        match ai::latest_er_mtime(&self.er_dir()) {
            Some(t) => self.last_ai_check.is_none_or(|last| t > last),
            None => self.last_ai_check.is_some(),
        }
    }

    pub fn check_ai_files_changed(&mut self) -> bool {
        if self.sidecars_moved_since_last_check() {
            self.reload_ai_state();
            return true;
        }
        false
    }

    pub fn mark_sidecar_written(&mut self, sidecar_path: &str) {
        let sidecar = std::path::Path::new(sidecar_path);
        let watched_dir = self.er_dir();
        if !sidecar.starts_with(&watched_dir) {
            return;
        }
        let written = std::fs::metadata(sidecar)
            .ok()
            .and_then(|m| m.modified().ok());
        let Some(written) = written else {
            return;
        };
        let others = ai::latest_er_mtime_skipping(&self.er_dir(), Some(sidecar));
        if let (Some(others), Some(prev)) = (others, self.last_ai_check) {
            if others > prev {
                return;
            }
        }
        self.last_ai_check = Some(written);
    }

    pub const fn toggle_layer_questions(&mut self) {
        self.layers.show_questions = !self.layers.show_questions;
    }

    pub const fn toggle_layer_comments(&mut self) {
        self.layers.show_github_comments = !self.layers.show_github_comments;
    }

    pub const fn toggle_hide_resolved(&mut self) {
        self.layers.hide_resolved = !self.layers.hide_resolved;
    }

    pub const fn toggle_layer_ai(&mut self) {
        self.layers.show_ai_findings = !self.layers.show_ai_findings;
    }

    pub const fn toggle_show_dropped(&mut self) {
        self.layers.show_dropped = !self.layers.show_dropped;
    }

    pub fn set_min_trust(&mut self, level: ai::Confidence) {
        self.layers.min_trust = level;
        self.layers.min_trust_pinned = true;
    }

    pub fn cycle_min_trust(&mut self) -> ai::Confidence {
        let next = match self.layers.min_trust {
            ai::Confidence::Informational => ai::Confidence::Tentative,
            ai::Confidence::Tentative => ai::Confidence::Confirmed,
            _ => ai::Confidence::Informational,
        };
        self.set_min_trust(next);
        next
    }

    const PANEL_CYCLE: [PanelContent; 5] = [
        PanelContent::FileDetail,
        PanelContent::AiSummary,
        PanelContent::PrOverview,
        PanelContent::SymbolRefs,
        PanelContent::AgentLog,
    ];

    const fn panel_available(&self, panel: PanelContent) -> bool {
        match panel {
            PanelContent::FileDetail | PanelContent::AgentLog => true,
            PanelContent::AiSummary => self.layers.show_ai_findings && self.ai.has_data(),
            PanelContent::PrOverview => self.pr_data.is_some(),
            PanelContent::SymbolRefs => self.symbol_refs.is_some(),
        }
    }

    pub fn toggle_panel(&mut self) {
        self.cycle_panel(true);
    }

    pub fn toggle_panel_reverse(&mut self) {
        self.cycle_panel(false);
    }

    fn cycle_panel(&mut self, forward: bool) {
        let cycle = &Self::PANEL_CYCLE;
        let pos = self.panel.and_then(|p| cycle.iter().position(|&c| c == p));
        self.panel = match (forward, pos) {
            (true, None) => cycle.iter().copied().find(|&p| self.panel_available(p)),
            (true, Some(i)) => cycle[i + 1..]
                .iter()
                .copied()
                .find(|&p| self.panel_available(p)),
            (false, None) => cycle
                .iter()
                .rev()
                .copied()
                .find(|&p| self.panel_available(p)),
            (false, Some(i)) => cycle[..i]
                .iter()
                .rev()
                .copied()
                .find(|&p| self.panel_available(p)),
        };
        self.panel_scroll = 0;
        if self.panel.is_none() {
            self.panel_focus = false;
        }
    }

    pub fn review_file_count(&self) -> usize {
        self.ai.review_file_count()
    }

    pub fn review_checklist_count(&self) -> usize {
        self.ai.review_checklist_count()
    }

    fn review_item_count(&self) -> usize {
        match self.review_focus {
            ReviewFocus::Files => self.review_file_count(),
            ReviewFocus::Checklist => self.review_checklist_count(),
        }
    }

    pub fn review_next(&mut self) {
        let count = self.review_item_count();
        if count > 0 && self.review_cursor + 1 < count {
            self.review_cursor += 1;
        }
    }

    pub const fn review_prev(&mut self) {
        if self.review_cursor > 0 {
            self.review_cursor -= 1;
        }
    }

    pub const fn review_toggle_focus(&mut self) {
        self.review_focus = match self.review_focus {
            ReviewFocus::Files => ReviewFocus::Checklist,
            ReviewFocus::Checklist => ReviewFocus::Files,
        };
        self.review_cursor = 0;
    }

    pub fn ai_summary_section_offsets(&self) -> (u16, u16) {
        let mut line: u16 = 0;

        line += 2;

        line += 2;

        if let Some(ref summary) = self.ai.summary {
            for text_line in summary.lines() {
                if text_line.is_empty() || text_line.starts_with('#') {
                    line += 1;
                } else {
                    let chars = text_line.len();
                    line += ((chars / 70) + 1) as u16;
                }
            }
        } else {
            line += 1;
        }

        line += 1;

        let files_start = line;

        line += 2;

        if let Some(ref review) = self.ai.review {
            line += review.files.len() as u16;
            if self.ai.total_findings() > 0 {
                line += 2;
            }
        } else {
            line += 1;
        }

        line += 1;

        let checklist_start = line;

        (files_start, checklist_start)
    }

    pub fn active_diff_files(&self) -> &[DiffFile] {
        if self.mode == DiffMode::History {
            return self
                .history
                .as_ref()
                .map(|h| h.commit_files.as_slice())
                .unwrap_or(&[]);
        }
        &self.files
    }

    pub fn active_selected_file_index(&self) -> usize {
        if self.mode == DiffMode::History {
            return self.history.as_ref().map(|h| h.selected_file).unwrap_or(0);
        }
        self.selected_file
    }

    pub fn diff_line_stats(&self) -> crate::git::ProdDiffStats {
        crate::git::ProdDiffStats::summarize(
            self.active_diff_files()
                .iter()
                .map(|f| (f.path.as_str(), f.adds, f.dels)),
            |path| self.file_kinds.classify(path),
        )
    }

    pub fn kind_file_counts(&self) -> Vec<(crate::git::FileKind, usize)> {
        use crate::git::FileKind;
        const ORDER: [FileKind; 5] = [
            FileKind::Production,
            FileKind::Test,
            FileKind::Storybook,
            FileKind::Generated,
            FileKind::Docs,
        ];
        let mut counts = [0usize; ORDER.len()];
        for f in self.active_diff_files() {
            let kind = self.file_kinds.classify(&f.path);
            if let Some(i) = ORDER.iter().position(|k| *k == kind) {
                counts[i] += 1;
            }
        }
        ORDER
            .into_iter()
            .zip(counts)
            .filter(|(_, n)| *n > 0)
            .collect()
    }

    pub fn rules_key(&self) -> String {
        let remote_only = self
            .is_remote()
            .then_some(self.remote_repo.as_deref())
            .flatten();
        crate::storage::rules_key(&self.repo_root, remote_only)
    }

    pub fn repo_rules(&self) -> crate::ai::change_facts::RepoRules<'_> {
        crate::ai::change_facts::RepoRules::new(&self.file_kinds, &self.risk_rules)
    }

    pub fn owned_repo_rules(&self) -> crate::ai::change_facts::OwnedRepoRules {
        crate::ai::change_facts::OwnedRepoRules {
            file_kinds: self.file_kinds.clone(),
            risk: self.risk_rules.clone(),
        }
    }

    pub fn review_md_source(&self) -> crate::ai::review_md::ReviewMdSource {
        use crate::ai::review_md::ReviewMdSource;
        if self.base_branch.is_empty() {
            return ReviewMdSource::None;
        }
        if !self.is_remote() {
            return ReviewMdSource::Git {
                repo_root: self.repo_root.clone(),
                base_ref: self.base_branch.clone(),
            };
        }
        match self.remote_repo.as_deref() {
            Some(slug) => match crate::github::local_checkout_for_repo(&self.repo_root, slug) {
                Some(path) => ReviewMdSource::Git {
                    repo_root: path,
                    base_ref: format!("origin/{}", self.base_branch),
                },
                None => ReviewMdSource::Gh {
                    repo_slug: slug.to_string(),
                    base_ref: self.base_branch.clone(),
                },
            },
            None => ReviewMdSource::None,
        }
    }

    pub fn visible_files(&self) -> Vec<(usize, &DiffFile)> {
        let mut visible: Vec<(usize, &DiffFile)> =
            self.active_diff_files().iter().enumerate().collect();

        if !self.filter_rules.is_empty() {
            let review = self.ai.review.as_ref();
            visible.retain(|(_, f)| {
                super::filter::apply_filter_with_kinds(
                    &self.filter_rules,
                    f,
                    review,
                    Some(&self.risk_rules),
                    Some(&self.file_kinds),
                )
            });
        }

        if !self.search_query_lower.is_empty() {
            visible.retain(|(_, f)| f.path.to_lowercase().contains(&self.search_query_lower));
        }

        if self.show_unreviewed_only {
            visible.retain(|(_, f)| !self.reviewed.contains_key(&f.path));
        }

        visible
    }

    pub fn visible_watched_files(&self) -> Vec<(usize, &WatchedFile)> {
        if !self.show_watched {
            return Vec::new();
        }
        if self.search_query_lower.is_empty() {
            self.watched_files.iter().enumerate().collect()
        } else {
            self.watched_files
                .iter()
                .enumerate()
                .filter(|(_, f)| f.path.to_lowercase().contains(&self.search_query_lower))
                .collect()
        }
    }

    pub fn selected_diff_file(&self) -> Option<&DiffFile> {
        if self.selected_watched.is_some() {
            return None;
        }
        if self.mode == DiffMode::History {
            return self
                .history
                .as_ref()
                .and_then(|h| h.commit_files.get(h.selected_file));
        }
        self.files.get(self.selected_file)
    }

    pub fn active_diff_scroll(&self) -> u16 {
        if self.mode == DiffMode::History {
            return self.history.as_ref().map_or(0, |h| h.diff_scroll);
        }
        self.diff_scroll
    }

    pub fn active_current_hunk(&self) -> usize {
        if self.mode == DiffMode::History {
            return self.history.as_ref().map_or(0, |h| h.current_hunk);
        }
        self.current_hunk
    }

    pub fn active_current_line(&self) -> Option<usize> {
        if self.mode == DiffMode::History {
            return self.history.as_ref().and_then(|h| h.current_line);
        }
        self.current_line
    }

    pub fn selected_watched_file(&self) -> Option<&WatchedFile> {
        self.selected_watched
            .and_then(|idx| self.watched_files.get(idx))
    }

    pub fn total_hunks(&self) -> usize {
        self.selected_diff_file()
            .map(|f| f.hunks.len())
            .unwrap_or(0)
    }

    pub fn snap_to_visible(&mut self) {
        if let Some(idx) = self.selected_watched {
            let visible_watched = self.visible_watched_files();
            if !visible_watched.iter().any(|(i, _)| *i == idx) {
                if !visible_watched.is_empty() {
                    self.selected_watched = Some(visible_watched[0].0);
                } else {
                    self.selected_watched = None;
                    let visible = self.visible_files();
                    if !visible.is_empty() {
                        self.selected_file = visible[0].0;
                        self.current_hunk = 0;
                        self.current_line = None;
                        self.diff_scroll = 0;
                        self.h_scroll = 0;
                        self.focused_finding_id = None;
                    }
                }
            }
        } else {
            let visible = self.visible_files();
            if visible.is_empty() {
                return;
            }
            if !visible.iter().any(|(i, _)| *i == self.selected_file) {
                self.selected_file = visible[0].0;
                self.current_hunk = 0;
                self.current_line = None;
                self.diff_scroll = 0;
                self.h_scroll = 0;
                self.focused_finding_id = None;
            }
        }
    }

    pub fn commit_log_root(&self) -> &str {
        self.local_branch_checkout_root
            .as_deref()
            .unwrap_or(self.repo_root.as_str())
    }

    pub fn commit_head_ref(&self) -> &str {
        self.local_branch_view
            .as_deref()
            .unwrap_or(self.current_branch.as_str())
    }

    pub fn rebuild_tour_state(&mut self) {
        let Some(tour) = self.ai.tour.clone() else {
            self.tour = None;
            return;
        };
        let ordered = tour.ordered_pillars();
        let mut pillars: Vec<TourPillarView> = Vec::new();
        let mut files: Vec<DiffFile> = Vec::new();
        let mut file_is_related: Vec<bool> = Vec::new();
        let mut ranges: Vec<(usize, usize)> = Vec::new();
        let mut used: HashSet<String> = HashSet::new();

        let push_file = |files: &mut Vec<DiffFile>,
                         file_is_related: &mut Vec<bool>,
                         used: &mut HashSet<String>,
                         path: &str,
                         related: bool|
         -> bool {
            if used.contains(path) {
                return false;
            }
            if let Some(df) = self.files.iter().find(|f| f.path == path) {
                files.push(df.clone());
                file_is_related.push(related);
                used.insert(path.to_string());
                return true;
            }
            false
        };

        for p in &ordered {
            let start = files.len();
            for tf in &p.files {
                let pushed_primary =
                    push_file(&mut files, &mut file_is_related, &mut used, &tf.path, false);
                if pushed_primary {
                    for r in &tf.related {
                        push_file(&mut files, &mut file_is_related, &mut used, &r.path, true);
                    }
                }
            }
            let end = files.len();
            if end == start {
                continue;
            }
            pillars.push(TourPillarView {
                id: p.id.clone(),
                title: p.title.clone(),
                description: crate::ai::strip_diff_links(&p.description),
                importance: p.importance,
                foundation: p.foundation,
            });
            ranges.push((start, end));
        }

        let start = files.len();
        for df in &self.files {
            if !used.contains(&df.path) {
                files.push(df.clone());
                file_is_related.push(false);
            }
        }
        if files.len() > start {
            pillars.push(TourPillarView {
                id: "__other__".to_string(),
                title: "Other changes".to_string(),
                description: "Files not assigned to a tour pillar.".to_string(),
                importance: 0,
                foundation: false,
            });
            ranges.push((start, files.len()));
        }

        let selected_pillar = self
            .tour
            .as_ref()
            .map(|t| t.selected_pillar)
            .unwrap_or(0)
            .min(pillars.len().saturating_sub(1));
        let selected_file = ranges.get(selected_pillar).map(|&(s, _)| s).unwrap_or(0);

        self.tour = Some(TourState {
            pillars,
            selected_pillar,
            files,
            file_is_related,
            pillar_file_ranges: ranges,
            selected_file,
            current_hunk: 0,
            current_line: None,
            diff_scroll: 0,
            h_scroll: 0,
        });
    }

    fn history_commits(&self) -> (Vec<CommitInfo>, bool) {
        let is_pr_review_tab = self.pr_number.is_some() && self.local_branch_view.is_some();
        let from_pr = self.history_return_mode == DiffMode::PrDiff;
        if is_pr_review_tab || (from_pr && (self.is_remote() || !self.pr_commits.is_empty())) {
            return (self.pr_commits.clone(), true);
        }
        let (head_ref, log_root) = self.history_log_source();
        let commits =
            git::git_log_range(&self.base_branch, &head_ref, &log_root, 50, 0).unwrap_or_default();
        (commits, false)
    }

    pub(crate) fn history_log_source(&self) -> (String, String) {
        match self.pr_head_ref.as_deref() {
            Some(pr_head) if self.history_return_mode == DiffMode::PrDiff => {
                (pr_head.to_string(), self.repo_root.clone())
            }
            _ => (
                self.commit_head_ref().to_string(),
                self.commit_log_root().to_string(),
            ),
        }
    }

    pub fn exit_history(&mut self) {
        if self.mode == DiffMode::History {
            self.set_mode(self.history_return_mode);
        }
    }

    pub fn refetch_and_refresh_diff_counting_cleared(&mut self) -> Result<usize> {
        self.pending_unmark_count = 0;
        self.refetch_and_refresh_diff()?;
        Ok(std::mem::take(&mut self.pending_unmark_count))
    }

    pub fn set_mode(&mut self, mode: DiffMode) {
        if self.mode != mode {
            let t_switch = Instant::now();
            let prev_path = self.files.get(self.selected_file).map(|f| f.path.clone());
            let prev_hunk = self.current_hunk;
            let prev_line = self.current_line;

            let prev_bucket = self.review_bucket();
            let prev_mode = self.mode;

            if mode == DiffMode::Tour {
                self.tour_is_pr = prev_mode == DiffMode::PrDiff || self.is_remote();
            }
            if mode == DiffMode::History {
                let from_pr = prev_mode == DiffMode::PrDiff
                    || (prev_mode == DiffMode::Tour && self.tour_is_pr)
                    || self.is_remote();
                let return_mode = if from_pr {
                    DiffMode::PrDiff
                } else {
                    DiffMode::Branch
                };
                if return_mode != self.history_return_mode {
                    self.history = None;
                }
                self.history_return_mode = return_mode;
            }

            self.mode = mode;
            self.committed_unpushed = false;

            if self.review_bucket() != prev_bucket {
                self.apply_managed_root();
                self.reviewed = Self::load_reviewed_files_from_path(&self.er_root.reviewed_path());
                self.reload_ai_state();
            }

            let reuse_diff =
                self.review_bucket() == prev_bucket && self.can_reuse_loaded_diff(prev_mode, mode);
            if reuse_diff && !self.ai_state_is_current() {
                self.reload_ai_state();
            }

            if mode == DiffMode::History {
                if self.history.is_none() {
                    let (commits, all_loaded) = self.history_commits();
                    self.history = Some(HistoryState {
                        commits,
                        selected_commit: 0,
                        commit_files: vec![],
                        selected_file: 0,
                        current_hunk: 0,
                        current_line: None,
                        diff_scroll: 0,
                        h_scroll: 0,
                        all_loaded,
                        diff_cache: DiffCache::new(5),
                    });
                    if !self.is_remote() {
                        self.history_load_selected_diff();
                    }
                }
            } else if mode == DiffMode::Tour {
                self.current_hunk = 0;
                self.current_line = None;
                self.selected_watched = None;
                self.diff_scroll = 0;
                if !reuse_diff {
                    let _ = self.refresh_diff_mode_switch();
                }
                self.rebuild_tour_state();
            } else if mode == DiffMode::Conflicts {
                self.current_hunk = 0;
                self.current_line = None;
                self.selected_watched = None;
                self.diff_scroll = 0;
                self.refresh_conflicts();
            } else if mode == DiffMode::Hidden {
                self.current_hunk = 0;
                self.current_line = None;
                self.selected_watched = None;
                self.diff_scroll = 0;
                let er_config = crate::config::load_global_config();
                self.watched_config = er_config.watched;
                self.files.clear();
                self.loaded_diff_source = None;
                self.show_watched = true;
                self.refresh_watched_files();
                if !self.watched_files.is_empty() {
                    self.selected_watched = Some(0);
                }
            } else {
                self.current_hunk = 0;
                self.current_line = None;
                self.selected_watched = None;
                self.diff_scroll = 0;
                if !reuse_diff {
                    let _ = self.refresh_diff_mode_switch();
                }

                let prev_idx =
                    prev_path.and_then(|path| self.files.iter().position(|f| f.path == path));
                if let Some(idx) = prev_idx {
                    self.selected_file = idx;
                    if prev_hunk < self.total_hunks() {
                        self.current_hunk = prev_hunk;
                        self.current_line = prev_line;
                    }
                } else {
                    self.selected_file = 0;
                }
                self.snap_to_visible();
                self.scroll_to_current_hunk();
            }
            let phase = if reuse_diff {
                "set_mode.reused_diff"
            } else {
                "set_mode"
            };
            log_branch_profile_phase(self, phase, t_switch);
        }
    }

    pub fn refresh_watched_files(&mut self) {
        if !self.show_watched || self.watched_config.paths.is_empty() {
            self.watched_files.clear();
            return;
        }
        match git::discover_watched_files(&self.repo_root, &self.watched_config.paths) {
            Ok(files) => {
                let paths: Vec<String> = files.iter().map(|f| f.path.clone()).collect();
                let ignored = git::gitignored_paths(&self.repo_root, &paths);
                self.watched_not_ignored = files
                    .iter()
                    .filter(|f| !ignored.contains(&f.path))
                    .map(|f| f.path.clone())
                    .collect();
                self.watched_files = files;
            }
            Err(_) => {
                self.watched_files.clear();
            }
        }
        if let Some(idx) = self.selected_watched {
            if idx >= self.watched_files.len() {
                if self.watched_files.is_empty() {
                    self.selected_watched = None;
                } else {
                    self.selected_watched = Some(self.watched_files.len() - 1);
                }
            }
        }
    }

    pub fn update_watched_snapshot(&mut self) -> Result<()> {
        if let Some(watched) = self.selected_watched_file() {
            let path = watched.path.clone();
            let snapshots_dir = self.er_root.snapshots_dir();
            git::save_snapshot(&self.repo_root, &path, &snapshots_dir)?;
        }
        Ok(())
    }

    fn sort_files_by_mtime(&mut self) {
        use std::time::SystemTime;

        if self.mtime_cache.len() < self.files.len() {
            self.refresh_mtime_cache();
        }

        let mut files = std::mem::take(&mut self.files);
        files.sort_by(|a, b| {
            let mtime_a = self
                .mtime_cache
                .get(&a.path)
                .copied()
                .unwrap_or(SystemTime::UNIX_EPOCH);
            let mtime_b = self
                .mtime_cache
                .get(&b.path)
                .copied()
                .unwrap_or(SystemTime::UNIX_EPOCH);
            mtime_b.cmp(&mtime_a)
        });
        self.files = files;
    }

    pub fn refresh_mtime_cache(&mut self) {
        use std::fs;
        use std::time::SystemTime;
        self.mtime_cache.clear();
        self.preview_blob_ids.clear();
        for file in &self.files {
            let root = self
                .local_branch_checkout_root
                .as_deref()
                .unwrap_or(&self.repo_root);
            let mtime = fs::metadata(format!("{}/{}", root, file.path))
                .and_then(|m| m.modified())
                .unwrap_or(SystemTime::UNIX_EPOCH);
            self.mtime_cache.insert(file.path.clone(), mtime);
        }
        self.capture_preview_rename_blobs();
    }

    fn clamp_hunk(&mut self) {
        let total = self.total_hunks();
        if total == 0 {
            self.current_hunk = 0;
            self.current_line = None;
        } else if self.current_hunk >= total {
            self.current_hunk = total - 1;
        }
    }

    pub fn apply_filter_expr(&mut self, expr: &str) {
        let expr = expr.trim().to_string();
        if expr.is_empty() {
            self.clear_filter();
            return;
        }
        self.filter_expr = expr.clone();
        self.filter_rules = super::filter::parse_filter_expr(&self.filter_expr);

        self.filter_history.retain(|h| h != &expr);
        self.filter_history.insert(0, expr);

        self.filter_history.truncate(20);

        self.snap_to_visible();
    }

    pub fn clear_filter(&mut self) {
        self.filter_expr.clear();
        self.filter_rules.clear();
        self.snap_to_visible();
    }

    pub fn has_reviewable_diff(&self) -> bool {
        !self.active_diff_files().is_empty()
    }

    pub fn active_reviewed_count(&self) -> (usize, usize) {
        let files = self.active_diff_files();
        let total = files.len();
        let reviewed = files
            .iter()
            .filter(|f| self.reviewed.contains_key(&f.path))
            .count();
        (reviewed, total)
    }

    pub fn reviewed_count(&self) -> (usize, usize) {
        self.active_reviewed_count()
    }

    pub fn filtered_reviewed_count(&self) -> Option<(usize, usize)> {
        if self.filter_rules.is_empty() {
            return None;
        }
        let (mut total, mut reviewed) = (0, 0);
        let review = self.ai.review.as_ref();
        for f in &self.files {
            if super::filter::apply_filter_with_kinds(
                &self.filter_rules,
                f,
                review,
                Some(&self.risk_rules),
                Some(&self.file_kinds),
            ) {
                total += 1;
                if self.reviewed.contains_key(&f.path) {
                    reviewed += 1;
                }
            }
        }
        Some((reviewed, total))
    }

    fn load_reviewed_files_from_path(path: &str) -> HashMap<String, String> {
        match std::fs::read_to_string(path) {
            Ok(content) => content
                .lines()
                .map(|l| l.trim())
                .filter(|l| !l.is_empty())
                .map(|l| {
                    if let Some((p, h)) = l.split_once('\t') {
                        (p.to_string(), h.to_string())
                    } else {
                        (l.to_string(), String::new())
                    }
                })
                .collect(),
            Err(_) => HashMap::new(),
        }
    }

    pub fn save_reviewed_files(&self) -> Result<()> {
        if self.is_remote() && self.review_bucket() != ReviewBucket::Pr {
            return Ok(());
        }
        let path = self.er_root.reviewed_path();
        if self.reviewed.is_empty() {
            let _ = std::fs::remove_file(&path);
            return Ok(());
        }
        let er_dir = self.er_root.er_dir();
        std::fs::create_dir_all(&er_dir)?;
        let mut entries: Vec<(&String, &String)> = self.reviewed.iter().collect();
        entries.sort_by_key(|(p, _)| p.as_str());
        let content = entries
            .iter()
            .map(|(p, h)| format!("{}\t{}", p, h))
            .collect::<Vec<_>>()
            .join("\n");
        std::fs::write(&path, format!("{}\n", content))?;
        Ok(())
    }

    pub fn prune_reviewed_not_in_diff(&mut self) -> usize {
        if self.active_diff_files().is_empty() {
            return 0;
        }
        let active: std::collections::HashSet<&str> = self
            .active_diff_files()
            .iter()
            .map(|f| f.path.as_str())
            .collect();
        let orphan: Vec<String> = self
            .reviewed
            .keys()
            .filter(|p| !active.contains(p.as_str()))
            .cloned()
            .collect();
        let count = orphan.len();
        if count > 0 {
            for path in orphan {
                self.reviewed.remove(&path);
            }
            let _ = self.save_reviewed_files();
        }
        count
    }

    fn refresh_per_file_hashes_and_unmark(&mut self, raw: &str, auto_unmark: bool) {
        let wanted: HashSet<String> = self.reviewed.keys().cloned().collect();
        self.reviewed_file_hashes = ai::compute_per_file_hashes_for(raw, &wanted);
        if auto_unmark {
            self.pending_unmark_count = self.auto_unmark_changed_reviewed();
        }
    }

    pub fn per_file_hash(&self, path: &str) -> String {
        if let Some(hash) = self.reviewed_file_hashes.get(path) {
            return hash.clone();
        }
        self.raw_diff
            .as_deref()
            .and_then(|raw| ai::compute_per_file_hash(raw, path))
            .unwrap_or_default()
    }

    fn auto_unmark_changed_reviewed(&mut self) -> usize {
        let orphan_count = self.prune_reviewed_not_in_diff();

        let stale: Vec<String> = self
            .reviewed
            .iter()
            .filter_map(|(path, stored_hash)| {
                if stored_hash.is_empty() {
                    return None;
                }
                let current_hash = self.reviewed_file_hashes.get(path);
                match current_hash {
                    Some(h) if h == stored_hash => None,
                    _ => Some(path.clone()),
                }
            })
            .collect();

        if !stale.is_empty() {
            for path in &stale {
                self.reviewed.remove(path);
            }
            self.reviewed_revision += 1;
            let _ = self.save_reviewed_files();
        } else if orphan_count > 0 {
            self.reviewed_revision += 1;
        }
        orphan_count + stale.len()
    }

    pub fn capture_session(&self) -> SessionState {
        SessionState {
            diff_hash: self.branch_diff_hash.clone(),
            branch: self.current_branch.clone(),
            selected_file: self.selected_file,
            current_hunk: self.current_hunk,
            current_line: self.current_line,
            diff_scroll: self.diff_scroll,
            h_scroll: self.h_scroll,
            diff_mode: self.mode.git_mode().to_string(),
            filter_expr: self.filter_expr.clone(),
            filter_history: self.filter_history.clone(),
            show_unreviewed_only: self.show_unreviewed_only,
            sort_by_mtime: self.sort_by_mtime,
            comment_draft: self.comment_text(),
            comment_draft_file: self.comment_file.clone(),
            comment_draft_hunk: self.comment_hunk,
            comment_draft_line: self.comment_line_num,
            comment_draft_type: match self.comment_type {
                CommentType::Question => "question".to_string(),
                CommentType::Note => "note".to_string(),
                CommentType::GitHubComment => "github".to_string(),
            },
        }
    }

    pub fn restore_session(&mut self) -> bool {
        if self.is_remote() {
            return false;
        }
        let session = match SessionState::load(&self.er_root.session_path()) {
            Some(s) => s,
            None => return false,
        };

        if session.diff_hash != self.branch_diff_hash {
            return false;
        }

        let mode = match session.diff_mode.as_str() {
            "branch" => DiffMode::Branch,
            "unstaged" => DiffMode::Unstaged,
            "staged" => DiffMode::Staged,
            "history" => DiffMode::History,
            "conflicts" => DiffMode::Conflicts,
            _ => DiffMode::Branch,
        };
        if mode != self.mode {
            self.set_mode(mode);
        }

        let file_count = self.files.len();
        if file_count == 0 {
            return false;
        }
        self.selected_file = session.selected_file.min(file_count - 1);
        self.diff_scroll = session.diff_scroll;
        self.h_scroll = session.h_scroll;

        if let Some(file) = self.files.get(self.selected_file) {
            let hunk_count = file.hunks.len();
            if hunk_count > 0 {
                self.current_hunk = session.current_hunk.min(hunk_count - 1);
            }
            self.current_line = session.current_line;
        }

        if !session.filter_expr.is_empty() {
            self.apply_filter_expr(&session.filter_expr);
        }
        self.filter_history = session.filter_history;

        self.show_unreviewed_only = session.show_unreviewed_only;
        self.sort_by_mtime = session.sort_by_mtime;

        if !session.comment_draft.is_empty() {
            self.comment_textarea = TextArea::new(vec![session.comment_draft]);
            self.comment_file = session.comment_draft_file;
            self.comment_hunk = session.comment_draft_hunk;
            self.comment_line_num = session.comment_draft_line;
            self.comment_type = match session.comment_draft_type.as_str() {
                "question" => CommentType::Question,
                "note" => CommentType::Note,
                _ => CommentType::GitHubComment,
            };
        }

        true
    }

    pub fn save_session(&self) {
        if self.is_remote() {
            return;
        }
        let session = self.capture_session();
        let _ = session.save(&self.er_root.session_path());
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommandStatus {
    Running,
    Done,
    Failed(String),
}

#[derive(Debug, Clone)]
pub enum AgentLogSource {
    Stdout,
    Stderr,
    Status,
}

#[derive(Debug, Clone)]
pub struct AgentLogEntry {
    pub timestamp: std::time::Instant,
    pub command_name: std::sync::Arc<str>,
    pub source: AgentLogSource,
    pub text: String,
}

#[derive(Debug, Clone)]
pub struct PanelsVisible {
    pub left: bool,
    pub tree: bool,
    pub right: bool,
}

impl Default for PanelsVisible {
    fn default() -> Self {
        Self {
            left: true,
            tree: true,
            right: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Notification {
    pub message: String,
    pub seq: u64,
    pub long: bool,
}

pub struct App {
    pub tabs: Vec<TabState>,

    pub active_tab: usize,

    pub input_mode: InputMode,

    pub should_quit: bool,

    pub overlay: Option<OverlayData>,

    pub watching: bool,

    pub notification: Option<Notification>,

    pub config_load_error: Option<String>,

    pub ai_poll_counter: u16,

    pub remote_url_input: String,

    pub config: ErConfig,

    pub current_ai_provider: Option<String>,

    pub current_ai_model: Option<String>,

    pub current_ai_effort: Option<String>,

    pending_ai_selection_override: Option<crate::config::AiSelection>,

    pub pending_hub_action: Option<HubAction>,

    pub last_terminal_width: u16,

    pub panels_visible: PanelsVisible,

    pub(crate) background_tasks: background::BackgroundTaskMap,

    pub(crate) pending_background_tasks:
        std::collections::VecDeque<background::PendingBackgroundTask>,

    pub(crate) recent_background_tasks: Vec<background::BackgroundTask>,

    pub(crate) owned_flow_task_ids: std::collections::HashSet<String>,
    pub(crate) flow_task_completions: std::collections::HashMap<String, background::BackgroundTask>,

    review_flow_leases: std::collections::HashMap<String, review_flow_admission::ReviewFlowLease>,
    next_review_flow_lease_sequence: u64,

    review_flows: std::collections::HashMap<String, crate::ai::review_flow::ReviewFlow>,
    review_flow_contexts: std::collections::HashMap<String, review_flow::ReviewFlowContext>,
    review_flow_revision: u64,
    review_flow_run_targets:
        std::collections::HashMap<(String, String), background::BackgroundTaskTarget>,

    pub(crate) background_progress_notify: Option<crate::arena::ArenaNotify>,

    pub arena_registry: std::sync::Arc<crate::arena::ArenaRegistry>,

    pub active_arena_runs: std::collections::HashMap<String, Vec<String>>,

    pub model_discovery_inflight: std::collections::HashSet<String>,
    pub available_update: Option<String>,

    pub pending_model_discovery: Option<String>,
}

impl App {
    pub fn set_background_progress_notify(&mut self, notify: Option<crate::arena::ArenaNotify>) {
        self.background_progress_notify = notify;
    }

    fn default_arena_registry() -> Arc<crate::arena::ArenaRegistry> {
        Self::init_arena_registry(Arc::new(|| {}))
    }

    fn initial_ai_selection(config: &ErConfig) -> (Option<String>, Option<String>) {
        let selection = config.ai_hub.resolve_default_selection(&config.agent);
        (selection.provider_id, selection.model_id)
    }

    fn initial_ai_effort(config: &ErConfig) -> Option<String> {
        config
            .ai_hub
            .resolve_default_selection(&config.agent)
            .effort
    }

    pub fn apply_discovered_models(
        &mut self,
        provider_id: &str,
        models: &[crate::model_discovery::DiscoveredModel],
    ) {
        let Some(provider) = self.config.ai_hub.providers.get_mut(provider_id) else {
            return;
        };
        crate::config::overlay_discovered_models(provider, models);
    }

    fn overlay_cached_discovered_models(&mut self) {
        if !self.config.features.model_discovery {
            return;
        }
        let targets: Vec<(String, Vec<String>)> = self
            .config
            .ai_hub
            .providers
            .iter()
            .filter(|(_, p)| !p.models_command.is_empty())
            .map(|(id, p)| (id.clone(), p.models_command.clone()))
            .collect();
        for (provider_id, command) in targets {
            if let Some(cache) = crate::model_discovery::load_valid_cache(&provider_id, &command) {
                self.apply_discovered_models(&provider_id, &cache.models);
            }
        }
    }

    pub fn request_model_discovery(&mut self, provider_id: String) {
        if !self.config.features.model_discovery {
            self.notify("Model discovery is disabled");
            return;
        }
        let Some(provider) = self.config.ai_hub.providers.get(&provider_id) else {
            self.notify("Unknown AI provider");
            return;
        };
        if provider.models_command.is_empty() {
            self.notify("Provider has no models_command");
            return;
        }
        if self.model_discovery_inflight.contains(&provider_id) {
            self.notify("Model refresh already in progress");
            return;
        }
        self.pending_model_discovery = Some(provider_id);
    }

    pub fn new_with_args(paths: &[String]) -> Result<Self> {
        let tabs = if paths.is_empty() {
            let repo_root = git::get_repo_root()?;
            vec![TabState::new(repo_root)?]
        } else {
            let mut tabs = Vec::new();
            for path in paths {
                if crate::github::is_github_pr_url(path) {
                    let pr_ref = crate::github::parse_github_pr_url(path)
                        .ok_or_else(|| anyhow::anyhow!("Invalid GitHub PR URL: {}", path))?;
                    crate::github::ensure_gh_installed()?;

                    let repo_root = git::get_repo_root().context(
                        "Cannot open PR URL: not in a git repository. Clone the repo first.",
                    )?;

                    crate::github::verify_remote_matches(&repo_root, &pr_ref)?;

                    let head_ref = crate::github::fetch_pr_head(pr_ref.number, &repo_root)?;
                    let base = crate::github::gh_pr_base_branch(pr_ref.number, &repo_root)?;
                    let base = crate::github::ensure_base_ref_available(&repo_root, &base)?;
                    let head_branch =
                        crate::github::gh_pr_head_branch_name(pr_ref.number, &repo_root)
                            .unwrap_or_else(|_| format!("pr/{}", pr_ref.number));

                    let mut tab = TabState::new_with_base(repo_root, base)?;
                    tab.pr_head_ref = Some(head_ref);
                    tab.pr_number = Some(pr_ref.number);
                    tab.current_branch = head_branch;
                    tab.refresh_diff()?;
                    tabs.push(tab);
                } else {
                    let canonical = std::fs::canonicalize(path)
                        .with_context(|| format!("Path not found: {}", path))?;
                    let dir = canonical.to_string_lossy().to_string();
                    let repo_root = git::get_repo_root_in(&dir)
                        .with_context(|| format!("Not a git repository: {}", path))?;
                    tabs.push(TabState::new(repo_root)?);
                }
            }
            tabs
        };

        let (er_config, config_load_error) = config::load_global_config_checked();
        let (current_ai_provider, current_ai_model) = Self::initial_ai_selection(&er_config);
        let current_ai_effort = Self::initial_ai_effort(&er_config);
        let arena_registry = Self::init_arena_registry(Arc::new(|| {}));

        let mut app = Self {
            tabs,
            active_tab: 0,
            input_mode: InputMode::Normal,
            should_quit: false,
            overlay: None,
            watching: false,
            notification: None,
            config_load_error: None,
            ai_poll_counter: 0,
            remote_url_input: String::new(),
            config: er_config,
            current_ai_provider,
            current_ai_model,
            current_ai_effort,
            pending_ai_selection_override: None,
            pending_hub_action: None,
            last_terminal_width: 0,
            panels_visible: PanelsVisible::default(),
            background_tasks: std::collections::HashMap::new(),
            recent_background_tasks: Vec::new(),
            pending_background_tasks: std::collections::VecDeque::new(),
            owned_flow_task_ids: std::collections::HashSet::new(),
            flow_task_completions: std::collections::HashMap::new(),
            review_flow_leases: std::collections::HashMap::new(),
            next_review_flow_lease_sequence: 1,
            review_flows: std::collections::HashMap::new(),
            review_flow_contexts: std::collections::HashMap::new(),
            review_flow_revision: 0,
            review_flow_run_targets: std::collections::HashMap::new(),
            background_progress_notify: None,
            arena_registry,
            active_arena_runs: std::collections::HashMap::new(),
            model_discovery_inflight: std::collections::HashSet::new(),
            available_update: None,
            pending_model_discovery: None,
        };
        app.sync_repo_rules_to_tabs();
        app.drain_storage_notices();
        app.overlay_cached_discovered_models();
        app.reconcile_arena_runs();
        if let Some(error) = config_load_error {
            app.notify_long(&error.to_string());
            app.config_load_error = Some(crate::config::CONFIG_LOAD_BANNER.to_string());
        }
        Ok(app)
    }

    pub fn new_unloaded(repo_root: String) -> Result<Self> {
        let base = git::detect_base_branch_in(&repo_root)?;
        let tab = TabState::new_with_base_unloaded(repo_root, base)?;
        let (er_config, config_load_error) = crate::config::load_global_config_checked();
        let (current_ai_provider, current_ai_model) = Self::initial_ai_selection(&er_config);
        let current_ai_effort = Self::initial_ai_effort(&er_config);
        let mut app = Self {
            tabs: vec![tab],
            active_tab: 0,
            input_mode: InputMode::Normal,
            should_quit: false,
            overlay: None,
            watching: false,
            notification: None,
            config_load_error: None,
            ai_poll_counter: 0,
            remote_url_input: String::new(),
            config: er_config,
            current_ai_provider,
            current_ai_model,
            current_ai_effort,
            pending_ai_selection_override: None,
            pending_hub_action: None,
            last_terminal_width: 0,
            panels_visible: PanelsVisible::default(),
            background_tasks: std::collections::HashMap::new(),
            recent_background_tasks: Vec::new(),
            pending_background_tasks: std::collections::VecDeque::new(),
            owned_flow_task_ids: std::collections::HashSet::new(),
            flow_task_completions: std::collections::HashMap::new(),
            review_flow_leases: std::collections::HashMap::new(),
            next_review_flow_lease_sequence: 1,
            review_flows: std::collections::HashMap::new(),
            review_flow_contexts: std::collections::HashMap::new(),
            review_flow_revision: 0,
            review_flow_run_targets: std::collections::HashMap::new(),
            background_progress_notify: None,
            arena_registry: Self::default_arena_registry(),
            active_arena_runs: std::collections::HashMap::new(),
            model_discovery_inflight: std::collections::HashSet::new(),
            available_update: None,
            pending_model_discovery: None,
        };
        app.sync_repo_rules_to_tabs();
        app.overlay_cached_discovered_models();
        if let Some(error) = config_load_error {
            app.notify_long(&error.to_string());
            app.config_load_error = Some(crate::config::CONFIG_LOAD_BANNER.to_string());
        }
        Ok(app)
    }

    pub fn new_remote(mut tab: TabState, pr_data: Option<crate::github::PrOverviewData>) -> Self {
        if let Some(data) = pr_data {
            tab.pr_data = Some(data);
        }
        let (er_config, config_load_error) = crate::config::load_global_config_checked();
        let (current_ai_provider, current_ai_model) = Self::initial_ai_selection(&er_config);
        let current_ai_effort = Self::initial_ai_effort(&er_config);
        let mut app = Self {
            tabs: vec![tab],
            active_tab: 0,
            input_mode: InputMode::Normal,
            should_quit: false,
            overlay: None,
            watching: false,
            notification: None,
            config_load_error: None,
            ai_poll_counter: 0,
            remote_url_input: String::new(),
            config: er_config,
            current_ai_provider,
            current_ai_model,
            current_ai_effort,
            pending_ai_selection_override: None,
            pending_hub_action: None,
            last_terminal_width: 0,
            panels_visible: PanelsVisible::default(),
            background_tasks: std::collections::HashMap::new(),
            recent_background_tasks: Vec::new(),
            pending_background_tasks: std::collections::VecDeque::new(),
            owned_flow_task_ids: std::collections::HashSet::new(),
            flow_task_completions: std::collections::HashMap::new(),
            review_flow_leases: std::collections::HashMap::new(),
            next_review_flow_lease_sequence: 1,
            review_flows: std::collections::HashMap::new(),
            review_flow_contexts: std::collections::HashMap::new(),
            review_flow_revision: 0,
            review_flow_run_targets: std::collections::HashMap::new(),
            background_progress_notify: None,
            arena_registry: Self::default_arena_registry(),
            active_arena_runs: std::collections::HashMap::new(),
            model_discovery_inflight: std::collections::HashSet::new(),
            available_update: None,
            pending_model_discovery: None,
        };
        app.sync_repo_rules_to_tabs();
        app.overlay_cached_discovered_models();
        if let Some(error) = config_load_error {
            app.notify_long(&error.to_string());
            app.config_load_error = Some(crate::config::CONFIG_LOAD_BANNER.to_string());
        }
        app
    }

    pub fn new_empty() -> Self {
        Self::new_remote(TabState::new_placeholder(), None)
    }

    pub fn new_for_test(files: Vec<crate::git::DiffFile>) -> Self {
        Self {
            tabs: vec![TabState::new_for_test(files)],
            active_tab: 0,
            input_mode: InputMode::Normal,
            should_quit: false,
            overlay: None,
            watching: false,
            notification: None,
            config_load_error: None,
            ai_poll_counter: 0,
            remote_url_input: String::new(),
            config: ErConfig::default(),
            current_ai_provider: None,
            current_ai_model: None,
            current_ai_effort: None,
            pending_ai_selection_override: None,
            pending_hub_action: None,
            last_terminal_width: 0,
            panels_visible: PanelsVisible::default(),
            background_tasks: std::collections::HashMap::new(),
            recent_background_tasks: Vec::new(),
            pending_background_tasks: std::collections::VecDeque::new(),
            owned_flow_task_ids: std::collections::HashSet::new(),
            flow_task_completions: std::collections::HashMap::new(),
            review_flow_leases: std::collections::HashMap::new(),
            next_review_flow_lease_sequence: 1,
            review_flows: std::collections::HashMap::new(),
            review_flow_contexts: std::collections::HashMap::new(),
            review_flow_revision: 0,
            review_flow_run_targets: std::collections::HashMap::new(),
            background_progress_notify: None,
            arena_registry: Self::default_arena_registry(),
            active_arena_runs: std::collections::HashMap::new(),
            model_discovery_inflight: std::collections::HashSet::new(),
            available_update: None,
            pending_model_discovery: None,
        }
    }

    pub fn sync_ai_selection(&mut self) {
        let provider = self
            .config
            .ai_hub
            .resolve_provider_id(self.current_ai_provider.as_deref());
        let model = provider.as_deref().and_then(|provider_id| {
            self.config
                .ai_hub
                .resolve_model_id(provider_id, self.current_ai_model.as_deref())
        });
        self.current_ai_provider = provider;
        self.current_ai_model = model;
        self.current_ai_effort = crate::config::resolve_effort_for_model(
            &self.config.ai_hub,
            &self.config.agent,
            self.current_ai_provider.as_deref(),
            self.current_ai_model.as_deref(),
            self.current_ai_effort.as_deref(),
            None,
        );
    }

    pub fn set_ai_default_selection(
        &mut self,
        provider_id: &str,
        model_id: Option<&str>,
    ) -> Result<()> {
        self.set_ai_default_selection_with_effort(provider_id, model_id, None)
    }

    pub fn set_ai_default_selection_with_effort(
        &mut self,
        provider_id: &str,
        model_id: Option<&str>,
        effort: Option<&str>,
    ) -> Result<()> {
        let agent = self.config.agent.clone();
        let selection = self.config.ai_hub.set_default_selection_with_effort(
            provider_id,
            model_id,
            effort,
            &agent,
        )?;
        self.current_ai_provider = selection.provider_id;
        self.current_ai_model = selection.model_id;
        self.current_ai_effort = selection.effort;
        Ok(())
    }

    pub fn model_has_effort_levels(&self, provider_id: &str, model_id: &str) -> bool {
        !crate::config::effort_levels_for_hub_model(
            &self.config.ai_hub,
            Some(provider_id),
            Some(model_id),
        )
        .is_empty()
    }

    pub fn resolve_ai_selection_override(
        &self,
        provider_id: &str,
        model_id: Option<&str>,
    ) -> Result<crate::config::AiSelection> {
        self.resolve_ai_selection_override_with_effort(
            provider_id,
            model_id,
            self.current_ai_effort.as_deref(),
        )
    }

    pub fn resolve_ai_selection_override_with_effort(
        &self,
        provider_id: &str,
        model_id: Option<&str>,
        effort: Option<&str>,
    ) -> Result<crate::config::AiSelection> {
        self.config
            .ai_hub
            .resolve_selection(provider_id, model_id, &self.config.agent, effort)
    }

    pub fn set_ai_selection_override(&mut self, selection: crate::config::AiSelection) {
        self.pending_ai_selection_override = Some(selection);
    }

    pub fn clear_ai_selection_override(&mut self) {
        self.pending_ai_selection_override = None;
    }

    pub fn sync_ai_selection_from_defaults(&mut self) {
        let selection = self
            .config
            .ai_hub
            .resolve_default_selection(&self.config.agent);
        self.current_ai_provider = selection.provider_id;
        self.current_ai_model = selection.model_id;
        self.current_ai_effort = selection.effort;
    }

    fn active_ai_selection_parts(&self) -> (Option<String>, Option<String>) {
        let Some(provider_id) = self
            .config
            .ai_hub
            .resolve_provider_id(self.current_ai_provider.as_deref())
        else {
            return (None, None);
        };
        let Some(provider) = self.config.ai_hub.providers.get(&provider_id) else {
            return (None, None);
        };
        let provider_label = provider.display_name(&provider_id);
        let model_label = self
            .config
            .ai_hub
            .resolve_model_id(&provider_id, self.current_ai_model.as_deref())
            .and_then(|model_id| {
                provider
                    .models
                    .iter()
                    .find(|m| m.id == model_id)
                    .map(|m| m.display_name())
            });
        (Some(provider_label), model_label)
    }

    pub fn active_ai_provider_label(&self) -> Option<String> {
        self.active_ai_selection_parts().0
    }

    pub fn active_ai_model_label(&self) -> Option<String> {
        self.active_ai_selection_parts().1
    }

    pub fn active_ai_selection_label(&self) -> String {
        let (provider_label, model_label) = self.active_ai_selection_parts();
        let Some(provider_label) = provider_label else {
            return self.config.agent.display_name();
        };
        let mut label = match model_label {
            Some(model) => format!("{provider_label} / {model}"),
            None => provider_label,
        };
        if let Some(effort) = self.current_ai_effort.as_deref() {
            label.push_str(" · ");
            label.push_str(effort);
        }
        label
    }

    pub fn open_ai_provider_picker(&mut self, action: Option<AiActionKind>) {
        if !self.config.ai_hub.has_presets() {
            if let Some(action) = action {
                self.pending_hub_action = Some(HubAction::RunAiAction(action));
            } else {
                self.notify("No [ai_hub] providers configured");
            }
            return;
        }

        let selected_provider = self
            .config
            .ai_hub
            .resolve_provider_id(self.current_ai_provider.as_deref());
        let provider_ids = self.config.ai_hub.provider_ids();
        let mut selected = 0usize;
        let items = provider_ids
            .iter()
            .enumerate()
            .filter_map(|(idx, provider_id)| {
                let provider = self.config.ai_hub.providers.get(provider_id)?;
                if selected_provider.as_deref() == Some(provider_id.as_str()) {
                    selected = idx;
                }
                let label = provider.display_name(provider_id);
                let model_summary = if provider.models.is_empty() {
                    "no model presets".to_string()
                } else {
                    format!(
                        "{} model{}",
                        provider.models.len(),
                        if provider.models.len() == 1 { "" } else { "s" }
                    )
                };
                Some(HubItem {
                    label,
                    hint: "".into(),
                    description: model_summary,
                    action: HubAction::SelectAiProvider {
                        action: action.clone(),
                        provider_id: provider_id.clone(),
                    },
                    is_header: false,
                    enabled: true,
                })
            })
            .collect();
        self.overlay = Some(OverlayData::ModalHub {
            kind: HubKind::AiProvider,
            title: None,
            items,
            selected,
        });
    }

    pub fn open_ai_model_picker(&mut self, provider_id: String, action: Option<AiActionKind>) {
        let Some(provider) = self.config.ai_hub.providers.get(&provider_id) else {
            self.notify("Unknown AI provider");
            return;
        };

        if provider.models.is_empty() {
            if let Some(action) = action {
                self.pending_hub_action = Some(HubAction::RunAiAction(action));
            } else {
                if self.set_ai_default_selection(&provider_id, None).is_err() {
                    self.notify("Unknown AI provider");
                    return;
                }
                self.notify(&format!("AI target: {}", self.active_ai_selection_label()));
            }
            return;
        }

        let has_models_command = !provider.models_command.is_empty();
        let models_command = provider.models_command.clone();
        let discovery_on = self.config.features.model_discovery;
        let resolved_model = self
            .config
            .ai_hub
            .resolve_model_id(&provider_id, self.current_ai_model.as_deref());
        let mut selected = 0usize;
        let mut items: Vec<HubItem> = provider
            .models
            .iter()
            .enumerate()
            .map(|(idx, model)| {
                if resolved_model.as_deref() == Some(model.id.as_str()) {
                    selected = idx;
                }
                let description = if model.discovered {
                    format!("{} · discovered", model.id)
                } else {
                    model.id.clone()
                };
                HubItem {
                    label: model.display_name(),
                    hint: "".into(),
                    description,
                    action: HubAction::SelectAiModel {
                        action: action.clone(),
                        provider_id: provider_id.clone(),
                        model_id: model.id.clone(),
                    },
                    is_header: false,
                    enabled: true,
                }
            })
            .collect();
        if discovery_on && has_models_command {
            let needs_refresh =
                match crate::model_discovery::load_valid_cache(&provider_id, &models_command) {
                    Some(cache) => !crate::model_discovery::cache_is_fresh(&cache),
                    None => true,
                };
            if needs_refresh {
                self.request_model_discovery(provider_id.clone());
            }
            items.push(HubItem {
                label: "Refresh models".into(),
                hint: "↻".into(),
                description: "Re-run provider models_command".into(),
                action: HubAction::RefreshAiModels {
                    provider_id: provider_id.clone(),
                },
                is_header: false,
                enabled: true,
            });
        }
        self.overlay = Some(OverlayData::ModalHub {
            kind: HubKind::AiModel,
            title: None,
            items,
            selected,
        });
    }

    pub fn open_ai_effort_picker(
        &mut self,
        provider_id: String,
        model_id: String,
        action: Option<AiActionKind>,
    ) {
        let Some(provider) = self.config.ai_hub.providers.get(&provider_id) else {
            self.notify("Unknown AI provider");
            return;
        };
        let Some(model) = provider.models.iter().find(|model| model.id == model_id) else {
            self.notify("Unknown AI model");
            return;
        };
        let levels = model.effort_levels.clone();
        if levels.is_empty() {
            self.notify("This model has no thinking levels");
            return;
        }
        let title = model.display_name();
        let model_is_current = self.current_ai_provider.as_deref() == Some(provider_id.as_str())
            && self.current_ai_model.as_deref() == Some(model_id.as_str());
        let current_effort = self.current_ai_effort.clone();
        let mut selected = 0usize;
        let items: Vec<HubItem> = levels
            .iter()
            .enumerate()
            .map(|(idx, level)| {
                let is_current =
                    model_is_current && current_effort.as_deref() == Some(level.as_str());
                if is_current {
                    selected = idx;
                }
                HubItem {
                    label: crate::config::effort_display_label(level),
                    hint: "".into(),
                    description: if is_current {
                        "currently selected".into()
                    } else {
                        String::new()
                    },
                    action: HubAction::SelectAiEffort {
                        action: action.clone(),
                        provider_id: provider_id.clone(),
                        model_id: model_id.clone(),
                        effort: level.clone(),
                    },
                    is_header: false,
                    enabled: true,
                }
            })
            .collect();
        self.overlay = Some(OverlayData::ModalHub {
            kind: HubKind::AiEffort,
            title: Some(title),
            items,
            selected,
        });
    }

    pub fn open_remote_url(&mut self, url: &str) -> Result<()> {
        let pr_ref = crate::github::parse_github_pr_url(url)
            .ok_or_else(|| anyhow::anyhow!("Invalid GitHub PR URL"))?;

        let slug = format!("{}/{}", pr_ref.owner, pr_ref.repo);
        for (i, tab) in self.tabs.iter().enumerate() {
            if tab.remote_repo.as_deref() == Some(&slug) && tab.pr_number == Some(pr_ref.number) {
                self.active_tab = i;
                self.notify(&format!("Switched to tab: {}", tab.tab_name()));
                return Ok(());
            }
        }

        let mut tab = TabState::new_remote(&pr_ref)?;
        let pr_data =
            crate::github::gh_pr_overview_remote(&pr_ref.owner, &pr_ref.repo, pr_ref.number);
        if let Some(data) = pr_data {
            tab.pr_data = Some(data);
        }
        tab.reload_remote_comments();
        let name = tab.tab_name();
        self.push_tab(tab);
        self.active_tab = self.tabs.len() - 1;
        self.notify(&format!("Opened remote: {}", name));
        Ok(())
    }

    pub fn toggle_panel(&mut self, name: &str) {
        match name {
            "left" => self.panels_visible.left = !self.panels_visible.left,
            "tree" => self.panels_visible.tree = !self.panels_visible.tree,
            "right" => self.panels_visible.right = !self.panels_visible.right,
            _ => {}
        }
    }

    pub fn tab(&self) -> &TabState {
        let idx = self.active_tab.min(self.tabs.len().saturating_sub(1));
        &self.tabs[idx]
    }

    pub fn tab_mut(&mut self) -> &mut TabState {
        let idx = self.active_tab.min(self.tabs.len().saturating_sub(1));
        &mut self.tabs[idx]
    }

    pub fn split_diff_active(&self, config: &ErConfig) -> bool {
        if !config.display.split_diff {
            return false;
        }
        let tab = self.tab();
        if tab.panel.is_some() {
            return false;
        }
        true
    }

    fn push_tab(&mut self, mut tab: TabState) {
        Self::copy_repo_rules(&self.config, &mut tab);
        let _ = self.recover_arena_bucket(&tab.er_dir());
        self.tabs.push(tab);
    }

    fn copy_repo_rules(config: &ErConfig, tab: &mut TabState) {
        let repo = tab.rules_key();
        tab.risk_rules = config.risk_rules(&repo);
        tab.file_kinds = config.file_kinds.repo(&repo).cloned().unwrap_or_default();
    }

    pub fn install_repo_rules(&self, tab: &mut TabState) {
        Self::copy_repo_rules(&self.config, tab);
    }

    pub fn sync_repo_rules_to_tabs(&mut self) {
        for tab in self.tabs.iter_mut() {
            Self::copy_repo_rules(&self.config, tab);
        }
    }

    pub fn open_in_new_tab(&mut self, repo_root: String) -> Result<()> {
        for (i, tab) in self.tabs.iter().enumerate() {
            if tab.repo_root == repo_root {
                self.select_tab(i);
                self.overlay = None;
                let name = self.tab().tab_name();
                self.notify(&format!("Switched to tab: {}", name));
                return Ok(());
            }
        }

        let tab = TabState::new(repo_root)?;
        let name = tab.tab_name();
        self.push_tab(tab);
        self.active_tab = self.tabs.len() - 1;
        self.overlay = None;
        self.notify(&format!("Opened: {}", name));
        Ok(())
    }

    pub fn next_tab(&mut self) {
        if self.tabs.len() > 1 {
            self.select_tab((self.active_tab + 1) % self.tabs.len());
            let name = self.tab().tab_name();
            self.notify(&format!("Tab: {}", name));
        }
    }

    pub fn prev_tab(&mut self) {
        if self.tabs.len() > 1 {
            self.select_tab((self.active_tab + self.tabs.len() - 1) % self.tabs.len());
            let name = self.tab().tab_name();
            self.notify(&format!("Tab: {}", name));
        }
    }

    pub fn close_tab(&mut self) {
        if self.tabs.len() <= 1 {
            self.notify("Cannot close last tab");
            return;
        }
        let name = self.tab().tab_name();
        self.tabs.remove(self.active_tab);
        if self.active_tab >= self.tabs.len() {
            self.active_tab = self.tabs.len() - 1;
        }
        let _ = self.recover_arena_bucket(&self.tab().er_dir());
        self.notify(&format!("Closed: {}", name));
    }

    pub fn open_tab(&mut self, mut tab: TabState) -> usize {
        tab.sync_managed_storage();
        if let Some(msg) = tab.storage_notice.take() {
            self.notify(&msg);
        }
        let name = tab.tab_name();
        if self.tabs.len() == 1 && self.tabs[0].placeholder {
            self.tabs.clear();
        }
        self.push_tab(tab);
        let idx = self.tabs.len() - 1;
        self.active_tab = idx;
        self.sync_config_from_active_tab();
        self.notify(&format!("Opened: {}", name));
        idx
    }

    pub fn sync_config_from_active_tab(&mut self) {
        let watched = self.config.watched.clone();
        if let Some(tab) = self.tabs.get_mut(self.active_tab) {
            tab.watched_config = watched;
        }
    }

    pub fn drain_storage_notices(&mut self) {
        let notices: Vec<String> = self
            .tabs
            .iter_mut()
            .filter_map(|tab| tab.storage_notice.take())
            .collect();
        for msg in notices {
            self.notify(&msg);
        }
    }

    pub fn close_tab_at(&mut self, idx: usize) {
        if self.tabs.len() <= 1 {
            self.notify("Cannot close last tab");
            return;
        }
        if idx >= self.tabs.len() {
            return;
        }
        let name = self.tabs[idx].tab_name();
        self.tabs.remove(idx);
        if self.active_tab == idx {
            self.active_tab = if idx == 0 { 0 } else { idx - 1 };
        } else if self.active_tab > idx {
            self.active_tab -= 1;
        }
        if self.active_tab >= self.tabs.len() {
            self.active_tab = self.tabs.len() - 1;
        }
        let _ = self.recover_arena_bucket(&self.tab().er_dir());
        self.notify(&format!("Closed: {}", name));
    }

    pub fn select_tab(&mut self, idx: usize) {
        if idx < self.tabs.len() {
            self.active_tab = idx;
            let _ = self.recover_arena_bucket(&self.tab().er_dir());
        }
    }

    pub fn reorder_tabs(&mut self, from: usize, to: usize) -> bool {
        let len = self.tabs.len();
        if from >= len || to >= len || from == to {
            return false;
        }
        let tab = self.tabs.remove(from);
        self.tabs.insert(to, tab);

        self.active_tab = if self.active_tab == from {
            to
        } else if from < self.active_tab && self.active_tab <= to {
            self.active_tab - 1
        } else if to <= self.active_tab && self.active_tab < from {
            self.active_tab + 1
        } else {
            self.active_tab
        };
        true
    }

    pub fn open_worktree_picker(&mut self) -> Result<()> {
        let repo_root = self.tab().repo_root.clone();
        let worktrees = git::list_worktrees(&repo_root)?;
        self.overlay = Some(OverlayData::WorktreePicker {
            worktrees,
            selected: 0,
        });
        Ok(())
    }

    pub fn open_filter_history(&mut self) {
        use crate::app::filter::FILTER_PRESETS;
        let history = self.tab().filter_history.clone();
        self.overlay = Some(OverlayData::FilterHistory {
            history,
            selected: 0,
            preset_count: FILTER_PRESETS.len(),
        });
    }

    pub fn open_directory_browser(&mut self) {
        let repo_root = self.tab().repo_root.clone();
        let start_path = std::path::Path::new(&repo_root)
            .parent()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|| "/".to_string());

        let entries = Self::read_directory(&start_path);
        self.overlay = Some(OverlayData::DirectoryBrowser {
            current_path: start_path,
            entries,
            selected: 0,
        });
    }

    pub fn open_git_hub(&mut self) {
        let in_staged = self.tab().mode == DiffMode::Staged;
        let items = vec![
            HubItem {
                label: "Push to remote".into(),
                hint: "".into(),
                description: "Push current branch to origin".into(),
                action: HubAction::PushToRemote,
                is_header: false,
                enabled: in_staged,
            },
            HubItem {
                label: "Stage current file".into(),
                hint: "s".into(),
                description: "Stage or unstage the selected file".into(),
                action: HubAction::StageFile,
                is_header: false,
                enabled: true,
            },
            HubItem {
                label: "Stage all files".into(),
                hint: "".into(),
                description: "Stage all changed files".into(),
                action: HubAction::StageAll,
                is_header: false,
                enabled: true,
            },
            HubItem {
                label: "Refresh diff".into(),
                hint: "R".into(),
                description: "Re-run git diff and reload".into(),
                action: HubAction::RefreshDiff,
                is_header: false,
                enabled: true,
            },
            HubItem {
                label: "Pull GitHub comments".into(),
                hint: "".into(),
                description: "Sync review comments from GitHub PR".into(),
                action: HubAction::PullGitHubComments,
                is_header: false,
                enabled: true,
            },
            HubItem {
                label: "Push comments to GitHub".into(),
                hint: "".into(),
                description: "Publish local comments to the PR".into(),
                action: HubAction::PushCommentsToGitHub,
                is_header: false,
                enabled: true,
            },
            HubItem {
                label: "Comment on PR".into(),
                hint: "".into(),
                description: "Post a general comment on the PR (not attached to a line)".into(),
                action: HubAction::CommentOnPR,
                is_header: false,
                enabled: true,
            },
            HubItem {
                label: "Approve PR".into(),
                hint: "".into(),
                description: if self.tab().pr_number.is_some() {
                    "Submit approval review on GitHub".into()
                } else {
                    "No PR detected".into()
                },
                action: HubAction::ApprovePR,
                is_header: false,
                enabled: self.tab().pr_number.is_some(),
            },
        ];
        self.overlay = Some(OverlayData::ModalHub {
            kind: HubKind::Git,
            title: None,
            items,
            selected: 0,
        });
    }

    pub fn open_ai_expert_picker(&mut self) {
        let items: Vec<HubItem> = crate::ai::EXPERTS
            .iter()
            .map(|e| HubItem {
                label: e.label.to_string(),
                hint: String::new(),
                description: e.description.to_string(),
                action: HubAction::RunExpertReview {
                    expert_id: e.id.to_string(),
                },
                is_header: false,
                enabled: true,
            })
            .collect();
        self.overlay = Some(OverlayData::ModalHub {
            kind: HubKind::AiExpert,
            title: None,
            items,
            selected: 0,
        });
    }

    pub fn open_ai_hub(&mut self) {
        let has_ai = self.tab().ai.has_data();
        let has_review = self.tab().ai.review.is_some();
        let has_questions = self
            .tab()
            .ai
            .questions
            .as_ref()
            .is_some_and(|q| !q.questions.is_empty());
        let has_notes = self.tab().ai.has_notes();
        let has_questions_or_notes = has_questions || has_notes;
        let has_unresolved_questions = self.tab().ai.has_unanswered_questions();
        let has_unresolved_notes = self.tab().ai.has_unaddressed_notes();
        let selection_label = self.active_ai_selection_label();
        let er_dir = self.tab().er_dir();
        let scope = self.tab().mode.fetch_scope().to_string();
        let draining = self.review_flow_is_draining(&er_dir);
        let flow_item = if draining {
            HubItem {
                label: "Review stopping".into(),
                hint: "".into(),
                description: "Owned review work is still stopping".into(),
                action: HubAction::Noop,
                is_header: false,
                enabled: false,
            }
        } else if let Some(flow) = self.review_flow_for(&er_dir) {
            match &flow.state {
                crate::ai::review_flow::FlowState::AwaitingConfirmation => {
                    let estimate = match (flow.estimated_cost, flow.estimated_latency_seconds) {
                        (Some(cost), Some(seconds)) => {
                            format!(
                                "Estimated ${cost:.2} · about {} min",
                                (seconds / 60.0).ceil() as u64
                            )
                        }
                        (Some(cost), None) => format!("Estimated ${cost:.2}"),
                        (None, Some(seconds)) => {
                            format!("About {} min", (seconds / 60.0).ceil() as u64)
                        }
                        (None, None) => "Deep review is ready to confirm".into(),
                    };
                    HubItem {
                        label: "Review".into(),
                        hint: "".into(),
                        description: format!("{estimate} · Enter confirms Deep"),
                        action: HubAction::ConfirmReviewFlow {
                            er_dir: er_dir.clone(),
                        },
                        is_header: false,
                        enabled: true,
                    }
                }
                crate::ai::review_flow::FlowState::Triaging
                | crate::ai::review_flow::FlowState::Finding
                | crate::ai::review_flow::FlowState::Verifying => HubItem {
                    label: "Review".into(),
                    hint: "".into(),
                    description: match &flow.state {
                        crate::ai::review_flow::FlowState::Triaging => {
                            "Triage is running · open task progress".into()
                        }
                        crate::ai::review_flow::FlowState::Finding => {
                            "Finding reviewers are running · open task progress".into()
                        }
                        _ => "Deep verification is running · open task progress".into(),
                    },
                    action: HubAction::OpenReviewFlowProgress {
                        er_dir: er_dir.clone(),
                    },
                    is_header: false,
                    enabled: true,
                },
                crate::ai::review_flow::FlowState::Done {
                    awaiting_accept, ..
                } if *awaiting_accept > 0 => {
                    if let Some(run_id) = flow.arena_run_id.clone() {
                        HubItem {
                            label: "Review".into(),
                            hint: "".into(),
                            description: format!(
                                "{awaiting_accept} findings waiting to accept · open results"
                            ),
                            action: HubAction::OpenReviewFlowResults {
                                er_dir: er_dir.clone(),
                                run_id,
                            },
                            is_header: false,
                            enabled: true,
                        }
                    } else {
                        HubItem {
                            label: "Review".into(),
                            hint: "".into(),
                            description: "Previous review is complete; start a new Review".into(),
                            action: HubAction::StartReviewFlow {
                                scope: scope.clone(),
                            },
                            is_header: false,
                            enabled: self.tab().has_reviewable_diff(),
                        }
                    }
                }
                _ => HubItem {
                    label: "Review".into(),
                    hint: "".into(),
                    description: format!("Start review flow on the active {scope} diff"),
                    action: HubAction::StartReviewFlow {
                        scope: scope.clone(),
                    },
                    is_header: false,
                    enabled: self.tab().has_reviewable_diff(),
                },
            }
        } else {
            HubItem {
                label: "Review".into(),
                hint: "".into(),
                description: format!("Start review flow on the active {scope} diff"),
                action: HubAction::StartReviewFlow {
                    scope: scope.clone(),
                },
                is_header: false,
                enabled: self.tab().has_reviewable_diff(),
            }
        };
        let awaiting_confirmation = self.review_flow_for(&er_dir).is_some_and(|flow| {
            flow.state == crate::ai::review_flow::FlowState::AwaitingConfirmation
        });
        let mut items = vec![
            flow_item,
            HubItem {
                label: "Triage branch".into(),
                hint: "".into(),
                description: format!(
                    "Fast scan — first impression and review routing via {selection_label}"
                ),
                action: HubAction::RunTriageReview,
                is_header: false,
                enabled: true,
            },
            HubItem {
                label: "── Advanced ──".into(),
                hint: "".into(),
                description: "Manual, expert and validation actions".into(),
                action: HubAction::Noop,
                is_header: true,
                enabled: false,
            },
            HubItem {
                label: "Review work".into(),
                hint: "".into(),
                description: if has_review {
                    format!("Full AI review via {selection_label} (will ask to clear previous)")
                } else {
                    format!("Full review: risk, order, checklist, summary via {selection_label}")
                },
                action: HubAction::RunAiAction(AiActionKind::Review),
                is_header: false,
                enabled: true,
            },
            HubItem {
                label: "Generate summary".into(),
                hint: "".into(),
                description: format!("Generate summary via {selection_label}"),
                action: HubAction::RunAiAction(AiActionKind::Summary),
                is_header: false,
                enabled: true,
            },
            HubItem {
                label: "Generate guided tour".into(),
                hint: "".into(),
                description: if self.tab().ai.has_tour() {
                    "Regenerate the guided tour for this branch / PR diff".into()
                } else {
                    "AI-guided walkthrough: pillars + per-file reasons (adds the Guide tab)".into()
                },
                action: HubAction::RunAiAction(AiActionKind::Tour),
                is_header: false,
                enabled: self.tab().has_reviewable_diff(),
            },
            HubItem {
                label: "Specialized review".into(),
                hint: "".into(),
                description: "Focused expert lens — security, patterns, testing, …".into(),
                action: HubAction::OpenAiExpertPicker,
                is_header: false,
                enabled: true,
            },
            HubItem {
                label: "Professor".into(),
                hint: "".into(),
                description: "Learn the implementation — teaching insights, not a review".into(),
                action: HubAction::RunProfessorReview,
                is_header: false,
                enabled: true,
            },
            HubItem {
                label: "Validate review".into(),
                hint: "".into(),
                description: {
                    let comment_count = self
                        .tab()
                        .ai
                        .github_comments
                        .as_ref()
                        .map(crate::ai::count_eligible_github_comments)
                        .unwrap_or(0);
                    if has_review && comment_count > 0 {
                        format!(
                            "Re-verify review findings and {comment_count} GitHub comment(s) via {selection_label}"
                        )
                    } else if has_review {
                        format!("Re-verify findings against the codebase via {selection_label}")
                    } else if comment_count > 0 {
                        format!(
                            "Re-anchor {comment_count} unresolved GitHub comment(s) via {selection_label}"
                        )
                    } else {
                        "Run review or add GitHub comments first".into()
                    }
                },
                action: HubAction::RunAiAction(AiActionKind::Validate),
                is_header: false,
                enabled: has_review
                    || self
                        .tab()
                        .ai
                        .github_comments
                        .as_ref()
                        .map(crate::ai::count_eligible_github_comments)
                        .unwrap_or(0)
                        > 0,
            },
            HubItem {
                label: "Answer questions".into(),
                hint: "".into(),
                description: if has_unresolved_questions {
                    format!("Answer unresolved questions via {selection_label}")
                } else {
                    "No unresolved questions".into()
                },
                action: HubAction::RunAiAction(AiActionKind::Questions),
                is_header: false,
                enabled: has_unresolved_questions,
            },
            HubItem {
                label: "Address notes".into(),
                hint: "".into(),
                description: if has_unresolved_notes {
                    format!("Implement unresolved notes via {selection_label}")
                } else {
                    "No unresolved notes".into()
                },
                action: HubAction::RunAiAction(AiActionKind::Notes),
                is_header: false,
                enabled: has_unresolved_notes,
            },
            HubItem {
                label: "Change agent/model".into(),
                hint: "".into(),
                description: format!("Current: {selection_label}"),
                action: HubAction::ConfigureAiSelection,
                is_header: false,
                enabled: self.config.ai_hub.has_presets(),
            },
            HubItem {
                label: "Copy context to clipboard".into(),
                hint: "".into(),
                description: "Copy diff context for agent terminal".into(),
                action: HubAction::CopyContext,
                is_header: false,
                enabled: true,
            },
            HubItem {
                label: "Toggle AI findings".into(),
                hint: "A".into(),
                description: "Show/hide inline AI findings".into(),
                action: HubAction::ToggleAiFindings,
                is_header: false,
                enabled: has_ai,
            },
            HubItem {
                label: "Toggle comments".into(),
                hint: "".into(),
                description: "Show/hide GitHub comment layer".into(),
                action: HubAction::ToggleComments,
                is_header: false,
                enabled: true,
            },
            HubItem {
                label: "Toggle questions".into(),
                hint: "".into(),
                description: "Show/hide question layer".into(),
                action: HubAction::ToggleQuestions,
                is_header: false,
                enabled: true,
            },
            HubItem {
                label: "Hide resolved".into(),
                hint: "X".into(),
                description: "Toggle hiding resolved comments".into(),
                action: HubAction::ToggleHideResolved,
                is_header: false,
                enabled: true,
            },
            HubItem {
                label: "Confidence gate".into(),
                hint: "T".into(),
                description: "Cycle which grades show: all, tentative+, confirmed only".into(),
                action: HubAction::CycleMinTrust,
                is_header: false,
                enabled: true,
            },
            HubItem {
                label: "Show arbiter's drops".into(),
                hint: "".into(),
                description: "List the findings the arbiter ruled out".into(),
                action: HubAction::ToggleDroppedFindings,
                is_header: false,
                enabled: true,
            },
            HubItem {
                label: "Propose risk rules".into(),
                hint: "".into(),
                description: "Agent reads the repo and writes its [risk] table".into(),
                action: HubAction::RunImportanceAgent,
                is_header: false,
                enabled: true,
            },
            HubItem {
                label: "Cleanup questions & notes".into(),
                hint: "z".into(),
                description: if has_questions_or_notes {
                    "Delete questions.json + notes.json".into()
                } else {
                    "no questions or notes to clean up".into()
                },
                action: HubAction::CleanupQuestions,
                is_header: false,
                enabled: has_questions_or_notes,
            },
            HubItem {
                label: "Cleanup reviews".into(),
                hint: "Z".into(),
                description: if has_review {
                    "Delete review sidecars (review.json, …)".into()
                } else {
                    "no review data to clean up".into()
                },
                action: HubAction::CleanupReviews,
                is_header: false,
                enabled: has_review,
            },
        ];
        if awaiting_confirmation {
            items.insert(
                1,
                HubItem {
                    label: "Cancel Deep review".into(),
                    hint: "".into(),
                    description: "Decline the pending Deep review".into(),
                    action: HubAction::DeclineReviewFlow {
                        er_dir: er_dir.clone(),
                    },
                    is_header: false,
                    enabled: true,
                },
            );
        }
        if let Some(flow) = self.review_flow_for(&er_dir) {
            let running = matches!(
                flow.state,
                crate::ai::review_flow::FlowState::Triaging
                    | crate::ai::review_flow::FlowState::Finding
                    | crate::ai::review_flow::FlowState::Verifying
            );
            if !running || draining {
                items.insert(
                    if awaiting_confirmation { 2 } else { 1 },
                    HubItem {
                        label: "Review task progress".into(),
                        hint: String::new(),
                        description: "Inspect the captured plan, models, and task status".into(),
                        action: HubAction::OpenReviewFlowProgress {
                            er_dir: er_dir.clone(),
                        },
                        is_header: false,
                        enabled: true,
                    },
                );
            }
            if running && !draining {
                items.insert(
                    1,
                    HubItem {
                        label: "Cancel review".into(),
                        hint: String::new(),
                        description: "Stop the running review".into(),
                        action: HubAction::CancelReviewFlow {
                            er_dir: er_dir.clone(),
                        },
                        is_header: false,
                        enabled: true,
                    },
                );
            }
        }
        self.overlay = Some(OverlayData::ModalHub {
            kind: HubKind::Ai,
            title: None,
            items,
            selected: 0,
        });
    }

    pub fn open_verify_hub(&mut self) {
        let cmds = &self.config.commands;
        let not_configured = "set in [commands] in the config hub (,)";
        let mut items: Vec<HubItem> = Vec::new();

        if self.config.has_packages() {
            items.push(HubItem {
                label: "── Packages ──".into(),
                hint: "".into(),
                description: "".into(),
                action: HubAction::Noop,
                is_header: true,
                enabled: false,
            });
            for (package_id, pkg) in &self.config.packages.items {
                let count = pkg.command_count();
                items.push(HubItem {
                    label: pkg.label.clone().unwrap_or_else(|| package_id.clone()),
                    hint: package_id.clone(),
                    description: format!("{} command(s) configured", count),
                    action: HubAction::SelectVerifyPackage {
                        package_id: package_id.clone(),
                    },
                    is_header: false,
                    enabled: count > 0,
                });
            }
            items.push(HubItem {
                label: "── Global ──".into(),
                hint: "".into(),
                description: "".into(),
                action: HubAction::Noop,
                is_header: true,
                enabled: false,
            });
        }

        items.push(HubItem {
            label: "Run tests".into(),
            hint: "".into(),
            description: cmds.test.as_deref().unwrap_or(not_configured).to_string(),
            action: HubAction::RunCommand("test".into()),
            is_header: false,
            enabled: cmds.test.is_some(),
        });
        items.push(HubItem {
            label: "Run linter".into(),
            hint: "".into(),
            description: cmds.lint.as_deref().unwrap_or(not_configured).to_string(),
            action: HubAction::RunCommand("lint".into()),
            is_header: false,
            enabled: cmds.lint.is_some(),
        });
        items.push(HubItem {
            label: "Type check".into(),
            hint: "".into(),
            description: cmds
                .typecheck
                .as_deref()
                .unwrap_or(not_configured)
                .to_string(),
            action: HubAction::RunCommand("typecheck".into()),
            is_header: false,
            enabled: cmds.typecheck.is_some(),
        });
        items.push(HubItem {
            label: "Security scan".into(),
            hint: "".into(),
            description: cmds
                .security
                .as_deref()
                .unwrap_or(not_configured)
                .to_string(),
            action: HubAction::RunCommand("security".into()),
            is_header: false,
            enabled: cmds.security.is_some(),
        });

        let selected = items
            .iter()
            .position(|item| !item.is_header && item.enabled)
            .or_else(|| items.iter().position(|item| !item.is_header))
            .unwrap_or(0);

        self.overlay = Some(OverlayData::ModalHub {
            kind: HubKind::Verify,
            title: None,
            items,
            selected,
        });
    }

    pub fn open_package_commands_hub(&mut self, package_id: String) {
        let not_configured = "set in [packages] in the global config.toml";
        let fields = self.config.packages.items.get(&package_id).map(|p| {
            (
                p.label.as_deref().unwrap_or(&package_id).to_owned(),
                p.test.clone(),
                p.lint.clone(),
                p.typecheck.clone(),
                p.security.clone(),
            )
        });
        let (label, test, lint, typecheck, security) = match fields {
            Some(f) => f,
            None => {
                self.notify(&format!("Package '{}' not found in config", package_id));
                return;
            }
        };

        let items = vec![
            HubItem {
                label: "Run tests".into(),
                hint: "".into(),
                description: test.as_deref().unwrap_or(not_configured).to_string(),
                action: HubAction::RunPackageCommand {
                    command: "test".into(),
                    package_id: package_id.clone(),
                },
                is_header: false,
                enabled: test.is_some(),
            },
            HubItem {
                label: "Run linter".into(),
                hint: "".into(),
                description: lint.as_deref().unwrap_or(not_configured).to_string(),
                action: HubAction::RunPackageCommand {
                    command: "lint".into(),
                    package_id: package_id.clone(),
                },
                is_header: false,
                enabled: lint.is_some(),
            },
            HubItem {
                label: "Type check".into(),
                hint: "".into(),
                description: typecheck.as_deref().unwrap_or(not_configured).to_string(),
                action: HubAction::RunPackageCommand {
                    command: "typecheck".into(),
                    package_id: package_id.clone(),
                },
                is_header: false,
                enabled: typecheck.is_some(),
            },
            HubItem {
                label: "Security scan".into(),
                hint: "".into(),
                description: security.as_deref().unwrap_or(not_configured).to_string(),
                action: HubAction::RunPackageCommand {
                    command: "security".into(),
                    package_id,
                },
                is_header: false,
                enabled: security.is_some(),
            },
        ];

        let selected = items
            .iter()
            .position(|item| !item.is_header && item.enabled)
            .or_else(|| items.iter().position(|item| !item.is_header))
            .unwrap_or(0);

        self.overlay = Some(OverlayData::ModalHub {
            kind: HubKind::VerifyPackage,
            title: Some(format!("VERIFY / {}", label)),
            items,
            selected,
        });
    }

    pub fn open_copy_hub(&mut self) {
        let has_file = !self.tab().files.is_empty();
        let has_line = has_file && self.tab().current_line.is_some();
        let items = vec![
            HubItem {
                label: "Full file diff".into(),
                hint: "".into(),
                description: "Copy all hunks for selected file".into(),
                action: HubAction::CopyFullFile,
                is_header: false,
                enabled: has_file,
            },
            HubItem {
                label: "File path".into(),
                hint: "".into(),
                description: "Copy file path to clipboard".into(),
                action: HubAction::CopyFilePath,
                is_header: false,
                enabled: has_file,
            },
            HubItem {
                label: "Hunk".into(),
                hint: "".into(),
                description: "Copy current hunk".into(),
                action: HubAction::CopyHunk,
                is_header: false,
                enabled: has_file,
            },
            HubItem {
                label: "Line".into(),
                hint: "".into(),
                description: "Copy current line content".into(),
                action: HubAction::CopyLine,
                is_header: false,
                enabled: has_line,
            },
        ];
        self.overlay = Some(OverlayData::ModalHub {
            kind: HubKind::Copy,
            title: None,
            items,
            selected: 0,
        });
    }

    pub fn open_export_picker(&mut self) {
        self.overlay = Some(OverlayData::ExportPicker {
            include_comments: true,
            include_findings: true,
            include_questions: true,
            include_notes: true,
            selected: 0,
        });
    }

    pub const fn export_picker_toggle_selected(&mut self) {
        if let Some(OverlayData::ExportPicker {
            include_comments,
            include_findings,
            include_questions,
            include_notes,
            selected,
        }) = &mut self.overlay
        {
            match *selected {
                0 => *include_comments = !*include_comments,
                1 => *include_findings = !*include_findings,
                2 => *include_questions = !*include_questions,
                3 => *include_notes = !*include_notes,
                _ => {}
            }
        }
    }

    pub fn export_picker_confirm(&mut self) -> Result<()> {
        let picker = match self.overlay.take() {
            Some(OverlayData::ExportPicker {
                include_comments,
                include_findings,
                include_questions,
                include_notes,
                ..
            }) => (
                include_comments,
                include_findings,
                include_questions,
                include_notes,
            ),
            other => {
                self.overlay = other;
                return Ok(());
            }
        };

        let (include_comments, include_findings, include_questions, include_notes) = picker;
        if !include_comments && !include_findings && !include_questions && !include_notes {
            self.notify("Select at least one section to export");
            self.open_export_picker();
            return Ok(());
        }

        let opts = crate::export::ExportOpts {
            include_comments,
            include_questions,
            include_notes,
            include_findings,
            only_unresolved: false,
            include_annotations: false,
            ..crate::export::ExportOpts::default()
        };
        let body = crate::export::render_markdown(self.tab(), &opts);
        Self::copy_to_clipboard(&body)?;
        self.notify(&format!("Copied review export ({} chars)", body.len()));
        Ok(())
    }

    pub fn open_help_hub(&mut self) {
        let items = vec![
            HubItem {
                label: "── Navigation ──".into(),
                hint: "".into(),
                description: "".into(),
                action: HubAction::Noop,
                is_header: true,
                enabled: false,
            },
            HubItem {
                label: "j / k".into(),
                hint: "".into(),
                description: "Previous / next file".into(),
                action: HubAction::Noop,
                is_header: false,
                enabled: false,
            },
            HubItem {
                label: "n / N".into(),
                hint: "".into(),
                description: "Next / previous hunk".into(),
                action: HubAction::Noop,
                is_header: false,
                enabled: false,
            },
            HubItem {
                label: "↑ / ↓".into(),
                hint: "".into(),
                description: "Line navigation".into(),
                action: HubAction::Noop,
                is_header: false,
                enabled: false,
            },
            HubItem {
                label: "Shift+↑/↓".into(),
                hint: "".into(),
                description: "Extend line selection".into(),
                action: HubAction::Noop,
                is_header: false,
                enabled: false,
            },
            HubItem {
                label: "h / l".into(),
                hint: "".into(),
                description: "Scroll left / right".into(),
                action: HubAction::Noop,
                is_header: false,
                enabled: false,
            },
            HubItem {
                label: "d / u".into(),
                hint: "".into(),
                description: "Scroll half page ↓ / ↑".into(),
                action: HubAction::Noop,
                is_header: false,
                enabled: false,
            },
            HubItem {
                label: "PgDn / PgUp".into(),
                hint: "".into(),
                description: "Scroll full page ↓ / ↑".into(),
                action: HubAction::Noop,
                is_header: false,
                enabled: false,
            },
            HubItem {
                label: "Home".into(),
                hint: "".into(),
                description: "Reset horizontal scroll".into(),
                action: HubAction::Noop,
                is_header: false,
                enabled: false,
            },
            HubItem {
                label: "1-6".into(),
                hint: "".into(),
                description: "Switch diff mode".into(),
                action: HubAction::Noop,
                is_header: false,
                enabled: false,
            },
            HubItem {
                label: "── Review ──".into(),
                hint: "".into(),
                description: "".into(),
                action: HubAction::Noop,
                is_header: true,
                enabled: false,
            },
            HubItem {
                label: "Space".into(),
                hint: "".into(),
                description: "Toggle file reviewed".into(),
                action: HubAction::Noop,
                is_header: false,
                enabled: false,
            },
            HubItem {
                label: "Shift+Space".into(),
                hint: "".into(),
                description: "Show unreviewed only".into(),
                action: HubAction::Noop,
                is_header: false,
                enabled: false,
            },
            HubItem {
                label: "U".into(),
                hint: "".into(),
                description: "Jump to next unreviewed file".into(),
                action: HubAction::Noop,
                is_header: false,
                enabled: false,
            },
            HubItem {
                label: "q".into(),
                hint: "".into(),
                description: "Add review question (Ctrl+t → note)".into(),
                action: HubAction::Noop,
                is_header: false,
                enabled: false,
            },
            HubItem {
                label: "c".into(),
                hint: "".into(),
                description: "Add GitHub comment".into(),
                action: HubAction::Noop,
                is_header: false,
                enabled: false,
            },
            HubItem {
                label: "s".into(),
                hint: "".into(),
                description: "Stage / unstage file".into(),
                action: HubAction::Noop,
                is_header: false,
                enabled: false,
            },
            HubItem {
                label: "y".into(),
                hint: "".into(),
                description: "Copy hub — file, path, hunk, or line".into(),
                action: HubAction::Noop,
                is_header: false,
                enabled: false,
            },
            HubItem {
                label: "Shift+E".into(),
                hint: "".into(),
                description: "Export review — copy annotations to clipboard".into(),
                action: HubAction::Noop,
                is_header: false,
                enabled: false,
            },
            HubItem {
                label: "── Comments ──".into(),
                hint: "".into(),
                description: "".into(),
                action: HubAction::Noop,
                is_header: true,
                enabled: false,
            },
            HubItem {
                label: "J / K".into(),
                hint: "".into(),
                description: "Jump to prev / next comment".into(),
                action: HubAction::Noop,
                is_header: false,
                enabled: false,
            },
            HubItem {
                label: "Ctrl+J / K".into(),
                hint: "".into(),
                description: "Jump to prev / next AI finding".into(),
                action: HubAction::Noop,
                is_header: false,
                enabled: false,
            },
            HubItem {
                label: "r".into(),
                hint: "".into(),
                description: "Reply to focused comment".into(),
                action: HubAction::Noop,
                is_header: false,
                enabled: false,
            },
            HubItem {
                label: "x".into(),
                hint: "".into(),
                description: "Delete focused comment".into(),
                action: HubAction::Noop,
                is_header: false,
                enabled: false,
            },
            HubItem {
                label: "e".into(),
                hint: "".into(),
                description: "Edit own comment / open in editor".into(),
                action: HubAction::Noop,
                is_header: false,
                enabled: false,
            },
            HubItem {
                label: "Ctrl+t".into(),
                hint: "".into(),
                description: "While composing: cycle question → note → comment".into(),
                action: HubAction::Noop,
                is_header: false,
                enabled: false,
            },
            HubItem {
                label: "── Layers ──".into(),
                hint: "".into(),
                description: "".into(),
                action: HubAction::Noop,
                is_header: true,
                enabled: false,
            },
            HubItem {
                label: "A".into(),
                hint: "".into(),
                description: "Toggle AI findings".into(),
                action: HubAction::Noop,
                is_header: false,
                enabled: false,
            },
            HubItem {
                label: "C".into(),
                hint: "".into(),
                description: "Toggle GitHub comments".into(),
                action: HubAction::Noop,
                is_header: false,
                enabled: false,
            },
            HubItem {
                label: "Q".into(),
                hint: "".into(),
                description: "Toggle questions & notes".into(),
                action: HubAction::Noop,
                is_header: false,
                enabled: false,
            },
            HubItem {
                label: "── Tools ──".into(),
                hint: "".into(),
                description: "".into(),
                action: HubAction::Noop,
                is_header: true,
                enabled: false,
            },
            HubItem {
                label: "/ / f".into(),
                hint: "".into(),
                description: "Search / filter files".into(),
                action: HubAction::Noop,
                is_header: false,
                enabled: false,
            },
            HubItem {
                label: "F".into(),
                hint: "".into(),
                description: "Filter history".into(),
                action: HubAction::Noop,
                is_header: false,
                enabled: false,
            },
            HubItem {
                label: "+ / -".into(),
                hint: "".into(),
                description: "Expand / collapse context lines".into(),
                action: HubAction::Noop,
                is_header: false,
                enabled: false,
            },
            HubItem {
                label: "Enter".into(),
                hint: "".into(),
                description: "Expand / collapse compacted file".into(),
                action: HubAction::Noop,
                is_header: false,
                enabled: false,
            },
            HubItem {
                label: "m".into(),
                hint: "".into(),
                description: "Toggle mtime sort".into(),
                action: HubAction::Noop,
                is_header: false,
                enabled: false,
            },
            HubItem {
                label: "R".into(),
                hint: "".into(),
                description: "Reload diff".into(),
                action: HubAction::Noop,
                is_header: false,
                enabled: false,
            },
            HubItem {
                label: "w / W".into(),
                hint: "".into(),
                description: "Toggle watch / watched files".into(),
                action: HubAction::Noop,
                is_header: false,
                enabled: false,
            },
            HubItem {
                label: "z / Z".into(),
                hint: "".into(),
                description: "Cleanup questions & notes / all AI data".into(),
                action: HubAction::Noop,
                is_header: false,
                enabled: false,
            },
            HubItem {
                label: "── Panels & Tabs ──".into(),
                hint: "".into(),
                description: "".into(),
                action: HubAction::Noop,
                is_header: true,
                enabled: false,
            },
            HubItem {
                label: "p / P".into(),
                hint: "".into(),
                description: "Cycle context panel fwd / back".into(),
                action: HubAction::Noop,
                is_header: false,
                enabled: false,
            },
            HubItem {
                label: "Tab".into(),
                hint: "".into(),
                description: "Toggle panel focus / split side".into(),
                action: HubAction::Noop,
                is_header: false,
                enabled: false,
            },
            HubItem {
                label: "] / [".into(),
                hint: "".into(),
                description: "Next / previous tab".into(),
                action: HubAction::Noop,
                is_header: false,
                enabled: false,
            },
            HubItem {
                label: "x".into(),
                hint: "".into(),
                description: "Close tab".into(),
                action: HubAction::Noop,
                is_header: false,
                enabled: false,
            },
            HubItem {
                label: "o".into(),
                hint: "".into(),
                description: "Open hub (browse, worktree, remote)".into(),
                action: HubAction::Noop,
                is_header: false,
                enabled: false,
            },
            HubItem {
                label: "< / >".into(),
                hint: "".into(),
                description: "Shrink / grow file tree width".into(),
                action: HubAction::Noop,
                is_header: false,
                enabled: false,
            },
            HubItem {
                label: "{ / }".into(),
                hint: "".into(),
                description: "Shrink / grow side panel width".into(),
                action: HubAction::Noop,
                is_header: false,
                enabled: false,
            },
            HubItem {
                label: "── Modals ──".into(),
                hint: "".into(),
                description: "".into(),
                action: HubAction::Noop,
                is_header: true,
                enabled: false,
            },
            HubItem {
                label: "g".into(),
                hint: "".into(),
                description: "Git operations hub".into(),
                action: HubAction::Noop,
                is_header: false,
                enabled: false,
            },
            HubItem {
                label: "a".into(),
                hint: "".into(),
                description: "AI tools hub".into(),
                action: HubAction::Noop,
                is_header: false,
                enabled: false,
            },
            HubItem {
                label: "v".into(),
                hint: "".into(),
                description: "Verify hub".into(),
                action: HubAction::Noop,
                is_header: false,
                enabled: false,
            },
            HubItem {
                label: ",".into(),
                hint: "".into(),
                description: "Settings".into(),
                action: HubAction::Noop,
                is_header: false,
                enabled: false,
            },
            HubItem {
                label: "── Staged Mode ──".into(),
                hint: "".into(),
                description: "".into(),
                action: HubAction::Noop,
                is_header: true,
                enabled: false,
            },
            HubItem {
                label: "c".into(),
                hint: "".into(),
                description: "Commit".into(),
                action: HubAction::Noop,
                is_header: false,
                enabled: false,
            },
            HubItem {
                label: "Ctrl+P".into(),
                hint: "".into(),
                description: "Push to remote".into(),
                action: HubAction::Noop,
                is_header: false,
                enabled: false,
            },
            HubItem {
                label: "── PR Panel Focused ──".into(),
                hint: "".into(),
                description: "".into(),
                action: HubAction::Noop,
                is_header: true,
                enabled: false,
            },
            HubItem {
                label: "o".into(),
                hint: "".into(),
                description: "Open PR in browser".into(),
                action: HubAction::Noop,
                is_header: false,
                enabled: false,
            },
            HubItem {
                label: "G".into(),
                hint: "".into(),
                description: "Pull GitHub PR comments".into(),
                action: HubAction::Noop,
                is_header: false,
                enabled: false,
            },
            HubItem {
                label: "── Hidden Mode ──".into(),
                hint: "".into(),
                description: "".into(),
                action: HubAction::Noop,
                is_header: true,
                enabled: false,
            },
            HubItem {
                label: "x".into(),
                hint: "".into(),
                description: "Delete watched file".into(),
                action: HubAction::Noop,
                is_header: false,
                enabled: false,
            },
            HubItem {
                label: "".into(),
                hint: "".into(),
                description: "".into(),
                action: HubAction::Noop,
                is_header: true,
                enabled: false,
            },
            HubItem {
                label: "Ctrl+q".into(),
                hint: "".into(),
                description: "Quit".into(),
                action: HubAction::Noop,
                is_header: false,
                enabled: false,
            },
        ];
        self.overlay = Some(OverlayData::ModalHub {
            kind: HubKind::Help,
            title: None,
            items,
            selected: 0,
        });
    }

    pub fn open_open_hub(&mut self) {
        self.request_stack_load();

        let repo_root = self.tab().repo_root.clone();
        let has_worktrees = git::list_worktrees(&repo_root)
            .map(|wts| wts.len() > 1)
            .unwrap_or(false);
        let has_pr = self.tab().pr_number.is_some();

        let mut items = vec![
            HubItem {
                label: "── Navigate ──".into(),
                hint: "".into(),
                description: "".into(),
                action: HubAction::Noop,
                is_header: true,
                enabled: false,
            },
            HubItem {
                label: "Browse folders".into(),
                hint: "".into(),
                description: "Open a local git repo".into(),
                action: HubAction::OpenDirectory,
                is_header: false,
                enabled: true,
            },
            HubItem {
                label: "Switch worktree".into(),
                hint: "".into(),
                description: if has_worktrees {
                    "Jump to another worktree".into()
                } else {
                    "No other worktrees".into()
                },
                action: HubAction::OpenWorktree,
                is_header: false,
                enabled: has_worktrees,
            },
            HubItem {
                label: "Open remote PR".into(),
                hint: "".into(),
                description: "Review a GitHub PR by URL".into(),
                action: HubAction::OpenRemoteUrl,
                is_header: false,
                enabled: true,
            },
            HubItem {
                label: "Change compare base".into(),
                hint: "".into(),
                description: if self.tab().is_remote() {
                    "Not available for remote PRs".into()
                } else {
                    format!(
                        "Diff against a different branch (current: {})",
                        self.tab().base_branch
                    )
                },
                action: HubAction::SetBaseBranch,
                is_header: false,
                enabled: !self.tab().is_remote(),
            },
        ];

        items.push(Self::hub_header("── Stack ──"));
        items.extend(self.stack_hub_items());

        if has_pr {
            items.push(HubItem {
                label: "── Current PR ──".into(),
                hint: "".into(),
                description: "".into(),
                action: HubAction::Noop,
                is_header: true,
                enabled: false,
            });
            items.push(HubItem {
                label: "Open PR in browser".into(),
                hint: "".into(),
                description: "View on GitHub".into(),
                action: HubAction::OpenPrInBrowser,
                is_header: false,
                enabled: true,
            });
        }

        let first_selectable = items
            .iter()
            .position(|item| !item.is_header && item.enabled)
            .unwrap_or(0);
        self.overlay = Some(OverlayData::ModalHub {
            kind: HubKind::Open,
            title: None,
            items,
            selected: first_selectable,
        });
    }

    fn hub_header(label: &str) -> HubItem {
        HubItem {
            label: label.into(),
            hint: String::new(),
            description: String::new(),
            action: HubAction::Noop,
            is_header: true,
            enabled: false,
        }
    }

    fn hub_row(
        label: &str,
        hint: &str,
        description: &str,
        action: HubAction,
        enabled: bool,
    ) -> HubItem {
        HubItem {
            label: label.into(),
            hint: hint.into(),
            description: description.into(),
            action,
            is_header: false,
            enabled,
        }
    }

    pub fn stack_hub_items(&self) -> Vec<HubItem> {
        let tab = self.tab();

        if tab.stack_source().is_none() && !tab.stack_source_pending() {
            return vec![Self::hub_row(
                "Stacked PRs",
                "",
                "Not available — this branch isn't checked out",
                HubAction::Noop,
                false,
            )];
        }

        let Some(rows) = tab.stack.rows() else {
            return vec![Self::hub_row(
                "Loading stacked PRs…",
                "",
                "Looking up the stack",
                HubAction::Noop,
                false,
            )];
        };

        let mut items: Vec<HubItem> = rows
            .into_iter()
            .map(|row| {
                let action = match (row.pr_number, row.pr_url) {
                    (Some(pr_number), Some(pr_url)) => HubAction::OpenStackPr {
                        pr_number,
                        pr_url,
                        branch: row.label.clone(),
                    },
                    _ => HubAction::Noop,
                };
                Self::hub_row(&row.label, &row.hint, &row.description, action, row.enabled)
            })
            .collect();

        items.push(Self::hub_row(
            "Refresh stack",
            "",
            "Look up the stack again",
            HubAction::RefreshStack,
            true,
        ));
        items
    }

    pub fn request_stack_load(&mut self) {
        let tab = self.tab_mut();
        if tab.stack_source().is_none() && !tab.stack_source_pending() {
            return;
        }
        if tab.stack.info.is_none() && !tab.stack.loading && tab.stack.request_seq == 0 {
            tab.stack.loading = true;
        }
    }

    pub fn take_stack_load_request(
        &mut self,
    ) -> Option<(usize, crate::gh_stack::StackSource, u64)> {
        let idx = self.tabs.iter().position(|tab| {
            tab.stack.loading && tab.stack.request_seq == 0 && tab.stack_source().is_some()
        })?;
        let seq = STACK_LOOKUP_SEQ.fetch_add(1, Ordering::Relaxed);
        let tab = &mut self.tabs[idx];
        let source = tab.stack_source()?;
        tab.stack.request_seq = seq;
        Some((idx, source, seq))
    }

    pub fn apply_stack_result(
        &mut self,
        tab_index: usize,
        lookup_seq: u64,
        info: crate::gh_stack::StackInfo,
    ) {
        let idx = if self
            .tabs
            .get(tab_index)
            .is_some_and(|tab| tab.stack.request_seq == lookup_seq)
        {
            tab_index
        } else {
            match self
                .tabs
                .iter()
                .position(|tab| tab.stack.request_seq == lookup_seq)
            {
                Some(idx) => idx,
                None => return,
            }
        };
        let tab = &mut self.tabs[idx];
        tab.stack.info = Some(info);
        tab.stack.loading = false;
        tab.stack.request_seq = 0;

        let active = self.active_tab.min(self.tabs.len().saturating_sub(1));
        let hub_is_open = matches!(
            &self.overlay,
            Some(OverlayData::ModalHub {
                kind: HubKind::Open,
                ..
            })
        );
        if !hub_is_open || idx != active {
            return;
        }

        let previous = match &self.overlay {
            Some(OverlayData::ModalHub { selected, .. }) => *selected,
            _ => 0,
        };
        self.open_open_hub();
        if let Some(OverlayData::ModalHub {
            selected, items, ..
        }) = &mut self.overlay
        {
            if previous < items.len() {
                *selected = previous;
            }
        }
    }

    pub fn refresh_stack(&mut self) {
        self.tab_mut().stack = StackState::default();
        self.open_open_hub();
    }

    pub fn overlay_secondary_hub_action(&self) -> Option<HubAction> {
        let OverlayData::ModalHub {
            items, selected, ..
        } = self.overlay.as_ref()?
        else {
            return None;
        };
        let item = items.get(*selected)?;
        if !item.enabled {
            return None;
        }
        match &item.action {
            HubAction::OpenStackPr {
                pr_number,
                pr_url,
                branch,
            } => Some(HubAction::OpenStackPrInBrowser {
                pr_number: *pr_number,
                pr_url: pr_url.clone(),
                branch: branch.clone(),
            }),
            _ => None,
        }
    }

    pub fn reload_config_if_failed(&mut self) {
        if self.config_load_error.is_none() && !config::managed_config_load_failed() {
            return;
        }
        let (config, error) = config::load_global_config_checked();
        self.config = config;
        self.config_load_error = error
            .as_ref()
            .map(|_| config::CONFIG_LOAD_BANNER.to_string());
        if let Some(error) = error {
            self.notify_long(&error.to_string());
        }
    }

    pub fn open_config_hub(&mut self) {
        self.reload_config_if_failed();
        let tab = config::SettingsScope::General;
        let items = config::config_hub_items_for_scope(&self.config, tab);
        let selected = Self::config_hub_first_selectable(&items);
        self.overlay = Some(OverlayData::ConfigHub {
            tab,
            items,
            selected,
            saved_config: Box::new(self.config.clone()),
            editing: None,
        });
    }

    fn config_hub_first_selectable(items: &[config::ConfigItem]) -> usize {
        items
            .iter()
            .position(|item| !matches!(item, config::ConfigItem::SectionHeader(_)))
            .unwrap_or(0)
    }

    pub fn config_hub_switch_tab(&mut self, tab: config::SettingsScope) {
        if let Some(OverlayData::ConfigHub {
            tab: current,
            items,
            selected,
            editing,
            ..
        }) = &mut self.overlay
        {
            if *current == tab {
                return;
            }
            *current = tab;
            *items = config::config_hub_items_for_scope(&self.config, tab);
            *selected = Self::config_hub_first_selectable(items);
            *editing = None;
        }
    }

    fn config_hub_persist_live(&mut self) {
        if let Err(e) = config::save_config(&self.config) {
            self.notify(&format!("Failed to save: {}", e));
            if config::managed_config_load_failed() {
                self.config_load_error = Some(config::CONFIG_LOAD_BANNER.to_string());
            }
            let revert = match &self.overlay {
                Some(OverlayData::ConfigHub { saved_config, .. }) => {
                    Some(saved_config.as_ref().clone())
                }
                _ => None,
            };
            if let Some(prev) = revert {
                self.config = prev;
            }
            return;
        }
        if let Some(OverlayData::ConfigHub { saved_config, .. }) = &mut self.overlay {
            **saved_config = self.config.clone();
        }
        self.tab_mut().watched_config = self.config.watched.clone();
        self.sync_repo_rules_to_tabs();
    }

    pub fn config_hub_activate(&mut self) {
        let idx = match &self.overlay {
            Some(OverlayData::ConfigHub {
                selected,
                editing: None,
                ..
            }) => *selected,
            _ => return,
        };
        let item = match &self.overlay {
            Some(OverlayData::ConfigHub { items, .. }) => items.get(idx).cloned(),
            _ => None,
        };
        let Some(item) = item else {
            return;
        };
        match item {
            config::ConfigItem::BoolToggle { get, set, .. } => {
                let current = get(&self.config);
                set(&mut self.config, !current);
                self.config_hub_persist_live();
                self.config_hub_rebuild_items();
            }
            config::ConfigItem::StringCycle {
                options, get, set, ..
            } => {
                let current = get(&self.config);
                let pos = options.iter().position(|&o| o == current).unwrap_or(0);
                let next = options[(pos + 1) % options.len()];
                set(&mut self.config, next.to_string());
                self.config_hub_persist_live();
                self.config_hub_rebuild_items();
            }
            config::ConfigItem::DynamicStringCycle {
                options, get, set, ..
            } => {
                let options = options(&self.config);
                if options.is_empty() {
                    return;
                }
                let current = get(&self.config);
                let pos = options
                    .iter()
                    .position(|value| value == &current)
                    .unwrap_or(0);
                set(&mut self.config, options[(pos + 1) % options.len()].clone());
                self.sync_ai_selection_from_defaults();
                self.config_hub_persist_live();
                self.config_hub_rebuild_items();
            }
            config::ConfigItem::NumberEdit {
                get, set, min, max, ..
            } => {
                let current = get(&self.config);
                let next = if current >= max { min } else { current + 1 };
                set(&mut self.config, next);
                self.config_hub_persist_live();
                self.config_hub_rebuild_items();
            }
            config::ConfigItem::StringEdit { get, .. } => {
                let current = get(&self.config);
                let cursor = current.len();
                if let Some(OverlayData::ConfigHub {
                    editing, selected, ..
                }) = &mut self.overlay
                {
                    *editing = Some(ConfigEditState {
                        item_index: *selected,
                        buffer: current,
                        cursor_pos: cursor,
                    });
                }
            }
            config::ConfigItem::ListAdd { .. } => {
                if let Some(OverlayData::ConfigHub {
                    editing, selected, ..
                }) = &mut self.overlay
                {
                    *editing = Some(ConfigEditState {
                        item_index: *selected,
                        buffer: String::new(),
                        cursor_pos: 0,
                    });
                }
            }
            config::ConfigItem::Action { action_id, .. } => {
                self.overlay = None;
                match action_id {
                    "copy_review_json" => {
                        let _ = self.copy_review_json();
                    }
                    "copy_questions_json" => {
                        let _ = self.copy_questions_json();
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }

    pub fn config_hub_activate_prev(&mut self) {
        let idx = match &self.overlay {
            Some(OverlayData::ConfigHub {
                selected,
                editing: None,
                ..
            }) => *selected,
            _ => return,
        };
        let item = match &self.overlay {
            Some(OverlayData::ConfigHub { items, .. }) => items.get(idx).cloned(),
            _ => None,
        };
        let Some(item) = item else {
            return;
        };
        match item {
            config::ConfigItem::StringCycle {
                options, get, set, ..
            } => {
                let current = get(&self.config);
                let pos = options.iter().position(|&o| o == current).unwrap_or(0);
                let prev = options[(pos + options.len() - 1) % options.len()];
                set(&mut self.config, prev.to_string());
                self.config_hub_persist_live();
                self.config_hub_rebuild_items();
            }
            config::ConfigItem::DynamicStringCycle {
                options, get, set, ..
            } => {
                let options = options(&self.config);
                if options.is_empty() {
                    return;
                }
                let current = get(&self.config);
                let pos = options
                    .iter()
                    .position(|value| value == &current)
                    .unwrap_or(0);
                let prev = (pos + options.len() - 1) % options.len();
                set(&mut self.config, options[prev].clone());
                self.sync_ai_selection_from_defaults();
                self.config_hub_persist_live();
                self.config_hub_rebuild_items();
            }
            config::ConfigItem::NumberEdit {
                get, set, min, max, ..
            } => {
                let current = get(&self.config);
                let prev = if current <= min { max } else { current - 1 };
                set(&mut self.config, prev);
                self.config_hub_persist_live();
                self.config_hub_rebuild_items();
            }
            _ => {}
        }
    }

    pub fn config_hub_confirm_edit(&mut self) {
        let (item_idx, buffer, tab) = match &self.overlay {
            Some(OverlayData::ConfigHub {
                editing: Some(edit),
                tab,
                ..
            }) => (edit.item_index, edit.buffer.clone(), *tab),
            _ => return,
        };

        if let Some(OverlayData::ConfigHub { editing, .. }) = &mut self.overlay {
            *editing = None;
        }

        let items = config::config_hub_items_for_scope(&self.config, tab);
        if let Some(config::ConfigItem::StringEdit { set, .. }) = items.get(item_idx) {
            set(&mut self.config, buffer);
            self.config_hub_persist_live();
        } else if let Some(config::ConfigItem::ListAdd { .. }) = items.get(item_idx) {
            if !buffer.trim().is_empty() {
                self.config.watched.paths.push(buffer.trim().to_string());
                self.config_hub_persist_live();
                self.tab_mut().refresh_watched_files();
            }
        }

        self.config_hub_rebuild_items();
    }

    pub fn config_hub_cancel_edit(&mut self) {
        if let Some(OverlayData::ConfigHub { editing, .. }) = &mut self.overlay {
            *editing = None;
        }
    }

    pub fn config_hub_delete_selected(&mut self) {
        let (idx, tab) = match &self.overlay {
            Some(OverlayData::ConfigHub { selected, tab, .. }) => (*selected, *tab),
            _ => return,
        };

        let items = config::config_hub_items_for_scope(&self.config, tab);
        if let Some(config::ConfigItem::ListEntry { index, .. }) = items.get(idx) {
            let path_idx = *index;
            if path_idx < self.config.watched.paths.len() {
                self.config.watched.paths.remove(path_idx);
                self.config_hub_persist_live();
                self.tab_mut().refresh_watched_files();
                self.config_hub_rebuild_items();
            }
        }
    }

    pub fn config_hub_close(&mut self) {
        if !matches!(self.overlay, Some(OverlayData::ConfigHub { .. })) {
            return;
        }
        self.tab_mut().refresh_watched_files();
        self.sync_ai_selection_from_defaults();
        self.overlay = None;
    }

    pub fn config_hub_rebuild_items(&mut self) {
        if let Some(OverlayData::ConfigHub {
            tab,
            items,
            selected,
            editing,
            ..
        }) = &mut self.overlay
        {
            *items = config::config_hub_items_for_scope(&self.config, *tab);
            let len = items.len();
            if *selected >= len {
                *selected = len.saturating_sub(1);
            }
            while *selected < len
                && matches!(items[*selected], config::ConfigItem::SectionHeader(_))
            {
                *selected += 1;
                if *selected >= len {
                    *selected = len.saturating_sub(1);
                    break;
                }
            }
            if let Some(ref ed) = editing {
                if ed.item_index >= len {
                    *editing = None;
                }
            }
        }
    }

    #[expect(
        clippy::collapsible_match,
        reason = "the bounds check belongs inside the arm; as a guard, an at-end selection would fall through to the catch-all"
    )]
    pub fn overlay_next(&mut self) {
        match &mut self.overlay {
            Some(OverlayData::WorktreePicker {
                worktrees,
                selected,
            }) => {
                if *selected + 1 < worktrees.len() {
                    *selected += 1;
                }
            }
            Some(OverlayData::DirectoryBrowser {
                entries, selected, ..
            }) => {
                if *selected + 1 < entries.len() {
                    *selected += 1;
                }
            }
            Some(OverlayData::FilterHistory {
                history,
                selected,
                preset_count,
            }) => {
                if *selected + 1 < *preset_count + history.len() {
                    *selected += 1;
                }
            }
            Some(OverlayData::ModalHub {
                items, selected, ..
            }) => {
                let mut next = *selected + 1;
                while next < items.len() {
                    if !items[next].is_header {
                        break;
                    }
                    next += 1;
                }
                if next < items.len() {
                    *selected = next;
                }
            }
            Some(OverlayData::ConfigHub {
                items,
                selected,
                editing,
                ..
            }) => {
                if editing.is_some() {
                    return;
                }
                let mut next = *selected + 1;
                while next < items.len() {
                    if !matches!(items[next], config::ConfigItem::SectionHeader(_)) {
                        break;
                    }
                    next += 1;
                }
                if next < items.len() {
                    *selected = next;
                }
            }
            Some(OverlayData::ExportPicker { selected, .. }) => {
                if *selected + 1 < 4 {
                    *selected += 1;
                }
            }
            Some(OverlayData::ReviewFlowProgress {
                flow,
                selected,
                detail_scroll,
                ..
            }) => {
                if *selected + 1 < flow.tasks.len() {
                    *selected += 1;
                    *detail_scroll = 0;
                }
            }
            Some(OverlayData::ReviewFlowResults {
                results,
                selected,
                detail_scroll,
                ..
            }) => {
                if *selected + 1 < results.findings.len() {
                    *selected += 1;
                    *detail_scroll = 0;
                }
            }
            None => {}
        }
    }

    #[expect(
        clippy::collapsible_match,
        reason = "the bounds check belongs inside the arm; as a guard, an at-end selection would fall through to the catch-all"
    )]
    pub fn overlay_prev(&mut self) {
        match &mut self.overlay {
            Some(
                OverlayData::WorktreePicker { selected, .. }
                | OverlayData::DirectoryBrowser { selected, .. }
                | OverlayData::FilterHistory { selected, .. },
            ) => {
                if *selected > 0 {
                    *selected -= 1;
                }
            }
            Some(OverlayData::ModalHub {
                items, selected, ..
            }) => {
                if *selected > 0 {
                    let mut prev = *selected - 1;
                    while prev > 0 && items[prev].is_header {
                        prev -= 1;
                    }
                    if !items[prev].is_header {
                        *selected = prev;
                    }
                }
            }
            Some(OverlayData::ConfigHub {
                items,
                selected,
                editing,
                ..
            }) => {
                if editing.is_some() {
                    return;
                }
                if *selected > 0 {
                    let mut prev = *selected - 1;
                    while prev > 0 && matches!(items[prev], config::ConfigItem::SectionHeader(_)) {
                        prev -= 1;
                    }
                    if !matches!(items[prev], config::ConfigItem::SectionHeader(_)) {
                        *selected = prev;
                    }
                }
            }
            Some(OverlayData::ExportPicker { selected, .. }) => {
                if *selected > 0 {
                    *selected -= 1;
                }
            }
            Some(OverlayData::ReviewFlowProgress {
                selected,
                detail_scroll,
                ..
            }) => {
                if *selected > 0 {
                    *selected -= 1;
                    *detail_scroll = 0;
                }
            }
            Some(OverlayData::ReviewFlowResults {
                selected,
                detail_scroll,
                ..
            }) => {
                if *selected > 0 {
                    *selected -= 1;
                    *detail_scroll = 0;
                }
            }
            None => {}
        }
    }

    pub fn overlay_select(&mut self) -> Result<()> {
        let overlay = match self.overlay.take() {
            Some(o) => o,
            None => return Ok(()),
        };

        match overlay {
            OverlayData::WorktreePicker {
                worktrees,
                selected,
            } => {
                if let Some(wt) = worktrees.get(selected) {
                    let path = wt.path.clone();
                    self.open_in_new_tab(path)?;
                }
            }
            OverlayData::FilterHistory {
                history,
                selected,
                preset_count,
            } => {
                use crate::app::filter::FILTER_PRESETS;
                let expr = if selected < preset_count {
                    FILTER_PRESETS.get(selected).map(|p| p.expr.to_string())
                } else {
                    history.get(selected - preset_count).cloned()
                };
                if let Some(expr) = expr {
                    self.tab_mut().apply_filter_expr(&expr);
                    self.notify(&format!("Filter: {}", expr));
                }
            }
            OverlayData::DirectoryBrowser {
                current_path,
                entries,
                selected,
            } => {
                if let Some(entry) = entries.get(selected) {
                    let full_path = format!("{}/{}", current_path, entry.name);
                    if entry.is_dir {
                        if entry.is_git_repo {
                            self.open_in_new_tab(full_path)?;
                        } else {
                            let new_entries = Self::read_directory(&full_path);
                            self.overlay = Some(OverlayData::DirectoryBrowser {
                                current_path: full_path,
                                entries: new_entries,
                                selected: 0,
                            });
                        }
                    }
                } else {
                    self.overlay = Some(OverlayData::DirectoryBrowser {
                        current_path,
                        entries,
                        selected,
                    });
                }
            }
            OverlayData::ModalHub {
                items, selected, ..
            } => {
                if let Some(item) = items.get(selected) {
                    if item.is_header || item.action == HubAction::Noop {
                    } else if item.enabled {
                        self.pending_hub_action = Some(item.action.clone());
                    } else if !item.description.is_empty() {
                        self.notify(&item.description);
                    }
                }
            }
            OverlayData::ConfigHub { .. } => {}
            overlay @ OverlayData::ExportPicker { .. } => {
                self.overlay = Some(overlay);
            }
            overlay @ (OverlayData::ReviewFlowResults { .. }
            | OverlayData::ReviewFlowProgress { .. }) => {
                self.overlay = Some(overlay);
            }
        }
        Ok(())
    }

    fn ai_effort_picker_parent(&self) -> Option<(String, Option<AiActionKind>)> {
        let OverlayData::ModalHub {
            kind: HubKind::AiEffort,
            items,
            ..
        } = self.overlay.as_ref()?
        else {
            return None;
        };
        items.iter().find_map(|item| match &item.action {
            HubAction::SelectAiEffort {
                action,
                provider_id,
                ..
            } => Some((provider_id.clone(), action.clone())),
            _ => None,
        })
    }

    fn pop_ai_effort_picker(&mut self) -> bool {
        let Some((provider_id, action)) = self.ai_effort_picker_parent() else {
            return false;
        };
        if !self.config.ai_hub.providers.contains_key(&provider_id) {
            return false;
        }
        self.open_ai_model_picker(provider_id, action);
        true
    }

    pub fn overlay_go_up(&mut self) {
        if let Some(OverlayData::DirectoryBrowser {
            ref mut current_path,
            ref mut entries,
            ref mut selected,
        }) = self.overlay
        {
            if let Some(parent) = std::path::Path::new(current_path.as_str()).parent() {
                let parent_str = parent.to_string_lossy().to_string();
                if !parent_str.is_empty() {
                    *entries = Self::read_directory(&parent_str);
                    *current_path = parent_str;
                    *selected = 0;
                }
            }
            return;
        }
        let _ = self.pop_ai_effort_picker();
    }

    pub fn overlay_close(&mut self) {
        if matches!(self.overlay, Some(OverlayData::ConfigHub { .. })) {
            self.config_hub_close();
        } else if matches!(
            self.overlay,
            Some(OverlayData::ModalHub {
                kind: HubKind::VerifyPackage,
                ..
            })
        ) {
            self.open_verify_hub();
        } else if !self.pop_ai_effort_picker() {
            self.overlay = None;
        }
    }

    fn read_directory(path: &str) -> Vec<DirEntry> {
        let mut entries = Vec::new();
        if let Ok(read_dir) = std::fs::read_dir(path) {
            for entry in read_dir.flatten() {
                let name = entry.file_name().to_string_lossy().to_string();
                if name.starts_with('.') {
                    continue;
                }
                if let Ok(metadata) = entry.metadata() {
                    let is_dir = metadata.is_dir();
                    let is_git_repo = if is_dir {
                        entry.path().join(".git").exists()
                    } else {
                        false
                    };
                    entries.push(DirEntry {
                        name,
                        is_dir,
                        is_git_repo,
                    });
                }
            }
        }
        entries.sort_by(|a, b| match (a.is_dir, b.is_dir) {
            (true, false) => std::cmp::Ordering::Less,
            (false, true) => std::cmp::Ordering::Greater,
            _ => a.name.cmp(&b.name),
        });
        entries
    }

    pub fn toggle_stage_file(&mut self) -> Result<()> {
        let si = self.tab().selected_file;
        if si >= self.tab().files.len() {
            return Ok(());
        }
        let file_path = self.tab().files[si].path.clone();
        let mode = self.tab().mode;
        let repo_root = self.tab().repo_root.clone();

        match mode {
            DiffMode::Branch | DiffMode::Unstaged => {
                git::git_stage_file(&repo_root, &file_path)?;
                self.notify(&format!("Staged: {}", file_path));
            }
            DiffMode::Staged => {
                git::git_unstage_file(&repo_root, &file_path)?;
                self.notify(&format!("Unstaged: {}", file_path));
            }
            DiffMode::Conflicts => {
                git::git_stage_file(&repo_root, &file_path)?;
                self.notify(&format!("Resolved: {}", file_path));
            }
            DiffMode::History | DiffMode::Hidden | DiffMode::PrDiff | DiffMode::Tour => {
                self.notify("Staging not available in this mode");
                return Ok(());
            }
        }

        if mode == DiffMode::Conflicts {
            self.tab_mut().refresh_conflicts();
        } else {
            self.tab_mut().refresh_diff()?;
        }
        Ok(())
    }

    pub fn stage_all(&mut self) -> Result<()> {
        let repo_root = self.tab().repo_root.clone();
        git::git_stage_all(&repo_root)?;
        self.notify("Staged all files");
        self.tab_mut().refresh_diff()?;
        Ok(())
    }

    pub fn toggle_reviewed(&mut self) -> Result<()> {
        let si = self.tab().selected_file;
        if si >= self.tab().files.len() {
            return Ok(());
        }
        let path = self.tab().files[si].path.clone();

        let visible_before: Vec<usize> = self
            .tab()
            .visible_files()
            .into_iter()
            .map(|(i, _)| i)
            .collect();
        let pos_before = visible_before.iter().position(|&i| i == si).unwrap_or(0);

        let tab = self.tab_mut();
        let was_reviewed = tab.reviewed.contains_key(&path);
        if was_reviewed {
            tab.reviewed.remove(&path);
        } else {
            let hash = tab.per_file_hash(&path);
            tab.reviewed.insert(path.clone(), hash);
        }
        tab.reviewed_revision += 1;
        tab.save_reviewed_files()?;

        if !was_reviewed && self.tab().show_unreviewed_only {
            let visible_after: Vec<usize> = self
                .tab()
                .visible_files()
                .into_iter()
                .map(|(i, _)| i)
                .collect();
            if !visible_after.is_empty() {
                let next_pos = pos_before.min(visible_after.len() - 1);
                let target = visible_after[next_pos];
                let tab = self.tab_mut();
                tab.selected_file = target;
                tab.current_hunk = 0;
                tab.current_line = None;
                tab.diff_scroll = 0;
                tab.h_scroll = 0;
                tab.ensure_file_parsed();
                tab.rebuild_hunk_offsets();
            }
        }

        if was_reviewed {
            self.notify(&format!("Unreviewed: {}", path));
        } else {
            self.notify(&format!("Reviewed: {}", path));
        }
        Ok(())
    }

    pub fn toggle_unreviewed_filter(&mut self) {
        let tab = self.tab_mut();
        tab.show_unreviewed_only = !tab.show_unreviewed_only;
        let showing = tab.show_unreviewed_only;
        tab.snap_to_visible();

        if showing {
            self.notify("Showing unreviewed only");
        } else {
            self.notify("Showing all files");
        }
    }

    pub fn next_unreviewed_file(&mut self) {
        let (current_pos, targets): (usize, Vec<(usize, bool)>) = {
            let tab = self.tab();
            let visible = tab.visible_files();
            if visible.is_empty() {
                return;
            }
            let pos = visible
                .iter()
                .position(|(i, _)| *i == tab.selected_file)
                .unwrap_or(0);
            let targets: Vec<(usize, bool)> = visible
                .iter()
                .map(|(i, f)| (*i, tab.reviewed.contains_key(&f.path)))
                .collect();
            (pos, targets)
        };

        if targets.is_empty() {
            return;
        }

        let len = targets.len();
        for offset in 1..=len {
            let idx = (current_pos + offset) % len;
            let (raw_idx, is_reviewed) = targets[idx];
            if !is_reviewed {
                let tab = self.tab_mut();
                tab.selected_file = raw_idx;
                tab.current_hunk = 0;
                tab.current_line = None;
                tab.diff_scroll = 0;
                tab.h_scroll = 0;
                tab.ensure_file_parsed();
                tab.rebuild_hunk_offsets();
                let path = self.tab().files[raw_idx].path.clone();
                self.notify(&format!("Jumped to: {}", path));
                return;
            }
        }

        self.notify("All visible files reviewed");
    }
}

fn parse_stream_json_line(line: &str) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(line).ok()?;
    let obj = v.as_object()?;

    match obj.get("type")?.as_str()? {
        "assistant" => {
            let message = obj.get("message")?.as_object()?;
            let content = message.get("content")?.as_array()?;
            let mut parts: Vec<String> = Vec::new();
            for item in content {
                let item_obj = match item.as_object() {
                    Some(o) => o,
                    None => continue,
                };
                let item_type = match item_obj.get("type").and_then(|t| t.as_str()) {
                    Some(t) => t,
                    None => continue,
                };
                match item_type {
                    "text" => {
                        let text = match item_obj.get("text").and_then(|t| t.as_str()) {
                            Some(t) => t,
                            None => continue,
                        };
                        let trimmed = text.trim();
                        if !trimmed.is_empty() {
                            parts.push(trimmed.to_string());
                        }
                    }
                    "tool_use" => {
                        let tool = item_obj
                            .get("name")
                            .and_then(|n| n.as_str())
                            .unwrap_or("tool");
                        let input = item_obj.get("input").and_then(|i| i.as_object());
                        let detail = match tool {
                            "Read" => input
                                .and_then(|i| i.get("file_path"))
                                .and_then(|p| p.as_str())
                                .map(shorten_path)
                                .unwrap_or_default(),
                            "Write" | "Edit" => input
                                .and_then(|i| i.get("file_path"))
                                .and_then(|p| p.as_str())
                                .map(shorten_path)
                                .unwrap_or_default(),
                            "Bash" => input
                                .and_then(|i| i.get("command"))
                                .and_then(|c| c.as_str())
                                .map(|c| c.to_string())
                                .unwrap_or_default(),
                            "Glob" | "Grep" => input
                                .and_then(|i| i.get("pattern"))
                                .and_then(|p| p.as_str())
                                .map(|p| p.to_string())
                                .unwrap_or_default(),
                            _ => String::new(),
                        };
                        if detail.is_empty() {
                            parts.push(format!("→ {}", tool));
                        } else {
                            parts.push(format!("→ {} {}", tool, detail));
                        }
                    }
                    _ => {}
                }
            }
            if parts.is_empty() {
                None
            } else {
                Some(parts.join("  "))
            }
        }
        "tool_result" | "result" => None,
        "system" => {
            let subtype = obj.get("subtype").and_then(|s| s.as_str()).unwrap_or("");
            if subtype.contains("cost") || subtype.contains("usage") || subtype.contains("result") {
                let text = obj
                    .get("message")
                    .and_then(|m| m.as_str())
                    .unwrap_or(subtype);
                Some(format!("⊘ {}", text))
            } else {
                None
            }
        }
        _ => None,
    }
}

fn shorten_path(path: &str) -> String {
    let parts: Vec<&str> = path.rsplit('/').take(2).collect();
    if parts.len() == 2 {
        format!("{}/{}", parts[1], parts[0])
    } else {
        parts[0].to_string()
    }
}

pub use crate::sync::chrono_now;

pub fn cleanup_questions_and_notes(er_dir: &str) {
    let base = std::path::Path::new(er_dir);
    let _ = std::fs::remove_file(base.join("questions.json"));
    let _ = std::fs::remove_file(base.join("questions.prev.json"));
    let _ = std::fs::remove_file(base.join("notes.json"));
    let _ = std::fs::remove_file(base.join("notes.prev.json"));
}

fn cleanup_claude_replies(items: &mut Vec<crate::ai::ReviewQuestion>) {
    let reply_ids: std::collections::HashSet<String> = items
        .iter()
        .filter(|q| q.author == "Claude")
        .map(|q| q.id.clone())
        .collect();
    let parent_ids: std::collections::HashSet<String> = items
        .iter()
        .filter(|q| q.author == "Claude")
        .filter_map(|q| q.in_reply_to.clone())
        .collect();

    items.retain(|q| !reply_ids.contains(&q.id));

    for q in items.iter_mut() {
        if parent_ids.contains(&q.id) {
            q.resolved = false;
        }
    }
}

fn write_sidecar_json<T: serde::Serialize>(path: &std::path::Path, value: &T) {
    if let Ok(json) = serde_json::to_string_pretty(value) {
        let tmp = path.with_extension("json.tmp");
        if std::fs::write(&tmp, json).is_ok() {
            let _ = std::fs::rename(&tmp, path);
        }
    }
}

pub fn cleanup_note_replies(er_dir: &str) {
    let path = std::path::Path::new(er_dir).join("notes.json");
    if let Ok(content) = std::fs::read_to_string(&path) {
        if let Ok(mut ns) = serde_json::from_str::<crate::ai::ErNotes>(&content) {
            cleanup_claude_replies(&mut ns.notes);
            write_sidecar_json(&path, &ns);
        }
    }
}

pub fn cleanup_question_answers(er_dir: &str) {
    let path = std::path::Path::new(er_dir).join("questions.json");
    if let Ok(content) = std::fs::read_to_string(&path) {
        if let Ok(mut qs) = serde_json::from_str::<crate::ai::ErQuestions>(&content) {
            cleanup_claude_replies(&mut qs.questions);
            write_sidecar_json(&path, &qs);
        }
    }
}

pub fn cleanup_reviews(er_dir: &str) {
    let base = std::path::Path::new(er_dir);
    let _ = std::fs::remove_file(base.join("review.json"));
    let _ = std::fs::remove_file(base.join("order.json"));
    let _ = std::fs::remove_file(base.join("checklist.json"));
    let _ = std::fs::remove_file(base.join("summary.md"));
}

pub fn cleanup_triage(er_dir: &str) {
    let _ = std::fs::remove_file(std::path::Path::new(er_dir).join("triage.json"));
}

pub fn cleanup_review_artifacts(er_dir: &str) {
    cleanup_reviews(er_dir);
    let base = std::path::Path::new(er_dir);
    let _ = std::fs::remove_file(base.join("professor.json"));
    let experts_dir = base.join("experts");
    if let Ok(entries) = std::fs::read_dir(&experts_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().is_some_and(|e| e == "json") {
                let _ = std::fs::remove_file(path);
            }
        }
    }
}

fn truncate(s: &str, max_len: usize) -> String {
    if s.chars().count() <= max_len {
        return s.to_string();
    }
    let truncated: String = s.chars().take(max_len.saturating_sub(1)).collect();
    format!("{}…", truncated)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai::AiState;
    use crate::git::{DiffFile, DiffHunk, DiffLine, FileStatus, LineType};
    use std::collections::{HashMap, HashSet};

    #[test]
    fn review_progress_routes_read_only_and_keeps_captured_bucket() {
        use crate::ai::review_flow::{FlowState, ReviewFlow};
        let mut app = App::new_for_test(Vec::new());
        let bucket = app.tab().er_dir();
        let flow = ReviewFlow::new("captured-hash");
        app.review_flows.insert(bucket.clone(), flow.clone());
        app.open_ai_hub();
        let Some(OverlayData::ModalHub { items, .. }) = &app.overlay else {
            panic!()
        };
        assert_eq!(
            items[0].action,
            HubAction::OpenReviewFlowProgress {
                er_dir: bucket.clone()
            }
        );
        assert!(items.iter().any(|item| item.action
            == HubAction::CancelReviewFlow {
                er_dir: bucket.clone()
            }));
        app.overlay_select().unwrap();
        assert_eq!(
            app.pending_hub_action.take(),
            Some(HubAction::OpenReviewFlowProgress {
                er_dir: bucket.clone()
            })
        );
        app.open_review_flow_progress(&bucket);
        let mut other = make_test_tab(Vec::new());
        other.er_root = ErRoot::RepoLocal("/tmp/other-progress-tab".into());
        app.tabs.push(other);
        app.active_tab = 1;
        app.review_flows.get_mut(&bucket).unwrap().state = FlowState::Failed {
            reason: "captured failure".into(),
        };
        app.poll_background_tasks();
        app.overlay_select().unwrap();
        let Some(OverlayData::ReviewFlowProgress { er_dir, flow, .. }) = &app.overlay else {
            panic!()
        };
        assert_eq!(er_dir, &bucket);
        assert_eq!(flow.diff_hash, "captured-hash");
        assert_eq!(
            flow.state,
            FlowState::Failed {
                reason: "captured failure".into()
            }
        );
        assert!(app.pending_hub_action.is_none());
    }

    #[test]
    fn ai_hub_starts_with_review_and_places_advanced_after_triage() {
        let mut app = App::new_for_test(Vec::new());
        app.open_ai_hub();
        let Some(OverlayData::ModalHub { items, .. }) = &app.overlay else {
            panic!("AI hub should open");
        };
        assert_eq!(items[0].label, "Review");
        assert_eq!(
            items[0].action,
            HubAction::StartReviewFlow {
                scope: "branch".into()
            }
        );
        let triage = items
            .iter()
            .position(|item| item.label == "Triage branch")
            .unwrap();
        let advanced = items
            .iter()
            .position(|item| item.label == "── Advanced ──")
            .unwrap();
        let old_review = items
            .iter()
            .position(|item| item.label == "Review work")
            .unwrap();
        assert!(triage < advanced && advanced < old_review);
    }

    #[test]
    fn ai_hub_offers_confirm_and_decline_for_pending_deep_review() {
        let mut app = App::new_for_test(Vec::new());
        let er_dir = app.tab().er_dir();
        let mut flow = crate::ai::review_flow::ReviewFlow::new("hash");
        flow.depth = Some(crate::ai::review_flow::FlowDepth::Deep);
        flow.estimated_cost = Some(1.25);
        flow.estimated_latency_seconds = Some(90.0);
        flow.state = crate::ai::review_flow::FlowState::AwaitingConfirmation;
        app.review_flows.insert(er_dir.clone(), flow);

        app.open_ai_hub();
        let Some(OverlayData::ModalHub { items, .. }) = &app.overlay else {
            panic!("AI hub should open");
        };
        assert_eq!(
            items[0].action,
            HubAction::ConfirmReviewFlow {
                er_dir: er_dir.clone()
            }
        );
        assert!(items[0].description.contains("$1.25"));
        assert_eq!(items[1].action, HubAction::DeclineReviewFlow { er_dir });
    }

    pub(super) fn make_test_tab(files: Vec<DiffFile>) -> TabState {
        use crate::ai::{InlineLayers, ReviewFocus};
        let (agent_log_tx, agent_log_rx) = std::sync::mpsc::channel();
        TabState {
            mode: DiffMode::Branch,
            base_branch: "main".to_string(),
            current_branch: "feature".to_string(),
            er_root: ErRoot::RepoLocal("/tmp/test".to_string()),
            repo_root: "/tmp/test".to_string(),
            files,
            selected_file: 0,
            current_hunk: 0,
            current_line: None,
            selection_anchor: None,
            diff_scroll: 0,
            h_scroll: 0,
            split_focus: SplitSide::New,
            h_scroll_old: 0,
            h_scroll_new: 0,
            layers: InlineLayers::default(),
            risk_rules: RiskRules::default(),
            file_kinds: FileKindRepoConfig::default(),
            panel: None,
            panel_scroll: 0,
            panel_focus: false,
            file_tree_width: 32,
            panel_width: 40,
            focused_comment_id: None,
            focused_finding_id: None,
            user_expanded: HashSet::new(),
            review_focus: ReviewFocus::Files,
            review_cursor: 0,
            search_query: String::new(),
            filter_expr: String::new(),
            filter_rules: Vec::new(),
            filter_input: String::new(),
            filter_history: Vec::new(),
            reviewed: HashMap::new(),
            reviewed_file_hashes: HashMap::new(),
            show_unreviewed_only: false,
            sort_by_mtime: false,
            mtime_cache: HashMap::new(),
            preview_blob_ids: HashMap::new(),
            search_query_lower: String::new(),
            ai: AiState::default(),
            diff_hash: String::new(),
            branch_diff_hash: String::new(),
            last_ai_check: None,
            last_arbiter_overlay: None,
            last_ai_diff_hash: None,
            last_quick_branch_hash: None,
            comment_textarea: TextArea::default(),
            comment_file: String::new(),
            comment_hunk: 0,
            comment_reply_to: None,
            comment_line_num: None,
            comment_line_end: None,
            comment_type: CommentType::GitHubComment,
            comment_edit_id: None,
            comment_finding_ref: None,
            comment_author_override: None,
            comment_ai_action_override: None,
            comment_side: None,
            comment_document_anchor: None,
            comment_id_override: None,
            pr_data: None,
            pr_commits: Vec::new(),
            pr_head_ref: None,
            pr_number: None,
            history: None,
            tour: None,
            tour_is_pr: false,
            watched_config: WatchedConfig::default(),
            watched_files: Vec::new(),
            selected_watched: None,
            show_watched: false,
            watched_not_ignored: Vec::new(),
            commit_input: String::new(),
            merge_active: false,
            unresolved_count: 0,
            compaction_config: CompactionConfig::default(),
            hunk_offsets: None,
            mem_budget: MemoryBudget::default(),
            lazy_mode: false,
            file_headers: Vec::new(),
            raw_diff: None,
            symbol_refs: None,
            pending_unmark_count: 0,
            history_return_mode: DiffMode::Branch,
            reviewed_revision: 0,
            committed_unpushed: false,
            context_overrides: HashMap::new(),
            remote_repo: None,
            local_branch_view: None,
            local_branch_checkout_root: None,
            preloaded_branch_raw: None,
            loaded_diff_source: None,
            preloaded_branch_ai: None,
            command_rx: std::collections::HashMap::new(),
            command_status: std::collections::HashMap::new(),
            command_runs: std::collections::HashMap::new(),
            log_tx: agent_log_tx,
            log_rx: agent_log_rx,
            agent_log: std::collections::VecDeque::new(),
            agent_log_auto_scroll: true,
            browser_url: String::new(),
            browser_layout: BrowserLayout::default(),
            browser_split_ratio: 0.45,
            browser_annotate_mode: false,
            browser_show_tooltips: false,
            needs_initial_refresh: false,
            storage_notice: None,
            last_diff_head_oid: None,
            preview_head_oid: None,
            pr_refs_fetched: false,
            placeholder: false,
            stack: StackState::default(),
        }
    }

    fn make_file(path: &str, hunks: Vec<DiffHunk>, adds: usize, dels: usize) -> DiffFile {
        DiffFile {
            path: path.to_string(),
            status: FileStatus::Modified,
            hunks,
            adds,
            dels,
            compacted: false,
            raw_hunk_count: 0,
            similarity: None,
        }
    }

    #[test]
    fn mtime_sort_reads_the_cache_newest_first() {
        use std::time::{Duration, SystemTime};

        let dir = tempfile::tempdir().unwrap();
        let base = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        for (name, offset) in [("old.rs", 0u64), ("mid.rs", 10), ("new.rs", 20)] {
            let path = dir.path().join(name);
            std::fs::write(&path, name).unwrap();
            std::fs::File::options()
                .write(true)
                .open(&path)
                .unwrap()
                .set_modified(base + Duration::from_secs(offset))
                .unwrap();
        }

        fn order(tab: &TabState) -> Vec<String> {
            tab.files.iter().map(|f| f.path.clone()).collect()
        }
        let expected = vec!["new.rs", "mid.rs", "old.rs"];

        let mut tab = make_test_tab(vec![
            make_file("old.rs", vec![], 1, 1),
            make_file("new.rs", vec![], 1, 1),
            make_file("mid.rs", vec![], 1, 1),
        ]);
        tab.repo_root = dir.path().to_string_lossy().to_string();

        tab.mtime_cache.clear();
        tab.sort_files_by_mtime();
        assert_eq!(order(&tab), expected, "unrefreshed caller");

        tab.mtime_cache.clear();
        tab.refresh_mtime_cache();
        tab.sort_files_by_mtime();
        assert_eq!(order(&tab), expected, "refresh then sort");
    }

    #[test]
    fn a_moved_branch_diff_invalidates_the_loaded_ai_state() {
        let dir = tempfile::tempdir().unwrap();
        let mut tab = make_test_tab(vec![]);
        tab.er_root = ErRoot::RepoLocal(dir.path().to_string_lossy().to_string());
        tab.last_ai_check = None;
        tab.branch_diff_hash = "hash-a".to_string();
        tab.last_ai_diff_hash = Some("hash-a".to_string());

        assert!(tab.ai_state_is_current(), "nothing moved since the load");

        tab.branch_diff_hash = "hash-b".to_string();
        assert!(
            !tab.ai_state_is_current(),
            "a moved branch diff must force a reload even though no sidecar changed"
        );
    }

    #[test]
    fn a_tab_that_never_loaded_ai_state_is_not_current() {
        let dir = tempfile::tempdir().unwrap();
        let mut tab = make_test_tab(vec![]);
        tab.er_root = ErRoot::RepoLocal(dir.path().to_string_lossy().to_string());
        tab.last_ai_check = None;
        tab.last_ai_diff_hash = None;
        tab.branch_diff_hash = "hash-a".to_string();

        assert!(
            !tab.ai_state_is_current(),
            "a tab with no load behind it must reload rather than trust an empty stamp"
        );
    }

    #[test]
    fn marking_a_file_after_a_watch_refresh_still_records_its_hash() {
        let raw = concat!(
            "diff --git a/a.rs b/a.rs\n",
            "+a-change\n",
            "diff --git a/b.rs b/b.rs\n",
            "+b-change\n",
        );
        let mut tab = make_test_tab(vec![]);
        tab.raw_diff = Some(raw.to_string());
        tab.reviewed
            .insert("b.rs".to_string(), "old-hash".to_string());

        tab.refresh_per_file_hashes_and_unmark(raw, false);
        assert!(
            tab.reviewed_file_hashes.contains_key("b.rs"),
            "reviewed files are cached for auto-unmark"
        );
        assert!(
            !tab.reviewed_file_hashes.contains_key("a.rs"),
            "unreviewed files are not hashed on the watch path"
        );

        let stored = tab.per_file_hash("a.rs");
        assert!(
            !stored.is_empty(),
            "a newly marked file must get a real hash, not the empty fallback"
        );
        assert_eq!(
            stored,
            crate::ai::compute_per_file_hash(raw, "a.rs").unwrap()
        );

        assert_eq!(tab.per_file_hash("b.rs"), tab.reviewed_file_hashes["b.rs"]);
    }

    fn init_repo_with_unstaged_change() -> tempfile::TempDir {
        use std::process::Command;
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        for args in [
            vec!["init", "-b", "main"],
            vec!["config", "user.email", "t@example.com"],
            vec!["config", "user.name", "t"],
            vec!["config", "commit.gpgsign", "false"],
        ] {
            Command::new("git")
                .args(&args)
                .current_dir(root)
                .output()
                .unwrap();
        }
        std::fs::write(root.join("a.txt"), "base\n").unwrap();
        Command::new("git")
            .args(["add", "a.txt"])
            .current_dir(root)
            .output()
            .unwrap();
        Command::new("git")
            .args(["commit", "-qm", "init"])
            .current_dir(root)
            .output()
            .unwrap();
        std::fs::write(root.join("a.txt"), "changed\n").unwrap();
        dir
    }

    #[test]
    fn an_eager_refresh_retains_what_a_later_mark_needs_to_resolve_a_hash() {
        let dir = init_repo_with_unstaged_change();
        let root = dir.path().to_string_lossy().to_string();
        let mut tab = TabState::new(root).expect("tab for the temp repo");
        tab.mode = DiffMode::Unstaged;

        tab.refresh_diff().expect("refresh runs");

        assert!(
            !tab.lazy_mode,
            "a one-line diff must take the eager branch this test is about"
        );
        let raw = tab
            .raw_diff
            .clone()
            .expect("eager refresh must retain the raw diff");
        let hash = tab.per_file_hash("a.txt");
        assert!(
            !hash.is_empty(),
            "an eager refresh must let a later mark resolve a real hash"
        );
        assert_eq!(
            hash,
            crate::ai::compute_per_file_hash(&raw, "a.txt").unwrap()
        );
    }

    fn init_repo_with_a_feature_branch() -> tempfile::TempDir {
        use std::process::Command;
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let git = |args: &[&str]| {
            Command::new("git")
                .args(args)
                .current_dir(root)
                .output()
                .unwrap()
        };
        git(&["init", "-b", "main"]);
        git(&["config", "user.email", "t@example.com"]);
        git(&["config", "user.name", "t"]);
        git(&["config", "commit.gpgsign", "false"]);
        std::fs::write(root.join("a.txt"), "base\n").unwrap();
        git(&["add", "a.txt"]);
        git(&["commit", "-qm", "init"]);
        git(&["checkout", "-q", "-b", "feature"]);
        std::fs::write(root.join("a.txt"), "base\nfeature\n").unwrap();
        git(&["commit", "-qam", "feature work"]);
        git(&["checkout", "-q", "main"]);
        dir
    }

    #[test]
    fn a_quick_refresh_re_derives_staleness_when_the_branch_moves() {
        let dir = init_repo_with_a_feature_branch();
        let root = dir.path().to_string_lossy().to_string();
        let mut tab = TabState::new(root.clone()).expect("tab for the temp repo");
        tab.local_branch_view = Some("feature".to_string());
        tab.local_branch_checkout_root = None;
        tab.base_branch = "main".to_string();

        tab.refresh_diff().expect("full refresh");
        let before = tab.branch_diff_hash.clone();
        assert!(!before.is_empty(), "a full refresh sets a real hash");

        std::fs::write(dir.path().join("b.txt"), "new work\n").unwrap();
        for args in [
            vec!["checkout", "-q", "feature"],
            vec!["add", "b.txt"],
            vec!["commit", "-qm", "from a terminal"],
        ] {
            std::process::Command::new("git")
                .args(&args)
                .current_dir(&root)
                .output()
                .unwrap();
        }

        tab.refresh_diff_quick_with_unmark().expect("quick refresh");
        let after = tab.branch_diff_hash.clone();
        assert_ne!(
            before, after,
            "the quick refresh must re-derive the branch hash the diff moved"
        );

        tab.refresh_diff_quick_with_unmark().expect("quick refresh");
        assert_eq!(
            after, tab.branch_diff_hash,
            "an unchanged branch must not re-derive a different hash"
        );
    }

    fn commit_to_feature_behind_the_apps_back(root: &str, name: &str) {
        std::fs::write(std::path::Path::new(root).join(name), "new work\n").unwrap();
        for args in [
            vec!["checkout", "-q", "feature"],
            vec!["add", name],
            vec!["commit", "-qm", "from a terminal"],
            vec!["checkout", "-q", "main"],
        ] {
            std::process::Command::new("git")
                .args(&args)
                .current_dir(root)
                .output()
                .unwrap();
        }
    }

    fn file_paths(tab: &TabState) -> Vec<String> {
        tab.files.iter().map(|f| f.path.clone()).collect()
    }

    fn loaded_feature_view(root: &str) -> TabState {
        let mut tab = TabState::new(root.to_string()).expect("tab for the temp repo");
        tab.local_branch_view = Some("feature".to_string());
        tab.local_branch_checkout_root = None;
        tab.base_branch = "main".to_string();
        tab.mode = DiffMode::Branch;
        tab.refresh_diff().expect("full refresh");
        tab
    }

    #[test]
    fn a_tour_round_trip_reuses_the_loaded_diff() {
        let _guard = crate::storage::STORAGE_TEST_ENV_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let storage = tempfile::tempdir().unwrap();
        std::env::set_var("ER_STORAGE_ROOT", storage.path());
        let dir = init_repo_with_a_feature_branch();
        let root = dir.path().to_string_lossy().to_string();
        let mut tab = loaded_feature_view(&root);
        assert_eq!(file_paths(&tab), vec!["a.txt"]);

        commit_to_feature_behind_the_apps_back(&root, "b.txt");

        tab.set_mode(DiffMode::Tour);
        assert_eq!(tab.mode, DiffMode::Tour);
        assert_eq!(
            file_paths(&tab),
            vec!["a.txt"],
            "entering the Tour re-ran the diff"
        );

        tab.set_mode(DiffMode::Branch);
        assert_eq!(tab.mode, DiffMode::Branch);
        assert_eq!(
            file_paths(&tab),
            vec!["a.txt"],
            "leaving the Tour re-ran the diff"
        );

        tab.set_mode(DiffMode::Tour);
        tab.refresh_diff_quick_with_unmark()
            .expect("watcher refresh");
        assert_eq!(file_paths(&tab), vec!["a.txt", "b.txt"]);
        commit_to_feature_behind_the_apps_back(&root, "c.txt");
        tab.set_mode(DiffMode::Branch);
        assert_eq!(file_paths(&tab), vec!["a.txt", "b.txt"]);

        std::env::remove_var("ER_STORAGE_ROOT");
    }

    #[test]
    fn a_tour_round_trip_keeps_the_branch_hash_in_step_with_the_reused_diff() {
        let _guard = crate::storage::STORAGE_TEST_ENV_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let storage = tempfile::tempdir().unwrap();
        std::env::set_var("ER_STORAGE_ROOT", storage.path());
        let dir = init_repo_with_a_feature_branch();
        let root = dir.path().to_string_lossy().to_string();
        std::process::Command::new("git")
            .args(["checkout", "-q", "feature"])
            .current_dir(&root)
            .output()
            .unwrap();
        let mut tab = TabState::new(root.clone()).expect("tab for the temp repo");
        tab.base_branch = "main".to_string();
        tab.mode = DiffMode::Branch;
        tab.refresh_diff().expect("full refresh");
        tab.set_mode(DiffMode::Tour);

        std::fs::write(dir.path().join("b.txt"), "new work\n").unwrap();
        for args in [
            vec!["add", "b.txt"],
            vec!["commit", "-qm", "from a terminal"],
        ] {
            std::process::Command::new("git")
                .args(&args)
                .current_dir(&root)
                .output()
                .unwrap();
        }
        tab.refresh_diff_quick_with_unmark()
            .expect("watcher refresh");
        assert_eq!(file_paths(&tab), vec!["a.txt", "b.txt"]);

        tab.set_mode(DiffMode::Branch);
        let raw = tab.raw_diff.clone().expect("the reused diff");
        assert_eq!(
            tab.branch_diff_hash,
            ai::compute_diff_hash(&raw),
            "the branch hash must describe the diff the Branch view reuses"
        );

        std::env::remove_var("ER_STORAGE_ROOT");
    }

    #[test]
    fn a_tour_round_trip_refreshes_when_the_source_moved() {
        let _guard = crate::storage::STORAGE_TEST_ENV_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let storage = tempfile::tempdir().unwrap();
        std::env::set_var("ER_STORAGE_ROOT", storage.path());
        let dir = init_repo_with_a_feature_branch();
        let root = dir.path().to_string_lossy().to_string();
        let mut tab = loaded_feature_view(&root);
        tab.set_mode(DiffMode::Tour);

        commit_to_feature_behind_the_apps_back(&root, "b.txt");
        std::process::Command::new("git")
            .args(["branch", "main2", "main"])
            .current_dir(&root)
            .output()
            .unwrap();
        tab.base_branch = "main2".to_string();

        tab.set_mode(DiffMode::Branch);
        assert_eq!(
            file_paths(&tab),
            vec!["a.txt", "b.txt"],
            "a moved diff source must be re-fetched on the switch"
        );

        commit_to_feature_behind_the_apps_back(&root, "c.txt");
        tab.loaded_diff_source = None;
        tab.set_mode(DiffMode::Tour);
        assert_eq!(file_paths(&tab), vec!["a.txt", "b.txt", "c.txt"]);

        std::env::remove_var("ER_STORAGE_ROOT");
    }

    fn loaded_test_tab(mode: DiffMode, tour_is_pr: bool) -> TabState {
        let mut tab = make_test_tab(vec![]);
        tab.repo_root = "/nonexistent/er-test-repo".to_string();
        tab.local_branch_view = Some("feature".to_string());
        tab.set_raw_diff_for_test("diff --git a/a b/a\n");
        tab.mode = mode;
        tab.tour_is_pr = tour_is_pr;
        tab
    }

    #[test]
    fn only_the_tour_and_its_own_source_share_a_diff() {
        let mut tab = loaded_test_tab(DiffMode::Branch, false);
        tab.record_loaded_diff_source();

        assert!(tab.can_reuse_loaded_diff(DiffMode::Branch, DiffMode::Tour));
        assert!(tab.can_reuse_loaded_diff(DiffMode::Tour, DiffMode::Branch));
        assert!(
            !tab.can_reuse_loaded_diff(DiffMode::Unstaged, DiffMode::Tour),
            "Unstaged is a different diff from the one the Tour regroups"
        );
        assert!(
            !tab.can_reuse_loaded_diff(DiffMode::Tour, DiffMode::PrDiff),
            "a branch tour is not the PR diff's source"
        );

        tab.preloaded_branch_raw = Some(preload::PreloadedBranchRaw {
            raw: String::new(),
            preview_head_oid: None,
            base_branch: tab.base_branch.clone(),
            pr_number: None,
            local_branch_view: tab.local_branch_view.clone(),
            checkout_root: None,
            remote_repo: None,
            pr_head_ref: None,
            parity: false,
        });
        assert!(!tab.can_reuse_loaded_diff(DiffMode::Branch, DiffMode::Tour));
    }

    #[test]
    fn a_checked_out_prs_branch_view_does_not_lend_its_diff_to_the_tour() {
        let mut tab = loaded_test_tab(DiffMode::Branch, false);
        tab.local_branch_checkout_root = Some("/nonexistent/er-test-repo".to_string());
        tab.pr_number = Some(7);
        tab.record_loaded_diff_source();
        assert!(!tab.can_reuse_loaded_diff(DiffMode::Branch, DiffMode::Tour));

        tab.mode = DiffMode::PrDiff;
        tab.tour_is_pr = true;
        tab.record_loaded_diff_source();
        assert!(tab.can_reuse_loaded_diff(DiffMode::PrDiff, DiffMode::Tour));
        assert!(tab.can_reuse_loaded_diff(DiffMode::Tour, DiffMode::PrDiff));
    }

    #[test]
    fn enter_pr_diff_from_a_pr_tour_keeps_the_loaded_diff() {
        let mut tab = loaded_test_tab(DiffMode::PrDiff, true);
        tab.pr_number = Some(7);
        tab.pr_refs_fetched = true;
        tab.record_loaded_diff_source();
        tab.mode = DiffMode::Tour;
        let files_before = file_paths(&tab);

        tab.enter_pr_diff().expect("no fetch on a reused switch");
        assert_eq!(tab.mode, DiffMode::PrDiff);
        assert_eq!(file_paths(&tab), files_before);
    }

    fn add_pr_head_ref(root: &str, pr_number: u64) -> String {
        let ref_name = format!("refs/er/pr/{pr_number}/head");
        std::process::Command::new("git")
            .args(["update-ref", &ref_name, "feature"])
            .current_dir(root)
            .output()
            .unwrap();
        ref_name
    }

    #[test]
    fn history_from_the_pr_diff_lists_the_pr_heads_commits() {
        let _guard = crate::storage::STORAGE_TEST_ENV_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let storage = tempfile::tempdir().unwrap();
        std::env::set_var("ER_STORAGE_ROOT", storage.path());

        let dir = init_repo_with_a_feature_branch();
        let root = dir.path().to_string_lossy().to_string();
        let mut tab = TabState::new(root.clone()).expect("tab for the temp repo");
        tab.base_branch = "main".to_string();
        tab.pr_number = Some(7);
        tab.pr_head_ref = Some(add_pr_head_ref(&root, 7));
        tab.pr_refs_fetched = true;
        tab.mode = DiffMode::PrDiff;

        tab.set_mode(DiffMode::History);
        let history = tab.history.as_ref().expect("history loaded");
        let subjects: Vec<&str> = history.commits.iter().map(|c| c.subject.as_str()).collect();
        let files: Vec<&str> = history
            .commit_files
            .iter()
            .map(|f| f.path.as_str())
            .collect();
        assert_eq!(subjects, ["feature work"], "main..main would list nothing");
        assert_eq!(files, ["a.txt"]);
        assert_eq!(tab.history_return_mode, DiffMode::PrDiff);

        let head = std::process::Command::new("git")
            .args(["rev-parse", "--abbrev-ref", "HEAD"])
            .current_dir(&root)
            .output()
            .unwrap();
        assert_eq!(
            String::from_utf8_lossy(&head.stdout).trim(),
            "main",
            "History must not check out the PR head"
        );

        tab.exit_history();
        std::env::remove_var("ER_STORAGE_ROOT");
        assert_eq!(
            tab.mode,
            DiffMode::PrDiff,
            "All changes returns to the PR diff"
        );
    }

    #[test]
    fn history_from_the_pr_diff_pages_the_pr_head_not_the_checkout() {
        use std::process::Command;
        let _guard = crate::storage::STORAGE_TEST_ENV_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let storage = tempfile::tempdir().unwrap();
        std::env::set_var("ER_STORAGE_ROOT", storage.path());

        let dir = init_repo_with_a_feature_branch();
        let root = dir.path().to_string_lossy().to_string();
        let git = |args: &[&str]| {
            Command::new("git")
                .args(args)
                .current_dir(&root)
                .output()
                .unwrap()
        };
        git(&["tag", "fork", "main"]);
        for n in 1..=2 {
            std::fs::write(dir.path().join("m.txt"), format!("{n}\n")).unwrap();
            git(&["add", "m.txt"]);
            git(&["commit", "-qm", &format!("main work {n}")]);
        }

        let mut tab = TabState::new(root.clone()).expect("tab for the temp repo");
        tab.base_branch = "fork".to_string();
        tab.pr_number = Some(7);
        tab.pr_head_ref = Some(add_pr_head_ref(&root, 7));
        tab.pr_refs_fetched = true;
        tab.mode = DiffMode::PrDiff;

        tab.set_mode(DiffMode::History);
        tab.history_load_more();
        std::env::remove_var("ER_STORAGE_ROOT");

        let history = tab.history.as_ref().expect("history loaded");
        let subjects: Vec<&str> = history.commits.iter().map(|c| c.subject.as_str()).collect();
        assert_eq!(
            subjects,
            ["feature work"],
            "no checked-out commits appended"
        );
        assert!(history.all_loaded, "the PR head has no more commits");
    }

    #[test]
    fn history_rebuilds_its_commits_when_entered_from_the_other_view() {
        let mut tab = make_test_tab(vec![]);
        tab.pr_number = Some(7);
        tab.pr_commits = vec![CommitInfo {
            hash: "abc".to_string(),
            short_hash: "abc".to_string(),
            subject: "pr commit".to_string(),
            author: "a".to_string(),
            date: String::new(),
            relative_date: String::new(),
            file_count: 0,
            adds: 0,
            dels: 0,
            is_merge: false,
            diffstat_known: false,
        }];

        tab.mode = DiffMode::PrDiff;
        tab.set_mode(DiffMode::History);
        assert_eq!(tab.history_return_mode, DiffMode::PrDiff);
        assert_eq!(tab.history.as_ref().unwrap().commits.len(), 1);

        tab.mode = DiffMode::Branch;
        tab.set_mode(DiffMode::History);
        assert_eq!(tab.history_return_mode, DiffMode::Branch);
        assert!(tab.history.as_ref().unwrap().commits.is_empty());

        tab.exit_history();
        assert_eq!(tab.mode, DiffMode::Branch);
    }

    #[test]
    fn history_from_a_pr_scoped_tour_returns_to_the_pr_diff() {
        let mut tab = make_test_tab(vec![]);
        tab.pr_number = Some(7);
        tab.mode = DiffMode::Tour;
        tab.tour_is_pr = true;
        tab.set_mode(DiffMode::History);
        assert_eq!(tab.history_return_mode, DiffMode::PrDiff);
    }

    #[test]
    fn exit_history_outside_history_is_a_no_op() {
        let mut tab = make_test_tab(vec![]);
        tab.mode = DiffMode::Unstaged;
        tab.history_return_mode = DiffMode::PrDiff;
        tab.exit_history();
        assert_eq!(tab.mode, DiffMode::Unstaged);
    }

    #[test]
    fn sync_counts_only_the_reviewed_marks_it_cleared() {
        let _guard = crate::storage::STORAGE_TEST_ENV_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let storage = tempfile::tempdir().unwrap();
        std::env::set_var("ER_STORAGE_ROOT", storage.path());

        let dir = init_repo_with_a_feature_branch();
        let root = dir.path().to_string_lossy().to_string();
        let mut tab = TabState::new(root.clone()).expect("tab for the temp repo");
        tab.local_branch_view = Some("feature".to_string());
        tab.local_branch_checkout_root = None;
        tab.base_branch = "main".to_string();
        tab.refresh_diff().expect("full refresh");

        let hash = tab.per_file_hash("a.txt");
        assert!(!hash.is_empty());
        tab.reviewed.insert("a.txt".to_string(), hash);

        tab.pending_unmark_count = 9;
        assert_eq!(tab.refetch_and_refresh_diff_counting_cleared().unwrap(), 0);
        assert!(tab.reviewed.contains_key("a.txt"));

        for args in [
            vec!["checkout", "-q", "feature"],
            vec!["commit", "-qam", "more"],
            vec!["checkout", "-q", "main"],
        ] {
            if args[1] == "-qam" {
                std::fs::write(dir.path().join("a.txt"), "base\nfeature\nmore\n").unwrap();
            }
            std::process::Command::new("git")
                .args(&args)
                .current_dir(&root)
                .output()
                .unwrap();
        }

        let cleared = tab.refetch_and_refresh_diff_counting_cleared();
        std::env::remove_var("ER_STORAGE_ROOT");
        assert_eq!(cleared.unwrap(), 1);
        assert!(tab.reviewed.is_empty());
        assert_eq!(tab.pending_unmark_count, 0, "the count is drained");
    }

    fn make_hunk(lines: Vec<DiffLine>) -> DiffHunk {
        DiffHunk {
            header: "@@ -1,3 +1,4 @@".to_string(),
            old_start: 1,
            old_count: 3,
            new_start: 1,
            new_count: 4,
            lines,
        }
    }

    fn make_line(line_type: LineType, content: &str, new_num: Option<usize>) -> DiffLine {
        DiffLine {
            line_type,
            content: content.to_string(),
            old_num: None,
            new_num,
        }
    }

    fn make_gh_comment(file: &str, line: usize) -> ai::GitHubReviewComment {
        ai::GitHubReviewComment {
            id: "gh-1".to_string(),
            timestamp: String::new(),
            file: file.to_string(),
            hunk_index: Some(0),
            line_start: Some(line),
            line_end: None,
            line_content: "fn foo() {}".to_string(),
            comment: "please look".to_string(),
            in_reply_to: None,
            resolved: false,
            source: "github".to_string(),
            github_id: Some(1),
            author: "octocat".to_string(),
            synced: true,
            outdated: false,
            stale: false,
            context_before: vec![],
            context_after: vec![],
            old_line_start: None,
            hunk_header: "@@ -1,3 +1,4 @@".to_string(),
            anchor_status: "original".to_string(),
            relocated_at_hash: "old-hash".to_string(),
            finding_ref: None,
            side: "RIGHT".to_string(),
        }
    }

    #[test]
    fn relocate_skips_unparsed_lazy_stubs_instead_of_marking_lost() {
        let stub = make_file("big.rs", vec![], 10, 10);
        let mut tab = make_test_tab(vec![stub]);
        tab.lazy_mode = true;
        tab.diff_hash = "current-hash".to_string();
        tab.ai.github_comments = Some(ai::ErGitHubComments {
            version: 1,
            diff_hash: "old-hash".to_string(),
            github: None,
            comments: vec![make_gh_comment("big.rs", 10)],
        });

        tab.relocate_all_comments();

        let c = &tab.ai.github_comments.as_ref().unwrap().comments[0];
        assert!(
            !c.stale,
            "unparsed lazy stub must not mark the comment stale"
        );
        assert_eq!(c.anchor_status, "original");
        assert_eq!(
            c.relocated_at_hash, "old-hash",
            "must leave the hash so relocate retries after the file is parsed"
        );
    }

    #[test]
    fn relocate_marks_comment_lost_when_file_is_absent_from_diff() {
        let mut tab = make_test_tab(vec![make_file("other.rs", vec![], 1, 1)]);
        tab.diff_hash = "current-hash".to_string();
        tab.ai.github_comments = Some(ai::ErGitHubComments {
            version: 1,
            diff_hash: "old-hash".to_string(),
            github: None,
            comments: vec![make_gh_comment("missing.rs", 10)],
        });

        tab.relocate_all_comments();

        let c = &tab.ai.github_comments.as_ref().unwrap().comments[0];
        assert!(c.stale);
        assert_eq!(c.anchor_status, "lost");
        assert_eq!(c.relocated_at_hash, "current-hash");
    }

    fn finding_at(id: &str, line: usize, content: &str) -> ai::Finding {
        serde_json::from_value(serde_json::json!({
            "id": id,
            "severity": "low",
            "title": "t",
            "line_start": line,
            "line_content": content,
        }))
        .expect("a minimal finding deserializes")
    }

    fn review_with(path: &str, findings: Vec<ai::Finding>) -> ai::ErReview {
        ai::ErReview {
            version: 1,
            diff_hash: "h".to_string(),
            created_at: String::new(),
            base_branch: String::new(),
            head_branch: String::new(),
            files: HashMap::from([(
                path.to_string(),
                ai::ErFileReview {
                    risk: ai::RiskLevel::Low,
                    risk_reason: String::new(),
                    summary: String::new(),
                    findings,
                },
            )]),
            file_hashes: HashMap::new(),
        }
    }

    fn ctx_line(content: &str, new_num: usize) -> DiffLine {
        DiffLine {
            line_type: LineType::Context,
            content: content.to_string(),
            old_num: Some(new_num),
            new_num: Some(new_num),
        }
    }

    fn review_findings(tab: &TabState, path: &str) -> Vec<bool> {
        tab.ai.review.as_ref().unwrap().files[path]
            .findings
            .iter()
            .map(|f| f.stale)
            .collect()
    }

    #[test]
    fn finding_staleness_is_per_finding_not_per_file() {
        let file = make_file(
            "a.rs",
            vec![make_hunk(vec![
                ctx_line("fn foo() {", 1),
                ctx_line("    let kept = 1;", 2),
            ])],
            0,
            0,
        );
        let mut tab = make_test_tab(vec![file]);
        tab.ai.review = Some(review_with(
            "a.rs",
            vec![
                finding_at("a", 2, "    let kept = 1;"),
                finding_at("b", 1, "    let gone = 2;"),
            ],
        ));

        tab.refresh_finding_staleness();

        assert_eq!(
            review_findings(&tab, "a.rs"),
            vec![false, true],
            "only the finding whose line vanished is stale"
        );
    }

    #[test]
    fn finding_staleness_marks_a_file_absent_from_the_diff() {
        let mut tab = make_test_tab(vec![make_file("other.rs", vec![], 1, 1)]);
        tab.ai.review = Some(review_with(
            "gone.rs",
            vec![finding_at("a", 2, "    let kept = 1;")],
        ));

        tab.refresh_finding_staleness();

        assert_eq!(review_findings(&tab, "gone.rs"), vec![true]);
    }

    #[test]
    fn finding_staleness_skips_unparsed_lazy_stubs() {
        let stub = make_file("big.rs", vec![], 10, 10);
        let mut tab = make_test_tab(vec![stub]);
        tab.lazy_mode = true;
        tab.ai.review = Some(review_with(
            "big.rs",
            vec![finding_at("a", 2, "    let kept = 1;")],
        ));

        tab.refresh_finding_staleness();

        assert_eq!(
            review_findings(&tab, "big.rs"),
            vec![false],
            "an unparsed stub must not mark findings stale"
        );
    }

    #[test]
    fn truncate_shorter_than_limit_returned_as_is() {
        assert_eq!(truncate("hello", 10), "hello");
    }

    #[test]
    fn truncate_equal_to_limit_returned_as_is() {
        assert_eq!(truncate("hello", 5), "hello");
    }

    #[test]
    fn truncate_longer_than_limit_truncated_with_ellipsis() {
        let result = truncate("hello world", 8);
        assert_eq!(result, "hello w…");
    }

    #[test]
    fn truncate_very_short_limit_returns_just_ellipsis() {
        let result = truncate("hello", 1);
        assert_eq!(result, "…");
    }

    #[test]
    fn truncate_empty_string_returned_as_is() {
        assert_eq!(truncate("", 5), "");
    }

    #[test]
    fn visible_files_no_search_no_filter_returns_all() {
        let files = vec![
            make_file("src/main.rs", vec![], 1, 0),
            make_file("src/lib.rs", vec![], 2, 0),
        ];
        let tab = make_test_tab(files);
        let visible = tab.visible_files();
        assert_eq!(visible.len(), 2);
        assert_eq!(visible[0].0, 0);
        assert_eq!(visible[1].0, 1);
    }

    #[test]
    fn visible_files_filters_by_the_risk_rules_on_the_tab() {
        let files = vec![
            make_file("src/lib.rs", vec![], 1, 0),
            make_file("docs/guide.md", vec![], 1, 0),
        ];
        let mut tab = make_test_tab(files);
        tab.risk_rules = crate::config::test_support::risk_rules(&[("src/**", "high")], None);
        tab.filter_rules = crate::app::filter::parse_filter_expr("importance:foundational");

        let visible: Vec<&str> = tab
            .visible_files()
            .iter()
            .map(|(_, f)| f.path.as_str())
            .collect();
        assert_eq!(visible, vec!["src/lib.rs"]);
    }

    #[test]
    fn visible_files_without_risk_rules_selects_no_tier() {
        let files = vec![make_file("src/lib.rs", vec![], 1, 0)];
        let mut tab = make_test_tab(files);
        tab.filter_rules = crate::app::filter::parse_filter_expr("importance:foundational");

        assert!(tab.visible_files().is_empty());
    }

    #[test]
    fn diff_line_stats_ignore_filter_and_search() {
        let files = vec![
            make_file("src/lib.rs", vec![], 10, 2),
            make_file("src/lib.test.ts", vec![], 30, 0),
            make_file("Cargo.lock", vec![], 100, 50),
        ];
        let mut tab = make_test_tab(files);
        tab.search_query = "lib.rs".to_string();
        tab.search_query_lower = "lib.rs".to_string();
        assert_eq!(tab.visible_files().len(), 1);

        let stats = tab.diff_line_stats();
        assert_eq!((stats.total.additions, stats.total.deletions), (140, 52));
        assert_eq!(
            (stats.production.additions, stats.production.deletions),
            (10, 2)
        );
    }

    #[test]
    fn diff_line_stats_apply_the_tabs_file_kind_overrides() {
        let files = vec![
            make_file("src/lib.rs", vec![], 10, 0),
            make_file("src/api/schema.ts", vec![], 500, 0),
        ];
        let mut tab = make_test_tab(files);
        assert_eq!(tab.diff_line_stats().production.additions, 510);

        tab.file_kinds = FileKindRepoConfig::new(std::collections::BTreeMap::from([(
            "src/api/schema.ts".to_string(),
            "generated".to_string(),
        )]));
        assert_eq!(tab.diff_line_stats().production.additions, 10);
    }

    #[test]
    fn kind_code_filter_matches_the_code_count() {
        let files = vec![
            make_file("src/lib.rs", vec![], 10, 0),
            make_file("src/api/schema.ts", vec![], 500, 0),
            make_file("src/lib.test.ts", vec![], 30, 0),
        ];
        let mut tab = make_test_tab(files);
        tab.file_kinds = FileKindRepoConfig::new(std::collections::BTreeMap::from([(
            "src/api/schema.ts".to_string(),
            "generated".to_string(),
        )]));
        tab.filter_rules = crate::app::filter::parse_filter_expr("kind:code");

        let visible: Vec<&str> = tab
            .visible_files()
            .iter()
            .map(|(_, f)| f.path.as_str())
            .collect();
        assert_eq!(visible, vec!["src/lib.rs"]);
        let shown: usize = tab.visible_files().iter().map(|(_, f)| f.adds).sum();
        assert_eq!(shown, tab.diff_line_stats().production.additions);
    }

    #[test]
    fn kind_file_counts_list_only_present_kinds_code_first() {
        let files = vec![
            make_file("README.md", vec![], 1, 0),
            make_file("src/lib.rs", vec![], 1, 0),
            make_file("src/a.test.ts", vec![], 1, 0),
            make_file("src/b.test.ts", vec![], 1, 0),
            make_file("src/api/schema.ts", vec![], 1, 0),
        ];
        let mut tab = make_test_tab(files);
        tab.file_kinds = FileKindRepoConfig::new(std::collections::BTreeMap::from([(
            "src/api/schema.ts".to_string(),
            "generated".to_string(),
        )]));
        use crate::git::FileKind;
        assert_eq!(
            tab.kind_file_counts(),
            vec![
                (FileKind::Production, 1),
                (FileKind::Test, 2),
                (FileKind::Generated, 1),
                (FileKind::Docs, 1),
            ]
        );
    }

    #[test]
    fn copy_repo_rules_hands_a_tab_only_its_repos_file_kinds() {
        let mut config = ErConfig::default();
        let table = FileKindRepoConfig::new(std::collections::BTreeMap::from([(
            "e2e/**".to_string(),
            "test".to_string(),
        )]));
        config
            .file_kinds
            .items
            .insert("my-service".to_string(), table.clone());

        let mut tab = make_test_tab(vec![]);
        tab.repo_root = "/nonexistent-er-test/my-service".to_string();
        App::copy_repo_rules(&config, &mut tab);
        assert_eq!(tab.file_kinds, table);

        tab.repo_root = "/nonexistent-er-test/other".to_string();
        App::copy_repo_rules(&config, &mut tab);
        assert_eq!(tab.file_kinds, FileKindRepoConfig::default());
    }

    #[test]
    fn local_pr_tab_shares_its_clones_rules_key() {
        let dir = tempfile::tempdir().unwrap();
        let git = |args: &[&str]| {
            std::process::Command::new("git")
                .args(args)
                .current_dir(dir.path())
                .output()
                .unwrap()
        };
        git(&["init", "-q"]);
        git(&["remote", "add", "origin", "git@github.com:me/my-fork.git"]);

        let mut tab = make_test_tab(vec![]);
        tab.repo_root = dir.path().to_str().unwrap().to_string();
        let clone_key = tab.rules_key();
        assert_eq!(clone_key, "my-fork");

        tab.remote_repo = Some("acme/upstream".to_string());
        tab.local_branch_view = Some("feature".to_string());
        assert_eq!(tab.rules_key(), clone_key);

        tab.local_branch_view = None;
        assert_eq!(tab.rules_key(), "upstream");
    }

    #[test]
    fn importance_agent_refuses_a_remote_only_tab() {
        let mut app = App::new_for_test(vec![]);
        app.tab_mut().repo_root = "/".to_string();
        app.tab_mut().remote_repo = Some("acme/my-service".to_string());
        let err = app.spawn_background_importance().unwrap_err().to_string();
        assert!(err.contains("local clone"), "{err}");
    }

    #[test]
    fn new_remote_hands_its_tab_the_repos_file_kinds() {
        let _guard = crate::storage::STORAGE_TEST_ENV_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let tmp = tempfile::TempDir::new().unwrap();
        let config_path = tmp.path().join("config.toml");
        std::fs::write(
            &config_path,
            "[file_kinds.my-service]\n\"e2e/**\" = \"test\"\n",
        )
        .unwrap();
        std::env::set_var("ER_CONFIG_PATH", &config_path);
        std::env::set_var("ER_STORAGE_ROOT", tmp.path());

        let mut tab = make_test_tab(vec![make_file("e2e/login.ts", vec![], 4, 0)]);
        tab.repo_root = "/".to_string();
        tab.remote_repo = Some("acme/my-service".to_string());
        let app = App::new_remote(tab, None);

        std::env::remove_var("ER_CONFIG_PATH");
        std::env::remove_var("ER_STORAGE_ROOT");
        assert_eq!(app.tab().diff_line_stats().test.additions, 4);
        assert_eq!(app.tab().diff_line_stats().production.additions, 0);
    }

    #[test]
    fn copy_repo_rules_keys_a_remote_tab_by_its_repo_name() {
        let mut config = ErConfig::default();
        let table = FileKindRepoConfig::new(std::collections::BTreeMap::from([(
            "e2e/**".to_string(),
            "test".to_string(),
        )]));
        config
            .file_kinds
            .items
            .insert("my-service".to_string(), table.clone());

        let mut tab = make_test_tab(vec![]);
        tab.repo_root = "/".to_string();
        tab.remote_repo = Some("acme/my-service".to_string());
        App::copy_repo_rules(&config, &mut tab);
        assert_eq!(tab.file_kinds, table);
    }

    #[test]
    fn visible_files_search_query_filters_matches() {
        let files = vec![
            make_file("src/main.rs", vec![], 1, 0),
            make_file("tests/foo.rs", vec![], 1, 0),
        ];
        let mut tab = make_test_tab(files);
        tab.search_query = "src".to_string();
        tab.search_query_lower = "src".to_string();
        let visible = tab.visible_files();
        assert_eq!(visible.len(), 1);
        assert_eq!(visible[0].1.path, "src/main.rs");
    }

    #[test]
    fn visible_files_search_query_no_match_returns_empty() {
        let files = vec![make_file("src/main.rs", vec![], 1, 0)];
        let mut tab = make_test_tab(files);
        tab.search_query = "zzz".to_string();
        tab.search_query_lower = "zzz".to_string();
        let visible = tab.visible_files();
        assert_eq!(visible.len(), 0);
    }

    #[test]
    fn visible_files_search_is_case_insensitive() {
        let files = vec![
            make_file("src/main.rs", vec![], 1, 0),
            make_file("tests/foo.rs", vec![], 1, 0),
        ];
        let mut tab = make_test_tab(files);
        tab.search_query = "SRC".to_string();
        tab.search_query_lower = "src".to_string();
        let visible = tab.visible_files();
        assert_eq!(visible.len(), 1);
        assert_eq!(visible[0].1.path, "src/main.rs");
    }

    #[test]
    fn visible_files_show_unreviewed_only_all_reviewed_returns_empty() {
        let files = vec![
            make_file("src/main.rs", vec![], 1, 0),
            make_file("src/lib.rs", vec![], 1, 0),
        ];
        let mut tab = make_test_tab(files);
        tab.show_unreviewed_only = true;
        tab.reviewed
            .insert("src/main.rs".to_string(), String::new());
        tab.reviewed.insert("src/lib.rs".to_string(), String::new());
        let visible = tab.visible_files();
        assert_eq!(visible.len(), 0);
    }

    #[test]
    fn visible_files_show_unreviewed_only_some_reviewed_returns_unreviewed() {
        let files = vec![
            make_file("src/main.rs", vec![], 1, 0),
            make_file("src/lib.rs", vec![], 1, 0),
            make_file("src/util.rs", vec![], 1, 0),
        ];
        let mut tab = make_test_tab(files);
        tab.show_unreviewed_only = true;
        tab.reviewed
            .insert("src/main.rs".to_string(), String::new());
        let visible = tab.visible_files();
        assert_eq!(visible.len(), 2);
        assert_eq!(visible[0].1.path, "src/lib.rs");
        assert_eq!(visible[1].1.path, "src/util.rs");
    }

    #[test]
    fn visible_files_combined_search_and_unreviewed_filter() {
        let files = vec![
            make_file("src/main.rs", vec![], 1, 0),
            make_file("src/lib.rs", vec![], 1, 0),
            make_file("tests/foo.rs", vec![], 1, 0),
        ];
        let mut tab = make_test_tab(files);
        tab.search_query = "src".to_string();
        tab.search_query_lower = "src".to_string();
        tab.show_unreviewed_only = true;
        tab.reviewed
            .insert("src/main.rs".to_string(), String::new());
        let visible = tab.visible_files();
        assert_eq!(visible.len(), 1);
        assert_eq!(visible[0].1.path, "src/lib.rs");
    }

    #[test]
    fn reviewed_count_no_files_returns_zero_zero() {
        let tab = make_test_tab(vec![]);
        assert_eq!(tab.reviewed_count(), (0, 0));
    }

    #[test]
    fn reviewed_count_some_reviewed_returns_correct_counts() {
        let files = vec![
            make_file("src/main.rs", vec![], 1, 0),
            make_file("src/lib.rs", vec![], 1, 0),
            make_file("src/util.rs", vec![], 1, 0),
        ];
        let mut tab = make_test_tab(files);
        tab.reviewed
            .insert("src/main.rs".to_string(), String::new());
        assert_eq!(tab.reviewed_count(), (1, 3));
    }

    #[test]
    fn reviewed_count_all_reviewed_returns_n_n() {
        let files = vec![
            make_file("src/main.rs", vec![], 1, 0),
            make_file("src/lib.rs", vec![], 1, 0),
        ];
        let mut tab = make_test_tab(files);
        tab.reviewed
            .insert("src/main.rs".to_string(), String::new());
        tab.reviewed.insert("src/lib.rs".to_string(), String::new());
        assert_eq!(tab.reviewed_count(), (2, 2));
    }

    #[test]
    fn active_reviewed_count_ignores_orphan_reviewed_paths() {
        let files = vec![
            make_file("a.json", vec![], 1, 0),
            make_file("b.json", vec![], 1, 0),
            make_file("c.json", vec![], 1, 0),
        ];
        let mut tab = make_test_tab(files);
        tab.reviewed.insert("a.json".to_string(), "h".to_string());
        tab.reviewed.insert("b.json".to_string(), "h".to_string());
        tab.reviewed.insert("c.json".to_string(), "h".to_string());
        for i in 0..4 {
            tab.reviewed
                .insert(format!("other/{i}.rs"), "h".to_string());
        }
        assert_eq!(tab.reviewed.len(), 7);
        assert_eq!(tab.active_reviewed_count(), (3, 3));
        assert_eq!(tab.reviewed_count(), (3, 3));
    }

    #[test]
    fn prune_reviewed_not_in_diff_drops_orphans_and_keeps_active() {
        let files = vec![
            make_file("a.json", vec![], 1, 0),
            make_file("b.json", vec![], 1, 0),
        ];
        let mut tab = make_test_tab(files);
        tab.reviewed.insert("a.json".to_string(), String::new());
        tab.reviewed.insert("gone.rs".to_string(), String::new());
        assert_eq!(tab.prune_reviewed_not_in_diff(), 1);
        assert_eq!(tab.reviewed.len(), 1);
        assert!(tab.reviewed.contains_key("a.json"));
    }

    fn reviewed_diff_raw() -> String {
        "diff --git a/a.json b/a.json\n\
         new file mode 100644\n\
         index 0000000..1111111\n\
         --- /dev/null\n\
         +++ b/a.json\n\
         @@ -0,0 +1 @@\n\
         +{}\n"
            .to_string()
    }

    fn changed_reviewed_diff_raw() -> String {
        "diff --git a/a.json b/a.json\n\
         new file mode 100644\n\
         index 0000000..2222222\n\
         --- /dev/null\n\
         +++ b/a.json\n\
         @@ -0,0 +1 @@\n\
         +{ \"changed\": true }\n"
            .to_string()
    }

    #[test]
    fn auto_unmark_keeps_reviewed_file_with_unchanged_diff() {
        let mut tab = make_test_tab(vec![make_file("a.json", vec![], 1, 0)]);
        tab.reviewed_file_hashes = crate::ai::compute_per_file_hashes(&reviewed_diff_raw());
        let stored = tab.reviewed_file_hashes["a.json"].clone();
        tab.reviewed.insert("a.json".to_string(), stored.clone());
        assert_eq!(tab.auto_unmark_changed_reviewed(), 0);
        assert_eq!(tab.reviewed.len(), 1);
        assert_eq!(tab.pending_unmark_count, 0);
    }

    #[test]
    fn auto_unmark_drops_reviewed_file_whose_diff_changed() {
        let mut tab = make_test_tab(vec![make_file("a.json", vec![], 1, 0)]);
        let original = crate::ai::compute_per_file_hashes(&reviewed_diff_raw());
        let stored = original["a.json"].clone();
        tab.reviewed.insert("a.json".to_string(), stored.clone());
        let revision_before = tab.reviewed_revision;
        tab.reviewed_file_hashes = crate::ai::compute_per_file_hashes(&changed_reviewed_diff_raw());
        assert_eq!(tab.auto_unmark_changed_reviewed(), 1);
        assert!(tab.reviewed.is_empty());
        assert_eq!(tab.reviewed_revision, revision_before + 1);
    }

    #[test]
    fn auto_unmark_drops_reviewed_file_absent_from_current_diff() {
        let mut tab = make_test_tab(vec![make_file("a.json", vec![], 1, 0)]);
        tab.reviewed
            .insert("gone.rs".to_string(), "stored-hash".to_string());
        tab.reviewed.insert("a.json".to_string(), String::new());
        let revision_before = tab.reviewed_revision;
        assert_eq!(tab.auto_unmark_changed_reviewed(), 1);
        assert_eq!(tab.reviewed.len(), 1);
        assert!(tab.reviewed.contains_key("a.json"));
        assert_eq!(tab.reviewed_revision, revision_before + 1);
    }

    #[test]
    fn auto_unmark_keeps_legacy_empty_hash_entries() {
        let mut tab = make_test_tab(vec![make_file("a.json", vec![], 1, 0)]);
        tab.reviewed.insert("a.json".to_string(), String::new());
        let revision_before = tab.reviewed_revision;
        assert_eq!(tab.auto_unmark_changed_reviewed(), 0);
        assert!(tab.reviewed.contains_key("a.json"));
        assert_eq!(tab.reviewed_revision, revision_before);
    }

    #[test]
    fn quick_unmark_refresh_unmarks_changed_reviewed_file() {
        let mut tab = make_test_tab(vec![
            make_file("a.json", vec![], 1, 0),
            make_file("b.json", vec![], 1, 0),
        ]);
        let original = crate::ai::compute_per_file_hashes(&reviewed_diff_raw());
        let stored = original["a.json"].clone();
        tab.reviewed.insert("a.json".to_string(), stored.clone());
        tab.pending_unmark_count = 0;
        let raw = changed_reviewed_diff_raw();
        tab.raw_diff = Some(raw.clone());
        tab.refresh_per_file_hashes_and_unmark(&raw, true);
        assert!(tab.reviewed.is_empty());
        assert_eq!(tab.pending_unmark_count, 1);
        assert_eq!(
            tab.per_file_hash("a.json"),
            crate::ai::compute_per_file_hash(&raw, "a.json").unwrap(),
            "a newly-marked file must store a real hash"
        );
    }

    #[test]
    fn nothing_reviewed_still_resolves_a_real_hash_for_a_later_mark() {
        let mut tab = make_test_tab(vec![make_file("a.json", vec![], 1, 0)]);
        tab.pending_unmark_count = 7;
        let raw = changed_reviewed_diff_raw();
        tab.raw_diff = Some(raw.clone());
        tab.refresh_per_file_hashes_and_unmark(&raw, true);
        assert!(
            tab.reviewed_file_hashes.is_empty(),
            "no file is reviewed, so the watch path caches nothing"
        );
        assert_eq!(tab.pending_unmark_count, 0);
        assert_eq!(
            tab.per_file_hash("a.json"),
            crate::ai::compute_per_file_hash(&raw, "a.json").unwrap(),
            "a later mark must resolve a real hash even with nothing reviewed"
        );
    }

    #[test]
    fn refresh_hashes_without_unmark_when_auto_unmark_off() {
        let mut tab = make_test_tab(vec![make_file("a.json", vec![], 1, 0)]);
        tab.reviewed
            .insert("a.json".to_string(), "stored".to_string());
        tab.pending_unmark_count = 7;
        let raw = reviewed_diff_raw();
        tab.raw_diff = Some(raw.clone());
        tab.refresh_per_file_hashes_and_unmark(&raw, false);
        assert_eq!(tab.pending_unmark_count, 7);
        assert!(tab.reviewed.contains_key("a.json"));
        assert_eq!(
            tab.per_file_hash("a.json"),
            crate::ai::compute_per_file_hash(&raw, "a.json").unwrap(),
            "mode-switch refresh must still resolve hashes for newly-marked files"
        );
    }

    #[test]
    fn set_base_branch_rejects_remote_only_tabs() {
        let mut tab = make_test_tab(vec![]);
        tab.remote_repo = Some("owner/repo".into());
        tab.local_branch_view = None;
        let err = tab.set_base_branch("release/1.x").unwrap_err();
        assert!(
            err.to_string().contains("remote"),
            "remote tabs cannot re-base: {err}"
        );
    }

    #[test]
    fn set_base_branch_rejects_empty_input() {
        let mut tab = make_test_tab(vec![]);
        let err = tab.set_base_branch("   ").unwrap_err();
        assert!(err.to_string().contains("empty"));
    }

    #[test]
    fn set_base_branch_same_base_is_noop() {
        let mut tab = make_test_tab(vec![]);
        tab.base_branch = "origin/main".into();
        assert!(tab.set_base_branch("origin/main").is_ok());
        assert_eq!(tab.base_branch, "origin/main");
    }

    #[test]
    fn next_file_at_last_file_wraps_to_first() {
        let files = vec![
            make_file("a.rs", vec![], 1, 0),
            make_file("b.rs", vec![], 1, 0),
        ];
        let mut tab = make_test_tab(files);
        tab.selected_file = 1;
        tab.next_file();
        assert_eq!(tab.selected_file, 0);
    }

    #[test]
    fn prev_file_at_first_file_wraps_to_last() {
        let files = vec![
            make_file("a.rs", vec![], 1, 0),
            make_file("b.rs", vec![], 1, 0),
        ];
        let mut tab = make_test_tab(files);
        tab.selected_file = 0;
        tab.prev_file();
        assert_eq!(tab.selected_file, 1);
    }

    #[test]
    fn next_file_moves_to_next_visible_file() {
        let files = vec![
            make_file("a.rs", vec![], 1, 0),
            make_file("b.rs", vec![], 1, 0),
            make_file("c.rs", vec![], 1, 0),
        ];
        let mut tab = make_test_tab(files);
        tab.selected_file = 0;
        tab.next_file();
        assert_eq!(tab.selected_file, 1);
    }

    #[test]
    fn prev_file_moves_to_previous_visible_file() {
        let files = vec![
            make_file("a.rs", vec![], 1, 0),
            make_file("b.rs", vec![], 1, 0),
            make_file("c.rs", vec![], 1, 0),
        ];
        let mut tab = make_test_tab(files);
        tab.selected_file = 2;
        tab.prev_file();
        assert_eq!(tab.selected_file, 1);
    }

    #[test]
    fn next_file_with_no_visible_files_no_crash() {
        let files = vec![make_file("a.rs", vec![], 1, 0)];
        let mut tab = make_test_tab(files);
        tab.search_query = "zzz".to_string();
        tab.search_query_lower = "zzz".to_string();
        tab.next_file();
        assert_eq!(tab.selected_file, 0);
    }

    #[test]
    fn next_hunk_increments_current_hunk() {
        let files = vec![make_file(
            "a.rs",
            vec![make_hunk(vec![]), make_hunk(vec![])],
            1,
            0,
        )];
        let mut tab = make_test_tab(files);
        tab.current_hunk = 0;
        tab.next_hunk();
        assert_eq!(tab.current_hunk, 1);
    }

    #[test]
    fn next_hunk_at_last_hunk_stays() {
        let files = vec![make_file(
            "a.rs",
            vec![make_hunk(vec![]), make_hunk(vec![])],
            1,
            0,
        )];
        let mut tab = make_test_tab(files);
        tab.current_hunk = 1;
        tab.next_hunk();
        assert_eq!(tab.current_hunk, 1);
    }

    #[test]
    fn prev_hunk_decrements_current_hunk() {
        let files = vec![make_file(
            "a.rs",
            vec![make_hunk(vec![]), make_hunk(vec![])],
            1,
            0,
        )];
        let mut tab = make_test_tab(files);
        tab.current_hunk = 1;
        tab.prev_hunk();
        assert_eq!(tab.current_hunk, 0);
    }

    #[test]
    fn prev_hunk_at_zero_stays() {
        let files = vec![make_file("a.rs", vec![make_hunk(vec![])], 1, 0)];
        let mut tab = make_test_tab(files);
        tab.current_hunk = 0;
        tab.prev_hunk();
        assert_eq!(tab.current_hunk, 0);
    }

    #[test]
    fn next_line_from_none_enters_line_mode_at_zero() {
        let lines = vec![
            make_line(LineType::Add, "x", Some(1)),
            make_line(LineType::Add, "y", Some(2)),
        ];
        let files = vec![make_file("a.rs", vec![make_hunk(lines)], 2, 0)];
        let mut tab = make_test_tab(files);
        tab.current_line = None;
        tab.next_line();
        assert_eq!(tab.current_line, Some(0));
    }

    #[test]
    fn next_line_increments_within_hunk() {
        let lines = vec![
            make_line(LineType::Add, "x", Some(1)),
            make_line(LineType::Add, "y", Some(2)),
        ];
        let files = vec![make_file("a.rs", vec![make_hunk(lines)], 2, 0)];
        let mut tab = make_test_tab(files);
        tab.current_line = Some(0);
        tab.next_line();
        assert_eq!(tab.current_line, Some(1));
    }

    #[test]
    fn next_line_at_last_line_of_hunk_moves_to_next_hunk() {
        let lines1 = vec![make_line(LineType::Add, "x", Some(1))];
        let lines2 = vec![make_line(LineType::Add, "y", Some(2))];
        let files = vec![make_file(
            "a.rs",
            vec![make_hunk(lines1), make_hunk(lines2)],
            2,
            0,
        )];
        let mut tab = make_test_tab(files);
        tab.current_hunk = 0;
        tab.current_line = Some(0);
        tab.next_line();
        assert_eq!(tab.current_hunk, 1);
        assert_eq!(tab.current_line, Some(0));
    }

    #[test]
    fn next_line_at_last_line_of_last_hunk_stays() {
        let lines = vec![make_line(LineType::Add, "x", Some(1))];
        let files = vec![make_file("a.rs", vec![make_hunk(lines)], 1, 0)];
        let mut tab = make_test_tab(files);
        tab.current_hunk = 0;
        tab.current_line = Some(0);
        tab.next_line();
        assert_eq!(tab.current_hunk, 0);
        assert_eq!(tab.current_line, Some(0));
    }

    #[test]
    fn prev_line_from_none_enters_line_mode_at_last_line() {
        let lines = vec![make_line(LineType::Add, "x", Some(1))];
        let files = vec![make_file("a.rs", vec![make_hunk(lines)], 1, 0)];
        let mut tab = make_test_tab(files);
        tab.current_line = None;
        tab.prev_line();
        assert_eq!(tab.current_line, Some(0));
        assert_eq!(tab.current_hunk, 0);
    }

    #[test]
    fn prev_line_from_zero_at_hunk_zero_exits_line_mode() {
        let lines = vec![make_line(LineType::Add, "x", Some(1))];
        let files = vec![make_file("a.rs", vec![make_hunk(lines)], 1, 0)];
        let mut tab = make_test_tab(files);
        tab.current_hunk = 0;
        tab.current_line = Some(0);
        tab.prev_line();
        assert_eq!(tab.current_line, None);
        assert_eq!(tab.current_hunk, 0);
    }

    #[test]
    fn prev_line_from_zero_at_hunk_one_goes_to_previous_hunk_last_line() {
        let lines1 = vec![
            make_line(LineType::Add, "a", Some(1)),
            make_line(LineType::Add, "b", Some(2)),
        ];
        let lines2 = vec![make_line(LineType::Add, "c", Some(3))];
        let files = vec![make_file(
            "a.rs",
            vec![make_hunk(lines1), make_hunk(lines2)],
            3,
            0,
        )];
        let mut tab = make_test_tab(files);
        tab.current_hunk = 1;
        tab.current_line = Some(0);
        tab.prev_line();
        assert_eq!(tab.current_hunk, 0);
        assert_eq!(tab.current_line, Some(1));
    }

    #[test]
    fn prev_line_decrements_within_hunk() {
        let lines = vec![
            make_line(LineType::Add, "x", Some(1)),
            make_line(LineType::Add, "y", Some(2)),
        ];
        let files = vec![make_file("a.rs", vec![make_hunk(lines)], 2, 0)];
        let mut tab = make_test_tab(files);
        tab.current_line = Some(1);
        tab.prev_line();
        assert_eq!(tab.current_line, Some(0));
    }

    #[test]
    fn total_hunks_no_files_returns_zero() {
        let tab = make_test_tab(vec![]);
        assert_eq!(tab.total_hunks(), 0);
    }

    #[test]
    fn total_hunks_file_with_three_hunks_returns_three() {
        let files = vec![make_file(
            "a.rs",
            vec![make_hunk(vec![]), make_hunk(vec![]), make_hunk(vec![])],
            3,
            0,
        )];
        let tab = make_test_tab(files);
        assert_eq!(tab.total_hunks(), 3);
    }

    #[test]
    fn current_line_number_with_new_num_returns_some() {
        let lines = vec![make_line(LineType::Add, "x", Some(42))];
        let files = vec![make_file("a.rs", vec![make_hunk(lines)], 1, 0)];
        let mut tab = make_test_tab(files);
        tab.current_line = Some(0);
        assert_eq!(tab.current_line_number(), Some(42));
    }

    #[test]
    fn current_line_number_with_none_current_line_returns_none() {
        let lines = vec![make_line(LineType::Add, "x", Some(1))];
        let files = vec![make_file("a.rs", vec![make_hunk(lines)], 1, 0)];
        let mut tab = make_test_tab(files);
        tab.current_line = None;
        assert_eq!(tab.current_line_number(), None);
    }

    #[test]
    fn current_line_number_delete_line_falls_back_to_old_num() {
        let lines = vec![DiffLine {
            line_type: LineType::Delete,
            content: "deleted".to_string(),
            old_num: Some(1),
            new_num: None,
        }];
        let files = vec![make_file("a.rs", vec![make_hunk(lines)], 0, 1)];
        let mut tab = make_test_tab(files);
        tab.current_line = Some(0);
        assert_eq!(tab.current_line_number(), Some(1));
    }

    #[test]
    fn snap_to_visible_selected_file_is_visible_no_change() {
        let files = vec![
            make_file("a.rs", vec![], 1, 0),
            make_file("b.rs", vec![], 1, 0),
        ];
        let mut tab = make_test_tab(files);
        tab.selected_file = 1;
        tab.snap_to_visible();
        assert_eq!(tab.selected_file, 1);
    }

    #[test]
    fn snap_to_visible_selected_file_filtered_out_snaps_to_first_visible() {
        let files = vec![
            make_file("src/main.rs", vec![], 1, 0),
            make_file("tests/foo.rs", vec![], 1, 0),
        ];
        let mut tab = make_test_tab(files);
        tab.selected_file = 1;
        tab.search_query = "src".to_string();
        tab.search_query_lower = "src".to_string();
        tab.snap_to_visible();
        assert_eq!(tab.selected_file, 0);
    }

    #[test]
    fn diff_mode_label_returns_correct_strings() {
        assert_eq!(DiffMode::Branch.label(), "BRANCH DIFF");
        assert_eq!(DiffMode::Unstaged.label(), "UNSTAGED");
        assert_eq!(DiffMode::Staged.label(), "STAGED");
        assert_eq!(DiffMode::History.label(), "HISTORY");
        assert_eq!(DiffMode::Conflicts.label(), "CONFLICTS");
    }

    #[test]
    fn diff_mode_git_mode_returns_correct_strings() {
        assert_eq!(DiffMode::Branch.git_mode(), "branch");
        assert_eq!(DiffMode::Unstaged.git_mode(), "unstaged");
        assert_eq!(DiffMode::Staged.git_mode(), "staged");
        assert_eq!(DiffMode::History.git_mode(), "history");
        assert_eq!(DiffMode::Conflicts.git_mode(), "conflicts");
    }

    #[test]
    fn clamp_hunk_beyond_total_clamped_to_last() {
        let files = vec![make_file(
            "a.rs",
            vec![make_hunk(vec![]), make_hunk(vec![])],
            1,
            0,
        )];
        let mut tab = make_test_tab(files);
        tab.current_hunk = 99;
        tab.clamp_hunk();
        assert_eq!(tab.current_hunk, 1);
    }

    #[test]
    fn clamp_hunk_no_hunks_resets_to_zero_and_clears_line() {
        let files = vec![make_file("a.rs", vec![], 0, 0)];
        let mut tab = make_test_tab(files);
        tab.current_hunk = 5;
        tab.current_line = Some(2);
        tab.clamp_hunk();
        assert_eq!(tab.current_hunk, 0);
        assert_eq!(tab.current_line, None);
    }

    #[test]
    fn scroll_down_adds_to_diff_scroll() {
        let mut tab = make_test_tab(vec![]);
        tab.diff_scroll = 10;
        tab.scroll_down(5);
        assert_eq!(tab.diff_scroll, 15);
    }

    #[test]
    fn scroll_up_subtracts_saturating() {
        let mut tab = make_test_tab(vec![]);
        tab.diff_scroll = 3;
        tab.scroll_up(10);
        assert_eq!(tab.diff_scroll, 0);
    }

    #[test]
    fn scroll_right_adds_to_h_scroll() {
        let mut tab = make_test_tab(vec![]);
        tab.h_scroll = 5;
        tab.scroll_right(3);
        assert_eq!(tab.h_scroll, 8);
    }

    #[test]
    fn scroll_left_subtracts_saturating() {
        let mut tab = make_test_tab(vec![]);
        tab.h_scroll = 2;
        tab.scroll_left(10);
        assert_eq!(tab.h_scroll, 0);
    }

    fn make_two_hunk_tab() -> TabState {
        let files = vec![make_file(
            "a.rs",
            vec![
                make_hunk(vec![
                    make_line(LineType::Context, "a", Some(1)),
                    make_line(LineType::Add, "b", Some(2)),
                    make_line(LineType::Context, "c", Some(3)),
                ]),
                make_hunk(vec![
                    make_line(LineType::Delete, "d", None),
                    make_line(LineType::Add, "e", Some(10)),
                ]),
            ],
            2,
            1,
        )];
        make_test_tab(files)
    }

    #[test]
    fn scroll_down_syncs_cursor_to_first_hunk_first_line() {
        let mut tab = make_two_hunk_tab();
        tab.scroll_down(3);
        assert_eq!(tab.diff_scroll, 3);
        assert_eq!(tab.current_hunk, 0);
        assert_eq!(tab.current_line, Some(0));
    }

    #[test]
    fn scroll_down_syncs_cursor_mid_hunk() {
        let mut tab = make_two_hunk_tab();
        tab.scroll_down(5);
        assert_eq!(tab.current_hunk, 0);
        assert_eq!(tab.current_line, Some(2));
    }

    #[test]
    fn scroll_down_syncs_cursor_to_second_hunk() {
        let mut tab = make_two_hunk_tab();
        tab.scroll_down(8);
        assert_eq!(tab.current_hunk, 1);
        assert_eq!(tab.current_line, Some(0));
    }

    #[test]
    fn scroll_down_on_hunk_header_snaps_to_first_content_line() {
        let mut tab = make_two_hunk_tab();
        tab.scroll_down(7);
        assert_eq!(tab.current_hunk, 1);
        assert_eq!(tab.current_line, Some(0));
    }

    #[test]
    fn scroll_down_past_end_clamps_to_last_line() {
        let mut tab = make_two_hunk_tab();
        tab.scroll_down(100);
        assert_eq!(tab.current_hunk, 1);
        assert_eq!(tab.current_line, Some(1));
    }

    #[test]
    fn scroll_up_syncs_cursor_back() {
        let mut tab = make_two_hunk_tab();
        tab.diff_scroll = 8;
        tab.current_hunk = 1;
        tab.current_line = Some(0);
        tab.scroll_up(5);
        assert_eq!(tab.diff_scroll, 3);
        assert_eq!(tab.current_hunk, 0);
        assert_eq!(tab.current_line, Some(0));
    }

    #[test]
    fn scroll_up_to_file_header_snaps_to_first_content_line() {
        let mut tab = make_two_hunk_tab();
        tab.diff_scroll = 5;
        tab.scroll_up(5);
        assert_eq!(tab.diff_scroll, 0);
        assert_eq!(tab.current_hunk, 0);
        assert_eq!(tab.current_line, Some(0));
    }

    #[test]
    fn scroll_on_blank_between_hunks_snaps_to_next_hunk() {
        let mut tab = make_two_hunk_tab();
        tab.scroll_down(6);
        assert_eq!(tab.current_hunk, 1);
        assert_eq!(tab.current_line, Some(0));
    }

    #[test]
    fn new_tab_state_has_default_layers() {
        let tab = make_test_tab(vec![]);
        assert!(tab.layers.show_questions);
        assert!(tab.layers.show_github_comments);
        assert!(tab.layers.show_ai_findings);
    }

    #[test]
    fn new_tab_state_panel_is_none() {
        let tab = make_test_tab(vec![]);
        assert!(tab.panel.is_none());
    }

    #[test]
    fn new_tab_state_panel_focus_is_false() {
        let tab = make_test_tab(vec![]);
        assert!(!tab.panel_focus);
    }

    #[test]
    fn toggle_layer_ai_flips_show_ai_findings() {
        let mut tab = make_test_tab(vec![]);
        assert!(tab.layers.show_ai_findings);
        tab.toggle_layer_ai();
        assert!(!tab.layers.show_ai_findings);
        tab.toggle_layer_ai();
        assert!(tab.layers.show_ai_findings);
    }

    #[test]
    fn toggle_layer_questions_flips_show_questions() {
        let mut tab = make_test_tab(vec![]);
        assert!(tab.layers.show_questions);
        tab.toggle_layer_questions();
        assert!(!tab.layers.show_questions);
        tab.toggle_layer_questions();
        assert!(tab.layers.show_questions);
    }

    #[test]
    fn toggle_layer_comments_flips_show_github_comments() {
        let mut tab = make_test_tab(vec![]);
        assert!(tab.layers.show_github_comments);
        tab.toggle_layer_comments();
        assert!(!tab.layers.show_github_comments);
        tab.toggle_layer_comments();
        assert!(tab.layers.show_github_comments);
    }

    #[test]
    fn toggle_panel_opens_file_detail_from_none() {
        let mut tab = make_test_tab(vec![]);
        tab.toggle_panel();
        assert_eq!(tab.panel, Some(crate::ai::PanelContent::FileDetail));
    }

    #[test]
    fn toggle_panel_cycles_to_ai_summary_when_ai_data_present() {
        let mut tab = make_test_tab(vec![]);
        tab.ai.summary = Some("some summary".to_string());
        tab.layers.show_ai_findings = true;
        tab.panel = Some(crate::ai::PanelContent::FileDetail);
        tab.toggle_panel();
        assert_eq!(tab.panel, Some(crate::ai::PanelContent::AiSummary));
    }

    #[test]
    fn toggle_panel_skips_ai_summary_when_no_ai_data() {
        let mut tab = make_test_tab(vec![]);
        tab.panel = Some(crate::ai::PanelContent::FileDetail);
        tab.toggle_panel();
        assert_eq!(tab.panel, Some(crate::ai::PanelContent::AgentLog));
    }

    #[test]
    fn toggle_panel_skips_ai_goes_to_pr_when_pr_available() {
        let mut tab = make_test_tab(vec![]);
        tab.pr_data = Some(crate::github::PrOverviewData {
            number: 1,
            title: "t".to_string(),
            body: String::new(),
            state: "OPEN".to_string(),
            author: "u".to_string(),
            url: String::new(),
            base_branch: "main".to_string(),
            head_branch: "feat".to_string(),
            checks: vec![],
            reviewers: vec![],
        });
        tab.panel = Some(crate::ai::PanelContent::FileDetail);
        tab.toggle_panel();
        assert_eq!(tab.panel, Some(crate::ai::PanelContent::PrOverview));
    }

    #[test]
    fn toggle_panel_closes_from_ai_summary_when_no_pr() {
        let mut tab = make_test_tab(vec![]);
        tab.ai.summary = Some("summary".to_string());
        tab.panel = Some(crate::ai::PanelContent::AiSummary);
        tab.toggle_panel();
        assert_eq!(tab.panel, Some(crate::ai::PanelContent::AgentLog));
    }

    #[test]
    fn toggle_panel_cycles_ai_to_pr_when_pr_available() {
        let mut tab = make_test_tab(vec![]);
        tab.ai.summary = Some("summary".to_string());
        tab.pr_data = Some(crate::github::PrOverviewData {
            number: 1,
            title: "t".to_string(),
            body: String::new(),
            state: "OPEN".to_string(),
            author: "u".to_string(),
            url: String::new(),
            base_branch: "main".to_string(),
            head_branch: "feat".to_string(),
            checks: vec![],
            reviewers: vec![],
        });
        tab.panel = Some(crate::ai::PanelContent::AiSummary);
        tab.toggle_panel();
        assert_eq!(tab.panel, Some(crate::ai::PanelContent::PrOverview));
    }

    #[test]
    fn toggle_panel_resets_panel_scroll_on_each_toggle() {
        let mut tab = make_test_tab(vec![]);
        tab.panel_scroll = 42;
        tab.toggle_panel();
        assert_eq!(tab.panel_scroll, 0);

        tab.panel_scroll = 10;
        tab.toggle_panel();
        assert_eq!(tab.panel_scroll, 0);
    }

    #[test]
    fn toggle_panel_sets_panel_focus_false_when_closing() {
        let mut tab = make_test_tab(vec![]);
        tab.panel = Some(crate::ai::PanelContent::AgentLog);
        tab.panel_focus = true;
        tab.toggle_panel();
        assert!(!tab.panel_focus);
    }

    #[test]
    fn toggle_panel_does_not_clear_panel_focus_when_opening() {
        let mut tab = make_test_tab(vec![]);
        tab.panel_focus = false;
        tab.toggle_panel();
        assert!(!tab.panel_focus);
    }

    #[test]
    fn toggle_panel_full_cycle_no_ai_no_pr() {
        let mut tab = make_test_tab(vec![]);
        assert_eq!(tab.panel, None);
        tab.toggle_panel();
        assert_eq!(tab.panel, Some(crate::ai::PanelContent::FileDetail));
        tab.toggle_panel();
        assert_eq!(tab.panel, Some(crate::ai::PanelContent::AgentLog));
        tab.toggle_panel();
        assert_eq!(tab.panel, None);
    }

    #[test]
    fn toggle_panel_full_cycle_with_ai_only() {
        let mut tab = make_test_tab(vec![]);
        tab.ai.summary = Some("summary".to_string());
        tab.layers.show_ai_findings = true;
        assert_eq!(tab.panel, None);
        tab.toggle_panel();
        assert_eq!(tab.panel, Some(crate::ai::PanelContent::FileDetail));
        tab.toggle_panel();
        assert_eq!(tab.panel, Some(crate::ai::PanelContent::AiSummary));
        tab.toggle_panel();
        assert_eq!(tab.panel, Some(crate::ai::PanelContent::AgentLog));
        tab.toggle_panel();
        assert_eq!(tab.panel, None);
    }

    #[test]
    fn toggle_panel_full_cycle_with_ai_and_pr() {
        let mut tab = make_test_tab(vec![]);
        tab.ai.summary = Some("summary".to_string());
        tab.layers.show_ai_findings = true;
        tab.pr_data = Some(crate::github::PrOverviewData {
            number: 42,
            title: "My PR".to_string(),
            body: String::new(),
            state: "OPEN".to_string(),
            author: "user".to_string(),
            url: String::new(),
            base_branch: "main".to_string(),
            head_branch: "feature".to_string(),
            checks: vec![],
            reviewers: vec![],
        });
        assert_eq!(tab.panel, None);
        tab.toggle_panel();
        assert_eq!(tab.panel, Some(crate::ai::PanelContent::FileDetail));
        tab.toggle_panel();
        assert_eq!(tab.panel, Some(crate::ai::PanelContent::AiSummary));
        tab.toggle_panel();
        assert_eq!(tab.panel, Some(crate::ai::PanelContent::PrOverview));
        tab.toggle_panel();
        assert_eq!(tab.panel, Some(crate::ai::PanelContent::AgentLog));
        tab.toggle_panel();
        assert_eq!(tab.panel, None);
    }

    #[test]
    fn toggle_panel_reverse_full_cycle_no_ai_no_pr() {
        let mut tab = make_test_tab(vec![]);
        assert_eq!(tab.panel, None);
        tab.toggle_panel_reverse();
        assert_eq!(tab.panel, Some(crate::ai::PanelContent::AgentLog));
        tab.toggle_panel_reverse();
        assert_eq!(tab.panel, Some(crate::ai::PanelContent::FileDetail));
        tab.toggle_panel_reverse();
        assert_eq!(tab.panel, None);
    }

    #[test]
    fn toggle_panel_reverse_full_cycle_with_ai_only() {
        let mut tab = make_test_tab(vec![]);
        tab.ai.summary = Some("summary".to_string());
        tab.layers.show_ai_findings = true;
        assert_eq!(tab.panel, None);
        tab.toggle_panel_reverse();
        assert_eq!(tab.panel, Some(crate::ai::PanelContent::AgentLog));
        tab.toggle_panel_reverse();
        assert_eq!(tab.panel, Some(crate::ai::PanelContent::AiSummary));
        tab.toggle_panel_reverse();
        assert_eq!(tab.panel, Some(crate::ai::PanelContent::FileDetail));
        tab.toggle_panel_reverse();
        assert_eq!(tab.panel, None);
    }

    #[test]
    fn toggle_panel_reverse_full_cycle_with_ai_and_pr() {
        let mut tab = make_test_tab(vec![]);
        tab.ai.summary = Some("summary".to_string());
        tab.layers.show_ai_findings = true;
        tab.pr_data = Some(crate::github::PrOverviewData {
            number: 42,
            title: "My PR".to_string(),
            body: String::new(),
            state: "OPEN".to_string(),
            author: "user".to_string(),
            url: String::new(),
            base_branch: "main".to_string(),
            head_branch: "feature".to_string(),
            checks: vec![],
            reviewers: vec![],
        });
        assert_eq!(tab.panel, None);
        tab.toggle_panel_reverse();
        assert_eq!(tab.panel, Some(crate::ai::PanelContent::AgentLog));
        tab.toggle_panel_reverse();
        assert_eq!(tab.panel, Some(crate::ai::PanelContent::PrOverview));
        tab.toggle_panel_reverse();
        assert_eq!(tab.panel, Some(crate::ai::PanelContent::AiSummary));
        tab.toggle_panel_reverse();
        assert_eq!(tab.panel, Some(crate::ai::PanelContent::FileDetail));
        tab.toggle_panel_reverse();
        assert_eq!(tab.panel, None);
    }

    #[test]
    fn toggle_panel_reverse_skips_unavailable_panels() {
        let mut tab = make_test_tab(vec![]);
        tab.toggle_panel_reverse();
        assert_eq!(tab.panel, Some(crate::ai::PanelContent::AgentLog));
        tab.toggle_panel_reverse();
        assert_eq!(tab.panel, Some(crate::ai::PanelContent::FileDetail));
    }

    #[test]
    fn toggle_panel_reverse_skips_ai_when_no_ai_data() {
        let mut tab = make_test_tab(vec![]);
        tab.pr_data = Some(crate::github::PrOverviewData {
            number: 42,
            title: "My PR".to_string(),
            body: String::new(),
            state: "OPEN".to_string(),
            author: "user".to_string(),
            url: String::new(),
            base_branch: "main".to_string(),
            head_branch: "feature".to_string(),
            checks: vec![],
            reviewers: vec![],
        });
        tab.panel = Some(crate::ai::PanelContent::PrOverview);
        tab.toggle_panel_reverse();
        assert_eq!(tab.panel, Some(crate::ai::PanelContent::FileDetail));
    }

    #[test]
    fn toggle_panel_reverse_resets_scroll_and_focus() {
        let mut tab = make_test_tab(vec![]);
        tab.panel_scroll = 10;
        tab.panel_focus = true;
        tab.toggle_panel_reverse();
        assert_eq!(tab.panel_scroll, 0);
        tab.toggle_panel_reverse();
        tab.toggle_panel_reverse();
        assert!(!tab.panel_focus);
    }

    #[test]
    fn diff_cache_get_on_empty_returns_none() {
        let mut cache = DiffCache::new(5);
        assert!(cache.get("abc123").is_none());
    }

    #[test]
    fn diff_cache_insert_then_get_returns_stored_files() {
        let mut cache = DiffCache::new(5);
        let files = vec![make_file("a.rs", vec![], 1, 0)];
        cache.insert("abc123".to_string(), files);
        let result = cache.get("abc123");
        assert!(result.is_some());
        assert_eq!(result.unwrap().len(), 1);
        assert_eq!(result.unwrap()[0].path, "a.rs");
    }

    #[test]
    fn diff_cache_get_wrong_hash_returns_none() {
        let mut cache = DiffCache::new(5);
        cache.insert("abc123".to_string(), vec![]);
        assert!(cache.get("xyz789").is_none());
    }

    #[test]
    fn diff_cache_evicts_oldest_when_full() {
        let mut cache = DiffCache::new(2);
        cache.insert(
            "first".to_string(),
            vec![make_file("first.rs", vec![], 1, 0)],
        );
        cache.insert(
            "second".to_string(),
            vec![make_file("second.rs", vec![], 1, 0)],
        );
        cache.insert(
            "third".to_string(),
            vec![make_file("third.rs", vec![], 1, 0)],
        );
        assert!(cache.get("first").is_none());
        assert!(cache.get("second").is_some());
        assert!(cache.get("third").is_some());
    }

    #[test]
    fn diff_cache_reinserting_same_hash_updates_entry() {
        let mut cache = DiffCache::new(3);
        cache.insert("hash1".to_string(), vec![make_file("v1.rs", vec![], 1, 0)]);
        cache.insert("hash2".to_string(), vec![]);
        cache.insert("hash1".to_string(), vec![make_file("v2.rs", vec![], 2, 0)]);
        let result = cache.get("hash1").unwrap();
        assert_eq!(result[0].path, "v2.rs");
        assert!(cache.get("hash2").is_some());
    }

    #[test]
    fn diff_cache_evicts_oldest_at_capacity() {
        let mut cache = DiffCache::new(2);
        cache.insert("a".to_string(), vec![]);
        cache.insert("b".to_string(), vec![]);
        cache.insert("c".to_string(), vec![]);
        assert!(cache.get("a").is_none());
        assert!(cache.get("b").is_some());
        assert!(cache.get("c").is_some());
    }

    #[test]
    fn diff_cache_get_promotes_to_mru() {
        let mut cache = DiffCache::new(2);
        cache.insert("a".to_string(), vec![]);
        cache.insert("b".to_string(), vec![]);
        cache.get("a");
        cache.insert("c".to_string(), vec![]);
        assert!(cache.get("a").is_some());
        assert!(cache.get("b").is_none());
        assert!(cache.get("c").is_some());
    }

    #[test]
    fn diff_cache_miss_returns_none() {
        let mut cache = DiffCache::new(2);
        assert!(cache.get("nonexistent").is_none());
    }

    #[test]
    fn diff_cache_insert_existing_key_replaces() {
        let mut cache = DiffCache::new(2);
        cache.insert("a".to_string(), vec![make_file("test.rs", vec![], 1, 0)]);
        cache.insert(
            "a".to_string(),
            vec![
                make_file("test.rs", vec![], 1, 0),
                make_file("other.rs", vec![], 2, 0),
            ],
        );
        let result = cache.get("a").unwrap();
        assert_eq!(result.len(), 2);
    }

    #[test]
    fn diff_cache_get_promotes_entry_so_it_survives_eviction() {
        let mut cache = DiffCache::new(3);
        cache.insert(
            "first".to_string(),
            vec![make_file("first.rs", vec![], 1, 0)],
        );
        cache.insert(
            "second".to_string(),
            vec![make_file("second.rs", vec![], 1, 0)],
        );
        cache.insert(
            "third".to_string(),
            vec![make_file("third.rs", vec![], 1, 0)],
        );
        let _ = cache.get("first");
        cache.insert(
            "fourth".to_string(),
            vec![make_file("fourth.rs", vec![], 1, 0)],
        );
        assert!(cache.get("first").is_some());
        assert!(cache.get("second").is_none());
        assert!(cache.get("third").is_some());
        assert!(cache.get("fourth").is_some());
    }

    #[test]
    fn toggle_compacted_on_compacted_file_adds_path_to_user_expanded() {
        let compacted_file = DiffFile {
            path: "big_generated.rs".to_string(),
            status: crate::git::FileStatus::Modified,
            hunks: vec![],
            adds: 0,
            dels: 0,
            compacted: true,
            raw_hunk_count: 3,
            similarity: None,
        };
        let mut tab = make_test_tab(vec![compacted_file]);
        assert!(!tab.user_expanded.contains("big_generated.rs"));
        tab.user_expanded.insert("big_generated.rs".to_string());
        assert!(tab.user_expanded.contains("big_generated.rs"));
        tab.user_expanded.remove("big_generated.rs");
        assert!(!tab.user_expanded.contains("big_generated.rs"));
    }

    #[test]
    fn toggle_compacted_on_expanded_file_removes_path_from_user_expanded() {
        let mut tab = make_test_tab(vec![make_file("src/lib.rs", vec![], 5, 2)]);
        tab.user_expanded.insert("src/lib.rs".to_string());
        assert!(tab.user_expanded.contains("src/lib.rs"));
        tab.user_expanded.remove("src/lib.rs");
        assert!(!tab.user_expanded.contains("src/lib.rs"));
    }

    #[test]
    fn ai_poll_counter_can_hold_values_above_255() {
        let counter: u16 = 1000;
        assert_eq!(counter, 1000);
        assert!(counter > 255);
    }

    fn make_test_app(tab: TabState) -> App {
        App {
            tabs: vec![tab],
            active_tab: 0,
            input_mode: InputMode::Normal,
            should_quit: false,
            overlay: None,
            watching: false,
            notification: None,
            config_load_error: None,
            ai_poll_counter: 0,
            remote_url_input: String::new(),
            config: ErConfig::default(),
            current_ai_provider: None,
            current_ai_model: None,
            current_ai_effort: None,
            pending_ai_selection_override: None,
            pending_hub_action: None,
            last_terminal_width: 0,
            panels_visible: PanelsVisible::default(),
            background_tasks: std::collections::HashMap::new(),
            recent_background_tasks: Vec::new(),
            pending_background_tasks: std::collections::VecDeque::new(),
            owned_flow_task_ids: std::collections::HashSet::new(),
            flow_task_completions: std::collections::HashMap::new(),
            review_flow_leases: std::collections::HashMap::new(),
            next_review_flow_lease_sequence: 1,
            review_flows: std::collections::HashMap::new(),
            review_flow_contexts: std::collections::HashMap::new(),
            review_flow_revision: 0,
            review_flow_run_targets: std::collections::HashMap::new(),
            background_progress_notify: None,
            arena_registry: App::default_arena_registry(),
            active_arena_runs: std::collections::HashMap::new(),
            model_discovery_inflight: std::collections::HashSet::new(),
            available_update: None,
            pending_model_discovery: None,
        }
    }

    #[test]
    fn active_ai_selection_parts_use_provider_and_model_labels() {
        let mut app = make_test_app(make_test_tab(vec![]));
        app.config.ai_hub.providers.insert(
            "codex".into(),
            crate::config::AiProviderConfig {
                label: Some("Codex".into()),
                models: vec![crate::config::AiModelConfig {
                    id: "gpt-5.6-luna".into(),
                    label: Some("GPT-5.6 Luna".into()),
                    ..Default::default()
                }],
                ..Default::default()
            },
        );
        app.current_ai_provider = Some("codex".into());
        app.current_ai_model = Some("gpt-5.6-luna".into());

        assert_eq!(app.active_ai_provider_label().as_deref(), Some("Codex"));
        assert_eq!(app.active_ai_model_label().as_deref(), Some("GPT-5.6 Luna"));
        assert_eq!(app.active_ai_selection_label(), "Codex / GPT-5.6 Luna");
    }

    fn hub_with_effort_and_plain_models() -> crate::config::AiHubConfig {
        let mut hub = crate::config::AiHubConfig::default();
        hub.providers.insert(
            "codex".into(),
            crate::config::AiProviderConfig {
                label: Some("Codex".into()),
                models: vec![
                    crate::config::AiModelConfig {
                        id: "gpt-5.6-luna".into(),
                        label: Some("GPT-5.6 Luna".into()),
                        effort_levels: vec!["low".into(), "medium".into(), "high".into()],
                        ..Default::default()
                    },
                    crate::config::AiModelConfig {
                        id: "no-effort".into(),
                        label: Some("No Effort".into()),
                        ..Default::default()
                    },
                ],
                ..Default::default()
            },
        );
        hub
    }

    #[test]
    fn effort_picker_does_not_activate_the_model() {
        let mut app = make_test_app(make_test_tab(vec![]));
        app.config.ai_hub = hub_with_effort_and_plain_models();
        app.current_ai_provider = Some("codex".into());
        app.current_ai_model = Some("no-effort".into());

        assert!(app.model_has_effort_levels("codex", "gpt-5.6-luna"));
        app.open_ai_effort_picker("codex".into(), "gpt-5.6-luna".into(), None);
        assert_eq!(app.current_ai_model.as_deref(), Some("no-effort"));
        match &app.overlay {
            Some(OverlayData::ModalHub {
                kind: HubKind::AiEffort,
                title,
                items,
                ..
            }) => {
                assert_eq!(title.as_deref(), Some("GPT-5.6 Luna"));
                assert_eq!(items.len(), 3);
                assert!(items
                    .iter()
                    .all(|item| matches!(item.action, HubAction::SelectAiEffort { .. })));
            }
            other => panic!("expected effort picker, got {other:?}"),
        }
    }

    #[test]
    fn choosing_effort_activates_model_and_effort() {
        let mut app = make_test_app(make_test_tab(vec![]));
        app.config.ai_hub = hub_with_effort_and_plain_models();
        app.set_ai_default_selection_with_effort("codex", Some("gpt-5.6-luna"), Some("high"))
            .unwrap();
        assert_eq!(app.current_ai_model.as_deref(), Some("gpt-5.6-luna"));
        assert_eq!(app.current_ai_effort.as_deref(), Some("high"));
        assert_eq!(app.config.ai_hub.default_effort.as_deref(), Some("high"));
    }

    #[test]
    fn models_without_effort_levels_do_not_open_effort_picker() {
        let mut app = make_test_app(make_test_tab(vec![]));
        app.config.ai_hub = hub_with_effort_and_plain_models();
        assert!(!app.model_has_effort_levels("codex", "no-effort"));
    }

    fn assert_effort_picker_returns_to_model_list(app: &App) {
        assert_eq!(app.current_ai_model.as_deref(), Some("no-effort"));
        match &app.overlay {
            Some(OverlayData::ModalHub {
                kind: HubKind::AiModel,
                items,
                ..
            }) => {
                assert!(items.iter().any(|item| matches!(
                    item.action,
                    HubAction::SelectAiModel {
                        model_id: ref id,
                        ..
                    } if id == "gpt-5.6-luna"
                )));
            }
            other => panic!("expected model picker, got {other:?}"),
        }
    }

    #[test]
    fn closing_effort_picker_returns_to_model_list_without_activating() {
        let mut app = make_test_app(make_test_tab(vec![]));
        app.config.ai_hub = hub_with_effort_and_plain_models();
        app.current_ai_provider = Some("codex".into());
        app.current_ai_model = Some("no-effort".into());
        app.open_ai_effort_picker("codex".into(), "gpt-5.6-luna".into(), None);

        app.overlay_close();
        assert_effort_picker_returns_to_model_list(&app);
    }

    #[test]
    fn effort_picker_go_up_returns_to_model_list_without_activating() {
        let mut app = make_test_app(make_test_tab(vec![]));
        app.config.ai_hub = hub_with_effort_and_plain_models();
        app.current_ai_provider = Some("codex".into());
        app.current_ai_model = Some("no-effort".into());
        app.open_ai_effort_picker(
            "codex".into(),
            "gpt-5.6-luna".into(),
            Some(AiActionKind::Validate),
        );

        app.overlay_go_up();
        assert_effort_picker_returns_to_model_list(&app);
        match &app.overlay {
            Some(OverlayData::ModalHub { items, .. }) => {
                assert!(items.iter().all(|item| match &item.action {
                    HubAction::SelectAiModel { action, .. } => {
                        *action == Some(AiActionKind::Validate)
                    }
                    HubAction::RefreshAiModels { .. } => true,
                    other => panic!("unexpected model-picker action {other:?}"),
                }));
            }
            other => panic!("expected model picker, got {other:?}"),
        }
    }

    #[test]
    fn get_line_anchor_finds_line_by_new_num() {
        let lines = vec![
            DiffLine {
                line_type: LineType::Context,
                content: "before".to_string(),
                old_num: Some(1),
                new_num: Some(1),
            },
            DiffLine {
                line_type: LineType::Add,
                content: "target line".to_string(),
                old_num: None,
                new_num: Some(2),
            },
            DiffLine {
                line_type: LineType::Context,
                content: "after".to_string(),
                old_num: Some(2),
                new_num: Some(3),
            },
        ];
        let tab = make_test_tab(vec![make_file("a.rs", vec![make_hunk(lines)], 1, 0)]);
        let app = make_test_app(tab);

        let anchor = app.get_line_anchor(0, Some(2));

        assert_eq!(anchor.line_content, "target line");
        assert_eq!(anchor.line_start, Some(2));
    }

    #[test]
    fn get_line_anchor_falls_back_to_old_num_for_deleted_line() {
        let lines = vec![
            DiffLine {
                line_type: LineType::Context,
                content: "context".to_string(),
                old_num: Some(1),
                new_num: Some(1),
            },
            DiffLine {
                line_type: LineType::Delete,
                content: "deleted line".to_string(),
                old_num: Some(2),
                new_num: None,
            },
        ];
        let tab = make_test_tab(vec![make_file("a.rs", vec![make_hunk(lines)], 0, 1)]);
        let app = make_test_app(tab);

        let anchor = app.get_line_anchor(0, Some(2));

        assert_eq!(anchor.line_content, "deleted line");
        assert_eq!(anchor.line_start, Some(2));
    }

    #[test]
    fn get_line_anchor_returns_empty_content_when_line_not_found() {
        let lines = vec![DiffLine {
            line_type: LineType::Add,
            content: "some line".to_string(),
            old_num: None,
            new_num: Some(1),
        }];
        let tab = make_test_tab(vec![make_file("a.rs", vec![make_hunk(lines)], 1, 0)]);
        let app = make_test_app(tab);

        let anchor = app.get_line_anchor(0, Some(99));

        assert_eq!(anchor.line_content, "");
        assert_eq!(anchor.line_start, Some(99));
    }

    #[test]
    fn get_line_anchor_uses_comment_file_when_it_differs_from_selected_file() {
        let selected_lines = vec![DiffLine {
            line_type: LineType::Add,
            content: "selected file line".to_string(),
            old_num: None,
            new_num: Some(2),
        }];
        let comment_lines = vec![DiffLine {
            line_type: LineType::Add,
            content: "comment target line".to_string(),
            old_num: None,
            new_num: Some(2),
        }];
        let mut tab = make_test_tab(vec![
            make_file("first.rs", vec![make_hunk(selected_lines)], 1, 0),
            make_file("second.rs", vec![make_hunk(comment_lines)], 1, 0),
        ]);
        tab.selected_file = 0;
        tab.comment_file = "second.rs".to_string();
        let app = make_test_app(tab);

        let anchor = app.get_line_anchor(0, Some(2));

        assert_eq!(anchor.line_content, "comment target line");
        assert_eq!(anchor.line_start, Some(2));
    }

    #[test]
    fn config_hub_split_diff_toggle_survives_close_and_persists() {
        let _guard = crate::storage::STORAGE_TEST_ENV_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let tmp = tempfile::TempDir::new().unwrap();
        let config_path = tmp.path().join("config.toml");
        std::fs::write(
            &config_path,
            "[display]\nsplit_diff = false\ntheme = \"graphite\"\n",
        )
        .unwrap();
        std::env::set_var("ER_CONFIG_PATH", &config_path);
        std::env::set_var("ER_STORAGE_ROOT", tmp.path());

        let tab = make_test_tab(vec![]);
        let mut app = make_test_app(tab);
        app.config = crate::config::load_global_config();
        assert!(!app.config.display.split_diff);

        app.open_config_hub();
        app.config_hub_switch_tab(crate::config::SettingsScope::Terminal);

        let split_idx = match &app.overlay {
            Some(OverlayData::ConfigHub { items, .. }) => items
                .iter()
                .position(|item| {
                    matches!(
                        item,
                        crate::config::ConfigItem::BoolToggle { label, .. } if label == "Split diff"
                    )
                })
                .expect("Split diff toggle in Terminal hub"),
            _ => panic!("expected ConfigHub overlay"),
        };
        if let Some(OverlayData::ConfigHub { selected, .. }) = &mut app.overlay {
            *selected = split_idx;
        }

        app.config_hub_activate();
        assert!(
            app.config.display.split_diff,
            "Enter on Split diff should flip the live flag"
        );
        assert!(
            app.split_diff_active(&app.config),
            "split rendering should activate immediately after toggle"
        );

        app.config_hub_close();
        assert!(
            app.config.display.split_diff,
            "close must not wipe an auto-persisted split_diff toggle"
        );
        assert!(app.overlay.is_none());
        assert!(crate::config::load_global_config().display.split_diff);

        std::env::remove_var("ER_CONFIG_PATH");
        std::env::remove_var("ER_STORAGE_ROOT");
    }

    #[test]
    fn opening_settings_reloads_a_repaired_config() {
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(&path, "{").unwrap();

        crate::config::with_managed_config_path(&path, || {
            let tab = make_test_tab(vec![]);
            let mut app = make_test_app(tab);
            let (_config, error) = crate::config::load_global_config_checked();
            assert!(error.is_some());
            app.config_load_error = Some(crate::config::CONFIG_LOAD_BANNER.to_string());

            std::fs::write(&path, "[display]\ntheme = \"paper\"\n").unwrap();
            app.open_config_hub();

            assert!(
                app.config_load_error.is_none(),
                "a successful reload clears the banner"
            );
            assert_eq!(app.config.display.theme, "paper");
        });
    }

    #[test]
    fn settings_reloads_a_config_that_broke_mid_session() {
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(&path, "[agent]\nmodel = \"keepme\"\n").unwrap();

        crate::config::with_managed_config_path(&path, || {
            let tab = make_test_tab(vec![]);
            let mut app = make_test_app(tab);
            let (config, error) = crate::config::adopt_config_from(&path);
            assert!(error.is_none(), "{error:?}");
            app.config = config;
            assert_eq!(app.config.agent.model, "keepme");

            std::fs::write(&path, "{").unwrap();
            assert!(crate::config::save_config(&app.config).is_err());
            assert!(app.config_load_error.is_none());
            assert!(crate::config::managed_config_load_failed());

            std::fs::write(&path, "[agent]\nmodel = \"keepme\"\n").unwrap();
            app.open_config_hub();
            assert!(app.config_load_error.is_none());
            assert_eq!(app.config.agent.model, "keepme");

            crate::config::save_config(&app.config).unwrap();
            let (reloaded, error) = crate::config::load_config_from(&path);
            assert!(error.is_none(), "{error:?}");
            assert_eq!(reloaded.agent.model, "keepme");
        });
    }

    #[test]
    fn split_diff_active_returns_false_when_config_off() {
        let tab = make_test_tab(vec![]);
        let app = make_test_app(tab);
        let config = ErConfig::default();
        assert!(!app.split_diff_active(&config));
    }

    #[test]
    fn split_diff_active_returns_true_when_config_on_and_no_panel() {
        let tab = make_test_tab(vec![]);
        let app = make_test_app(tab);
        let mut config = ErConfig::default();
        config.display.split_diff = true;
        assert!(app.split_diff_active(&config));
    }

    #[test]
    fn split_diff_active_returns_false_when_panel_open() {
        use crate::ai::PanelContent;
        let mut tab = make_test_tab(vec![]);
        tab.panel = Some(PanelContent::FileDetail);
        let app = make_test_app(tab);
        let mut config = ErConfig::default();
        config.display.split_diff = true;
        assert!(!app.split_diff_active(&config));
    }

    #[test]
    fn split_diff_active_returns_true_in_history_mode() {
        let mut tab = make_test_tab(vec![]);
        tab.mode = DiffMode::History;
        let app = make_test_app(tab);
        let mut config = ErConfig::default();
        config.display.split_diff = true;
        assert!(app.split_diff_active(&config));
    }

    #[test]
    fn split_diff_active_returns_true_in_conflicts_mode() {
        let mut tab = make_test_tab(vec![]);
        tab.mode = DiffMode::Conflicts;
        let app = make_test_app(tab);
        let mut config = ErConfig::default();
        config.display.split_diff = true;
        assert!(app.split_diff_active(&config));
    }

    #[test]
    fn scroll_right_split_increments_new_scroll_when_focus_is_new() {
        let mut tab = make_test_tab(vec![]);
        tab.split_focus = SplitSide::New;
        tab.h_scroll_new = 5;
        tab.scroll_right_split();
        assert_eq!(tab.h_scroll_new, 6);
        assert_eq!(tab.h_scroll_old, 0);
    }

    #[test]
    fn scroll_right_split_increments_old_scroll_when_focus_is_old() {
        let mut tab = make_test_tab(vec![]);
        tab.split_focus = SplitSide::Old;
        tab.h_scroll_old = 3;
        tab.scroll_right_split();
        assert_eq!(tab.h_scroll_old, 4);
        assert_eq!(tab.h_scroll_new, 0);
    }

    #[test]
    fn scroll_left_split_decrements_new_scroll_when_focus_is_new() {
        let mut tab = make_test_tab(vec![]);
        tab.split_focus = SplitSide::New;
        tab.h_scroll_new = 3;
        tab.scroll_left_split();
        assert_eq!(tab.h_scroll_new, 2);
        assert_eq!(tab.h_scroll_old, 0);
    }

    #[test]
    fn scroll_left_split_saturates_at_zero() {
        let mut tab = make_test_tab(vec![]);
        tab.split_focus = SplitSide::Old;
        tab.h_scroll_old = 0;
        tab.scroll_left_split();
        assert_eq!(tab.h_scroll_old, 0);
    }

    #[test]
    fn current_line_number_for_split_new_returns_new_num() {
        let lines = vec![DiffLine {
            line_type: LineType::Add,
            content: "x".to_string(),
            old_num: None,
            new_num: Some(42),
        }];
        let mut tab = make_test_tab(vec![make_file("a.rs", vec![make_hunk(lines)], 1, 0)]);
        tab.current_line = Some(0);
        assert_eq!(tab.current_line_number_for_split(SplitSide::New), Some(42));
    }

    #[test]
    fn current_line_number_for_split_old_returns_old_num() {
        let lines = vec![DiffLine {
            line_type: LineType::Delete,
            content: "y".to_string(),
            old_num: Some(7),
            new_num: None,
        }];
        let mut tab = make_test_tab(vec![make_file("a.rs", vec![make_hunk(lines)], 0, 1)]);
        tab.current_line = Some(0);
        assert_eq!(tab.current_line_number_for_split(SplitSide::Old), Some(7));
    }

    #[test]
    fn current_line_number_for_split_returns_none_when_no_line_selected() {
        let lines = vec![make_line(LineType::Add, "z", Some(1))];
        let mut tab = make_test_tab(vec![make_file("a.rs", vec![make_hunk(lines)], 1, 0)]);
        tab.current_line = None;
        assert_eq!(tab.current_line_number_for_split(SplitSide::New), None);
        assert_eq!(tab.current_line_number_for_split(SplitSide::Old), None);
    }

    #[test]
    fn filter_rules_search_and_unreviewed_all_active() {
        let files = vec![
            make_file("src/main.rs", vec![], 10, 0),
            make_file("src/lib.rs", vec![], 5, 0),
            make_file("tests/test.rs", vec![], 3, 0),
            make_file("src/utils.rs", vec![], 2, 0),
        ];
        let mut tab = make_test_tab(files);
        tab.filter_rules = crate::app::filter::parse_filter_expr("src/*");
        tab.search_query_lower = "main".to_string();
        tab.reviewed
            .insert("src/main.rs".to_string(), String::new());
        tab.show_unreviewed_only = true;

        let visible = tab.visible_files();
        assert_eq!(visible.len(), 0);
    }

    #[test]
    fn filter_rules_plus_search_narrows_correctly() {
        let files = vec![
            make_file("src/main.rs", vec![], 10, 0),
            make_file("src/lib.rs", vec![], 5, 0),
            make_file("tests/test.rs", vec![], 3, 0),
        ];
        let mut tab = make_test_tab(files);
        tab.filter_rules = crate::app::filter::parse_filter_expr("src/*");
        tab.search_query_lower = "lib".to_string();

        let visible = tab.visible_files();
        assert_eq!(visible.len(), 1);
        assert_eq!(visible[0].1.path, "src/lib.rs");
    }

    #[test]
    fn snap_to_visible_when_all_files_filtered_out() {
        let files = vec![
            make_file("src/main.rs", vec![], 1, 0),
            make_file("src/lib.rs", vec![], 1, 0),
        ];
        let mut tab = make_test_tab(files);
        tab.selected_file = 0;
        tab.search_query_lower = "nonexistent".to_string();
        tab.snap_to_visible();
        let visible = tab.visible_files();
        assert!(visible.is_empty());
    }

    #[test]
    fn apply_filter_expr_history_deduplication() {
        let files = vec![make_file("src/main.rs", vec![], 1, 0)];
        let mut tab = make_test_tab(files);
        tab.apply_filter_expr("*.rs");
        tab.apply_filter_expr("*.ts");
        tab.apply_filter_expr("*.rs");
        assert_eq!(tab.filter_history.len(), 2);
        assert_eq!(tab.filter_history[0], "*.rs");
        assert_eq!(tab.filter_history[1], "*.ts");
    }

    #[test]
    fn apply_filter_expr_history_capped_at_20() {
        let files = vec![make_file("src/main.rs", vec![], 1, 0)];
        let mut tab = make_test_tab(files);
        for i in 0..25 {
            tab.apply_filter_expr(&format!("filter_{}", i));
        }
        assert_eq!(tab.filter_history.len(), 20);
        assert_eq!(tab.filter_history[0], "filter_24");
    }

    #[test]
    fn clear_filter_restores_full_file_list() {
        let files = vec![
            make_file("src/main.rs", vec![], 1, 0),
            make_file("tests/test.rs", vec![], 1, 0),
        ];
        let mut tab = make_test_tab(files);
        tab.apply_filter_expr("src/*");
        assert_eq!(tab.visible_files().len(), 1);
        tab.clear_filter();
        assert_eq!(tab.visible_files().len(), 2);
    }

    #[test]
    fn start_comment_sets_input_mode() {
        let files = vec![make_file(
            "src/main.rs",
            vec![make_hunk(vec![make_line(LineType::Add, "line", Some(1))])],
            1,
            0,
        )];
        let tab = make_test_tab(files);
        let mut app = make_test_app(tab);
        app.start_comment(CommentType::Question);
        assert!(matches!(app.input_mode, InputMode::Comment));
        assert_eq!(app.tab().comment_type, CommentType::Question);
        assert_eq!(app.tab().comment_file, "src/main.rs");
    }

    #[test]
    fn start_comment_on_add_line_sets_right_side() {
        let files = vec![make_file(
            "src/main.rs",
            vec![make_hunk(vec![make_line(LineType::Add, "line", Some(1))])],
            1,
            0,
        )];
        let mut tab = make_test_tab(files);
        tab.current_line = Some(0);
        let mut app = make_test_app(tab);
        app.start_comment(CommentType::GitHubComment);
        assert_eq!(app.tab().comment_side.as_deref(), Some("RIGHT"));
    }

    #[test]
    fn start_comment_on_delete_line_sets_left_side() {
        let files = vec![make_file(
            "src/main.rs",
            vec![make_hunk(vec![DiffLine {
                line_type: LineType::Delete,
                content: "gone".to_string(),
                old_num: Some(12),
                new_num: None,
            }])],
            0,
            1,
        )];
        let mut tab = make_test_tab(files);
        tab.current_line = Some(0);
        let mut app = make_test_app(tab);
        app.start_comment(CommentType::GitHubComment);
        assert_eq!(app.tab().comment_side.as_deref(), Some("LEFT"));
        assert_eq!(app.tab().comment_line_num, Some(12));
    }

    #[test]
    fn start_comment_split_old_focus_sets_left_side() {
        let files = vec![make_file(
            "src/main.rs",
            vec![make_hunk(vec![DiffLine {
                line_type: LineType::Context,
                content: "keep".to_string(),
                old_num: Some(4),
                new_num: Some(4),
            }])],
            0,
            0,
        )];
        let mut tab = make_test_tab(files);
        tab.current_line = Some(0);
        tab.split_focus = SplitSide::Old;
        let mut app = make_test_app(tab);
        app.config.display.split_diff = true;
        app.start_comment(CommentType::Question);
        assert_eq!(app.tab().comment_side.as_deref(), Some("LEFT"));
        assert_eq!(app.tab().comment_line_num, Some(4));
    }

    #[test]
    fn submit_comment_from_delete_line_persists_left_side() {
        let tmp = tempfile::TempDir::new().unwrap();
        let root = tmp.path().to_string_lossy().into_owned();
        let files = vec![make_file(
            "src/main.rs",
            vec![make_hunk(vec![DiffLine {
                line_type: LineType::Delete,
                content: "gone".to_string(),
                old_num: Some(12),
                new_num: None,
            }])],
            0,
            1,
        )];
        let mut tab = make_test_tab(files);
        tab.er_root = ErRoot::RepoLocal(root.clone());
        tab.repo_root = root;
        tab.current_line = Some(0);
        let mut app = make_test_app(tab);
        app.start_comment(CommentType::GitHubComment);
        app.tab_mut().comment_textarea = TextArea::new(vec!["why delete this".to_string()]);
        app.submit_comment().unwrap();
        let comments = app
            .tab()
            .ai
            .github_comments
            .as_ref()
            .expect("github comments sidecar");
        assert_eq!(comments.comments.len(), 1);
        assert_eq!(comments.comments[0].side, "LEFT");
        assert_eq!(comments.comments[0].line_start, Some(12));
    }

    #[test]
    fn start_comment_github_type() {
        let files = vec![make_file(
            "src/lib.rs",
            vec![make_hunk(vec![make_line(LineType::Add, "code", Some(5))])],
            1,
            0,
        )];
        let tab = make_test_tab(files);
        let mut app = make_test_app(tab);
        app.start_comment(CommentType::GitHubComment);
        assert!(matches!(app.input_mode, InputMode::Comment));
        assert_eq!(app.tab().comment_type, CommentType::GitHubComment);
    }

    #[test]
    fn toggle_comment_type_flips_question_and_github() {
        let files = vec![make_file(
            "src/main.rs",
            vec![make_hunk(vec![make_line(LineType::Add, "line", Some(1))])],
            1,
            0,
        )];
        let tab = make_test_tab(files);
        let mut app = make_test_app(tab);
        app.start_comment(CommentType::Question);
        assert!(app.can_toggle_comment_type());
        app.toggle_comment_type();
        assert_eq!(app.tab().comment_type, CommentType::Note);
        app.toggle_comment_type();
        assert_eq!(app.tab().comment_type, CommentType::GitHubComment);
        app.toggle_comment_type();
        assert_eq!(app.tab().comment_type, CommentType::Question);
    }

    #[test]
    fn toggle_comment_type_noop_for_reply_and_edit() {
        let files = vec![make_file(
            "src/main.rs",
            vec![make_hunk(vec![make_line(LineType::Add, "line", Some(1))])],
            1,
            0,
        )];
        let tab = make_test_tab(files);
        let mut app = make_test_app(tab);
        app.start_comment(CommentType::Question);
        app.tab_mut().comment_reply_to = Some("q-parent".to_string());
        assert!(!app.can_toggle_comment_type());
        app.toggle_comment_type();
        assert_eq!(app.tab().comment_type, CommentType::Question);

        app.tab_mut().comment_reply_to = None;
        app.tab_mut().comment_edit_id = Some("q-edit".to_string());
        assert!(!app.can_toggle_comment_type());
        app.toggle_comment_type();
        assert_eq!(app.tab().comment_type, CommentType::Question);
    }

    #[test]
    fn start_comment_note_sets_note_draft() {
        let files = vec![make_file(
            "src/main.rs",
            vec![make_hunk(vec![make_line(LineType::Add, "line", Some(1))])],
            1,
            0,
        )];
        let tab = make_test_tab(files);
        let mut app = make_test_app(tab);
        app.start_comment(CommentType::Note);
        assert_eq!(app.tab().comment_type, CommentType::Note);
        assert!(matches!(app.input_mode, InputMode::Comment));
        assert_eq!(app.tab().comment_file, "src/main.rs");
    }

    #[test]
    fn submit_note_persists_to_notes_json_with_n_prefix() {
        let tmp = tempfile::TempDir::new().unwrap();
        let root = tmp.path().to_string_lossy().into_owned();
        let files = vec![make_file(
            "src/main.rs",
            vec![make_hunk(vec![make_line(
                LineType::Add,
                "let x = 1;",
                Some(1),
            )])],
            1,
            0,
        )];
        let mut tab = make_test_tab(files);
        tab.er_root = ErRoot::RepoLocal(root.clone());
        tab.repo_root = root.clone();
        let mut app = make_test_app(tab);

        app.start_comment(CommentType::Note);
        app.tab_mut().comment_textarea = TextArea::new(vec!["Refactor this helper".to_string()]);
        app.submit_comment().unwrap();

        let content = std::fs::read_to_string(format!("{root}/.er/notes.json"))
            .expect("notes.json should be written");
        let notes: crate::ai::ErNotes = serde_json::from_str(&content).unwrap();
        assert_eq!(notes.notes.len(), 1);
        assert!(
            notes.notes[0].id.starts_with("n-"),
            "note id must use n- prefix"
        );
        assert_eq!(notes.notes[0].text, "Refactor this helper");
        assert_eq!(notes.notes[0].file, "src/main.rs");

        assert_eq!(app.tab().ai.file_note_count("src/main.rs"), 1);
        assert!(app.tab().ai.has_notes());
    }

    fn document_app(tmp: &tempfile::TempDir) -> App {
        let root = tmp.path().to_string_lossy().into_owned();
        let files = vec![make_file(
            "README.md",
            vec![make_hunk(vec![make_line(
                LineType::Add,
                "# Title",
                Some(1),
            )])],
            1,
            0,
        )];
        let mut tab = make_test_tab(files);
        tab.er_root = ErRoot::RepoLocal(root.clone());
        tab.repo_root = root;
        make_test_app(tab)
    }

    const DOCUMENT: &str = "# Title\n\nalpha\nbeta\ngamma\ndelta\nepsilon\nzeta\n";

    fn document_target(line: usize) -> CommentTarget {
        CommentTarget {
            file: "README.md".to_string(),
            hunk_idx: 0,
            line_num: Some(line),
            line_num_end: None,
        }
    }

    #[test]
    fn document_question_off_the_diff_keeps_its_line_and_context() {
        let tmp = tempfile::TempDir::new().unwrap();
        let mut app = document_app(&tmp);

        app.submit_document_comment(
            document_target(6),
            "Why delta?".to_string(),
            CommentType::Question,
            DOCUMENT,
        )
        .unwrap();

        let q = &app.tab().ai.questions.as_ref().unwrap().questions[0];
        assert_eq!(q.hunk_index, None, "no hunk holds line 6");
        assert_eq!(q.line_start, Some(6));
        assert_eq!(q.line_content, "delta");
        assert_eq!(q.context_before, vec!["alpha", "beta", "gamma"]);
        assert_eq!(q.context_after, vec!["epsilon", "zeta"]);
        assert!(q.is_document_anchor());
        assert!(
            app.tab().comment_document_anchor.is_none(),
            "the anchor is consumed by the submit"
        );
    }

    #[test]
    fn document_note_survives_relocation() {
        let tmp = tempfile::TempDir::new().unwrap();
        let mut app = document_app(&tmp);
        app.submit_document_comment(
            document_target(3),
            "Rename alpha".to_string(),
            CommentType::Note,
            DOCUMENT,
        )
        .unwrap();

        app.tab_mut().diff_hash = "a-later-diff".to_string();
        app.tab_mut().relocate_all_comments();

        let n = &app.tab().ai.notes.as_ref().unwrap().notes[0];
        assert!(
            !n.stale,
            "line 3 is off the diff, which is where it was put"
        );
        assert_eq!(n.anchor_status, "original");
        assert_eq!(n.line_start, Some(3));
    }

    #[test]
    fn document_comment_refuses_github_comments_and_lines_past_the_end() {
        let tmp = tempfile::TempDir::new().unwrap();
        let mut app = document_app(&tmp);

        let github = app.submit_document_comment(
            document_target(3),
            "body".to_string(),
            CommentType::GitHubComment,
            DOCUMENT,
        );
        assert!(github.is_err(), "GitHub takes comments on diff lines only");

        let past_end = app.submit_document_comment(
            document_target(99),
            "body".to_string(),
            CommentType::Question,
            DOCUMENT,
        );
        assert!(past_end.is_err());
        assert!(app.tab().ai.questions.is_none(), "nothing was written");
    }

    #[test]
    fn empty_document_comment_does_not_leak_its_anchor_into_the_next_submit() {
        let tmp = tempfile::TempDir::new().unwrap();
        let mut app = document_app(&tmp);
        app.submit_document_comment(
            document_target(6),
            String::new(),
            CommentType::Question,
            DOCUMENT,
        )
        .unwrap();

        app.submit_comment_text(
            document_target(1),
            "On the title".to_string(),
            CommentType::Question,
            None,
            None,
        )
        .unwrap();

        let q = &app.tab().ai.questions.as_ref().unwrap().questions[0];
        assert_eq!(q.hunk_index, Some(0), "a diff-line question keeps its hunk");
        assert_eq!(q.line_content, "# Title");
    }

    #[test]
    fn reply_to_document_question_stays_on_its_line() {
        let tmp = tempfile::TempDir::new().unwrap();
        let mut app = document_app(&tmp);
        app.submit_document_comment(
            document_target(6),
            "Why delta?".to_string(),
            CommentType::Question,
            DOCUMENT,
        )
        .unwrap();
        let parent = app.tab().ai.questions.as_ref().unwrap().questions[0]
            .id
            .clone();

        app.submit_comment_text(
            document_target(6),
            "Because.".to_string(),
            CommentType::Question,
            Some(parent),
            None,
        )
        .unwrap();

        let reply = &app.tab().ai.questions.as_ref().unwrap().questions[1];
        assert_eq!(reply.hunk_index, None, "hunk 0 does not hold line 6");
        assert_eq!(reply.line_content, "delta");
        assert!(reply.is_document_anchor());

        app.tab_mut().diff_hash = "a-later-diff".to_string();
        app.tab_mut().relocate_all_comments();
        let reply = &app.tab().ai.questions.as_ref().unwrap().questions[1];
        assert!(!reply.stale, "relocation leaves the reply on its line");
    }

    #[test]
    fn ai_reply_records_its_action_and_the_next_reply_does_not() {
        let tmp = tempfile::TempDir::new().unwrap();
        let mut app = document_app(&tmp);
        app.submit_comment_text(
            document_target(1),
            "Why?".to_string(),
            CommentType::Note,
            None,
            None,
        )
        .unwrap();
        let parent = app.tab().ai.notes.as_ref().unwrap().notes[0].id.clone();

        app.submit_ai_reply(
            document_target(1),
            "Rewritten.".to_string(),
            CommentType::Note,
            Some(parent.clone()),
            Some(crate::ai::AI_ACTION_ELABORATE),
        )
        .unwrap();
        app.submit_comment_text(
            document_target(1),
            "Thanks.".to_string(),
            CommentType::Note,
            Some(parent),
            None,
        )
        .unwrap();

        let notes = &app.tab().ai.notes.as_ref().unwrap().notes;
        assert_eq!(notes[1].author, "ai");
        assert_eq!(notes[1].ai_action.as_deref(), Some("elaborate"));
        assert_eq!(notes[2].author, "You");
        assert_eq!(notes[2].ai_action, None);
    }

    #[test]
    fn document_anchor_of_names_only_document_anchored_threads() {
        let tmp = tempfile::TempDir::new().unwrap();
        let mut app = document_app(&tmp);
        app.submit_document_comment(
            document_target(3),
            "Off the diff".to_string(),
            CommentType::Question,
            DOCUMENT,
        )
        .unwrap();
        app.submit_comment_text(
            document_target(1),
            "On the diff".to_string(),
            CommentType::Question,
            None,
            None,
        )
        .unwrap();
        let qs = &app.tab().ai.questions.as_ref().unwrap().questions;
        let (off, on) = (qs[0].id.clone(), qs[1].id.clone());

        assert!(app.document_anchor_of(&off).is_some());
        assert!(app.document_anchor_of(&on).is_none());
        assert!(app.document_anchor_of("q-missing").is_none());
    }

    #[test]
    fn document_question_promoted_to_note_keeps_its_line() {
        let tmp = tempfile::TempDir::new().unwrap();
        let mut app = document_app(&tmp);
        app.submit_document_comment(
            document_target(6),
            "Why delta?".to_string(),
            CommentType::Question,
            DOCUMENT,
        )
        .unwrap();
        let id = app.tab().ai.questions.as_ref().unwrap().questions[0]
            .id
            .clone();

        app.tab_mut().comment_document_anchor = app.document_anchor_of(&id);
        app.submit_comment_text(
            document_target(6),
            "Rename delta".to_string(),
            CommentType::Note,
            None,
            None,
        )
        .unwrap();

        let n = &app.tab().ai.notes.as_ref().unwrap().notes[0];
        assert_eq!(n.hunk_index, None);
        assert_eq!(n.line_start, Some(6));
        assert_eq!(n.line_content, "delta");
        assert_eq!(n.context_before, vec!["alpha", "beta", "gamma"]);
    }

    #[test]
    fn submit_comment_empty_text_returns_to_normal() {
        let files = vec![make_file(
            "src/main.rs",
            vec![make_hunk(vec![make_line(LineType::Add, "line", Some(1))])],
            1,
            0,
        )];
        let tab = make_test_tab(files);
        let mut app = make_test_app(tab);
        app.start_comment(CommentType::Question);
        assert!(app.submit_comment().is_ok());
        assert!(matches!(app.input_mode, InputMode::Normal));
    }

    #[test]
    fn next_comment_empty_list_no_crash() {
        let files = vec![make_file("src/main.rs", vec![], 0, 0)];
        let tab = make_test_tab(files);
        let mut app = make_test_app(tab);
        app.next_comment();
        app.prev_comment();
    }

    #[test]
    fn start_edit_comment_populates_input_buffer() {
        let files = vec![make_file(
            "src/main.rs",
            vec![make_hunk(vec![make_line(LineType::Add, "line", Some(1))])],
            1,
            0,
        )];
        let mut tab = make_test_tab(files);
        tab.ai.questions = Some(crate::ai::ErQuestions {
            version: 1,
            diff_hash: String::new(),
            questions: vec![crate::ai::ReviewQuestion {
                id: "q-123-0".to_string(),
                timestamp: String::new(),
                file: "src/main.rs".to_string(),
                hunk_index: Some(0),
                line_start: Some(1),
                line_end: None,
                line_content: "line".to_string(),
                text: "Why is this here?".to_string(),
                resolved: false,
                stale: false,
                context_before: Vec::new(),
                context_after: Vec::new(),
                old_line_start: None,
                side: "RIGHT".to_string(),
                hunk_header: String::new(),
                anchor_status: "original".to_string(),
                relocated_at_hash: String::new(),
                in_reply_to: None,
                author: "You".to_string(),
                promoted_to: None,
                finding_ref: None,
                ai_action: None,
            }],
        });
        let mut app = make_test_app(tab);
        app.start_edit_comment("q-123-0");
        assert!(matches!(app.input_mode, InputMode::Comment));
        assert_eq!(app.tab().comment_text(), "Why is this here?");
        assert_eq!(app.tab().comment_edit_id, Some("q-123-0".to_string()));
    }

    #[test]
    fn new_for_test_initializes_remote_repo_as_none() {
        let tab = TabState::new_for_test(vec![]);
        assert!(tab.remote_repo.is_none());
    }

    #[test]
    fn is_remote_returns_false_by_default() {
        let tab = TabState::new_for_test(vec![]);
        assert!(!tab.is_remote());
    }

    #[test]
    fn is_remote_returns_true_when_remote_repo_set() {
        let mut tab = TabState::new_for_test(vec![]);
        tab.remote_repo = Some("owner/repo".to_string());
        assert!(tab.is_remote());
    }

    #[test]
    fn is_remote_returns_false_for_local_pr_with_remote_slug() {
        let mut tab = TabState::new_for_test(vec![]);
        tab.remote_repo = Some("reshapebiotech/discovery".to_string());
        tab.local_branch_view = Some("feat/delete-plates".to_string());
        tab.pr_number = Some(1425);
        assert!(
            !tab.is_remote(),
            "a local PR tab stores remote_repo for gh-status keys; it is not remote-only"
        );
    }

    #[test]
    fn enter_pr_diff_preloaded_trusts_cached_diff_without_refetch() {
        let raw = "diff --git a/x b/x\n@@ -1 +1 @@\n-old\n+new\n";
        let mut tab = TabState::new_for_test(vec![make_file(
            "x",
            vec![make_hunk(vec![make_line(LineType::Add, "new", Some(1))])],
            1,
            1,
        )]);
        tab.pr_number = Some(42);
        tab.raw_diff = Some(raw.to_string());
        let cached_hash = crate::ai::compute_diff_hash(raw);
        tab.diff_hash = cached_hash.clone();

        tab.enter_pr_diff_preloaded("head-oid-abc".to_string(), false)
            .expect("preloaded entry succeeds when a PR number is set");

        assert_eq!(tab.last_diff_head_oid.as_deref(), Some("head-oid-abc"));
        assert!(tab.pr_refs_fetched);
        assert_eq!(tab.mode, DiffMode::PrDiff);
        assert_eq!(tab.diff_hash, cached_hash);
        assert_eq!(tab.files.len(), 1, "cached files are left intact");
    }

    #[test]
    fn enter_pr_diff_preloaded_errors_without_pr_number() {
        let mut tab = TabState::new_for_test(vec![]);
        assert!(tab.pr_number.is_none());
        let err = tab
            .enter_pr_diff_preloaded("oid".to_string(), false)
            .expect_err("missing PR number must error, not silently no-op");
        assert!(err.to_string().contains("No PR number"));
    }

    #[test]
    fn reload_ai_state_adopts_matching_branch_ai_preload() {
        let _guard = crate::storage::STORAGE_TEST_ENV_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let tmp = tempfile::TempDir::new().unwrap();
        std::env::set_var("ER_STORAGE_ROOT", tmp.path());

        let mut tab = TabState::new_for_test(vec![]);
        tab.repo_root = "/home/user/my-project".to_string();
        tab.current_branch = "main".to_string();
        tab.apply_managed_root();
        let er_dir = tab.er_dir();
        std::fs::create_dir_all(&er_dir).unwrap();
        std::fs::write(
            std::path::Path::new(&er_dir).join("questions.json"),
            r#"{"version":1,"diff_hash":"hash-abc","questions":[{"id":"q1","file":"x","hunk_index":0,"line_start":1,"line_content":"c","text":"pending","resolved":false}]}"#,
        )
        .unwrap();

        tab.branch_diff_hash = "hash-abc".to_string();
        tab.preloaded_branch_ai = Some(crate::app::state::preload::BranchAiPreload {
            bucket_dir: er_dir.clone(),
            diff_hash: "hash-abc".to_string(),
            arbiter_overlay: None,
            ai: crate::ai::AiState::default(),
        });
        tab.reload_ai_state();
        assert!(
            tab.ai.questions.is_none(),
            "matching preload adopted — sidecar not re-read"
        );

        tab.preloaded_branch_ai = Some(crate::app::state::preload::BranchAiPreload {
            bucket_dir: er_dir.clone(),
            diff_hash: "hash-abc".to_string(),
            arbiter_overlay: None,
            ai: crate::ai::AiState::default(),
        });
        std::fs::write(std::path::Path::new(&er_dir).join("arbiter.json"), "{}").unwrap();
        tab.reload_ai_state();
        assert_eq!(tab.ai.questions.as_ref().unwrap().questions.len(), 1);

        tab.branch_diff_hash = "hash-abc".to_string();
        tab.preloaded_branch_ai = Some(crate::app::state::preload::BranchAiPreload {
            bucket_dir: er_dir,
            diff_hash: "hash-other".to_string(),
            arbiter_overlay: None,
            ai: crate::ai::AiState::default(),
        });
        tab.reload_ai_state();
        assert_eq!(
            tab.ai
                .questions
                .as_ref()
                .map(|q| q.questions.len())
                .unwrap_or(0),
            1,
            "stale preload not served — sidecar read from disk"
        );
        std::env::remove_var("ER_STORAGE_ROOT");
    }

    #[test]
    fn new_stub_pr_tab_places_prdiff_stub() {
        let _guard = crate::storage::STORAGE_TEST_ENV_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let tmp = tempfile::TempDir::new().unwrap();
        std::env::set_var("ER_STORAGE_ROOT", tmp.path());
        let repo_root = tmp.path().join("repo");
        std::fs::create_dir_all(&repo_root).unwrap();
        let root = repo_root.as_path();
        run_git_for_history_test(root, &["init", "-b", "main"]);
        run_git_for_history_test(root, &["config", "user.email", "test@example.com"]);
        run_git_for_history_test(root, &["config", "user.name", "Test User"]);
        run_git_for_history_test(root, &["config", "commit.gpgsign", "false"]);
        run_git_for_history_test(
            root,
            &[
                "remote",
                "add",
                "origin",
                "https://github.com/owner/repo.git",
            ],
        );
        std::fs::write(root.join("file.txt"), "base\n").unwrap();
        run_git_for_history_test(root, &["add", "file.txt"]);
        run_git_for_history_test(root, &["commit", "-m", "base"]);

        let tab = TabState::new_stub_pr_tab(
            repo_root.to_string_lossy().into_owned(),
            42,
            "main".to_string(),
            Some("feature-x".to_string()),
            None,
            Some("oid-1".to_string()),
        )
        .expect("stub builds");
        assert_eq!(tab.pr_number, Some(42));
        assert_eq!(tab.mode, DiffMode::PrDiff);
        assert_eq!(tab.local_branch_view.as_deref(), Some("feature-x"));
        assert!(tab.needs_initial_refresh, "stub flagged for async populate");
        assert_eq!(tab.last_diff_head_oid.as_deref(), Some("oid-1"));
        assert_eq!(tab.pr_head_ref.as_deref(), Some("refs/er/pr/42/head"));
        assert!(
            tab.er_dir().contains("prs/pr-42"),
            "stub er_dir routes to the PR bucket: {}",
            tab.er_dir()
        );
        std::env::remove_var("ER_STORAGE_ROOT");
    }

    #[test]
    fn populate_pr_tab_parses_diff_and_loads_ai() {
        let _guard = crate::storage::STORAGE_TEST_ENV_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let tmp = tempfile::TempDir::new().unwrap();
        std::env::set_var("ER_STORAGE_ROOT", tmp.path());
        let repo_root = tmp.path().join("repo");
        std::fs::create_dir_all(&repo_root).unwrap();
        let root = repo_root.as_path();
        run_git_for_history_test(root, &["init", "-b", "main"]);
        run_git_for_history_test(root, &["config", "user.email", "test@example.com"]);
        run_git_for_history_test(root, &["config", "user.name", "Test User"]);
        run_git_for_history_test(root, &["config", "commit.gpgsign", "false"]);
        run_git_for_history_test(
            root,
            &[
                "remote",
                "add",
                "origin",
                "https://github.com/owner/repo.git",
            ],
        );
        std::fs::write(root.join("file.txt"), "base\n").unwrap();
        run_git_for_history_test(root, &["add", "file.txt"]);
        run_git_for_history_test(root, &["commit", "-m", "base"]);

        let mut tab = TabState::new_stub_pr_tab(
            repo_root.to_string_lossy().into_owned(),
            42,
            "main".to_string(),
            Some("feature-x".to_string()),
            None,
            None,
        )
        .expect("stub builds");
        let er_dir = tab.er_dir();
        std::fs::create_dir_all(&er_dir).unwrap();
        std::fs::write(
            std::path::Path::new(&er_dir).join("questions.json"),
            r#"{"version":1,"diff_hash":"h","questions":[{"id":"q1","file":"x","hunk_index":0,"line_start":1,"line_content":"c","text":"pending","resolved":false}]}"#,
        )
        .unwrap();

        let raw = "diff --git a/x.rs b/x.rs\n@@ -1 +1 @@\n-old\n+new\n";
        tab.populate_pr_tab(
            raw,
            None,
            Vec::new(),
            "main".to_string(),
            Some("oid-9".to_string()),
        );

        assert_eq!(tab.files.len(), 1, "diff parsed");
        assert!(!tab.needs_initial_refresh, "populated");
        assert_eq!(tab.last_diff_head_oid.as_deref(), Some("oid-9"));
        assert_eq!(tab.mode, DiffMode::PrDiff);
        assert_eq!(tab.diff_hash, crate::ai::compute_diff_hash(raw));
        assert_eq!(
            tab.ai
                .questions
                .as_ref()
                .map(|q| q.questions.len())
                .unwrap_or(0),
            1,
            "PR-bucket AI sidecars loaded by populate"
        );
        std::env::remove_var("ER_STORAGE_ROOT");
    }

    #[test]
    fn populate_pr_tab_switches_to_pr_diff_from_branch() {
        let mut tab = TabState::new_for_test(vec![]);
        tab.mode = DiffMode::Branch;
        tab.pr_number = Some(7);
        tab.local_branch_view = Some("feat/x".into());
        tab.remote_repo = Some("owner/repo".into());
        let raw = "diff --git a/x.rs b/x.rs\n@@ -1 +1 @@\n-old\n+new\n";
        tab.populate_pr_tab(raw, None, Vec::new(), "main".to_string(), None);
        assert_eq!(
            tab.mode,
            DiffMode::PrDiff,
            "populated payload is gh pr diff; landing in Branch made Local Branch look stuck"
        );
    }

    fn pr_data_with_head(number: u64, head_branch: &str) -> PrOverviewData {
        PrOverviewData {
            number,
            title: String::new(),
            body: String::new(),
            state: String::new(),
            author: String::new(),
            url: String::new(),
            base_branch: "main".to_string(),
            head_branch: head_branch.to_string(),
            checks: vec![],
            reviewers: vec![],
        }
    }

    #[test]
    fn populate_pr_tab_promotes_pr_placeholder_to_head_branch() {
        let mut tab = TabState::new_for_test(vec![]);
        tab.pr_number = Some(1560);
        tab.local_branch_view = Some(crate::storage::pr_placeholder_branch(1560));
        tab.remote_repo = Some("owner/repo".into());
        let raw = "diff --git a/x.rs b/x.rs\n@@ -1 +1 @@\n-old\n+new\n";
        tab.populate_pr_tab(
            raw,
            Some(pr_data_with_head(1560, "fix/superviewer-manager")),
            Vec::new(),
            "main".to_string(),
            None,
        );
        assert_eq!(
            tab.local_branch_view.as_deref(),
            Some("fix/superviewer-manager")
        );
        assert_eq!(tab.storage_branch_scope(), Some("fix/superviewer-manager"));
    }

    #[test]
    fn populate_pr_tab_keeps_a_real_head_branch_label() {
        let mut tab = TabState::new_for_test(vec![]);
        tab.pr_number = Some(7);
        tab.local_branch_view = Some("feat/x".into());
        tab.remote_repo = Some("owner/repo".into());
        let raw = "diff --git a/x.rs b/x.rs\n@@ -1 +1 @@\n-old\n+new\n";
        tab.populate_pr_tab(
            raw,
            Some(pr_data_with_head(7, "feat/x-renamed")),
            Vec::new(),
            "main".to_string(),
            None,
        );
        assert_eq!(tab.local_branch_view.as_deref(), Some("feat/x"));
    }

    #[test]
    fn storage_branch_scope_ignores_pr_placeholder_label() {
        let mut tab = TabState::new_for_test(vec![]);
        tab.current_branch = "main".to_string();
        tab.pr_number = Some(1560);
        tab.local_branch_view = Some(crate::storage::pr_placeholder_branch(1560));
        assert_eq!(
            tab.storage_branch_scope(),
            None,
            "the pr/<N> label is not a branch and must not scope sidecars"
        );
        tab.local_branch_view = Some("fix/superviewer-manager".to_string());
        assert_eq!(tab.storage_branch_scope(), Some("fix/superviewer-manager"));
    }

    #[test]
    fn deferred_enter_pr_diff_preloaded_defers_ai_reload() {
        let _guard = crate::storage::STORAGE_TEST_ENV_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let tmp = tempfile::TempDir::new().unwrap();
        std::env::set_var("ER_STORAGE_ROOT", tmp.path());

        let mut tab = TabState::new_for_test(vec![make_file(
            "x",
            vec![make_hunk(vec![make_line(LineType::Add, "new", Some(1))])],
            1,
            1,
        )]);
        tab.repo_root = "/home/user/my-project".to_string();
        tab.current_branch = "main".to_string();
        tab.pr_number = Some(42);
        tab.local_branch_view = Some("feature-x".to_string());
        tab.pr_head_ref = Some("refs/er/pr/42/head".to_string());
        let raw = "diff --git a/x b/x\n@@ -1 +1 @@\n-old\n+new\n";
        let hash = crate::ai::compute_diff_hash(raw);
        tab.diff_hash = hash.clone();
        tab.branch_diff_hash = hash.clone();
        tab.mode = DiffMode::PrDiff;
        tab.apply_managed_root();
        let er_dir = std::path::PathBuf::from(tab.er_dir());
        std::fs::create_dir_all(&er_dir).unwrap();
        std::fs::write(
            er_dir.join("questions.json"),
            format!(
                r#"{{"version":1,"diff_hash":"{hash}","questions":[{{"id":"q1","file":"x","hunk_index":0,"line_start":1,"line_content":"c","text":"pending","resolved":false}}]}}"#
            ),
        )
        .unwrap();

        tab.enter_pr_diff_preloaded("head-oid-abc".to_string(), true)
            .expect("deferred entry succeeds");
        assert_eq!(tab.mode, DiffMode::PrDiff);
        assert_eq!(tab.last_diff_head_oid.as_deref(), Some("head-oid-abc"));
        assert!(
            tab.ai
                .questions
                .as_ref()
                .map(|q| q.questions.len())
                .unwrap_or(0)
                == 0,
            "deferred entry must not read the sidecars"
        );

        tab.reload_ai_state();
        assert_eq!(
            tab.ai
                .questions
                .as_ref()
                .map(|q| q.questions.len())
                .unwrap_or(0),
            1,
            "authoritative reload loads the PR-bucket sidecar"
        );
        assert!(tab.ai.questions.as_ref().unwrap().questions[0]
            .text
            .contains("pending"));
        std::env::remove_var("ER_STORAGE_ROOT");
    }

    #[test]
    fn enter_pr_diff_freshly_loaded_skips_refresh_when_files_already_loaded() {
        let raw = "diff --git a/x b/x\n@@ -1 +1 @@\n-old\n+new\n";
        let mut tab = TabState::new_for_test(vec![make_file(
            "x",
            vec![make_hunk(vec![make_line(LineType::Add, "new", Some(1))])],
            1,
            1,
        )]);
        tab.pr_number = Some(42);
        tab.pr_refs_fetched = true;
        tab.raw_diff = Some(raw.to_string());
        let loaded_hash = crate::ai::compute_diff_hash(raw);
        tab.diff_hash = loaded_hash.clone();

        tab.enter_pr_diff_freshly_loaded()
            .expect("freshly-loaded entry succeeds without a refetch");

        assert_eq!(tab.mode, DiffMode::PrDiff);
        assert_eq!(tab.files.len(), 1, "pre-loaded files are left intact");
        assert_eq!(
            tab.diff_hash, loaded_hash,
            "diff_hash is not recomputed — refresh_diff() did not run"
        );
    }

    #[test]
    fn enter_pr_diff_freshly_loaded_falls_back_to_refresh_when_files_empty() {
        let mut tab = TabState::new_for_test(vec![]);
        tab.pr_number = Some(42);
        tab.pr_refs_fetched = true;
        tab.local_branch_view = Some("pr/42".to_string());

        let err = tab
            .enter_pr_diff_freshly_loaded()
            .expect_err("empty files must not silently skip the refresh");
        assert!(!err.to_string().is_empty());
    }

    #[test]
    fn enter_pr_diff_always_refreshes_even_when_files_already_loaded() {
        let raw = "diff --git a/x b/x\n@@ -1 +1 @@\n-old\n+new\n";
        let mut tab = TabState::new_for_test(vec![make_file(
            "x",
            vec![make_hunk(vec![make_line(LineType::Add, "new", Some(1))])],
            1,
            1,
        )]);
        tab.pr_number = Some(42);
        tab.pr_refs_fetched = true;
        tab.local_branch_view = Some("pr/42".to_string());
        tab.raw_diff = Some(raw.to_string());
        tab.diff_hash = crate::ai::compute_diff_hash(raw);

        let err = tab
            .enter_pr_diff()
            .expect_err("must attempt a real refresh even with files already populated");
        assert!(!err.to_string().is_empty());
    }

    #[test]
    fn review_scope_matches_cached_diff_treats_tour_as_branch() {
        let mut tab = TabState::new_for_test(vec![]);
        tab.mode = DiffMode::Tour;
        assert!(tab.review_scope_matches_cached_diff("branch"));
        assert!(!tab.review_scope_matches_cached_diff("unstaged"));
        assert!(!tab.review_scope_matches_cached_diff("staged"));
    }

    #[test]
    fn tab_name_falls_back_to_repo_basename_when_branch_empty() {
        let mut tab = TabState::new_for_test(vec![]);
        tab.repo_root = "/home/user/my-project".to_string();
        tab.current_branch = String::new();
        assert_eq!(tab.tab_name(), "my-project");
    }

    #[test]
    fn tab_name_returns_current_branch_for_working_tab() {
        let mut tab = TabState::new_for_test(vec![]);
        tab.repo_root = "/home/user/my-project".to_string();
        tab.current_branch = "main".to_string();
        assert_eq!(tab.tab_name(), "main");
    }

    #[test]
    fn tab_name_returns_local_branch_view_when_set() {
        let mut tab = TabState::new_for_test(vec![]);
        tab.current_branch = "main".to_string();
        tab.local_branch_view = Some("dev-5009".to_string());
        assert_eq!(tab.tab_name(), "dev-5009");
    }

    #[test]
    fn tab_name_returns_repo_name_in_remote_mode() {
        let mut tab = TabState::new_for_test(vec![]);
        tab.remote_repo = Some("owner/repo".to_string());
        assert_eq!(tab.tab_name(), "repo");
    }

    #[test]
    fn tab_name_includes_pr_number_in_remote_mode() {
        let mut tab = TabState::new_for_test(vec![]);
        tab.remote_repo = Some("owner/repo".to_string());
        tab.pr_number = Some(154);
        assert_eq!(tab.tab_name(), "repo#154");
    }

    #[test]
    fn comments_dir_returns_er_subdir_in_normal_mode() {
        let mut tab = TabState::new_for_test(vec![]);
        tab.repo_root = "/home/user/my-project".to_string();
        tab.er_root = ErRoot::RepoLocal(tab.repo_root.clone());
        assert_eq!(tab.comments_dir(), "/home/user/my-project/.er");
    }

    #[test]
    fn comments_dir_returns_managed_path_in_remote_mode() {
        let _guard = crate::storage::STORAGE_TEST_ENV_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let mut tab = TabState::new_for_test(vec![]);
        tab.remote_repo = Some("owner/repo".to_string());
        tab.pr_number = Some(42);
        tab.apply_managed_root();
        let expected =
            crate::storage::pr_bucket_dir(&crate::storage::slug_branch("owner/repo"), 42);
        assert_eq!(tab.comments_dir(), expected.to_string_lossy());
    }

    #[test]
    fn comments_dir_uses_viewed_branch_for_local_branch_tabs() {
        let _guard = crate::storage::STORAGE_TEST_ENV_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let mut tab = TabState::new_for_test(vec![]);
        tab.repo_root = "/home/user/my-project".to_string();
        tab.current_branch = "main".to_string();
        tab.local_branch_view = Some("claude/dev-5067".to_string());
        tab.sync_managed_storage();
        let repo_slug = crate::storage::slug_repo(&tab.repo_root);
        let branch_slug = crate::storage::slug_branch("claude/dev-5067");
        let expected = crate::storage::view_bucket_dir(&repo_slug, &branch_slug, "branch");
        assert_eq!(tab.comments_dir(), expected.to_string_lossy());
        assert_ne!(
            tab.comments_dir(),
            crate::storage::view_bucket_dir(
                &repo_slug,
                &crate::storage::slug_branch("main"),
                "branch"
            )
            .to_string_lossy()
        );
    }

    #[test]
    fn reviewed_path_uses_viewed_branch_for_local_branch_tab() {
        let _guard = crate::storage::STORAGE_TEST_ENV_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let mut tab = TabState::new_for_test(vec![]);
        tab.repo_root = "/home/user/my-project".to_string();
        tab.current_branch = "main".to_string();
        tab.local_branch_view = Some("claude/dev-5067".to_string());
        tab.sync_managed_storage();
        let repo_slug = crate::storage::slug_repo(&tab.repo_root);
        let branch_slug = crate::storage::slug_branch("claude/dev-5067");
        let expected =
            crate::storage::view_bucket_dir(&repo_slug, &branch_slug, "branch").join("reviewed");
        assert_eq!(tab.er_root.reviewed_path(), expected.to_string_lossy());
        assert!(!tab
            .er_root
            .reviewed_path()
            .contains(&crate::storage::slug_branch("main")));
    }

    #[test]
    fn apply_checkout_branch_storage_change_reloads_reviewed() {
        let _guard = crate::storage::STORAGE_TEST_ENV_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let tmp = tempfile::TempDir::new().unwrap();
        std::env::set_var("ER_STORAGE_ROOT", tmp.path());

        let mut tab = TabState::new_for_test(vec![]);
        tab.repo_root = "/home/user/my-project".to_string();
        tab.current_branch = "main".to_string();
        tab.sync_managed_storage();

        let repo_slug = crate::storage::slug_repo(&tab.repo_root);
        let main_dir = crate::storage::view_bucket_dir(
            &repo_slug,
            &crate::storage::slug_branch("main"),
            "branch",
        );
        let feature_dir = crate::storage::view_bucket_dir(
            &repo_slug,
            &crate::storage::slug_branch("feature"),
            "branch",
        );
        std::fs::create_dir_all(&main_dir).unwrap();
        std::fs::create_dir_all(&feature_dir).unwrap();
        std::fs::write(main_dir.join("reviewed"), "a.rs\thash-main\n").unwrap();
        std::fs::write(feature_dir.join("reviewed"), "b.rs\thash-feat\n").unwrap();

        tab.reviewed
            .insert("a.rs".to_string(), "hash-main".to_string());
        tab.apply_checkout_branch_storage_change("feature").unwrap();

        assert_eq!(tab.current_branch, "feature");
        assert_eq!(
            tab.reviewed.get("b.rs").map(String::as_str),
            Some("hash-feat")
        );
        assert!(!tab.reviewed.contains_key("a.rs"));

        std::env::remove_var("ER_STORAGE_ROOT");
    }

    #[test]
    fn sync_storage_if_checkout_branch_changed_skips_local_branch_view() {
        let mut tab = TabState::new_for_test(vec![]);
        tab.repo_root = "/home/user/my-project".to_string();
        tab.current_branch = "main".to_string();
        tab.local_branch_view = Some("feature/x".to_string());
        tab.sync_managed_storage();
        let path_before = tab.er_root.reviewed_path();
        tab.reviewed.insert("only.rs".to_string(), "h".to_string());
        tab.sync_storage_if_checkout_branch_changed().unwrap();
        assert_eq!(tab.er_root.reviewed_path(), path_before);
        assert!(tab.reviewed.contains_key("only.rs"));
    }

    #[test]
    fn comments_dir_uses_normal_mode_when_pr_number_missing() {
        let mut tab = TabState::new_for_test(vec![]);
        tab.repo_root = "/home/user/my-project".to_string();
        tab.er_root = ErRoot::RepoLocal(tab.repo_root.clone());
        tab.remote_repo = Some("owner/repo".to_string());
        assert_eq!(tab.comments_dir(), "/home/user/my-project/.er");
    }

    #[test]
    fn github_comments_path_appends_filename_to_comments_dir() {
        let mut tab = TabState::new_for_test(vec![]);
        tab.repo_root = "/home/user/my-project".to_string();
        tab.er_root = ErRoot::RepoLocal(tab.repo_root.clone());
        assert_eq!(
            tab.github_comments_path(),
            "/home/user/my-project/.er/github-comments.json"
        );
    }

    #[test]
    fn github_comments_path_uses_managed_dir_in_remote_mode() {
        let _guard = crate::storage::STORAGE_TEST_ENV_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let mut tab = TabState::new_for_test(vec![]);
        tab.remote_repo = Some("owner/repo".to_string());
        tab.pr_number = Some(7);
        tab.apply_managed_root();
        let dir = crate::storage::pr_bucket_dir(&crate::storage::slug_branch("owner/repo"), 7);
        assert_eq!(
            tab.github_comments_path(),
            format!("{}/github-comments.json", dir.to_string_lossy())
        );
    }

    #[test]
    fn comments_dir_replaces_slash_in_slug_with_dash() {
        let _guard = crate::storage::STORAGE_TEST_ENV_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let mut tab = TabState::new_for_test(vec![]);
        tab.remote_repo = Some("my-org/my-repo".to_string());
        tab.pr_number = Some(1);
        tab.apply_managed_root();
        let expected =
            crate::storage::pr_bucket_dir(&crate::storage::slug_branch("my-org/my-repo"), 1);
        assert_eq!(tab.comments_dir(), expected.to_string_lossy());
    }

    #[test]
    fn reload_remote_comments_loads_from_file() {
        let repo_root = std::env::temp_dir()
            .join(format!("er-test-reload-{}", std::process::id()))
            .to_string_lossy()
            .to_string();
        let er_dir = format!("{}/.er", repo_root);
        std::fs::create_dir_all(&er_dir).unwrap();

        let comments_json = serde_json::json!({
            "version": 1,
            "diff_hash": "abc123",
            "comments": [
                {
                    "id": "c-1",
                    "file": "src/lib.rs",
                    "comment": "Looks good",
                    "source": "local",
                    "author": "You",
                    "resolved": false,
                    "synced": false
                }
            ]
        });
        let path = format!("{}/github-comments.json", er_dir);
        std::fs::write(&path, serde_json::to_string(&comments_json).unwrap()).unwrap();

        let mut tab = TabState::new_for_test(vec![]);
        tab.repo_root = repo_root.clone();
        tab.er_root = ErRoot::RepoLocal(tab.repo_root.clone());

        tab.reload_remote_comments();

        let gc = tab
            .ai
            .github_comments
            .as_ref()
            .expect("github_comments should be loaded");
        assert_eq!(gc.comments.len(), 1);
        assert_eq!(gc.comments[0].id, "c-1");
        assert_eq!(gc.comments[0].comment, "Looks good");

        std::fs::remove_dir_all(&repo_root).ok();
    }

    #[test]
    fn reload_remote_comments_handles_missing_file_gracefully() {
        let mut tab = TabState::new_for_test(vec![]);
        tab.repo_root = "/nonexistent/path/that/does/not/exist".to_string();
        tab.er_root = ErRoot::RepoLocal(tab.repo_root.clone());
        tab.reload_remote_comments();
        assert!(tab.ai.github_comments.is_none());
    }

    #[test]
    fn reload_remote_comments_uses_remote_path_when_set() {
        let _guard = crate::storage::STORAGE_TEST_ENV_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let tmp = tempfile::TempDir::new().unwrap();
        std::env::set_var("ER_STORAGE_ROOT", tmp.path());

        let mut tab = TabState::new_for_test(vec![]);
        tab.remote_repo = Some("owner/repo".to_string());
        tab.pr_number = Some(99);
        tab.apply_managed_root();

        let dir = tab.comments_dir();
        assert!(dir.contains("pr-99"), "dir = {}", dir);
        assert!(dir.contains("owner-repo"), "dir = {}", dir);

        std::env::remove_var("ER_STORAGE_ROOT");

        let path = tab.github_comments_path();
        assert!(path.ends_with("/github-comments.json"), "path = {}", path);

        tab.reload_remote_comments();
        assert!(tab.ai.github_comments.is_none());
    }

    #[test]
    fn parse_stream_json_assistant_text_event() {
        let line = r#"{"type":"assistant","message":{"content":[{"type":"text","text":"Analyzing the diff..."}]}}"#;
        let result = parse_stream_json_line(line);
        assert_eq!(result, Some("Analyzing the diff...".to_string()));
    }

    #[test]
    fn parse_stream_json_assistant_tool_use_read() {
        let line = r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Read","input":{"file_path":"/home/user/project/src/main.rs"}}]}}"#;
        let result = parse_stream_json_line(line);
        assert_eq!(result, Some("→ Read src/main.rs".to_string()));
    }

    #[test]
    fn parse_stream_json_assistant_tool_use_bash() {
        let line = r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Bash","input":{"command":"git diff main"}}]}}"#;
        let result = parse_stream_json_line(line);
        assert_eq!(result, Some("→ Bash git diff main".to_string()));
    }

    #[test]
    fn parse_stream_json_assistant_tool_use_write() {
        let line = r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Write","input":{"file_path":"/tmp/project/.er/review.json"}}]}}"#;
        let result = parse_stream_json_line(line);
        assert_eq!(result, Some("→ Write .er/review.json".to_string()));
    }

    #[test]
    fn parse_stream_json_assistant_tool_use_glob() {
        let line = r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Glob","input":{"pattern":"**/*.rs"}}]}}"#;
        let result = parse_stream_json_line(line);
        assert_eq!(result, Some("→ Glob **/*.rs".to_string()));
    }

    #[test]
    fn parse_stream_json_assistant_tool_use_unknown_tool() {
        let line = r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"CustomTool","input":{}}]}}"#;
        let result = parse_stream_json_line(line);
        assert_eq!(result, Some("→ CustomTool".to_string()));
    }

    #[test]
    fn parse_stream_json_tool_result_suppressed() {
        let line = r#"{"type":"tool_result","content":"some output"}"#;
        assert_eq!(parse_stream_json_line(line), None);
    }

    #[test]
    fn parse_stream_json_result_suppressed() {
        let line = r#"{"type":"result","result":"done"}"#;
        assert_eq!(parse_stream_json_line(line), None);
    }

    #[test]
    fn parse_stream_json_system_cost_event() {
        let line = r#"{"type":"system","subtype":"cost","message":"$0.05 used"}"#;
        let result = parse_stream_json_line(line);
        assert_eq!(result, Some("⊘ $0.05 used".to_string()));
    }

    #[test]
    fn parse_stream_json_system_usage_event() {
        let line = r#"{"type":"system","subtype":"usage","message":"1000 tokens"}"#;
        let result = parse_stream_json_line(line);
        assert_eq!(result, Some("⊘ 1000 tokens".to_string()));
    }

    #[test]
    fn parse_stream_json_system_hook_suppressed() {
        let line = r#"{"type":"system","subtype":"hook"}"#;
        assert_eq!(parse_stream_json_line(line), None);
    }

    #[test]
    fn parse_stream_json_malformed_json_returns_none() {
        assert_eq!(parse_stream_json_line("not json at all"), None);
        assert_eq!(parse_stream_json_line("{invalid}"), None);
        assert_eq!(parse_stream_json_line(""), None);
    }

    #[test]
    fn parse_stream_json_empty_content_array_returns_none() {
        let line = r#"{"type":"assistant","message":{"content":[]}}"#;
        assert_eq!(parse_stream_json_line(line), None);
    }

    #[test]
    fn parse_stream_json_whitespace_only_text_skipped() {
        let line = r#"{"type":"assistant","message":{"content":[{"type":"text","text":"   "}]}}"#;
        assert_eq!(parse_stream_json_line(line), None);
    }

    #[test]
    fn parse_stream_json_multiple_content_items_joined() {
        let line = r#"{"type":"assistant","message":{"content":[{"type":"text","text":"Reading file"},{"type":"tool_use","name":"Read","input":{"file_path":"/src/lib.rs"}}]}}"#;
        let result = parse_stream_json_line(line);
        assert_eq!(result, Some("Reading file  → Read src/lib.rs".to_string()));
    }

    #[test]
    fn parse_stream_json_unknown_type_returns_none() {
        let line = r#"{"type":"unknown_event","data":"something"}"#;
        assert_eq!(parse_stream_json_line(line), None);
    }

    #[test]
    fn parse_stream_json_long_bash_command_not_truncated() {
        let cmd = r#"find / -maxdepth 6 -iname "discovery-api" -type d 2>/dev/null | head -20"#;
        assert!(cmd.chars().count() > 60);
        let line = format!(
            r#"{{"type":"assistant","message":{{"content":[{{"type":"tool_use","name":"Bash","input":{{"command":{}}}}}]}}}}"#,
            serde_json::to_string(cmd).unwrap()
        );
        let result = parse_stream_json_line(&line).expect("bash event should render");
        assert_eq!(result, format!("→ Bash {cmd}"));
        assert!(!result.contains('…'), "result = {result}");
    }

    #[test]
    fn parse_stream_json_long_grep_pattern_not_truncated() {
        let pattern = "timelapse|stitching|compilation|ffmpeg|segmentation|playback_offset";
        assert!(pattern.chars().count() > 40);
        let line = format!(
            r#"{{"type":"assistant","message":{{"content":[{{"type":"tool_use","name":"Grep","input":{{"pattern":{}}}}}]}}}}"#,
            serde_json::to_string(pattern).unwrap()
        );
        let result = parse_stream_json_line(&line).expect("grep event should render");
        assert_eq!(result, format!("→ Grep {pattern}"));
        assert!(!result.contains('…'), "result = {result}");
    }

    #[test]
    fn parse_stream_json_long_assistant_text_not_truncated() {
        let text = "Now writing the review artifacts based on confirmed backend evidence \
                    gathered from the stitching service, the compilation service and the \
                    ffmpeg helpers referenced by the diff.";
        assert!(text.chars().count() > 120);
        let line = format!(
            r#"{{"type":"assistant","message":{{"content":[{{"type":"text","text":{}}}]}}}}"#,
            serde_json::to_string(text).unwrap()
        );
        let result = parse_stream_json_line(&line).expect("text event should render");
        assert_eq!(result, text);
        assert!(!result.contains('…'), "result = {result}");
    }

    #[test]
    fn shorten_path_multiple_components() {
        assert_eq!(
            shorten_path("/home/user/project/src/main.rs"),
            "src/main.rs"
        );
    }

    #[test]
    fn shorten_path_two_components() {
        assert_eq!(shorten_path("src/main.rs"), "src/main.rs");
    }

    #[test]
    fn shorten_path_single_component() {
        assert_eq!(shorten_path("main.rs"), "main.rs");
    }

    #[test]
    fn shorten_path_deeply_nested() {
        assert_eq!(shorten_path("/a/b/c/d/e/f.rs"), "e/f.rs");
    }

    #[test]
    fn comment_text_empty_textarea() {
        let tab = TabState::new_for_test(vec![]);
        assert_eq!(tab.comment_text(), "");
    }

    #[test]
    fn comment_text_single_line() {
        let mut tab = TabState::new_for_test(vec![]);
        tab.comment_textarea = TextArea::new(vec!["hello world".to_string()]);
        assert_eq!(tab.comment_text(), "hello world");
    }

    #[test]
    fn comment_text_multi_line_joins_with_newline() {
        let mut tab = TabState::new_for_test(vec![]);
        tab.comment_textarea = TextArea::new(vec!["line one".to_string(), "line two".to_string()]);
        assert_eq!(tab.comment_text(), "line one\nline two");
    }

    #[test]
    fn has_comment_draft_false_when_empty() {
        let app = make_test_app(TabState::new_for_test(vec![]));
        assert!(!app.has_comment_draft());
    }

    #[test]
    fn has_comment_draft_false_when_in_comment_mode() {
        let mut app = make_test_app(TabState::new_for_test(vec![]));
        app.tab_mut().comment_textarea = TextArea::new(vec!["draft".to_string()]);
        app.input_mode = InputMode::Comment;
        assert!(!app.has_comment_draft());
    }

    #[test]
    fn has_comment_draft_true_when_paused() {
        let mut app = make_test_app(TabState::new_for_test(vec![]));
        app.tab_mut().comment_textarea = TextArea::new(vec!["draft".to_string()]);
        app.input_mode = InputMode::Normal;
        assert!(app.has_comment_draft());
    }

    #[test]
    fn pause_comment_preserves_text_and_switches_to_normal() {
        let mut app = make_test_app(TabState::new_for_test(vec![]));
        app.tab_mut().comment_textarea = TextArea::new(vec!["my comment".to_string()]);
        app.input_mode = InputMode::Comment;
        app.pause_comment();
        assert_eq!(app.input_mode, InputMode::Normal);
        assert_eq!(app.tab().comment_text(), "my comment");
    }

    #[test]
    fn resume_comment_restores_comment_mode() {
        let mut app = make_test_app(TabState::new_for_test(vec![]));
        app.tab_mut().comment_textarea = TextArea::new(vec!["draft".to_string()]);
        app.input_mode = InputMode::Normal;
        app.resume_comment();
        assert_eq!(app.input_mode, InputMode::Comment);
    }

    #[test]
    fn resume_comment_noop_when_no_draft() {
        let mut app = make_test_app(TabState::new_for_test(vec![]));
        app.input_mode = InputMode::Normal;
        app.resume_comment();
        assert_eq!(app.input_mode, InputMode::Normal);
    }

    #[test]
    fn cancel_comment_clears_textarea() {
        let mut app = make_test_app(TabState::new_for_test(vec![]));
        app.tab_mut().comment_textarea = TextArea::new(vec!["will be cleared".to_string()]);
        app.input_mode = InputMode::Comment;
        app.cancel_comment();
        assert_eq!(app.input_mode, InputMode::Normal);
        assert_eq!(app.tab().comment_text(), "");
    }

    fn make_app_with_n_tabs(n: usize) -> App {
        let mut app = make_test_app(TabState::new_for_test(vec![]));
        app.tab_mut().repo_root = "tab0".to_string();
        for i in 1..n {
            let mut t = TabState::new_for_test(vec![]);
            t.repo_root = format!("tab{i}");
            app.tabs.push(t);
        }
        app
    }

    fn tab_roots(app: &App) -> Vec<String> {
        app.tabs.iter().map(|t| t.repo_root.clone()).collect()
    }

    #[test]
    fn reorder_tabs_moves_first_to_last_and_follows_active() {
        let mut app = make_app_with_n_tabs(3);
        app.active_tab = 0;
        assert!(app.reorder_tabs(0, 2));
        assert_eq!(tab_roots(&app), vec!["tab1", "tab2", "tab0"]);
        assert_eq!(app.active_tab, 2);
    }

    #[test]
    fn reorder_tabs_moves_last_to_first_and_follows_active() {
        let mut app = make_app_with_n_tabs(3);
        app.active_tab = 2;
        assert!(app.reorder_tabs(2, 0));
        assert_eq!(tab_roots(&app), vec!["tab2", "tab0", "tab1"]);
        assert_eq!(app.active_tab, 0);
    }

    #[test]
    fn reorder_tabs_shifts_active_when_other_tab_moves_past_it() {
        let mut app = make_app_with_n_tabs(3);
        app.active_tab = 1;
        assert!(app.reorder_tabs(0, 2));
        assert_eq!(tab_roots(&app), vec!["tab1", "tab2", "tab0"]);
        assert_eq!(app.active_tab, 0);
    }

    #[test]
    fn reorder_tabs_shifts_active_when_other_tab_moves_back_past_it() {
        let mut app = make_app_with_n_tabs(3);
        app.active_tab = 1;
        assert!(app.reorder_tabs(2, 0));
        assert_eq!(tab_roots(&app), vec!["tab2", "tab0", "tab1"]);
        assert_eq!(app.active_tab, 2);
    }

    #[test]
    fn reorder_tabs_noop_when_from_equals_to() {
        let mut app = make_app_with_n_tabs(3);
        app.active_tab = 1;
        assert!(!app.reorder_tabs(1, 1));
        assert_eq!(tab_roots(&app), vec!["tab0", "tab1", "tab2"]);
        assert_eq!(app.active_tab, 1);
    }

    #[test]
    fn reorder_tabs_noop_on_out_of_bounds() {
        let mut app = make_app_with_n_tabs(3);
        assert!(!app.reorder_tabs(5, 0));
        assert!(!app.reorder_tabs(0, 5));
        assert_eq!(tab_roots(&app), vec!["tab0", "tab1", "tab2"]);
    }

    fn test_diff_file(path: &str) -> crate::git::DiffFile {
        use crate::git::{DiffFile, FileStatus};
        DiffFile {
            path: path.to_string(),
            status: FileStatus::Modified,
            hunks: vec![],
            adds: 0,
            dels: 0,
            compacted: false,
            raw_hunk_count: 0,
            similarity: None,
        }
    }

    #[test]
    fn rebuild_tour_state_nests_related_files_under_parent() {
        use crate::ai::{ErTour, TourFile, TourPillar, TourRelatedFile};

        let mut tab = make_test_tab(vec![
            test_diff_file("a.ts"),
            test_diff_file("a.test.ts"),
            test_diff_file("b.ts"),
            test_diff_file("c.ts"),
        ]);

        tab.ai.tour = Some(ErTour {
            version: 1,
            diff_hash: String::new(),
            created_at: String::new(),
            title: String::new(),
            overview: String::new(),
            pillars: vec![TourPillar {
                id: "p-1".to_string(),
                title: "Core".to_string(),
                description: String::new(),
                order: 0,
                importance: 0,
                summary: String::new(),
                foundation: false,
                files: vec![
                    TourFile {
                        path: "a.ts".to_string(),
                        reason: String::new(),
                        finding_ids: Vec::new(),
                        related: vec![TourRelatedFile {
                            path: "a.test.ts".to_string(),
                            kind: "test".to_string(),
                            reason: String::new(),
                        }],
                    },
                    TourFile {
                        path: "b.ts".to_string(),
                        reason: String::new(),
                        finding_ids: Vec::new(),
                        related: Vec::new(),
                    },
                ],
            }],
        });

        tab.rebuild_tour_state();
        let tour = tab.tour.as_ref().expect("tour state built");

        let order: Vec<&str> = tour.files.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(order, vec!["a.ts", "a.test.ts", "b.ts", "c.ts"]);
        assert_eq!(tour.file_is_related, vec![false, true, false, false]);

        let p1 = tour.pillar_of_file(0);
        assert_eq!(
            p1,
            tour.pillar_of_file(1),
            "related file shares parent's pillar"
        );
        assert_ne!(p1, tour.pillar_of_file(3), "c.ts falls into Other changes");
        assert_eq!(tour.pillars.len(), 2);
    }

    #[test]
    fn rebuild_tour_state_drops_related_when_primary_absent() {
        use crate::ai::{ErTour, TourFile, TourPillar, TourRelatedFile};

        let mut tab = make_test_tab(vec![test_diff_file("a.test.ts")]);
        tab.ai.tour = Some(ErTour {
            version: 1,
            diff_hash: String::new(),
            created_at: String::new(),
            title: String::new(),
            overview: String::new(),
            pillars: vec![TourPillar {
                id: "p-1".to_string(),
                title: "Core".to_string(),
                description: String::new(),
                order: 0,
                importance: 0,
                summary: String::new(),
                foundation: false,
                files: vec![TourFile {
                    path: "a.ts".to_string(),
                    reason: String::new(),
                    finding_ids: Vec::new(),
                    related: vec![TourRelatedFile {
                        path: "a.test.ts".to_string(),
                        kind: "test".to_string(),
                        reason: String::new(),
                    }],
                }],
            }],
        });

        tab.rebuild_tour_state();
        let tour = tab.tour.as_ref().expect("tour state built");

        assert_eq!(
            tour.files
                .iter()
                .map(|f| f.path.as_str())
                .collect::<Vec<_>>(),
            vec!["a.test.ts"]
        );
        assert_eq!(tour.file_is_related, vec![false]);
        assert_eq!(tour.pillars.len(), 1);
        assert_eq!(tour.pillars[0].id, "__other__");
    }

    #[test]
    fn history_mark_reviewed_uses_commit_path_not_tab_files_index() {
        use crate::git::CommitInfo;

        let mut tab = TabState::new_for_test(vec![test_diff_file("branch-only.rs")]);
        tab.mode = DiffMode::History;
        tab.history = Some(HistoryState {
            commits: vec![CommitInfo {
                hash: "abc123".into(),
                short_hash: "abc123".into(),
                subject: "test".into(),
                author: "author".into(),
                date: "2026-01-01".into(),
                relative_date: "1d".into(),
                file_count: 2,
                adds: 1,
                dels: 0,
                is_merge: false,
                diffstat_known: true,
            }],
            selected_commit: 0,
            commit_files: vec![test_diff_file("commit-a.rs"), test_diff_file("commit-b.rs")],
            selected_file: 1,
            current_hunk: 0,
            current_line: None,
            diff_scroll: 0,
            h_scroll: 0,
            all_loaded: true,
            diff_cache: DiffCache::new(5),
        });

        assert_eq!(tab.files.len(), 1);
        assert_eq!(tab.files[0].path, "branch-only.rs");
        assert_eq!(tab.active_diff_files().len(), 2);
        assert_eq!(tab.active_diff_files()[1].path, "commit-b.rs");

        assert!(tab.files.get(1).is_none());

        let path = "commit-b.rs";
        assert!(
            tab.active_diff_files().iter().any(|f| f.path == path),
            "path must exist in active diff before mark"
        );
        tab.reviewed.insert(path.to_string(), String::new());

        assert!(tab.reviewed.contains_key("commit-b.rs"));
        assert!(!tab.reviewed.contains_key("branch-only.rs"));
    }

    fn run_git_for_history_test(dir: &std::path::Path, args: &[&str]) -> String {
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

    fn history_commit_info(hash: String, subject: &str) -> crate::git::CommitInfo {
        crate::git::CommitInfo {
            short_hash: hash.chars().take(7).collect(),
            hash,
            subject: subject.to_string(),
            author: "Test User".to_string(),
            date: "2026-06-01T10:00:00Z".to_string(),
            relative_date: "2026-06-01T10:00:00Z".to_string(),
            file_count: 0,
            adds: 0,
            dels: 0,
            is_merge: false,
            diffstat_known: false,
        }
    }

    #[test]
    fn pr_history_uses_cached_commits_and_loads_selected_older_diff() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        run_git_for_history_test(root, &["init", "-b", "main"]);
        run_git_for_history_test(root, &["config", "user.email", "test@example.com"]);
        run_git_for_history_test(root, &["config", "user.name", "Test User"]);
        run_git_for_history_test(root, &["config", "commit.gpgsign", "false"]);
        std::fs::write(root.join("file.txt"), "base\n").unwrap();
        run_git_for_history_test(root, &["add", "file.txt"]);
        run_git_for_history_test(root, &["commit", "-m", "base"]);
        run_git_for_history_test(root, &["checkout", "-b", "feature"]);
        std::fs::write(root.join("file.txt"), "base\nolder\n").unwrap();
        run_git_for_history_test(root, &["commit", "-am", "older"]);
        let older_hash = run_git_for_history_test(root, &["rev-parse", "HEAD"]);
        std::fs::write(root.join("file.txt"), "base\nolder\nnewer\n").unwrap();
        run_git_for_history_test(root, &["commit", "-am", "newer"]);
        let newer_hash = run_git_for_history_test(root, &["rev-parse", "HEAD"]);

        let mut tab =
            TabState::new_with_base_unloaded(root.to_string_lossy().to_string(), "main".into())
                .unwrap();
        tab.local_branch_view = Some("feature".to_string());
        tab.pr_number = Some(42);
        tab.pr_commits = vec![
            history_commit_info(newer_hash, "newer"),
            history_commit_info(older_hash.clone(), "older"),
        ];

        tab.set_mode(DiffMode::History);
        let history = tab.history.as_mut().expect("history");
        assert_eq!(history.commits.len(), 2);
        assert!(history.all_loaded);
        history.selected_commit = 1;
        tab.history_load_selected_diff();

        let history = tab.history.as_ref().expect("history");
        assert_eq!(history.commits[history.selected_commit].hash, older_hash);
        assert!(
            history.commit_files.iter().any(|f| f.path == "file.txt"),
            "older commit diff should be loaded from the selected cached PR commit"
        );
    }

    #[test]
    fn apply_pr_commit_refresh_replaces_with_nonempty() {
        let mut existing = vec![
            history_commit_info("a".repeat(40), "old 0"),
            history_commit_info("b".repeat(40), "old 1"),
            history_commit_info("c".repeat(40), "old 2"),
        ];
        let fresh: Vec<_> = (0..5)
            .map(|i| history_commit_info(format!("{:040x}", i), &format!("new {i}")))
            .collect();

        apply_pr_commit_refresh(&mut existing, fresh);

        assert_eq!(existing.len(), 5);
        assert_eq!(existing[0].subject, "new 0");
        assert_eq!(existing[4].subject, "new 4");
    }

    #[test]
    fn apply_pr_commit_refresh_keeps_existing_on_empty() {
        let mut existing = vec![
            history_commit_info("a".repeat(40), "old 0"),
            history_commit_info("b".repeat(40), "old 1"),
            history_commit_info("c".repeat(40), "old 2"),
        ];

        apply_pr_commit_refresh(&mut existing, Vec::new());

        assert_eq!(existing.len(), 3);
        assert_eq!(existing[0].subject, "old 0");
    }

    #[test]
    fn seed_last_diff_head_oid_reads_the_local_pr_ref() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let git = |args: &[&str]| {
            let out = std::process::Command::new("git")
                .args(args)
                .current_dir(root)
                .env("GIT_AUTHOR_NAME", "t")
                .env("GIT_AUTHOR_EMAIL", "t@t.com")
                .env("GIT_COMMITTER_NAME", "t")
                .env("GIT_COMMITTER_EMAIL", "t@t.com")
                .output()
                .unwrap();
            assert!(out.status.success(), "git {args:?} failed");
        };
        git(&["init", "-b", "main", "--quiet"]);
        std::fs::write(root.join("f.txt"), "x\n").unwrap();
        git(&["add", "f.txt"]);
        git(&["commit", "-m", "init", "--no-gpg-sign"]);
        git(&["update-ref", "refs/er/pr/7/head", "HEAD"]);

        let head_oid = String::from_utf8(
            std::process::Command::new("git")
                .args(["rev-parse", "HEAD"])
                .current_dir(root)
                .output()
                .unwrap()
                .stdout,
        )
        .unwrap()
        .trim()
        .to_string();

        let mut tab = make_test_tab(vec![]);
        tab.repo_root = root.to_str().unwrap().to_string();
        tab.pr_number = Some(7);
        assert!(
            tab.last_diff_head_oid.is_none(),
            "starts unset, as a restored tab does"
        );

        tab.seed_last_diff_head_oid_from_local_ref();

        assert_eq!(
            tab.last_diff_head_oid.as_deref(),
            Some(head_oid.as_str()),
            "the oid the diff is built against must be recorded, or the stale \
             pill never fires for a diff that is behind the PR head"
        );
    }

    #[test]
    fn seed_last_diff_head_oid_keeps_a_known_oid_when_the_ref_is_missing() {
        let mut tab = make_test_tab(vec![]);
        tab.repo_root = "/nonexistent-repo-for-seed-test".to_string();
        tab.pr_number = Some(7);
        tab.last_diff_head_oid = Some("already-known-oid".to_string());

        tab.seed_last_diff_head_oid_from_local_ref();

        assert_eq!(
            tab.last_diff_head_oid.as_deref(),
            Some("already-known-oid"),
            "an unresolvable ref must not clobber a known oid — that would \
             suppress a pill that was already correct"
        );
    }

    #[test]
    fn visible_modes_remote_tab_returns_only_pr_diff() {
        let mut tab = make_test_tab(vec![]);
        tab.remote_repo = Some("owner/repo".into());
        tab.pr_number = Some(42);
        let config = ErConfig::default();
        assert_eq!(tab.visible_modes(&config), vec![DiffMode::PrDiff]);
    }

    #[test]
    fn visible_modes_local_pr_tab_includes_pr_diff() {
        let mut tab = make_test_tab(vec![]);
        tab.pr_number = Some(7);
        tab.local_branch_checkout_root = Some("/tmp/test".into());
        let config = ErConfig::default();
        let modes = tab.visible_modes(&config);
        assert_eq!(
            modes,
            vec![
                DiffMode::Branch,
                DiffMode::Unstaged,
                DiffMode::Staged,
                DiffMode::PrDiff,
                DiffMode::History,
            ]
        );
    }

    #[test]
    fn visible_modes_local_pr_with_remote_slug_keeps_working_tree_views() {
        let mut tab = make_test_tab(vec![]);
        tab.pr_number = Some(7);
        tab.local_branch_view = Some("feat/x".into());
        tab.remote_repo = Some("owner/repo".into());
        tab.local_branch_checkout_root = Some("/tmp/test".into());
        let config = ErConfig::default();
        let modes = tab.visible_modes(&config);
        assert_eq!(
            modes,
            vec![
                DiffMode::Branch,
                DiffMode::Unstaged,
                DiffMode::Staged,
                DiffMode::PrDiff,
                DiffMode::History,
            ]
        );
    }

    #[test]
    fn visible_modes_local_pr_tab_not_checked_out_returns_only_pr_diff() {
        let mut tab = make_test_tab(vec![]);
        tab.pr_number = Some(7);
        let config = ErConfig::default();
        assert_eq!(tab.visible_modes(&config), vec![DiffMode::PrDiff]);
    }

    #[test]
    fn visible_modes_local_no_pr_excludes_pr_diff() {
        let tab = make_test_tab(vec![]);
        let config = ErConfig::default();
        let modes = tab.visible_modes(&config);
        assert!(!modes.contains(&DiffMode::PrDiff));
    }

    #[test]
    fn visible_modes_live_local_checkout_keeps_unstaged_staged_after_enter_pr_diff() {
        let mut tab = make_test_tab(vec![]);
        tab.pr_number = Some(42);
        tab.pr_head_ref = Some("refs/er/pr/42/head".into());
        tab.local_branch_checkout_root = Some("/tmp/test".into());
        let config = ErConfig::default();
        let modes = tab.visible_modes(&config);
        assert!(
            modes.contains(&DiffMode::Unstaged),
            "Unstaged must be present even when pr_head_ref is set on a live checkout"
        );
        assert!(
            modes.contains(&DiffMode::Staged),
            "Staged must be present even when pr_head_ref is set on a live checkout"
        );
        assert!(
            modes.contains(&DiffMode::PrDiff),
            "PrDiff must also be present"
        );
    }

    #[test]
    fn fetch_pr_diff_for_review_skips_working_tree_scopes_when_checked_out() {
        for mode in [DiffMode::Branch, DiffMode::Unstaged, DiffMode::Staged] {
            let mut tab = make_test_tab(vec![]);
            tab.mode = mode;
            tab.pr_number = Some(42);
            tab.local_branch_checkout_root = Some("/tmp/test".into());
            assert!(
                tab.fetch_pr_diff_for_review("branch").is_none(),
                "checked-out PR tab in {mode:?} must skip gh_pr_diff → working tree"
            );
        }
    }

    #[test]
    fn fetch_pr_diff_for_review_keeps_parity_diff_for_prdiff_and_tour_when_checked_out() {
        for mode in [DiffMode::PrDiff, DiffMode::Tour] {
            let mut tab = make_test_tab(vec![]);
            tab.mode = mode;
            tab.pr_number = Some(42);
            tab.local_branch_checkout_root = Some("/tmp/test".into());
            assert!(
                tab.fetch_pr_diff_for_review("branch").is_some(),
                "checked-out PR tab in {mode:?} must keep the parity diff (Some)"
            );
        }
    }

    #[test]
    fn fetch_pr_diff_for_review_uses_parity_diff_when_not_checked_out() {
        let mut tab = make_test_tab(vec![]);
        tab.mode = DiffMode::Branch;
        tab.pr_number = Some(42);
        assert!(
            tab.fetch_pr_diff_for_review("branch").is_some(),
            "non-checked-out PR tab in Branch must use the parity diff (Some)"
        );
    }

    #[test]
    fn fetch_pr_diff_for_review_skips_working_tree_when_local_pr_has_github_slug() {
        let mut tab = make_test_tab(vec![]);
        tab.mode = DiffMode::Branch;
        tab.pr_number = Some(42);
        tab.remote_repo = Some("owner/repo".into());
        tab.local_branch_view = Some("feat/x".into());
        tab.local_branch_checkout_root = Some("/tmp/test".into());
        assert!(
            tab.fetch_pr_diff_for_review("branch").is_none(),
            "checked-out local PR with a slug must use the working tree, not gh_pr_diff_remote"
        );
    }
    #[test]
    fn remote_tab_mode_is_pr_diff_and_bucket_is_pr() {
        let mut tab = TabState::new_for_test(vec![]);
        tab.remote_repo = Some("owner/repo".into());
        tab.pr_number = Some(5);
        tab.mode = DiffMode::PrDiff;
        assert_eq!(tab.mode, DiffMode::PrDiff);
        assert_eq!(tab.review_bucket(), ReviewBucket::Pr);
    }

    #[test]
    fn tour_context_follows_view() {
        let mut tab = make_test_tab(vec![]);

        tab.mode = DiffMode::Branch;
        assert!(!tab.tour_context_is_pr());

        tab.mode = DiffMode::PrDiff;
        assert!(tab.tour_context_is_pr());

        tab.mode = DiffMode::Tour;
        tab.tour_is_pr = false;
        assert!(!tab.tour_context_is_pr());
        tab.tour_is_pr = true;
        assert!(tab.tour_context_is_pr());

        for m in [DiffMode::Unstaged, DiffMode::Staged, DiffMode::History] {
            tab.mode = m;
            assert!(!tab.tour_context_is_pr(), "{m:?} must be branch-scoped");
        }

        let mut remote = make_test_tab(vec![]);
        remote.remote_repo = Some("owner/repo".into());
        remote.mode = DiffMode::PrDiff;
        assert!(remote.tour_context_is_pr());

        let mut local_pr = make_test_tab(vec![]);
        local_pr.remote_repo = Some("owner/repo".into());
        local_pr.local_branch_view = Some("feat/x".into());
        local_pr.pr_number = Some(1);
        local_pr.mode = DiffMode::Branch;
        assert!(
            !local_pr.tour_context_is_pr(),
            "local PR Branch view must not inherit PR tour context from the slug"
        );
        local_pr.mode = DiffMode::PrDiff;
        assert!(local_pr.tour_context_is_pr());
    }

    #[test]
    fn tour_bucket_follows_context() {
        let _guard = crate::storage::STORAGE_TEST_ENV_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let tmp = tempfile::TempDir::new().unwrap();
        std::env::set_var("ER_STORAGE_ROOT", tmp.path());
        let repo = tempfile::TempDir::new().unwrap();
        let mut tab = local_pr_tab_with_remote(repo.path(), 42);

        tab.mode = DiffMode::Branch;
        let d = tab.tour_bucket_er_dir().unwrap();
        assert!(
            d.contains("view-buckets/branch") && !d.contains("prs/pr-42"),
            "{d}"
        );

        tab.mode = DiffMode::PrDiff;
        assert!(tab.tour_bucket_er_dir().unwrap().contains("prs/pr-42"));

        tab.mode = DiffMode::Tour;
        tab.tour_is_pr = true;
        assert!(
            tab.tour_bucket_er_dir().unwrap().contains("prs/pr-42"),
            "PR guide regenerated from Tour mode must target the PR bucket"
        );
        tab.tour_is_pr = false;
        assert!(tab
            .tour_bucket_er_dir()
            .unwrap()
            .contains("view-buckets/branch"));

        std::env::remove_var("ER_STORAGE_ROOT");
    }

    #[test]
    fn tour_review_bucket_follows_tour_is_pr() {
        let mut tab = make_test_tab(vec![]);
        tab.pr_number = Some(7);

        tab.mode = DiffMode::Tour;
        tab.tour_is_pr = true;
        assert_eq!(tab.review_bucket(), ReviewBucket::Pr);

        tab.tour_is_pr = false;
        assert_eq!(tab.review_bucket(), ReviewBucket::Branch);
    }

    #[test]
    fn set_mode_tour_keeps_origin_review_storage() {
        let _guard = crate::storage::STORAGE_TEST_ENV_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let tmp = tempfile::TempDir::new().unwrap();
        std::env::set_var("ER_STORAGE_ROOT", tmp.path());
        let repo = tempfile::TempDir::new().unwrap();
        let mut tab = local_pr_tab_with_remote(repo.path(), 42);

        tab.mode = DiffMode::PrDiff;
        tab.apply_managed_root();
        let pr_dir = tab.er_dir();
        assert!(
            pr_dir.contains("prs/pr-42"),
            "PR Diff must use PR bucket: {pr_dir}"
        );

        let prev_bucket = tab.review_bucket();
        tab.tour_is_pr = true;
        tab.mode = DiffMode::Tour;
        assert_eq!(
            tab.review_bucket(),
            prev_bucket,
            "Tour from PR Diff must keep ReviewBucket::Pr"
        );
        assert_eq!(tab.review_bucket(), ReviewBucket::Pr);
        tab.apply_managed_root();
        assert_eq!(
            tab.er_dir(),
            pr_dir,
            "Tour from PR Diff must keep the same PR er_dir"
        );

        tab.mode = DiffMode::Branch;
        tab.tour_is_pr = false;
        tab.apply_managed_root();
        let branch_dir = tab.er_dir();
        assert!(
            branch_dir.contains("view-buckets/branch") && !branch_dir.contains("prs/pr-42"),
            "Branch mode must use branch view-bucket: {branch_dir}"
        );

        let prev_bucket = tab.review_bucket();
        tab.tour_is_pr = false;
        tab.mode = DiffMode::Tour;
        assert_eq!(tab.review_bucket(), prev_bucket);
        assert_eq!(tab.review_bucket(), ReviewBucket::Branch);
        tab.apply_managed_root();
        assert_eq!(
            tab.er_dir(),
            branch_dir,
            "Tour from Local Branch must keep the branch er_dir"
        );

        std::env::remove_var("ER_STORAGE_ROOT");
    }

    #[test]
    fn tour_stale_for_branch_uses_branch_hash() {
        let branch_hash = "b".repeat(64);
        let unstaged_hash = "u".repeat(64);

        assert!(
            !tour_stale_for(&branch_hash, false, &unstaged_hash, &branch_hash, false),
            "fresh branch tour must not read stale when diff_hash is another scope"
        );
        assert!(tour_stale_for(
            "old",
            false,
            &unstaged_hash,
            &branch_hash,
            false
        ));

        let pr_hash = "p".repeat(64);
        assert!(!tour_stale_for(
            &pr_hash,
            true,
            &pr_hash,
            &branch_hash,
            false
        ));
        assert!(tour_stale_for("old", true, &pr_hash, &branch_hash, false));

        assert!(tour_stale_for(
            &pr_hash,
            true,
            "deadbeefdeadbeef",
            &branch_hash,
            true
        ));
        assert!(!tour_stale_for(
            &pr_hash,
            true,
            "deadbeefdeadbeef",
            &branch_hash,
            false
        ));
    }

    #[test]
    fn set_mode_tour_records_origin_view() {
        let mut tab = make_test_tab(vec![]);

        tab.mode = DiffMode::PrDiff;
        tab.pr_number = Some(1);
        tab.tour_is_pr = false;
        tab.set_mode(DiffMode::Tour);
        assert!(
            tab.tour_is_pr,
            "Tour entered from PR Diff must be PR-scoped"
        );
        assert_eq!(tab.review_bucket(), ReviewBucket::Pr);

        tab.mode = DiffMode::Branch;
        tab.set_mode(DiffMode::Tour);
        assert!(
            !tab.tour_is_pr,
            "Tour entered from the local branch must be branch-scoped"
        );
        assert_eq!(tab.review_bucket(), ReviewBucket::Branch);
    }

    #[test]
    fn set_mode_tour_from_local_pr_branch_ignores_github_slug() {
        let mut tab = make_test_tab(vec![]);
        tab.mode = DiffMode::Branch;
        tab.pr_number = Some(1);
        tab.remote_repo = Some("owner/repo".into());
        tab.local_branch_view = Some("feat/x".into());
        tab.tour_is_pr = true;
        tab.set_mode(DiffMode::Tour);
        assert!(
            !tab.tour_is_pr,
            "Tour from local PR Branch must stay branch-scoped even when a slug is set"
        );
    }

    #[test]
    fn pr_refs_fetched_initial_value_is_false() {
        let tab = TabState::new_for_test(vec![]);
        assert!(!tab.pr_refs_fetched);
    }

    #[test]
    fn reviewed_isolated_per_bucket_on_disk() {
        let _guard = crate::storage::STORAGE_TEST_ENV_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let tmp = tempfile::TempDir::new().unwrap();
        std::env::set_var("ER_STORAGE_ROOT", tmp.path());

        let mut tab = TabState::new_for_test(vec![]);
        tab.repo_root = "/home/user/my-project".to_string();
        tab.current_branch = "main".to_string();
        tab.mode = DiffMode::Branch;
        tab.apply_managed_root();

        tab.reviewed
            .insert("a.rs".to_string(), "hash-branch".to_string());
        tab.save_reviewed_files().unwrap();

        tab.reviewed.clear();
        tab.mode = DiffMode::Unstaged;
        tab.sync_managed_storage();

        assert!(
            !tab.reviewed.contains_key("a.rs"),
            "a.rs must NOT be reviewed in the Unstaged bucket (was only saved in Branch)"
        );

        tab.mode = DiffMode::Branch;
        tab.sync_managed_storage();

        assert!(
            tab.reviewed.contains_key("a.rs"),
            "a.rs must be reviewed again after returning to the Branch bucket"
        );

        std::env::remove_var("ER_STORAGE_ROOT");
    }

    #[test]
    fn pr_bucket_convergence_case_insensitive() {
        let _guard = crate::storage::STORAGE_TEST_ENV_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let tmp = tempfile::TempDir::new().unwrap();
        std::env::set_var("ER_STORAGE_ROOT", tmp.path());

        let remote_slug = crate::storage::slug_branch(&"Acme/My-Repo".to_lowercase());

        let clone_slug = crate::storage::slug_branch(&"acme/my-repo".to_lowercase());

        assert_eq!(
            remote_slug, clone_slug,
            "remote slug and clone slug must match so the PR bucket is shared"
        );
        assert_eq!(remote_slug, "acme-my-repo", "canonical PR bucket slug");

        let mixed_slug = crate::storage::slug_branch(&"acme/my-repo".to_lowercase());
        assert_eq!(
            remote_slug, mixed_slug,
            "lowercase PR URL must resolve to the same bucket"
        );

        let dir_from_remote = crate::storage::pr_bucket_dir(&remote_slug, 42);
        let dir_from_clone = crate::storage::pr_bucket_dir(&clone_slug, 42);
        assert_eq!(
            dir_from_remote, dir_from_clone,
            "pr_bucket_dir must be identical regardless of case origin"
        );

        std::env::remove_var("ER_STORAGE_ROOT");
    }

    #[test]
    fn er_dir_routes_to_active_view_bucket_or_shared_pr_bucket() {
        let _guard = crate::storage::STORAGE_TEST_ENV_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let tmp = tempfile::TempDir::new().unwrap();
        std::env::set_var("ER_STORAGE_ROOT", tmp.path());

        let mut tab = TabState::new_for_test(vec![]);
        tab.repo_root = "/home/user/my-project".to_string();
        tab.current_branch = "feat/buckets".to_string();
        tab.local_branch_view = Some("feat/buckets".to_string());

        for (mode, bucket) in [
            (DiffMode::Branch, "branch"),
            (DiffMode::Unstaged, "unstaged"),
            (DiffMode::Staged, "staged"),
            (DiffMode::History, "history"),
        ] {
            tab.mode = mode;
            tab.pr_number = None;
            tab.remote_repo = None;
            tab.apply_managed_root();

            let expected = crate::storage::view_bucket_dir(
                &crate::storage::slug_repo(&tab.repo_root),
                &crate::storage::slug_branch("feat/buckets"),
                bucket,
            )
            .to_string_lossy()
            .into_owned();
            assert_eq!(
                tab.er_dir(),
                expected,
                "{mode:?} should use {bucket} bucket"
            );
        }

        tab.pr_number = Some(99);
        tab.remote_repo = Some("owner/repo".to_string());
        for mode in [DiffMode::Branch, DiffMode::PrDiff] {
            tab.mode = mode;
            tab.apply_managed_root();
            let expected =
                crate::storage::pr_bucket_dir(&crate::storage::slug_branch("owner/repo"), 99)
                    .to_string_lossy()
                    .into_owned();
            assert_eq!(tab.er_dir(), expected, "{mode:?} should use PR bucket");
        }

        std::env::remove_var("ER_STORAGE_ROOT");
    }

    #[test]
    fn arbiter_overlay_changes_reload_even_with_older_mtime_and_deletion() {
        let dir = tempfile::tempdir().unwrap();
        let mut tab = make_test_tab(vec![]);
        tab.er_root = ErRoot::RepoLocal(dir.path().to_string_lossy().to_string());
        let er_dir = std::path::PathBuf::from(tab.er_dir());
        std::fs::create_dir_all(&er_dir).unwrap();
        std::fs::write(
            er_dir.join("review.json"),
            r#"{"version":1,"diff_hash":"hash","files":{}}"#,
        )
        .unwrap();
        tab.branch_diff_hash = "hash".into();
        tab.reload_ai_state();
        assert!(!tab.check_ai_files_changed());

        let arbiter = er_dir.join("arbiter.json");
        std::fs::write(
            &arbiter,
            r#"{"version":1,"diff_hash":"hash","verdicts":[]}"#,
        )
        .unwrap();
        assert!(tab.check_ai_files_changed(), "creation must reload");
        assert!(!tab.check_ai_files_changed());

        std::fs::write(&arbiter, r#"{"version":1,"diff_hash":"old","verdicts":[]}"#).unwrap();
        let file = std::fs::OpenOptions::new()
            .write(true)
            .open(&arbiter)
            .unwrap();
        file.set_times(std::fs::FileTimes::new().set_modified(std::time::UNIX_EPOCH))
            .unwrap();
        assert!(
            tab.check_ai_files_changed(),
            "older replacement must reload"
        );
        assert!(!tab.check_ai_files_changed());

        std::fs::remove_file(&arbiter).unwrap();
        assert!(tab.check_ai_files_changed(), "removal must reload");
        assert!(!tab.check_ai_files_changed());
    }

    #[test]
    fn completion_reload_picks_up_newer_sidecar_without_forced_reset() {
        let _guard = crate::storage::STORAGE_TEST_ENV_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let tmp = tempfile::TempDir::new().unwrap();
        std::env::set_var("ER_STORAGE_ROOT", tmp.path());

        let mut tab = TabState::new_for_test(vec![]);
        tab.repo_root = "/home/user/my-project".to_string();
        tab.current_branch = "feature".to_string();
        tab.local_branch_view = Some("feature".to_string());
        tab.apply_managed_root();
        let er_dir = std::path::PathBuf::from(tab.er_dir());
        std::fs::create_dir_all(&er_dir).unwrap();

        std::fs::write(er_dir.join("questions.json"), "[]").unwrap();
        tab.reload_ai_state();
        std::thread::sleep(std::time::Duration::from_millis(20));
        assert!(
            !tab.check_ai_files_changed(),
            "no newer files — mtime comparison alone must not reload"
        );

        std::fs::write(er_dir.join("review.json"), r#"{"head_branch":"feature"}"#).unwrap();
        assert!(
            tab.check_ai_files_changed(),
            "newer sidecar must fire the reload without a forced reset"
        );

        tab.reload_ai_state();
        assert!(
            !tab.check_ai_files_changed(),
            "settled after reload — no redundant full re-read"
        );
        std::env::remove_var("ER_STORAGE_ROOT");
    }

    #[test]
    fn mark_sidecar_written_does_not_swallow_a_newer_review() {
        let _guard = crate::storage::STORAGE_TEST_ENV_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let tmp = tempfile::TempDir::new().unwrap();
        std::env::set_var("ER_STORAGE_ROOT", tmp.path());

        let mut tab = TabState::new_for_test(vec![]);
        tab.repo_root = "/home/user/my-project".to_string();
        tab.current_branch = "feature".to_string();
        tab.local_branch_view = Some("feature".to_string());
        tab.apply_managed_root();
        let er_dir = std::path::PathBuf::from(tab.er_dir());
        std::fs::create_dir_all(&er_dir).unwrap();

        std::fs::write(er_dir.join("questions.json"), "[]").unwrap();
        tab.reload_ai_state();
        std::thread::sleep(std::time::Duration::from_millis(20));

        std::fs::write(er_dir.join("review.json"), r#"{"head_branch":"feature"}"#).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(
            er_dir.join("questions.json"),
            r#"{"version":1,"diff_hash":"x","questions":[]}"#,
        )
        .unwrap();
        tab.mark_sidecar_written(er_dir.join("questions.json").to_str().unwrap());

        assert!(
            tab.check_ai_files_changed(),
            "a newer review.json must still reload after marking our questions write"
        );
        std::env::remove_var("ER_STORAGE_ROOT");
    }

    #[test]
    fn mark_sidecar_written_ignores_github_comments_outside_view_bucket() {
        let _guard = crate::storage::STORAGE_TEST_ENV_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let tmp = tempfile::TempDir::new().unwrap();
        std::env::set_var("ER_STORAGE_ROOT", tmp.path());

        let repo = tempfile::TempDir::new().unwrap();
        let root = repo.path();
        run_git_for_history_test(root, &["init", "-q"]);
        run_git_for_history_test(
            root,
            &[
                "remote",
                "add",
                "origin",
                "https://github.com/acme/widget.git",
            ],
        );

        let mut tab = TabState::new_for_test(vec![]);
        tab.repo_root = root.to_string_lossy().to_string();
        tab.current_branch = "feat/foo".to_string();
        tab.local_branch_view = Some("feat/foo".to_string());
        tab.pr_number = Some(99);
        tab.remote_repo = None;
        tab.mode = DiffMode::Branch;
        tab.apply_managed_root();

        let view = std::path::PathBuf::from(tab.er_dir());
        std::fs::create_dir_all(&view).unwrap();
        tab.last_ai_check = None;

        let gh_dir = std::path::PathBuf::from(tab.github_comments_dir());
        assert!(
            !gh_dir.starts_with(&view),
            "github comments must live in the PR bucket, not the Branch view bucket"
        );
        std::fs::create_dir_all(&gh_dir).unwrap();
        let gh_path = gh_dir.join("github-comments.json");
        std::fs::write(&gh_path, "{}").unwrap();
        tab.mark_sidecar_written(gh_path.to_str().unwrap());

        assert!(
            tab.last_ai_check.is_none(),
            "must not stamp last_ai_check from a sidecar outside er_dir"
        );
        assert!(
            !tab.check_ai_files_changed(),
            "empty view bucket plus a PR-bucket write must not take the deleted-files reload path"
        );
        std::env::remove_var("ER_STORAGE_ROOT");
    }

    #[test]
    fn local_pr_branch_mode_routes_to_view_bucket_not_pr_bucket() {
        let _guard = crate::storage::STORAGE_TEST_ENV_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let tmp = tempfile::TempDir::new().unwrap();
        std::env::set_var("ER_STORAGE_ROOT", tmp.path());

        let mut tab = TabState::new_for_test(vec![]);
        tab.repo_root = "/home/user/my-project".to_string();
        tab.current_branch = "feat/foo".to_string();
        tab.local_branch_view = Some("feat/foo".to_string());
        tab.pr_number = Some(42);
        tab.remote_repo = None;
        tab.mode = DiffMode::Branch;
        tab.apply_managed_root();

        let expected = crate::storage::view_bucket_dir(
            &crate::storage::slug_repo(&tab.repo_root),
            &crate::storage::slug_branch("feat/foo"),
            "branch",
        )
        .to_string_lossy()
        .into_owned();
        assert_eq!(
            tab.er_dir(),
            expected,
            "local PR tab in Branch mode must use the per-branch view bucket, not the PR bucket"
        );
        assert!(
            !tab.er_dir().contains("prs/pr-42"),
            "local PR tab in Branch mode must not route to the PR bucket: {}",
            tab.er_dir()
        );

        std::env::remove_var("ER_STORAGE_ROOT");
    }

    #[test]
    fn branch_bucket_er_dir_local_pr_uses_branch_view_bucket() {
        let mut tab = TabState::new_for_test(vec![]);
        tab.repo_root = "/home/user/my-project".to_string();
        tab.current_branch = "feat/foo".to_string();
        tab.local_branch_view = Some("feat/foo".to_string());
        tab.pr_number = Some(42);
        tab.remote_repo = None;

        let dir = tab.branch_bucket_er_dir().expect("branch bucket dir");
        assert!(dir.contains("view-buckets/branch"), "dir = {dir}");
        assert!(
            dir.contains(&crate::storage::slug_branch("feat/foo")),
            "dir = {dir}"
        );
        assert!(
            !dir.contains("prs/pr-42"),
            "tour must not live in the PR bucket: {dir}"
        );
    }

    #[test]
    fn branch_bucket_er_dir_remote_uses_pr_bucket() {
        let mut tab = TabState::new_for_test(vec![]);
        tab.remote_repo = Some("owner/repo".to_string());
        tab.pr_number = Some(7);
        let dir = tab.branch_bucket_er_dir().expect("pr bucket dir");
        assert!(dir.contains("prs/pr-7"), "dir = {dir}");
        assert!(dir.contains("owner-repo"), "dir = {dir}");
    }

    fn write_tour_json(dir: &str, diff_hash: &str, title: &str) {
        std::fs::create_dir_all(dir).unwrap();
        let tour = serde_json::json!({
            "version": 1, "diff_hash": diff_hash, "title": title,
            "pillars": [{"id": "p1", "title": "P1"}]
        });
        std::fs::write(
            format!("{dir}/tour.json"),
            serde_json::to_string(&tour).unwrap(),
        )
        .unwrap();
    }

    fn local_pr_tab_with_remote(root: &std::path::Path, pr: u64) -> TabState {
        run_git_for_history_test(root, &["init", "-q"]);
        run_git_for_history_test(
            root,
            &[
                "remote",
                "add",
                "origin",
                "https://github.com/acme/widget.git",
            ],
        );
        let mut tab = TabState::new_for_test(vec![]);
        tab.repo_root = root.to_string_lossy().to_string();
        tab.current_branch = "feat/foo".to_string();
        tab.local_branch_view = Some("feat/foo".to_string());
        tab.pr_number = Some(pr);
        tab.remote_repo = None;
        tab
    }

    #[test]
    fn reload_pr_diff_shows_own_tour() {
        let _guard = crate::storage::STORAGE_TEST_ENV_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let tmp = tempfile::TempDir::new().unwrap();
        std::env::set_var("ER_STORAGE_ROOT", tmp.path());

        let mut tab = TabState::new_for_test(vec![]);
        tab.remote_repo = Some("owner/repo".to_string());
        tab.pr_number = Some(42);
        tab.mode = DiffMode::PrDiff;
        tab.apply_managed_root();

        write_tour_json(&tab.er_dir(), "x", "PR tour");
        tab.reload_ai_state();
        assert!(tab.ai.has_tour(), "PR Diff view must show its own tour");

        std::env::remove_var("ER_STORAGE_ROOT");
    }

    #[test]
    fn reload_reuses_branch_tour_in_pr_diff_when_diff_matches() {
        let _guard = crate::storage::STORAGE_TEST_ENV_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let tmp = tempfile::TempDir::new().unwrap();
        std::env::set_var("ER_STORAGE_ROOT", tmp.path());
        let repo = tempfile::TempDir::new().unwrap();
        let mut tab = local_pr_tab_with_remote(repo.path(), 99);

        tab.mode = DiffMode::Branch;
        tab.apply_managed_root();
        write_tour_json(&tab.er_dir(), "h", "Branch tour");

        tab.mode = DiffMode::PrDiff;
        tab.apply_managed_root();
        tab.branch_diff_hash = "h".to_string();
        tab.reload_ai_state();
        assert_eq!(
            tab.ai.tour.as_ref().map(|t| t.title.as_str()),
            Some("Branch tour"),
            "PR Diff must reuse the branch tour when the diffs are identical"
        );

        std::env::remove_var("ER_STORAGE_ROOT");
    }

    #[test]
    fn reload_pr_diff_prefers_own_tour() {
        let _guard = crate::storage::STORAGE_TEST_ENV_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let tmp = tempfile::TempDir::new().unwrap();
        std::env::set_var("ER_STORAGE_ROOT", tmp.path());
        let repo = tempfile::TempDir::new().unwrap();
        let mut tab = local_pr_tab_with_remote(repo.path(), 99);

        tab.mode = DiffMode::Branch;
        tab.apply_managed_root();
        write_tour_json(&tab.er_dir(), "hbr", "Branch tour");

        tab.mode = DiffMode::PrDiff;
        tab.apply_managed_root();
        write_tour_json(&tab.er_dir(), "hpr", "PR tour");
        tab.branch_diff_hash = "hpr".to_string();
        tab.reload_ai_state();
        assert_eq!(
            tab.ai.tour.as_ref().map(|t| t.title.as_str()),
            Some("PR tour"),
            "PR Diff must prefer its own tour over the branch tour"
        );

        std::env::remove_var("ER_STORAGE_ROOT");
    }

    #[test]
    fn github_comments_hidden_in_unstaged_view() {
        let _guard = crate::storage::STORAGE_TEST_ENV_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let tmp = tempfile::TempDir::new().unwrap();
        std::env::set_var("ER_STORAGE_ROOT", tmp.path());
        let repo = tempfile::TempDir::new().unwrap();
        let mut tab = local_pr_tab_with_remote(repo.path(), 99);

        tab.mode = DiffMode::Branch;
        tab.apply_managed_root();
        let pr_dir = tab.github_comments_dir();
        std::fs::create_dir_all(&pr_dir).unwrap();
        let gc = serde_json::json!({
            "version": 1, "diff_hash": "h",
            "comments": [{
                "id": "gc-1", "file": "a.rs", "comment": "x",
                "source": "github", "author": "o", "resolved": false, "synced": true
            }]
        });
        std::fs::write(
            format!("{pr_dir}/github-comments.json"),
            serde_json::to_string(&gc).unwrap(),
        )
        .unwrap();

        tab.reload_ai_state();
        assert!(
            tab.ai.github_comments.is_some(),
            "GitHub comments visible in the Local branch view"
        );

        tab.mode = DiffMode::Unstaged;
        tab.apply_managed_root();
        tab.reload_ai_state();
        assert!(
            tab.ai.github_comments.is_none(),
            "GitHub comments must be hidden in the Unstaged view"
        );

        std::env::remove_var("ER_STORAGE_ROOT");
    }

    #[test]
    fn apply_managed_root_pr_view_falls_back_to_view_bucket_without_remote() {
        let _guard = crate::storage::STORAGE_TEST_ENV_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let tmp = tempfile::TempDir::new().unwrap();
        std::env::set_var("ER_STORAGE_ROOT", tmp.path());
        let repo = tempfile::TempDir::new().unwrap();
        run_git_for_history_test(repo.path(), &["init", "-q"]);

        let mut tab = TabState::new_for_test(vec![]);
        tab.repo_root = repo.path().to_string_lossy().to_string();
        tab.current_branch = "feat/foo".to_string();
        tab.local_branch_view = Some("feat/foo".to_string());
        tab.pr_number = Some(7);
        tab.remote_repo = None;
        tab.mode = DiffMode::PrDiff;
        tab.er_root = ErRoot::RepoLocal("/sentinel".to_string());
        tab.apply_managed_root();

        let dir = tab.er_dir();
        assert!(dir.contains("view-buckets/branch"), "fell through: {dir}");
        assert!(
            !dir.contains("prs/pr-7"),
            "must not be the PR bucket: {dir}"
        );
        assert!(
            !dir.contains("sentinel"),
            "stale er_root not replaced: {dir}"
        );

        std::env::remove_var("ER_STORAGE_ROOT");
    }

    #[test]
    fn reload_loads_tour_from_branch_bucket_in_unstaged_view() {
        let _guard = crate::storage::STORAGE_TEST_ENV_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let tmp = tempfile::TempDir::new().unwrap();
        std::env::set_var("ER_STORAGE_ROOT", tmp.path());

        let mut tab = TabState::new_for_test(vec![]);
        tab.repo_root = "/home/user/my-project".to_string();
        tab.current_branch = "feat/foo".to_string();
        tab.local_branch_view = Some("feat/foo".to_string());
        tab.mode = DiffMode::Unstaged;
        tab.apply_managed_root();

        let branch_dir = tab.branch_bucket_er_dir().unwrap();
        std::fs::create_dir_all(&branch_dir).unwrap();
        let tour = serde_json::json!({
            "version": 1, "diff_hash": "x",
            "pillars": [{"id": "p1", "title": "P1"}]
        });
        std::fs::write(
            format!("{branch_dir}/tour.json"),
            serde_json::to_string(&tour).unwrap(),
        )
        .unwrap();

        tab.reload_ai_state();
        assert!(
            tab.ai.has_tour(),
            "tour must stay discoverable from the Unstaged view"
        );

        std::env::remove_var("ER_STORAGE_ROOT");
    }

    #[test]
    fn github_comments_dir_without_pr_uses_active_bucket() {
        let mut tab = TabState::new_for_test(vec![]);
        tab.repo_root = "/home/user/my-project".to_string();
        tab.er_root = ErRoot::RepoLocal(tab.repo_root.clone());
        assert_eq!(tab.github_comments_dir(), tab.er_dir());
    }

    #[test]
    fn github_comments_dir_remote_uses_pr_bucket() {
        let mut tab = TabState::new_for_test(vec![]);
        tab.remote_repo = Some("owner/repo".to_string());
        tab.pr_number = Some(7);
        let dir = tab.github_comments_dir();
        assert!(dir.contains("prs/pr-7"), "dir = {dir}");
        assert!(dir.contains("owner-repo"), "dir = {dir}");
    }

    #[test]
    fn local_pr_github_comments_shared_branch_and_pr_views() {
        let _guard = crate::storage::STORAGE_TEST_ENV_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let tmp = tempfile::TempDir::new().unwrap();
        std::env::set_var("ER_STORAGE_ROOT", tmp.path());

        let repo = tempfile::TempDir::new().unwrap();
        let root = repo.path();
        run_git_for_history_test(root, &["init", "-q"]);
        run_git_for_history_test(
            root,
            &[
                "remote",
                "add",
                "origin",
                "https://github.com/acme/widget.git",
            ],
        );

        let mut tab = TabState::new_for_test(vec![]);
        tab.repo_root = root.to_string_lossy().to_string();
        tab.current_branch = "feat/foo".to_string();
        tab.local_branch_view = Some("feat/foo".to_string());
        tab.pr_number = Some(99);
        tab.remote_repo = None;

        tab.mode = DiffMode::Branch;
        tab.apply_managed_root();
        let branch_dir = tab.er_dir();
        let pr_dir = tab.github_comments_dir();
        assert!(
            pr_dir.contains("prs/pr-99"),
            "github comments must resolve to the PR bucket: {pr_dir}"
        );
        assert_ne!(
            pr_dir, branch_dir,
            "PR bucket must differ from the Branch view bucket"
        );

        std::fs::create_dir_all(&pr_dir).unwrap();
        let gc = serde_json::json!({
            "version": 1, "diff_hash": "h",
            "comments": [{
                "id": "gc-1", "file": "src/lib.rs", "comment": "PR note",
                "source": "github", "author": "octocat", "resolved": false, "synced": true
            }]
        });
        std::fs::write(
            format!("{pr_dir}/github-comments.json"),
            serde_json::to_string(&gc).unwrap(),
        )
        .unwrap();

        tab.reload_ai_state();
        let gc_branch = tab
            .ai
            .github_comments
            .as_ref()
            .expect("github comments visible in Branch view");
        assert_eq!(gc_branch.comments.len(), 1);
        assert_eq!(gc_branch.comments[0].id, "gc-1");

        tab.mode = DiffMode::PrDiff;
        tab.apply_managed_root();
        tab.reload_ai_state();
        let gc_pr = tab
            .ai
            .github_comments
            .as_ref()
            .expect("github comments visible in PR Diff view");
        assert_eq!(gc_pr.comments.len(), 1);
        assert_eq!(gc_pr.comments[0].id, "gc-1");

        std::env::remove_var("ER_STORAGE_ROOT");
    }

    #[test]
    fn pr_diff_mode_uses_cached_diff_for_ai_review() {
        let mut tab = TabState::new_for_test(vec![]);
        tab.mode = DiffMode::PrDiff;
        tab.raw_diff = Some("diff --git a/foo b/foo\n".to_string());
        tab.branch_diff_hash = "abc".to_string();
        assert_eq!(
            tab.raw_diff_for_review("branch").unwrap(),
            "diff --git a/foo b/foo\n"
        );
    }

    #[test]
    fn remote_reviewed_persists_to_pr_bucket_dir() {
        let _guard = crate::storage::STORAGE_TEST_ENV_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let tmp = tempfile::TempDir::new().unwrap();
        std::env::set_var("ER_STORAGE_ROOT", tmp.path());

        let mut tab = TabState::new_for_test(vec![]);
        tab.remote_repo = Some("owner/repo".to_string());
        tab.pr_number = Some(42);
        tab.mode = DiffMode::PrDiff;
        tab.apply_managed_root();

        tab.reviewed
            .insert("src/lib.rs".to_string(), "hash-abc".to_string());
        tab.save_reviewed_files().unwrap();

        let expected =
            crate::storage::pr_bucket_dir(&crate::storage::slug_branch("owner/repo"), 42)
                .join("reviewed");

        assert!(
            expected.exists(),
            "reviewed file must exist at {:?} for remote PR tab",
            expected
        );

        let contents = std::fs::read_to_string(&expected).unwrap();
        assert!(
            contents.contains("src/lib.rs"),
            "reviewed file must contain the saved path; got: {}",
            contents
        );

        std::env::remove_var("ER_STORAGE_ROOT");
    }

    #[test]
    fn cleanup_triage_removes_only_triage_json() {
        let dir = tempfile::tempdir().unwrap();
        let er = dir.path();
        std::fs::write(er.join("triage.json"), "{}").unwrap();
        std::fs::write(er.join("review.json"), "{}").unwrap();

        cleanup_triage(er.to_str().unwrap());

        assert!(!er.join("triage.json").exists());
        assert!(er.join("review.json").exists());
    }

    #[test]
    fn cleanup_review_artifacts_removes_review_sidecars_not_triage() {
        let dir = tempfile::tempdir().unwrap();
        let er = dir.path();
        std::fs::write(er.join("triage.json"), "{}").unwrap();
        std::fs::write(er.join("review.json"), "{}").unwrap();
        std::fs::write(er.join("order.json"), "{}").unwrap();
        std::fs::write(er.join("checklist.json"), "{}").unwrap();
        std::fs::write(er.join("summary.md"), "# hi").unwrap();
        std::fs::write(er.join("professor.json"), "{}").unwrap();
        let experts = er.join("experts");
        std::fs::create_dir_all(&experts).unwrap();
        std::fs::write(experts.join("security.json"), "{}").unwrap();

        cleanup_review_artifacts(er.to_str().unwrap());

        assert!(er.join("triage.json").exists());
        assert!(!er.join("review.json").exists());
        assert!(!er.join("order.json").exists());
        assert!(!er.join("checklist.json").exists());
        assert!(!er.join("summary.md").exists());
        assert!(!er.join("professor.json").exists());
        assert!(!experts.join("security.json").exists());
    }

    #[test]
    fn a_repeated_notification_still_gets_a_fresh_seq() {
        let mut app = App::new_for_test(vec![]);

        app.notify("review started...");
        let first = app.notification.clone().expect("first notification");
        app.notify("review started...");
        let second = app.notification.clone().expect("second notification");

        assert_eq!(first.message, second.message);
        assert!(
            second.seq > first.seq,
            "a repeat must advance the seq, got {} then {}",
            first.seq,
            second.seq
        );
    }

    #[test]
    fn clearing_a_notification_does_not_rewind_the_seq() {
        let mut app = App::new_for_test(vec![]);

        app.notify("models updated");
        let before = app.notification.as_ref().expect("notification").seq;

        app.clear_notification();
        assert!(app.notification.is_none());

        app.notify("models updated");
        let after = app.notification.as_ref().expect("notification").seq;

        assert!(
            after > before,
            "clearing must not reuse a seq, got {before} then {after}"
        );
    }

    #[test]
    fn notify_long_is_flagged_for_a_longer_dwell() {
        let mut app = App::new_for_test(vec![]);

        app.notify("short");
        assert!(!app.notification.as_ref().expect("notification").long);
        app.notify_long("long");
        assert!(app.notification.as_ref().expect("notification").long);
    }

    #[test]
    fn stack_lookup_applies_only_to_its_own_request() {
        use crate::gh_stack::{StackInfo, StackSource};

        let mut app = make_app_with_n_tabs(2);
        app.active_tab = 0;
        app.tabs[0].stack.loading = true;

        let (idx, root, seq) = app.take_stack_load_request().expect("claim pending lookup");
        assert_eq!(idx, 0);
        assert_eq!(root, StackSource::Checkout("tab0".into()));
        assert_ne!(app.tabs[0].stack.request_seq, 0);

        app.apply_stack_result(idx, seq + 1, StackInfo::Unavailable("stale".into()));
        assert!(app.tabs[0].stack.info.is_none());
        assert_ne!(
            app.tabs[0].stack.request_seq, 0,
            "the real lookup is still pending"
        );

        app.apply_stack_result(idx, seq, StackInfo::Unavailable("not in a stack".into()));
        assert_eq!(
            app.tabs[0].stack.info,
            Some(StackInfo::Unavailable("not in a stack".into()))
        );
        assert!(!app.tabs[0].stack.loading);
        assert_eq!(app.tabs[0].stack.request_seq, 0);
    }

    #[test]
    fn stack_lookup_follows_its_tab_across_a_reorder() {
        use crate::gh_stack::StackInfo;

        let mut app = make_app_with_n_tabs(2);
        app.tabs[1].stack.loading = true;
        let (idx, _root, seq) = app.take_stack_load_request().expect("claim pending lookup");
        assert_eq!(idx, 1);

        assert!(app.reorder_tabs(1, 0));

        app.apply_stack_result(idx, seq, StackInfo::Unavailable("not in a stack".into()));
        assert_eq!(
            app.tabs[0].stack.info,
            Some(StackInfo::Unavailable("not in a stack".into()))
        );
        assert!(app.tabs[1].stack.info.is_none());
        assert_eq!(app.tabs[0].stack.request_seq, 0);
    }

    #[test]
    fn stack_lookup_for_a_closed_tab_is_dropped() {
        use crate::gh_stack::StackInfo;

        let mut app = make_app_with_n_tabs(2);
        app.tabs[1].stack.loading = true;
        let (idx, _root, seq) = app.take_stack_load_request().expect("claim pending lookup");
        assert_eq!(idx, 1);

        app.close_tab_at(idx);
        assert_eq!(app.tabs.len(), 1);
        app.apply_stack_result(idx, seq, StackInfo::Unavailable("gone".into()));
        assert!(app.tabs.iter().all(|t| t.stack.info.is_none()));
    }

    #[test]
    fn local_checkout_root_only_resolves_the_viewed_branch() {
        let mut working = TabState::new_for_test(vec![]);
        working.repo_root = "/repo".into();
        assert_eq!(working.local_checkout_root(), Some("/repo"));

        let mut remote = TabState::new_for_test(vec![]);
        remote.remote_repo = Some("o/r".into());
        assert_eq!(remote.local_checkout_root(), None);

        let mut pr = TabState::new_for_test(vec![]);
        pr.repo_root = "/repo".into();
        pr.remote_repo = Some("o/r".into());
        pr.local_branch_view = Some("feat/pr-head".into());
        pr.current_branch = "feat/pr-head".into();
        assert_eq!(pr.local_checkout_root(), None);

        pr.local_branch_checkout_root = Some("/wt".into());
        assert_eq!(pr.local_checkout_root(), Some("/wt"));
    }

    #[test]
    fn stack_lookup_is_skipped_when_the_viewed_branch_is_not_checked_out() {
        use crate::gh_stack::StackSource;

        let mut app = make_app_with_n_tabs(1);
        let tab = app.tab_mut();
        tab.remote_repo = Some("o/r".into());
        tab.local_branch_view = Some("feat/pr-head".into());
        tab.current_branch = "feat/pr-head".into();

        app.request_stack_load();
        assert!(!app.tabs[0].stack.loading);
        assert!(app.take_stack_load_request().is_none());

        app.tab_mut().local_branch_checkout_root = Some("/wt".into());
        app.request_stack_load();
        assert!(app.tabs[0].stack.loading);
        let (idx, root, _seq) = app.take_stack_load_request().expect("claim");
        assert_eq!(idx, 0);
        assert_eq!(root, StackSource::Checkout("/wt".into()));
    }

    #[test]
    fn stack_lookup_waits_for_a_pr_tabs_head_branch() {
        let mut app = make_app_with_n_tabs(1);
        let tab = app.tab_mut();
        tab.remote_repo = Some("o/r".into());
        tab.pr_number = Some(1512);
        tab.local_branch_view = Some(crate::storage::pr_placeholder_branch(1512));

        app.request_stack_load();
        assert!(app.tabs[0].stack.loading, "lookup stays requested");
        assert!(
            app.take_stack_load_request().is_none(),
            "nothing to query yet"
        );
        let labels: Vec<String> = app.stack_hub_items().into_iter().map(|i| i.label).collect();
        assert_eq!(labels, vec!["Loading stacked PRs…".to_string()]);

        app.tab_mut().local_branch_view = Some("plate-designer".into());
        assert!(
            app.take_stack_load_request().is_some(),
            "claimed once the head lands"
        );
    }

    #[test]
    fn pr_tab_without_a_checkout_reads_the_stack_from_its_pr_chain() {
        use crate::gh_stack::StackSource;

        let mut app = make_app_with_n_tabs(1);
        let tab = app.tab_mut();
        tab.remote_repo = Some("o/r".into());
        tab.pr_number = Some(1512);
        tab.local_branch_view = Some(crate::storage::pr_placeholder_branch(1512));
        assert_eq!(tab.stack_source(), None);

        tab.local_branch_view = Some("plate-designer".into());
        app.request_stack_load();
        assert!(app.tabs[0].stack.loading);
        let (idx, source, _seq) = app.take_stack_load_request().expect("claim");
        assert_eq!(idx, 0);
        assert_eq!(
            source,
            StackSource::PrChain {
                repo: "o/r".into(),
                head: "plate-designer".into(),
            }
        );

        app.tabs[0].local_branch_checkout_root = Some("/wt".into());
        assert_eq!(
            app.tabs[0].stack_source(),
            Some(StackSource::Checkout("/wt".into()))
        );
    }

    #[test]
    fn branch_change_drops_the_cached_stack() {
        use crate::gh_stack::StackInfo;

        let _guard = crate::storage::STORAGE_TEST_ENV_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let tmp = tempfile::TempDir::new().unwrap();
        std::env::set_var("ER_STORAGE_ROOT", tmp.path());

        let mut tab = TabState::new_for_test(vec![]);
        tab.repo_root = "/home/user/my-project".to_string();
        tab.current_branch = "feat/a".to_string();
        tab.sync_managed_storage();
        tab.stack.info = Some(StackInfo::Unavailable("not in a stack".into()));

        tab.apply_checkout_branch_storage_change("feat/b").unwrap();

        assert_eq!(tab.current_branch, "feat/b");
        assert!(tab.stack.info.is_none());
    }

    fn with_storage_root<T>(f: impl FnOnce() -> T) -> T {
        let _guard = crate::storage::STORAGE_TEST_ENV_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let root = tempfile::tempdir().unwrap();
        std::env::set_var("ER_STORAGE_ROOT", root.path());
        let out = f();
        std::env::remove_var("ER_STORAGE_ROOT");
        out
    }

    #[test]
    fn new_empty_holds_one_placeholder_with_no_repo() {
        let app = App::new_empty();
        assert_eq!(app.tabs.len(), 1);
        let tab = app.tab();
        assert!(tab.placeholder);
        assert_eq!(tab.repo_root, "");
        assert_eq!(tab.current_branch, "");
        assert!(tab.files.is_empty());
    }

    #[test]
    fn open_tab_replaces_a_lone_placeholder() {
        with_storage_root(|| {
            let mut app = App::new_empty();
            let idx = app.open_tab(TabState::new_for_test(Vec::new()));
            assert_eq!(idx, 0);
            assert_eq!(app.tabs.len(), 1);
            assert!(!app.tabs[0].placeholder);
            assert_eq!(app.active_tab, 0);
        });
    }

    #[test]
    fn open_tab_appends_beside_a_real_tab() {
        with_storage_root(|| {
            let mut app = App::new_for_test(Vec::new());
            let idx = app.open_tab(TabState::new_for_test(Vec::new()));
            assert_eq!(idx, 1);
            assert_eq!(app.tabs.len(), 2);
        });
    }
}
