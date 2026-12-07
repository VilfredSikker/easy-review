pub use er_core::professor::{
    merge_professor_into_review, professor_task_kind, ProfessorFileReview, ProfessorReview,
    PROFESSOR_ID, PROFESSOR_ID_PREFIX, PROFESSOR_LABEL,
};

pub use er_agent::prompts::PROFESSOR_SUMMARY_FOCUS;

pub use er_store::kinds::professor::*;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai::review::{Confidence, ErReview, Finding, RiskLevel};
    use std::collections::HashMap;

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
            place: er_core::attach::Place::Original,
            suggestion: String::new(),
            existing_code: None,
            improved_code: None,
            fix_anchor: er_core::review::FixAnchor::NoFix,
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
        }
    }

    /// The professor prompt does not ask for `category`, so a sidecar omits it.
    /// That must still load.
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
        // Teaching insights carry no defect kind, and `category` must never
        // double as the producer name.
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
