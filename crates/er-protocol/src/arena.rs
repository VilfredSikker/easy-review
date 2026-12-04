use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, TS)]
pub struct ArenaReviewer {
    pub provider_id: String,
    pub model_id: String,
    pub agent_kind: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, TS)]
pub struct ArenaAgentGroup {
    pub agent_kind: String,
    pub models: Vec<ArenaReviewer>,
    pub title: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, TS)]
pub struct ArenaPlan {
    pub scope: String,
    pub files: Option<Vec<String>>,
    pub rounds: Option<u8>,
    pub arbiter: Option<ArenaReviewer>,
    pub reviewers: Vec<ArenaReviewer>,
    pub groups: Vec<ArenaAgentGroup>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct ArenaEstimate {
    #[ts(type = "number")]
    pub diff_bytes: u64,
    pub cost_usd: f32,
    pub latency_sec: u32,
    pub cost_limit_usd: f32,
    pub max_rounds: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum ArenaRunStatus {
    Queued,
    Running { round: u8 },
    Complete,
    Cancelled,
    Failed,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct ArenaRunProgress {
    pub round: u8,
    pub total_rounds: u8,
    pub phase: String,
    pub thinking: Vec<String>,
    pub done: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct ArenaRunJob {
    pub run_id: String,
    pub er_dir: String,
    pub status: ArenaRunStatus,
    pub progress: ArenaRunProgress,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct ArenaRunRow {
    pub id: String,
    pub title: Option<String>,
    pub branch_ref: String,
    pub status: ArenaRunStatus,
    pub created_at: String,
    pub completed_at: Option<String>,
    pub reviewer_count: u32,
    pub finding_count: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct ArenaRuns {
    pub runs: Vec<ArenaRunRow>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct ArenaRun {
    pub json: String,
}
