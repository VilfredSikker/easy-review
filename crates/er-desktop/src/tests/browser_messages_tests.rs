use er_protocol::{
    BrowserRect, FrameMessage, FrameReanchor, FrameShortcut, FrameTarget, HelloPayload,
    PageMessage, RuntimeMessage, MAX_COLLECTION_ITEMS, MAX_DOM_CONTEXT_BYTES, MAX_ENVELOPE_BYTES,
    MAX_REVIEWER_TEXT_BYTES, MAX_STRING_BYTES,
};
use er_service::front_end::TabKey;
use serde_json::{json, Value};
use url::Url;

use crate::browser_messages::{
    current_document, decode_frame_message, decode_inbound, document_answer, document_token, route,
    Inbound, PageState, Routed, FRAME_DOC_FIELD,
};
use crate::browser_registry::{BrowserRegistry, Sender};

const GENERATION: u64 = 4;
const DOCUMENT: u64 = 2;

fn at(raw: &str) -> Url {
    Url::parse(raw).unwrap_or_else(|e| panic!("{raw}: {e}"))
}

fn page(committed: &str) -> PageState {
    PageState {
        generation: GENERATION,
        document: DOCUMENT,
        committed: Some(at(committed)),
    }
}

fn current(tab: TabKey) -> Sender {
    Sender::Current {
        tab,
        generation: GENERATION,
    }
}

fn token() -> String {
    document_token(GENERATION, DOCUMENT)
}

fn frame(mut payload: Value) -> Value {
    payload[FRAME_DOC_FIELD] = Value::String(token());
    payload
}

fn envelope(kind: &str, doc: &str, payload: &str) -> String {
    format!(r#"{{"v":1,"kind":"{kind}","doc":"{doc}","payload":{payload}}}"#)
}

fn route_frame(tab: TabKey, payload: &Value) -> Routed {
    route(
        current(tab),
        Some(&page("http://localhost:5173/")),
        decode_inbound(None, Some(payload)),
    )
}

fn route_page(tab: TabKey, raw: &str) -> Routed {
    route(
        current(tab),
        Some(&page("http://localhost:5173/")),
        decode_inbound(Some(raw), None),
    )
}

fn delivered(routed: Routed) -> Option<(RuntimeMessage, Option<String>)> {
    match routed {
        Routed::Deliver { message, answer } => Some((message.message, answer)),
        Routed::Drop { .. } => None,
    }
}

fn reason(routed: &Routed) -> Option<&'static str> {
    match routed {
        Routed::Drop { reason, .. } => Some(reason),
        Routed::Deliver { .. } => None,
    }
}

fn frame_body(payload: Value) -> Result<FrameMessage, &'static str> {
    match decode_frame_message(&payload)? {
        Inbound::Frame { message, .. } => Ok(message),
        Inbound::Page(_) => Err("not a frame message"),
    }
}

#[test]
fn an_accepted_message_names_its_tab_generation_and_document() {
    let tab = TabKey::next();
    let routed = route_frame(tab, &frame(json!({ "__er_annotate_off": true })));
    let Routed::Deliver { message, answer } = routed else {
        panic!("dropped: {routed:?}");
    };
    assert_eq!(message.tab, er_protocol::TabKey(tab.get()));
    assert_eq!(
        (message.generation, message.document),
        (GENERATION, DOCUMENT)
    );
    assert_eq!(
        message.message,
        RuntimeMessage::Frame(FrameMessage::AnnotateOff)
    );
    assert_eq!(answer, None);
}

#[test]
fn a_message_from_a_label_that_is_not_a_current_child_is_dropped() {
    let body = Ok(Inbound::Frame {
        doc: Some(token()),
        message: FrameMessage::AnnotateOff,
    });
    let page = page("http://localhost:5173/");
    for (sender, expected) in [
        (Sender::Unknown, "unknown_sender"),
        (Sender::ClosedTab, "closed_tab"),
        (
            Sender::OldGeneration {
                tab: TabKey::next(),
            },
            "old_generation",
        ),
    ] {
        let routed = route(sender, Some(&page), body.clone());
        assert_eq!(reason(&routed), Some(expected), "{sender:?}");
    }
    assert_eq!(
        reason(&route(Sender::Unknown, None, Err("invalid_json"))),
        Some("unknown_sender")
    );
}

