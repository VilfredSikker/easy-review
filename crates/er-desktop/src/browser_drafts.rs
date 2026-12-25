use std::collections::HashMap;

use er_protocol::{
    BrowserDraftImage, BrowserDraftTarget, BrowserDraftView, BrowserLocator, BrowserPoint,
    BrowserRect, PaintedView, MAX_NOTE_BYTES, MAX_STRING_BYTES,
};
use er_service::front_end::browser_annotations::{ImageCapture, PngAsset, Rect, Size};
use er_service::front_end::TabKey;
use url::Url;

#[derive(Debug, Clone, PartialEq)]
pub struct OpenDraft {
    pub generation: u64,
    pub document: u64,
    pub view: PaintedView,
    pub target: BrowserDraftTarget,
    pub replace: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DraftRefusal {
    AlreadyOpen,
    PageMoved,
    NoNotes,
    InvalidTarget,
    NoDraft,
    OtherView,
    Empty,
    TooLong,
}

impl DraftRefusal {
    pub const fn message(self) -> &'static str {
        match self {
            Self::AlreadyOpen => "A note is already open on this tab; replace its target first",
            Self::PageMoved => "The page changed before the note opened",
            Self::NoNotes => "This page can't hold notes",
            Self::InvalidTarget => "The selected target is out of bounds",
            Self::NoDraft => "This note is no longer open",
            Self::OtherView => {
                "This note was started in another view; return to that view to save it"
            }
            Self::Empty => "Write a note before saving",
            Self::TooLong => "The note is over 8 KiB",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct HeldImage {
    pub asset: PngAsset,
    pub number: u32,
    pub capture: ImageCapture,
    pub target: Rect,
    pub viewport: Size,
    pub scroll: (f64, f64),
    pub device_scale: f64,
    pub zoom: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CaptureTicket {
    pub seq: u64,
    pub draft: String,
    pub generation: u64,
    pub document: u64,
    pub locator: Option<BrowserLocator>,
    pub rect: BrowserRect,
    pub scroll: Option<BrowserPoint>,
}

#[derive(Debug, Default)]
pub struct BrowserDrafts {
    drafts: HashMap<TabKey, BrowserDraftView>,
    opened: u64,
    held: HashMap<TabKey, HeldImage>,
    capturing: HashMap<TabKey, u64>,
    captures: u64,
}

impl BrowserDrafts {
    pub fn get(&self, tab: TabKey) -> Option<&BrowserDraftView> {
        self.drafts.get(&tab)
    }

    pub fn open(
        &mut self,
        tab: TabKey,
        at: (u64, u64),
        page: Option<&str>,
        open: OpenDraft,
    ) -> Result<&BrowserDraftView, DraftRefusal> {
        let Some(page) = page.filter(|_| (open.generation, open.document) == at) else {
            return Err(DraftRefusal::PageMoved);
        };
        let Some(page) = page_key(page).filter(|page| page.len() <= MAX_STRING_BYTES) else {
            return Err(DraftRefusal::NoNotes);
        };
        if open.target.validate().is_err() {
            return Err(DraftRefusal::InvalidTarget);
        }
        if self.drafts.contains_key(&tab) && !open.replace {
            return Err(DraftRefusal::AlreadyOpen);
        }
        self.opened += 1;
        let draft = BrowserDraftView {
            draft: format!("draft-{}", self.opened),
            generation: open.generation,
            document: open.document,
            view: open.view,
            page,
            target: open.target,
            client_id: client_id(self.opened),
            image: BrowserDraftImage::None,
        };
        self.forget_image(tab);
        self.drafts.insert(tab, draft);
        Ok(&self.drafts[&tab])
    }

    pub fn discard(&mut self, tab: TabKey, draft: &str) -> bool {
        if self.get(tab).is_some_and(|open| open.draft == draft) {
            self.drafts.remove(&tab);
            self.forget_image(tab);
            return true;
        }
        false
    }

    fn forget_image(&mut self, tab: TabKey) {
        self.held.remove(&tab);
        self.capturing.remove(&tab);
    }

    fn named_mut(&mut self, tab: TabKey, draft: &str) -> Option<&mut BrowserDraftView> {
        self.drafts.get_mut(&tab).filter(|open| open.draft == draft)
    }

    pub fn begin_capture(
        &mut self,
        tab: TabKey,
        draft: &str,
        supported: bool,
    ) -> Result<Option<CaptureTicket>, DraftRefusal> {
        let open = self.named_mut(tab, draft).ok_or(DraftRefusal::NoDraft)?;
        if !supported {
            open.image = BrowserDraftImage::Unsupported;
            self.forget_image(tab);
            return Ok(None);
        }
        open.image = BrowserDraftImage::Capturing;
        let (generation, document) = (open.generation, open.document);
        let (locator, rect) = (open.target.locator.clone(), open.target.rect.clone());
        let scroll = open.target.scroll.clone();
        self.held.remove(&tab);
        self.captures += 1;
        self.capturing.insert(tab, self.captures);
        Ok(Some(CaptureTicket {
            seq: self.captures,
            draft: draft.to_string(),
            generation,
            document,
            locator,
            rect,
            scroll,
        }))
    }

    pub fn capture_seq(&self, tab: TabKey) -> Option<u64> {
        self.capturing.get(&tab).copied()
    }

    pub fn finish_capture(
        &mut self,
        tab: TabKey,
        ticket: &CaptureTicket,
        outcome: Result<HeldImage, String>,
    ) -> bool {
        if self.capturing.get(&tab) != Some(&ticket.seq) {
            return false;
        }
        let Some(open) = self.named_mut(tab, &ticket.draft) else {
            return false;
        };
        let held = match outcome {
            Ok(held) => {
                open.image = BrowserDraftImage::Captured {
                    asset_id: held.asset.id().to_string(),
                    width: held.asset.width(),
                    height: held.asset.height(),
                };
                Some(held)
            }
            Err(reason) => {
                open.image = BrowserDraftImage::Unavailable { reason };
                None
            }
        };
        self.capturing.remove(&tab);
        if let Some(held) = held {
            self.held.insert(tab, held);
        }
        true
    }

    pub fn remove_image(&mut self, tab: TabKey, draft: &str) -> bool {
        let Some(open) = self.named_mut(tab, draft) else {
            return false;
        };
        open.image = BrowserDraftImage::None;
        self.forget_image(tab);
        true
    }

    pub fn held(&self, tab: TabKey, draft: &str) -> Option<&HeldImage> {
        self.get(tab)
            .filter(|open| open.draft == draft)
            .and_then(|_| self.held.get(&tab))
    }

    pub fn held_asset(&self, tab: TabKey, asset_id: &str) -> Option<&PngAsset> {
        self.held
            .get(&tab)
            .map(|held| &held.asset)
            .filter(|asset| asset.id().as_str() == asset_id)
    }

    pub fn to_save(
        &self,
        tab: TabKey,
        draft: &str,
        view: &PaintedView,
        text: &str,
    ) -> Result<BrowserDraftView, DraftRefusal> {
        if text.len() > MAX_NOTE_BYTES {
            return Err(DraftRefusal::TooLong);
        }
        if text.trim().is_empty() {
            return Err(DraftRefusal::Empty);
        }
        let open = self
            .get(tab)
            .filter(|open| open.draft == draft)
            .ok_or(DraftRefusal::NoDraft)?;
        if &open.view != view {
            return Err(DraftRefusal::OtherView);
        }
        Ok(open.clone())
    }

    pub fn saved(&mut self, tab: TabKey, saved: &BrowserDraftView) -> bool {
        let same = self
            .get(tab)
            .is_some_and(|open| open.draft == saved.draft && open.client_id == saved.client_id);
        if same {
            self.drafts.remove(&tab);
            self.forget_image(tab);
        }
        same
    }

    pub fn follow_page(&mut self, tab: TabKey, generation: u64, document: u64) -> bool {
        let ended = self
            .get(tab)
            .is_some_and(|open| (open.generation, open.document) != (generation, document));
        if ended {
            self.drafts.remove(&tab);
            self.forget_image(tab);
        }
        ended
    }

    pub fn retain_tabs(&mut self, live: &[TabKey]) {
        self.drafts.retain(|key, _| live.contains(key));
        self.held.retain(|key, _| live.contains(key));
        self.capturing.retain(|key, _| live.contains(key));
    }
}

fn client_id(seq: u64) -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    format!("ui-{nanos:x}-{:x}-{seq}", std::process::id())
}

pub fn page_key(url: &str) -> Option<String> {
    let real = if let Some(rest) = url.strip_prefix("erps://") {
        format!("https://{rest}")
    } else if let Some(rest) = url.strip_prefix("erp://") {
        format!("http://{rest}")
    } else {
        url.to_string()
    };
    let parsed = Url::parse(&real).ok()?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return None;
    }
    let host = parsed.host_str()?;
    let port = parsed
        .port()
        .map(|port| format!(":{port}"))
        .unwrap_or_default();
    let route = parsed
        .fragment()
        .and_then(|fragment| fragment.strip_prefix('/'))
        .map(|rest| format!("/{rest}"))
        .unwrap_or_default();
    Some(format!(
        "{}://{host}{port}{}{route}",
        parsed.scheme(),
        parsed.path()
    ))
}

#[cfg(test)]
mod tests {
    use er_protocol::{BrowserLocator, BrowserRect, BrowserSize};

