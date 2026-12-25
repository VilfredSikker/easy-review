use std::time::Duration;

use er_protocol::{
    BrowserRuntimeMessage, CaptureReadyPayload, HostMessage, PageMessage, RuntimeMessage,
};
use er_service::front_end::browser_annotations::AssetId;
use er_service::front_end::TabKey;
use tauri::{AppHandle, Manager};

use crate::browser_draft_capture::{
    capture_for_draft, settle_after, wait_ready, CaptureAsk, CaptureInbox, CapturePage,
    CaptureTimes, Frozen, Settle,
};
use crate::browser_drafts::CaptureTicket;
use crate::browser_messages::document_token;
use crate::browser_registry::BrowserRegistry;
use crate::browser_webview::{send_to_runtime, tab_webview, BrowserWebviewState};
use crate::state::DesktopState;

pub const SUPPORTED: bool = cfg!(target_os = "macos");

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
            seq: ticket.seq,
        };
        let ask = CaptureAsk {
            req: format!("cap-{}", ticket.seq),
            number,
            locator: ticket.locator.clone(),
            rect: ticket.rect.clone(),
            scroll: ticket.scroll.clone(),
        };
        let outcome = capture_for_draft(&page, &frozen, &ask, CaptureTimes::default()).await;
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
        let seq = view.drafts().capture_seq(self.key)?;
        ((draft.generation, draft.document) == (nav.generation, nav.document)).then(|| Frozen {
            doc: document_token(nav.generation, nav.document),
            draft: draft.draft,
            seq,
        })
    }

    async fn settle(&self) {
        let placed = || {
            let label = self.label()?;
            self.app
                .try_state::<BrowserWebviewState>()?
                .placed_at(&label)
        };
        settle_after(placed, Settle::default()).await;
    }

    async fn prepare(
        &self,
        doc: &str,
        ask: &CaptureAsk,
        wait: Duration,
    ) -> Option<CaptureReadyPayload> {
        let inbox = self.app.try_state::<CaptureInbox>()?;
        let rx = inbox.expect(self.wire, doc, &ask.req);
        let message = HostMessage::prepare_capture(
            doc,
            ask.req.clone(),
            ask.number,
            ask.locator.clone(),
            ask.rect.clone(),
            ask.scroll.clone(),
        );
        if !self.send(&message) {
            inbox.forget(self.wire, &ask.req);
            return None;
        }
        let ready = wait_ready(rx, wait).await;
        if ready.is_none() {
            inbox.forget(self.wire, &ask.req);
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
