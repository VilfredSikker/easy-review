use er_protocol::{
    decode_page_message, BrowserRect, BrowserRuntimeMessage, FrameMessage, FrameReanchor,
    FrameShortcut, FrameTarget, PageDecodeError, PageMessage, RuntimeMessage, ENVELOPE_VERSION,
    MAX_COLLECTION_ITEMS, MAX_COORDINATE, MAX_DOM_CONTEXT_BYTES, MAX_ENVELOPE_BYTES,
    MAX_REVIEWER_TEXT_BYTES, MAX_STRING_BYTES,
};
use er_service::front_end::TabKey;
use serde_json::{Map, Value};
use url::Url;

use crate::browser_registry::Sender;

pub const BROWSER_RUNTIME_EVENT: &str = "er://browser-runtime";
pub const FRAME_DOC_FIELD: &str = "__er_doc";
pub const DOCUMENT_KIND: &str = "document";

#[derive(Debug, Clone, PartialEq)]
pub enum Inbound {
    Page(PageMessage),
    Frame {
        doc: Option<String>,
        message: FrameMessage,
    },
}

impl Inbound {
    fn kind(&self) -> &'static str {
        match self {
            Self::Page(message) => message.kind(),
            Self::Frame { message, .. } => message.kind(),
        }
    }

    fn opens_document(&self) -> bool {
        matches!(
            self,
            Self::Page(PageMessage::Hello { .. })
                | Self::Frame {
                    message: FrameMessage::Ready { .. },
                    ..
                }
        )
    }

    fn doc(&self) -> Option<&str> {
        match self {
            Self::Page(message) => Some(message.doc()),
            Self::Frame { doc, .. } => doc.as_deref(),
        }
    }

    fn href_mut(&mut self) -> Option<&mut String> {
        match self {
            Self::Page(PageMessage::Hello { payload, .. }) => Some(&mut payload.href),
            Self::Page(PageMessage::Ready { payload, .. }) => Some(&mut payload.href),
            Self::Page(PageMessage::Location { payload, .. }) => Some(&mut payload.href),
            Self::Frame {
                message: FrameMessage::Ready { href } | FrameMessage::Location { href },
                ..
            } => Some(href),
            Self::Page(_) | Self::Frame { .. } => None,
        }
    }

    fn into_runtime(self) -> RuntimeMessage {
        match self {
            Self::Page(message) => RuntimeMessage::Page(message),
            Self::Frame { message, .. } => RuntimeMessage::Frame(message),
        }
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

pub fn current_document(sender_generation: u64, nav_generation: u64, nav_document: u64) -> u64 {
    if sender_generation == nav_generation {
        nav_document
    } else {
        0
    }
}

pub fn decode_inbound(
    message: Option<&str>,
    payload: Option<&Value>,
) -> Result<Inbound, &'static str> {
    match (message, payload) {
        (Some(raw), None) => decode_page_message(raw)
            .map(Inbound::Page)
            .map_err(|error| page_error_reason(&error)),
        (None, Some(value)) => decode_frame_message(value),
        (None, None) => Err("empty"),
        (Some(_), Some(_)) => Err("two_bodies"),
    }
}

