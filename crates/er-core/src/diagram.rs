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
