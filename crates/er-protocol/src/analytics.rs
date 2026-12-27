use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::annotations::ReviewDepth;
use crate::command::Disposition;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct RepoAnalytics {
    pub reviews_by_flow: Vec<FlowReviewCount>,
    pub reviews_by_depth: Vec<DepthReviewCount>,
    pub by_kind: Vec<KindStats>,
    pub findings: FindingDecisions,
    pub time_to_decide: TimeToDecide,
    pub dismissed_by_category: Vec<CategoryDismissals>,
    #[ts(type = "number")]
    pub unreadable_buckets: u64,
    pub memory_helping: MemoryHelping,
    pub by_part: Vec<PartFindings>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct MemoryHelping {
    #[ts(type = "number")]
    pub proposals_kept: u64,
    #[ts(type = "number")]
    pub proposals_rejected: u64,
    #[ts(type = "number")]
    pub reviews_recorded: u64,
    #[ts(type = "number")]
    pub reviews_with_memory: u64,
    #[ts(type = "number")]
    pub reviews_with_out_of_date_doc: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct PartFindings {
    pub part: String,
    pub label: String,
    #[ts(type = "number")]
    pub prs: u64,
    #[ts(type = "number")]
    pub findings: u64,
    #[ts(type = "number")]
    pub kept: u64,
    #[ts(type = "number")]
    pub dismissed: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum AnalyticsFlow {
    Default,
    Deep,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct FlowReviewCount {
    pub flow: AnalyticsFlow,
    #[ts(type = "number")]
    pub reviews: u64,
    #[ts(type = "number")]
    pub findings: u64,
    #[ts(type = "number")]
    pub kept: u64,
    #[ts(type = "number")]
    pub dismissed: u64,
    #[ts(type = "number | null")]
    pub median_ms: Option<u64>,
    #[ts(type = "number | null")]
    pub wall_ms: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct DepthReviewCount {
    pub depth: ReviewDepth,
    #[ts(type = "number")]
    pub reviews: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct KindStats {
    pub category: String,
    #[ts(type = "number")]
    pub raised: u64,
    #[ts(type = "number")]
    pub kept: u64,
    #[ts(type = "number")]
    pub dismissed: u64,
    pub top_reason: Option<String>,
    pub top_dismissal: Option<Disposition>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct FindingDecisions {
    #[ts(type = "number")]
    pub kept: u64,
    #[ts(type = "number")]
    pub dismissed_wrong: u64,
    #[ts(type = "number")]
    pub dismissed_intentional: u64,
    #[ts(type = "number")]
    pub dismissed_does_not_matter: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct TimeToDecide {
    #[ts(type = "number")]
    pub timed: u64,
    #[ts(type = "number")]
    pub not_timed: u64,
    #[ts(type = "number | null")]
    pub median_ms: Option<u64>,
    #[ts(type = "number | null")]
    pub p90_ms: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct CategoryDismissals {
    pub category: String,
    #[ts(type = "number")]
    pub dismissed: u64,
    #[ts(type = "number")]
    pub decided: u64,
}
