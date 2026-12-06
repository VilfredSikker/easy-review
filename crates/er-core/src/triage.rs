use crate::artifact::Artifact;
use crate::review::{lenient_risk_level, RiskLevel};

pub const CHANGE_FACTS_FILE: &str = "change-facts.md";
pub const TRIAGE_ID: &str = "triage";
pub const TRIAGE_LABEL: &str = "Triage";

#[derive(
    Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "lowercase")]
#[schemars(description = "Recommended next review step from triage.")]
pub enum TriageVerdictPrimary {
    #[default]
    General,
    Expert,
    Arena,
    Professor,
    Skip,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
#[schemars(
    description = "`.er/triage.json` — first impression + routing verdict + priority files."
)]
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
    #[schemars(
        description = "How much existing code the change touches, and what keeps new code off.\nAbsent in triage written before reach existed; see `TriageReach`."
    )]
    #[serde(default, deserialize_with = "lenient_reach")]
    pub reach: TriageReach,
    #[schemars(description = "Evidence-backed sensitivity signals used for security routing.")]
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
#[schemars(description = "How far a change reaches into code that existed before it.")]
pub enum ReachLevel {
    #[schemars(description = "New code that nothing existing calls into, apart from wiring.")]
    Isolated,
    #[schemars(description = "Edits existing code, but code few other places depend on.")]
    Contained,
    #[schemars(
        description = "Edits code much of the repo depends on: shared modules, schemas, routing."
    )]
    Broad,
    #[default]
    #[schemars(
        description = "Not judged — triage from before reach existed, or a word that did not read."
    )]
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
#[schemars(
    description = "Triage's reach call. Engine facts (`change-facts.md`) feed it; the agent\njudges it. `docs/adr/0039-reach-is-judged-from-engine-facts.md`."
)]
pub struct TriageReach {
    #[serde(default, deserialize_with = "lenient_reach_level")]
    pub level: ReachLevel,
    #[serde(default)]
    pub reason: String,
    #[schemars(
        description = "Edits to existing code the new code is wired in through, as\n`path:line — what it does` (a route table, a DI registration)."
    )]
    #[serde(default)]
    pub touch_points: Vec<String>,
    #[serde(default)]
    pub guard: Option<TriageGuard>,
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
#[schemars(description = "A switch that keeps the new code off until someone turns it on.")]
pub struct TriageGuard {
    #[schemars(
        description = "`feature_flag`, `permission`, `config`, `unrouted`, or another word."
    )]
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub name: String,
    #[schemars(description = "`path:line` where the guard is checked.")]
    #[serde(default)]
    pub evidence: String,
}

impl TriageGuard {
    pub fn is_evidenced(&self) -> bool {
        !self.evidence.trim().is_empty()
    }
}

pub fn triage_is_fresh(triage: &TriageReview, current_diff_hash: &str) -> bool {
    triage.diff_hash == current_diff_hash
}

pub fn triage_task_kind() -> String {
    TRIAGE_ID.to_string()
}

pub const fn verdict_primary_str(v: &TriageVerdictPrimary) -> &'static str {
    match v {
        TriageVerdictPrimary::General => "general",
        TriageVerdictPrimary::Expert => "expert",
        TriageVerdictPrimary::Arena => "arena",
        TriageVerdictPrimary::Professor => "professor",
        TriageVerdictPrimary::Skip => "skip",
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
