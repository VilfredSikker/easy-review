use er_protocol::{RepoHead, Resource};

use crate::state::DesktopState;

pub fn repo_head(_desktop: &DesktopState, root: &str) -> (u64, Resource) {
    let value = RepoHead {
        root: root.to_owned(),
        ..RepoHead::default()
    };
    (0, Resource::RepoHead(value))
}

pub fn version(_desktop: &DesktopState, _root: &str) -> u64 {
    0
}
