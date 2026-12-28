pub mod proc;

mod blame;
pub mod checkout;
mod cli;
mod diff;
pub mod diff_load;
mod error;
mod fake;
pub mod history;
#[cfg(unix)]
mod os_launch;
pub mod preview_stamps;
pub mod slug;
mod snapshot;
mod status;
mod tree;

pub use cli::{CliGit, Git};
pub use diff::{expand_compacted_file, refetch_file_with_context};
pub use error::GitError;
pub use fake::FakeGit;
pub use tree::TreeFile;

pub use er_core::diff::DEFAULT_CONTEXT_LINES;

pub use blame::{BlameEnd, BlameRequest, BlameSpan, LineAttribution};
pub use snapshot::read_watched_snapshot_diff;
pub use status::{
    canonical_dir, delete_watched_file, discover_watched_files, git_log_branch, read_repo_text,
    read_watched_file_content, replace_worktree_lines, CommitInfo, FileStatus, LineEdit, NumStat,
    RepoText, WatchedFile, Worktree,
};
