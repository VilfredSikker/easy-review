use crate::artifact::Artifact;
use crate::pr_open_entry::{PrOpenCacheEntry, PrOpenCacheKey};

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct PersistedPrOpenFile {
    pub entries: Vec<PersistedPrOpenEntry>,
}

impl schemars::JsonSchema for PersistedPrOpenFile {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "PersistedPrOpenFile".into()
    }

    fn json_schema(_generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({"type": "object"})
    }
}

impl Artifact for PersistedPrOpenFile {
    const KIND: &'static str = "pr-open-cache";
    const VERSION: u32 = 1;
    const FILE: &'static str = "pr-open-cache.json";
    type Slot = ();
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct PersistedPrOpenEntry {
    pub key: PrOpenCacheKey,
    pub entry: PrOpenCacheEntry,
}
