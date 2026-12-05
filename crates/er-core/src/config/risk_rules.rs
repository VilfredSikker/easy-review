use crate::artifact::Artifact;
use crate::risk_rules::RiskRuleTable;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[schemars(
    description = "The importance job's committed rule table for one repo.\n\nScoped to `repos/<repo>`, so a repository holds one generated table across\nits branches and views. The user's `[risk.<repo>]` entries stay in\n`config.toml` and win over this table for any key they name."
)]
pub struct RiskRulesArtifact {
    #[schemars(
        description = "The repo key this table is for; a load whose key differs treats the\nartifact as absent rather than applying it to the wrong repo."
    )]
    pub repo: String,
    pub table: RiskRuleTable,
}

impl Artifact for RiskRulesArtifact {
    const KIND: &'static str = "risk-rules";
    const VERSION: u32 = 1;
    const FILE: &'static str = "risk-rules.json";
    type Slot = ();
}

pub fn merged_table(
    artifact: Option<RiskRuleTable>,
    config: Option<RiskRuleTable>,
) -> RiskRuleTable {
    let mut merged = artifact.unwrap_or_default();
    if let Some(config) = config {
        if config.default.is_some() {
            merged.default = config.default;
        }
        merged.rules.extend(config.rules);
    }
    merged
}
