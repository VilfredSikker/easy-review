use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::browser_page::{
    BrowserLocator, BrowserPoint, BrowserRect, ENVELOPE_VERSION, MAX_COLLECTION_ITEMS,
    MAX_COORDINATE, MAX_STRING_BYTES,
};

pub const MAX_LOCATOR_CHAIN: usize = 32;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct BrowserMarker {
    pub id: String,
    pub number: u32,
    pub locator: BrowserLocator,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct MarkersPayload {
    pub items: Vec<BrowserMarker>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct EmptyPayload {}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct ScrollToMarkerPayload {
    pub id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct PrepareCapturePayload {
    pub req: String,
    pub number: u32,
    pub locator: Option<BrowserLocator>,
    pub rect: BrowserRect,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub scroll: Option<BrowserPoint>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct ClearCapturePayload {
    pub req: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum HostMessage {
    Markers {
        v: u8,
        doc: String,
        payload: MarkersPayload,
    },
    Reanchor {
        v: u8,
        payload: EmptyPayload,
    },
    SelectionCleared {
        v: u8,
        payload: EmptyPayload,
    },
    ScrollToMarker {
        v: u8,
        doc: String,
        payload: ScrollToMarkerPayload,
    },
    PrepareCapture {
        v: u8,
        doc: String,
        payload: PrepareCapturePayload,
    },
    ClearCapture {
        v: u8,
        payload: ClearCapturePayload,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostMessageError {
    UnsupportedVersion,
    TooManyItems,
    StringTooLong,
    ChainTooLong,
    ZeroNumber,
    DuplicateId,
    BadCoordinate,
}

impl HostMessage {
    pub fn markers(doc: impl Into<String>, items: Vec<BrowserMarker>) -> Self {
        Self::Markers {
            v: ENVELOPE_VERSION,
            doc: doc.into(),
            payload: MarkersPayload { items },
        }
    }

    pub fn reanchor() -> Self {
        Self::Reanchor {
            v: ENVELOPE_VERSION,
            payload: EmptyPayload {},
        }
    }

    pub fn selection_cleared() -> Self {
        Self::SelectionCleared {
            v: ENVELOPE_VERSION,
            payload: EmptyPayload {},
        }
    }

    pub fn scroll_to_marker(doc: impl Into<String>, id: impl Into<String>) -> Self {
        Self::ScrollToMarker {
            v: ENVELOPE_VERSION,
            doc: doc.into(),
            payload: ScrollToMarkerPayload { id: id.into() },
        }
    }

    pub fn prepare_capture(
        doc: impl Into<String>,
        req: impl Into<String>,
        number: u32,
        locator: Option<BrowserLocator>,
        rect: BrowserRect,
        scroll: Option<BrowserPoint>,
    ) -> Self {
        Self::PrepareCapture {
            v: ENVELOPE_VERSION,
            doc: doc.into(),
            payload: PrepareCapturePayload {
                req: req.into(),
                number,
                locator,
                rect,
                scroll,
            },
        }
    }

    pub fn clear_capture(req: impl Into<String>) -> Self {
        Self::ClearCapture {
            v: ENVELOPE_VERSION,
            payload: ClearCapturePayload { req: req.into() },
        }
    }

    pub fn drives_capture(&self) -> bool {
        matches!(
            self,
            Self::PrepareCapture { .. } | Self::ClearCapture { .. }
        )
    }

    pub fn names_page_content(&self) -> bool {
        matches!(self, Self::Markers { .. })
    }

    pub fn document(&self) -> Option<&str> {
        match self {
            Self::Markers { doc, .. }
            | Self::ScrollToMarker { doc, .. }
            | Self::PrepareCapture { doc, .. } => Some(doc),
            Self::Reanchor { .. } | Self::SelectionCleared { .. } | Self::ClearCapture { .. } => {
                None
            }
        }
    }

    pub fn validate(&self) -> Result<(), HostMessageError> {
        let (Self::Markers { v, .. }
        | Self::Reanchor { v, .. }
        | Self::SelectionCleared { v, .. }
        | Self::ScrollToMarker { v, .. }
        | Self::PrepareCapture { v, .. }
        | Self::ClearCapture { v, .. }) = self;
        if *v != ENVELOPE_VERSION {
            return Err(HostMessageError::UnsupportedVersion);
        }
        if let Self::PrepareCapture { doc, payload, .. } = self {
            if payload.number == 0 {
                return Err(HostMessageError::ZeroNumber);
            }
            if doc.len() > MAX_STRING_BYTES || payload.req.len() > MAX_STRING_BYTES {
                return Err(HostMessageError::StringTooLong);
            }
            let rect = &payload.rect;
            let fits = |value: f64| value.is_finite() && value.abs() <= MAX_COORDINATE;
            let scroll = payload.scroll.iter().flat_map(|point| [point.x, point.y]);
            if ![rect.left, rect.top].into_iter().chain(scroll).all(fits)
                || ![rect.width, rect.height]
                    .into_iter()
                    .all(|value| fits(value) && value >= 0.0)
            {
                return Err(HostMessageError::BadCoordinate);
            }
            return payload.locator.as_ref().map_or(Ok(()), check_locator);
        }
        if let Self::ClearCapture { payload, .. } = self {
            return if payload.req.len() > MAX_STRING_BYTES {
                Err(HostMessageError::StringTooLong)
            } else {
                Ok(())
            };
        }
        if let Self::ScrollToMarker { doc, payload, .. } = self {
            return if doc.len() > MAX_STRING_BYTES || payload.id.len() > MAX_STRING_BYTES {
                Err(HostMessageError::StringTooLong)
            } else {
                Ok(())
            };
        }
        let Self::Markers { doc, payload, .. } = self else {
            return Ok(());
        };
        if doc.len() > MAX_STRING_BYTES {
            return Err(HostMessageError::StringTooLong);
        }
        if payload.items.len() > MAX_COLLECTION_ITEMS {
            return Err(HostMessageError::TooManyItems);
        }
        let mut ids = std::collections::HashSet::new();
        for item in &payload.items {
            if item.number == 0 {
                return Err(HostMessageError::ZeroNumber);
            }
            if !ids.insert(item.id.as_str()) {
                return Err(HostMessageError::DuplicateId);
            }
            if item.id.len() > MAX_STRING_BYTES {
                return Err(HostMessageError::StringTooLong);
            }
            check_locator(&item.locator)?;
        }
        Ok(())
    }
}

fn check_locator(locator: &BrowserLocator) -> Result<(), HostMessageError> {
    if locator.frame_chain.len() > MAX_LOCATOR_CHAIN
        || locator.shadow_chain.len() > MAX_LOCATOR_CHAIN
    {
        return Err(HostMessageError::ChainTooLong);
    }
    let strings = [&locator.selector, &locator.fingerprint]
        .into_iter()
        .chain(&locator.frame_chain)
        .chain(&locator.shadow_chain);
    if strings
        .into_iter()
        .any(|text| text.len() > MAX_STRING_BYTES)
    {
        return Err(HostMessageError::StringTooLong);
    }
    Ok(())
}
