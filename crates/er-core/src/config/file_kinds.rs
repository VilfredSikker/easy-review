use crate::file_kinds::FileKindRepoConfig;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct FileKindsConfig {
    #[serde(flatten)]
    pub items: BTreeMap<String, FileKindRepoConfig>,
}

impl FileKindsConfig {
    pub fn repo(&self, repo: &str) -> Option<&FileKindRepoConfig> {
        self.items.get(repo)
    }
}
