use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum RepoSetupStatus {
    #[default]
    Checking,
    Unavailable,
    NeverSetUp,
    Stale,
    Current,
    Running,
    Done,
    Failed,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct RepoSetup {
    pub root: String,
    pub status: RepoSetupStatus,
    pub reason: Option<String>,
    pub detail: Option<String>,
    pub offer: bool,
    pub plan: Option<RepoSetupPlan>,
    pub task_id: Option<String>,
    pub summary: Option<RepoSetupSummary>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct RepoSetupPlan {
    pub repo: String,
    pub default_branch: String,
    pub commit: String,
    pub agent_calls: u32,
    pub instruction_files: Vec<String>,
    pub left_out: Vec<String>,
    pub added: Vec<String>,
    pub changed: Vec<String>,
    pub removed: Vec<String>,
    pub unchanged: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct RepoSetupSummary {
    pub languages: Vec<String>,
    pub frameworks: Vec<String>,
    pub build_commands: Vec<String>,
    pub test_commands: Vec<String>,
    pub instruction_files: Vec<String>,
    pub memory: Vec<RepoSetupMemory>,
    pub rules_key: String,
    pub risk_default: Option<String>,
    pub risk_rules: Vec<RepoSetupRiskRule>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct RepoSetupMemory {
    pub file: String,
    pub rule_key: String,
    pub text: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct RepoSetupRiskRule {
    pub pattern: String,
    pub tier: String,
    pub label: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
pub struct RepoSetupSettingsPatch {
    pub stale_threshold_pct: Option<u32>,
    pub suggest_on_instruction_files: Option<bool>,
    pub suggest_on_out_of_date_docs: Option<bool>,
    pub suggest_on_flagged_docs: Option<bool>,
}
