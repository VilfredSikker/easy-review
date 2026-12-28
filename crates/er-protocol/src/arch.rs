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
    pub layers_declared: bool,
    pub ports: Vec<ArchPort>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub systems: Option<Vec<ArchSystem>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ArchSystem {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ArchPort {
    pub system: String,
    pub part: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ArchCall {
    pub from: String,
    pub to: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ArchSite {
    pub path: String,
    #[ts(type = "number")]
    pub line: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum ArchDirection {
    Down,
    Skip,
    Side,
    Up,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ArchInside {
    pub repo: String,
    pub root: String,
    pub part: String,
    pub commit: Option<String>,
    pub error: Option<String>,
    pub folder: String,
    pub parts: Vec<ArchPart>,
    pub doors: Vec<String>,
    pub edges: Vec<ArchEdge>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub findings: Option<Vec<ArchFinding>>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ArchFiles {
    pub query: String,
    pub files: Vec<ArchFileHit>,
    pub more: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ArchFileHit {
    pub path: String,
    pub part: String,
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
    pub new_parts: Vec<ArchPart>,
    pub gone_parts: Vec<ArchPart>,
    pub new_upward: Vec<ArchEdge>,
    pub gone_upward: Vec<ArchEdge>,
    pub new_sideways: Vec<ArchEdge>,
    pub new_unreferenced: Vec<ArchFinding>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ArchChangedPart {
    pub part: String,
    #[ts(type = "number")]
    pub files: u64,
    pub paths: Vec<String>,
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
    pub rank: u64,
    #[ts(type = "number")]
    pub files: u64,
    pub paths: Vec<String>,
    pub doc_id: Option<String>,
    pub doc_freshness: Option<Freshness>,
    #[ts(type = "number | null")]
    pub doc_commits_since: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ArchEdge {
    pub from: String,
    pub to: String,
    #[ts(type = "number")]
    pub references: u64,
    pub direction: Option<ArchDirection>,
    pub allowed: bool,
    pub sites: Vec<ArchSite>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ArchFinding {
    pub kind: ArchFindingKind,
    pub summary: String,
    pub parts: Vec<String>,
    pub paths: Vec<String>,
    pub check_first: bool,
    pub edge: Option<ArchCall>,
    pub port: Option<String>,
    pub declared: bool,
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
    pub change: Option<ArchCompare>,
    pub changed: Vec<ArchChangedPart>,
    pub unowned: Vec<String>,
    #[ts(type = "number")]
    pub unowned_more: u64,
    pub map_commit: Option<String>,
    #[ts(type = "number | null")]
    pub map_behind: Option<u64>,
}
