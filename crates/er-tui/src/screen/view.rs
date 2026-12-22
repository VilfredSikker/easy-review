use er_service::front_end::config::{ConfigItem, SettingsScope};
use er_service::front_end::git::Worktree;
use er_service::front_end::review_flow_driver::ReviewFlowResults;
use std::collections::HashSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SplitSide {
    Old,
    New,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TourPillar {
    pub id: String,
    pub title: String,
    pub description: String,
    pub importance: u32,
    pub foundation: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputMode<'a> {
    Normal,
    Search,
    Comment,
    Confirm(ConfirmAction<'a>),
    Filter,
    Commit,
    RemoteUrl,
    BaseBranch,
    DismissReason {
        kind_label: &'static str,
        remember: bool,
    },
    ReviewSummary,
    MemoryText,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfirmAction<'a> {
    DeleteComment { delete: bool, close: bool },
    DismissFinding,
    ApplyFix { file: &'a str, line: usize },
    DeleteWatchedFile { path: &'a str },
    Push,
    CleanupQuestions { count: usize },
    CleanupReviews { count: usize },
    RunAgentReview,
    RunAgentQuestions,
    RunAgentNotes,
    ApprovePR,
    RemoveReviewComment,
    DeleteMemory,
}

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
    Memory,
}

impl HubKind {
    pub const fn title(self) -> &'static str {
        match self {
            Self::Git => "GIT",
            Self::Ai => "AI",
            Self::AiProvider => "AI PROVIDER",
            Self::AiModel => "AI MODEL",
            Self::AiEffort => "EFFORT",
            Self::AiExpert => "SPECIALIZED REVIEW",
            Self::Verify | Self::VerifyPackage => "VERIFY",
            Self::Help => "HELP",
            Self::Open => "OPEN",
            Self::Copy => "COPY",
            Self::Memory => "MEMORY",
        }
    }
}

/// One row of a modal hub. The renderer needs to know only whether a row
/// opens a stacked PR, which has a second key, so the action itself stays
/// with the hub that built the row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HubItem {
    pub label: String,
    pub hint: String,
    pub description: String,
    pub is_header: bool,
    pub enabled: bool,
    pub opens_stack_pr: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirEntry {
    pub name: String,
    pub is_dir: bool,
    pub is_git_repo: bool,
}

#[derive(Debug, Clone, Copy)]
pub struct ConfigEditState<'a> {
    pub item_index: usize,
    pub buffer: &'a String,
}

/// The open popup. Lists whose rows are engine types are held as converted rows
/// by the view cache; every other list is borrowed.
#[derive(Debug, Clone, Copy)]
pub enum OverlayData<'a> {
    WorktreePicker {
        worktrees: &'a [Worktree],
        selected: usize,
    },
    DirectoryBrowser {
        current_path: &'a str,
        entries: &'a [DirEntry],
        selected: usize,
    },
    FilterHistory {
        history: &'a [String],
        selected: usize,
        preset_count: usize,
    },
    ModalHub {
        kind: HubKind,
        title: Option<&'a str>,
        items: &'a [HubItem],
        selected: usize,
    },
    ConfigHub {
        tab: SettingsScope,
        items: &'a [ConfigItem],
        selected: usize,
        editing: Option<ConfigEditState<'a>>,
    },
    ExportPicker {
        include_comments: bool,
        include_findings: bool,
        include_questions: bool,
        include_notes: bool,
        selected: usize,
    },
    ReviewFlowProgress {
        er_dir: &'a str,
        flow: &'a er_service::front_end::ai::review_flow::ReviewFlow,
        selected: usize,
        detail_scroll: usize,
    },
    ReviewFlowResults {
        results: &'a ReviewFlowResults,
        selected: usize,
        selected_ids: &'a HashSet<String>,
        detail_scroll: usize,
    },
    RepoSetup {
        setup: &'a er_protocol::RepoSetup,
        pane: SetupPane,
        progress: &'a [String],
        scroll: usize,
        auto: bool,
    },
}

pub use super::setup::SetupPane;
