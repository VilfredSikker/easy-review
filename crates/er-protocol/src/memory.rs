use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Memory {
    pub repo: String,
    pub entries: Vec<MemoryRow>,
    #[ts(type = "number")]
    pub not_sent: u64,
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
