use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Risk {
    pub repo: String,
    pub rules: Vec<RiskRule>,
    pub default: RiskTier,
    pub files: Vec<RiskFile>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct RiskRule {
    pub pattern: String,
    pub tier: String,
    pub readable: bool,
    pub label: Option<String>,
    pub source: RiskRuleSource,
    pub file_count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct RiskFile {
    pub path: String,
    pub tier: RiskTier,
    pub rule: Option<MatchedRiskRule>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct MatchedRiskRule {
    pub key: String,
    pub label: Option<String>,
    pub source: RiskRuleSource,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum RiskTier {
    High,
    Med,
    Low,
    Ai,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum RiskRuleSource {
    Project,
    User,
}
