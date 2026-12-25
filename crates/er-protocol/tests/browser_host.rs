use er_protocol::{
    BrowserLocator, BrowserMarker, BrowserPoint, BrowserRect, HostMessage, HostMessageError,
    MAX_COLLECTION_ITEMS, MAX_COORDINATE, MAX_LOCATOR_CHAIN, MAX_STRING_BYTES,
};

fn locator(selector: &str) -> BrowserLocator {
    BrowserLocator {
        selector: selector.into(),
        frame_chain: vec!["iframe:nth-of-type(1)".into()],
        shadow_chain: Vec::new(),
        fingerprint: "button||Save A".into(),
    }
}

fn marker(id: &str, number: u32) -> BrowserMarker {
    BrowserMarker {
        id: id.into(),
        number,
        locator: locator("button.save"),
    }
}

#[test]
fn host_messages_have_the_envelope_shape() -> Result<(), serde_json::Error> {
    assert_eq!(
        serde_json::to_string(&HostMessage::markers("4.2", vec![marker("ann-1", 2)]))?,
        r#"{"kind":"markers","v":1,"doc":"4.2","payload":{"items":[{"id":"ann-1","number":2,"locator":{"selector":"button.save","frame_chain":["iframe:nth-of-type(1)"],"shadow_chain":[],"fingerprint":"button||Save A"}}]}}"#
    );
    assert_eq!(
        serde_json::to_string(&HostMessage::reanchor())?,
        r#"{"kind":"reanchor","v":1,"payload":{}}"#
    );
    assert_eq!(
        serde_json::to_string(&HostMessage::selection_cleared())?,
        r#"{"kind":"selection_cleared","v":1,"payload":{}}"#
    );
    let back: HostMessage = serde_json::from_str(r#"{"v":1,"kind":"reanchor","payload":{}}"#)?;
    assert_eq!(back, HostMessage::reanchor());
    Ok(())
}

#[test]
fn a_legacy_payload_is_not_a_host_message() {
    for raw in [
        r#"{"__er_sync_pins":true,"items":[]}"#,
        r#"{"v":1,"kind":"show_composer","payload":{}}"#,
        r#"{"v":1,"kind":"markers","payload":{"items":[{"id":"a","locator":{"selector":"a"}}]}}"#,
    ] {
        assert!(serde_json::from_str::<HostMessage>(raw).is_err(), "{raw}");
    }
}

#[test]
fn an_extra_field_does_not_survive_into_the_message_sent() -> Result<(), serde_json::Error> {
    let raw = r#"{"v":1,"kind":"markers","doc":"4.2","payload":{"items":[{"id":"a","number":1,"text":"Ship it","locator":{"selector":"a","frame_chain":[],"shadow_chain":[],"fingerprint":"","text":"Ship it"}}],"text":"Ship it"},"text":"Ship it"}"#;
    let sent = serde_json::to_string(&serde_json::from_str::<HostMessage>(raw)?)?;
    assert!(!sent.contains("Ship it"), "{sent}");
    Ok(())
}

#[test]
fn markers_are_bounded() {
    assert_eq!(
        HostMessage::markers("4.2", vec![marker("a", 1)]).validate(),
        Ok(())
    );
    let many = (0..=MAX_COLLECTION_ITEMS)
        .map(|i| marker(&format!("a{i}"), 1))
        .collect();
    assert_eq!(
        HostMessage::markers("4.2", many).validate(),
        Err(HostMessageError::TooManyItems)
    );
    assert_eq!(
        HostMessage::markers("4.2", vec![marker("a", 0)]).validate(),
        Err(HostMessageError::ZeroNumber)
    );
    assert_eq!(
        HostMessage::markers("4.2", vec![marker("a", 1), marker("a", 2)]).validate(),
        Err(HostMessageError::DuplicateId)
    );
    let mut long = marker("a", 1);
    long.locator.selector = "a".repeat(MAX_STRING_BYTES + 1);
    assert_eq!(
        HostMessage::markers("4.2", vec![long]).validate(),
        Err(HostMessageError::StringTooLong)
    );
    let mut deep = marker("a", 1);
    deep.locator.shadow_chain = vec!["x-host".into(); MAX_LOCATOR_CHAIN + 1];
    assert_eq!(
        HostMessage::markers("4.2", vec![deep]).validate(),
        Err(HostMessageError::ChainTooLong)
    );
    let wrong: Result<HostMessage, _> =
        serde_json::from_str(r#"{"v":2,"kind":"reanchor","payload":{}}"#);
    assert_eq!(
        wrong.map(|message| message.validate()).ok(),
        Some(Err(HostMessageError::UnsupportedVersion))
    );
}

#[test]
fn a_scroll_names_its_document_and_only_a_note_id() -> Result<(), serde_json::Error> {
    let scroll = HostMessage::scroll_to_marker("4.2", "ui-7");
    assert_eq!(
        serde_json::to_string(&scroll)?,
        r#"{"kind":"scroll_to_marker","v":1,"doc":"4.2","payload":{"id":"ui-7"}}"#
    );
    assert_eq!(scroll.document(), Some("4.2"));
    assert!(!scroll.names_page_content());
    assert_eq!(scroll.validate(), Ok(()));
    let long = HostMessage::scroll_to_marker("4.2", "x".repeat(MAX_STRING_BYTES + 1));
    assert_eq!(long.validate(), Err(HostMessageError::StringTooLong));
    let raw =
        r#"{"v":1,"kind":"scroll_to_marker","doc":"4.2","payload":{"id":"ui-7","text":"Ship it"}}"#;
    let sent = serde_json::to_string(&serde_json::from_str::<HostMessage>(raw)?)?;
    assert!(!sent.contains("Ship it"), "{sent}");
    Ok(())
}

fn spot() -> BrowserRect {
    BrowserRect {
        left: 12.0,
        top: 40.0,
        width: 80.0,
        height: 24.0,
    }
}

fn prepare(doc: &str, req: &str, number: u32) -> HostMessage {
    HostMessage::prepare_capture(doc, req, number, Some(locator("button.save")), spot(), None)
}

#[test]
fn a_capture_names_its_document_a_request_the_drafts_number_and_its_target(
) -> Result<(), serde_json::Error> {
    let region = HostMessage::prepare_capture(
        "4.2",
        "cap-1",
        3,
        None,
        spot(),
        Some(BrowserPoint { x: 0.0, y: 900.0 }),
    );
    assert_eq!(
        serde_json::to_string(&region)?,
        r#"{"kind":"prepare_capture","v":1,"doc":"4.2","payload":{"req":"cap-1","number":3,"locator":null,"rect":{"left":12.0,"top":40.0,"width":80.0,"height":24.0},"scroll":{"x":0.0,"y":900.0}}}"#
    );
    let element = prepare("4.2", "cap-1", 3);
    assert!(serde_json::to_string(&element)?.contains(r#""selector":"button.save""#));
    assert_eq!(element.document(), Some("4.2"));
    assert!(element.drives_capture());
    assert!(!element.names_page_content());
    assert_eq!(element.validate(), Ok(()));
    let clear = HostMessage::clear_capture("cap-1");
    assert_eq!(
        serde_json::to_string(&clear)?,
        r#"{"kind":"clear_capture","v":1,"payload":{"req":"cap-1"}}"#
    );
    assert_eq!(clear.document(), None);
    assert!(clear.drives_capture());
    assert_eq!(clear.validate(), Ok(()));
    assert!(!HostMessage::reanchor().drives_capture());
    let raw = r#"{"v":1,"kind":"prepare_capture","doc":"4.2","payload":{"req":"cap-1","number":3,"rect":{"left":0,"top":0,"width":1,"height":1},"text":"Ship it"}}"#;
    let sent = serde_json::to_string(&serde_json::from_str::<HostMessage>(raw)?)?;
    assert!(!sent.contains("Ship it"), "{sent}");
    Ok(())
}

#[test]
fn a_capture_is_bounded() {
    let long = "x".repeat(MAX_STRING_BYTES + 1);
    assert_eq!(
        prepare("4.2", "cap-1", 0).validate(),
        Err(HostMessageError::ZeroNumber)
    );
    assert_eq!(
        prepare(&long, "cap-1", 1).validate(),
        Err(HostMessageError::StringTooLong)
    );
    assert_eq!(
        prepare("4.2", &long, 1).validate(),
        Err(HostMessageError::StringTooLong)
    );
    assert_eq!(
        HostMessage::clear_capture(long.clone()).validate(),
        Err(HostMessageError::StringTooLong)
    );
    let mut wide = locator(&long);
    assert_eq!(
        HostMessage::prepare_capture("4.2", "cap-1", 1, Some(wide.clone()), spot(), None)
            .validate(),
        Err(HostMessageError::StringTooLong)
    );
    wide.selector = "button".into();
    wide.shadow_chain = vec!["x-panel".into(); MAX_LOCATOR_CHAIN + 1];
    assert_eq!(
        HostMessage::prepare_capture("4.2", "cap-1", 1, Some(wide), spot(), None).validate(),
        Err(HostMessageError::ChainTooLong)
    );
    for bad in [
        BrowserRect {
            left: f64::NAN,
            ..spot()
        },
        BrowserRect {
            top: MAX_COORDINATE * 2.0,
            ..spot()
        },
        BrowserRect {
            width: -1.0,
            ..spot()
        },
    ] {
        assert_eq!(
            HostMessage::prepare_capture("4.2", "cap-1", 1, None, bad, None).validate(),
            Err(HostMessageError::BadCoordinate)
        );
    }
    let far = BrowserPoint {
        x: 0.0,
        y: MAX_COORDINATE * 2.0,
    };
    assert_eq!(
        HostMessage::prepare_capture("4.2", "cap-1", 1, None, spot(), Some(far)).validate(),
        Err(HostMessageError::BadCoordinate)
    );
    let full = "x".repeat(MAX_STRING_BYTES);
    assert_eq!(prepare(&full, &full, u32::MAX).validate(), Ok(()));
    assert_eq!(HostMessage::clear_capture(full).validate(), Ok(()));
    for raw in [
        r#"{"v":2,"kind":"clear_capture","payload":{"req":"cap-1"}}"#,
        r#"{"v":1,"kind":"prepare_capture","doc":"4.2","payload":{"req":"cap-1","number":-1,"rect":{"left":0,"top":0,"width":1,"height":1}}}"#,
        r#"{"v":1,"kind":"prepare_capture","payload":{"req":"cap-1","number":1,"rect":{"left":0,"top":0,"width":1,"height":1}}}"#,
        r#"{"v":1,"kind":"prepare_capture","doc":"4.2","payload":{"req":"cap-1","number":1}}"#,
    ] {
        let parsed = serde_json::from_str::<HostMessage>(raw);
        assert!(
            parsed.map_or(true, |message| message.validate().is_err()),
            "{raw}"
        );
    }
}
