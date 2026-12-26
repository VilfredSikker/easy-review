use super::experts::load_expert_reviews;
use super::professor::load_professor_review;
use super::triage::load_triage_review;
use er_core::ai_state::AiState;
use er_core::diagram::{
    ErDiagram, DIAGRAM_KIND_FLOWS, DIAGRAM_KIND_MENTAL_MODEL, DIAGRAM_KIND_SUBSYSTEMS,
};
use er_core::experts::{expert_by_id, ExpertReview};
use er_core::review::ErReview;
use er_core::review_rounds::ReviewRounds;
use er_core::slug::{branch_declaration_is_real, storage_branches_match, summary_declares_branch};
use er_core::tour::ErTour;
use std::collections::HashMap;
use std::path::Path;

fn load_summary(er_dir: &str) -> Option<String> {
    if er_dir.is_empty() {
        return None;
    }
    let store = crate::layout::store();
    let scope = crate::Scope::dir(er_dir).ok()?;
    let file = crate::RelPath::new("summary.md").ok()?;
    match store.read_text(&scope, &file).ok()? {
        crate::Loaded::Found(stored) => Some(stored.value),
        _ => None,
    }
}

pub fn artifacts_branch_mismatch(er_dir: &Path, scope: &str) -> bool {
    if !branch_declaration_is_real(scope) {
        return false;
    }
    if let Some(review) = er_dir
        .to_str()
        .and_then(|dir| crate::layout::read_found::<ErReview>(dir, ()))
    {
        if branch_declaration_is_real(&review.head_branch)
            && !storage_branches_match(scope, &review.head_branch)
        {
            return true;
        }
    }
    if let Some(content) = er_dir.to_str().and_then(load_summary) {
        if let Some(declared) = summary_declares_branch(&content) {
            if branch_declaration_is_real(&declared) && !storage_branches_match(scope, &declared) {
                return true;
            }
        }
    }
    false
}

pub fn load_ai_state(er_dir: &str, current_diff_hash: &str, branch_scope: Option<&str>) -> AiState {
    let overlay = super::arbiter::arbiter_overlay_stamp(er_dir);
    load_ai_state_with_arbiter(er_dir, current_diff_hash, branch_scope, overlay.as_deref())
}

pub fn load_ai_state_with_arbiter(
    er_dir: &str,
    current_diff_hash: &str,
    branch_scope: Option<&str>,
    overlay: Option<&[u8]>,
) -> AiState {
    load_with_checks(er_dir, current_diff_hash, branch_scope, overlay, |_| true)
}

// ADR 0142
pub fn load_ai_state_with_checks(
    er_dir: &str,
    current_diff_hash: &str,
    counts: impl Fn(&er_core::accepted_validation::AcceptedOutcome) -> bool,
) -> AiState {
    let overlay = super::arbiter::arbiter_overlay_stamp(er_dir);
    load_with_checks(er_dir, current_diff_hash, None, overlay.as_deref(), counts)
}

fn load_with_checks(
    er_dir: &str,
    current_diff_hash: &str,
    branch_scope: Option<&str>,
    overlay: Option<&[u8]>,
    counts: impl Fn(&er_core::accepted_validation::AcceptedOutcome) -> bool,
) -> AiState {
    let mut state = AiState::default();
    let er_path = Path::new(er_dir);

    if let Some(scope) = branch_scope {
        if artifacts_branch_mismatch(er_path, scope) {
            return state;
        }
    }

    let (mut general, advanced_from) = load_composed_general(er_dir, current_diff_hash);
    let stale = |hash: &str| hash != current_diff_hash && advanced_from.as_deref() != Some(hash);

    let validation = crate::layout::read_found::<er_core::validation::ValidationReview>(er_dir, ());
    if let (Some(general), Some(validation)) = (general.as_mut(), validation.as_ref()) {
        er_core::validation::adopt_validation_hash(general, validation, current_diff_hash);
    }

    let store = crate::layout::store();
    let scope = crate::Scope::dir(er_dir).ok();

    if let Some(scope) = &scope {
        if let Ok(crate::Loaded::Found(stored)) = super::checklist_store::load_order(&store, scope)
        {
            let order = stored.value;
            if !state.is_stale && stale(&order.diff_hash) {
                state.is_stale = true;
            }
            state.order = Some(order);
        }
    }

    if let Some(content) = load_summary(er_dir) {
        if !content.trim().is_empty() {
            state.summary = Some(content);
        }
    }

    if let Some(scope) = &scope {
        if let Ok(crate::Loaded::Found(stored)) =
            super::checklist_store::load_checklist(&store, scope)
        {
            let checklist = stored.value;
            if !state.is_stale && stale(&checklist.diff_hash) {
                state.is_stale = true;
            }
            state.checklist = Some(checklist);
        }
    }

    if let Some(scope) = &scope {
        if let Ok(crate::Loaded::Found(stored)) =
            super::annotation_store::load_questions(&store, scope)
        {
            state.questions = Some(stored.value);
        }
        if let Ok(crate::Loaded::Found(stored)) = super::annotation_store::load_notes(&store, scope)
        {
            state.notes = Some(stored.value);
        }
        if let Ok(crate::Loaded::Found(stored)) =
            super::annotation_store::load_github_comments(&store, scope)
        {
            state.github_comments = Some(stored.value);
        }
    }

    let experts = load_composed_experts(er_dir, current_diff_hash);
    let review_hash = general
        .as_ref()
        .map(|review| review.diff_hash.as_str())
        .unwrap_or("");
    for expert in &experts {
        if !er_core::experts::expert_hash_accepted(expert, review_hash, current_diff_hash) {
            continue;
        }
        let summary = expert.summary.trim();
        if summary.is_empty() {
            continue;
        }
        if let Some(def) = expert_by_id(&expert.expert_id) {
            state
                .agent_summaries
                .insert(def.label.to_string(), summary.to_string());
        }
    }

    if let Some(triage) = load_triage_review(er_dir) {
        if stale(&triage.diff_hash) {
            state.is_stale = true;
        }
        state.triage = Some(triage);
    }

    let mut professor = load_professor_review(er_dir);
    if let Some(overlay) =
        crate::layout::read_found::<er_core::scoped::ScopedProfessorReview>(er_dir, ())
    {
        er_core::scoped::apply_scoped_professor(&mut professor, &overlay);
    }
    if let Some(prof) = professor.as_ref() {
        let summary = prof.summary.trim();
        if prof.diff_hash == current_diff_hash && !summary.is_empty() {
            state.agent_summaries.insert(
                er_core::professor::PROFESSOR_LABEL.to_string(),
                summary.to_string(),
            );
        }
    }

    let arbiter = overlay.and_then(|bytes| {
        let value = serde_json::from_slice(bytes).ok()?;
        match crate::envelope::parse::<er_core::arbiter::ArbiterReview>(value) {
            crate::Loaded::Found(stored) => Some(stored.value),
            _ => None,
        }
    });

    let accepted =
        crate::layout::read_found::<er_core::accepted_findings::AcceptedFindings>(er_dir, ())
            .map(|artifact| artifact.findings)
            .unwrap_or_default();

    let accepted_outcomes =
        crate::layout::read_found::<er_core::accepted_validation::AcceptedValidation>(er_dir, ())
            .map(|artifact| artifact.outcomes)
            .unwrap_or_default()
            .into_iter()
            .filter(counts)
            .collect::<Vec<_>>();

    let rounds = super::review_rounds::load_review_rounds(er_dir);
    let dispositions =
        crate::layout::read_found::<er_core::dispositions::FindingDispositions>(er_dir, ());
    let dismissed = rounds
        .as_ref()
        .and(dispositions.as_ref())
        .map(er_core::review_rounds::dismissals)
        .unwrap_or_default();

    let projection =
        er_core::projection::build_findings_projection(er_core::projection::ProjectionInputs {
            general,
            accepted: &accepted,
            accepted_outcomes: &accepted_outcomes,
            experts: &experts,
            professor: professor.as_ref(),
            arbiter: arbiter.as_ref(),
            validation: validation.as_ref(),
            rounds: rounds.as_ref(),
            dismissed: &dismissed,
            current_diff_hash,
        });
    let review_stale = projection
        .review
        .as_ref()
        .is_some_and(|review| review.diff_hash != current_diff_hash);
    state.is_stale |= review_stale;
    state.review = projection.review;
    state.arbiter_effect = projection.arbiter_effect;
    state.arbiter_graded_keys = projection.arbiter_graded_keys;
    state.arbiter_verdicts = projection.arbiter_verdicts;
    state.validation_effect = projection.validation_effect;
    state.repeat_effect = projection.repeat_effect;
    state.rounds = rounds;
    state.unchecked_accepted = er_core::accepted_validation::unchecked_ids(
        &accepted,
        &accepted_outcomes,
        current_diff_hash,
    );
    state.dispositions = dispositions;

    state.diagrams = load_diagrams(er_dir, current_diff_hash);

    state
}

