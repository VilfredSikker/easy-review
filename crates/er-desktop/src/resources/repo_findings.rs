use er_protocol::{RepoFindings, Resource};

use crate::state::DesktopState;

pub fn repo_findings(_desktop: &DesktopState, remote: &str) -> (u64, Resource) {
    let value = RepoFindings {
        repo: remote.to_owned(),
        ..RepoFindings::default()
    };
    (0, Resource::RepoFindings(value))
}

pub fn version(_desktop: &DesktopState, _remote: &str) -> u64 {
    0
}
