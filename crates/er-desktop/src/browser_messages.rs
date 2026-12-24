use er_protocol::{
    decode_page_message, BrowserRuntimeMessage, PageDecodeError, PageMessage, RuntimeMessage,
    ENVELOPE_VERSION,
};
use er_service::front_end::TabKey;
use serde_json::Value;
use url::Url;

use crate::browser_registry::Sender;

pub const BROWSER_RUNTIME_EVENT: &str = "er://browser-runtime";
pub const DOCUMENT_KIND: &str = "document";
pub const ANNOTATE_KIND: &str = "annotate";
pub const ANNOTATION_INPUT_ISOLATED: bool = cfg!(target_os = "macos");

fn opens_document(message: &PageMessage) -> bool {
    matches!(message, PageMessage::Hello { .. })
}

fn href_mut(message: &mut PageMessage) -> Option<&mut String> {
    match message {
        PageMessage::Hello { payload, .. } => Some(&mut payload.href),
        PageMessage::Ready { payload, .. } => Some(&mut payload.href),
        PageMessage::Location { payload, .. } => Some(&mut payload.href),
        _ => None,
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct PageState {
    pub generation: u64,
    pub document: u64,
    pub committed: Option<Url>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Routed {
    Deliver {
        message: Box<BrowserRuntimeMessage>,
        answer: Option<String>,
    },
    Drop {
        reason: &'static str,
        tab: Option<TabKey>,
        kind: Option<&'static str>,
    },
}

pub fn document_token(generation: u64, document: u64) -> String {
    format!("{generation}.{document}")
}

pub fn document_answer(token: &str) -> Value {
    serde_json::json!({ "v": ENVELOPE_VERSION, "kind": DOCUMENT_KIND, "doc": token })
}

pub fn annotate_message(active: bool) -> Value {
    serde_json::json!({ "v": ENVELOPE_VERSION, "kind": ANNOTATE_KIND, "payload": { "active": active } })
}

pub fn current_document(sender_generation: u64, nav_generation: u64, nav_document: u64) -> u64 {
    if sender_generation == nav_generation {
        nav_document
    } else {
        0
    }
}

pub fn decode_runtime_post(
    body: Option<&str>,
    is_main_frame: bool,
) -> Result<PageMessage, &'static str> {
    if !is_main_frame {
        return Err("subframe");
    }
    let raw = body.ok_or("wrong_type")?;
    decode_page_message(raw).map_err(|error| page_error_reason(&error))
}

pub fn decode_page_world(
    message: Option<&str>,
    isolated: bool,
) -> Result<PageMessage, &'static str> {
    if isolated {
        return Err("page_world");
    }
    let raw = message.ok_or("empty")?;
    decode_page_message(raw).map_err(|error| page_error_reason(&error))
}

pub fn route(
    sender: Sender,
    page: Option<&PageState>,
    inbound: Result<PageMessage, &'static str>,
) -> Routed {
    let drop = |reason, tab, kind| Routed::Drop { reason, tab, kind };
    let (tab, generation) = match sender {
        Sender::Current { tab, generation } => (tab, generation),
        Sender::OldGeneration { tab } => return drop("old_generation", Some(tab), None),
        Sender::ClosedTab => return drop("closed_tab", None, None),
        Sender::Unknown => return drop("unknown_sender", None, None),
    };
    let mut inbound = match inbound {
        Ok(inbound) => inbound,
        Err(reason) => return drop(reason, Some(tab), None),
    };
    let kind = inbound.kind();
    let Some(page) = page.filter(|page| page.generation == generation) else {
        return drop("no_page", Some(tab), Some(kind));
    };
    let token = document_token(generation, page.document);
    let opens = opens_document(&inbound);
    if !opens && inbound.doc() != token {
        return drop("stale_document", Some(tab), Some(kind));
    }
    if let Some(href) = href_mut(&mut inbound) {
        let Some(committed) = page.committed.as_ref() else {
            return drop("no_committed_page", Some(tab), Some(kind));
        };
        let claimed = Url::parse(href).ok();
        if claimed.is_none_or(|claimed| claimed.origin() != committed.origin()) {
            *href = committed.to_string();
        }
    }
    Routed::Deliver {
        message: Box::new(BrowserRuntimeMessage {
            tab: er_protocol::TabKey(tab.get()),
            generation,
            document: page.document,
            message: RuntimeMessage::Page(inbound),
        }),
        answer: opens.then_some(token),
    }
}

pub fn page_error_reason(error: &PageDecodeError) -> &'static str {
    match error {
        PageDecodeError::EnvelopeTooLarge { .. } => "envelope_too_large",
        PageDecodeError::InvalidJson => "invalid_json",
        PageDecodeError::NestingTooDeep => "nesting_too_deep",
        PageDecodeError::DuplicateField(_) => "duplicate_field",
        PageDecodeError::UnexpectedField(_) => "unexpected_field",
        PageDecodeError::UnsupportedVersion { .. } => "unsupported_version",
        PageDecodeError::UnknownKind(_) => "unknown_kind",
        PageDecodeError::RetiredKind(_) => "retired",
        PageDecodeError::MissingField(_) => "missing_field",
        PageDecodeError::WrongType(_) => "wrong_type",
        PageDecodeError::StringTooLong { .. } => "string_too_long",
        PageDecodeError::TooManyItems { .. } => "too_many_items",
        PageDecodeError::CoordinateNotFinite { .. } => "coordinate_not_finite",
        PageDecodeError::CoordinateOutOfRange { .. } => "coordinate_out_of_range",
        PageDecodeError::InvalidSize { .. } => "invalid_size",
        PageDecodeError::InvalidValue { .. } => "invalid_value",
        PageDecodeError::InvalidNumber { .. } => "invalid_number",
    }
}
