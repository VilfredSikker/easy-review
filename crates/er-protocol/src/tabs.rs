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
    pub nav: BrowserNav,
    #[serde(default)]
    pub annotation_input_isolated: bool,
    #[serde(default)]
    pub draft: Option<Box<crate::BrowserDraftView>>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct BrowserNav {
    #[ts(type = "number")]
    pub generation: u64,
    #[ts(type = "number")]
    pub navigation: u64,
    #[ts(type = "number")]
    pub document: u64,
    pub requested_url: Option<String>,
    pub committed_url: Option<String>,
    pub title: Option<String>,
    pub loading: bool,
    pub can_go_back: bool,
    pub can_go_forward: bool,
    pub failure: Option<BrowserNavFailure>,
    pub opened_externally: Option<String>,
    #[ts(type = "number")]
    pub popups_opened: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct BrowserNavFailure {
    pub url: String,
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum BrowserLayout {
    Hidden,
    Split,
    Fullscreen,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct PrOpenHint {
    pub base_ref: String,
    pub head_ref: String,
    pub head_oid: String,
    pub updated_at: String,
}
