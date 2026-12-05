use crate::artifact::Artifact;
use crate::slot::DiagramId;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct ErDiagram {
    pub version: u32,
    pub diff_hash: String,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub prompt: String,
    pub mermaid: String,
    #[serde(default)]
    pub id: String,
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
