use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::Freshness;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ArchMap {
    pub repo: String,
    pub root: String,
    pub commit: Option<String>,
    pub runtime: ArchRuntime,
    pub extracting: bool,
    pub error: Option<String>,
    pub parts: Vec<ArchPart>,
    pub edges: Vec<ArchEdge>,
    pub findings: Vec<ArchFinding>,
    pub prs: Vec<ArchPrChoice>,
    pub release: Option<String>,
    pub compare: Option<ArchCompare>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ArchCompare {
    pub other_ref: String,
    pub other_commit: String,
    pub commit: Option<String>,
    pub extracting: bool,
    pub error: Option<String>,
    pub parts_added: Vec<String>,
    pub parts_removed: Vec<String>,
    pub layer_moves: Vec<ArchLayerMove>,
    pub new_edges: Vec<ArchEdge>,
    pub gone_edges: Vec<ArchEdge>,
    pub new_bypasses: Vec<ArchEdge>,
    pub gone_bypasses: Vec<ArchEdge>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ArchLayerMove {
    pub part: String,
    pub from: String,
    pub to: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ArchPrChoice {
    #[ts(type = "number")]
    pub number: u64,
    pub title: String,
    pub available: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum ArchRuntime {
    #[default]
    Unknown,
    Node,
    Bun,
    Missing,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ArchPart {
    pub id: String,
    pub label: String,
    pub layer: String,
    #[ts(type = "number")]
    pub files: u64,
    pub doc_id: Option<String>,
    pub doc_freshness: Option<Freshness>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ArchEdge {
    pub from: String,
    pub to: String,
    #[ts(type = "number")]
    pub references: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ArchFinding {
    pub kind: ArchFindingKind,
    pub summary: String,
    pub parts: Vec<String>,
    pub paths: Vec<String>,
    pub check_first: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum ArchFindingKind {
    Layering,
    CentralPart,
    PortBypass,
    UnreferencedFolder,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ArchOverlay {
    pub repo: String,
    pub root: String,
    #[ts(type = "number")]
    pub pr: u64,
    pub available: bool,
    pub unavailable_reason: Option<String>,
    pub extracting: bool,
    pub error: Option<String>,
    pub head: Option<String>,
    pub merge_base: Option<String>,
    pub touched: Vec<String>,
    pub importing: Vec<String>,
    pub new_edges: Vec<ArchEdge>,
    pub new_bypasses: Vec<ArchEdge>,
}
