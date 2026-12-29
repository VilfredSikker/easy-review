use std::sync::mpsc::Sender;
use std::sync::Arc;

use crate::review_flow::arena::{ArenaBatchStartParams, ArenaDiffPreview, ArenaStartParams};
use crate::review_flow::driver::ReviewFlowInputs;
use crate::tab_key::TabKey;
use er_agent::job::{JobError, JobProgress};
use er_agent::jobs::{JobId, JobResult, JobSubmission};
use er_core::arena::model::{ArenaScope, ReviewerRef, Verdict};
use er_core::code_fix::FixEdit;
use er_core::config::ErConfig;
use er_core::tab_identity::DiffMode;
use er_core::tabs_record::TabDescriptor;
use er_core::task_target::BackgroundTaskTarget;
use er_github::actions::MergeMethod;
use serde::Deserialize;

use er_core::freshness::RemoteTips;

#[derive(Clone, Debug)]
pub enum Command {
    OpenTarget {
        target: OpenTarget,
    },
    #[cfg(test)]
    Ping,
    #[cfg(test)]
    PortProbe,
    #[cfg(any(test, feature = "test-support"))]
    Stall,
    #[cfg(any(test, feature = "test-support"))]
    Hold,

    ToggleReviewed {
        context: TabContext,
        path: String,
    },
    MarkReviewed {
        context: TabContext,
        path: String,
        reviewed: bool,
    },
    BulkReviewPillar {
        context: TabContext,
        pillar_id: String,
        reviewed: bool,
    },
    AddQuestion {
        context: TabContext,
        target: AnnotationTarget,
        body: String,
        side: Option<String>,
        client_id: Option<String>,
        reply_to: Option<String>,
        finding_ref: Option<String>,
    },
    AddNote {
        context: TabContext,
        target: AnnotationTarget,
        body: String,
        side: Option<String>,
        client_id: Option<String>,
        reply_to: Option<String>,
        finding_ref: Option<String>,
    },
    AddDocumentThread {
        context: TabContext,
        file: String,
        line: usize,
        line_end: Option<usize>,
        kind: AnnotationKind,
        body: String,
        source: String,
    },
    PlaceDocumentThreads {
        context: TabContext,
        file: String,
        preview_key: String,
        source: String,
    },
    ReplyToThread {
        context: TabContext,
        parent_id: String,
        body: String,
        client_id: Option<String>,
    },
    UpdateThreadMessage {
        context: TabContext,
        id: String,
        body: String,
    },
    DeleteThread {
        context: TabContext,
        id: String,
    },
    WriteBrowserAnnotations {
        context: TabContext,
        write: crate::browser_annotations::BrowserAnnotationWrite,
    },
    ResolveThread {
        context: TabContext,
        id: String,
    },
    PromoteToNote {
        context: TabContext,
        id: String,
        body: Option<String>,
    },
    ReplyToFinding {
        context: TabContext,
        finding_id: String,
        body: String,
        ai_assist: bool,
        client_id: Option<String>,
    },
    DismissFinding {
        context: TabContext,
        finding_id: String,
        disposition: er_core::dispositions::DispositionKind,
        reason: Option<String>,
        remember: bool,
    },
    ReadMemory {
        context: TabContext,
    },
    EditMemory {
        context: TabContext,
        edit: er_protocol::MemoryEdit,
    },
    SetFindingResolved {
        context: TabContext,
        finding_id: String,
        resolved: bool,
    },
    ApplyFindingFix {
        context: TabContext,
        finding_id: String,
        edit: FixEdit,
    },
    RemoveFindingThread {
        context: TabContext,
        finding_id: String,
    },
    UpdateFindingResponse {
        context: TabContext,
        finding_id: String,
        response_id: String,
        body: String,
    },
    DeleteFindingResponse {
        context: TabContext,
        finding_id: String,
        response_id: String,
    },
    ToggleChecklistItem {
        context: TabContext,
        index: usize,
    },
    DeleteReviewArtifact {
        context: TabContext,
        artifact: ReviewArtifact,
    },
    DeleteDiagram {
        context: TabContext,
        id: String,
    },

    ClearQuestionsAndNotes {
        context: TabContext,
    },
    ClearQuestionAnswers {
        context: TabContext,
    },
    ClearNoteReplies {
        context: TabContext,
    },

    SubmitAiReply {
        key: TabKey,
        context: TabContext,
        target: AnnotationTarget,
        body: String,
        kind: er_core::comments::CommentType,
        reply_to: String,
        ai_action: Option<String>,
    },
    AppendFindingResponse {
        key: TabKey,
        context: TabContext,
        finding_id: String,
        body: String,
    },

