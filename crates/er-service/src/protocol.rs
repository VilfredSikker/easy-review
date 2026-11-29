//! The messages crossing the actor boundary.
//!
//! Every field an effect needs travels with the command: the actor never reads
//! app-scoped records, so the desktop resolves a project to a repo root and a
//! remote before sending. That keeps the store on the caller's side of the
//! seam and makes the service testable with a scripted port alone.

use std::sync::mpsc::Sender;
use std::sync::Arc;

use er_agent::job::{JobError, JobProgress};
use er_engine::arena::{
    ArenaBatchStartParams, ArenaDiffPreview, ArenaScope, ArenaStartParams, ReviewerRef, Verdict,
};
use er_engine::config::ErConfig;
use er_engine::jobs::{JobId, JobResult, JobSubmission};
use er_engine::review_flow_driver::ReviewFlowInputs;
use er_engine::tab_identity::DiffMode;
use er_engine::tabs_record::TabDescriptor;
use er_engine::task_target::BackgroundTaskTarget;
use er_engine::TabKey;

use crate::freshness::RemoteTips;
use crate::workspace::WorkspaceTarget;

/// A command sent to the workspace actor.
#[derive(Clone, Debug)]
pub enum Command {
    /// Open a PR target. The actor resolves it off-actor and applies it.
    OpenTarget {
        target: OpenTarget,
        /// Whether the target replaces the active one rather than joining the
        /// list. The actor applies either by target identity; the flag is
        /// carried so the desktop route keeps its `replace` parameter.
        replace: bool,
    },
    /// Test support: reply without touching any port.
    #[cfg(test)]
    Ping,
    /// Test support: call a port on the actor thread, which the guard refuses.
    #[cfg(test)]
    PortProbe,
    /// Test support: hold the reply open forever, so a caller can prove its
    /// own timeout fires.
    #[cfg(any(test, feature = "test-support"))]
    Stall,
    /// Test support: hold the actor thread forever, so a reader can prove it
    /// never waits on the actor's queue.
    #[cfg(any(test, feature = "test-support"))]
    Hold,

    // ── Annotation commands (P41.1) ──
    /// Flip one path's reviewed mark against the stored map.
    ToggleReviewed { context: TabContext, path: String },
    /// Set one path's reviewed mark to an explicit state.
    MarkReviewed {
        context: TabContext,
        path: String,
        reviewed: bool,
    },
    /// Set every in-diff path of a tour pillar to an explicit state.
    BulkReviewPillar {
        context: TabContext,
        pillar_id: String,
        reviewed: bool,
    },
    /// Add a question. `client_id` is the id the front end painted.
    AddQuestion {
        context: TabContext,
        target: AnnotationTarget,
        body: String,
        side: Option<String>,
        client_id: Option<String>,
        reply_to: Option<String>,
        finding_ref: Option<String>,
    },
    /// Add a note.
    AddNote {
        context: TabContext,
        target: AnnotationTarget,
        body: String,
        side: Option<String>,
        client_id: Option<String>,
        reply_to: Option<String>,
        finding_ref: Option<String>,
    },
    /// Anchor a question or note on a line of the document itself.
    AddDocumentThread {
        context: TabContext,
        file: String,
        line: usize,
        line_end: Option<usize>,
        kind: AnnotationKind,
        body: String,
        /// The previewed file text the line was picked in.
        source: String,
    },
    /// Reply to a question, note or local GitHub comment.
    ReplyToThread {
        context: TabContext,
        parent_id: String,
        body: String,
        client_id: Option<String>,
    },
    /// Replace one thread message's body.
    UpdateThreadMessage {
        context: TabContext,
        id: String,
        body: String,
    },
    /// Delete one thread and its replies from its sidecar.
    DeleteThread { context: TabContext, id: String },
    /// A browser annotation write in the view bucket, `context.er_dir`.
    WriteUiAnnotations {
        context: TabContext,
        write: crate::ui_annotations::UiAnnotationWrite,
    },
    /// Mark one thread resolved.
    ResolveThread { context: TabContext, id: String },
    /// Promote a question to a private note.
    PromoteToNote {
        context: TabContext,
        id: String,
        body: Option<String>,
    },
    /// Reply to a finding. With `ai_assist` it only finds or creates the
    /// finding's thread, which an ask then answers in.
    ReplyToFinding {
        context: TabContext,
        finding_id: String,
        body: String,
        ai_assist: bool,
        client_id: Option<String>,
    },
    /// Remove a finding from the review, with the threads linked to it and
    /// its promotion entry.
    DismissFinding {
        context: TabContext,
        finding_id: String,
    },
    /// Mark a finding resolved, or reopen it.
    SetFindingResolved {
        context: TabContext,
        finding_id: String,
        resolved: bool,
    },
    /// Delete the threads linked to a finding; the finding stays.
    RemoveFindingThread {
        context: TabContext,
        finding_id: String,
    },
    /// Replace one of a finding's responses.
    UpdateFindingResponse {
        context: TabContext,
        finding_id: String,
        response_id: String,
        body: String,
    },
    /// Delete one of a finding's responses.
    DeleteFindingResponse {
        context: TabContext,
        finding_id: String,
        response_id: String,
    },
    /// Flip the checklist item the tab's AI section holds at `index`. An
    /// index it no longer holds writes nothing.
    ToggleChecklistItem { context: TabContext, index: usize },
    /// Delete the triage or the reviews from the bucket. Refused while a
    /// review flow holds it.
    DeleteReviewArtifact {
        context: TabContext,
        artifact: ReviewArtifact,
    },
    /// Delete one diagram from the bucket.
    DeleteDiagram { context: TabContext, id: String },