// ADR 0107
pub fn load_composed_general(
    er_dir: &str,
    current_diff_hash: &str,
) -> (Option<ErReview>, Option<String>) {
    let mut general = crate::layout::read_found::<ErReview>(er_dir, ());
    let Some(overlay) = crate::layout::read_found::<er_core::scoped::ScopedReview>(er_dir, ())
    else {
        return (general, None);
    };
    if !er_core::scoped::apply_scoped_review(&mut general, &overlay)
        || overlay.diff_hash != current_diff_hash
    {
        return (general, None);
    }
    let advances = general.as_ref().is_some_and(|review| {
        review.diff_hash != current_diff_hash
            && file_hashes_at(er_dir, current_diff_hash).is_some_and(|current| {
                er_core::scoped::base_survives_outside_scope(
                    &review.file_hashes,
                    review.files.keys(),
                    &overlay.scope_paths,
                    &current,
                )
            })
    });
    let advanced_from = general
        .as_mut()
        .filter(|_| advances)
        .map(|review| std::mem::replace(&mut review.diff_hash, current_diff_hash.to_string()));
    (general, advanced_from)
}

// ADR 0107
pub fn load_composed_experts(er_dir: &str, current_diff_hash: &str) -> Vec<ExpertReview> {
    let mut experts = load_expert_reviews(er_dir);
    let current = std::cell::OnceCell::new();
    for overlay in load_scoped_expert_overlays(er_dir) {
        if !er_core::scoped::apply_scoped_expert(&mut experts, &overlay)
            || overlay.diff_hash != current_diff_hash
        {
            continue;
        }
        let Some(expert) = experts
            .iter_mut()
            .find(|expert| expert.expert_id == overlay.expert_id)
        else {
            continue;
        };
        if expert.diff_hash == current_diff_hash {
            continue;
        }
        let Some(current) = current
            .get_or_init(|| file_hashes_at(er_dir, current_diff_hash))
            .as_ref()
        else {
            continue;
        };
        let survives = base_file_hashes(er_dir, &expert.diff_hash).is_some_and(|base| {
            er_core::scoped::base_survives_outside_scope(
                &base,
                expert.files.keys(),
                &overlay.scope_paths,
                current,
            )
        });
        if survives {
            expert.diff_hash = current_diff_hash.to_string();
        }
    }
    experts
}

fn file_hashes_at(er_dir: &str, diff_hash: &str) -> Option<HashMap<String, String>> {
    if let Some(rounds) = crate::layout::read_found::<ReviewRounds>(er_dir, ()) {
        let recorded = rounds
            .pending
            .iter()
            .filter(|pending| pending.diff_hash == diff_hash)
            .map(|pending| &pending.file_hashes)
            .chain(
                rounds
                    .rounds
                    .iter()
                    .rev()
                    .filter(|round| round.diff_hash == diff_hash)
                    .map(|round| &round.file_hashes),
            )
            .find(|hashes| !hashes.is_empty());
        if let Some(hashes) = recorded {
            return Some(hashes.clone().into_iter().collect());
        }
    }
    if super::prepared_inputs::diff_tmp_hash(er_dir).as_deref() != Some(diff_hash) {
        return None;
    }
    let raw = super::prepared_inputs::read_diff_tmp(er_dir).ok()?;
    Some(er_core::hash::compute_per_file_hashes(&raw))
}

fn base_file_hashes(er_dir: &str, diff_hash: &str) -> Option<HashMap<String, String>> {
    file_hashes_at(er_dir, diff_hash).or_else(|| {
        crate::layout::read_found::<ErReview>(er_dir, ())
            .filter(|review| review.diff_hash == diff_hash && !review.file_hashes.is_empty())
            .map(|review| review.file_hashes)
    })
}

fn load_scoped_expert_overlays(er_dir: &str) -> Vec<er_core::scoped::ScopedExpertReview> {
    if er_dir.is_empty() {
        return Vec::new();
    }
    let store = crate::layout::store();
    let Ok(scope) = crate::Scope::dir(er_dir) else {
        return Vec::new();
    };
    let Ok(slots) = store.list::<er_core::scoped::ScopedExpertReview>(&scope) else {
        return Vec::new();
    };
    slots
        .into_iter()
        .filter_map(|slot| {
            crate::layout::read_found::<er_core::scoped::ScopedExpertReview>(er_dir, slot)
        })
        .collect()
}

pub fn load_tour_sidecar(dir: &str, name: &str) -> Option<ErTour> {
    if name != "tour.json" {
        return None;
    }
    crate::layout::read_found::<ErTour>(dir, ())
}

