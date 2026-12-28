use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Knowledge {
    pub repo: String,
    pub docs: Vec<KnowledgeRow>,
    pub pending: Vec<KnowledgePending>,
    pub stale_threshold_pct: u32,
    pub head: Option<String>,
    pub damaged: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct KnowledgeRow {
    pub id: String,
    pub title: String,
    pub body: String,
    pub routes: Vec<String>,
    pub part: Option<String>,
    pub commit: Option<String>,
    pub checked_at: Option<String>,
    pub source: KnowledgeSource,
    pub edited: bool,
    pub follows_part: bool,
    pub freshness: Freshness,
    pub changed_pct: u8,
    pub approximate: bool,
    pub unknown_reason: Option<String>,
    pub new_files: Vec<String>,
    pub most_changed: Vec<KnowledgeChangedFile>,
    pub last_flag: Option<KnowledgeFlag>,
    #[ts(type = "number | null")]
    pub commits_since: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct KnowledgeChangedFile {
    pub path: String,
    #[ts(type = "number")]
    pub lines: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct KnowledgeFlag {
    pub pending_id: String,
    pub reason: String,
    #[ts(type = "number | null")]
    pub pr: Option<u64>,
    pub run: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum KnowledgeSource {
    User,
    Setup,
    Agent,
    Map,
    Other,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum Freshness {
    Current,
    Aging,
    OutOfDate,
    #[default]
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct KnowledgePending {
    pub id: String,
    pub doc_id: Option<String>,
    pub kind: KnowledgePendingKind,
    pub body: Option<String>,
    pub reason: String,
    #[ts(type = "number | null")]
    pub pr: Option<u64>,
    pub run: Option<String>,
    pub from_contributor: bool,
    pub created_at: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum KnowledgePendingKind {
    Verify,
    Content,
    NewDoc,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum KnowledgeEdit {
    Add {
        title: String,
        body: String,
        routes: Vec<String>,
    },
    Edit {
        id: String,
        title: String,
        body: String,
        routes: Vec<String>,
    },
    Delete {
        id: String,
    },
    MarkChecked {
        id: String,
    },
    FollowPart {
        id: String,
    },
    Keep {
        pending_id: String,
    },
    KeepEdited {
        pending_id: String,
        body: String,
    },
    Reject {
        pending_id: String,
    },
    SetThreshold {
        pct: u8,
    },
}
