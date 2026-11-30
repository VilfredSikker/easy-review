use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::{
    AnnotationScreenshot, Annotations, ArenaEstimate, ArenaPlan, ArenaRun, ArenaRuns,
    AvailableBranches, AvailablePrs, Branches, DiffPaths, FileHunks, FilePreview, ImagePreview,
    Inbox, Jobs, Panels, PendingReview, PrStatus, Projects, Prs, ReviewJson, ReviewRevisions, Risk,
    Session, Settings, TabDiff, TabPr, TabReviewed, TabRow, TabView, TaskLog, UiAnnotations,
    Worktrees,
};

/// A tab as the wire names it. The engine's key has no public constructor, so
/// a wire key is resolved by looking it up among the published tabs, never by
/// building an engine key from the number.
///
/// Keys count from 1 in each backend process; a key kept across a restart can
/// name a different tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, TS)]
pub struct TabKey(
    // JSON over IPC delivers a number, never a BigInt; keys stay below 2^53.
    #[ts(type = "number")] pub u64,
);

#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, TS,
)]
pub struct ResourceVersion(
    // JSON over IPC delivers a number, never a BigInt; revisions stay below 2^53.
    #[ts(type = "number")] pub u64,
);

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ResourceKey {
    Tabs,
    Projects,
    Branches {
        project: String,
    },
    /// One project's local branches that are neither checked out nor tracked,
    /// computed on each read and never pushed.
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
    /// One project's pull requests no list shows, computed on each read and
    /// never pushed.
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
    /// One file's hunks by the hash `diff(tab)` names for it. The tab and
    /// the path find the workspace that holds them. Never pushed: what a
    /// hash names does not change.
    Hunks {
        tab: TabKey,
        path: String,
        hash: String,
    },
    Reviewed {
        tab: TabKey,
    },
    /// A document's text in a tab's view, read on each fetch. `context` is
    /// the preview context key the page holds; a view that moved since
    /// answers `Stale`.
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
    /// Every path a tab's diff holds, read on each fetch.
    DiffPaths {
        tab: TabKey,
    },
    Annotations {
        tab: TabKey,
    },
    UiAnnotations {
        tab: TabKey,
    },
    Jobs,
    /// One background task's output lines, read on each fetch and never
    /// pushed: a line moves no version.
    TaskLog {
        id: String,
    },
    /// One open tab's review as JSON, read on each fetch and never pushed.
    ReviewJson {
        tab: TabKey,
    },
    /// One open tab's review revisions, read on each fetch and never pushed.
    ReviewRevisions {
        tab: TabKey,
    },
    /// A saved annotation screenshot by its path, read on each fetch and
    /// never pushed.
    AnnotationScreenshot {
        path: String,
    },
    /// What a plan would cost on a tab's diff, read on each fetch and never
    /// pushed.
    ArenaEstimate {
        tab: TabKey,
        plan: ArenaPlan,
    },
    /// The runs in a tab's bucket on the tab's branch, read on each fetch and
    /// never pushed; `jobs` moves while a run there changes.
    ArenaRuns {
        tab: TabKey,
    },
    /// One run, looked up from a tab's buckets, read on each fetch and never
    /// pushed.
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
    /// The viewer's pending review on one open tab's PR, read from GitHub on
    /// each fetch and never pushed.
    PendingReview {
        tab: TabKey,
    },
    /// A review flow's run, read from the bucket the flow captured on the
    /// actor that runs it, on each fetch and never pushed.
    ReviewFlowRun {
        tab: TabKey,
        er_dir: String,
        run_id: String,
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
    UiAnnotations(UiAnnotations),
    Jobs(Jobs),
    TaskLog(TaskLog),
    ReviewJson(ReviewJson),
    ReviewRevisions(ReviewRevisions),
    AnnotationScreenshot(AnnotationScreenshot),
    ArenaEstimate(ArenaEstimate),
    ArenaRuns(ArenaRuns),
    ArenaRun(ArenaRun),
    Pr(Box<TabPr>),
    PrStatus(Box<PrStatus>),
    PendingReview(Box<PendingReview>),
    ReviewFlowRun(ArenaRun),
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