    StartJob {
        job: JobId,
        submission: JobSubmission,
        result: Sender<JobResult>,
    },
    CancelJob {
        job: JobId,
    },
    Reconcile {
        buckets: Vec<String>,
    },
    Arena(ArenaCommand),
    Flow(FlowCommand),

    AddComment {
        context: TabContext,
        target: AnnotationTarget,
        body: String,
        side: Option<String>,
        client_id: Option<String>,
    },
    ReplyToGithubThread {
        context: TabContext,
        parent_id: String,
        body: String,
        client_id: Option<String>,
    },
    SetGithubThreadResolved {
        context: TabContext,
        id: String,
        resolved: bool,
    },
    DeleteGithubComment {
        context: TabContext,
        id: String,
    },
    UpdateGithubComment {
        context: TabContext,
        id: String,
        body: String,
    },
    PromoteToComment {
        context: TabContext,
        id: String,
        body: Option<String>,
    },
    PromoteFindingToComment {
        context: TabContext,
        finding_id: String,
        body: Option<String>,
    },

    SyncGithubComments {
        context: TabContext,
        source: SyncSource,
    },
    GetPendingReview {
        context: TabContext,
    },
    AddPendingReviewComment {
        context: TabContext,
        target: ReviewLineTarget,
        body: String,
        expected_head: String,
    },
    RemovePendingReviewComment {
        context: TabContext,
        comment_node_id: String,
    },
    SubmitPendingReview {
        context: TabContext,
        event: ReviewEvent,
        summary: String,
        expected_head: String,
    },

    PostGithubPrComment {
        context: TabContext,
        body: String,
        client_id: Option<String>,
    },
    PostGithubLineComment {
        context: TabContext,
        target: ReviewLineTarget,
        body: String,
        client_id: Option<String>,
    },
    SubmitGithubPrDecision {
        context: TabContext,
        event: ReviewEvent,
        summary: String,
        expected_head: String,
    },
    RunGithubPrAction {
        pr: PrRef,
        action: PrActionRequest,
        cached: Option<Box<crate::app_records::sidebar::GithubStatusRecord>>,
    },

    LoadTab {
        key: TabKey,
        tab: TabDescriptor,
        mode: Option<DiffMode>,
    },
    RefreshDiff {
        key: TabKey,
        force: bool,
        adopt_head_oid: Option<String>,
        background: bool,
    },
    SetRemoteTips {
        key: TabKey,
        tips: RemoteTips,
    },
    SetDiffMode {
        key: TabKey,
        mode: DiffMode,
        pr_number: Option<u64>,
    },
    SelectCommit {
        key: TabKey,
        sha: String,
    },
    ExitHistory {
        key: TabKey,
    },
    LoadMoreHistory {
        key: TabKey,
    },
    ChangeBase {
        key: TabKey,
        base: String,
    },
    ParseFiles {
        key: TabKey,
        paths: Vec<String>,
        expand: bool,
    },
    CompactFiles {
        key: TabKey,
        paths: Vec<String>,
    },
    SetFileContext {
        key: TabKey,
        path: String,
        lines: usize,
    },
    ReloadSidecars {
        key: TabKey,
    },
    DropTab {
        key: TabKey,
    },
    RefreshStack {
        key: TabKey,
    },
    LoadBranchPr {
        key: TabKey,
        number: u64,
    },

