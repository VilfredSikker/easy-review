use std::collections::HashMap;
use std::future::Future;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use er_protocol::{BrowserLocator, BrowserPoint, BrowserRect, CaptureReadyPayload};
use er_service::front_end::browser_annotations::{
    AssetError, AssetId, ImageCapture, Rect, Size, MAX_SCALE,
};
use tokio::sync::oneshot;

use crate::browser_capture::{crop_snapshot, CaptureError, CaptureGeometry, Crop};
use crate::browser_drafts::HeldImage;

pub const UNSUPPORTED: &str = "Screenshot unavailable on this platform";
pub const PAGE_CHANGED: &str = "The page changed during the capture";
pub const NO_ANSWER: &str = "The page did not answer in time";
pub const OFFSCREEN: &str = "The target was not on screen";
pub const TARGET_GONE: &str = "The target is no longer on the page";
pub const SKIPPED: &str = "The page could not prepare the capture";
pub const SNAPSHOT_FAILED: &str = "The page snapshot failed";
pub const TOO_LARGE: &str = "The screenshot is too large to keep";
pub const CROP_FAILED: &str = "The screenshot could not be cropped";
pub const NUMBER_CHANGED: &str = "The note number changed";

pub fn too_slow(budget: Duration) -> String {
    let millis = budget.as_millis();
    if millis.is_multiple_of(1000) {
        let seconds = millis / 1000;
        let unit = if seconds == 1 { "second" } else { "seconds" };
        format!("The capture did not finish within {seconds} {unit}")
    } else {
        format!("The capture did not finish within {millis} ms")
    }
}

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
    pub seq: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CaptureAsk {
    pub req: String,
    pub number: u32,
    pub locator: Option<BrowserLocator>,
    pub rect: BrowserRect,
    pub scroll: Option<BrowserPoint>,
}

pub trait CapturePage: Sync {
    fn frozen(&self) -> Option<Frozen>;
    fn settle(&self) -> impl Future<Output = ()> + Send;
    fn prepare(
        &self,
        doc: &str,
        ask: &CaptureAsk,
        wait: Duration,
    ) -> impl Future<Output = Option<CaptureReadyPayload>> + Send;
    fn snapshot(&self) -> impl Future<Output = Result<Vec<u8>, String>> + Send;
    fn clear(&self, req: &str);
    fn asset_id(&self) -> AssetId;
}

#[derive(Debug, Clone, PartialEq)]
pub enum CaptureOutcome {
    Captured(Box<HeldImage>),
    Unavailable(String),
}

impl CaptureOutcome {
    pub fn into_result(self) -> Result<HeldImage, String> {
        match self {
            Self::Captured(held) => Ok(*held),
            Self::Unavailable(reason) => Err(reason),
        }
    }
}

fn unavailable(reason: &str) -> CaptureOutcome {
    CaptureOutcome::Unavailable(reason.to_string())
}

pub async fn capture_for_draft<P: CapturePage>(
    page: &P,
    frozen: &Frozen,
    ask: &CaptureAsk,
    times: CaptureTimes,
) -> CaptureOutcome {
    let attempt = tokio::time::timeout(times.budget, attempt(page, frozen, ask, times));
    let outcome = attempt.await;
    page.clear(&ask.req);
    outcome.unwrap_or_else(|_| CaptureOutcome::Unavailable(too_slow(times.budget)))
}

async fn attempt<P: CapturePage>(
    page: &P,
    frozen: &Frozen,
    ask: &CaptureAsk,
    times: CaptureTimes,
) -> CaptureOutcome {
    let still = || page.frozen().as_ref() == Some(frozen);
    if !still() {
        return unavailable(PAGE_CHANGED);
    }
    page.settle().await;
    if !still() {
        return unavailable(PAGE_CHANGED);
    }
    let Some(ready) = page.prepare(&frozen.doc, ask, times.ready).await else {
        return unavailable(NO_ANSWER);
    };
    if let Some(skip) = ready.skip.as_deref() {
        return unavailable(skip_reason(skip));
    }
    let png = match page.snapshot().await {
        Ok(png) => png,
        Err(_) => return unavailable(SNAPSHOT_FAILED),
    };
    if !still() {
        return unavailable(PAGE_CHANGED);
    }
    let after = page.prepare(&frozen.doc, ask, times.ready).await;
    if after.is_none_or(|after| after.geometry_rev != ready.geometry_rev) || !still() {
        return unavailable(PAGE_CHANGED);
    }
    let geometry = geometry_of(&ready);
    let id = page.asset_id();
    let cropped = tokio::task::spawn_blocking(move || crop_snapshot(&png, &geometry, id)).await;
    match cropped {
        Ok(Ok(crop)) => CaptureOutcome::Captured(Box::new(held(crop, &ready, ask.number))),
        Ok(Err(error)) => unavailable(crop_reason(&error)),
        Err(_) => unavailable(CROP_FAILED),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Settle {
    pub quiet: Duration,
    pub limit: Duration,
    pub step: Duration,
}

impl Default for Settle {
    fn default() -> Self {
        Self {
            quiet: Duration::from_millis(150),
            limit: Duration::from_secs(1),
            step: Duration::from_millis(25),
        }
    }
}

fn settled(placed: Option<Instant>, now: Instant, quiet: Duration) -> bool {
    placed.is_none_or(|placed| now.saturating_duration_since(placed) >= quiet)
}

pub async fn settle_after(placed: impl Fn() -> Option<Instant>, settle: Settle) -> bool {
    let started = Instant::now();
    while started.elapsed() < settle.limit {
        if settled(placed(), Instant::now(), settle.quiet) {
            return true;
        }
        tokio::time::sleep(settle.step).await;
    }
    false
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

fn held(crop: Crop, ready: &CaptureReadyPayload, number: u32) -> HeldImage {
    let region = crop.region;
    HeldImage {
        asset: crop.asset,
        number,
        target: core_rect(&ready.target_rect),
        viewport: Size {
            width: ready.viewport.width,
            height: ready.viewport.height,
        },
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
}

impl CaptureInbox {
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
