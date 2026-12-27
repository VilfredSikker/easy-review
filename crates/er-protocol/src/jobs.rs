use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::ArenaRunJob;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
pub struct Jobs {
    pub ai_replies: Vec<AiReplyJob>,
    pub arena_runs: Vec<ArenaRunJob>,
    pub review_flows: Vec<ReviewFlowJob>,
    pub tasks: Vec<TaskJob>,
    pub triage: Vec<String>,
    pub pr_list_refresh: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct TaskJob {
    pub id: String,
    pub kind: String,
    pub label: String,
    pub target_label: String,
    pub scope: String,
    pub repo_root: String,
    pub branch_label: String,
    #[ts(type = "number | null")]
    pub pr_number: Option<u64>,
    pub remote_repo: Option<String>,
    pub er_dir: String,
    pub status: String,
    pub error: Option<String>,
    #[ts(type = "number")]
    pub started_at_ms: u64,
    #[ts(type = "number | null")]
    pub finished_at_ms: Option<u64>,
    pub cost_usd_est: Option<f32>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct TaskLog {
    pub lines: Vec<TaskLogLine>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct TaskLogLine {
    pub command_name: String,
    pub source: String,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct ReviewFlowJob {
    pub er_dir: String,
    pub json: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct AiReplyJob {
    pub target: String,
    pub ai_action: Option<String>,
    #[ts(type = "number")]
    pub started_at_ms: u64,
}
