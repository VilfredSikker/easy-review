use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::annotations::{ReviewDepth, ReviewRoundKind};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct RepoAnalytics {
    pub reviews_by_flow: Vec<FlowReviewCount>,
    pub findings: FindingDecisions,
    pub time_to_decide: TimeToDecide,
    pub dismissed_by_category: Vec<CategoryDismissals>,
    #[ts(type = "number")]
    pub unreadable_buckets: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct FlowReviewCount {
    pub depth: ReviewDepth,
    pub kind: ReviewRoundKind,
    #[ts(type = "number")]
    pub reviews: u64,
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
