use er_protocol::{
    Ack, BrowserDraftView, Command, ErError, ErErrorKind, NewUiAnnotation, PaintedView,
    ResourceChanged, ResourceKey, ResourceVersion,
};
use er_service::front_end::TabKey;

use super::routed::Routed;
use crate::browser_drafts::{DraftRefusal, OpenDraft};
use crate::state::DesktopState;
use crate::view_state::DesktopViewState;

pub fn apply(desktop: &DesktopState, command: Command) -> Routed {
    let applied = match command {
        Command::OpenBrowserDraft {
            tab,
            view,
            generation,
            document,
            page,
            target,
            replace,
        } => open(
            desktop,
            tab,
            OpenDraft {
                generation,
                document,
                view,
                page,
                target: *target,
                replace,
            },
        ),
        Command::DiscardBrowserDraft { tab, draft } => discard(desktop, tab, &draft),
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

fn save(
    desktop: &DesktopState,
    wire: er_protocol::TabKey,
    view: &PaintedView,
    draft: &str,
    text: String,
) -> Result<Ack, ErError> {
    let key = resolve(desktop, wire)?;
    let saving = lock(desktop)?
        .drafts()
        .to_save(key, draft, view, &text)
        .map_err(refusal)?;
    let mut ack =
        super::ui_annotation_writes::add(desktop, wire, &saving.view, annotation(&saving, text))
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

pub fn annotation(draft: &BrowserDraftView, text: String) -> NewUiAnnotation {
    let target = &draft.target;
    let rect = &target.rect;
    NewUiAnnotation {
        url: draft.page.clone(),
        selector: target.locator.as_ref().map(|l| l.selector.clone()),
        bbox: [rect.left, rect.top, rect.width, rect.height],
        viewport: [
            pixels(target.viewport.width),
            pixels(target.viewport.height),
        ],
        text,
        screenshot_data_url: None,
        element_context: target.description.clone(),
        dom_context_json: target
            .dom_context
            .clone()
            .filter(|context| serde_json::from_str::<serde_json::Value>(context).is_ok()),
        client_id: Some(draft.client_id.clone()),
    }
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a draft's viewport is validated finite, non-negative and under a million"
)]
fn pixels(value: f64) -> u32 {
    value.round() as u32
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
