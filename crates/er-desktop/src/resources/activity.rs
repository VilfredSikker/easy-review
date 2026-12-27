use er_protocol::{ErError, ErErrorKind, Resource};
use er_service::activity::resource::{activity_resource, older_floor};
use er_service::app_records::SidebarOwner;

use crate::state::DesktopState;

pub fn activity(desktop: &DesktopState, remote: &str) -> (u64, Resource) {
    let version = version(desktop, remote);
    let floor = desktop.app_owner.activity_floor(remote);
    let value = activity_resource(remote, floor.as_deref());
    (version, Resource::Activity(Box::new(value)))
}

pub fn version(desktop: &DesktopState, remote: &str) -> u64 {
    desktop.app_owner.activity_version(remote)
}

pub fn page(desktop: &DesktopState, remote: &str, before_id: &str) -> Result<(), ErError> {
    let floor = desktop.app_owner.activity_floor(remote);
    if let Some(older) = older_floor(remote, before_id, floor.as_deref()) {
        desktop.app_owner.set_activity_floor(remote, Some(older));
    }
    Ok(())
}

pub fn reset(desktop: &DesktopState, remote: &str) -> Result<(), ErError> {
    er_service::activity::start_new_journal(remote).map_err(|message| ErError {
        kind: ErErrorKind::Refused,
        message,
    })?;
    desktop.app_owner.set_activity_floor(remote, None);
    Ok(())
}
