use serde_json::Value;

pub const PAGE_RUNTIME: &str = include_str!("page_runtime.js");

pub const WEBKIT_TRANSPORT: &str = "((handler) => (message) => { handler.postMessage(message); return true; })(window.webkit.messageHandlers.erAnnotation)";

pub const TAURI_TRANSPORT: &str = "(message) => { const internals = window.__TAURI_INTERNALS__; if (!internals || typeof internals.invoke !== \"function\") return false; internals.invoke(\"browser_host_message\", { message }).catch(() => {}); return true; }";

pub fn runtime_source(transport: &str) -> String {
    format!("({})({transport});", PAGE_RUNTIME.trim_end())
}

pub fn runtime_call(message: &Value) -> String {
    format!("window.__erRuntime&&window.__erRuntime.receive({message});")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_runtime_carries_no_comments() {
        assert!(!PAGE_RUNTIME.contains("/*"));
        for line in PAGE_RUNTIME.lines() {
            assert!(!line.trim_start().starts_with("//"), "{line}");
        }
    }

    #[test]
    fn the_runtime_never_builds_a_text_field() {
        for field in [
            "createElement(\"input\")",
            "createElement(\"textarea\")",
            "contentEditable =",
            "setAttribute(\"contenteditable\"",
        ] {
            assert!(!PAGE_RUNTIME.contains(field), "{field}");
        }
    }

    #[test]
    fn the_runtime_names_no_channel_of_its_own() {
        for channel in [
            "__TAURI",
            "browser_host_message",
            "messageHandlers",
            "postMessage",
        ] {
            assert!(!PAGE_RUNTIME.contains(channel), "{channel}");
        }
        assert!(WEBKIT_TRANSPORT.contains("messageHandlers.erAnnotation"));
        assert!(TAURI_TRANSPORT.contains("\"browser_host_message\", { message }"));
    }

    #[test]
    fn the_source_calls_the_runtime_with_its_transport() {
        let source = runtime_source("(message) => true");
        assert!(source.starts_with("((function (send) {"));
        assert!(source.ends_with("}))((message) => true);"));
    }

    #[test]
    fn a_host_message_reaches_the_runtime_as_parsed_json() {
        let call = runtime_call(
            &serde_json::json!({ "v": 1, "kind": "document", "doc": "</script>\u{2028}" }),
        );
        assert_eq!(
            call,
            "window.__erRuntime&&window.__erRuntime.receive({\"doc\":\"</script>\u{2028}\",\"kind\":\"document\",\"v\":1});"
        );
    }
}