    // ── Draft clears (P72.3) ──
    // Each holds the bucket's admission while it deletes, so it is refused
    // while a review flow holds the bucket, and a busy bucket refuses it.
    /// Delete the questions and notes, with their backups.
    ClearQuestionsAndNotes { context: TabContext },
    /// Remove Claude's answers from the questions and reopen what they answered.
    ClearQuestionAnswers { context: TabContext },
    /// Remove Claude's replies from the notes and reopen what they answered.
    ClearNoteReplies { context: TabContext },

    // ── Ask-AI answers ──
    /// Write an ask's answer into the thread it asked about. `context` is
    /// the one the ask captured when it started on tab `key`, and the write
    /// goes to its buckets whatever the tab or the workspace shows when the
    /// answer lands, so an answer never moves to another view's bucket. A
    /// closed tab's answer still lands, for when it opens again.
    SubmitAiReply {
        key: TabKey,
        context: TabContext,
        target: AnnotationTarget,
        body: String,
        kind: er_engine::ai::CommentType,
        reply_to: String,
        ai_action: Option<String>,
    },
    /// Append an ask's answer to a finding's responses in the captured
    /// bucket, as `SubmitAiReply` does for a thread.
    AppendFindingResponse {
        key: TabKey,
        context: TabContext,
        finding_id: String,
        body: String,
    },

    // ── Job and arena commands ──
    /// Run one agent job on an effect thread. The actor keeps its stop handle
    /// until it finishes, so `CancelJob` can reach the runner; the outcome goes
    /// to `result` and out as `Event::JobFinished`.
    StartJob {
        job: JobId,
        submission: JobSubmission,
        result: Sender<JobResult>,
    },
    /// Stop a running job by killing the stop handle its runner watches.
    CancelJob { job: JobId },
    /// Load-time recovery of the named buckets: stale arena runs and a dead
    /// owner's running workflow stages are marked. Nothing is started.
    Reconcile { buckets: Vec<String> },
    /// An arena action on the actor's live runs.
    Arena(ArenaCommand),
    /// A review-flow action on the actor's flows.
    Flow(FlowCommand),

