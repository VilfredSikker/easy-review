//! What a tab's buckets hold: `annotations(tab)`, built
//! from the AI section its workspace published, the browser annotations,
//! from the rows it published beside it, and the review reads computed on
//! each fetch. Each reads the bucket of the content the
//! tab's workspace published, `context.er_dir`; the GitHub-comment bucket is
//! never one of them.

use std::sync::Arc;

use er_protocol::{
    AnnotationScreenshot, ErError, ErErrorKind, Resource, ReviewJson, ReviewRevision,
    ReviewRevisions, UiAnnotation, UiAnnotations,
};
use er_service::front_end::tabs_record::TabDescriptor;
use er_service::front_end::TabKey;
use er_service::TabContent;

use crate::state::DesktopState;

/// `annotations(tab)` from the AI section the tab's workspace published. A
/// listed tab nothing loaded posts `LoadTab` and answers empty at version 0.
pub fn annotations(
    desktop: &DesktopState,
    wire: er_protocol::TabKey,
) -> Result<(u64, Resource), ErError> {
    let Some(content) = loaded(desktop, wire)? else {
        return Ok((0, Resource::Annotations(Box::default())));
    };
    let annotations = er_service::annotations_resource(&content);
    let version = er_service::annotations_version(&content);
    Ok((version, Resource::Annotations(Box::new(annotations))))
}

/// `annotations(tab)`'s version, read without building it or loading anything.
pub fn annotations_version(desktop: &DesktopState, key: TabKey, tab: &TabDescriptor) -> u64 {
    desktop
        .service
        .tab_content(key, tab)
        .map_or(0, |content| er_service::annotations_version(&content))
}

/// `ui_annotations(tab)` from the rows the tab's workspace published for its
/// view bucket. The rows and the version come from one published content, so
/// they always agree. A listed tab nothing loaded posts `LoadTab` and answers
/// none at version 0.
pub fn ui_annotations(
    desktop: &DesktopState,
    wire: er_protocol::TabKey,
) -> Result<(u64, Resource), ErError> {
    let Some(content) = loaded(desktop, wire)? else {
        return Ok((0, Resource::UiAnnotations(UiAnnotations::default())));
    };
    let version = er_service::ui_annotations_version(&content);
    let rows = content.ui.rows.iter().cloned().map(ui_row).collect();
    Ok((version, Resource::UiAnnotations(UiAnnotations { rows })))
}

/// `ui_annotations(tab)`'s version, read without loading anything.
pub fn ui_annotations_version(desktop: &DesktopState, key: TabKey, tab: &TabDescriptor) -> u64 {
    desktop
        .service
        .tab_content(key, tab)
        .map_or(0, |content| er_service::ui_annotations_version(&content))
}

/// The tab's review, projected as the reviewer sees it. A listed tab nothing
/// loaded posts `LoadTab` and answers none at version 0, as does a bucket
/// with no review, so neither fails a batched fetch.
pub fn review_json(
    desktop: &DesktopState,
    wire: er_protocol::TabKey,
) -> Result<(u64, Resource), ErError> {
    let Some(content) = loaded(desktop, wire)? else {
        return Ok((0, Resource::ReviewJson(ReviewJson::default())));
    };
    let scope = content.tab.identity().storage_branch_scope();
    let json = super::annotation_review::review_projection(
        &content.context.er_dir,
        &content.context.branch_diff_hash,
        scope,
    )
    .map_err(|message| not_found(&message))?;
    Ok((0, Resource::ReviewJson(ReviewJson { json })))
}

pub fn review_revisions(
    desktop: &DesktopState,
    wire: er_protocol::TabKey,
) -> Result<(u64, Resource), ErError> {
    let revisions = loaded(desktop, wire)?.map_or_else(Vec::new, |content| {
        let context = &content.context;
        super::annotation_review::review_revisions(
            &context.repo_root,
            &context.er_dir,
            &context.branch_diff_hash,
        )
    });
    let revisions = revisions
        .into_iter()
        .map(|r| ReviewRevision {
            revision_id: r.revision_id,
            created_at: r.created_at,
            scope: r.scope,
            diff_hash: r.diff_hash,
            active: r.active,
            agents: r.agents,
        })
        .collect();
    Ok((0, Resource::ReviewRevisions(ReviewRevisions { revisions })))
}

/// A saved screenshot by its path, read through the store below the bucket
/// of the tab's content. A listed tab nothing loaded posts `LoadTab` and has
/// no screenshot yet.
pub fn screenshot(
    desktop: &DesktopState,
    wire: er_protocol::TabKey,
    path: &str,
) -> Result<(u64, Resource), ErError> {
    let Some(content) = loaded(desktop, wire)? else {
        return Err(not_found(&format!("read {path}: the tab has not loaded")));
    };
    let data_url =
        er_service::ui_annotations::read_annotation_screenshot(&content.context.er_dir, path)
            .map_err(|message| not_found(&message))?;
    Ok((
        0,
        Resource::AnnotationScreenshot(AnnotationScreenshot { data_url }),
    ))
}

/// The content a listed tab's workspace published; none, with a load
/// posted, while nothing has loaded.
fn loaded(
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

fn ui_row(row: er_service::front_end::ai::UiAnnotation) -> UiAnnotation {
    UiAnnotation {
        id: row.id,
        url: row.url,
        selector: row.selector,
        box_x: row.box_x,
        box_y: row.box_y,
        box_w: row.box_w,
        box_h: row.box_h,
        viewport_w: row.viewport_w,
        viewport_h: row.viewport_h,
        text: row.text,
        timestamp: row.timestamp,
        author: row.author,
        screenshot_path: row.screenshot_path,
        stale: row.stale,
        element_context: row.element_context,
        dom_context_json: row.dom_context.map(|value| value.to_string()),
    }
}

fn not_found(message: &str) -> ErError {
    ErError {
        kind: ErErrorKind::NotFound,
        message: message.to_string(),
    }
}
