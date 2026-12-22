use super::professor::{PROFESSOR_ID, PROFESSOR_ID_PREFIX, PROFESSOR_LABEL};
use super::review::{ErReview, Finding, GENERAL_LENS, MENTORSHIP_LENS};
use super::triage::{TRIAGE_ID, TRIAGE_LABEL};
use crate::artifact::Artifact;
use crate::slot::ExpertId;
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FindingCaps {
    pub per_file: u32,
    pub total: u32,
    pub is_expert: bool,
    pub pre_existing: u32,
}

impl FindingCaps {
    pub const fn general() -> Self {
        Self {
            per_file: 4,
            total: 15,
            is_expert: false,
            pre_existing: 3,
        }
    }

    pub const fn expert() -> Self {
        Self {
            per_file: 2,
            total: 10,
            is_expert: true,
            pre_existing: 1,
        }
    }

    pub const fn mentorship() -> Self {
        Self {
            pre_existing: 0,
            ..Self::expert()
        }
    }

    pub fn for_expert(expert_id: &str) -> Self {
        if expert_id == MENTORSHIP_LENS {
            Self::mentorship()
        } else {
            Self::expert()
        }
    }

    pub const fn professor() -> Self {
        Self {
            per_file: 3,
            total: 12,
            is_expert: true,
            pre_existing: 0,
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
        id: MENTORSHIP_LENS,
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

pub fn agent_label_for_id(id: &str) -> &'static str {
    if id == TRIAGE_ID {
        return TRIAGE_LABEL;
    }
    if id == PROFESSOR_ID {
        return PROFESSOR_LABEL;
    }
    if let Some(def) = expert_by_id(id) {
        return def.label;
    }
    "General"
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct ReviewerInfo {
    pub kind: String,
    pub label: String,
    pub description: String,
}

pub fn list_ai_reviewers() -> Vec<ReviewerInfo> {
    let mut out = vec![
        ReviewerInfo {
            kind: TRIAGE_ID.to_string(),
            label: TRIAGE_LABEL.to_string(),
            description: "Fast branch scan — first impression and review routing".to_string(),
        },
        ReviewerInfo {
            kind: "general".to_string(),
            label: "General".to_string(),
            description: "Risk, order, checklist, and summary".to_string(),
        },
    ];
    for e in EXPERTS {
        out.push(ReviewerInfo {
            kind: format!("expert:{}", e.id),
            label: e.label.to_string(),
            description: e.description.to_string(),
        });
    }
    out.push(ReviewerInfo {
        kind: PROFESSOR_ID.to_string(),
        label: PROFESSOR_LABEL.to_string(),
        description: "Learn the implementation — key mechanisms in this diff".to_string(),
    });
    out
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct ExpertInfo {
    pub id: String,
    pub label: String,
    pub description: String,
}

pub fn list_expert_info() -> Vec<ExpertInfo> {
    EXPERTS
        .iter()
        .map(|e| ExpertInfo {
            id: e.id.to_string(),
            label: e.label.to_string(),
            description: e.description.to_string(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::review::{Confidence, ErFileReview, RiskLevel};

    #[test]
    fn pre_existing_caps_are_three_general_one_per_lens_and_none_for_teaching() {
        assert_eq!(FindingCaps::general().pre_existing, 3);
        for def in EXPERTS.iter().filter(|def| def.id != MENTORSHIP_LENS) {
            assert_eq!(
                FindingCaps::for_expert(def.id).pre_existing,
                1,
                "{}",
                def.id
            );
        }
        assert_eq!(FindingCaps::for_expert(MENTORSHIP_LENS).pre_existing, 0);
        assert_eq!(FindingCaps::professor().pre_existing, 0);
        assert_eq!(
            FindingCaps::mentorship(),
            FindingCaps {
                pre_existing: 0,
                ..FindingCaps::expert()
            }
        );
    }

    #[test]
    fn agent_label_maps_general_expert_professor() {
        assert_eq!(agent_label_for_id("security"), "Security");
        assert_eq!(agent_label_for_id("professor"), "Professor");
        assert_eq!(agent_label_for_id("logic"), "General");
    }

    #[test]
    fn list_ai_reviewers_includes_general_and_professor() {
        let list = list_ai_reviewers();
        assert!(list.iter().any(|r| r.kind == "general"));
        assert!(list.iter().any(|r| r.kind == "professor"));
        assert!(list.first().is_some_and(|r| r.kind == "triage"));
        assert_eq!(list.len(), EXPERTS.len() + 3);
    }

    fn sample_finding(id: &str) -> Finding {
        Finding {
            id: id.to_string(),
            severity: RiskLevel::Medium,
            lens: String::new(),
            category: "correctness".to_string(),
            raised_by: Vec::new(),
            providers: Vec::new(),
            title: "Test".to_string(),
            description: String::new(),
            hunk_index: Some(0),
            line_start: Some(1),
            line_end: None,
            line_content: String::new(),
            place: crate::attach::Place::Original,
            suggestion: String::new(),
            existing_code: None,
            improved_code: None,
            fix_anchor: crate::review::FixAnchor::NoFix,
            related_files: vec![],
            outside_diff: false,
            pre_existing: false,
            confidence: Confidence::Confirmed,
            verification_plan: String::new(),
            evidence: vec![],
            responses: vec![],
            resolved: false,
            resolved_note: String::new(),
            resolved_at: String::new(),
            promoted_to: None,
            pattern: String::new(),
            sites: Vec::new(),
            recurring: false,
            earlier_review: false,
            checked_line: None,
            context_before: Vec::new(),
            context_after: Vec::new(),
        }
    }

    #[test]
    fn backfill_attributes_findings_written_before_lens_existed() {
        let mut review = ErReview {
            version: 1,
            diff_hash: "h".to_string(),
            created_at: String::new(),
            base_branch: String::new(),
            head_branch: String::new(),
            files: HashMap::from([(
                "src/a.rs".to_string(),
                ErFileReview {
                    risk: RiskLevel::Low,
                    risk_reason: String::new(),
                    summary: String::new(),
                    findings: vec![
                        sample_finding("sec-1"),
                        sample_finding("pat-2"),
                        sample_finding("prof-3"),
                        sample_finding("f-4"),
                    ],
                },
            )]),
            file_hashes: HashMap::new(),
        };
        review.files.get_mut("src/a.rs").unwrap().findings[0].lens = "api".to_string();

        backfill_finding_lenses(&mut review);

        let lenses: Vec<&str> = review.files["src/a.rs"]
            .findings
            .iter()
            .map(|f| f.lens.as_str())
            .collect();
        assert_eq!(lenses, vec!["api", "patterns", "professor", "general"]);
    }

    #[test]
    fn lens_for_producer_id_normalizes_task_kinds() {
        assert_eq!(lens_for_producer_id("expert:security"), "security");
        assert_eq!(lens_for_producer_id("expert:simplifying"), "simplifying");
        assert_eq!(lens_for_producer_id("professor"), "professor");
        assert_eq!(lens_for_producer_id("general"), GENERAL_LENS);
        assert_eq!(lens_for_producer_id("triage"), GENERAL_LENS);
        assert_eq!(lens_for_producer_id(""), GENERAL_LENS);
        assert_eq!(lens_for_producer_id("expert:retired"), GENERAL_LENS);
    }

    #[test]
    fn parse_reviewer_kind_accepts_all_kinds() {
        assert_eq!(parse_reviewer_kind("general"), Some(ReviewerKind::General));
        assert_eq!(
            parse_reviewer_kind("expert:api"),
            Some(ReviewerKind::Expert("api".to_string()))
        );
        assert_eq!(
            parse_reviewer_kind("professor"),
            Some(ReviewerKind::Professor)
        );
        assert_eq!(parse_reviewer_kind("triage"), Some(ReviewerKind::Triage));
        assert!(parse_reviewer_kind("expert:unknown").is_none());
    }
}
