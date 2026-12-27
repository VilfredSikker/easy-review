use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Activity {
    pub repo: String,
    pub entries: Vec<ActivityRow>,
    pub by_area: Vec<ActivityAreaCount>,
    pub by_trigger: Vec<ActivityTriggerCount>,
    pub damaged: bool,
    pub has_older: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ActivityRow {
    pub id: String,
    pub at: String,
    pub area: ActivityArea,
    pub change: ActivityChange,
    pub trigger: ActivityTrigger,
    pub result: ActivityResult,
    pub can_undo: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ActivityChange {
    pub kind: String,
    pub subjects: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum ActivityArea {
    Knowledge,
    Memory,
    Map,
    Setup,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum ActivityTrigger {
    ReviewRun {
        run: String,
        #[ts(type = "number | null")]
        pr: Option<u64>,
        flow: String,
    },
    User {
        action: String,
    },
    SetupRun {
        run: String,
    },
    Watcher {
        reason: String,
    },
    MapExtract {
        commit: String,
    },
    Mcp {
        tool: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum ActivityTriggerKind {
    ReviewRun,
    User,
    SetupRun,
    Watcher,
    MapExtract,
    Mcp,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum ActivityResult {
    Applied,
    Waiting,
    Kept,
    KeptAfterEdit,
    Rejected,
    MarkedOutOfDate,
    Undone,
    Invalid,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ActivityAreaCount {
    pub area: ActivityArea,
    #[ts(type = "number")]
    pub entries: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ActivityTriggerCount {
    pub trigger: ActivityTriggerKind,
    #[ts(type = "number")]
    pub entries: u64,
}
