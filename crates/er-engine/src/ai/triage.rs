//! Triage reviewer — fast branch scan in `.er/triage.json` (routing verdict, not findings).

#[cfg(test)]
use super::review::RiskLevel;

pub use er_core::triage::{
    ReachLevel, TriageDiffStats, TriageGuard, TriagePriorityFile, TriageReach, TriageReview,
    TriageSensitive, TriageSensitiveReason, TriageVerdict, TriageVerdictPrimary,
};

pub const TRIAGE_ID: &str = "triage";
pub const TRIAGE_LABEL: &str = "Triage";
pub const TRIAGE_SKILL: &str = "er-triage";

pub fn load_triage_review(er_dir: &str) -> Option<TriageReview> {
    crate::store_registry::read_found::<TriageReview>(er_dir, ())
}

pub fn triage_is_fresh(triage: &TriageReview, current_diff_hash: &str) -> bool {
    triage.diff_hash == current_diff_hash
}

/// Background task kind for triage runs.
pub fn triage_task_kind() -> String {
    TRIAGE_ID.to_string()
}

pub const fn verdict_primary_str(v: &TriageVerdictPrimary) -> &'static str {
    match v {
        TriageVerdictPrimary::General => "general",
        TriageVerdictPrimary::Expert => "expert",
        TriageVerdictPrimary::Arena => "arena",
        TriageVerdictPrimary::Professor => "professor",
        TriageVerdictPrimary::Skip => "skip",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn triage_without_reach_loads_as_unknown() {
        let json = r#"{ "version": 1, "diff_hash": "abc" }"#;
        let triage: TriageReview = serde_json::from_str(json).unwrap();
        assert_eq!(triage.reach.level, ReachLevel::Unknown);
        assert!(triage.reach.guard.is_none());
    }

    #[test]
    fn reach_with_evidenced_guard_reads() {
        let json = r#"{
            "version": 1,
            "diff_hash": "abc",
            "reach": {
                "level": "isolated",
                "reason": "New plates service; only the router line touches existing code",
                "touch_points": ["src/router.ts:42 — registers /plates/move"],
                "guard": { "kind": "feature_flag", "name": "plates.move", "evidence": "src/plates/routes.ts:8" }
            }
        }"#;
        let triage: TriageReview = serde_json::from_str(json).unwrap();
        assert_eq!(triage.reach.level, ReachLevel::Isolated);
        assert_eq!(triage.reach.touch_points.len(), 1);
        assert!(triage.reach.guard.as_ref().unwrap().is_evidenced());
    }

    /// `load_triage_review` drops the whole file on a parse error, so a model
    /// writing an odd reach must cost the reach block and nothing else.
    #[test]
    fn malformed_reach_keeps_the_rest_of_the_triage() {
        for reach in [
            r#""broad""#,
            r#"{ "level": "sprawling" }"#,
            r#"{ "level": "broad", "touch_points": "src/a.rs" }"#,
        ] {
            let json = format!(
                r#"{{ "version": 1, "diff_hash": "abc", "verdict": {{ "primary": "skip" }}, "reach": {reach} }}"#
            );
            let triage: TriageReview = serde_json::from_str(&json).unwrap();
            assert_eq!(
                triage.verdict.primary,
                TriageVerdictPrimary::Skip,
                "{reach}"
            );
        }
        let json = r#"{ "version": 1, "diff_hash": "abc", "reach": { "level": "sprawling", "reason": "r" } }"#;
        let triage: TriageReview = serde_json::from_str(json).unwrap();
        assert_eq!(triage.reach.level, ReachLevel::Unknown);
        assert_eq!(triage.reach.reason, "r");
    }

    #[test]
    fn guard_without_evidence_does_not_count() {
        let guard = TriageGuard {
            kind: "feature_flag".into(),
            name: "plates.move".into(),
            evidence: " ".into(),
        };
        assert!(!guard.is_evidenced());
    }

    #[test]
    fn deserialize_sample_triage_json() {
        let json = r#"{
            "version": 1,
            "diff_hash": "abc123",
            "diff_scope": "branch",
            "created_at": "2026-01-01T00:00:00Z",
            "first_impression": "Auth refactor touches session handling.",
            "diff_stats": {
                "files_changed": 12,
                "approx_risk": "medium",
                "domains": ["auth", "api"]
            },
            "verdict": {
                "primary": "expert",
                "experts": ["security"],
                "rationale": "New trust boundary in middleware",
                "confidence": "high"
            },
            "priority_files": [
                { "path": "src/auth.rs", "reason": "Session validation", "risk": "high" }
            ]
        }"#;
        let triage: TriageReview = serde_json::from_str(json).unwrap();
        assert_eq!(triage.verdict.primary, TriageVerdictPrimary::Expert);
        assert_eq!(triage.verdict.experts, vec!["security"]);
        assert_eq!(triage.diff_stats.approx_risk, RiskLevel::Medium);
        assert_eq!(triage.priority_files.len(), 1);
        assert_eq!(triage.priority_files[0].risk, RiskLevel::High);
        assert!(triage_is_fresh(&triage, "abc123"));
        assert!(!triage_is_fresh(&triage, "other"));
    }

    /// Both risk fields are typed now, so a model writing a word outside the
    /// four levels degrades that one value instead of discarding the verdict.
    #[test]
    fn unrecognised_risk_degrades_to_info() {
        let json = r#"{
            "version": 1,
            "diff_hash": "abc123",
            "diff_stats": { "files_changed": 3, "approx_risk": "banana" },
            "priority_files": [{ "path": "src/a.rs", "risk": "moderate" }]
        }"#;
        let triage: TriageReview = serde_json::from_str(json).unwrap();
        assert_eq!(triage.diff_stats.approx_risk, RiskLevel::Info);
        assert_eq!(triage.priority_files[0].risk, RiskLevel::Info);
    }

    /// Absent risk fields keep working — sidecars written before the fields were
    /// typed, and prompts that omit them, must not fail the whole file.
    #[test]
    fn missing_risk_fields_still_load() {
        let json = r#"{
            "version": 1,
            "diff_hash": "abc123",
            "diff_stats": { "files_changed": 3 },
            "priority_files": [{ "path": "src/a.rs" }]
        }"#;
        let triage: TriageReview = serde_json::from_str(json).unwrap();
        assert_eq!(triage.diff_stats.approx_risk, RiskLevel::Info);
        assert_eq!(triage.priority_files[0].risk, RiskLevel::Info);
    }

    #[test]
    fn missing_null_and_malformed_sensitive_keep_verdict() {
        for block in [
            None,
            Some("null"),
            Some(r#""malformed""#),
            Some(r#"{"reasons":"bad"}"#),
        ] {
            let sensitive = block
                .map(|value| format!(r#", "sensitive": {value}"#))
                .unwrap_or_default();
            let json = format!(
                r#"{{"version":1,"diff_hash":"abc","verdict":{{"primary":"skip"}}{sensitive}}}"#
            );
            let triage: TriageReview = serde_json::from_str(&json).unwrap();
            assert_eq!(triage.verdict.primary, TriageVerdictPrimary::Skip);
            assert!(!triage.sensitive.is_flagged());
        }
    }

    #[test]
    fn sensitive_requires_nonblank_evidence() {
        let blank: TriageSensitive =
            serde_json::from_str(r#"{"reasons":[{"kind":"auth","evidence":"  ","note":"guess"}]}"#)
                .unwrap();
        assert!(!blank.is_flagged());
        let evidenced: TriageSensitive = serde_json::from_str(r#"{"reasons":[{"kind":"auth","evidence":"src/auth.rs:42","note":"checks permissions"}]}"#).unwrap();
        assert!(evidenced.is_flagged());
    }

    #[test]
    fn triage_file_written_by_an_agent_loads() {
        let dir = tempfile::TempDir::new().unwrap();
        crate::storage::with_test_storage_root(dir.path(), || {
            crate::test_support::write_sidecar_json::<TriageReview>(
                dir.path(),
                serde_json::json!({"version":1,"diff_hash":"hash","first_impression":"small change","verdict":{"primary":"general"}}),
            );

            let triage =
                load_triage_review(dir.path().to_str().unwrap()).expect("the agent's triage");

            assert_eq!(triage.first_impression, "small change");
            assert_eq!(triage.verdict.primary, TriageVerdictPrimary::General);
        });
    }

    #[test]
    fn a_triage_file_for_another_version_reads_as_absent() {
        let dir = tempfile::TempDir::new().unwrap();
        crate::storage::with_test_storage_root(dir.path(), || {
            std::fs::write(
                dir.path().join("triage.json"),
                r#"{"version":2,"diff_hash":"hash","verdict":{"primary":"general"}}"#,
            )
            .unwrap();

            assert!(load_triage_review(dir.path().to_str().unwrap()).is_none());
        });
    }
}
