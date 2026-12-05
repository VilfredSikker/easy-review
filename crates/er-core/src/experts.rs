use super::professor::{PROFESSOR_ID, PROFESSOR_ID_PREFIX};
use super::review::{ErReview, Finding, GENERAL_LENS};
use crate::artifact::Artifact;
use crate::slot::ExpertId;
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FindingCaps {
    pub per_file: u32,
    pub total: u32,
    pub is_expert: bool,
}

impl FindingCaps {
    pub const fn general() -> Self {
        Self {
            per_file: 4,
            total: 15,
            is_expert: false,
        }
    }

    pub const fn expert() -> Self {
        Self {
            per_file: 2,
            total: 10,
            is_expert: true,
        }
    }

    pub const fn professor() -> Self {
        Self {
            per_file: 3,
            total: 12,
            is_expert: true,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct ExpertDef {
    pub id: &'static str,
    pub label: &'static str,
    pub description: &'static str,
    pub skill_name: &'static str,
    pub id_prefix: &'static str,
}

pub const EXPERTS: &[ExpertDef] = &[
    ExpertDef {
        id: "security",
        label: "Security",
        description: "AuthZ/authN, injection, secrets, unsafe defaults",
        skill_name: "er-review-security",
        id_prefix: "sec",
    },
    ExpertDef {
        id: "performance",
        label: "Performance",
        description: "Hot paths, allocations, blocking I/O, unnecessary work",
        skill_name: "er-review-performance",
        id_prefix: "perf",
    },
    ExpertDef {
        id: "reliability",
        label: "Reliability",
        description: "Error handling, retries, timeouts, resource cleanup",
        skill_name: "er-review-reliability",
        id_prefix: "rel",
    },
    ExpertDef {
        id: "testing",
        label: "Testing",
        description: "Assertion quality, missing negative cases",
        skill_name: "er-review-testing",
        id_prefix: "tst",
    },
    ExpertDef {
        id: "api",
        label: "API / contracts",
        description: "Breaking changes, public surface, semver impact",
        skill_name: "er-review-api",
        id_prefix: "api",
    },
    ExpertDef {
        id: "patterns",
        label: "Patterns",
        description: "Consistency with existing code in the same module/package",
        skill_name: "er-review-patterns",
        id_prefix: "pat",
    },
    ExpertDef {
        id: "simplifying",
        label: "Simplifying",
        description: "Hard-to-read complexity — simplify or document with comments",
        skill_name: "er-review-simplifying",
        id_prefix: "simp",
    },
    ExpertDef {
        id: "mentorship",
        label: "Mentorship",
        description: "Exemplary patterns and quality worth fostering on the team",
        skill_name: "er-review-mentorship",
        id_prefix: "ment",
    },
];

pub fn expert_by_id(id: &str) -> Option<&'static ExpertDef> {
    EXPERTS.iter().find(|e| e.id == id)
}

pub fn expert_label_for_id(id: &str) -> Option<&'static str> {
    expert_by_id(id).map(|e| e.label)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReviewerKind {
    Triage,
    General,
    Expert(String),
    Professor,
}

pub fn parse_reviewer_kind(kind: &str) -> Option<ReviewerKind> {
    match kind {
        "general" => Some(ReviewerKind::General),
        "triage" => Some(ReviewerKind::Triage),
        "professor" => Some(ReviewerKind::Professor),
        s if s.starts_with("expert:") => {
            let id = s.strip_prefix("expert:")?;
            expert_by_id(id).map(|_| ReviewerKind::Expert(id.to_string()))
        }
        _ => None,
    }
}

pub fn lens_for_producer_id(kind: &str) -> &'static str {
    match parse_reviewer_kind(kind) {
        Some(ReviewerKind::Expert(id)) => expert_by_id(&id).map_or(GENERAL_LENS, |e| e.id),
        Some(ReviewerKind::Professor) => PROFESSOR_ID,
        _ => GENERAL_LENS,
    }
}

/// `.er/experts/{id}.json` — findings + lens-specific summary (no order/checklist/summary.md).
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
pub struct ExpertReview {
    pub version: u32,
    pub expert_id: String,
    pub diff_hash: String,
    #[serde(default)]
    pub diff_scope: String,
    #[serde(default)]
    pub created_at: String,
    /// 2–3 short markdown paragraphs from this expert's lens (shown in AI Review when filtered).
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub files: HashMap<String, ExpertFileReview>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
pub struct ExpertFileReview {
    #[serde(default, deserialize_with = "super::review::lenient_findings")]
    pub findings: Vec<Finding>,
}

impl Artifact for ExpertReview {
    const KIND: &'static str = "expert";
    const VERSION: u32 = 1;
    const FILE: &'static str = "experts/{slot}.json";
    type Slot = ExpertId;

    fn diff_hash(&self) -> Option<&str> {
        Some(&self.diff_hash)
    }
}

pub fn expert_id_for_id_prefix(prefix: &str) -> Option<&'static str> {
    EXPERTS.iter().find(|e| e.id_prefix == prefix).map(|e| e.id)
}

pub fn backfill_finding_lenses(review: &mut ErReview) {
    for file in review.files.values_mut() {
        for finding in &mut file.findings {
            if !finding.lens.is_empty() {
                continue;
            }
            finding.lens = match finding.id.split_once('-') {
                Some((prefix, _)) => expert_id_for_id_prefix(prefix)
                    .or_else(|| (prefix == PROFESSOR_ID_PREFIX).then_some(PROFESSOR_ID))
                    .unwrap_or(GENERAL_LENS),
                None => GENERAL_LENS,
            }
            .to_string();
            if finding.raised_by.is_empty() {
                finding.raised_by = vec![finding.lens.clone()];
            }
        }
    }
}

pub fn expert_hash_accepted(
    expert: &ExpertReview,
    review_hash: &str,
    current_diff_hash: &str,
) -> bool {
    expert.diff_hash == current_diff_hash
        || (!review_hash.is_empty() && expert.diff_hash == review_hash)
}

pub fn expert_task_kind(expert_id: &str) -> String {
    format!("expert:{expert_id}")
}
