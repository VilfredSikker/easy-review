use crate::artifact::Artifact;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SetupDismissal {
    pub repo: String,
    pub dismissed_at: String,
}

impl Artifact for SetupDismissal {
    const KIND: &'static str = "setup-dismissal";
    const VERSION: u32 = 1;
    const FILE: &'static str = "setup-dismissal.json";
    type Slot = ();
}
