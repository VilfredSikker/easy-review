use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// One open tab's pull request: the card and the stack.
///
/// A key the registry lists but no workspace has loaded answers this empty at
/// version 0, as `diff(tab)` does.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct TabPr {
    pub pr: Option<PrCard>,
    pub stack: Option<Stack>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct PrCard {
    #[ts(type = "number")]
    pub number: u64,
    pub title: String,
    pub state: String,
    pub base: String,
    pub head: String,
    pub url: String,
    pub author: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct Stack {
    pub trunk: String,
    pub layers: Vec<StackLayer>,
    #[ts(type = "number | null")]
    pub position: Option<u64>,
    #[ts(type = "number")]
    pub size: u64,
    pub unavailable: Option<String>,
    pub retryable: bool,
    pub loading: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct StackLayer {
    pub branch: String,
    #[ts(type = "number | null")]
    pub pr_number: Option<u64>,
    pub pr_url: Option<String>,
    pub state: String,
    pub is_current: bool,
    pub enabled: bool,
    pub needs_rebase: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct PrStatus {
    pub status: Option<GithubStatus>,
    pub fetching: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct GithubStatus {
    pub owner: String,
    pub repo: String,
    #[ts(type = "number")]
    pub number: u64,
    pub url: String,
    pub state: String,
    pub is_draft: bool,
    pub title: String,
    pub body: String,
    pub author: String,
    pub head_ref: String,
    pub base_ref: String,
    pub review_decision: Option<String>,
    pub mergeable: Option<String>,
    pub labels: Vec<String>,
    pub checks: Vec<CheckRun>,
    #[ts(type = "number")]
    pub comments_count: u64,
    #[ts(type = "number")]
    pub reviews_count: u64,
    pub recent_comments: Vec<StatusComment>,
    pub recent_reviews: Vec<StatusReview>,
    pub last_updated: Option<String>,
    pub is_authored_by_me: bool,
    pub merge_state_status: Option<String>,
    pub head_oid: String,
    pub is_cross_repository: bool,
    pub auto_merge_method: Option<String>,
    pub head_branch_exists: Option<bool>,
    pub repo_merge: Option<RepoMerge>,
    pub in_merge_queue: bool,
    pub base_has_merge_queue: bool,
    pub can_bypass_rules: bool,
    pub created_at: Option<String>,
    #[ts(type = "number")]
    pub commit_count: u64,
    pub reviewers: Vec<StatusReviewer>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct CheckRun {
    pub name: String,
    pub status: String,
    pub conclusion: String,
    pub url: Option<String>,
    pub started_at: Option<String>,
    pub completed_at: Option<String>,
    #[ts(type = "number | null")]
    pub duration_secs: Option<u64>,
    pub description: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct StatusComment {
    pub author: String,
    pub body: String,
    pub created_at: String,
    pub url: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct StatusReview {
    pub author: String,
    pub state: String,
    pub body: String,
    pub submitted_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct StatusReviewer {
    pub reviewer: String,
    pub is_team: bool,
    pub requested: bool,
    pub state: Option<String>,
}

/// The PR a card action was clicked on. The action runs only while it is
/// still the PR the tab's card shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct PrTarget {
    pub owner: String,
    pub repo: String,
    #[ts(type = "number")]
    pub number: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PrAction {
    Merge {
        method: MergeMethod,
        auto: bool,
        admin: bool,
        /// The head of the diff the page showed; GitHub refuses the merge
        /// when the branch moved since.
        expected_head: String,
        delete_branch: bool,
    },
    DisableAutoMerge,
    UpdateBranch {
        rebase: bool,
    },
    Close,
    Reopen,
    MarkReady,
    ConvertToDraft,
    DeleteBranch,
    RestoreBranch,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum MergeMethod {
    Merge,
    Squash,
    Rebase,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ReviewLine {
    pub file: String,
    #[ts(type = "number")]
    pub line_num: u64,
    #[ts(type = "number | null")]
    pub line_num_end: Option<u64>,
    pub side: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct PendingReview {
    #[ts(type = "number")]
    pub pr_number: u64,
    #[ts(type = "number | null")]
    pub review_id: Option<u64>,
    pub comments: Vec<PendingReviewComment>,
    pub viewer: Option<String>,
    pub review_request: Option<ReviewRequest>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct PendingReviewComment {
    pub id: String,
    #[ts(type = "number | null")]
    pub database_id: Option<u64>,
    pub path: String,
    #[ts(type = "number | null")]
    pub line: Option<u64>,
    #[ts(type = "number | null")]
    pub start_line: Option<u64>,
    pub side: String,
    pub body: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct ReviewRequest {
    pub requested_by: String,
    pub requested_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct RepoMerge {
    pub merge_commit_allowed: bool,
    pub squash_merge_allowed: bool,
    pub rebase_merge_allowed: bool,
    pub delete_branch_on_merge: bool,
    pub auto_merge_allowed: bool,
    pub viewer_permission: Option<String>,
}
