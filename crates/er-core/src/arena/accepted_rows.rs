use super::model::{ArenaFinding, ArenaRun, Verdict};
use crate::accepted_findings::AcceptedFinding;
use crate::review::{Confidence, Finding, RiskLevel, GENERAL_LENS};

fn latest_severity(f: &ArenaFinding) -> RiskLevel {
    f.severity_by_round
        .values()
        .next_back()
        .copied()
        .unwrap_or(RiskLevel::Medium)
}

fn arena_finding_to_review(f: &ArenaFinding, run: &ArenaRun) -> Finding {
    let raised_by = super::provenance::normalized_raisers_for(
        f,
        &run.reviewers,
        run.config.agent_kind.as_deref(),
    );
    let lens = raised_by
        .first()
        .cloned()
        .unwrap_or_else(|| GENERAL_LENS.to_string());
    let providers = super::provenance::providers_for(f, &run.reviewers);
    let confidence = Confidence::from_score(f.confidence);
    Finding {
        id: format!("arena-{}-{}", run.id, f.id),
        severity: latest_severity(f),
        lens,
        category: String::new(),
        raised_by,
        providers,
        title: f.title.clone(),
        description: f.body.clone(),
        hunk_index: f.hunk_index,
        line_start: f.line,
        line_end: f.line,
        line_content: String::new(),
        place: crate::attach::Place::Original,
        suggestion: f.rationale.clone(),
        existing_code: None,
        improved_code: None,
        fix_anchor: crate::review::FixAnchor::NoFix,
        related_files: vec![],
        outside_diff: false,
        pre_existing: f.pre_existing,
        confidence,
        verification_plan: String::new(),
        evidence: f.evidence.clone(),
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

const fn is_importable(f: &ArenaFinding, run: &ArenaRun) -> bool {
    match &f.verdict {
        Verdict::Kept | Verdict::Escalated | Verdict::Merged { .. } => true,
        Verdict::Pending => run.config.rounds <= 1,
        Verdict::Dropped => false,
    }
}

pub fn accepted_finding_rows(
    run: &ArenaRun,
    ids: &[String],
    accepted_at: &str,
    run_diff: &str,
) -> Vec<AcceptedFinding> {
    let diff = crate::diff::parse::parse_diff(run_diff);
    ids.iter()
        .filter_map(|id| {
            let finding = run.findings.iter().find(|f| f.id == *id)?;
            if !is_importable(finding, run) || finding.accepted_at.is_some() {
                return None;
            }
            let mut row = arena_finding_to_review(finding, run);
            if let Some(file) = diff.iter().find(|file| file.path == finding.file) {
                crate::finding_context::stamp_finding(&mut row, file);
            }
            Some(AcceptedFinding {
                file: finding.file.clone(),
                run_finding_id: finding.id.clone(),
                run_id: run.id.clone(),
                run_diff_hash: run.diff_hash.clone(),
                view_diff_hash: run.view_diff_hash.clone(),
                accepted_at: accepted_at.to_string(),
                providers: row.providers.clone(),
                finding: row,
            })
        })
        .collect()
}

pub fn mark_accepted(run: &mut ArenaRun, rows: &[AcceptedFinding], accepted_at: &str) {
    for row in rows {
        if let Some(finding) = run
            .findings
            .iter_mut()
            .find(|finding| finding.id == row.run_finding_id)
        {
            finding.accepted_at = Some(accepted_at.to_string());
        }
        if !run.accepted_finding_ids.contains(&row.run_finding_id) {
            run.accepted_finding_ids.push(row.run_finding_id.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arena_finding_lens_is_normalized_from_the_task_kind() {
        let run = |agent_kind: Option<&str>| -> ArenaRun {
            serde_json::from_value(serde_json::json!({
                "id": "arena-1",
                "branch_ref": "feature",
                "base_branch": "main",
                "scope": "branch",
                "diff_hash": "abc",
                "created_at": "2026-06-17T00:00:00Z",
                "status": "complete",
                "reviewers": [],
                "findings": [],
                "cost_estimate": { "tokens_in": 0, "tokens_out": 0, "usd": 0.0 },
                "config": {
                    "reviewers": [],
                    "rounds": 3,
                    "arbiter": { "provider_id": "anthropic", "model_id": "opus" },
                    "auto_accept_threshold": 0.75,
                    "scope": "branch",
                    "agent_kind": agent_kind,
                },
            }))
            .expect("a minimal run deserializes")
        };
        let finding: ArenaFinding = serde_json::from_value(serde_json::json!({
            "id": "f1",
            "file": "src/a.rs",
            "line": 1,
            "title": "t",
            "body": "b",
            "severity_by_round": { "1": "high" },
            "raised_by": [],
            "verdict": "kept",
            "confidence": 0.9,
            "rationale": "ok",
            "rounds": [],
            "merge_candidates": [],
        }))
        .expect("a minimal finding deserializes");

        let lens = |kind: Option<&str>| arena_finding_to_review(&finding, &run(kind)).lens;

        assert_eq!(lens(Some("expert:security")), "security");
        assert_eq!(lens(Some("professor")), "professor");
        assert_eq!(lens(Some("general")), GENERAL_LENS);
        assert_eq!(
            lens(None),
            GENERAL_LENS,
            "an unset kind is the general pass"
        );
    }

    #[test]
    fn accepted_row_carries_hunk_index() {
        let run: ArenaRun = serde_json::from_value(serde_json::json!({
            "id": "arena-1",
            "branch_ref": "feature",
            "base_branch": "main",
            "scope": "branch",
            "diff_hash": "abc",
            "created_at": "now",
            "status": "complete",
            "reviewers": [],
            "findings": [{
                "id": "deleted", "file": "src/a.rs", "hunk_index": 1, "title": "claim",
                "body": "body", "severity_by_round": { "1": "high" }, "raised_by": [],
                "verdict": "kept", "confidence": 0.9, "rationale": "supported", "rounds": []
            }],
            "cost_estimate": { "tokens_in": 0, "tokens_out": 0, "usd": 0.0 },
            "config": {
                "reviewers": [], "rounds": 3,
                "arbiter": { "provider_id": "arbiter", "model_id": "model" },
                "auto_accept_threshold": 0.75, "scope": "branch"
            }
        }))
        .unwrap();

        let rows = accepted_finding_rows(&run, &["deleted".to_string()], "now", "");

        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].finding.line_start, None);
        assert_eq!(rows[0].finding.hunk_index, Some(1));
    }

    #[test]
    fn accepted_row_carries_pre_existing() {
        let run: ArenaRun = serde_json::from_value(serde_json::json!({
            "id": "arena-1",
            "branch_ref": "feature",
            "base_branch": "main",
            "scope": "branch",
            "diff_hash": "abc",
            "created_at": "now",
            "status": "complete",
            "reviewers": [],
            "findings": [
                {
                    "id": "old", "file": "src/a.rs", "line": 4, "title": "old bug",
                    "body": "body", "severity_by_round": { "1": "high" }, "raised_by": [],
                    "verdict": "kept", "confidence": 0.9, "rationale": "supported", "rounds": [],
                    "pre_existing": true
                },
                {
                    "id": "new", "file": "src/a.rs", "line": 9, "title": "new bug",
                    "body": "body", "severity_by_round": { "1": "high" }, "raised_by": [],
                    "verdict": "kept", "confidence": 0.9, "rationale": "supported", "rounds": []
                }
            ],
            "cost_estimate": { "tokens_in": 0, "tokens_out": 0, "usd": 0.0 },
            "config": {
                "reviewers": [], "rounds": 3,
                "arbiter": { "provider_id": "arbiter", "model_id": "model" },
                "auto_accept_threshold": 0.75, "scope": "branch"
            }
        }))
        .unwrap();

        let rows = accepted_finding_rows(&run, &["old".to_string(), "new".to_string()], "now", "");

        let flags: Vec<(&str, bool)> = rows
            .iter()
            .map(|row| (row.run_finding_id.as_str(), row.finding.pre_existing))
            .collect();
        assert_eq!(flags, vec![("old", true), ("new", false)]);
    }

    #[test]
    fn deep_import_normalizes_exact_reviewer_ids_and_carries_provider_ids() {
        let run = serde_json::from_value::<ArenaRun>(serde_json::json!({
            "id": "run-with-hyphens",
            "branch_ref": "feature",
            "base_branch": "main",
            "scope": "branch",
            "diff_hash": "abc",
            "created_at": "now",
            "status": "complete",
            "reviewers": [{
                "id": "reviewer-id-with-many-hyphens",
                "name": "Security reviewer",
                "kind": "agent",
                "provider_id": "provider-a",
                "model_id": "model-with-hyphens",
                "system_prompt": "",
                "color": "",
                "icon": "",
                "tagline": "",
                "cost_per_1k_in": 0.0,
                "cost_per_1k_out": 0.0,
                "avg_latency_ms": 0,
                "status": "ok",
                "agent_kind": "expert:security"
            }],
            "findings": [],
            "cost_estimate": { "tokens_in": 0, "tokens_out": 0, "usd": 0.0 },
            "config": {
                "reviewers": [], "rounds": 3,
                "arbiter": { "provider_id": "arbiter", "model_id": "model" },
                "auto_accept_threshold": 0.75, "scope": "branch"
            }
        }))
        .unwrap();
        let mut finding: ArenaFinding = serde_json::from_value(serde_json::json!({
            "id": "finding", "file": "src/a.rs", "line": 5, "title": "claim", "body": "body",
            "severity_by_round": { "1": "high" }, "raised_by": ["reviewer-id-with-many-hyphens"],
            "verdict": "kept", "confidence": 0.9, "rationale": "supported", "rounds": []
        }))
        .unwrap();
        let imported = arena_finding_to_review(&finding, &run);
        assert_eq!(imported.lens, "security");
        assert_eq!(imported.raised_by, ["security"]);
        assert_eq!(imported.providers, ["provider-a"]);

        finding.raised_by = vec!["unknown-reviewer-id".into()];
        let unknown = arena_finding_to_review(&finding, &run);
        assert_eq!(unknown.lens, GENERAL_LENS);
        assert!(unknown.raised_by.is_empty());
        assert!(unknown.providers.is_empty());
    }

    const RUN_DIFF: &str = "\
diff --git a/src/a.rs b/src/a.rs
--- a/src/a.rs
+++ b/src/a.rs
@@ -1,6 +1,7 @@
 fn one() {
 let a = 1;
 let b = 2;
+    return None;
 let c = 3;
 let d = 4;
 }
";

    fn run_with_line(line: usize) -> ArenaRun {
        serde_json::from_value(serde_json::json!({
            "id": "arena-1",
            "branch_ref": "feature",
            "base_branch": "main",
            "scope": "branch",
            "diff_hash": crate::hash::compute_diff_hash(RUN_DIFF),
            "created_at": "now",
            "status": "complete",
            "reviewers": [],
            "findings": [{
                "id": "f1", "file": "src/a.rs", "line": line, "hunk_index": 0,
                "title": "claim", "body": "body", "severity_by_round": { "1": "high" },
                "raised_by": [], "verdict": "kept", "confidence": 0.9,
                "rationale": "supported", "rounds": []
            }],
            "cost_estimate": { "tokens_in": 0, "tokens_out": 0, "usd": 0.0 },
            "config": {
                "reviewers": [], "rounds": 3,
                "arbiter": { "provider_id": "arbiter", "model_id": "model" },
                "auto_accept_threshold": 0.75, "scope": "branch"
            }
        }))
        .unwrap()
    }

    #[test]
    fn accepted_row_stamps_line_content_and_context_from_the_run_diff() {
        let rows = accepted_finding_rows(&run_with_line(4), &["f1".to_string()], "now", RUN_DIFF);

        let finding = &rows[0].finding;
        assert_eq!(finding.line_content, "    return None;");
        assert_eq!(
            finding.context_before,
            ["fn one() {", "let a = 1;", "let b = 2;"]
        );
        assert_eq!(finding.context_after, ["let c = 3;", "let d = 4;", "}"]);
        assert_eq!(finding.line_start, Some(4), "the stored anchor is a key");
    }

    #[test]
    fn accepted_row_without_a_run_diff_stays_unstamped() {
        let rows = accepted_finding_rows(&run_with_line(4), &["f1".to_string()], "now", "");

        let finding = &rows[0].finding;
        assert_eq!(finding.line_content, "");
        assert!(finding.context_before.is_empty() && finding.context_after.is_empty());
    }
}
