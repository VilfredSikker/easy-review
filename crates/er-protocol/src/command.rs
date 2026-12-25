use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::settings::{
    ConfigFieldValue, ModelUpsert, ProviderUpsert, ReviewModelGroups, UninstallOptions,
};
use crate::{
    ArenaPlan, BrowserAnnotationAnchor, BrowserAnnotationPage, BrowserDraftTarget, MemoryEdit,
    PaintedView, Panel, PrAction, PrOpenHint, PrTarget, ResourceChanged, ReviewLine, TabKey,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum Disposition {
    Fixed,
    Wrong,
    Intentional,
    DoesNotMatter,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum Command {
    ReloadSettings,
    ApplyConfigPatch {
        key: String,
        value: ConfigFieldValue,
    },
    SetReviewFlowModels {
        groups: ReviewModelGroups,
    },
    RefreshAiModels {
        provider_id: Option<String>,
        force: bool,
    },
    UpsertAiProvider {
        provider: ProviderUpsert,
    },
    DeleteAiProvider {
        provider_id: String,
    },
    UpsertAiModel {
        provider_id: String,
        model: ModelUpsert,
    },
    DeleteAiModel {
        provider_id: String,
        model_id: String,
    },
    PreviewUninstall {
        options: UninstallOptions,
    },
    RunUninstall {
        options: UninstallOptions,
    },
    LoadRisk {
        repo_root: String,
        remote_repo: Option<String>,
        paths: Vec<String>,
    },
    SetAiSelection {
        provider_id: String,
        model_id: Option<String>,
        effort: Option<String>,
    },
    SetAiEffort {
        effort: Option<String>,
    },
    CheckAppUpdate,
    TogglePanel {
        panel: Panel,
    },
    NewTab,
    CloseTab {
        key: TabKey,
    },
    SelectTab {
        key: TabKey,
    },
    ReorderTabs {
        key: TabKey,
        to_idx: u32,
    },
    OpenPrReview {
        project_id: String,
        #[ts(type = "number")]
        pr_number: u64,
        replace: bool,
    },
    OpenRemotePr {
        owner: String,
        repo: String,
        #[ts(type = "number")]
        number: u64,
        replace: bool,
    },
    OpenPrUrl {
        url: String,
        replace: bool,
    },
    OpenLocalBranch {
        project_id: String,
        name: String,
        replace: bool,
    },
    OpenProjectBranch {
        project_id: String,
        branch: String,
        replace: bool,
    },
    OpenWorktree,
    SetActiveProject {
        project_id: String,
    },
    PrefetchPrOpen {
        project_id: String,
        #[ts(type = "number")]
        pr_number: u64,
        hint: PrOpenHint,
    },
    PrefetchRemotePrOpen {
        owner: String,
        repo: String,
        #[ts(type = "number")]
        number: u64,
    },
    UpdateTabBrowser {
        tab: TabKey,
        layout: Option<crate::BrowserLayout>,
        url: Option<String>,
        navigate: bool,
        annotate: Option<bool>,
        tooltips: Option<bool>,
        split_ratio: Option<f32>,
    },
    CycleTabBrowserLayout {
        tab: TabKey,
    },
    BrowserNavigate {
        tab: TabKey,
        input: String,
    },
    BrowserBack {
        tab: TabKey,
    },
    BrowserForward {
        tab: TabKey,
    },
    BrowserStop {
        tab: TabKey,
    },
    BrowserReload {
        tab: TabKey,
    },
    ReorderProjects {
        ordered: Vec<String>,
    },
    DeleteProject {
        project: String,
    },
    AddTrackedBranch {
        project: String,
        name: String,
    },
    RemoveTrackedBranch {
        project: String,
        name: String,
    },
    PatchProjectReviewSettings {
        project: String,
        patch: ProjectReviewSettingsPatch,
    },
    RefreshPrList,
    RefreshProjectPrList {
        project: String,
    },
    DismissPr {
        project: String,
        #[ts(type = "number")]
        number: u64,
    },
    UndismissPr {
        project: String,
        #[ts(type = "number")]
        number: u64,
    },
    TrackPr {
        project: String,
        #[ts(type = "number")]
        number: u64,
    },
    UntrackPr {
        project: String,
        #[ts(type = "number")]
        number: u64,
    },
    SavePr {
        project: String,
        #[ts(type = "number")]
        number: u64,
        title: Option<String>,
    },
    UnsavePr {
        project: String,
        #[ts(type = "number")]
        number: u64,
    },
    MarkInboxItemRead {
        id: String,
    },
    MarkAllInboxRead,
    MarkInboxItemsRead {
        ids: Vec<String>,
    },
    ClearReadInboxItems,
    ClearInboxItems {
        ids: Vec<String>,
    },
    RefreshNotifications,
    RefreshPrStatus {
        owner: String,
        repo: String,
        #[ts(type = "number")]
        number: u64,
    },
    TestNativeNotification,
    OpenInboxItem {
        id: String,
        replace: bool,
    },
    PrefetchInboxItem {
        id: String,
    },
    SetDiffMode {
        tab: TabKey,
        mode: String,
        #[ts(type = "number | null")]
        pr_number: Option<u64>,
    },
    ChangeBase {
        tab: TabKey,
        base: String,
    },
    SetFilter {
        tab: TabKey,
        query: String,
    },
    RefreshDiff {
        tab: TabKey,
        sync: bool,
    },
    SelectCommit {
        tab: TabKey,
        sha: String,
    },
    ExitHistory {
        tab: TabKey,
    },
    SyncPr {
        project_id: String,
        #[ts(type = "number")]
        pr_number: u64,
    },
    SyncBranch {
        project_id: String,
        branch: String,
    },
    ToggleReviewed {
        tab: TabKey,
        path: String,
    },
    MarkReviewed {
        tab: TabKey,
        path: String,
        reviewed: bool,
    },
    BulkReviewPillar {
        tab: TabKey,
        view: PaintedView,
        pillar_id: String,
        reviewed: bool,
    },
    SetFileCompacted {
        tab: TabKey,
        path: String,
        compacted: bool,
    },
    AddQuestion {
        tab: TabKey,
        view: PaintedView,
        target: LineTarget,
        body: String,
        side: Option<String>,
        client_id: Option<String>,
    },
    AddNote {
        tab: TabKey,
        view: PaintedView,
        target: LineTarget,
        body: String,
        side: Option<String>,
        client_id: Option<String>,
    },
    AddComment {
        tab: TabKey,
        view: PaintedView,
        target: LineTarget,
        body: String,
        side: Option<String>,
        client_id: Option<String>,
    },
    AddDocumentThread {
        tab: TabKey,
        path: String,
        thread_kind: String,
        line: u32,
        line_end: Option<u32>,
        body: String,
        preview_key: String,
    },
    ReplyToThread {
        tab: TabKey,
        view: PaintedView,
        parent_id: String,
        body: String,
        client_id: Option<String>,
    },
    UpdateThreadMessage {
        tab: TabKey,
        view: PaintedView,
        id: String,
        body: String,
    },
    DeleteThread {
        tab: TabKey,
        view: PaintedView,
        id: String,
    },
    ResolveThread {
        tab: TabKey,
        view: PaintedView,
        id: String,
    },
    DeleteGithubComment {
        tab: TabKey,
        view: PaintedView,
        id: String,
    },
    PromoteToNote {
        tab: TabKey,
        view: PaintedView,
        id: String,
        body: Option<String>,
    },
    PromoteToComment {
        tab: TabKey,
        view: PaintedView,
        id: String,
        body: Option<String>,
    },
    PromoteFindingToComment {
        tab: TabKey,
        view: PaintedView,
        finding_id: String,
        body: Option<String>,
    },
    ReplyToFinding {
        tab: TabKey,
        view: PaintedView,
        finding_id: String,
        body: String,
        client_id: Option<String>,
    },
    DismissFinding {
        tab: TabKey,
        view: PaintedView,
        finding_id: String,
        disposition: Disposition,
        reason: Option<String>,
    },
    DismissFindingAndRemember {
        tab: TabKey,
        view: PaintedView,
        finding_id: String,
        disposition: Disposition,
        reason: String,
    },
    EditMemory {
        remote: String,
        edit: MemoryEdit,
    },
    SetFindingResolved {
        tab: TabKey,
        view: PaintedView,
        finding_id: String,
        resolved: bool,
    },
    ApplyFindingFix {
        tab: TabKey,
        view: PaintedView,
        finding_id: String,
    },
    RemoveFindingThread {
        tab: TabKey,
        view: PaintedView,
        finding_id: String,
    },
    UpdateFindingResponse {
        tab: TabKey,
        view: PaintedView,
        finding_id: String,
        response_id: String,
        body: String,
    },
    DeleteFindingResponse {
        tab: TabKey,
        view: PaintedView,
        finding_id: String,
        response_id: String,
    },
    ToggleChecklistItem {
        tab: TabKey,
        view: PaintedView,
        index: u32,
    },
    DeleteReviewArtifact {
        tab: TabKey,
        view: PaintedView,
        artifact: String,
    },
    DeleteDiagram {
        tab: TabKey,
        view: PaintedView,
        id: String,
    },
    AddUiAnnotation {
        tab: TabKey,
        view: PaintedView,
        annotation: Box<NewUiAnnotation>,
    },
    OpenBrowserDraft {
        tab: TabKey,
        view: PaintedView,
        #[ts(type = "number")]
        generation: u64,
        #[ts(type = "number")]
        document: u64,
        target: Box<BrowserDraftTarget>,
        #[serde(default)]
        replace: bool,
    },
    DiscardBrowserDraft {
        tab: TabKey,
        draft: String,
    },
    CaptureBrowserDraft {
        tab: TabKey,
        draft: String,
    },
    RemoveBrowserDraftImage {
        tab: TabKey,
        draft: String,
    },
    SaveBrowserDraft {
        tab: TabKey,
        view: PaintedView,
        draft: String,
        text: String,
    },
    SaveAnnotationScreenshot {
        tab: TabKey,
        view: PaintedView,
        id: String,
        data_url: String,
    },
    DeleteUiAnnotation {
        tab: TabKey,
        view: PaintedView,
        id: String,
    },
    ClearUiAnnotationsForPage {
        tab: TabKey,
        view: PaintedView,
        page_url: String,
    },
    ClearUiAnnotations {
        tab: TabKey,
        view: PaintedView,
    },
    UpdateUiAnnotationAnchors {
        tab: TabKey,
        view: PaintedView,
        updates: Vec<AnchorUpdate>,
    },
    DeleteBrowserAnnotation {
        tab: TabKey,
        view: PaintedView,
        id: String,
    },
    ClearBrowserAnnotations {
        tab: TabKey,
        view: PaintedView,
        page: Option<BrowserAnnotationPage>,
    },
    UpdateBrowserAnnotationAnchors {
        tab: TabKey,
        view: PaintedView,
        updates: Vec<BrowserAnnotationAnchor>,
    },
    ArenaStart {
        tab: TabKey,
        plan: Box<ArenaPlan>,
        title: Option<String>,
        confirm: bool,
        agent_kind: Option<String>,
        effort: Option<String>,
    },
    ArenaValidateFindings {
        tab: TabKey,
    },
    ArenaAcceptFindings {
        tab: TabKey,
        run_id: String,
        finding_ids: Option<Vec<String>>,
    },
    ArenaDelete {
        tab: TabKey,
        run_id: String,
    },
    ArenaCancel {
        tab: TabKey,
        run_id: String,
    },
    ArenaOverride {
        tab: TabKey,
        run_id: String,
        finding_id: String,
        verdict: String,
        note: String,
    },

    AskAi {
        tab: TabKey,
        thread_id: String,
        prompt: String,
    },
    ValidateWithAi {
        tab: TabKey,
        thread_id: Option<String>,
        finding_id: Option<String>,
    },
    ElaborateWithAi {
        tab: TabKey,
        thread_id: String,
    },
    AskAiOnFinding {
        tab: TabKey,
        view: PaintedView,
        finding_id: String,
        body: String,
        client_id: Option<String>,
    },

    RunReview {
        tab: TabKey,
        scope: String,
    },
    GenerateTour {
        tab: TabKey,
    },
    RunImportanceAgent {
        tab: TabKey,
    },
    RunMemoryCondense {
        tab: TabKey,
    },
    CheckRepoSetup {
        root: String,
        fresh: bool,
    },
    StartRepoSetup {
        root: String,
        commit: String,
    },
    DismissRepoSetup {
        root: String,
    },
    AcceptRepoSetup {
        root: String,
    },
    GenerateDiagram {
        tab: TabKey,
        diagram_kind: String,
        custom_prompt: Option<String>,
    },
    RunExpertReview {
        tab: TabKey,
        scope: String,
        expert_id: String,
    },
    RunScopedReview {
        tab: TabKey,
        scope: String,
        paths: Vec<String>,
        reviewers: Vec<String>,
        focus_prompt: Option<String>,
    },
    RunValidate {
        tab: TabKey,
        scope: String,
        #[serde(default)]
        accepted_only: bool,
    },
    FixFindings {
        tab: TabKey,
        finding_ids: Option<Vec<String>>,
    },
    RunPrTriage {
        project_id: String,
        #[ts(type = "number")]
        pr_number: u64,
    },
    RunBranchTriage {
        project_id: String,
        branch: String,
    },
    CancelQueuedTask {
        id: String,
    },
    CancelRunningTask {
        id: String,
    },

    RefreshStack {
        tab: TabKey,
    },
    RefreshGithubStatus {
        tab: TabKey,
    },

    ReplyToGithubThread {
        tab: TabKey,
        view: PaintedView,
        parent_id: String,
        body: String,
        client_id: Option<String>,
    },
    PullGithubComments {
        tab: TabKey,
        force: bool,
    },
    PostGithubPrComment {
        tab: TabKey,
        body: String,
    },
    PostGithubLineComment {
        tab: TabKey,
        target: ReviewLine,
        body: String,
    },
    SubmitGithubPrDecision {
        tab: TabKey,
        mode: String,
        summary: String,
        expected_head: String,
    },
    AddPendingReviewComment {
        tab: TabKey,
        target: ReviewLine,
        body: String,
        expected_head: String,
    },
    RemovePendingReviewComment {
        tab: TabKey,
        comment_id: String,
    },
    SubmitPendingReview {
        tab: TabKey,
        mode: String,
        summary: String,
        expected_head: String,
    },
    RunGithubPrAction {
        tab: TabKey,
        pr: PrTarget,
        action: PrAction,
    },
    ReviewFlow {
        tab: TabKey,
        er_dir: String,
        action: ReviewFlowAction,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum ReviewFlowAction {
    Start {
        scope: String,
        #[serde(default)]
        full: bool,
    },
    Confirm,
    Decline,
    Rerun,
    Cancel,
    RunStandard,
    AcceptFindings {
        run_id: String,
        finding_ids: Vec<String>,
    },
    SaveVerdicts {
        run_id: String,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct NewUiAnnotation {
    pub url: String,
    pub selector: Option<String>,
    pub bbox: [f64; 4],
    pub viewport: [u32; 2],
    pub text: String,
    pub screenshot_data_url: Option<String>,
    pub element_context: Option<String>,
    pub dom_context_json: Option<String>,
    pub client_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct AnchorUpdate {
    pub id: String,
    pub fresh: bool,
    pub new_box: Option<[f64; 4]>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct LineTarget {
    pub file: String,
    pub hunk_idx: u32,
    pub line_num: Option<u32>,
    pub line_num_end: Option<u32>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
pub struct ProjectReviewSettingsPatch {
    pub auto_triage_max_diff_kb: Option<u32>,
    pub review_ignore_glob_add: Option<String>,
    pub review_ignore_glob_remove: Option<u32>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Ack {
    pub changed: Vec<ResourceChanged>,
    pub created: Option<String>,
}
