use super::*;
use crate::projection::{build_findings_projection, ProjectionInputs};
use serde_json::json;

const DIFF: &str = "\
diff --git a/src/a.rs b/src/a.rs
--- a/src/a.rs
+++ b/src/a.rs
@@ -1,3 +1,4 @@
 fn a() {
-    old();
+    new_call();
+    other();
 }
";

fn accepted(ids: &[&str]) -> AcceptedFindings {
    let mut held = AcceptedFindings::empty();
    held.extend(ids.iter().map(|id| {
        serde_json::from_value(json!({
            "file": "src/a.rs", "run_finding_id": id, "run_id": "r", "run_diff_hash": "old",
            "accepted_at": "t0",
            "finding": {"id": id, "severity": "high", "title": format!("Claim {id}"),
                "description": "as accepted", "line_start": 40, "line_content": "    old();"},
        }))
        .unwrap()
    }));
    held
}

fn draft(outcomes: serde_json::Value) -> AcceptedValidationDraft {
    serde_json::from_value(json!({"version": 1, "diff_hash": "now", "outcomes": outcomes})).unwrap()
}

fn merged(
    held: Vec<AcceptedOutcome>,
    outcomes: serde_json::Value,
) -> (AcceptedValidation, RecheckTally) {
    merge_draft(held, draft(outcomes), &accepted(&["f1", "f2"]), DIFF, "t1")
}

fn projected(held: &AcceptedFindings, outcomes: &[AcceptedOutcome], hash: &str) -> Vec<Finding> {
    build_findings_projection(ProjectionInputs {
        general: None,
        accepted: &held.findings,
        accepted_outcomes: outcomes,
        experts: &[],
        professor: None,
        arbiter: None,
        validation: None,
        rounds: None,
        dismissed: &[],
        current_diff_hash: hash,
    })
    .review
    .unwrap()
    .files["src/a.rs"]
        .findings
        .clone()
}

#[test]
fn a_shifted_outcome_is_stamped_from_the_diff_and_not_from_the_agent() {
    let (stored, tally) = merged(
        Vec::new(),
        json!([{"id": "f1", "accepted_at": "t0", "result": "shifted", "line_start": 2,
            "anchor": {"line_content": "made up"}}]),
    );
    let anchor = stored.outcomes[0].anchor.as_ref().unwrap();
    assert_eq!(anchor.line_content, "    new_call();");
    assert_eq!(anchor.context_before, ["fn a() {", "    old();"]);
    assert_eq!(stored.outcomes[0].diff_hash, "now");
    assert_eq!(tally.reanchored, 1);
    let agent_line = serde_json::to_value(&stored).unwrap()["outcomes"][0]
        .get("line_start")
        .cloned();
    assert_eq!(agent_line, None);
}

#[test]
fn a_shifted_outcome_outside_the_diff_is_discarded_and_counted() {
    let (stored, tally) = merged(
        Vec::new(),
        json!([
            {"id": "f1", "accepted_at": "t0", "result": "shifted", "line_start": 90},
            {"id": "f2", "accepted_at": "t0", "result": "shifted"}
        ]),
    );
    assert!(stored.outcomes.is_empty());
    assert_eq!(tally.unplaced, 2);
    assert!(tally.line().contains("2 not placed"), "{}", tally.line());
}

