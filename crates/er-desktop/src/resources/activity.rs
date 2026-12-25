use er_protocol::{Activity, ErError, Resource};

use super::host::not_available_yet;
use crate::state::DesktopState;

pub fn activity(_desktop: &DesktopState, remote: &str) -> (u64, Resource) {
    let value = Activity {
        repo: remote.to_owned(),
        ..Activity::default()
    };
    (0, Resource::Activity(Box::new(value)))
}

pub fn version(_desktop: &DesktopState, _remote: &str) -> u64 {
    0
}

pub fn page(_desktop: &DesktopState, _remote: &str, _before_id: &str) -> Result<(), ErError> {
    Err(not_available_yet("journal pages"))
}

pub fn reset(_desktop: &DesktopState, _remote: &str) -> Result<(), ErError> {
    Err(not_available_yet("starting a new journal"))
}
