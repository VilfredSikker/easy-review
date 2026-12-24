use er_protocol::{
    HelloPayload, LocationPayload, PageMessage, RuntimeMessage, MAX_COLLECTION_ITEMS,
    MAX_DOM_CONTEXT_BYTES, MAX_ENVELOPE_BYTES, MAX_REVIEWER_TEXT_BYTES, MAX_STRING_BYTES,
};
use er_service::front_end::TabKey;
use serde_json::json;
use url::Url;

use crate::browser_messages::{
    annotate_message, current_document, decode_page_world, decode_runtime_post, document_answer,
    document_token, route, PageState, Routed,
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

fn envelope(kind: &str, doc: &str, payload: &str) -> String {
    format!(r#"{{"v":1,"kind":"{kind}","doc":"{doc}","payload":{payload}}}"#)
}

fn route_page(tab: TabKey, raw: &str) -> Routed {
    route(
        current(tab),
        Some(&page("http://localhost:5173/")),
        decode_runtime_post(Some(raw), true),
    )
}

fn exit(doc: &str) -> String {
    envelope("exit_annotate", doc, "{}")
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

#[test]
fn an_accepted_message_names_its_tab_generation_and_document() {
    let tab = TabKey::next();
    let routed = route_page(tab, &exit(&token()));
    let Routed::Deliver { message, answer } = routed else {
        panic!("dropped: {routed:?}");
    };
    assert_eq!(message.tab, er_protocol::TabKey(tab.get()));
    assert_eq!(
        (message.generation, message.document),
        (GENERATION, DOCUMENT)
    );
    assert!(matches!(
        message.message,
        RuntimeMessage::Page(PageMessage::ExitAnnotate { .. })
    ));
    assert_eq!(answer, None);
}

#[test]
fn a_message_from_a_label_that_is_not_a_current_child_is_dropped() {
    let body = decode_runtime_post(Some(&exit(&token())), true);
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
fn a_message_from_a_subframe_is_dropped() {
    let tab = TabKey::next();
    let routed = route(
        current(tab),
        Some(&page("http://localhost:5173/")),
        decode_runtime_post(Some(&exit(&token())), false),
    );
    assert_eq!(reason(&routed), Some("subframe"));
    let hello = envelope(
        "hello",
        "",
        r#"{"href":"http://localhost:5173/frame-a.html"}"#,
    );
    assert_eq!(decode_runtime_post(Some(&hello), false), Err("subframe"));
    assert_eq!(decode_runtime_post(None, true), Err("wrong_type"));
}

#[test]
fn a_page_world_message_is_dropped_where_the_runtime_is_isolated() {
    let raw = exit(&token());
    assert_eq!(decode_page_world(Some(&raw), true), Err("page_world"));
    assert_eq!(decode_page_world(None, true), Err("page_world"));
    assert!(decode_page_world(Some(&raw), false).is_ok());
    assert_eq!(decode_page_world(None, false), Err("empty"));
}

#[test]
fn a_message_from_an_old_document_is_dropped() {
    let tab = TabKey::next();
    for doc in [
        document_token(GENERATION, DOCUMENT - 1),
        document_token(GENERATION - 1, DOCUMENT),
        String::new(),
    ] {
        let old = envelope("location", &doc, r#"{"href":"http://localhost:5173/a"}"#);
        assert_eq!(
            reason(&route_page(tab, &old)),
            Some("stale_document"),
            "{doc:?}"
        );
    }
    let ready = envelope("ready", "", r#"{"href":"http://localhost:5173/"}"#);
    assert_eq!(reason(&route_page(tab, &ready)), Some("stale_document"));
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
    let again = envelope("hello", "0.37", r#"{"href":"http://localhost:5173/"}"#);
    let (_, answer) = delivered(route_page(tab, &again)).unwrap_or_else(|| panic!("dropped"));
    assert_eq!(answer, Some(token()));
    let after = envelope(
        "location",
        &token(),
        r#"{"href":"http://localhost:5173/after"}"#,
    );
    assert!(delivered(route_page(tab, &after)).is_some());
}

#[test]
fn the_token_and_annotate_mode_are_sent_in_the_shape_the_runtime_reads() {
    assert_eq!(
        document_answer("4.2"),
        json!({ "v": 1, "kind": "document", "doc": "4.2" })
    );
    assert_eq!(document_token(4, 2), "4.2");
    assert_eq!(
        annotate_message(true),
        json!({ "v": 1, "kind": "annotate", "payload": { "active": true } })
    );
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
    let body = decode_runtime_post(Some(&exit(&token())), true);
    assert_eq!(
        reason(&route(current(tab), Some(&other), body.clone())),
        Some("no_page")
    );
    assert_eq!(reason(&route(current(tab), None, body)), Some("no_page"));
}

#[test]
fn a_tab_field_in_the_payload_is_ignored() {
    let tab = TabKey::next();
    let raw = envelope(
        "ready",
        &token(),
        r#"{"href":"http://localhost:5173/","tab":99,"generation":1}"#,
    );
    let Routed::Deliver { message, .. } = route_page(tab, &raw) else {
        panic!("dropped");
    };
    assert_eq!(message.tab, er_protocol::TabKey(tab.get()));
    assert_eq!(message.generation, GENERATION);
}

#[test]
fn an_unknown_kind_is_dropped() {
    let tab = TabKey::next();
    for kind in ["steal_cookies", "composer_submit", "pin_delete", "shortcut"] {
        let raw = envelope(kind, &token(), "{}");
        assert_eq!(
            reason(&route_page(tab, &raw)),
            Some("unknown_kind"),
            "{kind}"
        );
    }
}

#[test]
fn a_frame_script_payload_is_not_a_message() {
    for raw in [
        r#"{"__er_composer_submit":true,"text":"forged"}"#,
        r#"{"__er_annotate_off":true,"__er_doc":"4.2"}"#,
    ] {
        assert_eq!(
            decode_runtime_post(Some(raw), true),
            Err("unexpected_field")
        );
        assert_eq!(decode_page_world(Some(raw), false), Err("unexpected_field"));
    }
}

#[test]
fn a_page_cannot_claim_another_sites_address() {
    let tab = TabKey::next();
    let evil = page("https://evil.test/a");
    let href = |routed: Routed| match delivered(routed) {
        Some((RuntimeMessage::Page(PageMessage::Location { payload, .. }), _)) => payload.href,
        Some((RuntimeMessage::Page(PageMessage::Ready { payload, .. }), _)) => payload.href,
        Some((RuntimeMessage::Page(PageMessage::Hello { payload, .. }), _)) => payload.href,
        other => panic!("{other:?}"),
    };
    for kind in ["ready", "location", "hello"] {
        let doc = if kind == "hello" {
            String::new()
        } else {
            token()
        };
        for claimed in [
            "http://localhost:5173/",
            "http://evil.test/a",
            "https://evil.test:8443/",
            "not a url",
        ] {
            let raw = envelope(kind, &doc, &format!(r#"{{"href":"{claimed}"}}"#));
            let routed = route(
                current(tab),
                Some(&evil),
                decode_runtime_post(Some(&raw), true),
            );
            assert_eq!(href(routed), "https://evil.test/a", "{kind} {claimed}");
        }
    }
    let unloaded = PageState {
        committed: None,
        ..page("http://localhost:5173/")
    };
    let early = envelope("ready", &token(), r#"{"href":"http://localhost:5173/"}"#);
    let routed = route(
        current(tab),
        Some(&unloaded),
        decode_runtime_post(Some(&early), true),
    );
    assert_eq!(reason(&routed), Some("no_committed_page"));
}

#[test]
fn a_page_reports_its_own_route_changes() {
    let tab = TabKey::next();
    for href in ["http://localhost:5173/a?b=c", "http://localhost:5173/#/d"] {
        let moved = envelope("location", &token(), &format!(r#"{{"href":"{href}"}}"#));
        assert_eq!(
            delivered(route_page(tab, &moved)).map(|(message, _)| message),
            Some(RuntimeMessage::Page(PageMessage::Location {
                version: 1,
                doc: token(),
                req: None,
                payload: LocationPayload {
                    href: href.to_string()
                },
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
}

#[test]
fn a_nan_or_out_of_range_coordinate_is_dropped() {
    let tab = TabKey::next();
    let region = |rect: &str| {
        envelope(
            "region_select",
            &token(),
            &format!(r#"{{"rect":{rect},"limitation":null}}"#),
        )
    };
    for (rect, expected) in [
        (
            r#"{"left":NaN,"top":0,"width":1,"height":1}"#,
            "invalid_json",
        ),
        (
            r#"{"left":1e7,"top":0,"width":1,"height":1}"#,
            "coordinate_out_of_range",
        ),
        (
            r#"{"left":1,"top":2,"width":-3,"height":4}"#,
            "invalid_size",
        ),
        (r#"{"left":"0","top":0,"width":1,"height":1}"#, "wrong_type"),
    ] {
        assert_eq!(
            reason(&route_page(tab, &region(rect))),
            Some(expected),
            "{rect}"
        );
    }
    assert!(delivered(route_page(
        tab,
        &region(r#"{"left":-5,"top":0,"width":1,"height":1}"#)
    ))
    .is_some());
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
    assert_eq!(
        reason(&route_page(tab, &exit(&long))),
        Some("string_too_long")
    );
}

fn select(dom_context: &str) -> String {
    envelope(
        "select",
        &token(),
        &format!(
            r#"{{"target":{{"locator":{{"selector":"button.save","frame_chain":["iframe:nth-of-type(1)"],"shadow_chain":[],"fingerprint":"button||Save A"}},"description":"button: Save A","rect":{{"left":1,"top":2,"width":3,"height":4}},"dom_context":{dom_context}}}}}"#
        ),
    )
}

#[test]
fn reviewer_text_and_dom_context_have_their_own_bounds() {
    let tab = TabKey::next();
    let fits = serde_json::to_string(&"x".repeat(MAX_DOM_CONTEXT_BYTES)).unwrap_or_default();
    assert!(delivered(route_page(tab, &select(&fits))).is_some());
    let over = serde_json::to_string(&"x".repeat(MAX_DOM_CONTEXT_BYTES + 1)).unwrap_or_default();
    assert_eq!(
        reason(&route_page(tab, &select(&over))),
        Some("string_too_long")
    );
    assert_eq!(reason(&route_page(tab, &select("{}"))), Some("wrong_type"));
    let submit = |text: String| {
        envelope(
            "legacy_composer_submit",
            &token(),
            &format!(
                r#"{{"text":"{text}","box":[1,2,3,4],"viewport":[800,600],"selector":null,"element_context":null,"dom_context":null}}"#
            ),
        )
    };
    assert!(delivered(route_page(
        tab,
        &submit("a".repeat(MAX_REVIEWER_TEXT_BYTES))
    ))
    .is_some());
    assert_eq!(
        reason(&route_page(
            tab,
            &submit("a".repeat(MAX_REVIEWER_TEXT_BYTES + 1))
        )),
        Some("string_too_long")
    );
}

#[test]
fn a_collection_over_its_bound_is_dropped() {
    let tab = TabKey::next();
    let chain = vec!["\"iframe\""; MAX_COLLECTION_ITEMS + 1].join(",");
    let raw = envelope(
        "select",
        &token(),
        &format!(
            r#"{{"target":{{"locator":{{"selector":"b","frame_chain":[{chain}],"shadow_chain":[],"fingerprint":"b"}},"description":null,"rect":{{"left":1,"top":2,"width":3,"height":4}},"dom_context":null}}}}"#
        ),
    );
    assert_eq!(reason(&route_page(tab, &raw)), Some("too_many_items"));
}

#[test]
fn hostile_bodies_are_dropped_without_panicking() {
    let tab = TabKey::next();
    for raw in [
        "",
        "{",
        "[]",
        "null",
        "\"exit_annotate\"",
        r#"{"v":1,"kind":"hello","doc":"","payload":{"href":"x"},"kind":"select"}"#,
        r#"{"v":2,"kind":"hello","doc":"","payload":{"href":"x"}}"#,
        r#"{"v":1,"kind":"hello","doc":"","payload":{"href":"x"},"tab":3}"#,
        r#"{"v":1,"kind":"region_select","doc":"4.2","payload":{"rect":{"left":0},"limitation":null}}"#,
        r#"{"v":1,"kind":"region_select","doc":"4.2","payload":{"rect":{"left":0,"top":0,"width":1,"height":1},"limitation":"mystery"}}"#,
        &format!("{}1{}", "[".repeat(10_000), "]".repeat(10_000)),
    ] {
        assert!(reason(&route_page(tab, raw)).is_some(), "accepted {raw}");
    }
}

#[test]
fn the_runtimes_own_messages_decode() {
    let tab = TabKey::next();
    for raw in [
        r#"{"v":1,"kind":"hello","doc":"","payload":{"href":"http://localhost:5173/frames.html"}}"#,
        r#"{"v":1,"kind":"ready","doc":"4.2","payload":{"href":"http://localhost:5173/frames.html"}}"#,
        r#"{"v":1,"kind":"hover","doc":"4.2","payload":{"target":{"locator":{"selector":"button.save","frame_chain":["iframe:nth-of-type(1)"],"shadow_chain":[],"fingerprint":"button||Save A"},"description":"button: Save A","rect":{"left":18,"top":236.75,"width":58.25,"height":21},"dom_context":null}}}"#,
        r#"{"v":1,"kind":"select","doc":"4.2","payload":{"target":{"locator":{"selector":"button.save","frame_chain":["iframe:nth-of-type(1)"],"shadow_chain":[],"fingerprint":"button||Save A"},"description":"button: Save A","rect":{"left":18,"top":236.75,"width":58.25,"height":21},"dom_context":"{\"selector\":\"button.save\",\"summary\":\"button: Save A\",\"node\":{\"tag\":\"button\",\"id\":null,\"classes\":[\"save\"],\"role\":null,\"aria_label\":null,\"text\":\"Save A\",\"attrs\":{\"class\":\"save\"}},\"rect\":{\"left\":18,\"top\":236.75,\"width\":58.25,\"height\":21},\"parent_chain\":[{\"tag\":\"body\",\"id\":null,\"classes\":[],\"role\":null,\"aria_label\":null,\"text\":\"Port 5173 · http://localhost:5173 Document ID: made-up-document Save A\",\"attrs\":{}},{\"tag\":\"html\",\"id\":null,\"classes\":[],\"role\":null,\"aria_label\":null,\"text\":\"Port 5173 · http://localhost:5173 Document ID: made-up-document Save A\",\"attrs\":{}}],\"nearby_text\":\"Port 5173 · http://localhost:5173 Document ID: made-up-document Save A\",\"outer_html\":\"<button class=\\\"save\\\">Save A</button>\"}"}}}"#,
        r#"{"v":1,"kind":"hover","doc":"4.2","payload":{"target":null}}"#,
        r#"{"v":1,"kind":"region_select","doc":"4.2","payload":{"rect":{"left":600,"top":500,"width":100,"height":60},"limitation":null}}"#,
        r#"{"v":1,"kind":"exit_annotate","doc":"4.2","payload":{}}"#,
    ] {
        let raw = raw.replace("\"4.2\"", &format!("\"{}\"", token()));
        assert!(delivered(route_page(tab, &raw)).is_some(), "dropped {raw}");
    }
}
