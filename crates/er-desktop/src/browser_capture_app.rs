use std::time::{Duration, Instant};

use er_protocol::{
    BrowserRuntimeMessage, CaptureReadyPayload, HostMessage, PageMessage, RuntimeMessage,
};
use er_service::front_end::browser_annotations::AssetId;
use er_service::front_end::TabKey;
use tauri::{AppHandle, Manager};

use crate::browser_draft_capture::{
    capture_for_draft, wait_ready, CaptureInbox, CapturePage, CaptureTimes, Frozen,
};
use crate::browser_drafts::CaptureTicket;
use crate::browser_messages::document_token;
use crate::browser_registry::BrowserRegistry;
use crate::browser_webview::{send_to_runtime, tab_webview, BrowserWebviewState};
use crate::state::DesktopState;

pub const SUPPORTED: bool = cfg!(target_os = "macos");
const SETTLE_QUIET: Duration = Duration::from_millis(150);
const SETTLE_LIMIT: Duration = Duration::from_secs(1);
const SETTLE_STEP: Duration = Duration::from_millis(25);

pub fn answered(app: &AppHandle, message: &BrowserRuntimeMessage) -> bool {
    let RuntimeMessage::Page(PageMessage::CaptureReady { req, payload, .. }) = &message.message
    else {
        return false;
    };
    if let Some(inbox) = app.try_state::<CaptureInbox>() {
        let doc = document_token(message.generation, message.document);
        inbox.answer(message.tab.0, &doc, req.as_deref(), payload.clone());
    }
    true
}

pub fn claim(app: &AppHandle, wire: u64) -> bool {
    app.try_state::<CaptureInbox>()
        .is_some_and(|inbox| inbox.claim(wire))
}

pub fn release(app: &AppHandle, wire: u64) {
    if let Some(inbox) = app.try_state::<CaptureInbox>() {
        inbox.release(wire);
    }
}

pub fn settled(placed: Option<Instant>, now: Instant, quiet: Duration) -> bool {
    placed.is_none_or(|placed| now.saturating_duration_since(placed) >= quiet)
}

pub fn start(app: AppHandle, key: TabKey, wire: u64, ticket: CaptureTicket, number: u32) {
    tauri::async_runtime::spawn(async move {
        let page = AppCapturePage {
            app: app.clone(),
            key,
            wire,
        };
        let frozen = Frozen {
            doc: document_token(ticket.generation, ticket.document),
            draft: ticket.draft.clone(),
        };
        let req = format!("cap-{}", ticket.seq);
        let outcome =
            capture_for_draft(&page, &frozen, &req, number, CaptureTimes::default()).await;
        if let Some(inbox) = app.try_state::<CaptureInbox>() {
            inbox.release(wire);
        }
        let Some(desktop) = app.try_state::<DesktopState>() else {
            return;
        };
        let moved = desktop
            .view
            .lock()
            .ok()
            .and_then(|mut view| view.finish_capture(key, &ticket, outcome.into_result()));
        if moved.is_some() {
            desktop.session.wake();
        }
    });
}

struct AppCapturePage {
    app: AppHandle,
    key: TabKey,
    wire: u64,
}

impl AppCapturePage {
    fn label(&self) -> Option<String> {
        self.app.try_state::<BrowserRegistry>()?.label(self.key)
    }

    fn send(&self, message: &HostMessage) -> bool {
        let Some(view) = tab_webview(&self.app, self.key) else {
            return false;
        };
        serde_json::to_value(message).is_ok_and(|payload| send_to_runtime(&view, &payload).is_ok())
    }
}

impl CapturePage for AppCapturePage {
    fn frozen(&self) -> Option<Frozen> {
        let desktop = self.app.try_state::<DesktopState>()?;
        let view = desktop.view.lock().ok()?;
        let nav = view.nav(self.key);
        let draft = view.draft(self.key)?;
        ((draft.generation, draft.document) == (nav.generation, nav.document)).then(|| Frozen {
            doc: document_token(nav.generation, nav.document),
            draft: draft.draft,
        })
    }

    async fn settle(&self) {
        let started = Instant::now();
        while started.elapsed() < SETTLE_LIMIT {
            let placed = self.label().and_then(|label| {
                self.app
                    .try_state::<BrowserWebviewState>()
                    .and_then(|state| state.placed_at(&label))
            });
            if settled(placed, Instant::now(), SETTLE_QUIET) {
                return;
            }
            tokio::time::sleep(SETTLE_STEP).await;
        }
    }

    async fn prepare(
        &self,
        doc: &str,
        req: &str,
        number: u32,
        wait: Duration,
    ) -> Option<CaptureReadyPayload> {
        let inbox = self.app.try_state::<CaptureInbox>()?;
        let rx = inbox.expect(self.wire, doc, req);
        if !self.send(&HostMessage::prepare_capture(doc, req, number)) {
            inbox.forget(self.wire, req);
            return None;
        }
        let ready = wait_ready(rx, wait).await;
        if ready.is_none() {
            inbox.forget(self.wire, req);
        }
        ready
    }

    async fn snapshot(&self) -> Result<Vec<u8>, String> {
        snapshot_of(&self.app, self.key).await
    }

    fn clear(&self, req: &str) {
        self.send(&HostMessage::clear_capture(req));
        if let Some(inbox) = self.app.try_state::<CaptureInbox>() {
            inbox.forget(self.wire, req);
        }
    }

    fn asset_id(&self) -> AssetId {
        er_service::browser_annotations::new_asset_id()
    }
}

#[cfg(target_os = "macos")]
async fn snapshot_of(app: &AppHandle, key: TabKey) -> Result<Vec<u8>, String> {
    let view = tab_webview(app, key).ok_or("the review browser closed")?;
    crate::browser_native::snapshot(&view)
        .await
        .map_err(|e| e.message)
}

#[cfg(not(target_os = "macos"))]
fn snapshot_of(_: &AppHandle, _: TabKey) -> std::future::Ready<Result<Vec<u8>, String>> {
    std::future::ready(Err(crate::browser_draft_capture::UNSUPPORTED.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_page_settles_once_its_last_placement_is_quiet() {
        let now = Instant::now();
        let quiet = Duration::from_millis(150);
        assert!(settled(None, now, quiet), "never placed");
        assert!(!settled(Some(now), now, quiet), "just placed");
        assert!(!settled(Some(now), now + Duration::from_millis(100), quiet));
        assert!(settled(Some(now), now + Duration::from_millis(150), quiet));
    }
}
