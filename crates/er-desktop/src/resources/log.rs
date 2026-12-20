use std::collections::HashSet;

use er_protocol::{ErError, Resource};
use er_service::front_end::tabs_record::TabDescriptor;
use er_service::front_end::TabKey;

use crate::state::DesktopState;

pub fn log(desktop: &DesktopState, wire: er_protocol::TabKey) -> Result<(u64, Resource), ErError> {
    let entry = super::diff::listed(desktop, wire)?;
    let Some(content) = desktop.service.tab_content(entry.key, &entry.descriptor) else {
        desktop.service.request_load(entry.key, &entry.descriptor);
        return Ok((0, Resource::Log(Box::default())));
    };
    let listed: HashSet<TabKey> = desktop
        .service
        .registry()
        .tabs_view()
        .tabs
        .iter()
        .map(|entry| entry.key)
        .collect();
    desktop.log_cache.forget_except(&listed);
    let (version, log) = desktop.log_cache.log(&content);
    Ok((version, Resource::Log(Box::new((*log).clone()))))
}

pub fn log_version(desktop: &DesktopState, key: TabKey, tab: &TabDescriptor) -> u64 {
    desktop
        .service
        .tab_content(key, tab)
        .map_or(0, |content| er_service::log_version(&content))
}
