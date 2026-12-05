mod diff;

pub use diff::{expand_compacted_file, refetch_file_with_context};
pub use er_core::diff::{
    auto_context, classify_path, compact_files, compact_files_match, filter_raw_diff_by_paths,
    filter_raw_diff_exclude_globs, header_to_stub, lazy_files_with_compaction, next_context_step,
    parse_diff, parse_diff_headers, parse_file_at_offset, pick_context_for_size, prev_context_step,
    shows_whole_file, CompactionConfig, DiffFile, DiffFileHeader, DiffHunk, DiffKindStats,
    DiffLine, FileDiffStat, FileKind, LineType, ProdDiffStats, CONTEXT_STEPS,
    DEFAULT_CONTEXT_LINES, FULL_CONTEXT, SIZE_LADDER,
};
pub use er_git::{
    BlameEnd, BlameRequest, BlameSpan, CommitInfo, FileStatus, Git, GitError, LineAttribution,
    WatchedFile, Worktree,
};