#[test]
fn a_pass_replaces_the_same_acceptance_and_drops_rows_no_longer_accepted() {
    let (first, _) = merged(
        Vec::new(),
        json!([
            {"id": "f1", "accepted_at": "t0", "result": "shifted", "line_start": 3,
             "patch": {"description": "patched"}},
            {"id": "f2", "accepted_at": "t0", "result": "resolved"}
        ]),
    );
    let mut held = first.outcomes;
    held.push(AcceptedOutcome {
        id: "gone".to_string(),
        ..held[0].clone()
    });
    let (second, _) = merged(
        held,
        json!([
            {"id": "f1", "accepted_at": "t0", "result": "persists"},
            {"id": "f2", "accepted_at": "another", "result": "persists"}
        ]),
    );
    let ids: Vec<&str> = second.outcomes.iter().map(|o| o.id.as_str()).collect();
    assert_eq!(ids, ["f1", "f2"]);
    assert_eq!(second.outcomes[0].result, ValidationResult::Persists);
    assert_eq!(
        second.outcomes[0].anchor.as_ref().unwrap().line_content,
        "    other();",
        "a row that stays put keeps the place an earlier pass gave it"
    );
    assert_eq!(
        second.outcomes[0].patch.description.as_deref(),
        Some("patched")
    );
    assert_eq!(second.outcomes[1].result, ValidationResult::Resolved);
}

#[test]
fn rows_from_an_earlier_head_are_marked_until_a_check_on_this_head() {
    let held = accepted(&["f1"]);
    assert!(!projected(&held, &[], "old")[0].earlier_review);
    assert!(projected(&held, &[], "now")[0].earlier_review);
    let (stored, _) = merged(
        Vec::new(),
        json!([{"id": "f1", "accepted_at": "t0", "result": "persists"}]),
    );
    assert!(!projected(&held, &stored.outcomes, "now")[0].earlier_review);
    assert!(projected(&held, &stored.outcomes, "later")[0].earlier_review);
}

#[test]
fn outcomes_patch_the_row_and_leave_its_keys() {
    let held = accepted(&["f1", "f2"]);
    let (stored, _) = merged(
        Vec::new(),
        json!([
            {"id": "f1", "accepted_at": "t0", "result": "shifted", "line_start": 2,
             "patch": {"description": "still true", "title": "ignored"}},
            {"id": "f2", "accepted_at": "t0", "result": "resolved"}
        ]),
    );
    let rows = projected(&held, &stored.outcomes, "now");
    assert_eq!(rows[0].description, "still true");
    assert_eq!(rows[0].line_content, "    new_call();");
    assert_eq!(
        (rows[0].line_start, rows[0].title.as_str()),
        (Some(40), "Claim f1")
    );
    assert_eq!(rows[1].confidence, Confidence::Dropped);

    let mut again = held;
    again.findings[1].accepted_at = "t9".to_string();
    let rows = projected(&again, &stored.outcomes, "now");
    assert_ne!(
        rows[1].confidence,
        Confidence::Dropped,
        "accepted again starts fresh"
    );
}

#[test]
fn an_arbiter_verdict_does_not_revive_a_resolved_row() {
    let held = accepted(&["f1"]);
    let (stored, _) = merged(
        Vec::new(),
        json!([{"id": "f1", "accepted_at": "t0", "result": "resolved"}]),
    );
    let key = crate::identity::finding_key("src/a.rs", Some(40), None, "Claim f1");
    let arbiter = serde_json::from_value(json!({
        "version": 1, "diff_hash": "now",
        "verdicts": [{"id": key, "verdict": "escalated", "confidence": "confirmed"}]
    }))
    .unwrap();
    let projection = build_findings_projection(ProjectionInputs {
        general: None,
        accepted: &held.findings,
        accepted_outcomes: &stored.outcomes,
        experts: &[],
        professor: None,
        arbiter: Some(&arbiter),
        validation: None,
        rounds: None,
        dismissed: &[],
        current_diff_hash: "now",
    });
    assert!(projection.arbiter_verdicts.is_empty());
    let review = projection.review.unwrap();
    assert_eq!(
        review.files["src/a.rs"].findings[0].confidence,
        Confidence::Dropped
    );
}

