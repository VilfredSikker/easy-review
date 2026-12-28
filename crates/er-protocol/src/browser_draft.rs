use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::browser_host::MAX_LOCATOR_CHAIN;
use crate::browser_page::{
    BrowserLimitation, BrowserLocator, BrowserPoint, BrowserRect, BrowserSize, MAX_COORDINATE,
    MAX_DOM_CONTEXT_BYTES, MAX_STRING_BYTES,
};
use crate::PaintedView;

pub const MAX_NOTE_BYTES: usize = 8 * 1024;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct BrowserDraftTarget {
    pub locator: Option<BrowserLocator>,
    pub description: Option<String>,
    pub rect: BrowserRect,
    pub dom_context: Option<String>,
    pub limitation: Option<BrowserLimitation>,
    pub viewport: BrowserSize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub scroll: Option<BrowserPoint>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum BrowserDraftImage {
    #[default]
    None,
    Capturing,
    Captured {
        asset_id: String,
        width: u32,
        height: u32,
    },
    Unavailable {
        reason: String,
    },
    Unsupported,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct BrowserDraftView {
    pub draft: String,
    #[ts(type = "number")]
    pub generation: u64,
    #[ts(type = "number")]
    pub document: u64,
    pub view: PaintedView,
    pub page: String,
    pub target: BrowserDraftTarget,
    pub client_id: String,
    #[serde(default)]
    pub image: BrowserDraftImage,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DraftTargetError {
    StringTooLong,
    ChainTooLong,
    EmptyLocatorPart,
    NulByte,
    BadCoordinate,
}

impl BrowserDraftTarget {
    pub fn validate(&self) -> Result<(), DraftTargetError> {
        let mut strings: Vec<&String> = self.description.iter().collect();
        if let Some(locator) = &self.locator {
            if locator.frame_chain.len() > MAX_LOCATOR_CHAIN
                || locator.shadow_chain.len() > MAX_LOCATOR_CHAIN
            {
                return Err(DraftTargetError::ChainTooLong);
            }
            if locator.selector.is_empty()
                || locator
                    .frame_chain
                    .iter()
                    .chain(&locator.shadow_chain)
                    .any(String::is_empty)
            {
                return Err(DraftTargetError::EmptyLocatorPart);
            }
            strings.extend([&locator.selector, &locator.fingerprint]);
            strings.extend(&locator.frame_chain);
            strings.extend(&locator.shadow_chain);
        }
        if strings.iter().any(|text| text.len() > MAX_STRING_BYTES)
            || self
                .dom_context
                .as_ref()
                .is_some_and(|context| context.len() > MAX_DOM_CONTEXT_BYTES)
        {
            return Err(DraftTargetError::StringTooLong);
        }
        if strings
            .iter()
            .map(|text| text.as_str())
            .chain(self.dom_context.as_deref())
            .any(|text| text.contains('\0'))
        {
            return Err(DraftTargetError::NulByte);
        }
        let rect = &self.rect;
        let scroll = self.scroll.iter().flat_map(|point| [point.x, point.y]);
        let position: Vec<f64> = [rect.left, rect.top].into_iter().chain(scroll).collect();
        let sizes = [
            rect.width,
            rect.height,
            self.viewport.width,
            self.viewport.height,
        ];
        let fits = |value: f64| value.is_finite() && value.abs() <= MAX_COORDINATE;
        if !position.into_iter().all(fits) || !sizes.into_iter().all(|v| fits(v) && v >= 0.0) {
            return Err(DraftTargetError::BadCoordinate);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target() -> BrowserDraftTarget {
        BrowserDraftTarget {
            locator: Some(BrowserLocator {
                selector: "button.save".into(),
                frame_chain: vec!["iframe[title=\"Ledger\"]".into()],
                shadow_chain: Vec::new(),
                fingerprint: "button||Save".into(),
            }),
            description: Some("button \"Save\"".into()),
            rect: BrowserRect {
                left: 10.0,
                top: 20.0,
                width: 80.0,
                height: 24.0,
            },
            dom_context: None,
            limitation: None,
            viewport: BrowserSize {
                width: 1280.0,
                height: 800.0,
            },
            scroll: None,
        }
    }

    #[test]
    fn a_target_within_bounds_is_valid() {
        assert_eq!(target().validate(), Ok(()));
    }

    #[test]
    fn a_target_past_its_bounds_is_refused() {
        let mut long = target();
        long.description = Some("x".repeat(MAX_STRING_BYTES + 1));
        assert_eq!(long.validate(), Err(DraftTargetError::StringTooLong));
        let mut context = target();
        context.dom_context = Some("x".repeat(MAX_DOM_CONTEXT_BYTES + 1));
        assert_eq!(context.validate(), Err(DraftTargetError::StringTooLong));
        let mut chain = target();
        if let Some(locator) = chain.locator.as_mut() {
            locator.shadow_chain = vec!["x".into(); MAX_LOCATOR_CHAIN + 1];
        }
        assert_eq!(chain.validate(), Err(DraftTargetError::ChainTooLong));
        let mut far = target();
        far.rect.left = f64::NAN;
        assert_eq!(far.validate(), Err(DraftTargetError::BadCoordinate));
        let mut negative = target();
        negative.viewport.width = -1.0;
        assert_eq!(negative.validate(), Err(DraftTargetError::BadCoordinate));
    }

    #[test]
    fn a_target_the_store_would_refuse_is_refused_at_open() {
        let mut selector = target();
        if let Some(locator) = selector.locator.as_mut() {
            locator.selector.clear();
        }
        assert_eq!(selector.validate(), Err(DraftTargetError::EmptyLocatorPart));
        let mut frame = target();
        if let Some(locator) = frame.locator.as_mut() {
            locator.frame_chain.push(String::new());
        }
        assert_eq!(frame.validate(), Err(DraftTargetError::EmptyLocatorPart));
        let mut nul = target();
        nul.description = Some("button\0".into());
        assert_eq!(nul.validate(), Err(DraftTargetError::NulByte));
        let mut context = target();
        context.dom_context = Some("{\"a\":\"\0\"}".into());
        assert_eq!(context.validate(), Err(DraftTargetError::NulByte));
    }

    #[test]
    fn a_draft_command_reads_its_wire_literal() {
        let command: crate::Command = serde_json::from_str(
            r#"{"kind":"save_browser_draft","tab":3,"view":{"repo_root":"/r","pr_number":null,"branch":"main","mode":"branch"},"draft":"draft-1","text":"Too tight"}"#,
        )
        .unwrap_or_else(|e| panic!("{e}"));
        assert!(matches!(
            command,
            crate::Command::SaveBrowserDraft { ref draft, ref text, .. }
                if draft == "draft-1" && text == "Too tight"
        ));
        let open: crate::Command = serde_json::from_str(
            r#"{"kind":"open_browser_draft","tab":3,"view":{"repo_root":"/r","pr_number":null,"branch":"main","mode":"branch"},"generation":2,"document":5,"target":{"locator":null,"description":null,"rect":{"left":0,"top":0,"width":5,"height":5},"dom_context":null,"limitation":"cross_origin_frame","viewport":{"width":800,"height":600}}}"#,
        )
        .unwrap_or_else(|e| panic!("{e}"));
        assert!(matches!(
            open,
            crate::Command::OpenBrowserDraft {
                generation: 2,
                document: 5,
                replace: false,
                ..
            }
        ));
    }
}
