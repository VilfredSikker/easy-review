use er_protocol::{ArchMap, ArchOverlay, ErError, Resource};

use super::host::not_available_yet;
use crate::state::DesktopState;

pub fn map(_desktop: &DesktopState, remote: &str, root: &str) -> (u64, Resource) {
    let value = ArchMap {
        repo: remote.to_owned(),
        root: root.to_owned(),
        ..ArchMap::default()
    };
    (0, Resource::ArchMap(Box::new(value)))
}

pub fn overlay(_desktop: &DesktopState, remote: &str, root: &str, pr: u64) -> (u64, Resource) {
    let value = ArchOverlay {
        repo: remote.to_owned(),
        root: root.to_owned(),
        pr,
        ..ArchOverlay::default()
    };
    (0, Resource::ArchOverlay(Box::new(value)))
}

pub fn map_version(_desktop: &DesktopState, _remote: &str, _root: &str) -> u64 {
    0
}

pub fn overlay_version(_desktop: &DesktopState, _remote: &str, _root: &str, _pr: u64) -> u64 {
    0
}

pub fn extract(_desktop: &DesktopState, _root: &str) -> Result<(), ErError> {
    Err(not_available_yet("map extraction"))
}

pub fn import(_desktop: &DesktopState, _root: &str, _json: &str) -> Result<(), ErError> {
    Err(not_available_yet("map import"))
}

pub fn compare(_desktop: &DesktopState, _root: &str, _other_ref: &str) -> Result<(), ErError> {
    Err(not_available_yet("map compare"))
}
