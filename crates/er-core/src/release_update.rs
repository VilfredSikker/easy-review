use serde::{Deserialize, Serialize};

use crate::artifact::Artifact;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct LatestRelease {
    pub tag: String,
    pub html_url: String,
}

impl LatestRelease {
    pub fn version(&self) -> &str {
        self.tag.trim().trim_start_matches('v')
    }

    pub fn asset_url(&self, asset: &str) -> String {
        format!(
            "https://github.com/VilfredSikker/easy-review/releases/download/{}/{}",
            self.tag, asset
        )
    }
}

#[derive(Debug, Serialize, Deserialize, schemars::JsonSchema)]
pub struct CheckCache {
    pub checked_at_unix: u64,
    pub release: LatestRelease,
}

impl Artifact for CheckCache {
    const KIND: &'static str = "update-check";
    const VERSION: u32 = 1;
    const FILE: &'static str = "update-check.json";
    type Slot = ();
}