    use super::*;

    const PAGE: &str = "http://localhost:5173/form.html";

    fn view(mode: &str) -> PaintedView {
        PaintedView {
            repo_root: "/work/northwind/ledger".into(),
            pr_number: None,
            branch: "main".into(),
            mode: mode.into(),
        }
    }

    fn target(selector: &str) -> BrowserDraftTarget {
        BrowserDraftTarget {
            locator: Some(BrowserLocator {
                selector: selector.into(),
                frame_chain: Vec::new(),
                shadow_chain: Vec::new(),
                fingerprint: String::new(),
            }),
            description: Some("button \"Save\"".into()),
            rect: BrowserRect {
                left: 4.0,
                top: 8.0,
                width: 60.0,
                height: 20.0,
            },
            dom_context: None,
            limitation: None,
            viewport: BrowserSize {
                width: 1280.0,
                height: 800.0,
            },
            scroll: None,
        }
    }

    fn opening(selector: &str, document: u64) -> OpenDraft {
        OpenDraft {
            generation: 1,
            document,
            view: view("branch"),
            target: target(selector),
            replace: false,
        }
    }

    fn opened(drafts: &mut BrowserDrafts, tab: TabKey, open: OpenDraft) -> BrowserDraftView {
        drafts
            .open(tab, (1, open.document), Some(PAGE), open)
            .unwrap_or_else(|e| panic!("{e:?}"))
            .clone()
    }

