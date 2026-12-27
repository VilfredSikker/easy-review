use er_protocol::{Resource, ResourceKey};

use super::Watched;
use crate::state::DesktopState;

pub fn repo_findings(desktop: &DesktopState, remote: &str) -> (u64, Resource) {
    let (version, value) = desktop.repo_findings.read(remote);
    (version, Resource::RepoFindings(value))
}

pub fn version(desktop: &DesktopState, remote: &str) -> u64 {
    desktop.repo_findings.read(remote).0
}

pub fn watched(desktop: &DesktopState) -> impl Iterator<Item = (Watched, u64)> {
    desktop
        .repo_findings
        .versions()
        .into_iter()
        .map(|(remote, version)| {
            let key = ResourceKey::RepoFindings { remote };
            (Watched::Sidebar(key), version)
        })
}

pub fn wake_if_moved(desktop: &DesktopState) {
    if desktop.repo_findings.take_moved() {
        desktop.app_owner.wake_relay();
    }
}