pub fn route(
    sender: Sender,
    page: Option<&PageState>,
    inbound: Result<Inbound, &'static str>,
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
    let opens = inbound.opens_document();
    if !opens && inbound.doc() != Some(token.as_str()) {
        return drop("stale_document", Some(tab), Some(kind));
    }
    if let Some(href) = inbound.href_mut() {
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
            message: inbound.into_runtime(),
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

type Decoded<T> = Result<T, &'static str>;

const FRAME_MARKERS: [&str; 12] = [
    "__er_ready",
    "__er_location",
    "__er_annotate_off",
    "__er_annotate_mode_ack",
    "__er_shortcut",
    "__er_hover_result",
    "__er_annotate",
    "__er_composer_cancel",
    "__er_composer_submit",
    "__er_pin_delete",
    "__er_query_rect_result",
    "__er_reanchor_result",
];

pub fn decode_frame_message(value: &Value) -> Result<Inbound, &'static str> {
    let fields = value.as_object().ok_or("wrong_type")?;
    let bytes = serde_json::to_vec(value).map_err(|_| "invalid_json")?.len();
    if bytes > MAX_ENVELOPE_BYTES {
        return Err("envelope_too_large");
    }
    let mut markers = FRAME_MARKERS
        .iter()
        .filter(|key| fields.contains_key(**key));
    let marker = markers.next().ok_or("unknown_kind")?;
    if markers.next().is_some() {
        return Err("two_kinds");
    }
    let doc = optional_string(fields, FRAME_DOC_FIELD, MAX_STRING_BYTES)?;
    let message = frame_body(marker, fields)?;
    Ok(Inbound::Frame { doc, message })
}

fn frame_body(marker: &str, fields: &Map<String, Value>) -> Decoded<FrameMessage> {
    if marker == "__er_shortcut" {
        return Ok(FrameMessage::Shortcut {
            shortcut: shortcut(fields.get(marker))?,
        });
    }
    if fields.get(marker) != Some(&Value::Bool(true)) {
        return Err("invalid_value");
    }
    match marker {
        "__er_ready" => Ok(FrameMessage::Ready {
            href: string(fields, "href", MAX_STRING_BYTES)?,
        }),
        "__er_location" => Ok(FrameMessage::Location {
            href: string(fields, "href", MAX_STRING_BYTES)?,
        }),
        "__er_annotate_off" => Ok(FrameMessage::AnnotateOff),
        "__er_annotate_mode_ack" => Ok(FrameMessage::AnnotateModeAck {
            active: boolean(fields, "active")?,
        }),
        "__er_hover_result" => Ok(FrameMessage::Hover {
            target: frame_target(fields, optional_rect(fields.get("rect"))?)?,
        }),
        "__er_annotate" => Ok(FrameMessage::Click {
            target: frame_target(fields, Some(click_rect(fields)?))?,
        }),
        "__er_composer_cancel" => Ok(FrameMessage::ComposerCancel),
        "__er_composer_submit" => composer_submit(fields),
        "__er_pin_delete" => Ok(FrameMessage::PinDelete {
            id: string(fields, "id", MAX_STRING_BYTES)?,
        }),
        "__er_query_rect_result" => Ok(FrameMessage::QueryRectResult {
            id: string(fields, "id", MAX_STRING_BYTES)?,
            rect: optional_rect(fields.get("rect"))?,
        }),
        "__er_reanchor_result" => reanchor_result(fields),
        _ => Err("unknown_kind"),
    }
}

fn shortcut(value: Option<&Value>) -> Decoded<FrameShortcut> {
    match value.and_then(Value::as_str) {
        Some("browser-cycle") => Ok(FrameShortcut::BrowserCycle),
        Some("browser-fullscreen") => Ok(FrameShortcut::BrowserFullscreen),
        Some("export-review") => Ok(FrameShortcut::ExportReview),
        Some("dismiss-overlay") => Ok(FrameShortcut::DismissOverlay),
        _ => Err("invalid_value"),
    }
}

fn frame_target(fields: &Map<String, Value>, rect: Option<BrowserRect>) -> Decoded<FrameTarget> {
    Ok(FrameTarget {
        selector: optional_string(fields, "selector", MAX_STRING_BYTES)?,
        rect,
        element_context: optional_string(fields, "element_context", MAX_STRING_BYTES)?,
        dom_context_json: dom_context(fields.get("dom_context"))?,
    })
}

fn click_rect(fields: &Map<String, Value>) -> Decoded<BrowserRect> {
    Ok(BrowserRect {
        left: coordinate(fields.get("x"))?,
        top: coordinate(fields.get("y"))?,
        width: size(fields.get("w"))?,
        height: size(fields.get("h"))?,
    })
}

fn composer_submit(fields: &Map<String, Value>) -> Decoded<FrameMessage> {
    let bbox = numbers::<4>(fields.get("box"))?;
    let [left, top, width, height] = bbox;
    check_coordinate(left)?;
    check_coordinate(top)?;
    check_size(width)?;
    check_size(height)?;
    let viewport = numbers::<2>(fields.get("viewport"))?;
    for side in viewport {
        check_size(side)?;
    }
    Ok(FrameMessage::ComposerSubmit {
        text: string(fields, "text", MAX_REVIEWER_TEXT_BYTES)?,
        bbox,
        viewport,
        selector: optional_string(fields, "selector", MAX_STRING_BYTES)?,
        element_context: optional_string(fields, "element_context", MAX_STRING_BYTES)?,
        dom_context_json: dom_context(fields.get("dom_context"))?,
    })
}

fn reanchor_result(fields: &Map<String, Value>) -> Decoded<FrameMessage> {
    let items = fields
        .get("results")
        .and_then(Value::as_array)
        .ok_or("wrong_type")?;
    if items.len() > MAX_COLLECTION_ITEMS {
        return Err("too_many_items");
    }
    let results = items
        .iter()
        .map(|item| {
            let item = item.as_object().ok_or("wrong_type")?;
            let new_box = match item.get("new_box") {
                None | Some(Value::Null) => None,
                Some(value) => {
                    let new_box = numbers::<4>(Some(value))?;
                    check_coordinate(new_box[0])?;
                    check_coordinate(new_box[1])?;
                    check_size(new_box[2])?;
                    check_size(new_box[3])?;
                    Some(new_box)
                }
            };
            Ok(FrameReanchor {
                id: string(item, "id", MAX_STRING_BYTES)?,
                fresh: boolean(item, "fresh")?,
                new_box,
            })
        })
        .collect::<Decoded<Vec<_>>>()?;
    Ok(FrameMessage::ReanchorResult { results })
}

fn dom_context(value: Option<&Value>) -> Decoded<Option<String>> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(object @ Value::Object(_)) => {
            let json = serde_json::to_string(object).map_err(|_| "invalid_json")?;
            if json.len() > MAX_DOM_CONTEXT_BYTES {
                return Err("dom_context_too_large");
            }
            Ok(Some(json))
        }
        Some(_) => Err("wrong_type"),
    }
}