    #[test]
    fn a_tab_holds_one_draft_and_a_new_target_asks_to_replace_it() {
        let mut drafts = BrowserDrafts::default();
        let tab = TabKey::next();
        let first = opened(&mut drafts, tab, opening("#save", 3));
        assert!(first.client_id.starts_with("ui-"), "{}", first.client_id);
        assert_eq!(
            drafts
                .open(tab, (1, 3), Some(PAGE), opening("#cancel", 3))
                .err(),
            Some(DraftRefusal::AlreadyOpen)
        );
        assert_eq!(drafts.get(tab), Some(&first), "nothing re-targets silently");
        let replaced = opened(
            &mut drafts,
            tab,
            OpenDraft {
                replace: true,
                ..opening("#cancel", 3)
            },
        );
        assert_ne!(replaced.draft, first.draft);
        assert_ne!(replaced.client_id, first.client_id);
        assert_eq!(
            replaced.target.locator.map(|l| l.selector).as_deref(),
            Some("#cancel")
        );
    }

    #[test]
    fn the_page_comes_from_the_committed_url_keyed_as_the_ui_keys_it() {
        let key = |url: &str| page_key(url);
        assert_eq!(
            key("http://LocalHost:5173/form.html?step=2#total").as_deref(),
            Some("http://localhost:5173/form.html")
        );
        assert_eq!(
            key("erp://localhost:5173/app#/ledger/7").as_deref(),
            Some("http://localhost:5173/app/ledger/7")
        );
        assert_eq!(
            key("erps://northwind.test#/").as_deref(),
            Some("https://northwind.test//")
        );
        assert_eq!(
            key("https://northwind.test:443/").as_deref(),
            Some("https://northwind.test/")
        );
        assert_eq!(key("about:blank"), None);
        assert_eq!(key("file:///etc/hosts"), None);
        let mut drafts = BrowserDrafts::default();
        let tab = TabKey::next();
        assert_eq!(
            drafts.open(tab, (1, 3), None, opening("#save", 3)).err(),
            Some(DraftRefusal::PageMoved)
        );
        for page in ["about:blank", "file:///etc/hosts"] {
            assert_eq!(
                drafts
                    .open(tab, (1, 3), Some(page), opening("#save", 3))
                    .err(),
                Some(DraftRefusal::NoNotes)
            );
        }
        assert_eq!(
            DraftRefusal::NoNotes.message(),
            "This page can't hold notes"
        );
        let open = drafts
            .open(
                tab,
                (1, 3),
                Some("http://localhost:5173/form.html?evil=1"),
                opening("#save", 3),
            )
            .map(|draft| draft.page.clone());
        assert_eq!(open.as_deref(), Ok(PAGE));
    }

