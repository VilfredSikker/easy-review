use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
pub struct Annotations {
    pub ai: AiAnnotations,
    pub tour: Tour,
    pub other_bucket: Option<OtherBucket>,
    pub view: crate::PaintedView,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
pub struct AiAnnotations {
    pub fresh: bool,
    pub stale_reason: Option<String>,
    pub summary_markdown: Option<String>,
    pub agent_summaries: BTreeMap<String, String>,
    #[ts(type = "number")]
    pub high: u64,
    #[ts(type = "number")]
    pub med: u64,
    #[ts(type = "number")]
    pub low: u64,
    #[ts(type = "number")]
    pub local_comment_count: u64,
    #[ts(type = "number")]
    pub github_comment_count: u64,
    #[ts(type = "number")]
    pub comments: u64,
    #[ts(type = "number")]
    pub questions: u64,
    #[ts(type = "number")]
    pub notes: u64,
    pub threads: Vec<Thread>,
    pub findings: Vec<Finding>,
    #[ts(type = "number")]
    pub arbiter_dropped: u64,
    #[ts(type = "number")]
    pub arbiter_merged: u64,
    #[ts(type = "number")]
    pub arbiter_unmatched: u64,
    #[ts(type = "number")]
    pub arbiter_regraded: u64,
    #[ts(type = "number")]
    pub not_posted: u64,
    #[ts(type = "number")]
    pub recurring: u64,
    pub round: Option<ReviewRoundLine>,
    pub step_back: Option<StepBackCard>,
    pub file_risks: Vec<FileRisk>,
    pub resolved_findings: Vec<Finding>,
    pub dropped_findings: Vec<Finding>,
    pub min_trust_default: String,
    pub review_created_at: Option<String>,
    pub review_diff_hash: Option<String>,
    pub has_review_json: bool,
    #[ts(type = "number")]
    pub eligible_comment_count: u64,
    #[ts(type = "number")]
    pub accepted_to_validate: u64,
    pub triage: Option<Triage>,
    pub checklist: Option<Checklist>,
    pub diagrams: Vec<Diagram>,
    pub diagram_presets: Vec<DiagramPreset>,
    pub open: OpenFindingCounts,
    pub detached: Vec<DetachedItem>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct DetachedItem {
    pub kind: String,
    pub id: String,
    pub file: String,
    #[ts(type = "number | null")]
    pub original_line: Option<u64>,
    pub reason: String,
    #[ts(type = "number | null")]
    pub near: Option<u64>,
    pub title: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum ReviewRoundKind {
    Full,
    ChangesOnly,
    FullByHand,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum ReviewDepth {
    Quick,
    Standard,
    Deep,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct ReviewRoundLine {
    #[ts(type = "number")]
    pub n: u64,
    pub kind: ReviewRoundKind,
    pub depth: ReviewDepth,
    pub passed: bool,
    #[ts(type = "number")]
    pub blocking_open: u64,
    #[ts(type = "number")]
    pub not_posted: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct StepBackCard {
    #[ts(type = "number")]
    pub after_round: u64,
    pub patterns: Vec<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct OpenFindingCounts {
    #[ts(type = "number")]
    pub must_fix: u64,
    #[ts(type = "number")]
    pub nits: u64,
    #[ts(type = "number")]
    pub pre_existing: u64,
    pub all_answered: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct Thread {
    pub id: String,
    pub kind: String,
    pub file: String,
    #[ts(type = "number")]
    pub line: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional, type = "number")]
    pub line_end: Option<u64>,
    pub side: String,
    pub source: String,
    pub stale: bool,
    pub detached: bool,
    pub unverified: bool,
    pub changed_since: bool,
    pub resolved: bool,
    pub root: ThreadMessage,
    pub replies: Vec<ThreadMessage>,
    pub promoted_to: Option<String>,
    #[ts(type = "number | null")]
    pub github_id: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional, type = "number")]
    pub hunk_index: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional, type = "number")]
    pub old_line: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct ThreadMessage {
    pub id: String,
    pub author: String,
    pub kind: String,
    pub timestamp: String,
    pub body_markdown: String,
    pub origin: Option<String>,
    pub source: Option<String>,
    pub editable: Option<bool>,
    pub deletable: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub ai_action: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct Finding {
    pub id: String,
    pub file: String,
    #[ts(type = "number | null")]
    pub line: Option<u64>,
    #[ts(type = "number | null")]
    pub hunk_index: Option<u64>,
    pub place: String,
    #[ts(type = "number | null")]
    pub original_line: Option<u64>,
    pub earlier_review: bool,
    pub severity: String,
    pub confidence: String,
    pub arbiter_verdict: Option<String>,
    pub arbiter_rationale: Option<String>,
    pub lens_category: String,
    pub resolved: bool,
    pub expert_label: Option<String>,
    pub agent_label: String,
    pub raised_by: Vec<String>,
    pub providers: Vec<String>,
    pub security_stage: bool,
    pub pre_existing: bool,
    pub mark: Option<FindingMark>,
    pub title: String,
    pub message_markdown: String,
    pub promoted_to: Option<String>,
    pub thread_id: Option<String>,
    pub responses: Vec<FindingResponse>,
    pub fix: Option<FindingFix>,
    pub promote_body: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct FindingFix {
    pub existing_code: String,
    pub improved_code: String,
    pub applies: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
pub enum FindingMark {
    Important,
    Nit,
    PreExisting,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct FindingResponse {
    pub id: String,
    pub author: String,
    pub kind: String,
    pub timestamp: String,
    pub body_markdown: String,
    pub origin: String,
    pub editable: bool,
    pub deletable: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct FileRisk {
    pub path: String,
    pub risk: String,
    pub risk_reason: String,
    pub summary: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct Triage {
    pub fresh: bool,
    pub first_impression: String,
    pub verdict_primary: String,
    pub experts: Vec<String>,
    pub rationale: String,
    pub confidence: String,
    pub priority_files: Vec<TriagePriorityFile>,
    pub files_changed: u32,
    pub approx_risk: String,
    pub domains: Vec<String>,
    pub reach: String,
    pub reach_reason: String,
    pub touch_points: Vec<String>,
    pub guard: Option<TriageGuard>,
    pub sensitive: Vec<TriageSensitiveReason>,
    pub created_at: String,
    pub diff_hash: String,
    pub review_update: Option<TriageReviewUpdate>,
    pub people_needed: PeopleNeeded,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct PeopleNeeded {
    pub level: String,
    pub reasons: Vec<String>,
    pub paths_checked: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct TriagePriorityFile {
    pub path: String,
    pub reason: String,
    pub risk: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct TriageGuard {
    pub kind: String,
    pub name: String,
    pub evidence: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct TriageSensitiveReason {
    pub kind: String,
    pub evidence: String,
    pub note: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct TriageReviewUpdate {
    pub approx_risk: String,
    pub next: String,
    #[ts(type = "number")]
    pub high: u64,
    #[ts(type = "number")]
    pub med: u64,
    #[ts(type = "number")]
    pub low: u64,
    pub reviewed_by: Vec<String>,
    pub priority_files: Vec<TriagePriorityFile>,
    pub created_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct Checklist {
    pub items: Vec<ChecklistItem>,
    pub fresh: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct ChecklistItem {
    pub id: String,
    pub text: String,
    pub category: String,
    pub checked: bool,
    pub related_findings: Vec<String>,
    pub related_files: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct Diagram {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub prompt: String,
    pub mermaid: String,
    pub fresh: bool,
    pub created_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct DiagramPreset {
    pub kind: String,
    pub label: String,
    pub description: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Tour {
    pub available: bool,
    pub fresh: bool,
    pub scope: String,
    pub title: String,
    pub overview_markdown: String,
    pub pillars: Vec<TourPillar>,
    pub created_at: String,
    pub diff_hash: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct TourPillar {
    pub id: String,
    pub title: String,
    pub description_markdown: String,
    pub summary_markdown: String,
    pub importance: u32,
    pub foundation: bool,
    pub files: Vec<TourFile>,
    #[ts(type = "number")]
    pub reviewed_count: u64,
    #[ts(type = "number")]
    pub total_count: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct TourFile {
    pub path: String,
    pub reason: String,
    pub finding_ids: Vec<String>,
    pub related: Vec<TourRelatedFile>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct TourRelatedFile {
    pub path: String,
    pub kind: String,
    pub reason: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct OtherBucket {
    pub view: String,
    pub has_triage: bool,
    pub has_review: bool,
    #[ts(type = "number")]
    pub finding_count: u64,
    #[ts(type = "number")]
    pub pillar_count: u64,
    pub tour_shared: bool,
    pub same_diff: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
pub struct UiAnnotations {
    pub rows: Vec<UiAnnotation>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct UiAnnotation {
    pub id: String,
    pub url: String,
    pub selector: Option<String>,
    pub box_x: f64,
    pub box_y: f64,
    pub box_w: f64,
    pub box_h: f64,
    pub viewport_w: u32,
    pub viewport_h: u32,
    pub text: String,
    pub timestamp: String,
    pub author: String,
    pub screenshot_path: Option<String>,
    pub stale: bool,
    pub element_context: Option<String>,
    pub dom_context_json: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct ReviewJson {
    pub json: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct ReviewRevisions {
    pub revisions: Vec<ReviewRevision>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct ReviewRevision {
    pub revision_id: String,
    pub created_at: String,
    pub scope: String,
    pub diff_hash: String,
    pub active: bool,
    pub agents: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct AnnotationScreenshot {
    pub data_url: String,
}
