use crate::artifact::Artifact;
use crate::slot::DiagramId;
use serde::{Deserialize, Serialize};

pub const DIAGRAM_KIND_MENTAL_MODEL: &str = "mental-model";
pub const DIAGRAM_KIND_SUBSYSTEMS: &str = "subsystems";
pub const DIAGRAM_KIND_FLOWS: &str = "flows";
pub const DIAGRAM_KIND_CUSTOM: &str = "custom";
pub const DIAGRAM_JSON_BEGIN: &str = "---DIAGRAM_JSON---";
pub const DIAGRAM_JSON_END: &str = "---END_DIAGRAM_JSON---";

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
#[schemars(description = "One AI-generated mermaid diagram of a diff.")]
pub struct ErDiagram {
    pub version: u32,
    pub diff_hash: String,
    #[serde(default)]
    pub created_at: String,
    #[schemars(description = "`mental-model` | `subsystems` | `flows` | `custom`.")]
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub title: String,
    #[schemars(
        description = "User-supplied prompt for `custom` diagrams (empty for presets). Kept so\na custom diagram can be regenerated with the same intent."
    )]
    #[serde(default)]
    pub prompt: String,
    #[schemars(description = "Mermaid diagram source (bare source — no ``` fences).")]
    pub mermaid: String,
    #[schemars(
        description = "File-stem id (`diagrams/<id>.json`); assigned by the loader from the\nfilename, not trusted from the file body."
    )]
    #[serde(default)]
    pub id: String,
    #[schemars(
        description = "Runtime-only staleness flag, set by the loader when the diagram's\n`diff_hash` no longer matches the current diff."
    )]
    #[serde(skip)]
    pub stale: bool,
}

impl Artifact for ErDiagram {
    const KIND: &'static str = "diagram";
    const VERSION: u32 = 1;
    const FILE: &'static str = "diagrams/{slot}.json";
    type Slot = DiagramId;

    fn diff_hash(&self) -> Option<&str> {
        Some(&self.diff_hash)
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct DiagramPresetInfo {
    pub kind: String,
    pub label: String,
    pub description: String,
}

pub fn diagram_presets() -> Vec<DiagramPresetInfo> {
    vec![
        DiagramPresetInfo {
            kind: DIAGRAM_KIND_MENTAL_MODEL.to_string(),
            label: "Mental model".to_string(),
            description: "High-level map of the areas this diff touches and how they relate"
                .to_string(),
        },
        DiagramPresetInfo {
            kind: DIAGRAM_KIND_SUBSYSTEMS.to_string(),
            label: "Subsystems".to_string(),
            description: "Changed files grouped by subsystem, with interactions".to_string(),
        },
        DiagramPresetInfo {
            kind: DIAGRAM_KIND_FLOWS.to_string(),
            label: "Flows".to_string(),
            description: "Runtime flow through the changed code for the main scenarios".to_string(),
        },
    ]
}

pub fn diagram_kind_label(kind: &str) -> &'static str {
    match kind {
        DIAGRAM_KIND_MENTAL_MODEL => "Mental model",
        DIAGRAM_KIND_SUBSYSTEMS => "Subsystems",
        DIAGRAM_KIND_FLOWS => "Flows",
        DIAGRAM_KIND_CUSTOM => "Custom",
        _ => "Diagram",
    }
}

pub fn is_valid_diagram_kind(kind: &str) -> bool {
    matches!(
        kind,
        DIAGRAM_KIND_MENTAL_MODEL
            | DIAGRAM_KIND_SUBSYSTEMS
            | DIAGRAM_KIND_FLOWS
            | DIAGRAM_KIND_CUSTOM
    )
}

pub fn diagram_task_kind(kind: &str) -> String {
    format!("diagram:{kind}")
}

pub fn is_safe_diagram_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 120
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diagram_presets_are_valid_kinds_in_display_order() {
        let presets = diagram_presets();
        let kinds: Vec<&str> = presets.iter().map(|p| p.kind.as_str()).collect();
        assert_eq!(
            kinds,
            vec![
                DIAGRAM_KIND_MENTAL_MODEL,
                DIAGRAM_KIND_SUBSYSTEMS,
                DIAGRAM_KIND_FLOWS
            ]
        );
        assert!(presets.iter().all(|p| is_valid_diagram_kind(&p.kind)));
        assert!(!is_valid_diagram_kind("not-a-kind"));
        assert!(is_valid_diagram_kind(DIAGRAM_KIND_CUSTOM));
    }
}