    #[test]
    fn discard_removes_only_the_named_draft() {
        let mut drafts = BrowserDrafts::default();
        let tab = TabKey::next();
        let open = opened(&mut drafts, tab, opening("#save", 3));
        assert!(!drafts.discard(tab, "draft-999"));
        assert!(drafts.get(tab).is_some());
        assert!(drafts.discard(tab, &open.draft));
        assert_eq!(drafts.get(tab), None);
    }

    #[test]
    fn the_next_selection_opens_after_the_host_refused_one() {
        let mut drafts = BrowserDrafts::default();
        let tab = TabKey::next();
        assert_eq!(
            drafts
                .open(tab, (1, 4), Some(PAGE), opening("#save", 3))
                .err(),
            Some(DraftRefusal::PageMoved)
        );
        let mut far = opening("#save", 4);
        far.target.rect.left = f64::INFINITY;
        assert_eq!(
            drafts.open(tab, (1, 4), Some(PAGE), far).err(),
            Some(DraftRefusal::InvalidTarget)
        );
        assert_eq!(drafts.get(tab), None);
        opened(&mut drafts, tab, opening("#save", 4));
    }

    #[test]
    fn leaving_the_tab_holds_back_no_other_tabs_selection() {
        let mut drafts = BrowserDrafts::default();
        let (a, b) = (TabKey::next(), TabKey::next());
        let on_a = opened(&mut drafts, a, opening("#save", 3));
        let on_b = opened(&mut drafts, b, opening("#save", 3));
        assert_ne!(on_a.client_id, on_b.client_id);
        assert_eq!(drafts.get(a), Some(&on_a));
        drafts.retain_tabs(&[b]);
        assert_eq!(drafts.get(a), None);
        assert_eq!(drafts.get(b), Some(&on_b));
    }

    #[test]
    fn a_draft_ends_with_its_document_and_not_while_it_loads() {
        let mut drafts = BrowserDrafts::default();
        let tab = TabKey::next();
        opened(&mut drafts, tab, opening("#save", 3));
        assert!(!drafts.follow_page(tab, 1, 3), "its own document finishing");
        assert!(drafts.get(tab).is_some());
        assert!(drafts.follow_page(tab, 1, 4), "the next document");
        assert_eq!(drafts.get(tab), None);
        opened(&mut drafts, tab, opening("#save", 4));
        assert!(drafts.follow_page(tab, 2, 0), "a new child");
        assert_eq!(drafts.get(tab), None);
    }

    #[test]
    fn a_save_checks_the_text_the_draft_and_the_view() {
        let mut drafts = BrowserDrafts::default();
        let tab = TabKey::next();
        let open = opened(&mut drafts, tab, opening("#save", 3));
        let branch = view("branch");
        let long = "x".repeat(MAX_NOTE_BYTES + 1);
        assert_eq!(
            drafts.to_save(tab, &open.draft, &branch, &long).err(),
            Some(DraftRefusal::TooLong)
        );
        let full = "x".repeat(MAX_NOTE_BYTES);
        assert!(drafts.to_save(tab, &open.draft, &branch, &full).is_ok());
        assert_eq!(
            drafts.to_save(tab, &open.draft, &branch, "  \n").err(),
            Some(DraftRefusal::Empty)
        );
        assert_eq!(
            drafts.to_save(tab, "draft-0", &branch, "Too tight").err(),
            Some(DraftRefusal::NoDraft)
        );
        assert_eq!(
            drafts
                .to_save(tab, &open.draft, &view("staged"), "Too tight")
                .err(),
            Some(DraftRefusal::OtherView)
        );
        let saving = drafts
            .to_save(tab, &open.draft, &branch, "Too tight")
            .unwrap_or_else(|e| panic!("{e:?}"));
        assert_eq!(saving, open, "a retry sends the same client id");
        assert!(drafts.get(tab).is_some(), "only a confirmed save closes it");
        assert!(drafts.saved(tab, &saving));
        assert_eq!(drafts.get(tab), None);
        assert!(!drafts.saved(tab, &saving));
    }

