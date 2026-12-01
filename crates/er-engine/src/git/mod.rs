mod blame;
mod diff;
mod diff_stats;
mod file_kind;
mod status;

pub const DEFAULT_CONTEXT_LINES: usize = 10;

pub const FULL_CONTEXT: usize = 99999;

pub const CONTEXT_STEPS: &[usize] = &[DEFAULT_CONTEXT_LINES, 20, 40, 80, FULL_CONTEXT];

pub const SIZE_LADDER: &[(usize, usize)] = &[(60, FULL_CONTEXT), (180, 80), (500, 40), (1500, 20)];

pub use blame::{
    blame_range, git_merge_base, git_rev_parse_commit, BlameEnd, BlameRequest, BlameSpan,
    LineAttribution,
};
pub use diff::{
    compact_files, compact_files_match, expand_compacted_file, filter_raw_diff_by_paths,
    filter_raw_diff_exclude_globs, header_to_stub, lazy_files_with_compaction, parse_diff,
    parse_diff_headers, parse_file_at_offset, refetch_file_with_context, CompactionConfig,
    DiffFile, DiffFileHeader, DiffHunk, DiffLine, LineType,
};
pub use diff_stats::{DiffKindStats, FileDiffStat, ProdDiffStats};
pub use file_kind::{classify_path, FileKind};
pub use status::{
    detect_base_branch_in, diff_shortstat, diff_watched_file_snapshot, discover_watched_files,
    get_current_branch_in, get_repo_root, get_repo_root_at, get_repo_root_in, git_blob_oid,
    git_commit, git_commit_shortstats, git_diff_against_branch, git_diff_checkout_against_base,
    git_diff_commit, git_diff_conflicts, git_diff_raw, git_diff_raw_file, git_diff_raw_range,
    git_log_branch, git_log_head, git_log_range, git_paths_present_at, git_push, git_read_blob,
    git_stage_all, git_stage_file, git_unpushed_shas, git_unstage_file, gitignored_paths,
    is_merge_in_progress, list_worktrees, read_watched_file_content, save_snapshot, unmerged_files,
    CommitInfo, FileStatus, WatchedFile, Worktree,
};
