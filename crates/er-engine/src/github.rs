//! GitHub access, re-exported from `er-github`.
//!
//! Everything that talks to `gh` lives in `er-github`. One function stays
//! here because it names an engine-only item: the storage slug.

pub use er_github::*;

/// Owner/repo slug used for managed PR buckets (`owner-repo-<8 hex>`).
pub fn owner_repo_storage_slug(owner: &str, repo: &str) -> String {
    crate::storage::repo_storage_slug(owner, repo)
}
