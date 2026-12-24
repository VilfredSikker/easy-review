use er_protocol::{
    BrowserRect, BrowserRuntimeMessage, ExitAnnotatePayload, FrameMessage, FrameReanchor,
    FrameShortcut, FrameTarget, PageMessage, RuntimeMessage, TabKey,
};

fn wrapped(message: RuntimeMessage) -> BrowserRuntimeMessage {
    BrowserRuntimeMessage {
        tab: TabKey(7),
        generation: 3,
        document: 2,
        message,
    }
}

fn frame_wire(message: FrameMessage, body: &str) -> Result<(), String> {
    let encoded = serde_json::to_string(&wrapped(RuntimeMessage::Frame(message)))
        .map_err(|error| error.to_string())?;
    let expected = format!(
        r#"{{"tab":7,"generation":3,"document":2,"message":{{"source":"frame","body":{body}}}}}"#
    );
    assert_eq!(encoded, expected);
    Ok(())
}

fn target() -> FrameTarget {
    FrameTarget {
        selector: Some("button.save".into()),
        rect: Some(BrowserRect {
            left: 1.0,
            top: 2.0,
            width: 3.0,
            height: 4.0,
        }),
        element_context: Some("button: Save".into()),
        dom_context_json: Some(r#"{"summary":"button: Save"}"#.into()),
    }
}

const TARGET: &str = r#"{"selector":"button.save","rect":{"left":1.0,"top":2.0,"width":3.0,"height":4.0},"element_context":"button: Save","dom_context_json":"{\"summary\":\"button: Save\"}"}"#;

#[test]
fn a_page_message_is_wrapped_with_its_tab_generation_and_document() -> Result<(), String> {
    let message = wrapped(RuntimeMessage::Page(PageMessage::ExitAnnotate {
        version: 1,
        doc: "3.2".into(),
        req: None,
        payload: ExitAnnotatePayload {},
    }));
    let encoded = serde_json::to_string(&message).map_err(|error| error.to_string())?;
    assert_eq!(
        encoded,
        r#"{"tab":7,"generation":3,"document":2,"message":{"source":"page","body":{"kind":"exit_annotate","v":1,"doc":"3.2","payload":{}}}}"#
    );
    Ok(())
}

#[test]
fn every_frame_variant_has_a_wire_literal() -> Result<(), String> {
    let href = || "http://localhost:5173/".to_string();
    frame_wire(
        FrameMessage::Ready { href: href() },
        r#"{"kind":"ready","href":"http://localhost:5173/"}"#,
    )?;
    frame_wire(
        FrameMessage::Location { href: href() },
        r#"{"kind":"location","href":"http://localhost:5173/"}"#,
    )?;
    frame_wire(FrameMessage::AnnotateOff, r#"{"kind":"annotate_off"}"#)?;
    frame_wire(
        FrameMessage::AnnotateModeAck { active: true },
        r#"{"kind":"annotate_mode_ack","active":true}"#,
    )?;
    for (shortcut, wire) in [
        (FrameShortcut::BrowserCycle, "browser_cycle"),
        (FrameShortcut::BrowserFullscreen, "browser_fullscreen"),
        (FrameShortcut::ExportReview, "export_review"),
        (FrameShortcut::DismissOverlay, "dismiss_overlay"),
    ] {
        frame_wire(
            FrameMessage::Shortcut { shortcut },
            &format!(r#"{{"kind":"shortcut","shortcut":"{wire}"}}"#),
        )?;
    }
    frame_wire(
        FrameMessage::Hover { target: target() },
        &format!(r#"{{"kind":"hover","target":{TARGET}}}"#),
    )?;
    frame_wire(
        FrameMessage::Click { target: target() },
        &format!(r#"{{"kind":"click","target":{TARGET}}}"#),
    )?;
    frame_wire(
        FrameMessage::ComposerCancel,
        r#"{"kind":"composer_cancel"}"#,
    )?;
    frame_wire(
        FrameMessage::ComposerSubmit {
            text: "Rename to Save draft".into(),
            bbox: [1.0, 2.0, 3.0, 4.0],
            viewport: [1280.0, 800.0],
            selector: None,
            element_context: None,
            dom_context_json: None,
        },
        r#"{"kind":"composer_submit","text":"Rename to Save draft","box":[1.0,2.0,3.0,4.0],"viewport":[1280.0,800.0],"selector":null,"element_context":null,"dom_context_json":null}"#,
    )?;
    frame_wire(
        FrameMessage::PinDelete {
            id: "ui-made-up".into(),
        },
        r#"{"kind":"pin_delete","id":"ui-made-up"}"#,
    )?;
    frame_wire(
        FrameMessage::QueryRectResult {
            id: "__pin__".into(),
            rect: None,
        },
        r#"{"kind":"query_rect_result","id":"__pin__","rect":null}"#,
    )?;
    frame_wire(
        FrameMessage::ReanchorResult {
            results: vec![FrameReanchor {
                id: "ui-1".into(),
                fresh: true,
                new_box: Some([1.0, 2.0, 3.0, 4.0]),
            }],
        },
        r#"{"kind":"reanchor_result","results":[{"id":"ui-1","fresh":true,"new_box":[1.0,2.0,3.0,4.0]}]}"#,
    )?;
    Ok(())
}
