use std::fmt;

use serde::Serialize;
use ts_rs::TS;

pub const ENVELOPE_VERSION: u8 = 1;
pub const MAX_ENVELOPE_BYTES: usize = 256 * 1024;
pub const MAX_STRING_BYTES: usize = 4 * 1024;
pub const MAX_DOM_CONTEXT_BYTES: usize = 24 * 1024;
pub const MAX_REVIEWER_TEXT_BYTES: usize = 8 * 1024;
pub const MAX_COLLECTION_ITEMS: usize = 256;
pub const MAX_COORDINATE: f64 = 1_000_000.0;
const MAX_NESTING: usize = 32;

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct BrowserRect {
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct BrowserPoint {
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct BrowserSize {
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct BrowserLocator {
    pub selector: String,
    pub frame_chain: Vec<String>,
    pub shadow_chain: Vec<String>,
    pub fingerprint: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct BrowserTarget {
    pub locator: BrowserLocator,
    pub description: Option<String>,
    pub rect: BrowserRect,
    pub dom_context: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum BrowserLimitation {
    CrossOriginFrame,
    ClosedShadowRoot,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum BrowserAnchorState {
    Resolved,
    Missing,
    Ambiguous,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct BrowserAnchor {
    pub id: String,
    pub state: BrowserAnchorState,
    pub rect: Option<BrowserRect>,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct HelloPayload {
    pub href: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct ReadyPayload {
    pub href: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct LocationPayload {
    pub href: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct HoverPayload {
    pub target: Option<BrowserTarget>,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct SelectPayload {
    pub target: BrowserTarget,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct RegionSelectPayload {
    pub rect: BrowserRect,
    pub limitation: Option<BrowserLimitation>,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct AnchorUpdatePayload {
    pub updates: Vec<BrowserAnchor>,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct ExitAnnotatePayload {}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct CaptureReadyPayload {
    pub target_rect: BrowserRect,
    pub marker_rect: BrowserRect,
    pub viewport: BrowserSize,
    pub scroll: BrowserPoint,
    pub scale: f64,
    pub zoom: f64,
    #[ts(type = "number")]
    pub geometry_rev: u64,
    pub skip: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct LegacyComposerSubmitPayload {
    pub text: String,
    #[serde(rename = "box")]
    pub bbox: [f64; 4],
    pub viewport: [f64; 2],
    pub selector: Option<String>,
    pub element_context: Option<String>,
    pub dom_context: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PageMessage {
    Hello {
        #[serde(rename = "v")]
        version: u8,
        doc: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        req: Option<String>,
        payload: HelloPayload,
    },
    Ready {
        #[serde(rename = "v")]
        version: u8,
        doc: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        req: Option<String>,
        payload: ReadyPayload,
    },
    Location {
        #[serde(rename = "v")]
        version: u8,
        doc: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        req: Option<String>,
        payload: LocationPayload,
    },
    Hover {
        #[serde(rename = "v")]
        version: u8,
        doc: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        req: Option<String>,
        payload: HoverPayload,
    },
    Select {
        #[serde(rename = "v")]
        version: u8,
        doc: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        req: Option<String>,
        payload: SelectPayload,
    },
    RegionSelect {
        #[serde(rename = "v")]
        version: u8,
        doc: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        req: Option<String>,
        payload: RegionSelectPayload,
    },
    AnchorUpdate {
        #[serde(rename = "v")]
        version: u8,
        doc: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        req: Option<String>,
        payload: AnchorUpdatePayload,
    },
    ExitAnnotate {
        #[serde(rename = "v")]
        version: u8,
        doc: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        req: Option<String>,
        #[ts(type = "Record<string, never>")]
        payload: ExitAnnotatePayload,
    },
    CaptureReady {
        #[serde(rename = "v")]
        version: u8,
        doc: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        req: Option<String>,
        payload: CaptureReadyPayload,
    },
    LegacyComposerSubmit {
        #[serde(rename = "v")]
        version: u8,
        doc: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        req: Option<String>,
        payload: LegacyComposerSubmitPayload,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub enum PageDecodeError {
    EnvelopeTooLarge {
        bytes: usize,
        max: usize,
    },
    InvalidJson,
    NestingTooDeep,
    DuplicateField(String),
    UnexpectedField(String),
    UnsupportedVersion {
        version: u64,
    },
    UnknownKind(String),
    MissingField(&'static str),
    WrongType(&'static str),
    StringTooLong {
        name: &'static str,
        bytes: usize,
        max: usize,
    },
    TooManyItems {
        name: &'static str,
        count: usize,
        max: usize,
    },
    CoordinateNotFinite {
        name: &'static str,
    },
    CoordinateOutOfRange {
        name: &'static str,
        value: f64,
    },
    InvalidSize {
        name: &'static str,
        value: f64,
    },
    InvalidValue {
        name: &'static str,
    },
    InvalidNumber {
        name: &'static str,
    },
}

impl fmt::Display for PageDecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EnvelopeTooLarge { bytes, max } => {
                write!(f, "envelope is {bytes} bytes, over the {max} byte limit")
            }
            Self::InvalidJson => f.write_str("message is not valid JSON"),
            Self::NestingTooDeep => f.write_str("message is nested too deeply"),
            Self::DuplicateField(name) => write!(f, "field {name} appears twice"),
            Self::UnexpectedField(name) => write!(f, "unexpected envelope field {name}"),
            Self::UnsupportedVersion { version } => {
                write!(f, "unsupported envelope version {version}")
            }
            Self::UnknownKind(kind) => write!(f, "unknown message kind {kind}"),
            Self::MissingField(name) => write!(f, "missing field {name}"),
            Self::WrongType(name) => write!(f, "field {name} has the wrong type"),
            Self::StringTooLong { name, bytes, max } => {
                write!(
                    f,
                    "field {name} is {bytes} bytes, over the {max} byte limit"
                )
            }
            Self::TooManyItems { name, count, max } => {
                write!(
                    f,
                    "field {name} has {count} items, over the {max} item limit"
                )
            }
            Self::CoordinateNotFinite { name } => write!(f, "coordinate {name} is not finite"),
            Self::CoordinateOutOfRange { name, value } => {
                write!(f, "coordinate {name} is {value}, outside the allowed range")
            }
            Self::InvalidSize { name, value } => {
                write!(f, "size {name} is {value}, outside the allowed range")
            }
            Self::InvalidValue { name } => write!(f, "field {name} has an unknown value"),
            Self::InvalidNumber { name } => {
                write!(f, "field {name} is not a non-negative integer")
            }
        }
    }
}

impl std::error::Error for PageDecodeError {}

pub fn decode_page_message(raw: &str) -> Result<PageMessage, PageDecodeError> {
    if raw.len() > MAX_ENVELOPE_BYTES {
        return Err(PageDecodeError::EnvelopeTooLarge {
            bytes: raw.len(),
            max: MAX_ENVELOPE_BYTES,
        });
    }
    let root = JsonParser::parse(raw)?;
    let fields = object_fields(&root, "envelope")?;
    let mut version = None;
    let mut kind = None;
    let mut doc = None;
    let mut req = None;
    let mut payload = None;
    for (name, value) in fields {
        match name.as_str() {
            "v" => version = Some(u64_value(value, "v")?),
            "kind" => kind = Some(string_value(value, "kind", MAX_STRING_BYTES)?),
            "doc" => doc = Some(string_value(value, "doc", MAX_STRING_BYTES)?),
            "req" => req = Some(optional_string_value(value, "req", MAX_STRING_BYTES)?),
            "payload" => payload = Some(value),
            other => return Err(PageDecodeError::UnexpectedField(other.to_owned())),
        }
    }
    let version = version.ok_or(PageDecodeError::MissingField("v"))?;
    if version != u64::from(ENVELOPE_VERSION) {
        return Err(PageDecodeError::UnsupportedVersion { version });
    }
    let kind = kind.ok_or(PageDecodeError::MissingField("kind"))?;
    let doc = doc.ok_or(PageDecodeError::MissingField("doc"))?;
    let req = req.flatten();
    let payload = payload.ok_or(PageDecodeError::MissingField("payload"))?;
    match kind.as_str() {
        "hello" => Ok(PageMessage::Hello {
            version: ENVELOPE_VERSION,
            doc,
            req,
            payload: hello_payload(payload)?,
        }),
        "ready" => Ok(PageMessage::Ready {
            version: ENVELOPE_VERSION,
            doc,
            req,
            payload: ready_payload(payload)?,
        }),
        "location" => Ok(PageMessage::Location {
            version: ENVELOPE_VERSION,
            doc,
            req,
            payload: location_payload(payload)?,
        }),
        "hover" => Ok(PageMessage::Hover {
            version: ENVELOPE_VERSION,
            doc,
            req,
            payload: hover_payload(payload)?,
        }),
        "select" => Ok(PageMessage::Select {
            version: ENVELOPE_VERSION,
            doc,
            req,
            payload: select_payload(payload)?,
        }),
        "region_select" => Ok(PageMessage::RegionSelect {
            version: ENVELOPE_VERSION,
            doc,
            req,
            payload: region_select_payload(payload)?,
        }),
        "anchor_update" => Ok(PageMessage::AnchorUpdate {
            version: ENVELOPE_VERSION,
            doc,
            req,
            payload: anchor_update_payload(payload)?,
        }),
        "exit_annotate" => Ok(PageMessage::ExitAnnotate {
            version: ENVELOPE_VERSION,
            doc,
            req,
            payload: exit_annotate_payload(payload)?,
        }),
        "capture_ready" => Ok(PageMessage::CaptureReady {
            version: ENVELOPE_VERSION,
            doc,
            req,
            payload: capture_ready_payload(payload)?,
        }),
        "legacy_composer_submit" => Ok(PageMessage::LegacyComposerSubmit {
            version: ENVELOPE_VERSION,
            doc,
            req,
            payload: legacy_composer_submit_payload(payload)?,
        }),
        _ => Err(PageDecodeError::UnknownKind(kind.clone())),
    }
}

fn hello_payload(value: &Json) -> Result<HelloPayload, PageDecodeError> {
    let fields = object_fields(value, "payload")?;
    Ok(HelloPayload {
        href: string_field(fields, "href", MAX_STRING_BYTES)?,
    })
}

fn ready_payload(value: &Json) -> Result<ReadyPayload, PageDecodeError> {
    let fields = object_fields(value, "payload")?;
    Ok(ReadyPayload {
        href: string_field(fields, "href", MAX_STRING_BYTES)?,
    })
}

fn location_payload(value: &Json) -> Result<LocationPayload, PageDecodeError> {
    let fields = object_fields(value, "payload")?;
    Ok(LocationPayload {
        href: string_field(fields, "href", MAX_STRING_BYTES)?,
    })
}

fn hover_payload(value: &Json) -> Result<HoverPayload, PageDecodeError> {
    let fields = object_fields(value, "payload")?;
    let target = field(fields, "target")
        .filter(|value| !matches!(value, Json::Null))
        .map(target_value)
        .transpose()?;
    Ok(HoverPayload { target })
}

fn select_payload(value: &Json) -> Result<SelectPayload, PageDecodeError> {
    let fields = object_fields(value, "payload")?;
    let target = target_value(required(fields, "target")?)?;
    Ok(SelectPayload { target })
}

fn region_select_payload(value: &Json) -> Result<RegionSelectPayload, PageDecodeError> {
    let fields = object_fields(value, "payload")?;
    let rect = rect_value(required(fields, "rect")?)?;
    let limitation = match optional_string_field(fields, "limitation", MAX_STRING_BYTES)? {
        Some(value) => Some(match value.as_str() {
            "cross_origin_frame" => BrowserLimitation::CrossOriginFrame,
            "closed_shadow_root" => BrowserLimitation::ClosedShadowRoot,
            _ => return Err(PageDecodeError::InvalidValue { name: "limitation" }),
        }),
        None => None,
    };
    Ok(RegionSelectPayload { rect, limitation })
}

fn anchor_update_payload(value: &Json) -> Result<AnchorUpdatePayload, PageDecodeError> {
    let fields = object_fields(value, "payload")?;
    let items = array_items(required(fields, "updates")?, "updates")?;
    if items.len() > MAX_COLLECTION_ITEMS {
        return Err(PageDecodeError::TooManyItems {
            name: "updates",
            count: items.len(),
            max: MAX_COLLECTION_ITEMS,
        });
    }
    let updates = items
        .iter()
        .map(anchor_value)
        .collect::<Result<Vec<_>, _>>()?;
    Ok(AnchorUpdatePayload { updates })
}

fn exit_annotate_payload(value: &Json) -> Result<ExitAnnotatePayload, PageDecodeError> {
    object_fields(value, "payload")?;
    Ok(ExitAnnotatePayload {})
}

fn capture_ready_payload(value: &Json) -> Result<CaptureReadyPayload, PageDecodeError> {
    let fields = object_fields(value, "payload")?;
    let target_rect = rect_value(required(fields, "target_rect")?)?;
    let marker_rect = rect_value(required(fields, "marker_rect")?)?;
    let viewport = size_value(required(fields, "viewport")?)?;
    let scroll = point_value(required(fields, "scroll")?)?;
    let scale = f64_value(required(fields, "scale")?, "scale")?;
    check_size("scale", scale)?;
    let zoom = f64_value(required(fields, "zoom")?, "zoom")?;
    check_size("zoom", zoom)?;
    let geometry_rev = u64_value(required(fields, "geometry_rev")?, "geometry_rev")?;
    let skip = optional_string_field(fields, "skip", MAX_STRING_BYTES)?;
    Ok(CaptureReadyPayload {
        target_rect,
        marker_rect,
        viewport,
        scroll,
        scale,
        zoom,
        geometry_rev,
        skip,
    })
}

fn legacy_composer_submit_payload(
    value: &Json,
) -> Result<LegacyComposerSubmitPayload, PageDecodeError> {
    let fields = object_fields(value, "payload")?;
    let text = string_field(fields, "text", MAX_REVIEWER_TEXT_BYTES)?;
    let bbox = quad_value(required(fields, "box")?)?;
    let viewport = pair_value(required(fields, "viewport")?)?;
    let selector = optional_string_field(fields, "selector", MAX_STRING_BYTES)?;
    let element_context = optional_string_field(fields, "element_context", MAX_STRING_BYTES)?;
    let dom_context = optional_string_field(fields, "dom_context", MAX_DOM_CONTEXT_BYTES)?;
    Ok(LegacyComposerSubmitPayload {
        text,
        bbox,
        viewport,
        selector,
        element_context,
        dom_context,
    })
}

fn target_value(value: &Json) -> Result<BrowserTarget, PageDecodeError> {
    let fields = object_fields(value, "target")?;
    let locator = locator_value(required(fields, "locator")?)?;
    let description = optional_string_field(fields, "description", MAX_STRING_BYTES)?;
    let rect = rect_value(required(fields, "rect")?)?;
    let dom_context = optional_string_field(fields, "dom_context", MAX_DOM_CONTEXT_BYTES)?;
    Ok(BrowserTarget {
        locator,
        description,
        rect,
        dom_context,
    })
}

fn locator_value(value: &Json) -> Result<BrowserLocator, PageDecodeError> {
    let fields = object_fields(value, "locator")?;
    let selector = string_field(fields, "selector", MAX_STRING_BYTES)?;
    let frame_chain = string_list_field(fields, "frame_chain")?;
    let shadow_chain = string_list_field(fields, "shadow_chain")?;
    let fingerprint = string_field(fields, "fingerprint", MAX_STRING_BYTES)?;
    Ok(BrowserLocator {
        selector,
        frame_chain,
        shadow_chain,
        fingerprint,
    })
}

fn anchor_value(value: &Json) -> Result<BrowserAnchor, PageDecodeError> {
    let fields = object_fields(value, "anchor")?;
    let id = string_field(fields, "id", MAX_STRING_BYTES)?;
    let state = match string_field(fields, "state", MAX_STRING_BYTES)?.as_str() {
        "resolved" => BrowserAnchorState::Resolved,
        "missing" => BrowserAnchorState::Missing,
        "ambiguous" => BrowserAnchorState::Ambiguous,
        _ => return Err(PageDecodeError::InvalidValue { name: "state" }),
    };
    let rect = field(fields, "rect")
        .filter(|value| !matches!(value, Json::Null))
        .map(rect_value)
        .transpose()?;
    Ok(BrowserAnchor { id, state, rect })
}

fn rect_value(value: &Json) -> Result<BrowserRect, PageDecodeError> {
    let fields = object_fields(value, "rect")?;
    let left = f64_value(required(fields, "left")?, "left")?;
    check_coordinate("left", left)?;
    let top = f64_value(required(fields, "top")?, "top")?;
    check_coordinate("top", top)?;
    let width = f64_value(required(fields, "width")?, "width")?;
    check_size("width", width)?;
    let height = f64_value(required(fields, "height")?, "height")?;
    check_size("height", height)?;
    Ok(BrowserRect {
        left,
        top,
        width,
        height,
    })
}

fn point_value(value: &Json) -> Result<BrowserPoint, PageDecodeError> {
    let fields = object_fields(value, "point")?;
    let x = f64_value(required(fields, "x")?, "x")?;
    check_coordinate("x", x)?;
    let y = f64_value(required(fields, "y")?, "y")?;
    check_coordinate("y", y)?;
    Ok(BrowserPoint { x, y })
}

fn size_value(value: &Json) -> Result<BrowserSize, PageDecodeError> {
    let fields = object_fields(value, "size")?;
    let width = f64_value(required(fields, "width")?, "width")?;
    check_size("width", width)?;
    let height = f64_value(required(fields, "height")?, "height")?;
    check_size("height", height)?;
    Ok(BrowserSize { width, height })
}

fn quad_value(value: &Json) -> Result<[f64; 4], PageDecodeError> {
    let items = array_items(value, "box")?;
    let [left, top, width, height] = items else {
        return Err(PageDecodeError::WrongType("box"));
    };
    let left = f64_value(left, "left")?;
    check_coordinate("left", left)?;
    let top = f64_value(top, "top")?;
    check_coordinate("top", top)?;
    let width = f64_value(width, "width")?;
    check_size("width", width)?;
    let height = f64_value(height, "height")?;
    check_size("height", height)?;
    Ok([left, top, width, height])
}

fn pair_value(value: &Json) -> Result<[f64; 2], PageDecodeError> {
    let items = array_items(value, "viewport")?;
    let [width, height] = items else {
        return Err(PageDecodeError::WrongType("viewport"));
    };
    let width = f64_value(width, "width")?;
    check_size("width", width)?;
    let height = f64_value(height, "height")?;
    check_size("height", height)?;
    Ok([width, height])
}

fn string_list_field(
    fields: &[(String, Json)],
    name: &'static str,
) -> Result<Vec<String>, PageDecodeError> {
    let items = array_items(required(fields, name)?, name)?;
    if items.len() > MAX_COLLECTION_ITEMS {
        return Err(PageDecodeError::TooManyItems {
            name,
            count: items.len(),
            max: MAX_COLLECTION_ITEMS,
        });
    }
    items
        .iter()
        .map(|item| string_value(item, name, MAX_STRING_BYTES))
        .collect()
}

fn object_fields<'a>(
    value: &'a Json,
    name: &'static str,
) -> Result<&'a [(String, Json)], PageDecodeError> {
    match value {
        Json::Object(fields) => Ok(fields),
        _ => Err(PageDecodeError::WrongType(name)),
    }
}

fn array_items<'a>(value: &'a Json, name: &'static str) -> Result<&'a [Json], PageDecodeError> {
    match value {
        Json::Array(items) => Ok(items),
        _ => Err(PageDecodeError::WrongType(name)),
    }
}

fn field<'a>(fields: &'a [(String, Json)], name: &str) -> Option<&'a Json> {
    fields
        .iter()
        .find(|(field, _)| field == name)
        .map(|(_, value)| value)
}

fn required<'a>(
    fields: &'a [(String, Json)],
    name: &'static str,
) -> Result<&'a Json, PageDecodeError> {
    field(fields, name).ok_or(PageDecodeError::MissingField(name))
}

fn string_field(
    fields: &[(String, Json)],
    name: &'static str,
    max: usize,
) -> Result<String, PageDecodeError> {
    string_value(required(fields, name)?, name, max)
}

fn optional_string_field(
    fields: &[(String, Json)],
    name: &'static str,
    max: usize,
) -> Result<Option<String>, PageDecodeError> {
    match field(fields, name) {
        Some(value) => optional_string_value(value, name, max),
        None => Ok(None),
    }
}

fn string_value(value: &Json, name: &'static str, max: usize) -> Result<String, PageDecodeError> {
    match value {
        Json::String(text) => {
            if text.len() > max {
                return Err(PageDecodeError::StringTooLong {
                    name,
                    bytes: text.len(),
                    max,
                });
            }
            Ok(text.clone())
        }
        _ => Err(PageDecodeError::WrongType(name)),
    }
}

fn optional_string_value(
    value: &Json,
    name: &'static str,
    max: usize,
) -> Result<Option<String>, PageDecodeError> {
    match value {
        Json::Null => Ok(None),
        _ => string_value(value, name, max).map(Some),
    }
}

fn f64_value(value: &Json, name: &'static str) -> Result<f64, PageDecodeError> {
    match value {
        Json::Number(JsonNumber::Integer(number)) => Ok(*number as f64),
        Json::Number(JsonNumber::Float(number)) => Ok(*number),
        _ => Err(PageDecodeError::WrongType(name)),
    }
}

fn u64_value(value: &Json, name: &'static str) -> Result<u64, PageDecodeError> {
    match value {
        Json::Number(JsonNumber::Integer(number)) => {
            u64::try_from(*number).map_err(|_| PageDecodeError::InvalidNumber { name })
        }
        Json::Number(JsonNumber::Float(_)) => Err(PageDecodeError::InvalidNumber { name }),
        _ => Err(PageDecodeError::WrongType(name)),
    }
}

fn check_coordinate(name: &'static str, value: f64) -> Result<(), PageDecodeError> {
    if !value.is_finite() {
        return Err(PageDecodeError::CoordinateNotFinite { name });
    }
    if value.abs() > MAX_COORDINATE {
        return Err(PageDecodeError::CoordinateOutOfRange { name, value });
    }
    Ok(())
}

fn check_size(name: &'static str, value: f64) -> Result<(), PageDecodeError> {
    if !value.is_finite() {
        return Err(PageDecodeError::CoordinateNotFinite { name });
    }
    if !(0.0..=MAX_COORDINATE).contains(&value) {
        return Err(PageDecodeError::InvalidSize { name, value });
    }
    Ok(())
}

enum Json {
    Null,
    Bool,
    Number(JsonNumber),
    String(String),
    Array(Vec<Json>),
    Object(Vec<(String, Json)>),
}

enum JsonNumber {
    Integer(i128),
    Float(f64),
}

struct JsonParser<'a> {
    source: &'a str,
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> JsonParser<'a> {
    fn parse(source: &'a str) -> Result<Json, PageDecodeError> {
        let mut parser = Self {
            source,
            bytes: source.as_bytes(),
            pos: 0,
        };
        let value = parser.value(0)?;
        parser.skip_whitespace();
        if parser.pos != parser.bytes.len() {
            return Err(PageDecodeError::InvalidJson);
        }
        Ok(value)
    }

    fn value(&mut self, depth: usize) -> Result<Json, PageDecodeError> {
        if depth > MAX_NESTING {
            return Err(PageDecodeError::NestingTooDeep);
        }
        self.skip_whitespace();
        let byte = self.peek().ok_or(PageDecodeError::InvalidJson)?;
        match byte {
            b'{' => self.object(depth),
            b'[' => self.array(depth),
            b'"' => self.string(MAX_DOM_CONTEXT_BYTES).map(Json::String),
            b't' => {
                self.expect_literal("true")?;
                Ok(Json::Bool)
            }
            b'f' => {
                self.expect_literal("false")?;
                Ok(Json::Bool)
            }
            b'n' => {
                self.expect_literal("null")?;
                Ok(Json::Null)
            }
            b'-' | b'0'..=b'9' => self.number().map(Json::Number),
            _ => Err(PageDecodeError::InvalidJson),
        }
    }

    fn object(&mut self, depth: usize) -> Result<Json, PageDecodeError> {
        self.pos += 1;
        let mut fields: Vec<(String, Json)> = Vec::new();
        self.skip_whitespace();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(Json::Object(fields));
        }
        loop {
            self.skip_whitespace();
            let key = self.string(MAX_STRING_BYTES)?;
            self.skip_whitespace();
            self.expect(b':')?;
            let value = self.value(depth + 1)?;
            if fields.iter().any(|(existing, _)| existing == &key) {
                return Err(PageDecodeError::DuplicateField(key));
            }
            fields.push((key, value));
            if fields.len() > MAX_COLLECTION_ITEMS {
                return Err(PageDecodeError::TooManyItems {
                    name: "object",
                    count: fields.len(),
                    max: MAX_COLLECTION_ITEMS,
                });
            }
            self.skip_whitespace();
            match self.next() {
                Some(b',') => {}
                Some(b'}') => return Ok(Json::Object(fields)),
                _ => return Err(PageDecodeError::InvalidJson),
            }
        }
    }

    fn array(&mut self, depth: usize) -> Result<Json, PageDecodeError> {
        self.pos += 1;
        let mut items = Vec::new();
        self.skip_whitespace();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(Json::Array(items));
        }
        loop {
            items.push(self.value(depth + 1)?);
            if items.len() > MAX_COLLECTION_ITEMS {
                return Err(PageDecodeError::TooManyItems {
                    name: "array",
                    count: items.len(),
                    max: MAX_COLLECTION_ITEMS,
                });
            }
            self.skip_whitespace();
            match self.next() {
                Some(b',') => {}
                Some(b']') => return Ok(Json::Array(items)),
                _ => return Err(PageDecodeError::InvalidJson),
            }
        }
    }

    fn number(&mut self) -> Result<JsonNumber, PageDecodeError> {
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        match self.peek() {
            Some(b'0') => {
                self.pos += 1;
                if matches!(self.peek(), Some(b'0'..=b'9')) {
                    return Err(PageDecodeError::InvalidJson);
                }
            }
            Some(b'1'..=b'9') => {
                self.pos += 1;
                while matches!(self.peek(), Some(b'0'..=b'9')) {
                    self.pos += 1;
                }
            }
            _ => return Err(PageDecodeError::InvalidJson),
        }
        let mut float = false;
        if self.peek() == Some(b'.') {
            float = true;
            self.pos += 1;
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return Err(PageDecodeError::InvalidJson);
            }
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            float = true;
            self.pos += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return Err(PageDecodeError::InvalidJson);
            }
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
        }
        let token = self
            .source
            .get(start..self.pos)
            .ok_or(PageDecodeError::InvalidJson)?;
        if !float {
            if let Ok(value) = token.parse::<i128>() {
                return Ok(JsonNumber::Integer(value));
            }
        }
        token
            .parse::<f64>()
            .map(JsonNumber::Float)
            .map_err(|_| PageDecodeError::InvalidJson)
    }

    fn string(&mut self, max: usize) -> Result<String, PageDecodeError> {
        self.expect(b'"')?;
        let mut out = String::new();
        loop {
            let byte = self.peek().ok_or(PageDecodeError::InvalidJson)?;
            let ch = match byte {
                b'"' => {
                    self.pos += 1;
                    return Ok(out);
                }
                b'\\' => {
                    self.pos += 1;
                    self.escape()?
                }
                0..=0x1F => return Err(PageDecodeError::InvalidJson),
                0x20..=0x7F => {
                    self.pos += 1;
                    char::from(byte)
                }
                _ => {
                    let rest = self
                        .source
                        .get(self.pos..)
                        .ok_or(PageDecodeError::InvalidJson)?;
                    let ch = rest.chars().next().ok_or(PageDecodeError::InvalidJson)?;
                    self.pos += ch.len_utf8();
                    ch
                }
            };
            out.push(ch);
            if out.len() > max {
                return Err(PageDecodeError::StringTooLong {
                    name: "string",
                    bytes: out.len(),
                    max,
                });
            }
        }
    }

    fn escape(&mut self) -> Result<char, PageDecodeError> {
        let byte = self.next().ok_or(PageDecodeError::InvalidJson)?;
        match byte {
            b'"' => Ok('"'),
            b'\\' => Ok('\\'),
            b'/' => Ok('/'),
            b'b' => Ok('\u{0008}'),
            b'f' => Ok('\u{000C}'),
            b'n' => Ok('\n'),
            b'r' => Ok('\r'),
            b't' => Ok('\t'),
            b'u' => self.unicode_escape(),
            _ => Err(PageDecodeError::InvalidJson),
        }
    }

    fn unicode_escape(&mut self) -> Result<char, PageDecodeError> {
        let first = self.hex4()?;
        match first {
            0xD800..=0xDBFF => {
                if self.next() != Some(b'\\') {
                    return Err(PageDecodeError::InvalidJson);
                }
                if self.next() != Some(b'u') {
                    return Err(PageDecodeError::InvalidJson);
                }
                let second = self.hex4()?;
                if !(0xDC00..=0xDFFF).contains(&second) {
                    return Err(PageDecodeError::InvalidJson);
                }
                let code =
                    0x10000 + ((u32::from(first) - 0xD800) << 10) + (u32::from(second) - 0xDC00);
                char::from_u32(code).ok_or(PageDecodeError::InvalidJson)
            }
            0xDC00..=0xDFFF => Err(PageDecodeError::InvalidJson),
            _ => char::from_u32(u32::from(first)).ok_or(PageDecodeError::InvalidJson),
        }
    }

    fn hex4(&mut self) -> Result<u16, PageDecodeError> {
        let mut value = 0u16;
        for _ in 0..4 {
            let byte = self.next().ok_or(PageDecodeError::InvalidJson)?;
            let digit = match byte {
                b'0'..=b'9' => u16::from(byte - b'0'),
                b'a'..=b'f' => u16::from(byte - b'a') + 10,
                b'A'..=b'F' => u16::from(byte - b'A') + 10,
                _ => return Err(PageDecodeError::InvalidJson),
            };
            value = (value << 4) | digit;
        }
        Ok(value)
    }

    fn expect_literal(&mut self, literal: &str) -> Result<(), PageDecodeError> {
        let end = self.pos + literal.len();
        if self.source.get(self.pos..end) == Some(literal) {
            self.pos = end;
            Ok(())
        } else {
            Err(PageDecodeError::InvalidJson)
        }
    }

    fn expect(&mut self, byte: u8) -> Result<(), PageDecodeError> {
        if self.peek() == Some(byte) {
            self.pos += 1;
            Ok(())
        } else {
            Err(PageDecodeError::InvalidJson)
        }
    }

    fn skip_whitespace(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\n' | b'\r' | b'\t')) {
            self.pos += 1;
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn next(&mut self) -> Option<u8> {
        let byte = self.peek()?;
        self.pos += 1;
        Some(byte)
    }
}

#[cfg(test)]
mod tests {
    use super::{check_coordinate, check_size, PageDecodeError};

    #[test]
    fn a_nan_coordinate_is_rejected() {
        assert_eq!(
            check_coordinate("left", f64::NAN),
            Err(PageDecodeError::CoordinateNotFinite { name: "left" })
        );
    }

    #[test]
    fn a_nan_size_is_rejected() {
        assert_eq!(
            check_size("width", f64::NAN),
            Err(PageDecodeError::CoordinateNotFinite { name: "width" })
        );
    }

    #[test]
    fn a_negative_size_is_rejected() {
        assert_eq!(
            check_size("width", -1.0),
            Err(PageDecodeError::InvalidSize {
                name: "width",
                value: -1.0
            })
        );
    }
}