#[test]
fn the_shell_and_a_closed_tab_are_not_senders() {
    let registry = BrowserRegistry::default();
    let tab = TabKey::next();
    let old = registry.entry(tab).label;
    let live = registry.bump(tab).label;
    assert_eq!(registry.sender("main"), Sender::Unknown);
    assert_eq!(registry.sender(&old), Sender::OldGeneration { tab });
    assert!(matches!(registry.sender(&live), Sender::Current { tab: t, .. } if t == tab));
    registry.remove(tab);
    assert_eq!(registry.sender(&live), Sender::ClosedTab);
}

#[test]
fn a_message_from_an_old_document_is_dropped() {
    let tab = TabKey::next();
    for doc in [
        Some(document_token(GENERATION, DOCUMENT - 1)),
        Some(document_token(GENERATION - 1, DOCUMENT)),
        Some(String::new()),
        None,
    ] {
        let mut payload = json!({ "__er_location": true, "href": "http://localhost:5173/a" });
        if let Some(doc) = &doc {
            payload[FRAME_DOC_FIELD] = Value::String(doc.clone());
        }
        assert_eq!(
            reason(&route_frame(tab, &payload)),
            Some("stale_document"),
            "{doc:?}"
        );
    }
    let old = envelope(
        "location",
        &document_token(GENERATION, DOCUMENT - 1),
        r#"{"href":"http://localhost:5173/a"}"#,
    );
    assert_eq!(reason(&route_page(tab, &old)), Some("stale_document"));
}

