use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct RepoFindings {
    pub repo: String,
    pub findings: Vec<RepoFindingRow>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct RepoFindingRow {
    pub finding_id: String,
    #[ts(type = "number | null")]
    pub pr: Option<u64>,
    pub branch: Option<String>,
    pub title: String,
    pub severity: String,
    pub file: String,
    #[ts(type = "number | null")]
    pub line: Option<u64>,
}