    StageFile {
        key: TabKey,
        path: String,
    },
    UnstageFile {
        key: TabKey,
        path: String,
    },
    StageAll {
        key: TabKey,
    },
    Commit {
        key: TabKey,
        message: String,
    },
    Push {
        key: TabKey,
    },
    SaveWatchedSnapshot {
        key: TabKey,
        path: String,
    },
    DeleteWatchedFile {
        key: TabKey,
        path: String,
    },
    ListWorktrees {
        key: TabKey,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SyncSource {
    Manual { force: bool },
    Background { head_oid: Option<String> },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReviewLineTarget {
    pub file: String,
    pub line_num: usize,
    pub line_num_end: Option<usize>,
    pub side: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReviewEvent {
    Approve,
    RequestChanges,
    Comment,
}

impl ReviewEvent {
    pub fn parse(mode: &str) -> Option<Self> {
        match mode {
            "APPROVE" => Some(Self::Approve),
            "REQUEST_CHANGES" => Some(Self::RequestChanges),
            "COMMENT" => Some(Self::Comment),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Approve => "APPROVE",
            Self::RequestChanges => "REQUEST_CHANGES",
            Self::Comment => "COMMENT",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct PrRef {
    pub owner: String,
    pub repo: String,
    pub number: u64,
}

#[derive(Clone, Debug)]
pub enum FlowCommand {
    Start {
        context: FlowContext,
        scope: String,
        full: bool,
    },
    Rerun {
        context: FlowContext,
        er_dir: String,
        scope: String,
    },
    Confirm {
        context: FlowContext,
        er_dir: String,
    },
    Decline {
        er_dir: String,
    },
    RunStandard {
        context: FlowContext,
        er_dir: String,
    },
    Cancel {
        er_dir: String,
    },
    AcceptFindings {
        er_dir: String,
        run_id: String,
        finding_ids: Vec<String>,
        current: Option<AcceptanceDiff>,
    },
    SaveVerdicts {
        er_dir: String,
        run_id: String,
    },
}

#[derive(Clone, Debug)]
pub struct FlowContext {
    pub config: Arc<ErConfig>,
    pub effort: Option<String>,
    pub view: Result<ReviewFlowInputs, String>,
}

#[derive(Clone, Debug)]
pub struct AcceptanceDiff {
    pub target: BackgroundTaskTarget,
    pub diff: Result<String, String>,
}

#[derive(Clone, Debug)]
pub enum ArenaCommand {
    Estimate {
        arena: ArenaContext,
        scope: ArenaScope,
        files: Option<Vec<String>>,
        reviewers: Vec<ReviewerRef>,
        rounds: Option<u8>,
        arbiter: Option<ReviewerRef>,
    },
    EstimateBatch {
        arena: ArenaContext,
        params: ArenaBatchStartParams,
    },
    StartRun {
        arena: ArenaContext,
        params: ArenaStartParams,
    },
    StartBatch {
        arena: ArenaContext,
        params: ArenaBatchStartParams,
    },
    ValidateFindings {
        arena: ArenaContext,
    },
    AcceptFindings {
        arena: ArenaContext,
        run_id: String,
        finding_ids: Option<Vec<String>>,
    },
    Delete {
        arena: ArenaContext,
        run_id: String,
    },
    Cancel {
        run_id: String,
    },
    Override {
        arena: ArenaContext,
        run_id: String,
        finding_id: String,
        verdict: Verdict,
        note: String,
    },
}

#[derive(Clone, Debug)]
pub struct ArenaContext {
    pub tab: TabContext,
    pub branch_ref: String,
    pub config: Arc<ErConfig>,
    pub buckets: Vec<String>,
    pub review_hash: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum JobOutcome {
    Completed { success: bool },
    Failed { message: String },
    Cancelled,
    TimedOut,
}

impl JobOutcome {
    pub fn of(result: &JobResult) -> Self {
        match result {
            Ok(output) => Self::Completed {
                success: output.status.success(),
            },
            Err(JobError::Cancelled) => Self::Cancelled,
            Err(JobError::TimedOut(_)) => Self::TimedOut,
            Err(error) => Self::Failed {
                message: error.to_string(),
            },
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TabContext {
    pub er_dir: String,
    pub comments_dir: String,
    pub is_remote: bool,
    pub repo_root: String,
    pub base_branch: String,
    pub scope: String,
    pub remote_repo: Option<String>,
    pub pr_number: Option<u64>,
    pub pr_head_ref: Option<String>,
    pub local_branch_view: Option<String>,
    pub checkout_root: Option<String>,
    pub branch_diff_hash: String,
    pub diff_hash: String,
    pub head_oid: Option<String>,
}

impl TabContext {
    pub fn workspace_key(&self) -> String {
        let root = (!self.is_remote).then_some(self.repo_root.as_str());
        er_core::tab_identity::workspace_key(root, self.remote_repo.as_deref().unwrap_or(""))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AnnotationTarget {
    pub file: String,
    pub hunk_idx: usize,
    pub line_num: Option<usize>,
    pub line_num_end: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReviewArtifact {
    Triage,
    Review,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnnotationKind {
    Question,
    Note,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OpenTarget {
    PrUrl {
        url: String,
        repo_root: String,
    },
    RemotePr {
        owner: String,
        repo: String,
        number: u64,
        repo_root: String,
    },
    PrReview {
        project_id: String,
        remote: String,
        pr_number: u64,
        repo_root: String,
    },
}

impl OpenTarget {
    pub fn repo_root(&self) -> &str {
        match self {
            Self::PrUrl { repo_root, .. }
            | Self::RemotePr { repo_root, .. }
            | Self::PrReview { repo_root, .. } => repo_root,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkspaceTarget {
    pub repo_root: String,
    pub remote: String,
    pub pr_number: Option<u64>,
    pub branch: Option<String>,
    pub label: String,
    pub pr_state: Option<String>,
}

impl WorkspaceTarget {
    pub fn workspace_key(&self) -> String {
        er_core::tab_identity::workspace_key(Some(&self.repo_root), &self.remote)
    }
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PrActionRequest {
    Merge {
        method: MergeMethod,
        #[serde(default)]
        auto: bool,
        #[serde(default)]
        admin: bool,
        expected_head: String,
        #[serde(default)]
        delete_branch: bool,
    },
    DisableAutoMerge,
    UpdateBranch {
        #[serde(default)]
        rebase: bool,
    },
    Close,
    Reopen,
    MarkReady,
    ConvertToDraft,
    DeleteBranch,
    RestoreBranch,
}

impl PrActionRequest {
    pub fn from_wire(action: &er_protocol::PrAction) -> Result<Self, String> {
        serde_json::to_value(action)
            .and_then(serde_json::from_value)
            .map_err(|e| e.to_string())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Reply {
    TargetOpened(WorkspaceTarget),
    AnnotationWritten {
        id: String,
    },
    ReviewedChanged {
        changed: usize,
    },
    ThreadChanged {
        path: String,
    },
    BrowserAnnotationsWritten {
        row: Option<Box<er_core::browser_annotations::BrowserAnnotation>>,
    },
    NotePromoted {
        id: String,
    },
    CommentPromoted {
        id: String,
    },
    FindingReplied {
        root_id: String,
        reply_id: String,
    },
    AiWritten,
    DocumentThreadsPlaced {
        tabs: usize,
    },
    JobStarted {
        job: JobId,
    },
    JobCancelled {
        job: JobId,
    },
    Reconciled {
        resumable: Vec<String>,
    },
    ArenaEstimate(ArenaDiffPreview),
    ArenaStarted {
        run_ids: Vec<String>,
    },
    ArenaValidating {
        run_id: Option<String>,
    },
    ArenaAccepted {
        accepted: usize,
    },
    ArenaChanged {
        run_id: String,
    },
    CommentsSynced {
        github_count: usize,
        local_count: usize,
    },
    PendingReview {
        pr: PrRef,
        review: er_github::PendingReview,
    },
    ReviewSubmitted {
        pr: PrRef,
    },
    CommentPosted {
        pr: PrRef,
    },
    FlowChanged {
        er_dir: String,
    },
    FlowAccepted {
        accepted: usize,
        earlier_head: bool,
    },
    Memory(er_protocol::Memory),
    #[cfg(test)]
    Pong,
    Tabs(crate::app_registry::TabsView),
    Acknowledged,
    ContentLoaded {
        key: TabKey,
        reviewed_cleared: usize,
    },
    FilesParsed {
        key: TabKey,
        parsed: usize,
    },
    FilesCompacted {
        key: TabKey,
        compacted: usize,
    },
    ContextSet {
        key: TabKey,
    },
    ContentDropped {
        key: TabKey,
    },
    SidecarsReloaded {
        key: TabKey,
        reloaded: bool,
    },
    StackRead {
        key: TabKey,
    },
    BranchPrLoaded {
        key: TabKey,
    },
    Worktrees {
        key: TabKey,
        worktrees: Vec<er_git::Worktree>,
    },
    HistoryExtended {
        key: TabKey,
        added: usize,
    },
    WorktreeWritten {
        key: TabKey,
        notice: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    ViewPublished {
        revision: u64,
    },
    TargetOpened {
        target: WorkspaceTarget,
    },
    CommandFailed {
        message: String,
    },
    JobProgress {
        job: JobId,
        line: JobProgress,
    },
    JobFinished {
        job: JobId,
        outcome: JobOutcome,
    },
    CommentsSynced {
        context: TabContext,
        github_count: usize,
        local_count: usize,
    },
    PendingReviewChanged {
        context: TabContext,
    },
    CommentPosted {
        context: TabContext,
    },
    WorkflowChanged {
        er_dir: String,
        revision: u64,
    },
    PanelRunChanged {
        er_dir: String,
        run_id: String,
    },
    TabsChanged {
        revision: u64,
    },
    AppRecordsChanged,
    TasksChanged {
        revision: u64,
    },
    TaskNotice {
        message: String,
        long: bool,
        level: Option<er_protocol::NoticeLevel>,
    },
    SetupChanged {
        revision: u64,
    },
}
