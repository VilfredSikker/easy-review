use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::sync::Mutex;
use std::time::Duration;

use er_protocol::{BrowserRect, CaptureReadyPayload};
use er_service::front_end::browser_annotations::{
    AssetError, AssetId, ImageCapture, Rect, Size, MAX_SCALE,
};
use tokio::sync::oneshot;

use crate::browser_capture::{crop_snapshot, CaptureError, CaptureGeometry, Crop};
use crate::browser_drafts::HeldImage;

pub const UNSUPPORTED: &str = "Screenshot unavailable on this platform";
pub const PAGE_CHANGED: &str = "The page changed during the capture";
pub const NO_ANSWER: &str = "The page did not answer in time";
pub const TOO_SLOW: &str = "The capture did not finish within 5 seconds";
pub const OFFSCREEN: &str = "The target was not on screen";
pub const TARGET_GONE: &str = "The target is no longer on the page";
pub const SKIPPED: &str = "The page could not prepare the capture";
pub const SNAPSHOT_FAILED: &str = "The page snapshot failed";
pub const TOO_LARGE: &str = "The screenshot is too large to keep";
pub const CROP_FAILED: &str = "The screenshot could not be cropped";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CaptureTimes {
    pub ready: Duration,
    pub budget: Duration,
}

impl Default for CaptureTimes {
    fn default() -> Self {
        Self {
            ready: Duration::from_secs(1),
            budget: Duration::from_secs(5),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frozen {
    pub doc: String,
    pub draft: String,
}

pub trait CapturePage: Sync {
    fn frozen(&self) -> Option<Frozen>;
    fn settle(&self) -> impl Future<Output = ()> + Send;
    fn prepare(
        &self,
        doc: &str,
        req: &str,
        number: u32,
        wait: Duration,
    ) -> impl Future<Output = Option<CaptureReadyPayload>> + Send;
    fn snapshot(&self) -> impl Future<Output = Result<Vec<u8>, String>> + Send;
    fn clear(&self, req: &str);
    fn asset_id(&self) -> AssetId;
}

#[derive(Debug, Clone, PartialEq)]
pub enum CaptureOutcome {
    Captured(Box<HeldImage>),
    Unavailable(&'static str),
}

impl CaptureOutcome {
    pub fn into_result(self) -> Result<HeldImage, String> {
        match self {
            Self::Captured(held) => Ok(*held),
            Self::Unavailable(reason) => Err(reason.to_string()),
        }
    }
}

pub async fn capture_for_draft<P: CapturePage>(
    page: &P,
    frozen: &Frozen,
    req: &str,
    number: u32,
    times: CaptureTimes,
) -> CaptureOutcome {
    let attempt = tokio::time::timeout(times.budget, attempt(page, frozen, req, number, times));
    let outcome = attempt.await;
    page.clear(req);
    outcome.unwrap_or(CaptureOutcome::Unavailable(TOO_SLOW))
}

async fn attempt<P: CapturePage>(
    page: &P,
    frozen: &Frozen,
    req: &str,
    number: u32,
    times: CaptureTimes,
) -> CaptureOutcome {
    use CaptureOutcome::Unavailable;
    let still = || page.frozen().as_ref() == Some(frozen);
    if !still() {
        return Unavailable(PAGE_CHANGED);
    }
    page.settle().await;
    if !still() {
        return Unavailable(PAGE_CHANGED);
    }
    let Some(ready) = page.prepare(&frozen.doc, req, number, times.ready).await else {
        return Unavailable(NO_ANSWER);
    };
    if let Some(skip) = ready.skip.as_deref() {
        return Unavailable(skip_reason(skip));
    }
    let png = match page.snapshot().await {
        Ok(png) => png,
        Err(_) => return Unavailable(SNAPSHOT_FAILED),
    };
    if !still() {
        return Unavailable(PAGE_CHANGED);
    }
    let after = page.prepare(&frozen.doc, req, number, times.ready).await;
    if after.is_none_or(|after| after.geometry_rev != ready.geometry_rev) || !still() {
        return Unavailable(PAGE_CHANGED);
    }
    let geometry = geometry_of(&ready);
    let id = page.asset_id();
    let cropped = tokio::task::spawn_blocking(move || crop_snapshot(&png, &geometry, id)).await;
    match cropped {
        Ok(Ok(crop)) => CaptureOutcome::Captured(Box::new(held(crop, &ready))),
        Ok(Err(error)) => Unavailable(crop_reason(&error)),
        Err(_) => Unavailable(CROP_FAILED),
    }
}

pub fn skip_reason(skip: &str) -> &'static str {
    match skip {
        "offscreen" => OFFSCREEN,
        "target_missing" | "no_target" => TARGET_GONE,
        _ => SKIPPED,
    }
}

pub fn crop_reason(error: &CaptureError) -> &'static str {
    match error {
        CaptureError::OutsideImage => OFFSCREEN,
        CaptureError::Asset(AssetError::TooLarge { .. } | AssetError::TooWide { .. }) => TOO_LARGE,
        CaptureError::SnapshotNotViewport { .. } => PAGE_CHANGED,
        CaptureError::DegenerateRect(_)
        | CaptureError::DegenerateViewport
        | CaptureError::EmptyImage
        | CaptureError::ScaledOutOfRange
        | CaptureError::Decode(_)
        | CaptureError::Encode(_)
        | CaptureError::Asset(_) => CROP_FAILED,
    }
}

fn core_rect(rect: &BrowserRect) -> Rect {
    Rect {
        left: rect.left,
        top: rect.top,
        width: rect.width,
        height: rect.height,
    }
}

fn geometry_of(ready: &CaptureReadyPayload) -> CaptureGeometry {
    CaptureGeometry {
        target: core_rect(&ready.target_rect),
        marker: core_rect(&ready.marker_rect),
        viewport: Size {
            width: ready.viewport.width,
            height: ready.viewport.height,
        },
    }
}

fn page_scale(value: f64) -> f64 {
    if value.is_finite() && value > 0.0 && value <= MAX_SCALE {
        value
    } else {
        1.0
    }
}

fn held(crop: Crop, ready: &CaptureReadyPayload) -> HeldImage {
    let region = crop.region;
    HeldImage {
        asset: crop.asset,
        capture: ImageCapture {
            crop: Rect {
                left: f64::from(region.x),
                top: f64::from(region.y),
                width: f64::from(region.width),
                height: f64::from(region.height),
            },
            marker: core_rect(&ready.marker_rect),
            scale: page_scale(crop.scale),
            captured_at: er_service::clock::now_rfc3339(),
        },
        scroll: (ready.scroll.x, ready.scroll.y),
        device_scale: page_scale(ready.scale),
        zoom: page_scale(ready.zoom),
    }
}

type Waiting = HashMap<(u64, String), (String, oneshot::Sender<CaptureReadyPayload>)>;

#[derive(Debug, Default)]
pub struct CaptureInbox {
    waiting: Mutex<Waiting>,
    running: Mutex<HashSet<u64>>,
}

impl CaptureInbox {
    pub fn claim(&self, tab: u64) -> bool {
        self.running
            .lock()
            .is_ok_and(|mut running| running.insert(tab))
    }

    pub fn release(&self, tab: u64) {
        if let Ok(mut running) = self.running.lock() {
            running.remove(&tab);
        }
    }

    pub fn expect(&self, tab: u64, doc: &str, req: &str) -> oneshot::Receiver<CaptureReadyPayload> {
        let (tx, rx) = oneshot::channel();
        if let Ok(mut waiting) = self.waiting.lock() {
            waiting.insert((tab, req.to_string()), (doc.to_string(), tx));
        }
        rx
    }

    pub fn answer(
        &self,
        tab: u64,
        doc: &str,
        req: Option<&str>,
        payload: CaptureReadyPayload,
    ) -> bool {
        let Some(req) = req else {
            return false;
        };
        let Ok(mut waiting) = self.waiting.lock() else {
            return false;
        };
        let key = (tab, req.to_string());
        if waiting
            .get(&key)
            .is_none_or(|(expected, _)| expected != doc)
        {
            return false;
        }
        waiting
            .remove(&key)
            .is_some_and(|(_, tx)| tx.send(payload).is_ok())
    }

    pub fn forget(&self, tab: u64, req: &str) {
        if let Ok(mut waiting) = self.waiting.lock() {
            waiting.remove(&(tab, req.to_string()));
        }
    }
}

pub async fn wait_ready(
    rx: oneshot::Receiver<CaptureReadyPayload>,
    wait: Duration,
) -> Option<CaptureReadyPayload> {
    tokio::time::timeout(wait, rx).await.ok()?.ok()
}
