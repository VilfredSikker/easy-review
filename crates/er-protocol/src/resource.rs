use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::{
    Activity, Annotations, ArchFiles, ArchInside, ArchMap, ArchOverlay, ArenaEstimate, ArenaPlan,
    ArenaRun, ArenaRuns, AvailableBranches, AvailablePrs, Branches, BrowserAnnotationList,
    BrowserAsset, DiffPaths, FileHunks, FilePreview, ImagePreview, Inbox, Jobs, Knowledge, Log,
    Memory, Panels, PendingReview, PrStatus, Projects, Prs, RepoAnalytics, RepoFindings, RepoHead,
    RepoSetup, ReviewJson, ReviewRevisions, Risk, Session, Settings, TabDiff, TabPr, TabReviewed,
    TabRow, TabView, TaskLog, Worktrees,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, TS)]
pub struct TabKey(#[ts(type = "number")] pub u64);

#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, TS,
)]
pub struct ResourceVersion(#[ts(type = "number")] pub u64);

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ResourceKey {
    Tabs,
    Projects,
    Branches {
        project: String,
    },
    AvailableBranches {
        project: String,
    },
    Settings,
    Risk {
        key: String,
    },
    Prs {
        remote: String,
    },
    AvailablePrs {
        project: String,
    },
    Worktrees {
        root: String,
    },
    Inbox,
    Session,
    Panels,
    View {
        tab: TabKey,
    },
    Diff {
        tab: TabKey,
    },
    Hunks {
        tab: TabKey,
        path: String,
        hash: String,
    },
    Reviewed {
        tab: TabKey,
    },
    FilePreview {
        tab: TabKey,
        path: String,
        context: String,
    },
    ImagePreview {
        tab: TabKey,
        path: String,
        context: String,
    },
    DiffPaths {
        tab: TabKey,
    },
    Annotations {
        tab: TabKey,
    },
    BrowserAnnotations {
        tab: TabKey,
    },
    BrowserAsset {
        tab: TabKey,
        asset_id: String,
    },
    Log {
        tab: TabKey,
    },
    Jobs,
    TaskLog {
        id: String,
    },
    ReviewJson {
        tab: TabKey,
    },
    ReviewRevisions {
        tab: TabKey,
    },
    ArenaEstimate {
        tab: TabKey,
        plan: ArenaPlan,
    },
    ArenaRuns {
        tab: TabKey,
    },
    ArenaRun {
        tab: TabKey,
        run_id: String,
    },
    Pr {
        tab: TabKey,
    },
    PrStatus {
        remote: String,
        #[ts(type = "number")]
        number: u64,
    },
    PendingReview {
        tab: TabKey,
    },
    ReviewFlowRun {
        tab: TabKey,
        er_dir: String,
        run_id: String,
    },
    Analytics {
        remote: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        window_days: Option<u32>,
    },
    RepoSetup {
        root: String,
    },
    Memory {
        remote: String,
    },
    Knowledge {
        remote: String,
        root: String,
    },
    Activity {
        remote: String,
    },
    ArchMap {
        remote: String,
        root: String,
    },
    ArchOverlay {
        remote: String,
        root: String,
        #[ts(type = "number")]
        pr: u64,
    },
    ArchFiles {
        remote: String,
        root: String,
        query: String,
    },
    ArchPart {
        remote: String,
        root: String,
        part: String,
    },
    RepoFindings {
        remote: String,
    },
    RepoHead {
        root: String,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Resource {
    Tabs(Tabs),
    Projects(Projects),
    Branches(Branches),
    AvailableBranches(AvailableBranches),
    Settings(Box<Settings>),
    Risk(Risk),
    Prs(Prs),
    AvailablePrs(AvailablePrs),
    Worktrees(Worktrees),
    Inbox(Inbox),
    Session(Box<Session>),
    Panels(Panels),
    View(TabView),
    Diff(Box<TabDiff>),
    Hunks(FileHunks),
    Reviewed(TabReviewed),
    FilePreview(FilePreview),
    ImagePreview(ImagePreview),
    DiffPaths(DiffPaths),
    Annotations(Box<Annotations>),
    BrowserAnnotations(BrowserAnnotationList),
    BrowserAsset(BrowserAsset),
    Log(Box<Log>),
    Jobs(Jobs),
    TaskLog(TaskLog),
    ReviewJson(ReviewJson),
    ReviewRevisions(ReviewRevisions),
    ArenaEstimate(ArenaEstimate),
    ArenaRuns(ArenaRuns),
    ArenaRun(ArenaRun),
    Pr(Box<TabPr>),
    PrStatus(Box<PrStatus>),
    PendingReview(Box<PendingReview>),
    ReviewFlowRun(ArenaRun),
    Analytics(RepoAnalytics),
    RepoSetup(Box<RepoSetup>),
    Memory(Memory),
    Knowledge(Box<Knowledge>),
    Activity(Box<Activity>),
    ArchMap(Box<ArchMap>),
    ArchOverlay(Box<ArchOverlay>),
    ArchFiles(ArchFiles),
    ArchPart(Box<ArchInside>),
    RepoFindings(RepoFindings),
    RepoHead(RepoHead),
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Tabs {
    pub tabs: Vec<TabRow>,
    pub active: Option<TabKey>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Versioned<T> {
    pub key: ResourceKey,
    pub version: ResourceVersion,
    pub value: T,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ResourceChanged {
    pub key: ResourceKey,
    pub version: ResourceVersion,
}