pub fn load_diagrams(er_dir: &str, current_diff_hash: &str) -> Vec<ErDiagram> {
    if er_dir.is_empty() {
        return Vec::new();
    }
    let store = crate::layout::store();
    let Ok(scope) = crate::Scope::dir(er_dir) else {
        return Vec::new();
    };
    let Ok(slots) = store.list::<ErDiagram>(&scope) else {
        return Vec::new();
    };
    let mut out: Vec<ErDiagram> = Vec::new();
    for slot in slots {
        let Some(mut diagram) = crate::layout::read_found::<ErDiagram>(er_dir, slot.clone()) else {
            continue;
        };
        if diagram.mermaid.trim().is_empty() {
            continue;
        }
        diagram.id = slot.as_str().to_string();
        diagram.stale = diagram.diff_hash != current_diff_hash;
        out.push(diagram);
    }
    out.sort_by(|a, b| {
        let rank = |d: &ErDiagram| match d.kind.as_str() {
            k if k == DIAGRAM_KIND_MENTAL_MODEL => 0,
            k if k == DIAGRAM_KIND_SUBSYSTEMS => 1,
            k if k == DIAGRAM_KIND_FLOWS => 2,
            _ => 3,
        };
        rank(a)
            .cmp(&rank(b))
            .then_with(|| b.created_at.cmp(&a.created_at))
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{write_sidecar_json, write_sidecar_json_slot};
    use serde_json::json;

    #[test]
    fn load_ai_state_ignores_feedback_json() {
        let dir = tempfile::tempdir().unwrap();
        crate::root::with_test_storage_root(dir.path(), || {
            let er_dir = dir.path().to_str().unwrap();
            std::fs::write(
            dir.path().join("feedback.json"),
            r#"{"version":1,"diff_hash":"h","comments":[{"id":"fb-1","file":"a.rs","hunk_index":0,"comment":"old"}]}"#,
        )
        .unwrap();
            let state = load_ai_state(er_dir, "h", None);
            assert!(state.find_comment("fb-1").is_none());
            assert!(state.comments_for_hunk("a.rs", 0).is_empty());
        });
    }

    #[test]
    fn load_ai_state_hides_a_key_dismissed_before_the_latest_round() {
        let dir = tempfile::tempdir().unwrap();
        crate::root::with_test_storage_root(dir.path(), || {
            let er_dir = dir.path().to_str().unwrap();
            write_sidecar_json::<ErReview>(
                dir.path(),
                json!({
                    "version": 1, "diff_hash": "h", "files": { "src/a.rs": { "risk": "high", "findings": [
                        { "id": "f-1", "severity": "high", "title": "claim", "line_start": 3 },
                        { "id": "f-2", "severity": "high", "title": "fixed before", "line_start": 9 }
                    ] } }
                }),
            );
            write_sidecar_json::<er_core::dispositions::FindingDispositions>(
                dir.path(),
                json!({ "dispositions": [
                    { "key": "k1", "file": "src/a.rs", "title": "claim", "kind": "wrong",
                      "recorded_at": "2026-12-02T00:00:00Z" },
                    { "key": "k2", "file": "src/a.rs", "title": "fixed before", "kind": "fixed",
                      "recorded_at": "2026-12-02T00:00:00Z" }
                ] }),
            );
            let without_rounds = load_ai_state(er_dir, "h", None);
            assert_eq!(
                without_rounds.repeat_effect,
                er_core::review_rounds::RepeatEffect::default()
            );
            write_sidecar_json::<er_core::review_rounds::ReviewRounds>(
                dir.path(),
                json!({ "rounds": [
                    { "n": 1, "started_at": "2026-12-01T00:00:00Z" },
                    { "n": 2, "started_at": "2026-12-03T00:00:00Z" }
                ] }),
            );

            let state = load_ai_state(er_dir, "h", None);

            assert_eq!(state.repeat_effect.not_posted, 1);
            assert_eq!(state.repeat_effect.recurring, 1);
            let rows = &state.review.expect("a review").files["src/a.rs"].findings;
            assert!(!rows[0].is_active());
            assert!(rows[1].is_active() && rows[1].recurring);
        });
    }

    fn project_rows(
        review: ErReview,
        accepted: &[er_core::accepted_findings::AcceptedFinding],
    ) -> ErReview {
        let mut projection =
            er_core::projection::build_findings_projection(er_core::projection::ProjectionInputs {
                general: Some(review),
                accepted,
                accepted_outcomes: &[],
                experts: &[],
                professor: None,
                arbiter: None,
                validation: None,
                rounds: None,
                dismissed: &[],
                current_diff_hash: "hash",
            });
        projection.review.take().expect("a projected review")
    }

    #[test]
    fn an_imported_row_without_an_artifact_keeps_its_text_and_raisers_but_loses_providers() {
        let dir = tempfile::tempdir().unwrap();
        let review: ErReview = serde_json::from_value(json!({
            "version": 1,
            "diff_hash": "hash",
            "files": { "src/a.rs": { "risk": "high", "findings": [{
                "id": "arena-run-1-f1", "severity": "high", "title": "claim",
                "line_start": 9, "lens": "general", "raised_by": ["general"],
                "providers": ["producer-forgery"]
            }] } }
        }))
        .unwrap();
        let run_dir = dir.path().join("arena/run-1");
        std::fs::create_dir_all(&run_dir).unwrap();
        std::fs::write(
            run_dir.join("run.json"),
            serde_json::to_vec(&json!({
                "id": "run-1", "diff_hash": "hash",
                "reviewers": [{ "id": "reviewer-security", "provider_id": "provider-a", "agent_kind": "expert:security" }],
                "findings": [{ "id": "f1", "file": "src/a.rs", "line": 9, "raised_by": ["reviewer-security"], "accepted_at": "now" }],
                "accepted_finding_ids": ["f1"]
            }))
            .unwrap(),
        )
        .unwrap();

        let review = project_rows(review, &[]);
        let finding = &review.files["src/a.rs"].findings[0];
        assert!(
            finding.providers.is_empty(),
            "the run read no longer restores provider pills"
        );
        assert_eq!(
            finding.raised_by,
            ["general"],
            "the row keeps what review.json holds"
        );
        assert_eq!(finding.lens, "general");
        assert_eq!(finding.title, "claim");
    }

    #[test]
    fn accepted_rows_restore_providers_from_the_artifact_without_a_run_directory() {
        let dir = tempfile::tempdir().unwrap();
        let review: ErReview = serde_json::from_value(json!({
            "version": 1, "diff_hash": "hash", "files": {}
        }))
        .unwrap();
        let accepted: er_core::accepted_findings::AcceptedFinding = serde_json::from_value(json!({
            "file": "src/a.rs",
            "run_finding_id": "f1",
            "run_id": "run-1",
            "run_diff_hash": "hash",
            "accepted_at": "now",
            "providers": ["provider-a"],
            "finding": {
                "id": "arena-run-1-f1", "severity": "high", "title": "claim",
                "line_start": 9, "lens": "general", "raised_by": ["general"]
            }
        }))
        .unwrap();

        let review = project_rows(review, std::slice::from_ref(&accepted));
        let finding = &review.files["src/a.rs"].findings[0];
        assert_eq!(finding.id, "arena-run-1-f1");
        assert_eq!(finding.providers, ["provider-a"]);
        assert!(!dir.path().join("arena").exists());
    }

    #[test]
    fn arbiter_verdicts_follow_matching_review_identity_without_line_anchor() {
        let dir = tempfile::tempdir().unwrap();
        crate::root::with_test_storage_root(dir.path(), || {
            let path = dir.path();
            let key = er_core::identity::finding_key("src/a.rs", None, None, "claim");
            write_sidecar_json::<ErReview>(
                path,
                json!({
                    "version": 1, "diff_hash": "hash",
                    "files": { "src/a.rs": { "risk": "medium", "findings": [
                        { "id": "f-1", "severity": "medium", "title": "claim", "line_start": null },
                        { "id": "f-2", "severity": "medium", "title": "other", "line_start": null }
                    ] } }
                }),
            );
            let write_arbiter = |hash| {
                write_sidecar_json::<er_core::arbiter::ArbiterReview>(
                    path,
                    json!({
                        "version": 1, "diff_hash": hash, "verdicts": [
                            { "id": key, "verdict": "escalated", "confidence": "informational" },
                            { "id": "orphan", "verdict": "kept" }
                        ]
                    }),
                );
            };
            write_arbiter("hash");
            let state = load_ai_state(path.to_str().unwrap(), "hash", None);
            assert_eq!(state.arbiter_verdicts.len(), 1);
            assert_eq!(
                state
                    .arbiter_verdicts
                    .get(&key)
                    .map(|(verdict, _)| *verdict),
                Some(er_core::arbiter::ArbiterRuling::Escalated)
            );
            write_arbiter("old-hash");
            let stale = load_ai_state(path.to_str().unwrap(), "hash", None);
            assert!(stale.arbiter_verdicts.is_empty());
        });
    }

    #[test]
    fn captured_arbiter_bytes_are_the_bytes_loaded() {
        let dir = tempfile::tempdir().unwrap();
        crate::root::with_test_storage_root(dir.path(), || {
            let path = dir.path();
            write_sidecar_json::<ErReview>(
                path,
                json!({"version":1,"diff_hash":"hash","files":{"a.rs":{"risk":"medium","findings":[{"id":"f","severity":"medium","title":"claim"}]}}}),
            );
            let key = er_core::identity::finding_key("a.rs", None, None, "claim");
            let overlay = |rationale| {
                write_sidecar_json::<er_core::arbiter::ArbiterReview>(
                    path,
                    json!({"version":1,"diff_hash":"hash","verdicts":[{"id": key,"verdict":"escalated","rationale":rationale}]}),
                );
            };
            overlay("A");
            let captured =
                super::super::arbiter::arbiter_overlay_stamp(path.to_str().unwrap()).unwrap();
            overlay("B");
            let state =
                load_ai_state_with_arbiter(path.to_str().unwrap(), "hash", None, Some(&captured));
            assert_eq!(state.arbiter_verdicts.get(&key).unwrap().1, "A");
        });
    }

    #[test]
    fn an_arbiter_from_a_newer_version_is_not_overlaid() {
        let dir = tempfile::tempdir().unwrap();
        crate::root::with_test_storage_root(dir.path(), || {
            let path = dir.path();
            write_sidecar_json::<ErReview>(
                path,
                json!({"version":1,"diff_hash":"hash","files":{"a.rs":{"risk":"medium","findings":[{"id":"f","severity":"medium","title":"claim"}]}}}),
            );
            let key = er_core::identity::finding_key("a.rs", None, None, "claim");
            std::fs::write(
            path.join("arbiter.json"),
            serde_json::json!({"version":2,"diff_hash":"hash","verdicts":[{"id": key,"verdict":"dropped","rationale":"no"}]}).to_string(),
        )
        .unwrap();
            let captured =
                super::super::arbiter::arbiter_overlay_stamp(path.to_str().unwrap()).unwrap();

            let state =
                load_ai_state_with_arbiter(path.to_str().unwrap(), "hash", None, Some(&captured));

            assert_eq!(
                state.arbiter_effect,
                er_core::arbiter::ArbiterEffect::default(),
                "a newer arbiter is ignored"
            );
            assert_eq!(
                state.review.expect("the review").files["a.rs"]
                    .findings
                    .len(),
                1
            );
        });
    }

    #[test]
    fn captured_newer_bytes_are_not_overlaid_after_a_rewrite() {
        let dir = tempfile::tempdir().unwrap();
        crate::root::with_test_storage_root(dir.path(), || {
            let path = dir.path();
            write_sidecar_json::<ErReview>(
                path,
                json!({"version":1,"diff_hash":"hash","files":{"a.rs":{"risk":"medium","findings":[{"id":"f","severity":"medium","title":"claim"}]}}}),
            );
            let key = er_core::identity::finding_key("a.rs", None, None, "claim");
            let arbiter = |version: u32, rationale: &str| serde_json::json!({"version":version,"diff_hash":"hash","verdicts":[{"id": key,"verdict":"dropped","rationale":rationale}]});
            std::fs::write(
                path.join("arbiter.json"),
                serde_json::to_vec(&arbiter(2, "from-v2")).unwrap(),
            )
            .unwrap();
            let captured =
                super::super::arbiter::arbiter_overlay_stamp(path.to_str().unwrap()).unwrap();
            std::fs::write(
                path.join("arbiter.json"),
                serde_json::to_vec(&arbiter(1, "from-v1")).unwrap(),
            )
            .unwrap();

            let state =
                load_ai_state_with_arbiter(path.to_str().unwrap(), "hash", None, Some(&captured));

            let applied: Vec<&str> = state
                .arbiter_verdicts
                .values()
                .map(|(_, rationale)| rationale.as_str())
                .collect();
            assert!(
                !applied.contains(&"from-v2"),
                "the captured version-2 bytes were overlaid: {applied:?}"
            );
        });
    }

    #[test]
    fn canonical_rows_collapse_only_for_keys_with_matching_arbiter_verdicts() {
        fn load_case(
            arbiter_hash: Option<&str>,
            verdict_target: &str,
        ) -> (tempfile::TempDir, AiState) {
            let dir = tempfile::tempdir().unwrap();
            let state = crate::root::with_test_storage_root(dir.path(), || {
                let er_dir = dir.path();
                write_sidecar_json::<ErReview>(
                    er_dir,
                    json!({
                        "version": 1,
                        "diff_hash": "hash",
                        "files": { "src/a.rs": { "risk": "high", "findings": [
                            { "id": "general-row", "severity": "high", "title": "same claim", "line_start": 9, "lens": "general", "raised_by": ["general"] },
                            { "id": "security-row", "severity": "high", "title": "same claim", "line_start": 9, "lens": "security", "raised_by": ["security"] },
                            { "id": "unrelated-a", "severity": "high", "title": "unrelated claim", "line_start": 4, "lens": "general", "raised_by": ["general"] }
                        ] } }
                    }),
                );
                if let Some(diff_hash) = arbiter_hash {
                    let (line, title, raised_by, providers) = if verdict_target == "duplicate-b" {
                        (
                            9,
                            "same claim",
                            json!(["general", "security"]),
                            json!(["provider-a", "provider-b"]),
                        )
                    } else {
                        (
                            4,
                            "unrelated claim",
                            json!(["general"]),
                            json!(["provider-a"]),
                        )
                    };
                    let key = er_core::identity::finding_key("src/a.rs", Some(line), None, title);
                    write_sidecar_json::<er_core::arbiter::ArbiterReview>(
                        er_dir,
                        json!({
                            "version": 1, "diff_hash": diff_hash, "run_id": "run-1",
                            "verdicts": [{ "id": key, "file": "src/a.rs", "verdict": "kept",
                                "confidence": "confirmed", "raised_by": raised_by, "providers": providers }]
                        }),
                    );
                }
                load_ai_state(er_dir.to_str().unwrap(), "hash", None)
            });
            (dir, state)
        }

        let (_valid_dir, valid) = load_case(Some("hash"), "duplicate-b");
        let rows = valid.review.as_ref().unwrap().files["src/a.rs"]
            .findings
            .iter()
            .map(|f| ("src/a.rs", f));
        let visible = er_core::ai_state::project_visible_findings(rows, &valid.arbiter_graded_keys);
        assert_eq!(visible.len(), 2);
        assert_eq!(visible[0].1.id, "general-row");
        assert!(visible[0].1.is_security_stage());
        assert_eq!(visible[0].1.raisers(), ["general", "security"]);
        assert_eq!(visible[0].1.providers, ["provider-a", "provider-b"]);

        let (_missing_dir, missing) = load_case(None, "duplicate-b");
        let rows = missing.review.as_ref().unwrap().files["src/a.rs"]
            .findings
            .iter()
            .map(|f| ("src/a.rs", f));
        assert_eq!(
            er_core::ai_state::project_visible_findings(rows, &missing.arbiter_graded_keys).len(),
            3
        );

        let (_stale_dir, stale) = load_case(Some("old-hash"), "duplicate-b");
        let rows = stale.review.as_ref().unwrap().files["src/a.rs"]
            .findings
            .iter()
            .map(|f| ("src/a.rs", f));
        assert_eq!(
            er_core::ai_state::project_visible_findings(rows, &stale.arbiter_graded_keys).len(),
            3
        );

        let (_partial_dir, partial) = load_case(Some("hash"), "unrelated-a");
        assert!(partial.arbiter_effect.graded());
        assert_eq!(partial.arbiter_graded_keys.len(), 1);
        let rows = partial.review.as_ref().unwrap().files["src/a.rs"]
            .findings
            .iter()
            .map(|f| ("src/a.rs", f));
        let visible =
            er_core::ai_state::project_visible_findings(rows, &partial.arbiter_graded_keys);
        assert_eq!(
            visible.len(),
            3,
            "grading unrelated A must not collapse duplicate B"
        );
        assert!(visible
            .iter()
            .any(|(_, finding)| finding.id == "general-row"));
        assert!(visible
            .iter()
            .any(|(_, finding)| finding.id == "security-row"));
    }

    #[test]
    fn load_ai_state_ignores_summary_only_wrong_branch() {
        let dir = tempfile::tempdir().unwrap();
        crate::root::with_test_storage_root(dir.path(), || {
            let er_dir = dir.path().to_str().unwrap();
            std::fs::write(
                dir.path().join("summary.md"),
                "# Branch Review: claude/dev-5067\n\nOld summary.",
            )
            .unwrap();
            let state = load_ai_state(er_dir, "abc", Some("dependabot/npm_and_yarn/foo"));
            assert!(state.review.is_none());
            assert!(state.summary.is_none());
        });
    }

    #[test]
    fn load_ai_state_keeps_review_with_unknown_head_branch() {
        let dir = tempfile::tempdir().unwrap();
        crate::root::with_test_storage_root(dir.path(), || {
            let er_dir = dir.path().to_str().unwrap();
            let review = serde_json::json!({
                "version": 1,
                "diff_hash": "abc",
                "head_branch": "unknown",
                "files": {
                    "a.rs": {
                        "risk": "low",
                        "findings": [{
                            "id": "f1",
                            "title": "t",
                            "description": "d",
                            "severity": "low",
                            "category": "logic",
                            "hunk_index": 0
                        }]
                    }
                }
            });
            write_sidecar_json::<ErReview>(dir.path(), review);

            let state = load_ai_state(er_dir, "abc", Some("mikkelam/dev-5713-add-outbox"));
            let review = state
                .review
                .expect("review must survive unknown head_branch");
            assert_eq!(review.files["a.rs"].findings.len(), 1);
            assert!(!state.is_stale);
        });
    }

    #[test]
    fn load_ai_state_keeps_review_with_negative_line_anchor() {
        let dir = tempfile::tempdir().unwrap();
        crate::root::with_test_storage_root(dir.path(), || {
            let er_dir = dir.path().to_str().unwrap();
            let review = serde_json::json!({
                "version": 1,
                "diff_hash": "abc",
                "files": {
                    "a.rs": {
                        "risk": "medium",
                        "findings": [{
                            "id": "f-1",
                            "title": "deleted-line finding",
                            "description": "d",
                            "severity": "medium",
                            "category": "testing",
                            "hunk_index": 3,
                            "line_start": -494
                        }]
                    }
                }
            });
            write_sidecar_json::<ErReview>(dir.path(), review);

            let state = load_ai_state(er_dir, "abc", None);
            let review = state
                .review
                .expect("review must survive a negative line anchor");
            let finding = &review.files["a.rs"].findings[0];
            assert_eq!(finding.line_start, None);
            assert_eq!(finding.hunk_index, Some(3));
            assert!(!state.is_stale);
        });
    }

    #[test]
    fn load_ai_state_skips_malformed_finding_keeps_rest() {
        let dir = tempfile::tempdir().unwrap();
        crate::root::with_test_storage_root(dir.path(), || {
            let er_dir = dir.path().to_str().unwrap();
            let review = serde_json::json!({
                "version": 1,
                "diff_hash": "abc",
                "files": {
                    "a.rs": {
                        "risk": "low",
                        "findings": [
                            {
                                "id": "f-bad",
                                "title": "t",
                                "severity": "catastrophic",
                                "hunk_index": 0
                            },
                            {
                                "id": "f-good",
                                "title": "t",
                                "description": "d",
                                "severity": "low",
                                "category": "logic",
                                "hunk_index": 1,
                                "line_start": 12
                            }
                        ]
                    }
                }
            });
            write_sidecar_json::<ErReview>(dir.path(), review);

            let state = load_ai_state(er_dir, "abc", None);
            let review = state.review.expect("review must survive one bad finding");
            let findings = &review.files["a.rs"].findings;
            assert_eq!(findings.len(), 1);
            assert_eq!(findings[0].id, "f-good");
            assert_eq!(findings[0].line_start, Some(12));
        });
    }

    #[test]
    fn load_ai_state_keeps_review_with_placeholder_head_branch() {
        let dir = tempfile::tempdir().unwrap();
        crate::root::with_test_storage_root(dir.path(), || {
            let er_dir = dir.path().to_str().unwrap();
            let review = serde_json::json!({
                "version": 1,
                "diff_hash": "abc",
                "head_branch": "<head branch if known>",
                "files": {}
            });
            write_sidecar_json::<ErReview>(dir.path(), review);

            let state = load_ai_state(er_dir, "abc", Some("feature/x"));
            let r = state.review.expect("placeholder-head review should load");
            assert_eq!(r.diff_hash, "abc");
            assert!(r.files.is_empty());
            assert!(!state.is_stale);
        });
    }

    fn write_review_for_head(dir: &std::path::Path, head_branch: &str) {
        let review = serde_json::json!({
            "version": 1,
            "diff_hash": "abc",
            "head_branch": head_branch,
            "files": {
                "tests/test_bots.py": {
                    "risk": "low",
                    "findings": [{
                        "id": "f-1",
                        "title": "Add coverage for superuser branch",
                        "description": "d",
                        "severity": "low",
                        "category": "testing",
                        "hunk_index": 0
                    }]
                }
            }
        });
        write_sidecar_json::<ErReview>(dir, review);
        std::fs::write(dir.join("summary.md"), "Adds the managing group.\n").unwrap();
    }

    #[test]
    fn load_ai_state_keeps_review_when_scope_is_pr_placeholder() {
        let dir = tempfile::tempdir().unwrap();
        crate::root::with_test_storage_root(dir.path(), || {
            write_review_for_head(dir.path(), "fix/superviewer-manager");

            let state = load_ai_state(dir.path().to_str().unwrap(), "abc", Some("pr/1560"));
            let review = state
                .review
                .expect("placeholder scope must not discard the review");
            assert_eq!(review.files["tests/test_bots.py"].findings.len(), 1);
            assert_eq!(state.summary.as_deref(), Some("Adds the managing group.\n"));
            assert!(!state.is_stale);
        });
    }

    #[test]
    fn load_ai_state_keeps_review_whose_stored_head_is_pr_placeholder() {
        let dir = tempfile::tempdir().unwrap();
        crate::root::with_test_storage_root(dir.path(), || {
            write_review_for_head(dir.path(), "pr/1560");

            let state = load_ai_state(
                dir.path().to_str().unwrap(),
                "abc",
                Some("fix/superviewer-manager"),
            );
            assert!(
                state.review.is_some(),
                "stored pr/<N> label is not a branch"
            );
            assert!(state.summary.is_some());
        });
    }

    #[test]
    fn load_ai_state_keeps_an_earlier_expert_marked_beside_the_same_generation_one() {
        let dir = tempfile::tempdir().unwrap();
        crate::root::with_test_storage_root(dir.path(), || {
            let review = serde_json::json!({
                "version": 1,
                "diff_hash": "scoped",
                "head_branch": "",
                "files": {}
            });
            write_sidecar_json::<ErReview>(dir.path(), review);
            let expert = |id: &str, hash: &str, summary: &str| {
                serde_json::json!({
                    "version": 1,
                    "expert_id": id,
                    "diff_hash": hash,
                    "summary": summary,
                    "files": {
                        "m.sql": {
                            "findings": [{
                                "id": "1",
                                "title": "t",
                                "description": "d",
                                "severity": "medium",
                                "category": "correctness",
                                "hunk_index": 0
                            }]
                        }
                    }
                })
            };
            write_sidecar_json_slot::<er_core::experts::ExpertReview>(
                dir.path(),
                crate::ExpertId::new("reliability").unwrap(),
                expert("reliability", "scoped", "Rel summary"),
            );
            write_sidecar_json_slot::<er_core::experts::ExpertReview>(
                dir.path(),
                crate::ExpertId::new("security").unwrap(),
                expert("security", "older", "Old summary"),
            );

            let state = load_ai_state(dir.path().to_str().unwrap(), "full", None);
            assert!(
                state.is_stale,
                "filtered-diff hash never matches the full tab diff"
            );
            let review = state.review.expect("review loads even when stale");
            let ids: Vec<(&str, bool)> = review.files["m.sql"]
                .findings
                .iter()
                .map(|f| (f.id.as_str(), f.earlier_review))
                .collect();
            assert_eq!(
                ids,
                vec![("rel-1", false), ("sec-1", true)],
                "same-generation expert merged, older one kept and marked"
            );
            let summaries: Vec<&str> = state.agent_summaries.values().map(String::as_str).collect();
            assert!(summaries.contains(&"Rel summary"));
            assert!(
                !summaries.contains(&"Old summary"),
                "an earlier run's summary is not shown unmarked"
            );
        });
    }

    #[test]
    fn an_earlier_professor_keeps_its_findings_marked_but_not_its_summary() {
        let dir = tempfile::tempdir().unwrap();
        crate::root::with_test_storage_root(dir.path(), || {
            write_sidecar_json::<er_core::professor::ProfessorReview>(
                dir.path(),
                serde_json::json!({
                    "version": 1,
                    "diff_hash": "old",
                    "summary": "Old professor summary",
                    "files": {
                        "a.rs": {"findings": [{"id": "1", "title": "insight", "severity": "info", "hunk_index": 0, "line_start": 1}]}
                    }
                }),
            );
            let state = load_ai_state(dir.path().to_str().unwrap(), "new", None);
            let review = state.review.expect("earlier professor findings are kept");
            let marks: Vec<(&str, bool)> = review.files["a.rs"]
                .findings
                .iter()
                .map(|f| (f.id.as_str(), f.earlier_review))
                .collect();
            assert_eq!(marks, vec![("prof-1", true)]);
            assert!(state.agent_summaries.is_empty());
        });
    }

    #[test]
    fn a_new_run_of_a_lens_replaces_its_earlier_findings() {
        let dir = tempfile::tempdir().unwrap();
        crate::root::with_test_storage_root(dir.path(), || {
            let expert = |hash: &str, finding_id: &str| {
                serde_json::json!({
                    "version": 1,
                    "expert_id": "security",
                    "diff_hash": hash,
                    "files": {
                        "a.rs": {
                            "findings": [{
                                "id": finding_id,
                                "title": finding_id,
                                "severity": "medium",
                                "hunk_index": 0
                            }]
                        }
                    }
                })
            };
            let slot = || crate::ExpertId::new("security").unwrap();
            write_sidecar_json_slot::<er_core::experts::ExpertReview>(
                dir.path(),
                slot(),
                expert("old", "1"),
            );
            let er_dir = dir.path().to_str().unwrap();
            let earlier = load_ai_state(er_dir, "new", None).review.unwrap();
            let marks: Vec<(&str, bool)> = earlier.files["a.rs"]
                .findings
                .iter()
                .map(|f| (f.id.as_str(), f.earlier_review))
                .collect();
            assert_eq!(marks, vec![("sec-1", true)]);

            write_sidecar_json_slot::<er_core::experts::ExpertReview>(
                dir.path(),
                slot(),
                expert("new", "2"),
            );
            let rerun = load_ai_state(er_dir, "new", None).review.unwrap();
            let marks: Vec<(&str, bool)> = rerun.files["a.rs"]
                .findings
                .iter()
                .map(|f| (f.id.as_str(), f.earlier_review))
                .collect();
            assert_eq!(marks, vec![("sec-2", false)]);
        });
    }

    #[test]
    fn a_review_json_with_another_diff_hash_loads_as_stale() {
        let dir = tempfile::tempdir().unwrap();
        crate::root::with_test_storage_root(dir.path(), || {
            let review = serde_json::json!({
                "version": 1,
                "diff_hash": "old",
                "files": {
                    "a.rs": {
                        "risk": "medium",
                        "findings": [{
                            "id": "1",
                            "title": "claim",
                            "severity": "medium",
                            "hunk_index": 0
                        }]
                    }
                }
            });
            write_sidecar_json::<ErReview>(dir.path(), review);

            let state = load_ai_state(dir.path().to_str().unwrap(), "new", None);

            assert!(state.is_stale);
            let review = state.review.expect("a stale review still loads");
            assert_eq!(review.diff_hash, "old");
            assert_eq!(review.files["a.rs"].findings.len(), 1);
        });
    }

    #[test]
    fn a_changes_only_overlay_on_the_current_diff_reads_as_up_to_date() {
        let dir = tempfile::tempdir().unwrap();
        crate::root::with_test_storage_root(dir.path(), || {
            let row = |title: &str| json!({"id": title, "title": title, "severity": "medium", "line_start": 1});
            write_sidecar_json::<ErReview>(
                dir.path(),
                json!({
                    "version": 1, "diff_hash": "old", "created_at": "t0",
                    "file_hashes": {"a.rs": "a0", "b.rs": "b0"},
                    "files": {
                        "a.rs": {"risk": "medium", "findings": [row("Old A")]},
                        "b.rs": {"risk": "medium", "findings": [row("Kept B")]}
                    }
                }),
            );
            write_sidecar_json::<er_core::checklist::ErOrder>(
                dir.path(),
                json!({"version": 1, "diff_hash": "old", "order": []}),
            );
            let overlay = |diff_hash: &str| {
                json!({
                    "version": 1, "diff_hash": diff_hash,
                    "file_hashes": {"a.rs": "a1"},
                    "files": {"a.rs": {"risk": "medium", "findings": [row("New A")]}},
                    "scope_paths": ["a.rs"],
                    "base_diff_hash": "old", "base_created_at": "t0",
                    "host_stamped": true
                })
            };
            let bucket = dir.path().to_str().unwrap();
            write_sidecar_json::<ReviewRounds>(
                dir.path(),
                json!({"rounds": [{"n": 2, "diff_hash": "new", "file_hashes": {"a.rs": "a1", "b.rs": "b0"}}]}),
            );

            write_sidecar_json::<er_core::scoped::ScopedReview>(dir.path(), overlay("new"));
            let state = load_ai_state(bucket, "new", None);
            assert!(!state.is_stale);
            let review = state.review.expect("the composed review");
            assert_eq!(review.diff_hash, "new");
            assert_eq!(review.files["a.rs"].findings[0].title, "New A");
            assert_eq!(review.files["b.rs"].findings[0].title, "Kept B");

            write_sidecar_json::<er_core::scoped::ScopedReview>(dir.path(), overlay("filtered"));
            let state = load_ai_state(bucket, "new", None);
            assert!(state.is_stale);
            assert_eq!(state.review.expect("still loads").diff_hash, "old");
        });
    }

    #[test]
    fn a_base_file_that_left_the_diff_blocks_the_advance() {
        let dir = tempfile::tempdir().unwrap();
        crate::root::with_test_storage_root(dir.path(), || {
            let held = dir.path().join("bucket");
            std::fs::create_dir_all(&held).unwrap();
            let bucket = held.to_str().unwrap();
            let only_a = "diff --git a/a.rs b/a.rs\n--- a/a.rs\n+++ b/a.rs\n@@ -1 +1 @@\n-a\n+a1\n";
            let current = er_core::hash::compute_diff_hash(only_a);
            std::fs::write(held.join("diff-tmp"), only_a).unwrap();
            std::fs::write(held.join(".diff-tmp.sha256"), &current).unwrap();
            let current_a = er_core::hash::compute_per_file_hashes(only_a)["a.rs"].clone();
            let row = |title: &str| json!({"id": title, "title": title, "severity": "medium", "line_start": 1});
            let review = |with_x: bool| {
                let mut files = json!({"a.rs": {"risk": "medium", "findings": [row("Old A")]}});
                let mut hashes = json!({"a.rs": "a0"});
                if with_x {
                    files["x.rs"] = json!({"risk": "medium", "findings": [row("Gone X")]});
                    hashes["x.rs"] = json!("x0");
                }
                json!({
                    "version": 1, "diff_hash": "H0", "created_at": "t0",
                    "file_hashes": hashes, "files": files
                })
            };
            for (kind, value) in [
                (
                    "triage",
                    json!({"version": 1, "diff_hash": "H0", "verdict": {"primary": "general"}}),
                ),
                (
                    "order",
                    json!({"version": 1, "diff_hash": "H0", "order": []}),
                ),
                (
                    "checklist",
                    json!({"version": 1, "diff_hash": "H0", "items": []}),
                ),
            ] {
                match kind {
                    "triage" => write_sidecar_json::<er_core::triage::TriageReview>(&held, value),
                    "order" => write_sidecar_json::<er_core::checklist::ErOrder>(&held, value),
                    _ => write_sidecar_json::<er_core::checklist::ErChecklist>(&held, value),
                }
            }
            write_sidecar_json::<er_core::scoped::ScopedReview>(
                &held,
                json!({
                    "version": 1, "diff_hash": current,
                    "file_hashes": {"a.rs": current_a},
                    "files": {"a.rs": {"risk": "medium", "findings": [row("New A")]}},
                    "scope_paths": ["a.rs"],
                    "base_diff_hash": "H0", "base_created_at": "t0",
                    "host_stamped": true
                }),
            );

            write_sidecar_json::<ErReview>(&held, review(true));
            let state = load_ai_state(bucket, &current, None);
            assert!(
                state.is_stale,
                "rows for a file that left the diff read as fresh"
            );
            let review_held = state.review.expect("still loads");
            assert_eq!(review_held.diff_hash, "H0");
            assert_eq!(review_held.files["x.rs"].findings[0].title, "Gone X");

            write_sidecar_json::<ErReview>(&held, review(false));
            let state = load_ai_state(bucket, &current, None);
            assert!(!state.is_stale);
            assert_eq!(
                state.review.expect("the composed review").diff_hash,
                current
            );
        });
    }

    #[test]
    fn a_base_file_key_with_no_hash_blocks_the_advance() {
        let dir = tempfile::tempdir().unwrap();
        crate::root::with_test_storage_root(dir.path(), || {
            let bucket = dir.path().to_str().unwrap();
            let row = |title: &str| json!({"id": title, "title": title, "severity": "medium", "line_start": 1});
            write_sidecar_json::<ReviewRounds>(
                dir.path(),
                json!({"rounds": [{"n": 2, "diff_hash": "new", "file_hashes": {"a.rs": "a1"}}]}),
            );
            write_sidecar_json::<er_core::checklist::ErOrder>(
                dir.path(),
                json!({"version": 1, "diff_hash": "old", "order": []}),
            );
            write_sidecar_json::<er_core::scoped::ScopedReview>(
                dir.path(),
                json!({
                    "version": 1, "diff_hash": "new",
                    "file_hashes": {"a.rs": "a1"},
                    "files": {"a.rs": {"risk": "medium", "findings": [row("New A")]}},
                    "scope_paths": ["a.rs"],
                    "base_diff_hash": "old", "base_created_at": "t0",
                    "host_stamped": true
                }),
            );
            let review = |files: serde_json::Value| {
                json!({
                    "version": 1, "diff_hash": "old", "created_at": "t0",
                    "file_hashes": {"a.rs": "a0"}, "files": files
                })
            };

            write_sidecar_json::<ErReview>(
                dir.path(),
                review(json!({
                    "a.rs": {"risk": "medium", "findings": [row("Old A")]},
                    "notes.md": {"risk": "low", "findings": [row("Not in the diff")]}
                })),
            );
            let state = load_ai_state(bucket, "new", None);
            assert!(
                state.is_stale,
                "a row for a file outside the diff read as fresh"
            );
            assert_eq!(state.review.expect("still loads").diff_hash, "old");

            write_sidecar_json::<ErReview>(
                dir.path(),
                review(json!({"a.rs": {"risk": "medium", "findings": [row("Old A")]}})),
            );
            assert!(!load_ai_state(bucket, "new", None).is_stale);
        });
    }

    #[test]
    fn a_review_json_with_an_unknown_version_is_ignored() {
        let dir = tempfile::tempdir().unwrap();
        crate::root::with_test_storage_root(dir.path(), || {
            std::fs::write(
                dir.path().join("review.json"),
                r#"{"version":2,"diff_hash":"new","files":{}}"#,
            )
            .unwrap();

            let state = load_ai_state(dir.path().to_str().unwrap(), "new", None);

            assert!(
                state.review.is_none(),
                "a newer schema is ignored, never guessed at"
            );
        });
    }

    #[test]
    fn a_malformed_review_json_loads_no_review_and_the_other_kinds_still_load() {
        let dir = tempfile::tempdir().unwrap();
        crate::root::with_test_storage_root(dir.path(), || {
            std::fs::write(dir.path().join("review.json"), "{ bad").unwrap();
            write_sidecar_json::<er_core::triage::TriageReview>(
                dir.path(),
                json!({"version":1,"diff_hash":"hash","verdict":{"primary":"general"}}),
            );
            write_sidecar_json::<er_core::professor::ProfessorReview>(
                dir.path(),
                json!({"version":1,"diff_hash":"hash","summary":"the lesson"}),
            );

            let state = load_ai_state(dir.path().to_str().unwrap(), "hash", None);

            assert!(state.review.is_none(), "a malformed review reads as absent");
            assert!(state.triage.is_some(), "triage still loads");
            assert_eq!(
                state
                    .agent_summaries
                    .get(er_core::professor::PROFESSOR_LABEL)
                    .map(String::as_str),
                Some("the lesson"),
                "the professor summary still loads"
            );
        });
    }

    #[test]
    fn a_review_json_over_the_size_limit_is_ignored() {
        let dir = tempfile::tempdir().unwrap();
        crate::root::with_test_storage_root(dir.path(), || {
            let pad = "x".repeat(crate::MAX_ARTIFACT_BYTES as usize + 1);
            std::fs::write(
                dir.path().join("review.json"),
                format!(r#"{{"version":1,"diff_hash":"hash","pad":"{pad}"}}"#),
            )
            .unwrap();

            let state = load_ai_state(dir.path().to_str().unwrap(), "hash", None);

            assert!(state.review.is_none(), "an oversized review is ignored");
        });
    }

    #[test]
    fn review_file_written_by_an_agent_loads() {
        let dir = tempfile::tempdir().unwrap();
        crate::root::with_test_storage_root(dir.path(), || {
            write_sidecar_json::<ErReview>(
                dir.path(),
                json!({"version":1,"diff_hash":"hash","head_branch":"","files":{"a.rs":{"risk":"medium","findings":[{"id":"1","title":"claim","severity":"medium","hunk_index":0}]}}}),
            );

            let state = load_ai_state(dir.path().to_str().unwrap(), "hash", None);

            let review = state.review.expect("the agent's review loads");
            assert_eq!(review.files["a.rs"].findings.len(), 1);
            assert!(!state.is_stale);
        });
    }

    #[test]
    fn a_malformed_order_json_is_ignored_and_the_other_kinds_still_load() {
        let dir = tempfile::tempdir().unwrap();
        crate::root::with_test_storage_root(dir.path(), || {
            let er_dir = dir.path().to_str().unwrap();
            std::fs::write(dir.path().join("order.json"), "{ bad").unwrap();
            write_sidecar_json::<ErReview>(
                dir.path(),
                json!({"version": 1, "diff_hash": "abc", "files": {}}),
            );

            let state = load_ai_state(er_dir, "abc", None);
            assert!(state.order.is_none());
            assert!(state.review.is_some());
        });
    }

    #[test]
    fn a_malformed_checklist_json_is_ignored_and_the_other_kinds_still_load() {
        let dir = tempfile::tempdir().unwrap();
        crate::root::with_test_storage_root(dir.path(), || {
            let er_dir = dir.path().to_str().unwrap();
            std::fs::write(dir.path().join("checklist.json"), "{ bad").unwrap();
            write_sidecar_json::<ErReview>(
                dir.path(),
                json!({"version": 1, "diff_hash": "abc", "files": {}}),
            );

            let state = load_ai_state(er_dir, "abc", None);
            assert!(state.checklist.is_none());
            assert!(state.review.is_some());
        });
    }

    #[test]
    fn load_ai_state_ignores_review_for_wrong_branch_scope() {
        let dir = tempfile::tempdir().unwrap();
        crate::root::with_test_storage_root(dir.path(), || {
            let er_dir = dir.path().to_str().unwrap();
            let review = serde_json::json!({
                "version": 1,
                "diff_hash": "abc",
                "head_branch": "claude/dev-5067",
                "files": {
                    "a.rs": {
                        "risk": "low",
                        "findings": [{
                            "id": "f1",
                            "title": "t",
                            "description": "d",
                            "severity": "low",
                            "category": "logic",
                            "hunk_index": 0
                        }]
                    }
                }
            });
            write_sidecar_json::<ErReview>(dir.path(), review);
            std::fs::write(
                dir.path().join("summary.md"),
                "# Branch Review: claude/dev-5067\n\nOld summary.",
            )
            .unwrap();

            let state = load_ai_state(er_dir, "abc", Some("dependabot/npm_and_yarn/foo"));
            assert!(state.review.is_none());
            assert!(state.summary.is_none());
        });
    }

    #[test]
    fn load_ai_state_backfills_lens_from_the_id_prefix() {
        let dir = tempfile::tempdir().unwrap();
        crate::root::with_test_storage_root(dir.path(), || {
            let er_dir = dir.path().to_str().unwrap();
            let review = serde_json::json!({
                "version": 1,
                "diff_hash": "abc",
                "files": {
                    "a.rs": {
                        "risk": "low",
                        "findings": [
                            { "id": "sec-1", "title": "t", "severity": "high" },
                            { "id": "f-2", "title": "t", "severity": "low" }
                        ]
                    }
                }
            });
            write_sidecar_json::<ErReview>(dir.path(), review);

            let state = load_ai_state(er_dir, "abc", None);

            let findings = &state.review.expect("review loads").files["a.rs"].findings;
            assert_eq!(findings[0].lens, "security", "expert prefix attributes");
            assert_eq!(findings[1].lens, "general", "no prefix is the general pass");
        });
    }

    #[test]
    fn load_tour_sidecar_parses_pillars_and_load_ai_state_ignores_tour() {
        let dir = tempfile::tempdir().unwrap();
        crate::root::with_test_storage_root(dir.path(), || {
            let er_dir = dir.path().to_str().unwrap();
            let tour = serde_json::json!({
                "version": 1,
                "diff_hash": "abc",
                "title": "Tour: foo",
                "overview": "intro",
                "pillars": [{
                    "id": "p-1",
                    "title": "Foundation",
                    "description": "start here",
                    "order": 0,
                    "importance": 90,
                    "foundation": true,
                    "files": [{"path": "src/a.rs", "reason": "core", "finding_ids": ["f-1"]}]
                }]
            });
            write_sidecar_json::<ErTour>(dir.path(), tour);

            let loaded = load_tour_sidecar(er_dir, "tour.json").unwrap();
            assert_eq!(loaded.pillars.len(), 1);
            assert_eq!(loaded.file_pillar("src/a.rs").unwrap().id, "p-1");
            assert_eq!(loaded.diff_hash, "abc");

            let state = load_ai_state(er_dir, "abc", None);
            assert!(!state.has_tour());
            assert!(!state.is_stale);
            assert!(!state.tour_stale);
        });
    }

    fn write_diagram_envelope(dir: &Path, name: &str, hash: &str) {
        let payload = serde_json::json!({
            "version": 1,
            "diff_hash": hash,
            "kind": "flows",
            "title": "title",
            "mermaid": "flowchart TD\nA-->B",
        });
        let envelope = serde_json::json!({
            "kind": "diagram",
            "version": 1,
            "diff_hash": hash,
            "producer": "host",
            "written_at": "2026-11-10T00:00:00Z",
            "payload": payload,
        });
        let diagrams = dir.join("diagrams");
        std::fs::create_dir_all(&diagrams).unwrap();
        std::fs::write(
            diagrams.join(name),
            serde_json::to_string(&envelope).unwrap(),
        )
        .unwrap();
    }

    fn write_tour(dir: &Path, name: &str, value: serde_json::Value) {
        std::fs::write(dir.join(name), serde_json::to_string(&value).unwrap()).unwrap();
    }

    fn a_tour() -> serde_json::Value {
        serde_json::json!({
            "version": 1,
            "diff_hash": "abc",
            "title": "Tour: foo",
            "pillars": [{"id": "p-1", "title": "Foundation", "files": []}]
        })
    }

    #[test]
    fn load_tour_sidecar_ignores_any_name_but_tour_json() {
        let dir = tempfile::tempdir().unwrap();
        crate::root::with_test_storage_root(dir.path(), || {
            let er_dir = dir.path().to_str().unwrap();
            write_sidecar_json::<ErTour>(dir.path(), a_tour());
            write_tour(dir.path(), "tour.pr.json", a_tour());

            assert!(load_tour_sidecar(er_dir, "tour.json").is_some());
            assert!(load_tour_sidecar(er_dir, "tour.pr.json").is_none());
        });
    }

    #[test]
    fn a_malformed_tour_json_loads_as_none() {
        let dir = tempfile::tempdir().unwrap();
        crate::root::with_test_storage_root(dir.path(), || {
            std::fs::write(dir.path().join("tour.json"), "{ not valid json").unwrap();

            assert!(load_tour_sidecar(dir.path().to_str().unwrap(), "tour.json").is_none());
        });
    }

    #[test]
    fn a_tour_json_with_an_unknown_version_loads_as_none() {
        let dir = tempfile::tempdir().unwrap();
        crate::root::with_test_storage_root(dir.path(), || {
            let mut tour = a_tour();
            tour["version"] = serde_json::json!(2);
            write_tour(dir.path(), "tour.json", tour);

            assert!(load_tour_sidecar(dir.path().to_str().unwrap(), "tour.json").is_none());
        });
    }

    #[test]
    fn an_empty_or_whitespace_summary_is_no_summary() {
        let dir = tempfile::tempdir().unwrap();
        crate::root::with_test_storage_root(dir.path(), || {
            let er_dir = dir.path().to_str().unwrap();
            for body in ["", "   \n\t\n"] {
                std::fs::write(dir.path().join("summary.md"), body).unwrap();
                assert!(
                    load_ai_state(er_dir, "abc", None).summary.is_none(),
                    "{body:?}"
                );
            }
        });
    }

    #[test]
    fn a_summary_over_the_size_limit_is_ignored() {
        let dir = tempfile::tempdir().unwrap();
        crate::root::with_test_storage_root(dir.path(), || {
            let file = std::fs::File::create(dir.path().join("summary.md")).unwrap();
            file.set_len(crate::MAX_ARTIFACT_BYTES + 1).unwrap();

            assert!(load_ai_state(dir.path().to_str().unwrap(), "abc", None)
                .summary
                .is_none());
        });
    }

    #[test]
    fn a_malformed_tour_does_not_hide_the_review_or_the_diagrams() {
        let dir = tempfile::tempdir().unwrap();
        crate::root::with_test_storage_root(dir.path(), || {
            let er_dir = dir.path().to_str().unwrap();
            std::fs::write(dir.path().join("tour.json"), "{ not valid json").unwrap();
            write_sidecar_json::<ErReview>(
                dir.path(),
                json!({"version":1,"diff_hash":"abc","files":{"a.rs":{"risk":"medium","findings":[{"id":"1","title":"claim","severity":"medium","hunk_index":0}]}}}),
            );
            write_diagram_envelope(dir.path(), "flows.json", "abc");

            let state = load_ai_state(er_dir, "abc", None);

            assert_eq!(
                state.review.expect("the review").files["a.rs"]
                    .findings
                    .len(),
                1
            );
            assert_eq!(load_diagrams(er_dir, "abc").len(), 1);
        });
    }

    #[test]
    fn diagram_files_with_an_unsafe_name_are_skipped() {
        let dir = tempfile::tempdir().unwrap();
        crate::root::with_test_storage_root(dir.path(), || {
            write_diagram_envelope(dir.path(), "flows.json", "abc");
            write_diagram_envelope(dir.path(), "my diagram.json", "abc");

            let diagrams = load_diagrams(dir.path().to_str().unwrap(), "abc");

            let ids: Vec<&str> = diagrams.iter().map(|d| d.id.as_str()).collect();
            assert_eq!(ids, vec!["flows"]);
        });
    }

    #[test]
    fn er_tour_ordered_pillars_sorts_foundation_then_importance() {
        let tour: ErTour = serde_json::from_value(serde_json::json!({
            "version": 1,
            "diff_hash": "h",
            "pillars": [
                {"id": "b", "title": "B", "order": 0, "importance": 10, "foundation": false},
                {"id": "a", "title": "A", "order": 0, "importance": 50, "foundation": true},
                {"id": "c", "title": "C", "order": 1, "importance": 99, "foundation": true}
            ]
        }))
        .unwrap();
        let ordered: Vec<&str> = tour
            .ordered_pillars()
            .iter()
            .map(|p| p.id.as_str())
            .collect();
        assert_eq!(ordered, vec!["a", "b", "c"]);
    }

    #[test]
    fn load_diagrams_reads_dir_sets_id_and_stale() {
        let dir = tempfile::tempdir().unwrap();
        crate::root::with_test_storage_root(dir.path(), || {
            let er_dir = dir.path().to_str().unwrap();
            let diagrams_dir = dir.path().join("diagrams");
            std::fs::create_dir_all(&diagrams_dir).unwrap();

            let write = |name: &str, kind: &str, hash: &str, created: &str, mermaid: &str| {
                let payload = serde_json::json!({
                    "version": 1,
                    "diff_hash": hash,
                    "created_at": created,
                    "kind": kind,
                    "title": format!("title-{name}"),
                    "prompt": "",
                    "mermaid": mermaid,
                });
                let envelope = serde_json::json!({
                    "kind": "diagram",
                    "version": 1,
                    "diff_hash": hash,
                    "producer": "host",
                    "written_at": created,
                    "payload": payload,
                });
                std::fs::write(
                    diagrams_dir.join(name),
                    serde_json::to_string(&envelope).unwrap(),
                )
                .unwrap();
            };

            write(
                "flows.json",
                "flows",
                "abc",
                "2026-08-11T10:00:00Z",
                "flowchart TD\nA-->B",
            );
            write(
                "mental-model.json",
                "mental-model",
                "stale-hash",
                "2026-08-11T09:00:00Z",
                "flowchart TD\nC-->D",
            );
            write(
                "custom-1.json",
                "custom",
                "abc",
                "2026-08-11T12:00:00Z",
                "sequenceDiagram\nA->>B: hi",
            );
            write("empty.json", "custom", "abc", "2026-08-11T13:00:00Z", "  ");
            std::fs::write(diagrams_dir.join("broken.json"), "{not json").unwrap();

            let diagrams = load_diagrams(er_dir, "abc");
            let ids: Vec<&str> = diagrams.iter().map(|d| d.id.as_str()).collect();
            assert_eq!(ids, vec!["mental-model", "flows", "custom-1"]);
            assert!(!diagrams[1].stale);
            assert!(diagrams[0].stale);
            assert_eq!(load_ai_state(er_dir, "abc", None).diagrams.len(), 3);
        });
    }

    fn write_review(path: &Path, hash: &str, created_at: &str) {
        write_sidecar_json::<ErReview>(
            path,
            json!({
                "version": 1, "diff_hash": hash, "created_at": created_at,
                "files": {
                    "src/a.rs": { "risk": "medium", "findings": [
                        { "id": "a1", "severity": "medium", "title": "Old A", "line_start": 1 }
                    ] },
                    "src/b.rs": { "risk": "medium", "findings": [
                        { "id": "b1", "severity": "medium", "title": "Old B", "line_start": 2 }
                    ] }
                }
            }),
        );
    }

    fn write_scoped_general(path: &Path, scope: &str, base_created_at: &str, title: &str) {
        std::fs::create_dir_all(path.join("scoped/experts")).unwrap();
        write_sidecar_json::<er_core::scoped::ScopedReview>(
            path,
            json!({
                "version": 1, "diff_hash": "hash", "created_at": "t1",
                "files": { scope: { "risk": "medium", "findings": [
                    { "id": "n1", "severity": "medium", "title": title, "line_start": 5 }
                ] } },
                "scope_paths": [scope],
                "base_diff_hash": "hash",
                "base_created_at": base_created_at,
                "host_stamped": true
            }),
        );
    }

    #[test]
    fn scoped_overlay_applies_through_the_loader() {
        let dir = tempfile::tempdir().unwrap();
        crate::root::with_test_storage_root(dir.path(), || {
            let path = dir.path();
            write_review(path, "hash", "t0");
            write_scoped_general(path, "src/a.rs", "t0", "New A");

            let state = load_ai_state(path.to_str().unwrap(), "hash", None);

            let review = state.review.expect("a projected review");
            assert_eq!(review.files["src/a.rs"].findings[0].title, "New A");
            assert_eq!(review.files["src/b.rs"].findings[0].title, "Old B");
            assert_eq!(review.diff_hash, "hash", "the base identity stays put");
            assert!(!state.is_stale);
        });
    }

    #[test]
    fn scoped_overlay_with_a_changed_base_is_not_applied_by_the_loader() {
        let dir = tempfile::tempdir().unwrap();
        crate::root::with_test_storage_root(dir.path(), || {
            let path = dir.path();
            write_review(path, "hash", "t0");
            write_scoped_general(path, "src/a.rs", "t-moved", "New A");

            let state = load_ai_state(path.to_str().unwrap(), "hash", None);

            let review = state.review.expect("a projected review");
            assert_eq!(review.files["src/a.rs"].findings[0].title, "Old A");
        });
    }

    #[test]
    fn validation_refreshes_a_stale_review_and_marks_stale_experts() {
        let dir = tempfile::tempdir().unwrap();
        crate::root::with_test_storage_root(dir.path(), || {
            let path = dir.path();
            write_review(path, "old", "t0");
            write_sidecar_json_slot::<er_core::experts::ExpertReview>(
                path,
                crate::ExpertId::new("security").unwrap(),
                json!({
                    "version": 1, "expert_id": "security", "diff_hash": "old",
                    "created_at": "t0", "summary": "security summary",
                    "files": { "src/a.rs": { "findings": [
                        { "id": "sec-1", "severity": "high", "title": "Stale expert row" }
                    ] } }
                }),
            );
            write_sidecar_json::<er_core::validation::ValidationReview>(
                path,
                json!({
                    "version": 1, "diff_hash": "new", "review_created_at": "t0",
                    "created_at": "t1", "outcomes": []
                }),
            );

            let state = load_ai_state(path.to_str().unwrap(), "new", None);

            let review = state.review.expect("a projected review");
            assert_eq!(review.diff_hash, "new", "validation refreshed the review");
            assert!(!state.is_stale);
            let earlier = review.files["src/a.rs"]
                .findings
                .iter()
                .find(|finding| finding.title == "Stale expert row")
                .expect("an expert from the old generation stays");
            assert!(earlier.earlier_review, "and is marked as an earlier review");
        });
    }

    #[test]
    fn a_newer_version_validation_is_ignored() {
        let dir = tempfile::tempdir().unwrap();
        crate::root::with_test_storage_root(dir.path(), || {
            let path = dir.path();
            write_review(path, "hash", "t0");
            let key = er_core::identity::finding_key("src/a.rs", Some(1), None, "Old A");
            std::fs::write(
                path.join("validation.json"),
                serde_json::to_vec(&json!({
                    "version": 99, "diff_hash": "hash", "review_created_at": "t0",
                    "created_at": "t1",
                    "outcomes": [{ "key": key, "file": "src/a.rs", "result": "resolved" }]
                }))
                .unwrap(),
            )
            .unwrap();

            let state = load_ai_state(path.to_str().unwrap(), "hash", None);

            let review = state.review.expect("a projected review");
            assert!(
                review.files["src/a.rs"].findings[0].is_active(),
                "a newer validation must not resolve the row"
            );
            assert_eq!(state.validation_effect.applied, 0);
            assert_eq!(state.validation_effect.unmatched, 0);
            assert!(!state.validation_effect.ignored);
        });
    }

    #[test]
    fn scoped_general_rerun_keeps_validation_outcomes() {
        use er_core::review::Confidence;
        let dir = tempfile::tempdir().unwrap();
        crate::root::with_test_storage_root(dir.path(), || {
            let path = dir.path();
            write_sidecar_json::<ErReview>(
                path,
                json!({
                    "version": 1, "diff_hash": "hash", "created_at": "t0",
                    "files": {
                        "src/a.rs": { "risk": "medium", "findings": [
                            { "id": "a1", "severity": "medium", "title": "Old A", "line_start": 1 }
                        ] },
                        "src/b.rs": { "risk": "medium", "findings": [
                            { "id": "b1", "severity": "medium", "title": "Resolved B", "line_start": 2 }
                        ] }
                    }
                }),
            );
            write_scoped_general(path, "src/a.rs", "t0", "New A");
            let key = er_core::identity::finding_key("src/b.rs", Some(2), None, "Resolved B");
            write_sidecar_json::<er_core::validation::ValidationReview>(
                path,
                json!({
                    "version": 1, "diff_hash": "hash", "review_created_at": "t0",
                    "created_at": "t1",
                    "outcomes": [{ "key": key, "file": "src/b.rs", "result": "resolved" }]
                }),
            );

            let state = load_ai_state(path.to_str().unwrap(), "hash", None);

            let review = state.review.expect("a projected review");
            assert_eq!(review.files["src/a.rs"].findings[0].title, "New A");
            assert_eq!(
                review.files["src/b.rs"].findings[0].confidence,
                Confidence::Dropped,
                "the validation survived the scoped rerun"
            );
            assert_eq!(state.validation_effect.applied, 1);
        });
    }

    #[test]
    fn loading_never_clears_the_overlay() {
        let dir = tempfile::tempdir().unwrap();
        crate::root::with_test_storage_root(dir.path(), || {
            let path = dir.path();
            write_review(path, "hash", "t0");
            write_scoped_general(path, "src/a.rs", "t0", "New A");
            let state = load_ai_state(path.to_str().unwrap(), "hash", None);
            let review = state.review.expect("a projected review");
            assert_eq!(review.files["src/a.rs"].findings[0].title, "New A");
        });
    }
}