    // ── GitHub comment commands (P41.2) ──
    /// Create a comment and post it to the tab's pull request.
    AddComment {
        context: TabContext,
        target: AnnotationTarget,
        body: String,
        side: Option<String>,
        client_id: Option<String>,
    },
    /// Reply to a thread that is already on GitHub.
    ReplyToGithubThread {
        context: TabContext,
        parent_id: String,
        body: String,
        client_id: Option<String>,
    },
    /// Delete a posted comment and its posted replies on GitHub, then their
    /// local rows. A refused delete keeps every row.
    DeleteGithubComment { context: TabContext, id: String },
    /// Edit a comment on GitHub, then its local row; a refused edit keeps
    /// the row. A comment not on GitHub is edited locally.
    UpdateGithubComment {
        context: TabContext,
        id: String,
        body: String,
    },
    /// Promote a question or note to a GitHub comment, then remove the source.
    PromoteToComment {
        context: TabContext,
        id: String,
        body: Option<String>,
    },
    /// Promote a finding to a GitHub comment, then remove the finding.
    PromoteFindingToComment {
        context: TabContext,
        finding_id: String,
        body: Option<String>,
    },

    // ── GitHub sync and the pending review ──
    /// Pull the tab's PR comments into its comments sidecar. The fetch runs
    /// off the actor; the actor writes the result.
    SyncGithubComments {
        context: TabContext,
        source: SyncSource,
    },
    /// Read the viewer's pending review on the tab's PR.
    GetPendingReview { context: TabContext },
    /// Add one line comment to the viewer's pending review.
    AddPendingReviewComment {
        context: TabContext,
        target: ReviewLineTarget,
        body: String,
    },
    /// Remove one comment from the viewer's pending review.
    RemovePendingReviewComment {
        context: TabContext,
        comment_node_id: String,
    },
    /// Submit the viewer's pending review with a decision.
    SubmitPendingReview {
        context: TabContext,
        event: ReviewEvent,
        summary: String,
    },

    // ── PR-level posts ──
    /// Post a PR-wide comment. A resend with the same `client_id` finds the
    /// comment an unknown outcome may have made, as a line comment's does.
    PostGithubPrComment {
        context: TabContext,
        body: String,
        client_id: Option<String>,
    },
    /// Post one line comment outside any review. Refused while the viewer
    /// has a pending review, which GitHub would attach it to.
    PostGithubLineComment {
        context: TabContext,
        target: ReviewLineTarget,
        body: String,
    },
    /// Submit a bare review decision with no inline comments.
    SubmitGithubPrDecision {
        context: TabContext,
        event: ReviewEvent,
        summary: String,
    },
    /// Run one of the PR card's branch actions on `pr`. `cached` is the
    /// status the card showed, which a branch delete or restore reads the
    /// head from.
    RunGithubPrAction {
        pr: PrRef,
        action: crate::pr_actions::PrActionRequest,
        cached: Option<Box<crate::app_records::sidebar::GithubStatusSnapshot>>,
    },

