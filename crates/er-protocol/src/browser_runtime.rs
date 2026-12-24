use serde::Serialize;
use ts_rs::TS;

use crate::{BrowserRect, PageMessage, TabKey};

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct BrowserRuntimeMessage {
    pub tab: TabKey,
    #[ts(type = "number")]
    pub generation: u64,
    #[ts(type = "number")]
    pub document: u64,
    pub message: RuntimeMessage,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(tag = "source", content = "body", rename_all = "snake_case")]
pub enum RuntimeMessage {
    Page(PageMessage),
    Frame(FrameMessage),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum FrameShortcut {
    BrowserCycle,
    BrowserFullscreen,
    ExportReview,
    DismissOverlay,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct FrameTarget {
    pub selector: Option<String>,
    pub rect: Option<BrowserRect>,
    pub element_context: Option<String>,
    pub dom_context_json: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct FrameReanchor {
    pub id: String,
    pub fresh: bool,
    pub new_box: Option<[f64; 4]>,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FrameMessage {
    Ready {
        href: String,
    },
    Location {
        href: String,
    },
    AnnotateOff,
    AnnotateModeAck {
        active: bool,
    },
    Shortcut {
        shortcut: FrameShortcut,
    },
    Hover {
        target: FrameTarget,
    },
    Click {
        target: FrameTarget,
    },
    ComposerCancel,
    ComposerSubmit {
        text: String,
        #[serde(rename = "box")]
        bbox: [f64; 4],
        viewport: [f64; 2],
        selector: Option<String>,
        element_context: Option<String>,
        dom_context_json: Option<String>,
    },
    PinDelete {
        id: String,
    },
    QueryRectResult {
        id: String,
        rect: Option<BrowserRect>,
    },
    ReanchorResult {
        results: Vec<FrameReanchor>,
    },
}

impl FrameMessage {
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Ready { .. } => "ready",
            Self::Location { .. } => "location",
            Self::AnnotateOff => "annotate_off",
            Self::AnnotateModeAck { .. } => "annotate_mode_ack",
            Self::Shortcut { .. } => "shortcut",
            Self::Hover { .. } => "hover",
            Self::Click { .. } => "click",
            Self::ComposerCancel => "composer_cancel",
            Self::ComposerSubmit { .. } => "composer_submit",
            Self::PinDelete { .. } => "pin_delete",
            Self::QueryRectResult { .. } => "query_rect_result",
            Self::ReanchorResult { .. } => "reanchor_result",
        }
    }
}

impl PageMessage {
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Hello { .. } => "hello",
            Self::Ready { .. } => "ready",
            Self::Location { .. } => "location",
            Self::Hover { .. } => "hover",
            Self::Select { .. } => "select",
            Self::RegionSelect { .. } => "region_select",
            Self::AnchorUpdate { .. } => "anchor_update",
            Self::ExitAnnotate { .. } => "exit_annotate",
            Self::CaptureReady { .. } => "capture_ready",
            Self::LegacyComposerSubmit { .. } => "legacy_composer_submit",
        }
    }

    pub fn doc(&self) -> &str {
        match self {
            Self::Hello { doc, .. }
            | Self::Ready { doc, .. }
            | Self::Location { doc, .. }
            | Self::Hover { doc, .. }
            | Self::Select { doc, .. }
            | Self::RegionSelect { doc, .. }
            | Self::AnchorUpdate { doc, .. }
            | Self::ExitAnnotate { doc, .. }
            | Self::CaptureReady { doc, .. }
            | Self::LegacyComposerSubmit { doc, .. } => doc,
        }
    }
}
