use er_protocol::BrowserAnnotationRow;
use er_protocol::{
    BrowserDraftTarget, BrowserDraftView, BrowserLocator, BrowserRect, BrowserSize, Command,
    ErErrorKind, PaintedView, Resource, ResourceKey, MAX_NOTE_BYTES,
};
use er_service::front_end::TabKey;
use er_service::BrowserAnnotationWrite;

use super::annotation_write_tests::view;
use super::diff_command_tests::{send, with_tab};
use crate::browser_nav::NavEvent;
use crate::state::DesktopState;

const PAGE: &str = "http://localhost:5173/form.html";

fn target() -> BrowserDraftTarget {
    BrowserDraftTarget {
        locator: Some(BrowserLocator {
            selector: "#email".into(),
            frame_chain: Vec::new(),
            shadow_chain: Vec::new(),
            fingerprint: "input||Email".into(),
        }),
        description: Some("input \"Email\"".into()),
        rect: BrowserRect {
            left: 12.0,
            top: 40.0,
            width: 240.0,
            height: 28.0,
        },
        dom_context: Some(r##"{"selector":"#email"}"##.into()),
        limitation: None,
        viewport: BrowserSize {
            width: 1024.4,
            height: 700.0,
        },
        scroll: None,
    }
}

fn committed(state: &DesktopState, key: TabKey, url: &str) -> (u64, u64) {
    let mut view = state.view.lock().unwrap_or_else(|e| panic!("{e}"));
    let nav = view.nav(key);
    if nav.committed_url.is_none() {
        view.apply_nav(key, nav.generation, NavEvent::Committed { url: url.into() });
    }
    let nav = view.nav(key);
    (nav.generation, nav.document)
}

fn open(state: &DesktopState, key: TabKey, painted: PaintedView) -> Command {
    let (generation, document) = committed(state, key, "http://localhost:5173/form.html?step=2");
    Command::OpenBrowserDraft {
        tab: er_service::wire_tab_key(key),
        view: painted,
        generation,
        document,
        target: Box::new(target()),
        replace: false,
    }
}

fn save(key: TabKey, painted: PaintedView, draft: &str, text: &str) -> Command {
    Command::SaveBrowserDraft {
        tab: er_service::wire_tab_key(key),
        view: painted,
        draft: draft.into(),
        text: text.into(),
    }
}

fn shown(state: &DesktopState, key: TabKey) -> Option<BrowserDraftView> {
    let tab = er_service::wire_tab_key(key);
    let fetched = crate::resources::fetch(state, ResourceKey::View { tab })
        .unwrap_or_else(|e| panic!("{e:?}"));
    match fetched.value {
        Resource::View(view) => view.browser.draft.map(|draft| *draft),
        other => panic!("not the view: {other:?}"),
    }
}

fn rows(state: &DesktopState, key: TabKey) -> Vec<BrowserAnnotationRow> {
    let tab = er_service::wire_tab_key(key);
    let fetched = crate::resources::fetch(state, ResourceKey::BrowserAnnotations { tab })
        .unwrap_or_else(|e| panic!("{e:?}"));
    match fetched.value {
        Resource::BrowserAnnotations(list) => {
            assert_eq!(list.error, None);
            list.rows
        }
        other => panic!("not the browser annotations: {other:?}"),
    }
}

fn no_v1_file(state: &DesktopState, key: TabKey) {
    let tabs = state.service.registry().tabs_view();
    let entry = tabs.tabs.iter().find(|entry| entry.key == key);
    let er_dir = entry
        .and_then(|entry| state.service.tab_content(entry.key, &entry.descriptor))
        .map(|content| content.context.er_dir.clone())
        .unwrap_or_else(|| panic!("the tab has not loaded"));
    let v1 = std::path::Path::new(&er_dir).join("ui-annotations.json");
    assert!(!v1.exists(), "a save wrote {}", v1.display());
}

fn opened(state: &DesktopState, key: TabKey) -> BrowserDraftView {
    let ack = send(
        state,
        "open_browser_draft",
        open(state, key, view(state, key)),
    );
    assert!(ack.is_ok(), "{ack:?}");
    let draft = shown(state, key).unwrap_or_else(|| panic!("no draft in view(tab)"));
    assert_eq!(
        ack.ok().and_then(|ack| ack.created),
        Some(draft.draft.clone())
    );
    draft
}

#[test]
fn a_draft_is_published_in_the_view_and_saved_once_as_a_numbered_browser_annotation() {
    with_tab(|state, (key, _)| {
        let draft = opened(state, key);
        assert_eq!(draft.page, PAGE);
        let painted = view(state, key);
        let saved = send(
            state,
            "save_browser_draft",
            save(key, painted.clone(), &draft.draft, "Label is cut off"),
        );
        let ack = saved.unwrap_or_else(|e| panic!("{e:?}"));
        let keys: Vec<_> = ack
            .changed
            .iter()
            .map(|changed| changed.key.clone())
            .collect();
        let tab = er_service::wire_tab_key(key);
        assert!(
            keys.contains(&ResourceKey::BrowserAnnotations { tab }),
            "{keys:?}"
        );
        assert!(keys.contains(&ResourceKey::View { tab }), "{keys:?}");
        assert_eq!(shown(state, key), None, "a confirmed save closes the draft");

        let stored = rows(state, key);
        assert_eq!(stored.len(), 1);
        let row = &stored[0];
        assert_eq!(ack.created.as_deref(), Some(row.id.as_str()));
        assert_eq!(row.number, 1);
        assert_eq!(row.client_id, draft.client_id);
        assert_eq!(row.page_url, PAGE);
        let locator = row.locator.as_ref().unwrap_or_else(|| panic!("no locator"));
        assert_eq!(locator.selector, "#email");
        assert_eq!(locator.fingerprint, "input||Email");
        assert_eq!(row.target.description.as_deref(), Some("input \"Email\""));
        assert!((row.captured.viewport_width - 1024.4).abs() < f64::EPSILON);
        assert_eq!(
            row.dom_context.as_deref(),
            Some(r##"{"selector":"#email"}"##)
        );
        assert_eq!(row.text, "Label is cut off");
        assert_eq!(row.author, "You");
        no_v1_file(state, key);

        let retry = BrowserAnnotationWrite::Add {
            new: Box::new(crate::resources::browser_drafts::annotation(
                &draft,
                "Label is cut off".into(),
            )),
            asset: None,
        };
        let again =
            crate::resources::browser_annotation_writes::written(state, tab, &painted, retry);
        assert_eq!(again.ok().and_then(|ack| ack.created), Some(row.id.clone()));
        assert_eq!(
            rows(state, key).len(),
            1,
            "a retry with one client id stores one row"
        );
    });
}

#[test]
fn a_save_after_the_tab_moved_to_another_view_is_refused_and_keeps_the_draft() {
    with_tab(|state, (key, _)| {
        let draft = opened(state, key);
        let painted = view(state, key);
        let staged = Command::SetDiffMode {
            tab: er_service::wire_tab_key(key),
            mode: "staged".into(),
            pr_number: None,
        };
        assert!(send(state, "set_diff_mode", staged).is_ok());

        for shown_now in [painted.clone(), view(state, key)] {
            let refused = send(
                state,
                "save_browser_draft",
                save(key, shown_now, &draft.draft, "Too tight"),
            );
            let error = refused.err().unwrap_or_else(|| panic!("the save landed"));
            assert_eq!(error.kind, ErErrorKind::Refused);
            assert!(
                error.message.contains("return to that view"),
                "{}",
                error.message
            );
        }
        assert_eq!(
            shown(state, key),
            Some(draft),
            "a refused save keeps the draft"
        );
        assert!(rows(state, key).is_empty());
    });
}

#[test]
fn a_note_over_8_kib_is_refused() {
    with_tab(|state, (key, _)| {
        let draft = opened(state, key);
        let long = "x".repeat(MAX_NOTE_BYTES + 1);
        let refused = send(
            state,
            "save_browser_draft",
            save(key, view(state, key), &draft.draft, &long),
        );
        assert_eq!(refused.err().map(|e| e.kind), Some(ErErrorKind::Refused));
        assert!(rows(state, key).is_empty());
        assert_eq!(shown(state, key), Some(draft));
    });
}

#[test]
fn discard_removes_the_draft_and_a_second_open_needs_replace() {
    with_tab(|state, (key, _)| {
        let draft = opened(state, key);
        let again = send(
            state,
            "open_browser_draft",
            open(state, key, view(state, key)),
        );
        assert_eq!(again.err().map(|e| e.kind), Some(ErErrorKind::Refused));
        let discard = Command::DiscardBrowserDraft {
            tab: er_service::wire_tab_key(key),
            draft: draft.draft.clone(),
        };
        assert!(send(state, "discard_browser_draft", discard).is_ok());
        assert_eq!(shown(state, key), None);
        let reopened = opened(state, key);
        assert_ne!(reopened.client_id, draft.client_id);
    });
}

fn capture_command(key: TabKey, draft: &str) -> Command {
    Command::CaptureBrowserDraft {
        tab: er_service::wire_tab_key(key),
        draft: draft.into(),
    }
}

fn png(width: u32, height: u32) -> Vec<u8> {
    let image = image::RgbImage::from_pixel(width, height, image::Rgb([30, 60, 90]));
    let mut bytes = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgb8(image)
        .write_to(&mut bytes, image::ImageFormat::Png)
        .unwrap_or_else(|e| panic!("{e}"));
    bytes.into_inner()
}

fn held(number: u32) -> crate::browser_drafts::HeldImage {
    use er_service::front_end::browser_annotations::{AssetId, ImageCapture, PngAsset, Rect, Size};
    let id = AssetId::derived("northwind/ledger email field");
    crate::browser_drafts::HeldImage {
        asset: PngAsset::validate(id, png(48, 32)).unwrap_or_else(|e| panic!("{e:?}")),
        number,
        target: Rect {
            left: 210.0,
            top: 47.0,
            width: 40.0,
            height: 16.0,
        },
        viewport: Size {
            width: 390.0,
            height: 844.0,
        },
        capture: ImageCapture {
            crop: Rect {
                left: 0.0,
                top: 16.0,
                width: 48.0,
                height: 32.0,
            },
            marker: Rect {
                left: 230.0,
                top: 31.0,
                width: 22.0,
                height: 18.0,
            },
            scale: 2.0,
            captured_at: "2026-12-25T10:00:00Z".into(),
        },
        scroll: (0.0, 64.0),
        device_scale: 2.0,
        zoom: 1.25,
    }
}

fn hold(
    state: &DesktopState,
    key: TabKey,
    draft: &str,
    image: Result<crate::browser_drafts::HeldImage, String>,
) {
    let mut view = state.view.lock().unwrap_or_else(|e| panic!("{e}"));
    let (ticket, _) = view
        .begin_capture(key, draft, true)
        .unwrap_or_else(|e| panic!("{e:?}"));
    let ticket = ticket.unwrap_or_else(|| panic!("no ticket"));
    assert!(view.finish_capture(key, &ticket, image).is_some());
}

#[test]
fn a_capture_here_says_the_platform_has_none_and_the_save_records_why() {
    with_tab(|state, (key, _)| {
        let draft = opened(state, key);
        assert_eq!(draft.image, er_protocol::BrowserDraftImage::None);
        let ack = send(
            state,
            "capture_browser_draft",
            capture_command(key, &draft.draft),
        )
        .unwrap_or_else(|e| panic!("{e:?}"));
        let tab = er_service::wire_tab_key(key);
        assert!(ack
            .changed
            .iter()
            .any(|changed| changed.key == ResourceKey::View { tab }));
        let shown_now = shown(state, key).unwrap_or_else(|| panic!("the draft closed"));
        assert_eq!(shown_now.image, er_protocol::BrowserDraftImage::Unsupported);
        let missing = send(
            state,
            "capture_browser_draft",
            capture_command(key, "draft-0"),
        );
        assert_eq!(missing.err().map(|e| e.kind), Some(ErErrorKind::Refused));
        let saved = send(
            state,
            "save_browser_draft",
            save(key, view(state, key), &draft.draft, "No picture here"),
        );
        assert!(saved.is_ok(), "{saved:?}");
        let stored = rows(state, key);
        assert_eq!(
            stored[0].image,
            er_protocol::BrowserAnnotationImage::Unavailable {
                reason: crate::browser_draft_capture::UNSUPPORTED.into()
            }
        );
    });
}

#[test]
fn a_held_image_is_previewed_from_the_host_and_saved_with_its_note() {
    with_tab(|state, (key, _)| {
        let draft = opened(state, key);
        hold(state, key, &draft.draft, Ok(held(1)));
        let asset_id = match shown(state, key).map(|draft| draft.image) {
            Some(er_protocol::BrowserDraftImage::Captured {
                asset_id,
                width: 48,
                height: 32,
            }) => asset_id,
            other => panic!("no preview: {other:?}"),
        };
        let tab = er_service::wire_tab_key(key);
        let preview = crate::resources::fetch(
            state,
            ResourceKey::BrowserAsset {
                tab,
                asset_id: asset_id.clone(),
            },
        )
        .unwrap_or_else(|e| panic!("{e:?}"));
        let Resource::BrowserAsset(preview) = preview.value else {
            panic!("not an asset");
        };
        assert!(preview
            .data_url
            .starts_with("data:image/png;base64,iVBORw0KGgo"));
        let saved = send(
            state,
            "save_browser_draft",
            save(
                key,
                view(state, key),
                &draft.draft,
                "Email field is clipped",
            ),
        );
        assert!(saved.is_ok(), "{saved:?}");
        let stored = rows(state, key);
        assert_eq!(
            stored[0].image,
            er_protocol::BrowserAnnotationImage::Captured {
                asset_id: asset_id.clone()
            }
        );
        let captured = &stored[0].captured;
        let exact = |got: f64, want: f64| (got - want).abs() < f64::EPSILON;
        assert!(exact(captured.scroll_y, 64.0), "{captured:?}");
        assert!(exact(captured.device_scale, 2.0), "{captured:?}");
        assert!(exact(captured.zoom, 1.25), "{captured:?}");
        assert!(exact(captured.rect.left, 210.0), "{captured:?}");
        assert!(exact(captured.rect.top, 47.0), "{captured:?}");
        assert!(exact(captured.viewport_width, 390.0), "{captured:?}");
        assert!(exact(captured.viewport_height, 844.0), "{captured:?}");
        let on_disk = crate::resources::fetch(state, ResourceKey::BrowserAsset { tab, asset_id })
            .unwrap_or_else(|e| panic!("{e:?}"));
        let Resource::BrowserAsset(on_disk) = on_disk.value else {
            panic!("not an asset");
        };
        assert_eq!(
            on_disk.data_url, preview.data_url,
            "the PNG is in browser-assets/"
        );
    });
}

#[test]
fn an_image_whose_number_is_no_longer_the_notes_is_dropped_at_save() {
    with_tab(|state, (key, _)| {
        let draft = opened(state, key);
        hold(state, key, &draft.draft, Ok(held(2)));
        let saved = send(
            state,
            "save_browser_draft",
            save(key, view(state, key), &draft.draft, "Totals row overlaps"),
        );
        assert!(saved.is_ok(), "{saved:?}");
        let stored = rows(state, key);
        assert_eq!(stored[0].number, 1);
        assert_eq!(
            stored[0].image,
            er_protocol::BrowserAnnotationImage::Unavailable {
                reason: crate::browser_draft_capture::NUMBER_CHANGED.into()
            }
        );
    });
}

#[test]
fn remove_image_keeps_the_draft_and_a_save_then_has_no_image() {
    with_tab(|state, (key, _)| {
        let draft = opened(state, key);
        hold(state, key, &draft.draft, Ok(held(1)));
        let remove = Command::RemoveBrowserDraftImage {
            tab: er_service::wire_tab_key(key),
            draft: draft.draft.clone(),
        };
        assert!(send(state, "remove_browser_draft_image", remove).is_ok());
        let kept = shown(state, key).unwrap_or_else(|| panic!("the draft closed"));
        assert_eq!(kept.image, er_protocol::BrowserDraftImage::None);
        assert_eq!(kept.draft, draft.draft);
        assert!(send(
            state,
            "save_browser_draft",
            save(key, view(state, key), &draft.draft, "No image after all"),
        )
        .is_ok());
        assert_eq!(
            rows(state, key)[0].image,
            er_protocol::BrowserAnnotationImage::None
        );
    });
}

#[test]
fn a_failed_capture_keeps_the_draft_and_its_save_records_the_reason() {
    with_tab(|state, (key, _)| {
        let draft = opened(state, key);
        hold(
            state,
            key,
            &draft.draft,
            Err(crate::browser_draft_capture::PAGE_CHANGED.into()),
        );
        let kept = shown(state, key).unwrap_or_else(|| panic!("the draft closed"));
        assert_eq!(
            kept.image,
            er_protocol::BrowserDraftImage::Unavailable {
                reason: crate::browser_draft_capture::PAGE_CHANGED.into()
            }
        );
        assert!(send(
            state,
            "save_browser_draft",
            save(key, view(state, key), &draft.draft, "Saved anyway"),
        )
        .is_ok());
        assert_eq!(
            rows(state, key)[0].image,
            er_protocol::BrowserAnnotationImage::Unavailable {
                reason: crate::browser_draft_capture::PAGE_CHANGED.into()
            }
        );
    });
}