    // ── Tab content ──
    /// Load a tab's content under `key`, replacing what the key held. `mode`
    /// overrides the view the descriptor opens on. The caller owns the key;
    /// the actor never makes one.
    LoadTab {
        key: TabKey,
        tab: TabDescriptor,
        mode: Option<DiffMode>,
    },
    /// Refresh a loaded tab's diff. `force` also fetches a local PR's head
    /// and base refs first and reads the PR's overview and commits again, as
    /// a sync does. `adopt_head_oid` is a PR head the caller confirmed, which
    /// the PR section then records as the diff's head.
    RefreshDiff {
        key: TabKey,
        force: bool,
        adopt_head_oid: Option<String>,
    },
    /// What the desktop's probes read from origin for a loaded tab: its
    /// base's tip and its PR's head. Measured against the tab off the actor;
    /// tips it already holds change nothing.
    SetRemoteTips { key: TabKey, tips: RemoteTips },
    /// Show a loaded tab in another mode. Its reviewed marks are kept.
    /// `pr_number` seeds a PR the front end detected onto a tab that has
    /// none, so entering the PR diff can fetch its refs.
    SetDiffMode {
        key: TabKey,
        mode: DiffMode,
        pr_number: Option<u64>,
    },
    /// Show one commit of a loaded tab's History, entering History from the
    /// view the tab shows. A sha History does not list keeps the commit it
    /// shows. Refused for a remote PR, which has no clone to diff a commit in.
    SelectCommit { key: TabKey, sha: String },
    /// Show a loaded tab in the view its History was entered from. A tab not
    /// in History answers at once.
    ExitHistory { key: TabKey },
    /// List History's next page of commits after those it holds, as the
    /// App's `k` past the last commit does. A list already whole adds none.
    LoadMoreHistory { key: TabKey },
    /// Diff a loaded tab against `base`, resolved to a local ref as the App's
    /// base change resolves it, and reload. A PR with no clone has no base to
    /// change: its diff comes from GitHub.
    ChangeBase { key: TabKey, base: String },
    /// Parse the named lazy files of a loaded tab's diff. `expand` also
    /// parses a compacted file in full, and keeps it expanded across loads.
    ParseFiles {
        key: TabKey,
        paths: Vec<String>,
        expand: bool,
    },
    /// Compact the named files of a loaded tab's diff again, as the App's
    /// toggle does: their hunks leave the section, and the next loads parse
    /// them compacted.
    CompactFiles { key: TabKey, paths: Vec<String> },
    /// Fetch one file of a loaded tab's diff again with `lines` of context,
    /// as the App's `+` and `-` do. The count holds across reloads in the
    /// same view and base. Refused for a remote tab and in History.
    SetFileContext {
        key: TabKey,
        path: String,
        lines: usize,
    },
    /// Read a loaded tab's sidecars again when a writer outside the workspace
    /// moved them. A reload already running for the key answers at once.
    ReloadSidecars { key: TabKey },
    /// Forget a closed tab's content. A key the actor never loaded answers
    /// at once and publishes nothing.
    DropTab { key: TabKey },
    /// Read a loaded tab's `gh stack` again into its PR section. The lookup
    /// runs off the actor; a tab with nowhere to read a stack is refused.
    RefreshStack { key: TabKey },
    /// Fill a working tab's PR section with the PR its branch has, which the
    /// front end's probe found, and leave the tab's `pr_number` unset, so it
    /// keeps its working-tree modes. The read runs off the actor; a PR tab is
    /// refused.
    LoadBranchPr { key: TabKey, number: u64 },

    // ── Working-tree commands (P69) ──
    /// Stage one path of a loaded tab's checkout, then reload the tab. In
    /// Conflicts this marks the path resolved.
    StageFile { key: TabKey, path: String },
    /// Unstage one path, then reload the tab.
    UnstageFile { key: TabKey, path: String },
    /// Stage every change in the checkout, then reload the tab.
    StageAll { key: TabKey },
    /// Commit what is staged, then show the commit in Staged until a push or
    /// new staged changes.
    Commit { key: TabKey, message: String },
    /// Push the checkout's branch, then reload the tab.
    Push { key: TabKey },
    /// Save a watched file's snapshot, the baseline its diff reads against.
    SaveWatchedSnapshot { key: TabKey, path: String },
    /// Delete a watched file. A path that leaves the repo root, through `..`
    /// or a symlinked directory, is refused.
    DeleteWatchedFile { key: TabKey, path: String },
    /// List the worktrees of a loaded tab's repo. The read runs off the
    /// actor; it changes nothing.
    ListWorktrees { key: TabKey },
}

/// What started a comment sync, which decides how fresh the read must be.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SyncSource {
    /// The user asked. `force` skips the hover-prefetch bundle.
    Manual { force: bool },
    /// The periodic tick. Always reads GitHub, then drops the cached bundle so
    /// a later manual pull cannot go back to an older one.
    Background,
}

/// A line the composer selected for the pending review, in its side's numbering.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReviewLineTarget {
    pub file: String,
    pub line_num: usize,
    pub line_num_end: Option<usize>,
    /// `LEFT` or `RIGHT`; `None` is the new side.
    pub side: Option<String>,
}

/// A review decision, as GitHub's review API names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReviewEvent {
    Approve,
    RequestChanges,
    Comment,
}

impl ReviewEvent {
    /// Parses the desktop's mode string; `None` for anything else.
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

/// The PR a GitHub command acted on, so the caller can refresh what it caches
/// for that PR.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrRef {
    pub owner: String,
    pub repo: String,
    pub number: u64,
}

