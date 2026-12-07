pub use er_agent::prompts::expert_summary_focus;
pub use er_core::experts::{
    agent_label_for_id, backfill_finding_lenses, expert_by_id, expert_hash_accepted,
    expert_id_for_id_prefix, expert_label_for_id, expert_task_kind, lens_for_producer_id,
    list_ai_reviewers, list_expert_info, parse_reviewer_kind, ExpertDef, ExpertFileReview,
    ExpertInfo, ExpertReview, FindingCaps, ReviewerInfo, ReviewerKind, EXPERTS,
};

#[cfg(test)]
use super::review::{ErReview, Finding, GENERAL_LENS};
#[cfg(test)]
use std::collections::HashMap;

pub use er_store::kinds::experts::*;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai::review::{Confidence, ErFileReview, RiskLevel};

    /// A finding as an expert sidecar writes it: a defect kind, no lens (the
    /// merge assigns that), no line text.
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
            place: er_core::attach::Place::Original,
            suggestion: String::new(),
            existing_code: None,
            improved_code: None,
            fix_anchor: er_core::review::FixAnchor::NoFix,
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
        // A finding already attributed by a merge path keeps that attribution
        // even when its id prefix says otherwise.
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
    fn expert_summary_focus_non_empty_for_all_experts() {
        for e in EXPERTS {
            assert!(!expert_summary_focus(e.id).is_empty());
        }
    }

    /// Producer ids are task kinds; `lens` is the flat finding vocabulary. An
    /// unset kind or `triage` — which routes rather than producing findings —
    /// attributes to the general pass.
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
