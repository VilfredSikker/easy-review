pub use er_core::diff::{
    auto_context, next_context_step, prev_context_step, shows_whole_file, DiffFile, DiffHunk,
    DiffLine, LineType, ProdDiffStats, DEFAULT_CONTEXT_LINES, FULL_CONTEXT,
};
pub use er_git::{
    canonical_dir, BlameEnd, BlameRequest, BlameSpan, CommitInfo, FileStatus, GitError,
    LineAttribution, WatchedFile, Worktree,
};
