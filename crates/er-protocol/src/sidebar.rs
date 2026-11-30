use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// The registered projects in sidebar order.
///
/// Whether a project is the active one is left out: the frontend derives it
/// from the `tabs` resource, so a tab switch moves no sidebar version.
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

/// One project's branches, from the metadata cache.
///
/// Which branch is current is left out: for the project the active tab
/// shows it is the branch that tab views, and otherwise the checkout's
/// branch, which `current_branch` carries.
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
    /// The open pull request whose head is this branch, when there is one.
    // JSON over IPC delivers a number, never a BigInt; PR numbers stay below 2^53.
    #[ts(type = "number | null")]
    pub pr_number: Option<u64>,
}

/// One remote's cached pull requests, and each project's lists of them.
///
/// The value moves whenever any row field moves, `head_oid` included. How
/// old the fetch is, and so whether it is stale, is left to the frontend:
/// an age in the value would move it on every read.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Prs {
    pub rows: Vec<PrRow>,
    /// When the remote's list was last fetched, in ms since the epoch.
    // JSON over IPC delivers a number, never a BigInt; epoch ms stay below 2^53.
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

/// The worktrees of the repository at one root, as `git worktree list`
/// gives them, dismissed branches and detached checkouts included.
///
/// Which one is current is left out: the frontend compares each path with
/// the root its tab shows.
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

/// The inbox, built on the server: the items newest first with the kinds the
/// person hid left out, how many of those are unread, and when the PR sweep
/// last ran. The frontend shows the count and never counts.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Inbox {
    pub items: Vec<InboxItem>,
    /// The unread items among `items`.
    // JSON over IPC delivers a number, never a BigInt; the inbox keeps 200 items.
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
