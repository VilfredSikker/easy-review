use er_protocol::{
    Ack, BrowserDraftImage, BrowserDraftView, BrowserLimitation, Command, ErError, ErErrorKind,
    PaintedView, ResourceChanged, ResourceKey, ResourceVersion,
};
use er_service::front_end::browser_annotations::{self as core, NewBrowserAnnotation};
use er_service::front_end::TabKey;
use er_service::BrowserAnnotationWrite;

use super::routed::Routed;
use crate::browser_drafts::{DraftRefusal, HeldImage, OpenDraft};
use crate::state::DesktopState;
use crate::view_state::DesktopViewState;

pub fn apply(desktop: &DesktopState, command: Command) -> Routed {
    let applied = match command {
        Command::OpenBrowserDraft {
            tab,
            view,
            generation,
            document,
            target,
            replace,
        } => open(
            desktop,
            tab,
            OpenDraft {
                generation,
                document,
                view,
                target: *target,
                replace,
            },
        ),
        Command::DiscardBrowserDraft { tab, draft } => discard(desktop, tab, &draft),
        Command::CaptureBrowserDraft { tab, draft } => capture(desktop, tab, &draft),
        Command::RemoveBrowserDraftImage { tab, draft } => remove_image(desktop, tab, &draft),
        Command::SaveBrowserDraft {
            tab,
            view,
            draft,
            text,
        } => save(desktop, tab, &view, &draft, text),
        other => return Routed::Other(other),
    };
    Routed::Applied(applied)
}

fn open(
    desktop: &DesktopState,
    wire: er_protocol::TabKey,
    open: OpenDraft,
) -> Result<Ack, ErError> {
    let key = resolve(desktop, wire)?;
    let (draft, version) = lock(desktop)?.open_draft(key, open).map_err(refusal)?;
    desktop.session.wake();
    Ok(Ack {
        changed: vec![view_moved(wire, version)],
        created: Some(draft.draft),
    })
}

fn discard(desktop: &DesktopState, wire: er_protocol::TabKey, draft: &str) -> Result<Ack, ErError> {
    let key = resolve(desktop, wire)?;
    let version = lock(desktop)?.discard_draft(key, draft);
    let Some(version) = version else {
        return Ok(Ack::default());
    };
    desktop.session.wake();
    Ok(Ack {
        changed: vec![view_moved(wire, version)],
        created: None,
    })
}

fn capture(desktop: &DesktopState, wire: er_protocol::TabKey, draft: &str) -> Result<Ack, ErError> {
    let key = resolve(desktop, wire)?;
    let app = desktop
        .tauri_app_handle
        .lock()
        .ok()
        .and_then(|app| app.clone())
        .filter(|_| crate::browser_capture_app::SUPPORTED);
    let number = super::browser_annotations::next_number(desktop, wire);
    let begun = lock(desktop).and_then(|mut view| {
        view.begin_capture(key, draft, app.is_some())
            .map_err(refusal)
    });
    match (begun, app) {
        (Ok((Some(ticket), version)), Some(app)) => {
            crate::browser_capture_app::start(app, key, wire.0, ticket, number);
            Ok(version)
        }
        (begun, _) => begun.map(|(_, version)| version),
    }
    .map(|version| {
        desktop.session.wake();
        Ack {
            changed: vec![view_moved(wire, version)],
            created: None,
        }
    })
}

fn remove_image(
    desktop: &DesktopState,
    wire: er_protocol::TabKey,
    draft: &str,
) -> Result<Ack, ErError> {
    let key = resolve(desktop, wire)?;
    let Some(version) = lock(desktop)?.remove_draft_image(key, draft) else {
        return Err(refusal(DraftRefusal::NoDraft));
    };
    desktop.session.wake();
    Ok(Ack {
        changed: vec![view_moved(wire, version)],
        created: None,
    })
}

