use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};

pub type ChangeHook = dyn Fn(&str, &[(&str, String)]) + Send + Sync;

#[derive(Debug, Clone, Serialize)]
pub struct BranchInfo {
    pub name: String,
    pub upstream: Option<String>,
    pub is_current: bool,
    pub is_merged: bool,
    #[serde(default)]
    pub worktree_path: Option<String>,
    #[serde(default)]
    pub pr_number: Option<u64>,
}

#[derive(Debug, Clone, Serialize, serde::Deserialize, schemars::JsonSchema)]
pub struct PrInfo {
    pub number: u64,
    pub title: String,
    pub head_ref: String,
    pub state: String,
    pub is_draft: bool,
    pub author: String,
    #[serde(default)]
    pub assignees: Vec<String>,
    #[serde(default)]
    pub reviewers: Vec<String>,
    #[serde(default)]
    pub checks_state: Option<String>,
    #[serde(default)]
    pub review_decision: Option<String>,
    #[serde(default)]
    pub merged_at: Option<String>,
    #[serde(default)]
    pub approved_by_me: bool,
    #[serde(default)]
    pub base_ref: String,
    #[serde(default)]
    pub head_oid: String,
    #[serde(default)]
    pub updated_at: String,
    #[serde(skip)]
    pub latest_reviewer_states: Vec<(String, String)>,
}

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct CheckSummary {
    pub name: String,
    pub status: String,
    pub conclusion: String,
    pub url: Option<String>,
    #[serde(default)]
    pub started_at: Option<String>,
    #[serde(default)]
    pub completed_at: Option<String>,
    #[serde(default)]
    pub duration_secs: Option<u64>,
    #[serde(default)]
    pub description: Option<String>,
}

impl From<er_github::CheckRun> for CheckSummary {
    fn from(c: er_github::CheckRun) -> Self {
        let duration_secs = c.duration_secs();
        Self {
            name: c.name,
            status: c.status,
            conclusion: c.conclusion,
            url: c.url,
            started_at: c.started_at,
            completed_at: c.completed_at,
            duration_secs,
            description: c.description,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct FailedCheckSummary {
    pub name: String,
    pub summary: String,
    pub url: Option<String>,
}

impl From<er_github::FailedCheck> for FailedCheckSummary {
    fn from(c: er_github::FailedCheck) -> Self {
        Self {
            name: c.name,
            summary: c.summary,
            url: c.url,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct GhReviewerSummary {
    pub reviewer: String,
    pub is_team: bool,
    pub requested: bool,
    pub state: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit_oid: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct GhCommentSummary {
    pub author: String,
    pub body: String,
    pub created_at: String,
    pub url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct GhReviewSummary {
    pub author: String,
    pub state: String,
    pub body: String,
    pub submitted_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct GithubStatusRecord {
    pub owner: String,
    pub repo: String,
    pub number: u64,
    pub url: String,
    pub state: String,
    pub is_draft: bool,
    pub title: String,
    pub body: String,
    #[serde(default)]
    pub body_gaps: Vec<String>,
    #[serde(default)]
    pub failed_checks: Vec<FailedCheckSummary>,
    pub author: String,
    pub head_ref: String,
    pub base_ref: String,
    pub review_decision: Option<String>,
    pub mergeable: Option<String>,
    pub labels: Vec<String>,
    pub checks: Vec<CheckSummary>,
    pub comments_count: usize,
    pub reviews_count: usize,
    pub recent_comments: Vec<GhCommentSummary>,
    pub recent_reviews: Vec<GhReviewSummary>,
    pub last_updated: Option<String>,
    #[serde(default)]
    pub is_authored_by_me: bool,
    #[serde(default)]
    pub merge_state_status: Option<String>,
    #[serde(default)]
    pub head_oid: String,
    #[serde(default)]
    pub is_cross_repository: bool,
    #[serde(default)]
    pub auto_merge_method: Option<String>,
    #[serde(default)]
    pub head_branch_exists: Option<bool>,
    #[serde(default)]
    pub repo_merge: Option<RepoMergeRecord>,
    #[serde(default)]
    pub in_merge_queue: bool,
    #[serde(default)]
    pub base_has_merge_queue: bool,
    #[serde(default)]
    pub can_bypass_rules: bool,
    #[serde(default)]
    pub created_at: Option<String>,
    #[serde(default)]
    pub commit_count: usize,
    #[serde(default)]
    pub reviewers: Vec<GhReviewerSummary>,
    #[serde(skip)]
    pub fetch_ticket: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Hash, schemars::JsonSchema)]
pub struct RepoMergeRecord {
    pub merge_commit_allowed: bool,
    pub squash_merge_allowed: bool,
    pub rebase_merge_allowed: bool,
    pub delete_branch_on_merge: bool,
    #[serde(default)]
    pub auto_merge_allowed: bool,
    pub viewer_permission: Option<String>,
}

impl From<er_github::actions::RepoMergeSettings> for RepoMergeRecord {
    fn from(s: er_github::actions::RepoMergeSettings) -> Self {
        Self {
            merge_commit_allowed: s.merge_commit_allowed,
            squash_merge_allowed: s.squash_merge_allowed,
            rebase_merge_allowed: s.rebase_merge_allowed,
            delete_branch_on_merge: s.delete_branch_on_merge,
            auto_merge_allowed: s.auto_merge_allowed,
            viewer_permission: s.viewer_permission,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct WorktreeRecord {
    pub path: String,
    pub branch: String,
    pub is_current: bool,
    pub is_pr: bool,
    pub pr_number: Option<u64>,
    pub is_merged: bool,
    #[serde(default)]
    pub remote: Option<String>,
}

pub type GhUser = Arc<Mutex<Option<String>>>;

pub type GhStatusCache = Arc<Mutex<HashMap<(String, String, u64), GithubStatusRecord>>>;

#[derive(Clone, Default)]
pub struct ProjectMeta {
    pub current_branch: String,
    pub local_branches: Vec<BranchInfo>,
    pub auto_branches: Vec<BranchInfo>,
}

pub type MetaCache = std::sync::Arc<Mutex<HashMap<String, ProjectMeta>>>;

pub fn minimal_pr_info(number: u64, title: &str) -> PrInfo {
    PrInfo {
        number,
        title: title.to_string(),
        head_ref: String::new(),
        state: String::new(),
        is_draft: false,
        author: String::new(),
        assignees: Vec::new(),
        reviewers: Vec::new(),
        checks_state: None,
        review_decision: None,
        merged_at: None,
        approved_by_me: false,
        base_ref: String::new(),
        head_oid: String::new(),
        updated_at: String::new(),
        latest_reviewer_states: Vec::new(),
    }
}

pub const RECENTLY_MERGED_LIMIT: usize = 25;

pub fn recently_merged_prs(mut prs: Vec<PrInfo>) -> Vec<PrInfo> {
    prs.retain(|pr| pr.state == "MERGED");
    prs.sort_by_key(|pr| std::cmp::Reverse(pr.merged_at.clone()));
    prs.truncate(RECENTLY_MERGED_LIMIT);
    prs
}
