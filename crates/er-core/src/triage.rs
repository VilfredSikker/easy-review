use crate::artifact::Artifact;
use crate::review::{lenient_risk_level, RiskLevel};

#[derive(
    Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "lowercase")]
pub enum TriageVerdictPrimary {
    #[default]
    General,
    Expert,
    Arena,
    Professor,
    Skip,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
pub struct TriageReview {
    pub version: u32,
    pub diff_hash: String,
    #[serde(default)]
    pub diff_scope: String,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub first_impression: String,
    #[serde(default)]
    pub diff_stats: TriageDiffStats,
    #[serde(default)]
    pub verdict: TriageVerdict,
    #[serde(default)]
    pub priority_files: Vec<TriagePriorityFile>,
    #[serde(default, deserialize_with = "lenient_reach")]
    pub reach: TriageReach,
    #[serde(default, deserialize_with = "lenient_sensitive")]
    pub sensitive: TriageSensitive,
}

impl Artifact for TriageReview {
    const KIND: &'static str = "triage";
    const VERSION: u32 = 1;
    const FILE: &'static str = "triage.json";
    type Slot = ();

    fn diff_hash(&self) -> Option<&str> {
        Some(&self.diff_hash)
    }
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
pub struct TriageSensitive {
    #[serde(default)]
    pub reasons: Vec<TriageSensitiveReason>,
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
pub struct TriageSensitiveReason {
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub evidence: String,
    #[serde(default)]
    pub note: String,
}

impl TriageSensitive {
    pub fn is_flagged(&self) -> bool {
        self.reasons
            .iter()
            .any(|reason| !reason.evidence.trim().is_empty())
    }
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
pub struct TriageDiffStats {
    #[serde(default)]
    pub files_changed: u32,
    #[serde(default, deserialize_with = "lenient_risk_level")]
    pub approx_risk: RiskLevel,
    #[serde(default)]
    pub domains: Vec<String>,
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
pub struct TriageVerdict {
    #[serde(default)]
    pub primary: TriageVerdictPrimary,
    #[serde(default)]
    pub experts: Vec<String>,
    #[serde(default)]
    pub rationale: String,
    #[serde(default)]
    pub confidence: String,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
pub struct TriagePriorityFile {
    pub path: String,
    #[serde(default)]
    pub reason: String,
    #[serde(default, deserialize_with = "lenient_risk_level")]
    pub risk: RiskLevel,
}

#[derive(
    Debug,
    Clone,
    Copy,
    Default,
    PartialEq,
    Eq,
    serde::Serialize,
    serde::Deserialize,
    schemars::JsonSchema,
)]
#[serde(rename_all = "lowercase")]
pub enum ReachLevel {
    Isolated,
    Contained,
    Broad,
    #[default]
    Unknown,
}

impl ReachLevel {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Isolated => "isolated",
            Self::Contained => "contained",
            Self::Broad => "broad",
            Self::Unknown => "unknown",
        }
    }
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
pub struct TriageReach {
    #[serde(default, deserialize_with = "lenient_reach_level")]
    pub level: ReachLevel,
    #[serde(default)]
    pub reason: String,
    #[serde(default)]
    pub touch_points: Vec<String>,
    #[serde(default)]
    pub guard: Option<TriageGuard>,
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
pub struct TriageGuard {
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub evidence: String,
}

impl TriageGuard {
    pub fn is_evidenced(&self) -> bool {
        !self.evidence.trim().is_empty()
    }
}

fn lenient_reach_level<'de, D>(deserializer: D) -> Result<ReachLevel, D::Error>
where
    D: serde::Deserializer<'de>,
{
    use serde::Deserialize as _;
    let value = Option::<serde_json::Value>::deserialize(deserializer)?;
    Ok(value
        .and_then(|v| serde_json::from_value::<ReachLevel>(v).ok())
        .unwrap_or_default())
}

fn lenient_reach<'de, D>(deserializer: D) -> Result<TriageReach, D::Error>
where
    D: serde::Deserializer<'de>,
{
    use serde::Deserialize as _;
    let value = Option::<serde_json::Value>::deserialize(deserializer)?;
    Ok(value
        .and_then(|v| serde_json::from_value::<TriageReach>(v).ok())
        .unwrap_or_default())
}

fn lenient_sensitive<'de, D>(deserializer: D) -> Result<TriageSensitive, D::Error>
where
    D: serde::Deserializer<'de>,
{
    use serde::Deserialize as _;
    let value = Option::<serde_json::Value>::deserialize(deserializer)?;
    Ok(value
        .and_then(|v| serde_json::from_value::<TriageSensitive>(v).ok())
        .unwrap_or_default())
}