/// A review-flow action. Each names the flow by its bucket, except a start,
/// which reviews the view its context carries.
#[derive(Clone, Debug)]
pub enum FlowCommand {
    Start {
        context: FlowContext,
        scope: String,
    },
    /// Re-run an interrupted flow from its workflow record.
    Rerun {
        context: FlowContext,
        er_dir: String,
    },
    /// Start a Deep plan the user approved.
    Confirm {
        context: FlowContext,
        er_dir: String,
    },
    Decline {
        er_dir: String,
    },
    /// Run the lenses triage chose as Standard finders instead of Deep.
    RunStandard {
        context: FlowContext,
        er_dir: String,
    },
    Cancel {
        er_dir: String,
    },
    /// Import selected findings from a flow's run. The run's diff hash must
    /// still match the diff `current` carries for the run's target; `None`
    /// when the published flow names no target for the run.
    AcceptFindings {
        er_dir: String,
        run_id: String,
        finding_ids: Vec<String>,
        current: Option<AcceptanceDiff>,
    },
}

/// What a flow command reads from the App, resolved by the desktop before
/// sending.
#[derive(Clone, Debug)]
pub struct FlowContext {
    /// Live settings: a confirm or a switch to Standard rechecks its model
    /// groups against these.
    pub config: Arc<ErConfig>,
    pub effort: Option<String>,
    /// The active view, read by the App's own rules for what a flow may
    /// review, or why it cannot be reviewed. A start or a re-run reviews it.
    /// It may hold the tab's cached diff, so acceptance never reads it.
    pub view: Result<ReviewFlowInputs, String>,
}

/// The diff acceptance checks a run against. The desktop finds the open tab
/// that shows the run's captured target and fetches that tab's filtered diff
/// fresh, by the App's own rules, so acceptance refuses a run whose code has
/// moved on even before the tab's cached diff is refreshed.
#[derive(Clone, Debug)]
pub struct AcceptanceDiff {
    pub target: BackgroundTaskTarget,
    /// The fresh diff, or why no open tab shows the target.
    pub diff: Result<String, String>,
}

/// An arena action. Each carries the [`ArenaContext`] its effect needs, except
/// a cancel, which acts on the live run alone.
#[derive(Clone, Debug)]
pub enum ArenaCommand {
    /// Price a run before it starts. It reads the diff through the ports, so
    /// it runs as an effect and answers with the preview; there is no state
    /// to publish for it.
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
    /// Dedupe the tab's expert findings and rule on them with one arbiter job.
    ValidateFindings {
        arena: ArenaContext,
    },
    AcceptFindings {
        arena: ArenaContext,
        run_id: String,
        finding_ids: Option<Vec<String>>,
    },
    /// Delete a finished run's directory.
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

/// What an arena effect reads from the tab and the App, resolved by the
/// desktop before sending.
#[derive(Clone, Debug)]
pub struct ArenaContext {
    /// The active tab: its bucket and the inputs its diff fetch needs.
    pub tab: TabContext,
    /// The branch a run is filed under.
    pub branch_ref: String,
    pub config: Arc<ErConfig>,
    /// Every open tab's bucket, the active one first. A run id is looked up
    /// here when no live control names its bucket.
    pub buckets: Vec<String>,
    /// The loaded review's diff hash, which seeded validation is checked
    /// against. Empty when no review is loaded.
    pub review_hash: String,
}

/// How a job ended, as subscribers see it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum JobOutcome {
    /// The provider exited; `success` is its exit status.
    Completed {
        success: bool,
    },
    Failed {
        message: String,
    },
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

/// The tab a command acts on, with every input its effect needs. The desktop
/// resolves these from the tab before sending, so the actor never reads the
/// front end's state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TabContext {
    /// Managed bucket the private sidecars live in.
    pub er_dir: String,
    /// Bucket the GitHub comment sidecar lives in (the PR bucket for PR tabs).
    pub comments_dir: String,
    /// Whether the tab is a remote PR tab, as `resolve_post_target` expects.
    pub is_remote: bool,
    pub repo_root: String,
    pub base_branch: String,
    /// `branch`, `staged` or `unstaged`.
    pub scope: String,
    pub remote_repo: Option<String>,
    pub pr_number: Option<u64>,
    pub pr_head_ref: Option<String>,
    pub local_branch_view: Option<String>,
    pub checkout_root: Option<String>,
    /// The tab's branch diff hash. Question and note writes compute one when
    /// it is empty; `PromoteToNote` and GitHub comments store it as given, so
    /// an empty value stays empty — the same file contents the flag-off path
    /// wrote.
    pub branch_diff_hash: String,
    /// The tab's parsed diff hash.
    pub diff_hash: String,
}

