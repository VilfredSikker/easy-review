use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::Disposition;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Memory {
    pub repo: String,
    pub entries: Vec<MemoryRow>,
    #[ts(type = "number")]
    pub not_sent: u64,
    pub counts: MemoryCounts,
    #[ts(type = "number")]
    pub waiting_from_pr: u64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct MemoryCounts {
    #[ts(type = "number")]
    pub waiting: u64,
    #[ts(type = "number")]
    pub kept: u64,
    #[ts(type = "number")]
    pub disabled: u64,
    #[ts(type = "number")]
    pub rejected: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct MemoryRow {
    pub id: String,
    pub text: String,
    pub source: MemorySource,
    pub enabled: bool,
    pub edited: bool,
    pub sent: bool,
    pub updated_at: String,
    #[ts(type = "number")]
    pub evidence: u64,
    pub status: MemoryStatus,
    pub evidence_detail: Option<Vec<MemoryEvidenceItem>>,
    pub proposed_by: Option<MemoryProposedBy>,
    pub from_contributor: Option<bool>,
    #[serde(rename = "used30d")]
    #[ts(type = "number | null")]
    pub used_30d: Option<u64>,
    pub last_used: Option<String>,
    pub scope: Option<String>,
    pub kind: Option<MemoryKind>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct MemoryEvidenceItem {
    #[ts(type = "number | null")]
    pub pr: Option<u64>,
    pub repeat_key: String,
    pub disposition: Disposition,
    pub recorded_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct MemoryProposedBy {
    pub flow: String,
    #[ts(type = "number | null")]
    pub pr: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional, type = "number")]
    pub votes_up: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional, type = "number")]
    pub votes_down: Option<u32>,
    #[serde(default)]
    #[ts(type = "Array<number>")]
    pub prs: Vec<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum MemoryKind {
    Check,
    Skip,
    Fact,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum MemoryStatus {
    Waiting,
    Kept,
    Disabled,
    Rejected,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum MemorySource {
    Setup,
    Learned,
    User,
    Agent,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum MemoryEdit {
    Add { text: String },
    Edit { id: String, text: String },
    SetEnabled { id: String, enabled: bool },
    Delete { id: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum MemoryProposalAction {
    Keep { id: String },
    KeepEdited { id: String, text: String },
    Reject { id: String },
    KeepAllOwn,
}
