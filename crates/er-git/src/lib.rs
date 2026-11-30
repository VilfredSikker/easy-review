pub mod proc;

mod blame;
mod cli;
mod error;
mod fake;
mod status;

pub use cli::{CliGit, Git};
pub use error::GitError;
pub use fake::FakeGit;

pub const DEFAULT_CONTEXT_LINES: usize = 10;

pub use blame::{BlameEnd, BlameRequest, BlameSpan, LineAttribution};
pub use status::{
    delete_watched_file, discover_watched_files, git_log_branch, read_watched_file_content,
    read_watched_snapshot_diff, save_snapshot, CommitInfo, FileStatus, WatchedFile, Worktree,
};
