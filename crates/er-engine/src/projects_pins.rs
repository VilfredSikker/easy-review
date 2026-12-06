pub use er_core::projects_pins::{ProjectRecord, ProjectsFile, RecentPrEntry, SavedPrEntry};
pub use er_store::kinds::projects_pins::{load, modified, projects_artifact_path, update};

pub fn normalize_remote_slug(remote: &str) -> String {
    crate::github::RepoSlug::parse(remote)
        .map(|slug| slug.key())
        .unwrap_or_else(|| remote.trim().to_ascii_lowercase())
}

fn valid_remote_slug(remote: &str) -> Option<String> {
    crate::github::RepoSlug::parse(remote).map(|slug| slug.key())
}

pub fn review_ignore_globs_for_repo(repo_root: &str, remote: Option<&str>) -> Vec<String> {
    er_core::projects_pins::review_ignore_globs_in(&load(), repo_root, remote, valid_remote_slug)
}