#[test]
fn validate_checks_active_accepted_rows_that_are_old_or_lost() {
    let held = accepted(&["current", "earlier", "lost", "resolved", "general"]);
    let mut findings = projected(&held, &[], "old");
    findings[1].earlier_review = true;
    findings[2].place = Place::detached(DetachReason::LineGone);
    findings[3].earlier_review = true;
    findings[3].resolved = true;
    findings[4].earlier_review = true;
    let mut ai = AiState::default();
    let mut review = build_findings_projection(ProjectionInputs {
        general: None,
        accepted: &held.findings,
        accepted_outcomes: &[],
        experts: &[],
        professor: None,
        arbiter: None,
        validation: None,
        rounds: None,
        dismissed: &[],
        current_diff_hash: "old",
    })
    .review
    .unwrap();
    review.files.get_mut("src/a.rs").unwrap().findings = findings;
    ai.review = Some(review);
    ai.unchecked_accepted = unchecked_ids(&held.findings[..4], &[], "old");
    let rows = rows_to_check(&ai);
    let ids: Vec<&str> = rows.iter().map(|row| row.id.as_str()).collect();
    assert_eq!(ids, ["earlier", "lost"]);
    assert_eq!(rows[1].place, "lost: the line is gone");
    assert_eq!(rows[0].accepted_at, "t0");
}

#[test]
fn a_row_checked_on_this_diff_is_not_checked_again() {
    let held = accepted(&["f1", "f2"]);
    let (stored, _) = merged(
        Vec::new(),
        json!([{"id": "f1", "accepted_at": "t0", "result": "persists"}]),
    );
    let unchecked = |hash| {
        let mut ids: Vec<String> = unchecked_ids(&held.findings, &stored.outcomes, hash)
            .into_keys()
            .collect();
        ids.sort();
        ids
    };
    assert_eq!(unchecked("now"), ["f2"]);
    assert_eq!(unchecked("later"), ["f1", "f2"]);
}

#[test]
fn a_shifted_row_goes_to_the_checked_line_when_its_text_repeats() {
    let repeated = "\
diff --git a/src/a.rs b/src/a.rs
--- a/src/a.rs
+++ b/src/a.rs
@@ -1,1 +1,4 @@
 fn a() {}
+return None;
+other();
+return None;
@@ -40,1 +43,2 @@
+return None;
 }
";
    let held = accepted(&["f1"]);
    for line in [2, 4, 43] {
        let checked =
            json!([{"id": "f1", "accepted_at": "t0", "result": "shifted", "line_start": line}]);
        let (stored, _) = merge_draft(Vec::new(), draft(checked), &held, repeated, "t1");
        let mut review = build_findings_projection(ProjectionInputs {
            general: None,
            accepted: &held.findings,
            accepted_outcomes: &stored.outcomes,
            experts: &[],
            professor: None,
            arbiter: None,
            validation: None,
            rounds: None,
            dismissed: &[],
            current_diff_hash: "now",
        })
        .review
        .unwrap();
        crate::attach::attach_findings(
            &mut review,
            &parse_diff(repeated),
            false,
            &crate::attach::FileFacts::default(),
        );
        let row = &review.files["src/a.rs"].findings[0];
        assert_eq!(row.placed().and_then(|at| at.line_start), Some(line));
        assert_eq!(row.line_start, Some(40));
        assert_eq!(row.current_lines().0, Some(line));
    }
}

#[test]
fn a_row_from_a_narrowed_run_is_current_on_the_whole_view() {
    let mut held = accepted(&["f1"]);
    held.findings[0].view_diff_hash = Some("whole".to_string());
    assert!(!projected(&held, &[], "whole")[0].earlier_review);
    assert!(!projected(&held, &[], "old")[0].earlier_review);
    assert!(projected(&held, &[], "now")[0].earlier_review);
}

#[test]
fn a_malformed_draft_outcome_costs_only_itself() {
    let (stored, tally) = merged(
        Vec::new(),
        json!([
            {"id": "f1", "accepted_at": "t0", "result": "still-there"},
            {"id": "f2", "accepted_at": "t0", "result": "resolved"}
        ]),
    );
    assert_eq!(stored.outcomes.len(), 1);
    assert_eq!(stored.outcomes[0].id, "f2");
    assert_eq!(tally.resolved, 1);
}

