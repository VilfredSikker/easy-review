//! ADR 0072

mod activity;
mod analytics;
mod annotations;
mod arch;
mod arena;
mod browser_annotations;
mod browser_draft;
mod browser_host;
mod browser_page;
mod browser_runtime;
mod command;
mod diff;
mod direct;
mod error;
mod hunks;
mod jobs;
mod knowledge;
mod log;
mod memory;
mod notice;
mod pr;
mod preview;
mod repo_findings;
mod repo_head;
mod resource;
mod reviewed;
mod risk;
mod session;
mod settings;
mod setup;
mod sidebar;
mod tabs;

pub use activity::{
    Activity, ActivityArea, ActivityAreaCount, ActivityChange, ActivityResult, ActivityRow,
    ActivityTrigger, ActivityTriggerCount, ActivityTriggerKind,
};
pub use analytics::{
    AnalyticsFlow, CategoryDismissals, DepthReviewCount, FindingDecisions, FlowReviewCount,
    KindStats, MemoryHelping, PartFindings, RepoAnalytics, TimeToDecide,
};
pub use annotations::{
    AiAnnotations, Annotations, Checklist, ChecklistItem, DetachedItem, Diagram, DiagramPreset,
    FileRisk, Finding, FindingFix, FindingMark, FindingResponse, OpenFindingCounts, OtherBucket,
    PeopleNeeded, ReviewDepth, ReviewJson, ReviewRevision, ReviewRevisions, ReviewRoundKind,
    ReviewRoundLine, StepBackCard, Thread, ThreadMessage, Tour, TourFile, TourPillar,
    TourRelatedFile, Triage, TriageGuard, TriagePriorityFile, TriageReviewUpdate,
    TriageSensitiveReason,
};
pub use arch::{
    ArchCall, ArchChangedPart, ArchCompare, ArchDirection, ArchEdge, ArchFileHit, ArchFiles,
    ArchFinding, ArchFindingKind, ArchInside, ArchLayerMove, ArchMap, ArchOverlay, ArchPart,
    ArchPort, ArchPrChoice, ArchRuntime, ArchSite,
};
pub use arena::{
    ArenaAgentGroup, ArenaEstimate, ArenaPlan, ArenaReviewer, ArenaRun, ArenaRunJob,
    ArenaRunProgress, ArenaRunRow, ArenaRunStatus, ArenaRuns,
};
pub use browser_annotations::{
    BrowserAnnotationAnchor, BrowserAnnotationGeometry, BrowserAnnotationImage,
    BrowserAnnotationLimitation, BrowserAnnotationList, BrowserAnnotationLocator,
    BrowserAnnotationPage, BrowserAnnotationRect, BrowserAnnotationResolution,
    BrowserAnnotationRow, BrowserAnnotationStatus, BrowserAnnotationTarget,
    BrowserAnnotationTargetKind, BrowserAsset,
};
pub use browser_draft::{
    BrowserDraftImage, BrowserDraftTarget, BrowserDraftView, DraftTargetError, MAX_NOTE_BYTES,
};
pub use browser_host::{
    BrowserMarker, ClearCapturePayload, EmptyPayload, HostMessage, HostMessageError,
    MarkersPayload, PrepareCapturePayload, ScrollToMarkerPayload, MAX_LOCATOR_CHAIN,
};
pub use browser_page::{
    decode_page_message, AnchorUpdatePayload, BrowserAnchor, BrowserAnchorState, BrowserLimitation,
    BrowserLocator, BrowserPoint, BrowserRect, BrowserSize, BrowserTarget, CaptureReadyPayload,
    ExitAnnotatePayload, HelloPayload, HoverPayload, LocationPayload, PageDecodeError, PageMessage,
    ReadyPayload, RegionSelectPayload, SelectPayload, ENVELOPE_VERSION, MAX_COLLECTION_ITEMS,
    MAX_COORDINATE, MAX_DOM_CONTEXT_BYTES, MAX_ENVELOPE_BYTES, MAX_STRING_BYTES,
};
pub use browser_runtime::{BrowserRuntimeMessage, RuntimeMessage};
pub use command::{
    Ack, Command, Disposition, LineTarget, ProjectReviewSettingsPatch, ReviewFlowAction,
};
pub use diff::{
    BaseBehind, BranchDivergence, CommitRow, DiffLineStats, FileRow, FilterSuggestion, ScopeStat,
    TabDiff,
};
pub use direct::{
    BlameSpan, ExportOptions, HandoffPacket, LineCommits, OpenSource, OpenSourceKind,
};
pub use error::{ErError, ErErrorKind};
pub use hunks::{FileHunks, Hunk, HunkLine};
pub use jobs::{AiReplyJob, Jobs, ReviewFlowJob, TaskJob, TaskLog, TaskLogLine};
pub use knowledge::{
    Freshness, Knowledge, KnowledgeChangedFile, KnowledgeEdit, KnowledgeFlag, KnowledgePending,
    KnowledgePendingKind, KnowledgeRow, KnowledgeSource,
};
pub use log::{
    CodeLine, Log, LogCommit, LogEntry, LogEvent, LogEventKind, LogItem, LogItemKind, LogStatus,
};
pub use memory::{
    Memory, MemoryCounts, MemoryEdit, MemoryEvidenceItem, MemoryKind, MemoryProposalAction,
    MemoryProposedBy, MemoryRow, MemorySource, MemoryStatus,
};
pub use notice::{Notice, NoticeLevel};
pub use pr::{
    CheckRun, FailedCheck, GithubStatus, MergeMethod, PendingReview, PendingReviewComment,
    PrAction, PrCard, PrStatus, PrTarget, RepoMerge, ReviewLine, ReviewRequest, Stack, StackLayer,
    StatusComment, StatusReview, StatusReviewer, TabPr,
};
pub use preview::{DiffPaths, FilePreview, ImagePreview};
pub use repo_findings::{RepoFindingRow, RepoFindings};
pub use repo_head::RepoHead;
pub use resource::{
    Resource, ResourceChanged, ResourceKey, ResourceVersion, TabKey, Tabs, Versioned,
};
pub use reviewed::{PaintedView, TabReviewed};
pub use risk::{MatchedRiskRule, Risk, RiskFile, RiskRule, RiskRuleSource, RiskTier};
pub use session::{AppUpdate, Panel, Panels, Reviewer, Session, WatchStatus};
pub use settings::{
    AiModel, AiProvider, ConfigFieldValue, ConfigHubField, ConfigPatch, DisplayConfig,
    FeatureFlags, ModelUpsert, ProviderUpsert, ReviewModelGroups, ReviewModelRef, Settings,
    SettingsRows, UninstallOptions, UninstallPreview, UninstallTarget,
};
pub use setup::{
    RepoSetup, RepoSetupInstruction, RepoSetupInstructionStatus, RepoSetupMemory, RepoSetupPlan,
    RepoSetupRiskRule, RepoSetupSettings, RepoSetupSettingsPatch, RepoSetupStatus,
    RepoSetupSummary, SetupRunStep, SetupRunSummary, SetupStepResult,
};
pub use sidebar::{
    AvailableBranches, AvailablePrs, Branch, Branches, Inbox, InboxItem, InboxTarget, PrRow,
    Project, ProjectPrs, Projects, Prs, Worktree, Worktrees,
};
pub use tabs::{
    BrowserLayout, BrowserNav, BrowserNavFailure, BrowserView, PrOpenHint, TabKind, TabRow, TabView,
};