    #[test]
    fn a_confirmation_for_a_replaced_draft_keeps_the_new_one() {
        let mut drafts = BrowserDrafts::default();
        let tab = TabKey::next();
        let open = opened(&mut drafts, tab, opening("#save", 3));
        let saving = drafts
            .to_save(tab, &open.draft, &view("branch"), "Too tight")
            .unwrap_or_else(|e| panic!("{e:?}"));
        let next = opened(
            &mut drafts,
            tab,
            OpenDraft {
                replace: true,
                ..opening("#cancel", 3)
            },
        );
        assert!(!drafts.saved(tab, &saving));
        assert_eq!(drafts.get(tab), Some(&next));
    }

    fn held(seed: &str) -> HeldImage {
        use er_service::front_end::browser_annotations::AssetId;
        let png = {
            let image = image::RgbImage::new(4, 3);
            let mut bytes = std::io::Cursor::new(Vec::new());
            image::DynamicImage::ImageRgb8(image)
                .write_to(&mut bytes, image::ImageFormat::Png)
                .unwrap_or_else(|e| panic!("{e}"));
            bytes.into_inner()
        };
        let rect = Rect {
            left: 0.0,
            top: 0.0,
            width: 4.0,
            height: 3.0,
        };
        HeldImage {
            asset: PngAsset::validate(AssetId::derived(seed), png)
                .unwrap_or_else(|e| panic!("{e:?}")),
            number: 1,
            target: rect,
            viewport: Size {
                width: 4.0,
                height: 3.0,
            },
            capture: ImageCapture {
                crop: rect,
                marker: rect,
                scale: 1.0,
                captured_at: "2026-12-25T10:00:00Z".into(),
            },
            scroll: (0.0, 0.0),
            device_scale: 1.0,
            zoom: 1.0,
        }
    }

    fn ticket(drafts: &mut BrowserDrafts, tab: TabKey, draft: &str) -> CaptureTicket {
        drafts
            .begin_capture(tab, draft, true)
            .unwrap_or_else(|e| panic!("{e:?}"))
            .unwrap_or_else(|| panic!("no ticket"))
    }

    #[test]
    fn a_region_capture_names_the_scroll_the_region_was_selected_at() {
        let mut drafts = BrowserDrafts::default();
        let tab = TabKey::next();
        let mut region = opening("#save", 3);
        region.target.locator = None;
        region.target.scroll = Some(BrowserPoint { x: 0.0, y: 1200.0 });
        let open = opened(&mut drafts, tab, region);
        let ticket = ticket(&mut drafts, tab, &open.draft);
        assert_eq!(ticket.locator, None);
        assert_eq!(ticket.scroll, Some(BrowserPoint { x: 0.0, y: 1200.0 }));
    }

    #[test]
    fn a_capture_shows_capturing_then_the_image_and_keeps_the_draft_when_it_fails() {
        let mut drafts = BrowserDrafts::default();
        let tab = TabKey::next();
        let open = opened(&mut drafts, tab, opening("#save", 3));
        let first = ticket(&mut drafts, tab, &open.draft);
        assert_eq!(
            drafts.get(tab).map(|d| &d.image),
            Some(&BrowserDraftImage::Capturing)
        );
        assert!(drafts.finish_capture(
            tab,
            &first,
            Err("The page changed during the capture".into())
        ));
        assert_eq!(
            drafts.get(tab).map(|d| d.image.clone()),
            Some(BrowserDraftImage::Unavailable {
                reason: "The page changed during the capture".into()
            })
        );
        assert_eq!(
            drafts.get(tab).map(|d| d.draft.as_str()),
            Some(open.draft.as_str())
        );
        let second = ticket(&mut drafts, tab, &open.draft);
        let image = held("northwind/ledger save");
        let id = image.asset.id().to_string();
        assert!(drafts.finish_capture(tab, &second, Ok(image)));
        assert_eq!(
            drafts.get(tab).map(|d| d.image.clone()),
            Some(BrowserDraftImage::Captured {
                asset_id: id.clone(),
                width: 4,
                height: 3
            })
        );
        assert!(drafts.held(tab, &open.draft).is_some());
        assert!(drafts.held_asset(tab, &id).is_some());
        assert!(drafts
            .held_asset(tab, "ba-asset-0000000000000000")
            .is_none());
    }