fn optional_rect(value: Option<&Value>) -> Decoded<Option<BrowserRect>> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(value) => {
            let fields = value.as_object().ok_or("wrong_type")?;
            Ok(Some(BrowserRect {
                left: coordinate(fields.get("left"))?,
                top: coordinate(fields.get("top"))?,
                width: size(fields.get("width"))?,
                height: size(fields.get("height"))?,
            }))
        }
    }
}

fn numbers<const N: usize>(value: Option<&Value>) -> Decoded<[f64; N]> {
    let items = value.and_then(Value::as_array).ok_or("wrong_type")?;
    if items.len() != N {
        return Err("wrong_type");
    }
    let mut out = [0.0; N];
    for (slot, item) in out.iter_mut().zip(items) {
        *slot = item.as_f64().ok_or("wrong_type")?;
    }
    Ok(out)
}

fn number(value: Option<&Value>) -> Decoded<f64> {
    let number = value.and_then(Value::as_f64).ok_or("wrong_type")?;
    if !number.is_finite() {
        return Err("coordinate_not_finite");
    }
    Ok(number)
}

fn coordinate(value: Option<&Value>) -> Decoded<f64> {
    let number = number(value)?;
    check_coordinate(number)?;
    Ok(number)
}

fn size(value: Option<&Value>) -> Decoded<f64> {
    let number = number(value)?;
    check_size(number)?;
    Ok(number)
}

fn check_coordinate(value: f64) -> Decoded<()> {
    if !value.is_finite() {
        return Err("coordinate_not_finite");
    }
    if value.abs() > MAX_COORDINATE {
        return Err("coordinate_out_of_range");
    }
    Ok(())
}

fn check_size(value: f64) -> Decoded<()> {
    check_coordinate(value)?;
    if value < 0.0 {
        return Err("invalid_size");
    }
    Ok(())
}

fn string(fields: &Map<String, Value>, name: &str, max: usize) -> Decoded<String> {
    optional_string(fields, name, max)?.ok_or("missing_field")
}

fn optional_string(fields: &Map<String, Value>, name: &str, max: usize) -> Decoded<Option<String>> {
    match fields.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) if text.len() > max => Err("string_too_long"),
        Some(Value::String(text)) => Ok(Some(text.clone())),
        Some(_) => Err("wrong_type"),
    }
}

fn boolean(fields: &Map<String, Value>, name: &str) -> Decoded<bool> {
    fields
        .get(name)
        .and_then(Value::as_bool)
        .ok_or("wrong_type")
}
