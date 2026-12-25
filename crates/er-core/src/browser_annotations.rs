use std::collections::HashSet;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::artifact::Artifact;

pub const MAX_NOTE_BYTES: usize = 8 * 1024;
pub const MAX_DOM_CONTEXT_BYTES: usize = 24 * 1024;
pub const MAX_STRING_BYTES: usize = 4 * 1024;
pub const MAX_URL_BYTES: usize = 8 * 1024;
pub const MAX_CHAIN: usize = 32;
pub const MAX_COORDINATE: f64 = 1_000_000.0;
pub const MAX_SCALE: f64 = 100.0;
pub const MAX_PNG_BYTES: usize = 4 * 1024 * 1024;
pub const MAX_PNG_SIDE: u32 = 4096;
pub const ANNOTATION_ID_PREFIX: &str = "ba-";
pub const ASSET_ID_PREFIX: &str = "ba-asset-";
pub const ASSETS_DIR: &str = "browser-assets";

const PNG_SIGNATURE: &[u8; 8] = b"\x89PNG\r\n\x1a\n";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[schemars(
    description = "The reviewer's notes on pages in the review browser, one file per view bucket."
)]
pub struct BrowserAnnotations {
    #[schemars(
        description = "The number the next saved note takes. It only rises, so a number is never reused after a delete."
    )]
    pub next_number: u32,
    pub annotations: Vec<BrowserAnnotation>,
}

impl Default for BrowserAnnotations {
    fn default() -> Self {
        Self {
            next_number: 1,
            annotations: Vec::new(),
        }
    }
}

impl Artifact for BrowserAnnotations {
    const KIND: &'static str = "browser_annotations";
    const VERSION: u32 = 1;
    const FILE: &'static str = "browser-annotations.json";
    type Slot = ();
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct BrowserAnnotation {
    #[schemars(description = "`ba-` and 16 to 32 lowercase hex digits, chosen by the host.")]
    pub id: String,
    #[schemars(
        description = "Assigned on first save from `next_number`; the marker and every prompt show it."
    )]
    pub number: u32,
    #[schemars(
        description = "The id the front end made when the draft opened. A second add with it returns this row."
    )]
    pub client_id: String,
    pub created_at: String,
    pub author: String,
    #[schemars(description = "The reviewer's note, at most 8 KiB.")]
    pub text: String,
    pub page: PageIdentity,
    #[schemars(description = "How to find the element again; absent for a region.")]
    pub locator: Option<Locator>,
    pub target: TargetDescription,
    #[schemars(description = "Where the target was when the note was saved. Never updated.")]
    pub captured: CapturedGeometry,
    #[schemars(description = "Page-supplied DOM context, untrusted, at most 24 KiB.")]
    pub dom_context: Option<String>,
    pub resolution: Resolution,
    pub image: ImageEvidence,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[schemars(
    description = "The page as the host saw it, unnormalised: `origin` is the scheme and authority, `path` the rest before any query."
)]
pub struct PageIdentity {
    pub origin: String,
    pub path: String,
    pub query: Option<String>,
    pub hash_route: Option<String>,
}

impl PageIdentity {
    pub fn from_url(url: &str) -> Self {
        let (rest, hash_route) = match url.split_once('#') {
            Some((rest, hash)) => (rest, Some(hash.to_string())),
            None => (url, None),
        };
        let (rest, query) = match rest.split_once('?') {
            Some((rest, query)) => (rest, Some(query.to_string())),
            None => (rest, None),
        };
        let (origin, path) = match rest.split_once("://") {
            Some((scheme, after)) => {
                let end = after.find('/').unwrap_or(after.len());
                let (authority, path) = after.split_at(end);
                (format!("{scheme}://{authority}"), path.to_string())
            }
            None => (String::new(), rest.to_string()),
        };
        Self {
            origin,
            path,
            query,
            hash_route,
        }
    }

