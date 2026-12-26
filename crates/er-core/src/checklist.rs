use crate::artifact::Artifact;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct ErOrder {
    pub version: u32,
    pub diff_hash: String,
    #[serde(default)]
    pub order: Vec<OrderEntry>,
    #[serde(default)]
    pub groups: HashMap<String, OrderGroup>,
}

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct OrderEntry {
    pub path: String,
    #[serde(default)]
    pub reason: String,
    #[serde(default)]
    pub group: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct OrderGroup {
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub color: String,
}
#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct ErChecklist {
    pub version: u32,
    pub diff_hash: String,
    #[serde(default)]
    pub items: Vec<ChecklistItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct ChecklistItem {
    pub id: String,
    pub text: String,
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub checked: bool,
    #[serde(default)]
    pub related_findings: Vec<String>,
    #[serde(default)]
    pub related_files: Vec<String>,
}

impl Artifact for ErOrder {
    const KIND: &'static str = "order";
    const VERSION: u32 = 1;
    const FILE: &'static str = "order.json";
    type Slot = ();

    fn diff_hash(&self) -> Option<&str> {
        Some(&self.diff_hash)
    }
}

impl Artifact for ErChecklist {
    const KIND: &'static str = "checklist";
    const VERSION: u32 = 1;
    const FILE: &'static str = "checklist.json";
    type Slot = ();

    fn diff_hash(&self) -> Option<&str> {
        Some(&self.diff_hash)
    }
}
