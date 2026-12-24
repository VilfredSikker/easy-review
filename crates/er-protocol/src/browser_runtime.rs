use serde::Serialize;
use ts_rs::TS;

use crate::{PageMessage, TabKey};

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