#[test]
fn a_hello_from_a_new_document_is_answered_with_the_current_token() {
    let tab = TabKey::next();
    let hello = envelope("hello", "", r#"{"href":"http://localhost:5173/new"}"#);
    let (message, answer) = delivered(route_page(tab, &hello)).unwrap_or_else(|| panic!("dropped"));
    assert_eq!(answer, Some(token()));
    assert_eq!(
        message,
        RuntimeMessage::Page(PageMessage::Hello {
            version: 1,
            doc: String::new(),
            req: None,
            payload: HelloPayload {
                href: "http://localhost:5173/new".into(),
            },
        })
    );
    let ready =
        json!({ "__er_ready": true, "__er_document": "0.37", "href": "http://localhost:5173/" });
    let (_, answer) = delivered(route_frame(tab, &ready)).unwrap_or_else(|| panic!("dropped"));
    assert_eq!(answer, Some(token()));
    let after = envelope(
        "location",
        &token(),
        r#"{"href":"http://localhost:5173/after"}"#,
    );
    assert!(delivered(route_page(tab, &after)).is_some());
}

#[test]
fn the_token_is_answered_in_the_shape_the_page_reads() {
    assert_eq!(
        document_answer("4.2"),
        json!({ "v": 1, "kind": "document", "doc": "4.2" })
    );
    assert_eq!(document_token(4, 2), "4.2");
}

#[test]
fn a_new_child_starts_at_document_zero_until_its_navigation_is_seen() {
    assert_eq!(current_document(5, 5, 3), 3);
    assert_eq!(current_document(5, 4, 3), 0);
}

#[test]
fn a_page_of_another_generation_is_not_this_senders_page() {
    let tab = TabKey::next();
    let other = PageState {
        generation: GENERATION + 1,
        ..page("http://localhost:5173/")
    };
    let body = decode_inbound(None, Some(&frame(json!({ "__er_annotate_off": true }))));
    assert_eq!(
        reason(&route(current(tab), Some(&other), body.clone())),
        Some("no_page")
    );
    assert_eq!(reason(&route(current(tab), None, body)), Some("no_page"));
}

#[test]
fn a_tab_field_in_the_payload_is_ignored() {
    let tab = TabKey::next();
    let payload = frame(json!({
        "__er_location": true, "href": "http://localhost:5173/a", "tab": 99, "generation": 1
    }));
    let Routed::Deliver { message, .. } = route_frame(tab, &payload) else {
        panic!("dropped");
    };
    assert_eq!(message.tab, er_protocol::TabKey(tab.get()));
    assert_eq!(message.generation, GENERATION);
    let raw = envelope(
        "ready",
        &token(),
        r#"{"href":"http://localhost:5173/","tab":99}"#,
    );
    let Routed::Deliver { message, .. } = route_page(tab, &raw) else {
        panic!("dropped");
    };
    assert_eq!(message.tab, er_protocol::TabKey(tab.get()));
}

#[test]
fn an_unknown_kind_is_dropped() {
    let tab = TabKey::next();
    let raw = envelope("steal_cookies", &token(), "{}");
    assert_eq!(reason(&route_page(tab, &raw)), Some("unknown_kind"));
    for payload in [
        json!({}),
        json!({ "__er_set_annotate_mode": true }),
        json!({ "__er_sync_pins": true, "items": [] }),
        json!({ "href": "http://localhost:5173/" }),
    ] {
        assert_eq!(
            reason(&route_frame(tab, &frame(payload.clone()))),
            Some("unknown_kind"),
            "{payload}"
        );
    }
}

#[test]
fn a_frame_payload_with_two_kinds_is_dropped() {
    let payload = frame(json!({ "__er_annotate_off": true, "__er_pin_delete": true, "id": "a" }));
    assert_eq!(
        reason(&route_frame(TabKey::next(), &payload)),
        Some("two_kinds")
    );
}

#[test]
fn a_page_can_only_ask_annotation_to_end() {
    let tab = TabKey::next();
    let off = frame(json!({
        "__er_annotate_off": true, "tab": 7, "__er_set_annotate_mode": true
    }));
    assert_eq!(
        delivered(route_frame(tab, &off)).map(|(message, _)| message),
        Some(RuntimeMessage::Frame(FrameMessage::AnnotateOff))
    );
    for refused in [json!(false), json!("true"), json!(1), Value::Null] {
        let payload = frame(json!({ "__er_annotate_off": refused }));
        assert_eq!(
            reason(&route_frame(tab, &payload)),
            Some("invalid_value"),
            "{payload}"
        );
    }
}

#[test]
fn a_page_cannot_claim_another_sites_address() {
    let tab = TabKey::next();
    let evil = page("https://evil.test/a");
    let href_of = |routed: Routed| match delivered(routed) {
        Some((
            RuntimeMessage::Frame(FrameMessage::Ready { href } | FrameMessage::Location { href }),
            _,
        )) => href,
        Some((RuntimeMessage::Page(PageMessage::Location { payload, .. }), _)) => payload.href,
        other => panic!("{other:?}"),
    };
    for key in ["__er_ready", "__er_location"] {
        for href in [
            "http://localhost:5173/",
            "http://evil.test/a",
            "https://evil.test:8443/",
            "not a url",
        ] {
            let mut forged = frame(json!({ "href": href }));
            forged[key] = Value::Bool(true);
            let routed = route(
                current(tab),
                Some(&evil),
                decode_inbound(None, Some(&forged)),
            );
            assert_eq!(href_of(routed), "https://evil.test/a", "{key} {href}");
        }
    }
    let raw = envelope("location", &token(), r#"{"href":"http://localhost:5173/"}"#);
    let routed = route(current(tab), Some(&evil), decode_inbound(Some(&raw), None));
    assert_eq!(href_of(routed), "https://evil.test/a");
    let early = json!({ "__er_ready": true, "href": "http://localhost:5173/" });
    let unloaded = PageState {
        committed: None,
        ..page("http://localhost:5173/")
    };
    let routed = route(
        current(tab),
        Some(&unloaded),
        decode_inbound(None, Some(&early)),
    );
    assert_eq!(reason(&routed), Some("no_committed_page"));
}

#[test]
fn a_page_reports_its_own_route_changes() {
    let tab = TabKey::next();
    for href in ["http://localhost:5173/a?b=c", "http://localhost:5173/#/d"] {
        let moved = frame(json!({ "__er_location": true, "href": href }));
        assert_eq!(
            delivered(route_frame(tab, &moved)).map(|(message, _)| message),
            Some(RuntimeMessage::Frame(FrameMessage::Location {
                href: href.to_string()
            }))
        );
    }
}

#[test]
fn an_oversized_envelope_is_dropped() {
    let tab = TabKey::next();
    let padding = "x".repeat(MAX_ENVELOPE_BYTES);
    let raw = envelope(
        "location",
        &token(),
        &format!(r#"{{"href":"http://localhost:5173/","pad":"{padding}"}}"#),
    );
    assert_eq!(reason(&route_page(tab, &raw)), Some("envelope_too_large"));
    let payload = frame(json!({ "__er_annotate_off": true, "pad": padding }));
    assert_eq!(
        reason(&route_frame(tab, &payload)),
        Some("envelope_too_large")
    );
}

#[test]
fn a_nan_or_out_of_range_coordinate_is_dropped() {
    let tab = TabKey::next();
    let nan = envelope(
        "region_select",
        &token(),
        r#"{"rect":{"left":NaN,"top":0,"width":1,"height":1},"limitation":null}"#,
    );
    assert_eq!(reason(&route_page(tab, &nan)), Some("invalid_json"));
    let far = frame(json!({
        "__er_query_rect_result": true, "id": "__pin__",
        "rect": { "left": 1.0e7, "top": 0, "width": 1, "height": 1 }
    }));
    assert_eq!(
        reason(&route_frame(tab, &far)),
        Some("coordinate_out_of_range")
    );
    let negative = frame(json!({
        "__er_annotate": true, "x": 1, "y": 2, "w": -3, "h": 4,
        "selector": null, "element_context": null, "dom_context": null
    }));
    assert_eq!(reason(&route_frame(tab, &negative)), Some("invalid_size"));
    let text = frame(json!({
        "__er_query_rect_result": true, "id": "__pin__",
        "rect": { "left": "0", "top": 0, "width": 1, "height": 1 }
    }));
    assert_eq!(reason(&route_frame(tab, &text)), Some("wrong_type"));
}

#[test]
fn an_overlong_string_is_dropped() {
    let tab = TabKey::next();
    let long = "a".repeat(MAX_STRING_BYTES + 1);
    let raw = envelope(
        "location",
        &token(),
        &format!(r#"{{"href":"http://localhost:5173/{long}"}}"#),
    );
    assert_eq!(reason(&route_page(tab, &raw)), Some("string_too_long"));
    let pin = frame(json!({ "__er_pin_delete": true, "id": long }));
    assert_eq!(reason(&route_frame(tab, &pin)), Some("string_too_long"));
    let mut doc = json!({ "__er_annotate_off": true });
    doc[FRAME_DOC_FIELD] = Value::String(long);
    assert_eq!(reason(&route_frame(tab, &doc)), Some("string_too_long"));
}

#[test]
fn reviewer_text_and_dom_context_have_their_own_bounds() {
    let submit = |text: String, dom: Value| {
        frame(json!({
            "__er_composer_submit": true, "box": [1, 2, 3, 4], "viewport": [800, 600],
            "selector": "button.save", "element_context": "button: Save",
            "dom_context": dom, "text": text
        }))
    };
    let tab = TabKey::next();
    let fits = submit(
        "a".repeat(MAX_REVIEWER_TEXT_BYTES),
        json!({ "summary": "button: Save" }),
    );
    assert!(delivered(route_frame(tab, &fits)).is_some());
    let long = submit("a".repeat(MAX_REVIEWER_TEXT_BYTES + 1), Value::Null);
    assert_eq!(reason(&route_frame(tab, &long)), Some("string_too_long"));
    let dom = submit(
        "ok".into(),
        json!({ "outer_html": "x".repeat(MAX_DOM_CONTEXT_BYTES) }),
    );
    assert_eq!(
        reason(&route_frame(tab, &dom)),
        Some("dom_context_too_large")
    );
    let not_object = submit("ok".into(), json!("<html>"));
    assert_eq!(reason(&route_frame(tab, &not_object)), Some("wrong_type"));
}

#[test]
fn a_collection_over_its_bound_is_dropped() {
    let tab = TabKey::next();
    let results: Vec<Value> = (0..=MAX_COLLECTION_ITEMS)
        .map(|i| json!({ "id": format!("ui-{i}"), "fresh": false }))
        .collect();
    let payload = frame(json!({ "__er_reanchor_result": true, "results": results }));
    assert_eq!(reason(&route_frame(tab, &payload)), Some("too_many_items"));
}

#[test]
fn hostile_bodies_are_dropped_without_panicking() {
    let tab = TabKey::next();
    let mut nested = json!(true);
    for _ in 0..100 {
        nested = json!({ "a": nested });
    }
    for payload in [
        json!(null),
        json!([]),
        json!("__er_annotate_off"),
        json!(42),
        frame(json!({ "__er_shortcut": "quit" })),
        frame(json!({ "__er_shortcut": true })),
        frame(json!({ "__er_annotate_mode_ack": true, "active": "yes" })),
        frame(json!({ "__er_pin_delete": true, "id": 7 })),
        frame(
            json!({ "__er_composer_submit": true, "box": [1, 2, 3], "viewport": [1, 1], "text": "x" }),
        ),
        frame(json!({ "__er_composer_submit": true, "box": [1, 2, 3, 4], "viewport": [1, 1] })),
        frame(json!({ "__er_reanchor_result": true, "results": "all" })),
        frame(
            json!({ "__er_reanchor_result": true, "results": [{ "id": "a", "fresh": true, "new_box": [0, 0, -1, 1] }] }),
        ),
        frame(json!({ "__er_hover_result": true, "rect": { "left": 0 }, "dom_context": nested })),
        json!({ "__er_annotate_off": true, "__er_doc": 3 }),
    ] {
        assert!(
            reason(&route_frame(tab, &payload)).is_some(),
            "accepted {payload}"
        );
    }
    for raw in [
        "",
        "{",
        "[]",
        "null",
        r#"{"v":1,"kind":"hello","doc":"","payload":{"href":"x"},"kind":"select"}"#,
        r#"{"v":2,"kind":"hello","doc":"","payload":{"href":"x"}}"#,
        r#"{"v":1,"kind":"hello","doc":"","payload":{"href":"x"},"tab":3}"#,
        &format!("{}1{}", "[".repeat(10_000), "]".repeat(10_000)),
    ] {
        assert!(reason(&route_page(tab, raw)).is_some(), "accepted {raw}");
    }
    let both = decode_inbound(Some("{}"), Some(&json!({})));
    assert_eq!(both, Err("two_bodies"));
    assert_eq!(decode_inbound(None, None), Err("empty"));
}

#[test]
fn every_frame_script_report_decodes() {
    let rect = BrowserRect {
        left: 10.0,
        top: 20.0,
        width: 30.0,
        height: 40.0,
    };
    let dom = json!({ "selector": "button.save", "summary": "button: Save" });
    let dom_json = Some(dom.to_string());
    let cases = [
        (
            json!({ "__er_ready": true, "__er_document": "0.5", "href": "http://localhost:5173/" }),
            FrameMessage::Ready {
                href: "http://localhost:5173/".into(),
            },
        ),
        (
            json!({ "__er_location": true, "href": "http://localhost:5173/a" }),
            FrameMessage::Location {
                href: "http://localhost:5173/a".into(),
            },
        ),
        (
            json!({ "__er_annotate_off": true }),
            FrameMessage::AnnotateOff,
        ),
        (
            json!({ "__er_annotate_mode_ack": true, "active": false }),
            FrameMessage::AnnotateModeAck { active: false },
        ),
        (
            json!({ "__er_shortcut": "browser-cycle" }),
            FrameMessage::Shortcut {
                shortcut: FrameShortcut::BrowserCycle,
            },
        ),
        (
            json!({ "__er_shortcut": "browser-fullscreen" }),
            FrameMessage::Shortcut {
                shortcut: FrameShortcut::BrowserFullscreen,
            },
        ),
        (
            json!({ "__er_shortcut": "export-review" }),
            FrameMessage::Shortcut {
                shortcut: FrameShortcut::ExportReview,
            },
        ),
        (
            json!({ "__er_shortcut": "dismiss-overlay" }),
            FrameMessage::Shortcut {
                shortcut: FrameShortcut::DismissOverlay,
            },
        ),
        (
            json!({ "__er_hover_result": true, "selector": null, "rect": null, "element_context": null, "dom_context": null }),
            FrameMessage::Hover {
                target: FrameTarget {
                    selector: None,
                    rect: None,
                    element_context: None,
                    dom_context_json: None,
                },
            },
        ),
        (
            json!({
                "__er_hover_result": true, "selector": "button.save",
                "rect": { "left": 10, "top": 20, "width": 30, "height": 40 },
                "element_context": "button: Save", "dom_context": dom
            }),
            FrameMessage::Hover {
                target: FrameTarget {
                    selector: Some("button.save".into()),
                    rect: Some(rect.clone()),
                    element_context: Some("button: Save".into()),
                    dom_context_json: dom_json.clone(),
                },
            },
        ),
        (
            json!({
                "__er_annotate": true, "x": 10, "y": 20, "w": 30, "h": 40,
                "selector": "button.save", "element_context": "button: Save", "dom_context": dom
            }),
            FrameMessage::Click {
                target: FrameTarget {
                    selector: Some("button.save".into()),
                    rect: Some(rect.clone()),
                    element_context: Some("button: Save".into()),
                    dom_context_json: dom_json.clone(),
                },
            },
        ),
        (
            json!({ "__er_composer_cancel": true }),
            FrameMessage::ComposerCancel,
        ),
        (
            json!({
                "__er_composer_submit": true, "box": [10, 20, 30, 40], "viewport": [1280, 800],
                "selector": "button.save", "element_context": "button: Save",
                "dom_context": dom, "text": "Rename this to Save draft"
            }),
            FrameMessage::ComposerSubmit {
                text: "Rename this to Save draft".into(),
                bbox: [10.0, 20.0, 30.0, 40.0],
                viewport: [1280.0, 800.0],
                selector: Some("button.save".into()),
                element_context: Some("button: Save".into()),
                dom_context_json: dom_json,
            },
        ),
        (
            json!({ "__er_pin_delete": true, "id": "ui-made-up" }),
            FrameMessage::PinDelete {
                id: "ui-made-up".into(),
            },
        ),
        (
            json!({ "__er_query_rect_result": true, "id": "__pin__", "rect": null }),
            FrameMessage::QueryRectResult {
                id: "__pin__".into(),
                rect: None,
            },
        ),
        (
            json!({
                "__er_query_rect_result": true, "id": "__pin__",
                "rect": { "left": 10, "top": 20, "width": 30, "height": 40 }
            }),
            FrameMessage::QueryRectResult {
                id: "__pin__".into(),
                rect: Some(rect),
            },
        ),
        (
            json!({ "__er_reanchor_result": true, "results": [
                { "id": "ui-1", "fresh": false },
                { "id": "ui-2", "fresh": true, "new_box": [1, 2, 3, 4] }
            ] }),
            FrameMessage::ReanchorResult {
                results: vec![
                    FrameReanchor {
                        id: "ui-1".into(),
                        fresh: false,
                        new_box: None,
                    },
                    FrameReanchor {
                        id: "ui-2".into(),
                        fresh: true,
                        new_box: Some([1.0, 2.0, 3.0, 4.0]),
                    },
                ],
            },
        ),
    ];
    for (payload, expected) in cases {
        assert_eq!(frame_body(payload.clone()), Ok(expected), "{payload}");
    }
}

#[test]
fn the_frame_script_stamps_the_token_it_was_answered_with() {
    let script = crate::frame_script::FRAME_SCRIPT;
    assert!(script.contains("payload.__er_doc=docToken"));
    assert!(script.contains("d.v===1&&d.kind==='document'&&typeof d.doc==='string'"));
}

#[test]
fn the_frame_script_keeps_a_note_within_the_reviewer_text_bound() {
    let script = crate::frame_script::FRAME_SCRIPT;
    assert!(script.contains(&format!("var MAX_NOTE_BYTES={MAX_REVIEWER_TEXT_BYTES};")));
    assert!(script.contains("ta.maxLength=MAX_NOTE_BYTES;"));
    assert!(script.contains("new TextEncoder().encode(text).length>MAX_NOTE_BYTES"));
}

#[test]
fn the_frame_script_reports_no_location_before_its_first_ready() {
    let script = crate::frame_script::FRAME_SCRIPT;
    let ready = script.find("  reportReady();\n");
    let early = script.find("  reportLocation();\n");
    assert!(ready.is_some() && early.is_none(), "{early:?}");
}