#[test]
fn a_checked_row_is_read_at_its_new_line_with_no_diff_at_hand() {
    let mut held = accepted(&["f1"]);
    held.findings[0].finding.line_end = Some(42);
    let (stored, _) = merge_draft(
        Vec::new(),
        draft(json!([{"id": "f1", "accepted_at": "t0", "result": "shifted", "line_start": 2}])),
        &held,
        DIFF,
        "t1",
    );
    assert_eq!(
        projected(&held, &[], "now")[0].current_lines(),
        (Some(40), Some(42))
    );
    let row = &projected(&held, &stored.outcomes, "now")[0];
    assert_eq!(row.current_lines(), (Some(2), Some(4)));
    assert_eq!(row.current_hunk(), None);
    assert_eq!(row.placed().and_then(|at| at.line_start), Some(2));
    assert_eq!(row.line_start, Some(40));
}

fn graded(
    checked_at: &str,
    second: Option<&str>,
    ruling: (&str, &str),
) -> crate::projection::FindingsProjection {
    graded_as(
        "informational",
        Some("confirmed"),
        checked_at,
        second,
        ruling,
    )
}

fn graded_as(
    grade: &str,
    ruled: Option<&str>,
    checked_at: &str,
    second: Option<&str>,
    (created_at, ruled_at): (&str, &str),
) -> crate::projection::FindingsProjection {
    let mut held = accepted(&["f1"]);
    held.extend(second.map(|id| {
        let mut row = held.findings[0].clone();
        row.finding.id = id.to_string();
        row.run_finding_id = id.to_string();
        row
    }));
    let result = if second.is_some() {
        "resolved"
    } else {
        "persists"
    };
    let checked = json!([{"id": "f1", "accepted_at": "t0", "result": result,
        "patch": {"confidence": grade}}]);
    let (stored, _) = merge_draft(Vec::new(), draft(checked), &held, DIFF, checked_at);
    let key = crate::identity::finding_key("src/a.rs", Some(40), None, "Claim f1");
    let arbiter = serde_json::from_value(json!({
        "version": 1, "diff_hash": "now", "created_at": created_at,
        "verdicts": [{"id": key, "verdict": "kept", "confidence": ruled,
            "origin": {"ruled_at": ruled_at}}]
    }))
    .unwrap();
    build_findings_projection(ProjectionInputs {
        general: None,
        accepted: &held.findings,
        accepted_outcomes: &stored.outcomes,
        experts: &[],
        professor: None,
        arbiter: Some(&arbiter),
        validation: None,
        rounds: None,
        dismissed: &[],
        current_diff_hash: "now",
    })
}

#[test]
fn the_newer_of_a_check_and_a_ruling_sets_the_confidence() {
    for (checked_at, ruling, expected) in [
        ("t4", ("t3", ""), Confidence::Informational),
        ("t2", ("t3", ""), Confidence::Confirmed),
        ("t4", ("t5", "t3"), Confidence::Informational),
        ("t2", ("", "t3"), Confidence::Confirmed),
    ] {
        let review = graded(checked_at, None, ruling).review.unwrap();
        assert_eq!(review.files["src/a.rs"].findings[0].confidence, expected);
    }
}

#[test]
fn a_ruling_a_newer_check_beats_leaves_no_trace() {
    for (checked_at, regraded) in [("t4", 0), ("t2", 1)] {
        let projection = graded(checked_at, None, ("t3", ""));
        let review = projection.review.unwrap();
        assert_eq!(
            review.files["src/a.rs"].findings[0].responses.len(),
            regraded
        );
        assert_eq!(projection.arbiter_effect.regraded, regraded);
        assert_eq!(projection.arbiter_effect.kept, regraded);
    }
}