    pub fn url(&self) -> String {
        let mut url = format!("{}{}", self.origin, self.path);
        if let Some(query) = &self.query {
            url.push('?');
            url.push_str(query);
        }
        if let Some(hash) = &self.hash_route {
            url.push('#');
            url.push_str(hash);
        }
        url
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Locator {
    pub selector: String,
    #[schemars(
        description = "Selectors of the frames from the top document down to the target's."
    )]
    pub frame_chain: Vec<String>,
    #[schemars(description = "Selectors of the open shadow hosts on the way to the target.")]
    pub shadow_chain: Vec<String>,
    pub fingerprint: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TargetKind {
    Element,
    Region,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TargetLimitation {
    CrossOriginFrame,
    ClosedShadowRoot,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TargetDescription {
    pub kind: TargetKind,
    #[schemars(description = "Page-supplied description of the target, untrusted.")]
    pub description: Option<String>,
    pub limitation: Option<TargetLimitation>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[schemars(description = "CSS pixels in the target's top document.")]
pub struct Rect {
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Size {
    pub width: f64,
    pub height: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CapturedGeometry {
    pub rect: Rect,
    pub viewport: Size,
    pub scroll: Point,
    pub device_scale: f64,
    pub zoom: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ResolutionStatus {
    Resolved,
    Missing,
    Ambiguous,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[schemars(
    description = "Whether the target is on the page now, and where. Kept apart from the captured geometry."
)]
pub struct Resolution {
    pub status: ResolutionStatus,
    pub current_rect: Option<Rect>,
}

impl Resolution {
    pub const fn resolved() -> Self {
        Self {
            status: ResolutionStatus::Resolved,
            current_rect: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ImageCapture {
    #[schemars(description = "The crop in image pixels of the page snapshot.")]
    pub crop: Rect,
    pub marker: Rect,
    pub scale: f64,
    pub captured_at: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum ImageEvidence {
    None,
    Captured {
        #[schemars(description = "The PNG at `browser-assets/<asset_id>.png` in the same bucket.")]
        asset_id: AssetId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[schemars(description = "Absent for a screenshot imported from `ui-annotations.json`.")]
        capture: Option<ImageCapture>,
    },
    Unavailable {
        reason: String,
    },
}

impl ImageEvidence {
    pub fn asset_id(&self) -> Option<&AssetId> {
        match self {
            Self::Captured { asset_id, .. } => Some(asset_id),
            Self::None | Self::Unavailable { .. } => None,
        }
    }
}

#[derive(
    Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(try_from = "String", into = "String")]
#[schemars(description = "`ba-asset-` and 16 to 32 lowercase hex digits.")]
pub struct AssetId(String);

impl AssetId {
    pub fn new(value: &str) -> Result<Self, AssetError> {
        if host_id(value, ASSET_ID_PREFIX) {
            Ok(Self(value.to_string()))
        } else {
            Err(AssetError::InvalidId)
        }
    }

    pub fn from_hex(hex: &str) -> Result<Self, AssetError> {
        Self::new(&format!("{ASSET_ID_PREFIX}{hex}"))
    }

    pub fn derived(seed: &str) -> Self {
        const HEX: &[u8; 16] = b"0123456789abcdef";
        use sha2::{Digest, Sha256};
        let digest = Sha256::digest(seed.as_bytes());
        let mut id = String::from(ASSET_ID_PREFIX);
        for byte in digest.iter().take(12) {
            id.push(char::from(HEX[usize::from(byte >> 4)]));
            id.push(char::from(HEX[usize::from(byte & 0x0f)]));
        }
        Self(id)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn file_name(&self) -> String {
        format!("{}.png", self.0)
    }
}

impl std::fmt::Display for AssetId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl TryFrom<String> for AssetId {
    type Error = AssetError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::new(&value)
    }
}

impl From<AssetId> for String {
    fn from(value: AssetId) -> Self {
        value.0
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct PngAsset {
    id: AssetId,
    bytes: Vec<u8>,
    width: u32,
    height: u32,
}

impl std::fmt::Debug for PngAsset {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PngAsset")
            .field("id", &self.id)
            .field("bytes", &self.bytes.len())
            .field("width", &self.width)
            .field("height", &self.height)
            .finish()
    }
}

impl PngAsset {
    pub fn validate(id: AssetId, bytes: Vec<u8>) -> Result<Self, AssetError> {
        let (width, height) = png_size(&bytes)?;
        Ok(Self {
            id,
            bytes,
            width,
            height,
        })
    }

    pub fn id(&self) -> &AssetId {
        &self.id
    }

    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    pub fn into_bytes(self) -> Vec<u8> {
        self.bytes
    }
}

fn png_size(bytes: &[u8]) -> Result<(u32, u32), AssetError> {
    if bytes.len() > MAX_PNG_BYTES {
        return Err(AssetError::TooLarge { bytes: bytes.len() });
    }
    if !bytes.starts_with(PNG_SIGNATURE) {
        return Err(AssetError::NotPng);
    }
    let header = bytes.get(8..33).ok_or(AssetError::BadHeader)?;
    if header.get(0..4) != Some(&[0, 0, 0, 13][..]) || header.get(4..8) != Some(&b"IHDR"[..]) {
        return Err(AssetError::BadHeader);
    }
    let width = be_u32(header.get(8..12)).ok_or(AssetError::BadHeader)?;
    let height = be_u32(header.get(12..16)).ok_or(AssetError::BadHeader)?;
    if width == 0 || height == 0 {
        return Err(AssetError::BadHeader);
    }
    if width > MAX_PNG_SIDE || height > MAX_PNG_SIDE {
        return Err(AssetError::TooWide { width, height });
    }
    Ok((width, height))
}

fn be_u32(bytes: Option<&[u8]>) -> Option<u32> {
    let array: [u8; 4] = bytes?.try_into().ok()?;
    Some(u32::from_be_bytes(array))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AssetError {
    InvalidId,
    TooLarge { bytes: usize },
    NotPng,
    BadHeader,
    TooWide { width: u32, height: u32 },
}

impl std::fmt::Display for AssetError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidId => {
                f.write_str("the asset id is not `ba-asset-` and 16 to 32 hex digits")
            }
            Self::TooLarge { bytes } => {
                write!(
                    f,
                    "the image is {bytes} bytes, over the {MAX_PNG_BYTES} byte limit"
                )
            }
            Self::NotPng => f.write_str("the image is not a PNG"),
            Self::BadHeader => f.write_str("the PNG header is damaged"),
            Self::TooWide { width, height } => write!(
                f,
                "the image is {width}x{height} px, over {MAX_PNG_SIDE} px on a side"
            ),
        }
    }
}

impl std::error::Error for AssetError {}

#[derive(Clone, Debug, PartialEq)]
pub struct NewBrowserAnnotation {
    pub client_id: String,
    pub created_at: String,
    pub author: String,
    pub text: String,
    pub page: PageIdentity,
    pub locator: Option<Locator>,
    pub target: TargetDescription,
    pub captured: CapturedGeometry,
    pub dom_context: Option<String>,
    pub resolution: Resolution,
    pub image: ImageEvidence,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Added {
    New(BrowserAnnotation),
    Stored(BrowserAnnotation),
}

impl Added {
    pub fn row(&self) -> &BrowserAnnotation {
        match self {
            Self::New(row) | Self::Stored(row) => row,
        }
    }

    pub fn into_row(self) -> BrowserAnnotation {
        match self {
            Self::New(row) | Self::Stored(row) => row,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct AnchorUpdate {
    pub id: String,
    pub resolution: Resolution,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RuleError {
    InvalidRecord { id: String, reason: String },
    InvalidFile { reason: String },
    NumbersExhausted,
}

impl std::fmt::Display for RuleError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidRecord { id, reason } => {
                write!(f, "browser annotation `{id}` is invalid: {reason}")
            }
            Self::InvalidFile { reason } => write!(f, "browser annotations are invalid: {reason}"),
            Self::NumbersExhausted => f.write_str("browser annotation numbers are exhausted"),
        }
    }
}

impl std::error::Error for RuleError {}

impl BrowserAnnotations {
    pub fn by_client_id(&self, client_id: &str) -> Option<&BrowserAnnotation> {
        self.annotations
            .iter()
            .find(|annotation| annotation.client_id == client_id)
    }

    pub fn by_id(&self, id: &str) -> Option<&BrowserAnnotation> {
        self.annotations
            .iter()
            .find(|annotation| annotation.id == id)
    }

    pub fn asset_ids(&self) -> Vec<&AssetId> {
        self.annotations
            .iter()
            .filter_map(|annotation| annotation.image.asset_id())
            .collect()
    }

    pub fn add(&mut self, id: String, new: NewBrowserAnnotation) -> Result<Added, RuleError> {
        if let Some(stored) = self.by_client_id(&new.client_id) {
            return Ok(Added::Stored(stored.clone()));
        }
        let number = self.next_number;
        let next = number.checked_add(1).ok_or(RuleError::NumbersExhausted)?;
        let row = BrowserAnnotation {
            id,
            number,
            client_id: new.client_id,
            created_at: new.created_at,
            author: new.author,
            text: new.text,
            page: new.page,
            locator: new.locator,
            target: new.target,
            captured: new.captured,
            dom_context: new.dom_context,
            resolution: new.resolution,
            image: new.image,
        };
        let mut next_file = self.clone();
        next_file.next_number = next;
        next_file.annotations.push(row.clone());
        next_file.validate()?;
        *self = next_file;
        Ok(Added::New(row))
    }

    pub fn delete(&mut self, id: &str) -> Option<BrowserAnnotation> {
        let index = self
            .annotations
            .iter()
            .position(|annotation| annotation.id == id)?;
        Some(self.annotations.remove(index))
    }

    pub fn clear(&mut self, page: Option<&PageIdentity>) -> Vec<BrowserAnnotation> {
        let (removed, kept) = std::mem::take(&mut self.annotations)
            .into_iter()
            .partition(|annotation| page.is_none_or(|page| annotation.page == *page));
        self.annotations = kept;
        removed
    }

    pub fn set_resolution(&mut self, id: &str, resolution: Resolution) -> Result<bool, RuleError> {
        if !valid_resolution(&resolution) {
            return Err(RuleError::InvalidRecord {
                id: id.to_string(),
                reason: "the resolution's rect is out of bounds, or set while not resolved"
                    .to_string(),
            });
        }
        let Some(annotation) = self
            .annotations
            .iter_mut()
            .find(|annotation| annotation.id == id)
        else {
            return Ok(false);
        };
        if annotation.resolution == resolution {
            return Ok(false);
        }
        annotation.resolution = resolution;
        Ok(true)
    }

    pub fn update_anchors(&mut self, updates: &[AnchorUpdate]) -> Result<usize, RuleError> {
        let mut next = self.clone();
        let mut changed = 0;
        for update in updates {
            if next.set_resolution(&update.id, update.resolution)? {
                changed += 1;
            }
        }
        *self = next;
        Ok(changed)
    }

    pub fn validate(&self) -> Result<(), RuleError> {
        if self.next_number == 0 {
            return Err(RuleError::InvalidFile {
                reason: "next_number must be at least 1".to_string(),
            });
        }
        let mut ids = HashSet::new();
        let mut numbers = HashSet::new();
        let mut clients = HashSet::new();
        let mut assets = HashSet::new();
        for annotation in &self.annotations {
            let invalid = |reason: &str| RuleError::InvalidRecord {
                id: annotation.id.clone(),
                reason: reason.to_string(),
            };
            record_problem(annotation).map_or(Ok(()), |reason| Err(invalid(reason)))?;
            if annotation.number >= self.next_number {
                return Err(invalid("its number is not below next_number"));
            }
            if !ids.insert(annotation.id.as_str()) {
                return Err(invalid("its id is used twice"));
            }
            if !numbers.insert(annotation.number) {
                return Err(invalid("its number is used twice"));
            }
            if !clients.insert(annotation.client_id.as_str()) {
                return Err(invalid("its client_id is used twice"));
            }
            if let Some(asset) = annotation.image.asset_id() {
                if !assets.insert(asset) {
                    return Err(invalid("its asset is used twice"));
                }
            }
        }
        Ok(())
    }

    pub fn checked(self) -> Result<Self, RuleError> {
        self.validate()?;
        Ok(self)
    }
}

pub fn is_annotation_id(value: &str) -> bool {
    !value.starts_with(ASSET_ID_PREFIX) && host_id(value, ANNOTATION_ID_PREFIX)
}

fn host_id(value: &str, prefix: &str) -> bool {
    value.strip_prefix(prefix).is_some_and(|hex| {
        (16..=32).contains(&hex.len())
            && hex
                .bytes()
                .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
    })
}

fn bounded(value: &str, max: usize) -> bool {
    value.len() <= max && !value.contains('\0')
}

fn optional(value: Option<&str>, max: usize) -> bool {
    value.is_none_or(|value| bounded(value, max))
}

fn coordinate(value: f64) -> bool {
    value.is_finite() && value.abs() <= MAX_COORDINATE
}

fn extent(value: f64) -> bool {
    value.is_finite() && (0.0..=MAX_COORDINATE).contains(&value)
}

fn scale(value: f64) -> bool {
    value.is_finite() && value > 0.0 && value <= MAX_SCALE
}

fn rect(value: &Rect) -> bool {
    coordinate(value.left) && coordinate(value.top) && extent(value.width) && extent(value.height)
}

fn chain(values: &[String]) -> bool {
    values.len() <= MAX_CHAIN
        && values
            .iter()
            .all(|value| !value.is_empty() && bounded(value, MAX_STRING_BYTES))
}

fn valid_resolution(value: &Resolution) -> bool {
    value.current_rect.as_ref().is_none_or(rect)
        && (value.status == ResolutionStatus::Resolved || value.current_rect.is_none())
}

fn valid_locator(locator: &Locator) -> bool {
    !locator.selector.is_empty()
        && bounded(&locator.selector, MAX_STRING_BYTES)
        && chain(&locator.frame_chain)
        && chain(&locator.shadow_chain)
        && bounded(&locator.fingerprint, MAX_STRING_BYTES)
}

fn valid_page(page: &PageIdentity) -> bool {
    bounded(&page.origin, MAX_URL_BYTES)
        && !page.origin.chars().any(char::is_whitespace)
        && bounded(&page.path, MAX_URL_BYTES)
        && optional(page.query.as_deref(), MAX_URL_BYTES)
        && optional(page.hash_route.as_deref(), MAX_URL_BYTES)
}

fn valid_geometry(geometry: &CapturedGeometry) -> bool {
    rect(&geometry.rect)
        && extent(geometry.viewport.width)
        && extent(geometry.viewport.height)
        && coordinate(geometry.scroll.x)
        && coordinate(geometry.scroll.y)
        && scale(geometry.device_scale)
        && scale(geometry.zoom)
}

fn valid_image(image: &ImageEvidence) -> bool {
    match image {
        ImageEvidence::None => true,
        ImageEvidence::Unavailable { reason } => {
            !reason.is_empty() && bounded(reason, MAX_STRING_BYTES)
        }
        ImageEvidence::Captured { capture, .. } => capture.as_ref().is_none_or(|capture| {
            rect(&capture.crop)
                && capture.crop.left >= 0.0
                && capture.crop.top >= 0.0
                && rect(&capture.marker)
                && scale(capture.scale)
                && bounded(&capture.captured_at, MAX_STRING_BYTES)
        }),
    }
}

fn record_problem(annotation: &BrowserAnnotation) -> Option<&'static str> {
    let checks: [(bool, &'static str); 12] = [
        (
            is_annotation_id(&annotation.id),
            "its id is not `ba-` and 16 to 32 hex digits",
        ),
        (annotation.number > 0, "its number is 0"),
        (
            !annotation.client_id.is_empty() && bounded(&annotation.client_id, 256),
            "its client_id is empty or over 256 bytes",
        ),
        (
            bounded(&annotation.created_at, 128) && bounded(&annotation.author, 256),
            "its created_at or author is too long",
        ),
        (
            bounded(&annotation.text, MAX_NOTE_BYTES),
            "its note is over 8 KiB",
        ),
        (valid_page(&annotation.page), "its page is out of bounds"),
        (
            (annotation.target.kind == TargetKind::Element) == annotation.locator.is_some(),
            "an element needs a locator and a region has none",
        ),
        (
            annotation.locator.as_ref().is_none_or(valid_locator),
            "its locator is out of bounds",
        ),
        (
            optional(annotation.target.description.as_deref(), MAX_STRING_BYTES),
            "its target description is over 4 KiB",
        ),
        (
            valid_geometry(&annotation.captured),
            "its captured geometry is out of bounds",
        ),
        (
            optional(annotation.dom_context.as_deref(), MAX_DOM_CONTEXT_BYTES)
                && valid_resolution(&annotation.resolution),
            "its DOM context is over 24 KiB, or its resolution is out of bounds",
        ),
        (
            valid_image(&annotation.image),
            "its image evidence is out of bounds",
        ),
    ];
    checks
        .into_iter()
        .find(|(ok, _)| !ok)
        .map(|(_, reason)| reason)
}

#[derive(Clone, Debug, PartialEq)]
pub struct LegacyUiAnnotation {
    pub id: String,
    pub url: String,
    pub selector: Option<String>,
    pub bbox: [f64; 4],
    pub viewport: [u32; 2],
    pub text: String,
    pub timestamp: String,
    pub author: String,
    pub stale: bool,
    pub element_context: Option<String>,
    pub dom_context: Option<serde_json::Value>,
}

pub const CUT_ON_IMPORT: &str = " … [cut on import]";
pub const V1_FILE: &str = "ui-annotations.json";

fn no_nul(value: String) -> String {
    if value.contains('\0') {
        value.replace('\0', "")
    } else {
        value
    }
}

fn cut(value: String, max: usize) -> String {
    let value = no_nul(value);
    if value.len() <= max {
        return value;
    }
    let mut end = max.saturating_sub(CUT_ON_IMPORT.len());
    while !value.is_char_boundary(end) {
        end -= 1;
    }
    let mut out = value.get(..end).unwrap_or_default().to_string();
    out.push_str(CUT_ON_IMPORT);
    out
}

fn truncate(value: String, max: usize) -> String {
    let value = no_nul(value);
    if value.len() <= max {
        return value;
    }
    let mut end = max;
    while !value.is_char_boundary(end) {
        end -= 1;
    }
    value.get(..end).unwrap_or_default().to_string()
}

fn kept(value: Option<String>, max: usize) -> Option<String> {
    value
        .map(no_nul)
        .filter(|value| !value.is_empty() && value.len() <= max)
}

fn clamp_coordinate(value: f64) -> f64 {
    if value.is_finite() {
        value.clamp(-MAX_COORDINATE, MAX_COORDINATE)
    } else {
        0.0
    }
}

fn clamp_extent(value: f64) -> f64 {
    if value.is_finite() {
        value.clamp(0.0, MAX_COORDINATE)
    } else {
        0.0
    }
}

fn legacy_page(url: &str) -> PageIdentity {
    let page = PageIdentity::from_url(&no_nul(url.to_string()));
    PageIdentity {
        origin: truncate(
            page.origin.chars().filter(|c| !c.is_whitespace()).collect(),
            MAX_URL_BYTES,
        ),
        path: cut(page.path, MAX_URL_BYTES),
        query: page.query.map(|query| cut(query, MAX_URL_BYTES)),
        hash_route: page.hash_route.map(|hash| cut(hash, MAX_URL_BYTES)),
    }
}

pub fn from_legacy(legacy: LegacyUiAnnotation, image: ImageEvidence) -> NewBrowserAnnotation {
    let locator = kept(legacy.selector, MAX_STRING_BYTES).map(|selector| Locator {
        selector,
        frame_chain: Vec::new(),
        shadow_chain: Vec::new(),
        fingerprint: String::new(),
    });
    let kind = if locator.is_some() {
        TargetKind::Element
    } else {
        TargetKind::Region
    };
    let [left, top, width, height] = legacy.bbox;
    let created_at = match legacy.timestamp.parse::<u64>() {
        Ok(secs) => crate::clock::format_rfc3339_utc(secs),
        Err(_) => cut(legacy.timestamp, 128),
    };
    NewBrowserAnnotation {
        client_id: no_nul(legacy.id),
        created_at,
        author: cut(legacy.author, 256),
        text: cut(legacy.text, MAX_NOTE_BYTES),
        page: legacy_page(&legacy.url),
        locator,
        target: TargetDescription {
            kind,
            description: kept(legacy.element_context, MAX_STRING_BYTES),
            limitation: None,
        },
        captured: CapturedGeometry {
            rect: Rect {
                left: clamp_coordinate(left),
                top: clamp_coordinate(top),
                width: clamp_extent(width),
                height: clamp_extent(height),
            },
            viewport: Size {
                width: clamp_extent(f64::from(legacy.viewport[0])),
                height: clamp_extent(f64::from(legacy.viewport[1])),
            },
            scroll: Point { x: 0.0, y: 0.0 },
            device_scale: 1.0,
            zoom: 1.0,
        },
        dom_context: kept(
            legacy
                .dom_context
                .filter(|value| !value.is_null())
                .map(|value| value.to_string()),
            MAX_DOM_CONTEXT_BYTES,
        ),
        resolution: Resolution {
            status: if legacy.stale {
                ResolutionStatus::Missing
            } else {
                ResolutionStatus::Resolved
            },
            current_rect: None,
        },
        image,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LegacyImportError {
    pub v1_id: String,
    pub reason: String,
}

impl std::fmt::Display for LegacyImportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.v1_id.is_empty() {
            write!(f, "{V1_FILE} cannot be imported: {}", self.reason)
        } else {
            write!(
                f,
                "{V1_FILE} record `{}` cannot be imported: {}",
                self.v1_id, self.reason
            )
        }
    }
}

impl std::error::Error for LegacyImportError {}

fn free_client_id(taken: &HashSet<String>, wanted: &str, number: u32) -> String {
    let fits = !wanted.is_empty() && wanted.len() <= 256;
    if fits && !taken.contains(wanted) {
        return wanted.to_string();
    }
    let mut suffix = 0_u32;
    loop {
        let candidate = if suffix == 0 {
            format!("ui-v1-{number}")
        } else {
            format!("ui-v1-{number}-{suffix}")
        };
        if !taken.contains(&candidate) {
            return candidate;
        }
        suffix += 1;
    }
}

pub fn import_legacy(
    records: Vec<(LegacyUiAnnotation, ImageEvidence)>,
    mut next_id: impl FnMut() -> String,
) -> Result<BrowserAnnotations, LegacyImportError> {
    let mut file = BrowserAnnotations::default();
    let mut taken = HashSet::new();
    for (legacy, image) in records {
        let v1_id = cut(legacy.id.clone(), 128);
        let failed = |reason: &str| LegacyImportError {
            v1_id: v1_id.clone(),
            reason: reason.to_string(),
        };
        let number = file.next_number;
        let new = from_legacy(legacy, image);
        let client_id = free_client_id(&taken, &new.client_id, number);
        let row = BrowserAnnotation {
            id: next_id(),
            number,
            client_id,
            created_at: new.created_at,
            author: new.author,
            text: new.text,
            page: new.page,
            locator: new.locator,
            target: new.target,
            captured: new.captured,
            dom_context: new.dom_context,
            resolution: new.resolution,
            image: new.image,
        };
        if let Some(reason) = record_problem(&row) {
            return Err(failed(reason));
        }
        file.next_number = number
            .checked_add(1)
            .ok_or_else(|| failed("the numbers are exhausted"))?;
        taken.insert(row.client_id.clone());
        file.annotations.push(row);
    }
    file.validate().map_err(|error| LegacyImportError {
        v1_id: String::new(),
        reason: error.to_string(),
    })?;
    Ok(file)
}

#[cfg(test)]
mod tests;
