use er_protocol::{
    BrowserLocator, BrowserMarker, HostMessage, HostMessageError, MAX_COLLECTION_ITEMS,
    MAX_LOCATOR_CHAIN, MAX_STRING_BYTES,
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
