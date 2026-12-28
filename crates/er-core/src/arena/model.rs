use crate::review::{EvidenceItem, RiskLevel};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ArenaScope {
    Branch,
    Unstaged,
    Staged,
}

pub const ARENA_ARBITER_ROUND: u8 = 255;

pub const ARBITER_REVIEWER_ID: &str = "arbiter";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RunStatus {
    Queued,
    Running { round: u8 },
    Complete,
    Cancelled,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ReviewerKind {
    Model,
    Agent,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ReviewerRunStatus {
    Ok,
    Failed { reason: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Verdict {
    Kept,
    Escalated,
    Merged { into: String },
    Dropped,
    Pending,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Vote {
    Propose,
    Keep,
    Drop,
    Merge,
    Escalate,
    Lower,
    Abstain,
    Flag,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ArenaRunKind {
    #[default]
    Models,
    Agent,
    #[serde(rename = "review_flow")]
    ReviewFlow,
    Seeded,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReviewerRef {
    pub provider_id: String,
    pub model_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_kind: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArenaConfig {
    pub reviewers: Vec<ReviewerRef>,
    pub rounds: u8,
    pub arbiter: ReviewerRef,
    pub auto_accept_threshold: f32,
    pub scope: ArenaScope,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub files: Option<Vec<String>>,
    #[serde(default)]
    pub run_kind: ArenaRunKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Reviewer {
    pub id: String,
    pub name: String,
    pub kind: ReviewerKind,
    pub provider_id: String,
    pub model_id: String,
    pub system_prompt: String,
    pub color: String,
    pub icon: String,
    pub tagline: String,
    pub cost_per_1k_in: f32,
    pub cost_per_1k_out: f32,
    pub avg_latency_ms: u32,
    pub status: ReviewerRunStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_kind: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HumanOverride {
    pub verdict: Verdict,
    pub note: String,
    pub at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Ballot {
    pub reviewer: String,
    pub vote: Vote,
    #[serde(default)]
    pub note: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merge_target: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RoundLog {
    pub n: u8,
    pub log: Vec<Ballot>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArenaFinding {
    pub id: String,
    pub file: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hunk_index: Option<usize>,
    pub title: String,
    pub body: String,
    pub severity_by_round: BTreeMap<u8, RiskLevel>,
    pub raised_by: Vec<String>,
    pub verdict: Verdict,
    pub confidence: f32,
    pub rationale: String,
    pub rounds: Vec<RoundLog>,
    #[serde(default)]
    pub merge_candidates: Vec<String>,
    #[serde(default)]
    pub merged_children: Vec<Self>,
    #[serde(default)]
    pub evidence: Vec<EvidenceItem>,
    #[serde(default, rename = "override", skip_serializing_if = "Option::is_none")]
    pub override_: Option<HumanOverride>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accepted_at: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pre_existing: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CostEstimate {
    pub tokens_in: u64,
    pub tokens_out: u64,
    pub usd: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArenaRun {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub branch_ref: String,
    pub base_branch: String,
    pub scope: ArenaScope,
    pub diff_hash: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub view_diff_hash: Option<String>,
    pub created_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub completed_at: Option<String>,
    pub status: RunStatus,
    pub config: ArenaConfig,
    pub reviewers: Vec<Reviewer>,
    pub findings: Vec<ArenaFinding>,
    pub cost_estimate: CostEstimate,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub accepted_finding_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unsaved_verdicts: Option<UnsavedVerdicts>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnsavedVerdicts {
    pub error: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub changes_only: Option<ChangesOnlyVerdicts>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangesOnlyVerdicts {
    pub scope_paths: Vec<String>,
    pub prior_hash: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArenaRunSummary {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub branch_ref: String,
    pub status: RunStatus,
    pub created_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub completed_at: Option<String>,
    pub reviewer_count: usize,
    pub finding_count: usize,
}

impl ArenaRun {
    pub fn summary(&self) -> ArenaRunSummary {
        ArenaRunSummary {
            id: self.id.clone(),
            title: self.title.clone(),
            branch_ref: self.branch_ref.clone(),
            status: self.status.clone(),
            created_at: self.created_at.clone(),
            completed_at: self.completed_at.clone(),
            reviewer_count: self.reviewers.len(),
            finding_count: self.findings.len(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MatrixRow {
    pub finding_id: String,
    pub latest_vote: BTreeMap<String, Vote>,
    pub verdict: Verdict,
    pub confidence: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arbiter_vote: Option<Vote>,
    #[serde(default)]
    pub arbiter_note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArbiterView {
    pub label: String,
    pub provider_id: String,
    pub model_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FunnelStage {
    Proposed,
    CrossChecked,
    Resolved,
    Final,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FunnelCounts {
    pub proposed: usize,
    pub cross_checked: usize,
    pub resolved: usize,
    #[serde(rename = "final")]
    pub final_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FunnelStages {
    pub counts: FunnelCounts,
    pub exited_at: BTreeMap<String, FunnelStage>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn old_finding() -> serde_json::Value {
        json!({
            "id": "a", "file": "x.rs", "line": 3, "title": "t", "body": "b",
            "severity_by_round": { "1": "high" }, "raised_by": ["r1"],
            "verdict": "pending", "confidence": 0.5, "rationale": "",
            "rounds": []
        })
    }

    #[test]
    fn an_old_run_json_finding_loads_as_not_pre_existing() {
        let finding: ArenaFinding = serde_json::from_value(old_finding()).unwrap();
        assert!(!finding.pre_existing);
    }

    #[test]
    fn a_false_pre_existing_flag_writes_no_key() {
        let mut finding: ArenaFinding = serde_json::from_value(old_finding()).unwrap();
        let written = serde_json::to_value(&finding).unwrap();
        assert!(written.get("pre_existing").is_none(), "{written}");

        finding.pre_existing = true;
        let written = serde_json::to_value(&finding).unwrap();
        assert_eq!(written["pre_existing"], json!(true));
    }

    #[test]
    fn arena_finding_without_hunk_index_loads() {
        let finding: ArenaFinding = serde_json::from_value(old_finding()).unwrap();
        assert_eq!(finding.hunk_index, None);

        let mut named = old_finding();
        named["hunk_index"] = json!(2);
        let finding: ArenaFinding = serde_json::from_value(named).unwrap();
        assert_eq!(finding.hunk_index, Some(2));
    }

    #[test]
    fn arena_finding_omits_hunk_index_when_none() {
        let text = serde_json::to_string(&old_finding()).unwrap();
        let finding: ArenaFinding = serde_json::from_str(&text).unwrap();
        let written = serde_json::to_value(&finding).unwrap();
        assert!(written.get("hunk_index").is_none(), "{written}");
        let reloaded: ArenaFinding = serde_json::from_value(written.clone()).unwrap();
        assert_eq!(serde_json::to_value(&reloaded).unwrap(), written);
    }
}
