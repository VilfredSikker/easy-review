use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::TabKey;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum TabKind {
    Working,
    LocalBranch,
    LocalPr,
    RemotePr,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct TabRow {
    pub key: TabKey,
    pub kind: TabKind,
    pub label: String,
    pub repo_root: String,
    pub branch: Option<String>,
    #[ts(type = "number | null")]
    pub pr_number: Option<u64>,
    pub remote: Option<String>,
    pub live_branch: Option<String>,
    pub change_token: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct TabView {
    pub browser: BrowserView,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct BrowserView {
    pub url: String,
    pub layout: BrowserLayout,
    pub split_ratio: f32,
    pub annotate_mode: bool,
    pub show_tooltips: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum BrowserLayout {
    Hidden,
    Split,
    Fullscreen,
}

/// What the sidebar row knew about a PR when the pointer rested on it: the
/// open cache keeps a prefetched diff only while these still match.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct PrOpenHint {
    pub base_ref: String,
    pub head_ref: String,
    pub head_oid: String,
    pub updated_at: String,
}
