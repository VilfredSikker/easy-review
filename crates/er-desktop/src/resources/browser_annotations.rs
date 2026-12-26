use er_protocol::{
    BrowserAnnotationGeometry, BrowserAnnotationImage, BrowserAnnotationLimitation,
    BrowserAnnotationList, BrowserAnnotationLocator, BrowserAnnotationPage, BrowserAnnotationRect,
    BrowserAnnotationResolution, BrowserAnnotationRow, BrowserAnnotationStatus,
    BrowserAnnotationTarget, BrowserAnnotationTargetKind, BrowserAsset, ErError, ErErrorKind,
    Resource,
};
use er_service::front_end::browser_annotations as core;
use er_service::front_end::tabs_record::TabDescriptor;
use er_service::front_end::TabKey;
use er_service::BrowserState;

use crate::state::DesktopState;

pub fn browser_annotations(
    desktop: &DesktopState,
    wire: er_protocol::TabKey,
) -> Result<(u64, Resource), ErError> {
    let Some(content) = super::annotations::loaded(desktop, wire)? else {
        return Ok((
            0,
            Resource::BrowserAnnotations(BrowserAnnotationList::default()),
        ));
    };
    let version = er_service::browser_annotations_version(&content);
    let list = match &content.browser.state {
        BrowserState::Rows(file) => BrowserAnnotationList {
            rows: file.annotations.iter().map(row).collect(),
            error: None,
        },
        BrowserState::Failed(message) => BrowserAnnotationList {
            rows: Vec::new(),
            error: Some(message.clone()),
        },
    };
    Ok((version, Resource::BrowserAnnotations(list)))
}

pub fn version(desktop: &DesktopState, key: TabKey, tab: &TabDescriptor) -> u64 {
    desktop.service.tab_content(key, tab).map_or(0, |content| {
        er_service::browser_annotations_version(&content)
    })
}

pub fn next_number(desktop: &DesktopState, wire: er_protocol::TabKey) -> u32 {
    let Ok(Some(content)) = super::annotations::loaded(desktop, wire) else {
        return 1;
    };
    match &content.browser.state {
        BrowserState::Rows(file) => file.next_number.max(1),
        BrowserState::Failed(_) => 1,
    }
}

fn held_data_url(
    desktop: &DesktopState,
    wire: er_protocol::TabKey,
    asset_id: &str,
) -> Option<String> {
    use base64::Engine as _;
    let key = er_service::resolve_tab_key(&desktop.service.registry().tabs_view(), wire).ok()?;
    let view = desktop.view.lock().ok()?;
    let asset = view.drafts().held_asset(key, asset_id)?;
    Some(format!(
        "data:image/png;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(asset.bytes())
    ))
}

pub fn browser_asset(
    desktop: &DesktopState,
    wire: er_protocol::TabKey,
    asset_id: &str,
) -> Result<(u64, Resource), ErError> {
    if let Some(data_url) = held_data_url(desktop, wire, asset_id) {
        return Ok((0, Resource::BrowserAsset(BrowserAsset { data_url })));
    }
    let Some(content) = super::annotations::loaded(desktop, wire)? else {
        return Err(not_found("the tab has not loaded"));
    };
    let data_url =
        er_service::browser_annotations::read_asset_data_url(&content.context.er_dir, asset_id)
            .map_err(|message| not_found(&message))?;
    Ok((0, Resource::BrowserAsset(BrowserAsset { data_url })))
}

fn not_found(message: &str) -> ErError {
    ErError {
        kind: ErErrorKind::NotFound,
        message: message.to_string(),
    }
}

pub fn wire_rect(rect: &core::Rect) -> BrowserAnnotationRect {
    BrowserAnnotationRect {
        left: rect.left,
        top: rect.top,
        width: rect.width,
        height: rect.height,
    }
}

pub fn core_rect(rect: &BrowserAnnotationRect) -> core::Rect {
    core::Rect {
        left: rect.left,
        top: rect.top,
        width: rect.width,
        height: rect.height,
    }
}

pub fn wire_status(status: core::ResolutionStatus) -> BrowserAnnotationStatus {
    match status {
        core::ResolutionStatus::Resolved => BrowserAnnotationStatus::Resolved,
        core::ResolutionStatus::Missing => BrowserAnnotationStatus::Missing,
        core::ResolutionStatus::Ambiguous => BrowserAnnotationStatus::Ambiguous,
    }
}

pub fn core_status(status: BrowserAnnotationStatus) -> core::ResolutionStatus {
    match status {
        BrowserAnnotationStatus::Resolved => core::ResolutionStatus::Resolved,
        BrowserAnnotationStatus::Missing => core::ResolutionStatus::Missing,
        BrowserAnnotationStatus::Ambiguous => core::ResolutionStatus::Ambiguous,
    }
}

pub fn wire_page(page: &core::PageIdentity) -> BrowserAnnotationPage {
    BrowserAnnotationPage {
        origin: page.origin.clone(),
        path: page.path.clone(),
        query: page.query.clone(),
        hash_route: page.hash_route.clone(),
    }
}

pub fn core_page(page: BrowserAnnotationPage) -> core::PageIdentity {
    core::PageIdentity {
        origin: page.origin,
        path: page.path,
        query: page.query,
        hash_route: page.hash_route,
    }
}

pub fn row(row: &core::BrowserAnnotation) -> BrowserAnnotationRow {
    BrowserAnnotationRow {
        id: row.id.clone(),
        number: row.number,
        client_id: row.client_id.clone(),
        created_at: row.created_at.clone(),
        author: row.author.clone(),
        text: row.text.clone(),
        page_url: row.page.url(),
        page: wire_page(&row.page),
        locator: row
            .locator
            .as_ref()
            .map(|locator| BrowserAnnotationLocator {
                selector: locator.selector.clone(),
                frame_chain: locator.frame_chain.clone(),
                shadow_chain: locator.shadow_chain.clone(),
                fingerprint: locator.fingerprint.clone(),
            }),
        target: BrowserAnnotationTarget {
            kind: match row.target.kind {
                core::TargetKind::Element => BrowserAnnotationTargetKind::Element,
                core::TargetKind::Region => BrowserAnnotationTargetKind::Region,
            },
            description: row.target.description.clone(),
            limitation: row.target.limitation.map(|limitation| match limitation {
                core::TargetLimitation::CrossOriginFrame => {
                    BrowserAnnotationLimitation::CrossOriginFrame
                }
                core::TargetLimitation::ClosedShadowRoot => {
                    BrowserAnnotationLimitation::ClosedShadowRoot
                }
            }),
        },
        captured: BrowserAnnotationGeometry {
            rect: wire_rect(&row.captured.rect),
            viewport_width: row.captured.viewport.width,
            viewport_height: row.captured.viewport.height,
            scroll_x: row.captured.scroll.x,
            scroll_y: row.captured.scroll.y,
            device_scale: row.captured.device_scale,
            zoom: row.captured.zoom,
        },
        dom_context: row.dom_context.clone(),
        resolution: BrowserAnnotationResolution {
            status: wire_status(row.resolution.status),
            current_rect: row.resolution.current_rect.as_ref().map(wire_rect),
        },
        image: match &row.image {
            core::ImageEvidence::None => BrowserAnnotationImage::None,
            core::ImageEvidence::Captured { asset_id, .. } => BrowserAnnotationImage::Captured {
                asset_id: asset_id.to_string(),
            },
            core::ImageEvidence::Unavailable { reason } => BrowserAnnotationImage::Unavailable {
                reason: reason.clone(),
            },
        },
    }
}
