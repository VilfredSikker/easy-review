use er_protocol::{
    decode_page_message, AnchorUpdatePayload, BrowserAnchor, BrowserAnchorState, BrowserLimitation,
    BrowserLocator, BrowserPoint, BrowserRect, BrowserSize, BrowserTarget, CaptureReadyPayload,
    ExitAnnotatePayload, HelloPayload, HoverPayload, LocationPayload, PageDecodeError, PageMessage,
    ReadyPayload, RegionSelectPayload, SelectPayload, ENVELOPE_VERSION, MAX_COLLECTION_ITEMS,
    MAX_DOM_CONTEXT_BYTES, MAX_ENVELOPE_BYTES, MAX_STRING_BYTES,
};

fn assert_wire(message: &PageMessage, json: &str) -> Result<(), String> {
    match decode_page_message(json) {
        Ok(decoded) => assert_eq!(&decoded, message),
        Err(error) => return Err(format!("decode failed: {error}")),
    }
    match serde_json::to_string(message) {
        Ok(encoded) => assert_eq!(encoded, json),
        Err(error) => return Err(format!("encode failed: {error}")),
    }
    Ok(())
}

fn envelope(kind: &str, payload: &str) -> String {
    format!(r#"{{"kind":"{kind}","v":1,"doc":"doc-1","payload":{payload}}}"#)
}

fn rect(left: f64, top: f64, width: f64, height: f64) -> String {
    format!(r#"{{"left":{left},"top":{top},"width":{width},"height":{height}}}"#)
}

fn target_json(rect: &str, dom_context: &str) -> String {
    format!(
        r#"{{"locator":{{"selector":"button.save","frame_chain":[],"shadow_chain":[],"fingerprint":"fp"}},"description":"button: Save","rect":{rect},"dom_context":{dom_context}}}"#
    )
}

fn select_json(rect: &str, dom_context: &str) -> String {
    let target = target_json(rect, dom_context);
    envelope("select", &format!(r#"{{"target":{target}}}"#))
}

fn hover_json(frame_chain: &str) -> String {
    let payload = format!(
        r#"{{"target":{{"locator":{{"selector":"button.save","frame_chain":[{frame_chain}],"shadow_chain":[],"fingerprint":"fp"}},"description":"button: Save","rect":{{"left":0,"top":0,"width":1,"height":1}},"dom_context":null}}}}"#
    );
    envelope("hover", &payload)
}

#[test]
fn every_variant_has_a_wire_literal() -> Result<(), String> {
    assert_wire(
        &PageMessage::Hello {
            version: ENVELOPE_VERSION,
            doc: "doc-1".into(),
            req: Some("r-1".into()),
            payload: HelloPayload {
                href: "https://example.test/a".into(),
            },
        },
        r#"{"kind":"hello","v":1,"doc":"doc-1","req":"r-1","payload":{"href":"https://example.test/a"}}"#,
    )?;
    assert_wire(
        &PageMessage::Ready {
            version: ENVELOPE_VERSION,
            doc: "doc-1".into(),
            req: None,
            payload: ReadyPayload {
                href: "https://example.test/ready".into(),
            },
        },
        r#"{"kind":"ready","v":1,"doc":"doc-1","payload":{"href":"https://example.test/ready"}}"#,
    )?;
    assert_wire(
        &PageMessage::Location {
            version: ENVELOPE_VERSION,
            doc: "doc-1".into(),
            req: None,
            payload: LocationPayload {
                href: "https://example.test/moved".into(),
            },
        },
        r#"{"kind":"location","v":1,"doc":"doc-1","payload":{"href":"https://example.test/moved"}}"#,
    )?;
    assert_wire(
        &PageMessage::Hover {
            version: ENVELOPE_VERSION,
            doc: "doc-1".into(),
            req: None,
            payload: HoverPayload {
                target: Some(BrowserTarget {
                    locator: BrowserLocator {
                        selector: "a.next".into(),
                        frame_chain: vec!["iframe.frames".into()],
                        shadow_chain: vec!["div.host".into()],
                        fingerprint: "fp-hover".into(),
                    },
                    description: Some("link: Next".into()),
                    rect: BrowserRect {
                        left: 1.5,
                        top: 2.5,
                        width: 30.0,
                        height: 40.0,
                    },
                    dom_context: None,
                }),
            },
        },
        r#"{"kind":"hover","v":1,"doc":"doc-1","payload":{"target":{"locator":{"selector":"a.next","frame_chain":["iframe.frames"],"shadow_chain":["div.host"],"fingerprint":"fp-hover"},"description":"link: Next","rect":{"left":1.5,"top":2.5,"width":30.0,"height":40.0},"dom_context":null}}}"#,
    )?;
    assert_wire(
        &PageMessage::Select {
            version: ENVELOPE_VERSION,
            doc: "doc-1".into(),
            req: Some("r-2".into()),
            payload: SelectPayload {
                target: BrowserTarget {
                    locator: BrowserLocator {
                        selector: "button.save".into(),
                        frame_chain: Vec::new(),
                        shadow_chain: Vec::new(),
                        fingerprint: "fp-1".into(),
                    },
                    description: Some("button: Save".into()),
                    rect: BrowserRect {
                        left: 1.5,
                        top: 2.5,
                        width: 30.0,
                        height: 40.0,
                    },
                    dom_context: Some("<button>Save</button>".into()),
                },
            },
        },
        r#"{"kind":"select","v":1,"doc":"doc-1","req":"r-2","payload":{"target":{"locator":{"selector":"button.save","frame_chain":[],"shadow_chain":[],"fingerprint":"fp-1"},"description":"button: Save","rect":{"left":1.5,"top":2.5,"width":30.0,"height":40.0},"dom_context":"<button>Save</button>"}}}"#,
    )?;
    assert_wire(
        &PageMessage::RegionSelect {
            version: ENVELOPE_VERSION,
            doc: "doc-1".into(),
            req: None,
            payload: RegionSelectPayload {
                rect: BrowserRect {
                    left: 0.0,
                    top: 0.0,
                    width: 10.0,
                    height: 10.0,
                },
                limitation: Some(BrowserLimitation::CrossOriginFrame),
                scroll: Some(BrowserPoint { x: 0.0, y: 480.5 }),
            },
        },
        r#"{"kind":"region_select","v":1,"doc":"doc-1","payload":{"rect":{"left":0.0,"top":0.0,"width":10.0,"height":10.0},"limitation":"cross_origin_frame","scroll":{"x":0.0,"y":480.5}}}"#,
    )?;
    assert_wire(
        &PageMessage::AnchorUpdate {
            version: ENVELOPE_VERSION,
            doc: "doc-1".into(),
            req: None,
            payload: AnchorUpdatePayload {
                updates: vec![
                    BrowserAnchor {
                        id: "ui-1".into(),
                        state: BrowserAnchorState::Resolved,
                        rect: Some(BrowserRect {
                            left: 4.0,
                            top: 5.0,
                            width: 6.0,
                            height: 7.0,
                        }),
                    },
                    BrowserAnchor {
                        id: "ui-2".into(),
                        state: BrowserAnchorState::Missing,
                        rect: None,
                    },
                ],
            },
        },
        r#"{"kind":"anchor_update","v":1,"doc":"doc-1","payload":{"updates":[{"id":"ui-1","state":"resolved","rect":{"left":4.0,"top":5.0,"width":6.0,"height":7.0}},{"id":"ui-2","state":"missing","rect":null}]}}"#,
    )?;
    assert_wire(
        &PageMessage::ExitAnnotate {
            version: ENVELOPE_VERSION,
            doc: "doc-1".into(),
            req: None,
            payload: ExitAnnotatePayload {},
        },
        r#"{"kind":"exit_annotate","v":1,"doc":"doc-1","payload":{}}"#,
    )?;
    assert_wire(
        &PageMessage::CaptureReady {
            version: ENVELOPE_VERSION,
            doc: "doc-1".into(),
            req: Some("cap-1".into()),
            payload: CaptureReadyPayload {
                target_rect: BrowserRect {
                    left: 1.5,
                    top: 2.5,
                    width: 30.0,
                    height: 40.0,
                },
                marker_rect: BrowserRect {
                    left: 2.5,
                    top: 3.5,
                    width: 10.0,
                    height: 10.0,
                },
                viewport: BrowserSize {
                    width: 800.0,
                    height: 600.0,
                },
                scroll: BrowserPoint { x: 0.0, y: 12.5 },
                scale: 2.0,
                zoom: 1.25,
                geometry_rev: 7,
                skip: None,
            },
        },
        r#"{"kind":"capture_ready","v":1,"doc":"doc-1","req":"cap-1","payload":{"target_rect":{"left":1.5,"top":2.5,"width":30.0,"height":40.0},"marker_rect":{"left":2.5,"top":3.5,"width":10.0,"height":10.0},"viewport":{"width":800.0,"height":600.0},"scroll":{"x":0.0,"y":12.5},"scale":2.0,"zoom":1.25,"geometry_rev":7,"skip":null}}"#,
    )?;
    Ok(())
}

#[test]
fn an_unknown_kind_is_rejected() {
    let raw = envelope("mystery", "{}");
    assert!(matches!(
        decode_page_message(&raw),
        Err(PageDecodeError::UnknownKind(kind)) if kind == "mystery"
    ));
}

#[test]
fn a_wrong_version_is_rejected() {
    let raw = r#"{"kind":"hello","v":2,"doc":"doc-1","payload":{"href":"https://example.test/"}}"#;
    assert_eq!(
        decode_page_message(raw),
        Err(PageDecodeError::UnsupportedVersion { version: 2 })
    );
}

#[test]
fn malformed_json_is_rejected() {
    assert_eq!(
        decode_page_message("not json"),
        Err(PageDecodeError::InvalidJson)
    );
}

#[test]
fn an_oversized_envelope_is_rejected() {
    let item = format!("\"{}\"", "x".repeat(MAX_STRING_BYTES));
    let frame_chain = vec![item; 100].join(",");
    let raw = hover_json(&frame_chain);
    assert!(raw.len() > MAX_ENVELOPE_BYTES);
    assert!(matches!(
        decode_page_message(&raw),
        Err(PageDecodeError::EnvelopeTooLarge { .. })
    ));
}

#[test]
fn a_string_over_the_default_bound_is_rejected() {
    let doc = "x".repeat(MAX_STRING_BYTES + 1);
    let raw = format!(
        r#"{{"kind":"hello","v":1,"doc":"{doc}","payload":{{"href":"https://example.test/"}}}}"#
    );
    assert!(matches!(
        decode_page_message(&raw),
        Err(PageDecodeError::StringTooLong { name: "doc", .. })
    ));
    let doc = "x".repeat(MAX_STRING_BYTES);
    let raw = format!(
        r#"{{"kind":"hello","v":1,"doc":"{doc}","payload":{{"href":"https://example.test/"}}}}"#
    );
    assert!(decode_page_message(&raw).is_ok());
}

#[test]
fn the_dom_context_has_its_own_bound() {
    let dom = "x".repeat(MAX_DOM_CONTEXT_BYTES);
    let raw = select_json(&rect(0.0, 0.0, 10.0, 10.0), &format!("\"{dom}\""));
    assert!(decode_page_message(&raw).is_ok());
    let dom = "x".repeat(MAX_DOM_CONTEXT_BYTES + 1);
    let raw = select_json(&rect(0.0, 0.0, 10.0, 10.0), &format!("\"{dom}\""));
    assert!(matches!(
        decode_page_message(&raw),
        Err(PageDecodeError::StringTooLong { .. })
    ));
}

#[test]
fn the_retired_composer_submit_is_rejected() {
    let payload = r#"{"text":"Ship it","box":[0,0,10,10],"viewport":[800,600]}"#;
    let raw = envelope("legacy_composer_submit", payload);
    assert!(matches!(
        decode_page_message(&raw),
        Err(PageDecodeError::RetiredKind(kind)) if kind == "legacy_composer_submit"
    ));
}

#[test]
fn a_collection_over_its_bound_is_rejected() {
    let frame_chain = vec!["\"s\""; MAX_COLLECTION_ITEMS + 1].join(",");
    let raw = hover_json(&frame_chain);
    assert!(matches!(
        decode_page_message(&raw),
        Err(PageDecodeError::TooManyItems { name: "array", .. })
    ));
}

#[test]
fn an_out_of_range_coordinate_is_rejected() {
    let raw = select_json(&rect(1_000_001.0, 0.0, 10.0, 10.0), "null");
    assert!(matches!(
        decode_page_message(&raw),
        Err(PageDecodeError::CoordinateOutOfRange { name: "left", .. })
    ));
}

#[test]
fn a_non_finite_coordinate_is_rejected() {
    let raw = select_json(r#"{"left":1e999,"top":0,"width":10,"height":10}"#, "null");
    assert!(matches!(
        decode_page_message(&raw),
        Err(PageDecodeError::CoordinateNotFinite { name: "left" })
    ));
}

#[test]
fn a_nan_literal_is_not_json() {
    let raw = select_json(r#"{"left":NaN,"top":0,"width":10,"height":10}"#, "null");
    assert!(matches!(
        decode_page_message(&raw),
        Err(PageDecodeError::InvalidJson)
    ));
}

#[test]
fn a_negative_size_is_rejected() {
    let raw = select_json(&rect(0.0, 0.0, -1.0, 10.0), "null");
    assert!(matches!(
        decode_page_message(&raw),
        Err(PageDecodeError::InvalidSize { name: "width", .. })
    ));
}

#[test]
fn a_tab_field_in_the_payload_is_ignored() {
    let raw = r#"{"kind":"ready","v":1,"doc":"doc-1","payload":{"href":"https://example.test/ready","tab":99}}"#;
    let expected = PageMessage::Ready {
        version: ENVELOPE_VERSION,
        doc: "doc-1".into(),
        req: None,
        payload: ReadyPayload {
            href: "https://example.test/ready".into(),
        },
    };
    assert_eq!(decode_page_message(raw), Ok(expected));
}

fn capture_ready(payload: &str) -> String {
    format!(r#"{{"kind":"capture_ready","v":1,"doc":"doc-1","req":"cap-1","payload":{payload}}}"#)
}

fn capture_payload(scale: &str, geometry_rev: &str, skip: &str) -> String {
    format!(
        r#"{{"target_rect":{},"marker_rect":{},"viewport":{{"width":800,"height":600}},"scroll":{{"x":0,"y":0}},"scale":{scale},"zoom":1,"geometry_rev":{geometry_rev},"skip":{skip}}}"#,
        rect(1.0, 2.0, 30.0, 40.0),
        rect(2.0, 3.0, 10.0, 10.0)
    )
}

#[test]
fn capture_ready_is_bounded() {
    let good = capture_ready(&capture_payload("2", "7", "null"));
    assert!(decode_page_message(&good).is_ok(), "{good}");
    let skipped = capture_ready(&capture_payload("2", "7", r#""offscreen""#));
    assert!(matches!(
        decode_page_message(&skipped),
        Ok(PageMessage::CaptureReady { payload, .. }) if payload.skip.as_deref() == Some("offscreen")
    ));
    let long_skip = format!(r#""{}""#, "x".repeat(MAX_STRING_BYTES + 1));
    let long_req = format!(
        r#"{{"kind":"capture_ready","v":1,"doc":"doc-1","req":"{}","payload":{}}}"#,
        "x".repeat(MAX_STRING_BYTES + 1),
        capture_payload("2", "7", "null")
    );
    for (raw, reason) in [
        (
            capture_ready(&capture_payload("-1", "7", "null")),
            "negative scale",
        ),
        (
            capture_ready(&capture_payload("1e9", "7", "null")),
            "huge scale",
        ),
        (
            capture_ready(&capture_payload("2", "-1", "null")),
            "negative rev",
        ),
        (
            capture_ready(&capture_payload("2", "1.5", "null")),
            "fractional rev",
        ),
        (
            capture_ready(&capture_payload("2", "7", &long_skip)),
            "long skip",
        ),
        (
            capture_ready(&capture_payload("2", "7", "3")),
            "skip not text",
        ),
        (long_req, "long req"),
        (
            capture_ready(&capture_payload("2", "7", "null").replace(r#""zoom":1,"#, "")),
            "no zoom",
        ),
        (
            capture_ready(
                &capture_payload("2", "7", "null").replace(r#""width":800"#, r#""width":-800"#),
            ),
            "negative viewport",
        ),
    ] {
        assert!(decode_page_message(&raw).is_err(), "{reason}: {raw}");
    }
}
