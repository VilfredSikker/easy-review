use std::sync::Arc;

use er_protocol::{ErError, ErErrorKind, Resource, ReviewJson, ReviewRevision, ReviewRevisions};
use er_service::front_end::tabs_record::TabDescriptor;
use er_service::front_end::TabKey;
use er_service::TabContent;

use crate::state::DesktopState;

pub fn annotations(
    desktop: &DesktopState,
    wire: er_protocol::TabKey,
) -> Result<(u64, Resource), ErError> {
    let Some(content) = loaded(desktop, wire)? else {
        return Ok((0, Resource::Annotations(Box::default())));
    };
    let config = super::diff::settings_config(desktop);
    let annotations = er_service::annotations_resource(&content, &config);
    let version = content_version(desktop, &content);
    Ok((version, Resource::Annotations(Box::new(annotations))))
}

pub fn annotations_version(desktop: &DesktopState, key: TabKey, tab: &TabDescriptor) -> u64 {
    desktop
        .service
        .tab_content(key, tab)
        .map_or(0, |content| content_version(desktop, &content))
}

pub fn content_version(desktop: &DesktopState, content: &TabContent) -> u64 {
    er_service::annotations_version(content) + super::diff::settings_revision(desktop)
}

pub fn review_json(
    desktop: &DesktopState,
    wire: er_protocol::TabKey,
) -> Result<(u64, Resource), ErError> {
    let Some(content) = loaded(desktop, wire)? else {
        return Ok((0, Resource::ReviewJson(ReviewJson::default())));
    };
    let json = er_service::review_json_resource(&content).map_err(|message| not_found(&message))?;
    Ok((0, Resource::ReviewJson(ReviewJson { json })))
}

pub fn review_revisions(
    desktop: &DesktopState,
    wire: er_protocol::TabKey,
) -> Result<(u64, Resource), ErError> {
    let revisions = loaded(desktop, wire)?
        .filter(|content| !content.context.repo_root.is_empty())
        .filter(|content| content.ai.extras.has_review_json)
        .map(|content| ReviewRevision {
            revision_id: "current".to_string(),
            created_at: String::new(),
            scope: String::new(),
            diff_hash: content.context.branch_diff_hash.clone(),
            active: true,
            agents: vec!["claude".to_string()],
        })
        .into_iter()
        .collect();
    Ok((0, Resource::ReviewRevisions(ReviewRevisions { revisions })))
}

pub(super) fn loaded(
    desktop: &DesktopState,
    wire: er_protocol::TabKey,
) -> Result<Option<Arc<TabContent>>, ErError> {
    let entry = super::diff::listed(desktop, wire)?;
    let content = desktop.service.tab_content(entry.key, &entry.descriptor);
    if content.is_none() {
        desktop.service.request_load(entry.key, &entry.descriptor);
    }
    Ok(content)
}

fn not_found(message: &str) -> ErError {
    ErError {
        kind: ErErrorKind::NotFound,
        message: message.to_string(),
    }
}