#[test]
fn a_newer_ruling_brings_back_a_row_a_check_graded_away() {
    for ruled in [Some("confirmed"), None] {
        for (checked_at, active) in [("t2", true), ("t4", false)] {
            let projection = graded_as("dropped", ruled, checked_at, None, ("t3", ""));
            let review = projection.review.unwrap();
            assert_eq!(
                review.files["src/a.rs"].findings[0].is_active(),
                active,
                "{ruled:?} {checked_at}"
            );
        }
    }
}

#[test]
fn a_resolved_row_does_not_hide_the_same_claim_raised_again() {
    let projection = graded("t4", Some("raised-again"), ("t3", ""));
    let review = projection.review.unwrap();
    let rows = review.files["src/a.rs"]
        .findings
        .iter()
        .map(|finding| ("src/a.rs", finding));
    let shown = crate::ai_state::project_visible_findings(rows, &projection.arbiter_graded_keys);
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0].1.id, "raised-again");
    assert_eq!(
        projection.arbiter_verdicts.len(),
        1,
        "the live row keeps the ruling"
    );
}

#[test]
fn a_later_check_keeps_what_an_earlier_one_corrected() {
    let (first, _) = merged(
        Vec::new(),
        json!([{"id": "f1", "accepted_at": "t0", "result": "persists",
            "patch": {"description": "corrected", "confidence": "informational"}}]),
    );
    let (second, _) = merged(
        first.outcomes,
        json!([{"id": "f1", "accepted_at": "t0", "result": "persists",
            "patch": {"suggestion": "newer"}}]),
    );
    let row = &projected(&accepted(&["f1"]), &second.outcomes, "now")[0];
    assert_eq!(row.description, "corrected");
    assert_eq!(row.suggestion, "newer");
    assert_eq!(row.confidence, Confidence::Informational);

    let (third, _) = merge_draft(
        second.outcomes,
        draft(json!([{"id": "f1", "accepted_at": "t0", "result": "persists"}])),
        &accepted(&["f1", "f2"]),
        DIFF,
        "t9",
    );
    assert_eq!(third.outcomes[0].checked_at, "t9");
    assert_eq!(
        third.outcomes[0].graded_at(),
        "t1",
        "an inherited grade keeps its own date"
    );
}

#[test]
fn a_check_does_not_put_a_row_without_line_text_back_in_place() {
    let mut held = accepted(&["f1"]);
    held.findings[0].finding.line_content.clear();
    let (stored, _) = merge_draft(
        Vec::new(),
        draft(json!([{"id": "f1", "accepted_at": "t0", "result": "persists"}])),
        &held,
        DIFF,
        "t1",
    );
    assert!(projected(&held, &stored.outcomes, "now")[0].earlier_review);
    assert!(unchecked_ids(&held.findings, &stored.outcomes, "now").is_empty());
}

#[test]
fn going_back_to_the_diff_a_row_was_raised_on_clears_its_mark() {
    let held = accepted(&["f1"]);
    let (stored, _) = merge_draft(
        Vec::new(),
        draft(json!([{"id": "f1", "accepted_at": "t0", "result": "persists"}])),
        &held,
        DIFF,
        "t1",
    );
    assert!(!projected(&held, &stored.outcomes, "old")[0].earlier_review);
    assert!(projected(&held, &stored.outcomes, "third")[0].earlier_review);
}

#[test]
fn a_malformed_patch_field_does_not_lose_the_result() {
    for patch in [
        json!({"evidence": ["checked src/a.rs"], "description": "kept"}),
        json!(null),
    ] {
        let (stored, tally) = merged(
            Vec::new(),
            json!([{"id": "f1", "accepted_at": "t0", "result": "resolved", "patch": patch}]),
        );
        assert_eq!(tally.resolved, 1);
        assert_eq!(
            stored.outcomes[0].patch.description.as_deref(),
            patch.get("description").and_then(|text| text.as_str())
        );
    }
}
