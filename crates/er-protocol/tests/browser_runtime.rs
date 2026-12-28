use er_protocol::{
    BrowserRuntimeMessage, ExitAnnotatePayload, PageMessage, RuntimeMessage, TabKey,
};

fn wrapped(message: RuntimeMessage) -> BrowserRuntimeMessage {
    BrowserRuntimeMessage {
        tab: TabKey(7),
        generation: 3,
        document: 2,
        message,
    }
}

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
