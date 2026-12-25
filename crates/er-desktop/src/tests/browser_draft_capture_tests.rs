use std::io::Cursor;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use er_protocol::{BrowserPoint, BrowserRect, BrowserSize, CaptureReadyPayload};
use er_service::front_end::browser_annotations::{AssetError, AssetId};

use crate::browser_capture::CaptureError;
use crate::browser_draft_capture::{
    capture_for_draft, crop_reason, skip_reason, wait_ready, CaptureInbox, CaptureOutcome,
    CapturePage, CaptureTimes, Frozen, CROP_FAILED, NO_ANSWER, OFFSCREEN, PAGE_CHANGED, SKIPPED,
    SNAPSHOT_FAILED, TARGET_GONE, TOO_LARGE, TOO_SLOW,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum During {
    Nothing,
    Scroll,
    Navigate,
    Hang,
    Fail,
}

struct FakePage {
    doc: Mutex<String>,
    rev: AtomicU64,
    answers: bool,
    skip: Option<&'static str>,
    during: During,
    prepared: Mutex<Vec<(String, String, u32)>>,
    cleared: Mutex<Vec<String>>,
    snapshots: AtomicU64,
}

impl FakePage {
    fn new(during: During) -> Self {
        Self {
            doc: Mutex::new("1.3".into()),
            rev: AtomicU64::new(4),
            answers: true,
            skip: None,
            during,
            prepared: Mutex::new(Vec::new()),
            cleared: Mutex::new(Vec::new()),
            snapshots: AtomicU64::new(0),
        }
    }

    fn cleared(&self) -> Vec<String> {
        self.cleared.lock().unwrap().clone()
    }
}

fn png(width: u32, height: u32) -> Vec<u8> {
    let image = image::RgbaImage::from_pixel(width, height, image::Rgba([20, 40, 60, 255]));
    let mut bytes = Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(image)
        .write_to(&mut bytes, image::ImageFormat::Png)
        .unwrap();
    bytes.into_inner()
}

impl CapturePage for FakePage {
    fn frozen(&self) -> Option<Frozen> {
        Some(Frozen {
            doc: self.doc.lock().unwrap().clone(),
            draft: "draft-1".into(),
        })
    }

    async fn settle(&self) {}

    async fn prepare(
        &self,
        doc: &str,
        req: &str,
        number: u32,
        wait: Duration,
    ) -> Option<CaptureReadyPayload> {
        self.prepared
            .lock()
            .unwrap()
            .push((doc.to_string(), req.to_string(), number));
        if !self.answers {
            tokio::time::sleep(wait).await;
            return None;
        }
        Some(CaptureReadyPayload {
            target_rect: BrowserRect {
                left: 200.0,
                top: 300.0,
                width: 100.0,
                height: 50.0,
            },
            marker_rect: BrowserRect {
                left: 288.0,
                top: 291.0,
                width: 22.0,
                height: 18.0,
            },
            viewport: BrowserSize {
                width: 1000.0,
                height: 800.0,
            },
            scroll: BrowserPoint { x: 0.0, y: 120.0 },
            scale: 2.0,
            zoom: 1.0,
            geometry_rev: self.rev.load(Ordering::SeqCst),
            skip: self.skip.map(str::to_string),
        })
    }

    async fn snapshot(&self) -> Result<Vec<u8>, String> {
        self.snapshots.fetch_add(1, Ordering::SeqCst);
        match self.during {
            During::Nothing => {}
            During::Scroll => {
                self.rev.fetch_add(1, Ordering::SeqCst);
            }
            During::Navigate => *self.doc.lock().unwrap() = "1.4".into(),
            During::Hang => tokio::time::sleep(Duration::from_secs(60)).await,
            During::Fail => return Err("WebKit gave up".into()),
        }
        Ok(png(2000, 1600))
    }

    fn clear(&self, req: &str) {
        self.cleared.lock().unwrap().push(req.to_string());
    }

    fn asset_id(&self) -> AssetId {
        AssetId::derived("northwind/ledger draft capture")
    }
}

fn frozen() -> Frozen {
    Frozen {
        doc: "1.3".into(),
        draft: "draft-1".into(),
    }
}

fn times() -> CaptureTimes {
    CaptureTimes {
        ready: Duration::from_millis(50),
        budget: Duration::from_secs(30),
    }
}

fn run_within(page: &FakePage, times: CaptureTimes) -> CaptureOutcome {
    tokio::runtime::Runtime::new()
        .unwrap()
        .block_on(capture_for_draft(page, &frozen(), "cap-7", 3, times))
}

fn run(page: &FakePage) -> CaptureOutcome {
    run_within(page, times())
}

#[test]
fn a_still_page_gives_a_cropped_image_of_the_target_and_its_number() {
    let page = FakePage::new(During::Nothing);
    let CaptureOutcome::Captured(held) = run(&page) else {
        panic!("no image");
    };
    assert_eq!((held.asset.width(), held.asset.height()), (348, 246));
    let exact = |got: f64, want: f64| (got - want).abs() < f64::EPSILON;
    assert!(
        exact(held.capture.crop.left, 336.0),
        "{:?}",
        held.capture.crop
    );
    assert!(exact(held.capture.scale, 2.0));
    assert!(exact(held.capture.marker.width, 22.0));
    assert!(exact(held.scroll.1, 120.0) && exact(held.scroll.0, 0.0));
    assert!(exact(held.device_scale, 2.0) && exact(held.zoom, 1.0));
    let prepared = page.prepared.lock().unwrap().clone();
    assert_eq!(
        prepared,
        vec![
            ("1.3".into(), "cap-7".into(), 3),
            ("1.3".into(), "cap-7".into(), 3)
        ],
        "measured before and after the snapshot"
    );
    assert_eq!(page.cleared(), vec!["cap-7".to_string()]);
}

#[test]
fn a_scroll_during_the_snapshot_gives_no_image() {
    let page = FakePage::new(During::Scroll);
    assert_eq!(run(&page), CaptureOutcome::Unavailable(PAGE_CHANGED));
    assert_eq!(page.cleared(), vec!["cap-7".to_string()]);
}

#[test]
fn a_new_document_during_the_snapshot_gives_no_image() {
    let page = FakePage::new(During::Navigate);
    assert_eq!(run(&page), CaptureOutcome::Unavailable(PAGE_CHANGED));
    assert_eq!(page.cleared(), vec!["cap-7".to_string()]);
}

#[test]
fn a_document_that_moved_before_the_capture_is_not_measured() {
    let page = FakePage::new(During::Nothing);
    *page.doc.lock().unwrap() = "1.4".into();
    assert_eq!(run(&page), CaptureOutcome::Unavailable(PAGE_CHANGED));
    assert!(page.prepared.lock().unwrap().is_empty());
    assert_eq!(page.snapshots.load(Ordering::SeqCst), 0);
    assert_eq!(page.cleared(), vec!["cap-7".to_string()]);
}

#[test]
fn a_page_that_does_not_answer_gives_no_image_and_is_still_cleared() {
    let mut page = FakePage::new(During::Nothing);
    page.answers = false;
    assert_eq!(run(&page), CaptureOutcome::Unavailable(NO_ANSWER));
    assert_eq!(page.snapshots.load(Ordering::SeqCst), 0);
    assert_eq!(page.cleared(), vec!["cap-7".to_string()]);
}

#[test]
fn a_snapshot_past_the_budget_gives_no_image_and_is_still_cleared() {
    let page = FakePage::new(During::Hang);
    let started = std::time::Instant::now();
    let short = CaptureTimes {
        budget: Duration::from_millis(300),
        ..times()
    };
    assert_eq!(
        run_within(&page, short),
        CaptureOutcome::Unavailable(TOO_SLOW)
    );
    assert!(started.elapsed() < Duration::from_secs(5));
    assert_eq!(page.cleared(), vec!["cap-7".to_string()]);
}

#[test]
fn a_failed_snapshot_gives_a_fixed_reason() {
    let page = FakePage::new(During::Fail);
    assert_eq!(run(&page), CaptureOutcome::Unavailable(SNAPSHOT_FAILED));
    assert_eq!(page.cleared(), vec!["cap-7".to_string()]);
}

#[test]
fn a_skip_is_recorded_with_a_fixed_reason_and_takes_no_snapshot() {
    for (skip, reason) in [
        ("offscreen", OFFSCREEN),
        ("target_missing", TARGET_GONE),
        ("/Users/ada/secret <b>html</b>", SKIPPED),
    ] {
        let mut page = FakePage::new(During::Nothing);
        page.skip = Some(skip);
        assert_eq!(run(&page), CaptureOutcome::Unavailable(reason), "{skip}");
        assert_eq!(page.snapshots.load(Ordering::SeqCst), 0);
        assert_eq!(page.cleared(), vec!["cap-7".to_string()]);
    }
    assert_eq!(skip_reason("no_target"), TARGET_GONE);
}

#[test]
fn crop_errors_map_to_fixed_reasons_without_paths() {
    assert_eq!(
        crop_reason(&CaptureError::Asset(AssetError::TooLarge { bytes: 9 })),
        TOO_LARGE
    );
    assert_eq!(
        crop_reason(&CaptureError::Asset(AssetError::TooWide {
            width: 5000,
            height: 1
        })),
        TOO_LARGE
    );
    assert_eq!(crop_reason(&CaptureError::OutsideImage), OFFSCREEN);
    assert_eq!(
        crop_reason(&CaptureError::SnapshotNotViewport { image_height: 3 }),
        PAGE_CHANGED
    );
    assert_eq!(
        crop_reason(&CaptureError::Decode("/tmp/northwind/x.png".into())),
        CROP_FAILED
    );
    for reason in [
        TOO_LARGE,
        OFFSCREEN,
        PAGE_CHANGED,
        CROP_FAILED,
        SNAPSHOT_FAILED,
    ] {
        assert!(!reason.contains('/'), "{reason}");
    }
}

fn ready(rev: u64) -> CaptureReadyPayload {
    CaptureReadyPayload {
        target_rect: BrowserRect {
            left: 0.0,
            top: 0.0,
            width: 1.0,
            height: 1.0,
        },
        marker_rect: BrowserRect {
            left: 0.0,
            top: 0.0,
            width: 1.0,
            height: 1.0,
        },
        viewport: BrowserSize {
            width: 10.0,
            height: 10.0,
        },
        scroll: BrowserPoint { x: 0.0, y: 0.0 },
        scale: 1.0,
        zoom: 1.0,
        geometry_rev: rev,
        skip: None,
    }
}

#[test]
fn the_inbox_hands_a_reply_only_to_its_tab_request_and_document() {
    let inbox = CaptureInbox::default();
    let rx = inbox.expect(4, "1.3", "cap-1");
    assert!(
        !inbox.answer(5, "1.3", Some("cap-1"), ready(1)),
        "other tab"
    );
    assert!(
        !inbox.answer(4, "1.4", Some("cap-1"), ready(1)),
        "other document"
    );
    assert!(
        !inbox.answer(4, "1.3", Some("cap-2"), ready(1)),
        "other request"
    );
    assert!(!inbox.answer(4, "1.3", None, ready(1)), "no request");
    assert!(inbox.answer(4, "1.3", Some("cap-1"), ready(9)));
    assert!(
        !inbox.answer(4, "1.3", Some("cap-1"), ready(10)),
        "answered once"
    );
    let got = tokio::runtime::Runtime::new()
        .unwrap()
        .block_on(wait_ready(rx, Duration::from_millis(50)));
    assert_eq!(got.map(|ready| ready.geometry_rev), Some(9));
    let forgotten = inbox.expect(4, "1.3", "cap-3");
    inbox.forget(4, "cap-3");
    assert!(!inbox.answer(4, "1.3", Some("cap-3"), ready(1)));
    let none = tokio::runtime::Runtime::new()
        .unwrap()
        .block_on(wait_ready(forgotten, Duration::from_millis(50)));
    assert_eq!(none, None);
}

#[test]
fn one_capture_runs_per_tab_at_a_time() {
    let inbox = CaptureInbox::default();
    assert!(inbox.claim(4));
    assert!(!inbox.claim(4), "a second capture on the same tab waits");
    assert!(inbox.claim(5));
    inbox.release(4);
    assert!(inbox.claim(4));
}
