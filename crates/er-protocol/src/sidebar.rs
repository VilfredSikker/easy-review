use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Projects {
    pub projects: Vec<Project>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    pub id: String,
    pub name: String,
    pub root_path: String,
    pub remote: Option<String>,
    pub remote_only: bool,
    pub auto_triage_max_diff_kb: u32,
    pub review_ignore_globs: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Branches {
    pub current_branch: String,
    pub local_branches: Vec<Branch>,
    pub auto_branches: Vec<Branch>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Branch {
    pub name: String,
    pub upstream: Option<String>,
    pub is_merged: bool,
    pub worktree_path: Option<String>,
    #[ts(type = "number | null")]
    pub pr_number: Option<u64>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Prs {
    pub rows: Vec<PrRow>,
    #[ts(type = "number | null")]
    pub fetched_at_ms: Option<u64>,
    pub projects: Vec<ProjectPrs>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ProjectPrs {
    pub project: String,
    #[ts(type = "number[]")]
    pub mine: Vec<u64>,
    #[ts(type = "number[]")]
    pub to_review: Vec<u64>,
    #[ts(type = "number[]")]
    pub recently_merged: Vec<u64>,
    #[ts(type = "number[]")]
    pub saved: Vec<u64>,
    #[ts(type = "number[]")]
    pub recent: Vec<u64>,
    #[ts(type = "number[]")]
    pub dismissed: Vec<u64>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct PrRow {
    #[ts(type = "number")]
    pub number: u64,
    pub title: String,
    pub head_ref: String,
    pub base_ref: String,
    pub head_oid: String,
    pub state: String,
    pub is_draft: bool,
    pub author: String,
    pub assignees: Vec<String>,
    pub reviewers: Vec<String>,
    pub checks_state: Option<String>,
    pub review_decision: Option<String>,
    pub merged_at: Option<String>,
    pub updated_at: String,
    pub approved_by_me: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct AvailablePrs {
    pub prs: Vec<PrRow>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Worktrees {
    pub worktrees: Vec<Worktree>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Worktree {
    pub path: String,
    pub branch: String,
    pub is_pr: bool,
    #[ts(type = "number | null")]
    pub pr_number: Option<u64>,
    pub is_merged: bool,
    pub remote: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct AvailableBranches {
    pub branches: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Inbox {
    pub items: Vec<InboxItem>,
    #[ts(type = "number")]
    pub unread_count: u64,
    #[ts(type = "number")]
    pub last_refresh_ms: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct InboxItem {
    pub id: String,
    pub kind: String,
    pub category: String,
    pub severity: String,
    pub title: String,
    pub body: String,
    pub source: String,
    pub target: InboxTarget,
    #[ts(type = "number")]
    pub created_at_ms: u64,
    #[ts(type = "number | null")]
    pub read_at_ms: Option<u64>,
    pub dedupe_key: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct InboxTarget {
    pub project_id: Option<String>,
    pub repo_root: Option<String>,
    pub remote: Option<String>,
    #[ts(type = "number | null")]
    pub pr_number: Option<u64>,
    pub branch: Option<String>,
    pub url: Option<String>,
}