impl TabContext {
    /// The actor this tab's commands go to. A remote tab's `repo_root` is the
    /// directory it was opened from, not its repo, so it keys on the remote.
    pub fn workspace_key(&self) -> String {
        let root = (!self.is_remote).then_some(self.repo_root.as_str());
        er_engine::tab_identity::workspace_key(root, self.remote_repo.as_deref().unwrap_or(""))
    }
}

/// Where an annotation goes, as the desktop passes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AnnotationTarget {
    pub file: String,
    pub hunk_idx: usize,
    pub line_num: Option<usize>,
    pub line_num_end: Option<usize>,
}

/// What `DeleteReviewArtifact` deletes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReviewArtifact {
    Triage,
    /// Every review, with the checklist, order and summary; triage stays.
    Review,
}

/// Which private annotation a document anchor creates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnnotationKind {
    Question,
    Note,
}

/// What to open. See the module docs for why the repo root is a parameter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OpenTarget {
    /// A GitHub PR URL, e.g. from a link in the UI.
    PrUrl { url: String, repo_root: String },
    /// An owner/repo/number given directly.
    RemotePr {
        owner: String,
        repo: String,
        number: u64,
        repo_root: String,
    },
    /// A project's PR, by project id and the project's remote (empty when the
    /// project has no remote; the target still opens, just without state).
    PrReview {
        project_id: String,
        remote: String,
        pr_number: u64,
        repo_root: String,
    },
}

impl OpenTarget {
    /// The repo root the caller resolved for this target; empty when the
    /// caller has no local project. Used as the actor's workspace key.
    pub fn repo_root(&self) -> &str {
        match self {
            Self::PrUrl { repo_root, .. }
            | Self::RemotePr { repo_root, .. }
            | Self::PrReview { repo_root, .. } => repo_root,
        }
    }
}