    #[test]
    fn a_late_capture_for_a_recaptured_removed_or_replaced_draft_is_dropped() {
        let mut drafts = BrowserDrafts::default();
        let tab = TabKey::next();
        let open = opened(&mut drafts, tab, opening("#save", 3));
        let stale = ticket(&mut drafts, tab, &open.draft);
        let fresh = ticket(&mut drafts, tab, &open.draft);
        assert!(
            !drafts.finish_capture(tab, &stale, Ok(held("stale"))),
            "a recapture wins"
        );
        assert!(drafts.remove_image(tab, &open.draft));
        assert!(
            !drafts.finish_capture(tab, &fresh, Ok(held("fresh"))),
            "removed while capturing"
        );
        assert_eq!(
            drafts.get(tab).map(|d| &d.image),
            Some(&BrowserDraftImage::None)
        );
        let last = ticket(&mut drafts, tab, &open.draft);
        assert!(drafts.finish_capture(tab, &last, Ok(held("last"))));
        let replaced = opened(
            &mut drafts,
            tab,
            OpenDraft {
                replace: true,
                ..opening("#cancel", 3)
            },
        );
        assert_eq!(
            replaced.image,
            BrowserDraftImage::None,
            "a new target drops the image"
        );
        assert!(drafts.held(tab, &replaced.draft).is_none());
        assert!(!drafts.finish_capture(tab, &last, Ok(held("again"))));
        assert!(!drafts.remove_image(tab, &open.draft));
    }

    #[test]
    fn a_target_replaced_mid_capture_gets_its_own_capture_and_the_old_run_retires() {
        let mut drafts = BrowserDrafts::default();
        let tab = TabKey::next();
        let open = opened(&mut drafts, tab, opening("#save", 3));
        let old = ticket(&mut drafts, tab, &open.draft);
        assert_eq!(drafts.capture_seq(tab), Some(old.seq));
        assert_eq!(
            old.locator, open.target.locator,
            "the run names its own target"
        );
        let replaced = opened(
            &mut drafts,
            tab,
            OpenDraft {
                replace: true,
                ..opening("#cancel", 3)
            },
        );
        assert_eq!(
            drafts.capture_seq(tab),
            None,
            "the old run sees it lost the tab"
        );
        let new = ticket(&mut drafts, tab, &replaced.draft);
        assert_ne!(new.seq, old.seq);
        assert_eq!(new.locator, replaced.target.locator);
        assert!(!drafts.finish_capture(tab, &old, Ok(held("old"))));
        assert!(drafts.finish_capture(tab, &new, Ok(held("new"))));
        assert!(matches!(
            drafts.get(tab).map(|d| &d.image),
            Some(BrowserDraftImage::Captured { .. })
        ));
        let discarded = ticket(&mut drafts, tab, &replaced.draft);
        assert!(drafts.discard(tab, &replaced.draft));
        assert_eq!(drafts.capture_seq(tab), None);
        let after = opened(&mut drafts, tab, opening("#total", 3));
        let next = ticket(&mut drafts, tab, &after.draft);
        assert!(!drafts.finish_capture(tab, &discarded, Ok(held("discarded"))));
        assert!(drafts.finish_capture(tab, &next, Ok(held("next"))));
    }

    #[test]
    fn no_snapshot_on_this_platform_shows_unsupported_and_starts_nothing() {
        let mut drafts = BrowserDrafts::default();
        let tab = TabKey::next();
        let open = opened(&mut drafts, tab, opening("#save", 3));
        assert_eq!(drafts.begin_capture(tab, &open.draft, false), Ok(None));
        assert_eq!(
            drafts.get(tab).map(|d| &d.image),
            Some(&BrowserDraftImage::Unsupported)
        );
        assert_eq!(
            drafts.begin_capture(tab, "draft-0", true),
            Err(DraftRefusal::NoDraft)
        );
    }

    #[test]
    fn leaving_the_document_drops_the_held_image() {
        let mut drafts = BrowserDrafts::default();
        let tab = TabKey::next();
        let open = opened(&mut drafts, tab, opening("#save", 3));
        let capture = ticket(&mut drafts, tab, &open.draft);
        let image = held("northwind/ledger gone");
        let id = image.asset.id().to_string();
        assert!(drafts.finish_capture(tab, &capture, Ok(image)));
        assert!(drafts.follow_page(tab, 1, 4));
        assert!(drafts.held_asset(tab, &id).is_none());
    }
}
