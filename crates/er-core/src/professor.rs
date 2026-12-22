use crate::artifact::Artifact;
use crate::review::{ErFileReview, ErReview, Finding, RiskLevel};
use std::collections::HashMap;

pub const PROFESSOR_ID: &str = "professor";
pub const PROFESSOR_LABEL: &str = "Professor";
pub const PROFESSOR_ID_PREFIX: &str = "prof";

/// `.er/professor.json` — teaching insights anchored to hunks.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
pub struct ProfessorReview {
    pub version: u32,
    pub diff_hash: String,
    #[serde(default)]
    pub diff_scope: String,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub focus_prompt: String,
    /// 2–3 short markdown paragraphs on what the diff implements (teaching tone).
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub files: HashMap<String, ProfessorFileReview>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
pub struct ProfessorFileReview {
    #[serde(default, deserialize_with = "super::review::lenient_findings")]
    pub findings: Vec<Finding>,
}

impl Artifact for ProfessorReview {
    const KIND: &'static str = "professor";
    const VERSION: u32 = 1;
    const FILE: &'static str = "professor.json";
    type Slot = ();

    fn diff_hash(&self) -> Option<&str> {
        Some(&self.diff_hash)
    }
}

fn prefix_finding_id(id: &str) -> String {
    if id.starts_with(&format!("{PROFESSOR_ID_PREFIX}-")) {
        id.to_string()
    } else {
        format!("{PROFESSOR_ID_PREFIX}-{id}")
    }
}

pub fn merge_professor_into_review(
    review: &mut ErReview,
    professor: &ProfessorReview,
    current_diff_hash: &str,
) {
    let earlier = professor.diff_hash != current_diff_hash;
    for (path, pfr) in &professor.files {
        let entry = review
            .files
            .entry(path.clone())
            .or_insert_with(|| ErFileReview {
                risk: RiskLevel::Info,
                risk_reason: String::new(),
                summary: String::new(),
                findings: Vec::new(),
            });
        for mut finding in pfr.findings.clone() {
            finding.id = prefix_finding_id(&finding.id);
            finding.lens = PROFESSOR_ID.to_string();
            if finding.raised_by.is_empty() {
                finding.raised_by = vec![PROFESSOR_ID.to_string()];
            }
            finding.earlier_review = earlier;
            entry.findings.push(finding);
        }
    }
}

pub fn professor_task_kind() -> String {
    PROFESSOR_ID.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::review::Confidence;

    fn sample_insight(id: &str) -> Finding {
        Finding {
            id: id.to_string(),
            severity: RiskLevel::Info,
            lens: String::new(),
            category: String::new(),
            raised_by: Vec::new(),
            providers: Vec::new(),
            title: "State machine".to_string(),
            description: "Explains transition".to_string(),
            hunk_index: Some(0),
            line_start: Some(10),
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
            confidence: Confidence::Informational,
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
    fn sidecar_without_a_category_deserializes() {
        let json = r#"{
            "version": 1,
            "diff_hash": "h",
            "files": {
                "src/lib.rs": {
                    "findings": [{ "id": "prof-1", "severity": "info", "title": "State machine" }]
                }
            }
        }"#;
        let review: ProfessorReview = serde_json::from_str(json).unwrap();
        let f = &review.files["src/lib.rs"].findings[0];
        assert_eq!(f.category, "");
        assert_eq!(f.lens, "");
    }

    #[test]
    fn merge_prefixes_and_marks_an_earlier_review() {
        let hash = "abc";
        let mut review = ErReview {
            version: 1,
            diff_hash: hash.to_string(),
            created_at: String::new(),
            base_branch: String::new(),
            head_branch: String::new(),
            files: HashMap::new(),
            file_hashes: HashMap::new(),
        };
        let prof = ProfessorReview {
            version: 1,
            diff_hash: hash.to_string(),
            diff_scope: "branch".to_string(),
            created_at: String::new(),
            focus_prompt: String::new(),
            summary: String::new(),
            files: HashMap::from([(
                "src/lib.rs".to_string(),
                ProfessorFileReview {
                    findings: vec![sample_insight("1")],
                },
            )]),
        };
        merge_professor_into_review(&mut review, &prof, hash);
        assert_eq!(review.files["src/lib.rs"].findings[0].id, "prof-1");
        assert_eq!(review.files["src/lib.rs"].findings[0].lens, "professor");
        assert_eq!(review.files["src/lib.rs"].findings[0].category, "");

        let stale = ProfessorReview {
            diff_hash: "old".to_string(),
            ..prof
        };
        review.files.clear();
        merge_professor_into_review(&mut review, &stale, hash);
        assert!(review.files["src/lib.rs"].findings[0].earlier_review);
    }
}