/// The actor's answer to one command. No `Eq`: an estimate carries prices.
#[derive(Clone, Debug, PartialEq)]
pub enum Reply {
    TargetOpened(WorkspaceTarget),
    /// The stored row's id, which is the painted id when one was supplied.
    AnnotationWritten {
        id: String,
    },
    /// How many reviewed rows changed.
    ReviewedChanged {
        changed: usize,
    },
    /// The sidecar a thread row was changed in.
    ThreadChanged {
        path: String,
    },
    /// A browser annotation write landed; the id or screenshot path it
    /// created.
    UiAnnotationsWritten {
        created: Option<String>,
    },
    /// The note a question was promoted into.
    NotePromoted {
        id: String,
    },
    /// The GitHub comment a question, note or finding was promoted into.
    CommentPromoted {
        id: String,
    },
    /// The finding thread a reply landed in.
    FindingReplied {
        root_id: String,
        reply_id: String,
    },
    /// A finding, checklist or review write landed, and the tabs that read
    /// the bucket hold its AI state.
    AiWritten,
    JobStarted {
        job: JobId,
    },
    JobCancelled {
        job: JobId,
    },
    /// The buckets whose workflow record can be re-run.
    Reconciled {
        resumable: Vec<String>,
    },
    ArenaEstimate(ArenaDiffPreview),
    ArenaStarted {
        run_ids: Vec<String>,
    },
    /// The seeded run, or `None` when there were no expert findings.
    ArenaValidating {
        run_id: Option<String>,
    },
    ArenaAccepted {
        accepted: usize,
    },
    ArenaChanged {
        run_id: String,
    },
    /// What the sidecar holds after a sync.
    CommentsSynced {
        github_count: usize,
        local_count: usize,
    },
    /// The viewer's pending review, read after any write.
    PendingReview {
        pr: PrRef,
        review: er_github::PendingReview,
    },
    /// The pending review, or a bare decision, was submitted.
    ReviewSubmitted {
        pr: PrRef,
    },
    /// A PR-level comment was posted.
    CommentPosted {
        pr: PrRef,
    },
    /// The bucket of the flow the command changed.
    FlowChanged {
        er_dir: String,
    },
    FlowAccepted {
        accepted: usize,
    },
    #[cfg(test)]
    Pong,
    /// The app registry's tab list after a tab command, saved.
    Tabs(crate::app_registry::TabsView),
    /// A prefetch was taken; it warms its cache off the caller's thread.
    Acknowledged,
    /// A tab's content was loaded or refreshed; `reviewed_cleared` marks were
    /// dropped because their file moved or left the diff.
    ContentLoaded {
        key: TabKey,
        reviewed_cleared: usize,
    },
    /// How many of the named files a parse filled.
    FilesParsed {
        key: TabKey,
        parsed: usize,
    },
    /// How many of the named files were compacted again.
    FilesCompacted {
        key: TabKey,
        compacted: usize,
    },
    /// A file's context-line count was set.
    ContextSet {
        key: TabKey,
    },
    /// A closed tab's content left the view.
    ContentDropped {
        key: TabKey,
    },
    /// Whether a sidecar reload read anything new.
    SidecarsReloaded {
        key: TabKey,
        reloaded: bool,
    },
    /// A stack lookup landed in the tab's PR section.
    StackRead {
        key: TabKey,
    },
    /// A working tab's branch PR was read into its PR section.
    BranchPrLoaded {
        key: TabKey,
    },
    /// The worktrees of a tab's repo, as git lists them.
    Worktrees {
        key: TabKey,
        worktrees: Vec<er_git::Worktree>,
    },
    /// History listed `added` more commits; none means the list is whole.
    HistoryExtended {
        key: TabKey,
        added: usize,
    },
    /// A working-tree write landed and the tab reloaded; `notice` is what the
    /// status line says.
    WorktreeWritten {
        key: TabKey,
        notice: String,
    },
}

/// Pushed to subscribers after the actor applies a change. An event names the
/// revision, not the state: the reader fetches the view, so a slow subscriber
/// never holds the actor or pins an old copy.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// A new view revision is published; readers fetch `handle.view()`.
    ViewPublished {
        revision: u64,
    },
    TargetOpened {
        target: WorkspaceTarget,
    },
    CommandFailed {
        message: String,
    },
    /// One output line from a running job.
    JobProgress {
        job: JobId,
        line: JobProgress,
    },
    JobFinished {
        job: JobId,
        outcome: JobOutcome,
    },
    /// A sync wrote the tab's comments sidecar.
    CommentsSynced {
        context: TabContext,
        github_count: usize,
        local_count: usize,
    },
    /// The viewer's pending review on the tab's PR changed or was submitted.
    PendingReviewChanged {
        context: TabContext,
    },
    /// A comment or a decision was posted to the tab's PR.
    CommentPosted {
        context: TabContext,
    },
    /// A flow's projection changed, and with it its workflow record's stage
    /// rows. `revision` is the view revision that carries it.
    WorkflowChanged {
        er_dir: String,
        revision: u64,
    },
    /// A flow's panel run wrote its record. The record is on disk, not in the
    /// view, so no view revision comes with it.
    PanelRunChanged {
        er_dir: String,
        run_id: String,
    },
    /// The app registry published a new tab list; readers fetch its view.
    TabsChanged {
        revision: u64,
    },
    /// The app records owner published a resource whose version moved;
    /// readers fetch the owner's versions.
    AppRecordsChanged,
    /// A row of the host's task list moved; readers fetch the rows.
    TasksChanged {
        revision: u64,
    },
    /// A task's message for the person, `long` for one that should stay up.
    TaskNotice {
        message: String,
        long: bool,
    },
}