fn save(
    desktop: &DesktopState,
    wire: er_protocol::TabKey,
    view: &PaintedView,
    draft: &str,
    text: String,
) -> Result<Ack, ErError> {
    let key = resolve(desktop, wire)?;
    let (saving, held) = {
        let view_state = lock(desktop)?;
        let drafts = view_state.drafts();
        let saving = drafts.to_save(key, draft, view, &text).map_err(refusal)?;
        let held = drafts.held(key, draft).cloned();
        (saving, held)
    };
    let mut new = annotation(&saving, text);
    let write = match held {
        Some(held) => {
            let drawn = held.number;
            let asset = with_image(&mut new, held);
            BrowserAnnotationWrite::AddDrawn {
                new: Box::new(new),
                asset,
                drawn,
                otherwise: core::ImageEvidence::Unavailable {
                    reason: crate::browser_draft_capture::NUMBER_CHANGED.to_string(),
                },
            }
        }
        None => {
            new.image = evidence(&saving.image);
            BrowserAnnotationWrite::Add {
                new: Box::new(new),
                asset: None,
            }
        }
    };
    let mut ack = super::browser_annotation_writes::written(desktop, wire, &saving.view, write)
        .map_err(|e| {
            if e.message == super::content_routes::MOVED {
                refusal(DraftRefusal::OtherView)
            } else {
                e
            }
        })?;
    let version = lock(desktop)?.draft_stored(key, &saving);
    desktop.session.wake();
    ack.changed.push(view_moved(wire, version));
    Ok(ack)
}

fn with_image(new: &mut NewBrowserAnnotation, held: HeldImage) -> core::PngAsset {
    new.captured = core::CapturedGeometry {
        rect: held.target,
        viewport: held.viewport,
        scroll: core::Point {
            x: held.scroll.0,
            y: held.scroll.1,
        },
        device_scale: held.device_scale,
        zoom: held.zoom,
    };
    new.image = core::ImageEvidence::Captured {
        asset_id: held.asset.id().clone(),
        capture: Some(held.capture),
    };
    held.asset
}

fn evidence(image: &BrowserDraftImage) -> core::ImageEvidence {
    match image {
        BrowserDraftImage::Unavailable { reason } => core::ImageEvidence::Unavailable {
            reason: reason.clone(),
        },
        BrowserDraftImage::Unsupported => core::ImageEvidence::Unavailable {
            reason: crate::browser_draft_capture::UNSUPPORTED.to_string(),
        },
        BrowserDraftImage::None
        | BrowserDraftImage::Capturing
        | BrowserDraftImage::Captured { .. } => core::ImageEvidence::None,
    }
}

pub fn annotation(draft: &BrowserDraftView, text: String) -> NewBrowserAnnotation {
    let target = &draft.target;
    let rect = &target.rect;
    let locator = target.locator.as_ref().map(|locator| core::Locator {
        selector: locator.selector.clone(),
        frame_chain: locator.frame_chain.clone(),
        shadow_chain: locator.shadow_chain.clone(),
        fingerprint: locator.fingerprint.clone(),
    });
    NewBrowserAnnotation {
        client_id: draft.client_id.clone(),
        created_at: er_service::clock::now_rfc3339(),
        author: "You".to_string(),
        text,
        page: core::PageIdentity::from_url(&draft.page),
        target: core::TargetDescription {
            kind: if locator.is_some() {
                core::TargetKind::Element
            } else {
                core::TargetKind::Region
            },
            description: target.description.clone(),
            limitation: target.limitation.map(|limitation| match limitation {
                BrowserLimitation::CrossOriginFrame => core::TargetLimitation::CrossOriginFrame,
                BrowserLimitation::ClosedShadowRoot => core::TargetLimitation::ClosedShadowRoot,
            }),
        },
        locator,
        captured: core::CapturedGeometry {
            rect: core::Rect {
                left: rect.left,
                top: rect.top,
                width: rect.width,
                height: rect.height,
            },
            viewport: core::Size {
                width: target.viewport.width,
                height: target.viewport.height,
            },
            scroll: core::Point { x: 0.0, y: 0.0 },
            device_scale: 1.0,
            zoom: 1.0,
        },
        dom_context: target
            .dom_context
            .clone()
            .filter(|context| serde_json::from_str::<serde_json::Value>(context).is_ok()),
        resolution: core::Resolution::resolved(),
        image: core::ImageEvidence::None,
    }
}

fn resolve(desktop: &DesktopState, wire: er_protocol::TabKey) -> Result<TabKey, ErError> {
    er_service::resolve_tab_key(&desktop.service.registry().tabs_view(), wire)
}

fn lock(desktop: &DesktopState) -> Result<std::sync::MutexGuard<'_, DesktopViewState>, ErError> {
    desktop.view.lock().map_err(|e| ErError {
        kind: ErErrorKind::Internal,
        message: e.to_string(),
    })
}

fn refusal(why: DraftRefusal) -> ErError {
    ErError {
        kind: ErErrorKind::Refused,
        message: why.message().to_string(),
    }
}

fn view_moved(tab: er_protocol::TabKey, version: u64) -> ResourceChanged {
    ResourceChanged {
        key: ResourceKey::View { tab },
        version: ResourceVersion(version),
    }
}
