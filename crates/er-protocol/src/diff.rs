use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::MatchedRiskRule;

/// One open tab's diff: the file list in the order the list shows it, and
/// what the toolbar and header read about it.
///
/// A key the registry lists but no workspace has loaded answers this empty at
/// version 0; the push after the load brings the rows.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
pub struct TabDiff {
    pub mode: String,
    pub branch: String,
    pub base: String,
    pub files: Vec<FileRow>,
    #[ts(type = "number")]
    pub total_count: u64,
    pub diff_stats: DiffLineStats,
    pub filter: Option<String>,
    pub filter_suggestions: Vec<FilterSuggestion>,
    pub preview_context_key: String,
    pub review_bucket_er_dir: String,
    pub local_branch: Option<String>,
    pub local_branch_checked_out: bool,
    pub unstaged_stat: ScopeStat,
    pub staged_stat: ScopeStat,
    pub built_from_head_oid: Option<String>,
    pub pr_diff_head_oid: Option<String>,
    pub base_behind: Option<BaseBehind>,
    pub local_branch_divergence: Option<BranchDivergence>,
    pub load_error: Option<String>,
    pub commits: Vec<CommitRow>,
    pub selected_commit_sha: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct CommitRow {
    pub sha: String,
    pub title: String,
    pub author: String,
    pub committed_at: String,
    #[ts(type = "number | null")]
    pub additions: Option<u64>,
    #[ts(type = "number | null")]
    pub deletions: Option<u64>,
    pub unpushed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct BaseBehind {
    pub built_from_oid: String,
    pub latest_oid: String,
    #[ts(type = "number | null")]
    pub commits_behind: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct BranchDivergence {
    pub pr_head_oid: String,
    #[ts(type = "number | null")]
    pub ahead: Option<u64>,
    #[ts(type = "number")]
    pub unstaged_files: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct FileRow {
    pub path: String,
    pub status: String,
    pub old_path: Option<String>,
    pub similarity: Option<u8>,
    pub kind: String,
    #[ts(type = "number")]
    pub additions: u64,
    #[ts(type = "number")]
    pub deletions: u64,
    pub reviewed: bool,
    pub compacted: bool,
    pub risk: Option<String>,
    pub risk_tier: String,
    pub risk_rule: Option<MatchedRiskRule>,
    #[ts(type = "number")]
    pub finding_count: u64,
    #[ts(type = "number")]
    pub comment_count: u64,
    #[ts(type = "number")]
    pub question_count: u64,
    pub is_lazy_stub: bool,
    /// The file's position in the whole diff, which file commands name.
    #[ts(type = "number")]
    pub source_index: u64,
    pub cache_key: String,
    pub preview_key: String,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct ScopeStat {
    #[ts(type = "number")]
    pub files: u64,
    #[ts(type = "number")]
    pub additions: u64,
    #[ts(type = "number")]
    pub deletions: u64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct DiffLineStats {
    pub total: ScopeStat,
    pub code: ScopeStat,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct FilterSuggestion {
    pub kind: String,
    pub name: String,
    pub expr: String,
    #[ts(type = "number | null")]
    pub files: Option<u64>,
}
