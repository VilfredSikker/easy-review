//! ADR 0058

use super::accepted_findings::AcceptedFinding;
use super::accepted_validation::{outcome_for, AcceptedOutcome};
use super::arbiter::{merge_arbiter_into_review, ArbiterEffect, ArbiterReview, ArbiterRuling};
use super::experts::{backfill_finding_lenses, expert_by_id, expert_hash_accepted, ExpertReview};
use super::identity::finding_key;
use super::professor::{merge_professor_into_review, ProfessorReview};
use super::review::{Confidence, ErFileReview, ErReview, RiskLevel};
use super::review_rounds::{apply_no_repeat, Dismissal, RepeatEffect, ReviewRounds};
use super::validation::{apply_validation, ValidationEffect, ValidationReview};
use std::collections::{HashMap, HashSet};

pub struct ProjectionInputs<'a> {
    pub general: Option<ErReview>,
    pub accepted: &'a [AcceptedFinding],
    pub accepted_outcomes: &'a [AcceptedOutcome],
    pub experts: &'a [ExpertReview],
    pub professor: Option<&'a ProfessorReview>,
    pub arbiter: Option<&'a ArbiterReview>,
    pub validation: Option<&'a ValidationReview>,
    pub rounds: Option<&'a ReviewRounds>,
    pub dismissed: &'a [Dismissal],
    pub current_diff_hash: &'a str,
}

#[derive(Debug)]
pub struct FindingsProjection {
    pub review: Option<ErReview>,
    pub arbiter_effect: ArbiterEffect,
    pub arbiter_graded_keys: HashSet<String>,
    pub arbiter_verdicts: HashMap<String, (ArbiterRuling, String)>,
    pub validation_effect: ValidationEffect,
    pub repeat_effect: RepeatEffect,
}

pub fn build_findings_projection(inputs: ProjectionInputs<'_>) -> FindingsProjection {
    let ProjectionInputs {
        general,
        accepted: accepted_rows,
        accepted_outcomes,
        experts,
        professor,
        arbiter,
        validation,
        rounds,
        dismissed,
        current_diff_hash,
    } = inputs;

    let mut review = general;
    let general_hash = review
        .as_ref()
        .map(|review| review.diff_hash.clone())
        .unwrap_or_default();
    if let Some(general) = review.as_mut() {
        backfill_finding_lenses(general);
    }

    if let Some(general) = review.as_mut() {
        append_accepted_findings(general, accepted_rows, accepted_outcomes, current_diff_hash);
    } else if let Some(first) = accepted_rows.first() {
        let mut shell = review_shell(current_diff_hash, &first.accepted_at);
        append_accepted_findings(
            &mut shell,
            accepted_rows,
            accepted_outcomes,
            current_diff_hash,
        );
        if !shell.files.is_empty() {
            review = Some(shell);
        }
    }

    let mut accepted: Vec<(&ExpertReview, bool)> = experts
        .iter()
        .map(|expert| {
            let earlier = !expert_hash_accepted(expert, &general_hash, current_diff_hash);
            (expert, earlier)
        })
        .collect();
    accepted.sort_by(|(left, _), (right, _)| left.expert_id.cmp(&right.expert_id));

    if let Some(general) = review.as_mut() {
        append_expert_findings(general, &accepted);
    } else if let Some((first, _)) = accepted
        .iter()
        .find(|(_, earlier)| !earlier)
        .or_else(|| accepted.first())
    {
        let mut shell = review_shell(current_diff_hash, &first.created_at);
        append_expert_findings(&mut shell, &accepted);
        if !shell.files.is_empty() {
            review = Some(shell);
        }
    }

    if let Some(professor) = professor {
        if let Some(general) = review.as_mut() {
            merge_professor_into_review(general, professor, current_diff_hash);
        } else {
            let mut shell = review_shell(current_diff_hash, &professor.created_at);
            merge_professor_into_review(&mut shell, professor, current_diff_hash);
            if !shell.files.is_empty() {
                review = Some(shell);
            }
        }
    }

    if let Some(general) = review.as_mut() {
        apply_accepted_provenance(general, accepted_rows);
    }

    let mut validation_effect = ValidationEffect::default();
    if let (Some(general), Some(validation)) = (review.as_mut(), validation) {
        validation_effect = apply_validation(general, validation);
    }

    let mut arbiter_effect = ArbiterEffect::default();
    let mut arbiter_graded_keys = HashSet::new();
    let mut arbiter_verdicts = HashMap::new();
    let responses_before = accepted_response_counts(review.as_ref(), accepted_rows);
    if let Some(arbiter) = arbiter {
        if let Some(general) = review.as_mut() {
            if arbiter.diff_hash == general.diff_hash {
                let verdicts: HashMap<&str, (ArbiterRuling, &str)> = arbiter
                    .verdicts
                    .iter()
                    .map(|verdict| {
                        (
                            verdict.id.as_str(),
                            (verdict.verdict, verdict.rationale.as_str()),
                        )
                    })
                    .collect();
                arbiter_verdicts = general
                    .files
                    .iter()
                    .flat_map(|(path, file_review)| {
                        file_review.findings.iter().filter_map(|finding| {
                            let key = finding_key(
                                path,
                                finding.line_start,
                                finding.hunk_index,
                                &finding.title,
                            );
                            let (ruling, rationale) = verdicts.get(key.as_str())?;
                            Some((key, (*ruling, (*rationale).to_owned())))
                        })
                    })
                    .collect();
                arbiter_graded_keys = arbiter_verdicts.keys().cloned().collect();
            }
            arbiter_effect = merge_arbiter_into_review(general, arbiter);
        }
    }

    if let Some(general) = review.as_mut() {
        keep_checked_confidence(
            general,
            accepted_rows,
            accepted_outcomes,
            arbiter,
            &responses_before,
            &mut arbiter_verdicts,
            &mut arbiter_effect,
        );
    }

    let mut repeat_effect = RepeatEffect::default();
    if let (Some(general), Some(rounds)) = (review.as_mut(), rounds) {
        repeat_effect = apply_no_repeat(general, rounds, dismissed);
    }

    FindingsProjection {
        review,
        arbiter_effect,
        arbiter_graded_keys,
        arbiter_verdicts,
        validation_effect,
        repeat_effect,
    }
}

fn review_shell(diff_hash: &str, created_at: &str) -> ErReview {
    ErReview {
        version: 1,
        diff_hash: diff_hash.to_string(),
        created_at: created_at.to_string(),
        base_branch: String::new(),
        head_branch: String::new(),
        files: HashMap::new(),
        file_hashes: HashMap::new(),
    }
}

fn accepted_response_counts(
    review: Option<&ErReview>,
    accepted: &[AcceptedFinding],
) -> HashMap<String, usize> {
    let ids: HashSet<&str> = (accepted.iter())
        .map(|row| row.finding.id.as_str())
        .collect();
    review
        .into_iter()
        .flat_map(|review| review.files.values())
        .flat_map(|file| &file.findings)
        .filter(|finding| ids.contains(finding.id.as_str()))
        .map(|finding| (finding.id.clone(), finding.responses.len()))
        .collect()
}

// ADR 0142
fn keep_checked_confidence(
    review: &mut ErReview,
    accepted: &[AcceptedFinding],
    outcomes: &[AcceptedOutcome],
    arbiter: Option<&ArbiterReview>,
    responses_before: &HashMap<String, usize>,
    arbiter_verdicts: &mut HashMap<String, (ArbiterRuling, String)>,
    effect: &mut ArbiterEffect,
) {
    let checked: HashMap<&str, (&AcceptedFinding, &AcceptedOutcome)> = accepted
        .iter()
        .filter_map(|row| Some((row.finding.id.as_str(), (row, outcome_for(outcomes, row)?))))
        .collect();
    let ruled_at: HashMap<&str, &str> = arbiter
        .into_iter()
        .flat_map(|arbiter| {
            arbiter
                .verdicts
                .iter()
                .map(|verdict| (verdict.id.as_str(), arbiter.ruled_at(verdict)))
        })
        .collect();
    let mut overruled = HashSet::new();
    let mut still_ruled = HashSet::new();
    let mut regraded = HashSet::new();
    for (path, file) in &mut review.files {
        for finding in &mut file.findings {
            let key = finding_key(path, finding.line_start, finding.hunk_index, &finding.title);
            let check = checked.get(finding.id.as_str());
            let confidence = check.and_then(|(_, outcome)| {
                if outcome.is_resolved() {
                    return Some(Confidence::Dropped);
                }
                outcome.patch.confidence.filter(|_| {
                    ruled_at
                        .get(key.as_str())
                        .is_none_or(|ruled_at| outcome.graded_at() > *ruled_at)
                })
            });
            if let Some(confidence) = confidence {
                finding.confidence = confidence;
                let before = responses_before.get(&finding.id).copied();
                if before.is_some_and(|before| finding.responses.len() > before) {
                    finding.responses.truncate(before.unwrap_or_default());
                    regraded.insert(key.clone());
                }
                overruled.insert(key);
            } else {
                let kept = matches!(
                    arbiter_verdicts.get(&key),
                    Some((ArbiterRuling::Kept | ArbiterRuling::Escalated, _))
                );
                if let Some((row, _)) = check.filter(|_| kept && !finding.is_active()) {
                    finding.confidence = row.finding.confidence;
                }
                still_ruled.insert(key);
            }
        }
    }
    for key in overruled.difference(&still_ruled) {
        let Some((ruling, _)) = arbiter_verdicts.remove(key) else {
            continue;
        };
        let count = match ruling {
            ArbiterRuling::Kept | ArbiterRuling::Escalated => &mut effect.kept,
            ArbiterRuling::Merged => &mut effect.merged,
            ArbiterRuling::Dropped => &mut effect.dropped,
        };
        *count = count.saturating_sub(1);
        if regraded.contains(key) {
            effect.regraded = effect.regraded.saturating_sub(1);
        }
    }
}

fn holds_its_place(finding: &crate::review::Finding) -> bool {
    !finding.line_content.is_empty()
        || (finding.line_start.is_none() && finding.hunk_index.is_none())
}

// ADR 0142
fn append_accepted_findings(
    review: &mut ErReview,
    accepted: &[AcceptedFinding],
    outcomes: &[AcceptedOutcome],
    current_diff_hash: &str,
) {
    for row in accepted {
        let mut finding = row.finding.clone();
        let outcome = outcome_for(outcomes, row);
        if let Some(outcome) = outcome {
            outcome.apply(&mut finding, current_diff_hash);
        }
        let checked_here = outcome.is_some_and(|outcome| outcome.diff_hash == current_diff_hash)
            && holds_its_place(&finding);
        finding.earlier_review = !(checked_here || row.raised_on(current_diff_hash));
        finding.providers.clear();
        let entry = review
            .files
            .entry(row.file.clone())
            .or_insert_with(|| ErFileReview {
                risk: finding.severity,
                risk_reason: String::new(),
                summary: String::new(),
                findings: Vec::new(),
            });
        match entry
            .findings
            .iter_mut()
            .find(|existing| existing.id == finding.id)
        {
            Some(existing) => *existing = finding,
            None => entry.findings.push(finding),
        }
    }
}

fn append_expert_findings(review: &mut ErReview, accepted: &[(&ExpertReview, bool)]) {
    for &(expert, earlier) in accepted {
        let Some(def) = expert_by_id(&expert.expert_id) else {
            continue;
        };
        for (path, expert_file) in &expert.files {
            let entry = review
                .files
                .entry(path.clone())
                .or_insert_with(|| ErFileReview {
                    risk: RiskLevel::Info,
                    risk_reason: String::new(),
                    summary: String::new(),
                    findings: Vec::new(),
                });
            for mut finding in expert_file.findings.clone() {
                finding.id = prefix_finding_id(def.id_prefix, &finding.id);
                finding.lens = def.id.to_string();
                if finding.raised_by.is_empty() {
                    finding.raised_by = vec![def.id.to_string()];
                }
                finding.earlier_review = earlier;
                entry.findings.push(finding);
            }
        }
    }
}

fn apply_accepted_provenance(review: &mut ErReview, accepted: &[AcceptedFinding]) {
    let restored: HashMap<&str, &[String]> = accepted
        .iter()
        .map(|row| (row.finding.id.as_str(), row.providers.as_slice()))
        .collect();
    for file_review in review.files.values_mut() {
        for finding in &mut file_review.findings {
            finding.providers.clear();
            if let Some(providers) = restored.get(finding.id.as_str()) {
                finding.providers = providers.to_vec();
            }
        }
    }
}

fn prefix_finding_id(prefix: &str, id: &str) -> String {
    if id.starts_with(&format!("{prefix}-")) {
        id.to_string()
    } else {
        format!("{prefix}-{id}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::arbiter::ArbiterVerdict;
    use crate::experts::ExpertFileReview;
    use crate::review::{Confidence, Finding};
    use std::collections::HashMap;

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
    fn an_artifact_row_with_the_same_id_as_a_review_row_is_not_duplicated() {
        let review: ErReview = serde_json::from_value(serde_json::json!({
            "version": 1, "diff_hash": "hash",
            "files": { "a.rs": { "risk": "low", "findings": [
                { "id": "arena-run-1-f1", "title": "Imported copy", "severity": "low" }
            ] } }
        }))
        .unwrap();
        let accepted: AcceptedFinding = serde_json::from_value(serde_json::json!({
            "file": "a.rs", "run_finding_id": "f1", "run_id": "run-1",
            "run_diff_hash": "hash", "accepted_at": "now", "providers": ["p1"],
            "finding": { "id": "arena-run-1-f1", "title": "Artifact copy", "severity": "high", "line_start": 1 }
        }))
        .unwrap();
        let projection = build_findings_projection(ProjectionInputs {
            general: Some(review),
            accepted: std::slice::from_ref(&accepted),
            accepted_outcomes: &[],
            experts: &[],
            professor: None,
            arbiter: None,
            validation: None,
            rounds: None,
            dismissed: &[],
            current_diff_hash: "hash",
        });
        let findings = &projection.review.expect("a projected review").files["a.rs"].findings;
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].title, "Artifact copy");
        assert_eq!(findings[0].providers, ["p1"]);
    }

    fn project(review: ErReview, experts: &[ExpertReview], current_diff_hash: &str) -> ErReview {
        let projection = build_findings_projection(ProjectionInputs {
            general: Some(review),
            accepted: &[],
            accepted_outcomes: &[],
            experts,
            professor: None,
            arbiter: None,
            validation: None,
            rounds: None,
            dismissed: &[],
            current_diff_hash,
        });
        projection.review.expect("a projected review")
    }

    #[test]
    fn merge_prefixes_ids_and_marks_an_earlier_expert() {
        let hash = "abc123";
        let review = ErReview {
            version: 1,
            diff_hash: hash.to_string(),
            created_at: String::new(),
            base_branch: String::new(),
            head_branch: String::new(),
            files: HashMap::new(),
            file_hashes: HashMap::new(),
        };
        let experts = vec![
            ExpertReview {
                version: 1,
                expert_id: "security".to_string(),
                diff_hash: hash.to_string(),
                diff_scope: "branch".to_string(),
                created_at: String::new(),
                summary: String::new(),
                files: HashMap::from([(
                    "src/a.rs".to_string(),
                    ExpertFileReview {
                        findings: vec![sample_finding("1")],
                    },
                )]),
            },
            ExpertReview {
                version: 1,
                expert_id: "patterns".to_string(),
                diff_hash: "stale".to_string(),
                diff_scope: String::new(),
                created_at: String::new(),
                summary: String::new(),
                files: HashMap::from([(
                    "src/b.rs".to_string(),
                    ExpertFileReview {
                        findings: vec![sample_finding("9")],
                    },
                )]),
            },
        ];
        let review = project(review, &experts, hash);
        assert_eq!(review.files.len(), 2);
        let f = &review.files["src/a.rs"];
        assert_eq!(f.findings.len(), 1);
        assert_eq!(f.findings[0].id, "sec-1");
        assert_eq!(f.findings[0].lens, "security");
        assert!(!f.findings[0].earlier_review);
        let earlier = &review.files["src/b.rs"].findings[0];
        assert_eq!(earlier.id, "pat-9");
        assert!(earlier.earlier_review);
    }

    #[test]
    fn merge_keeps_the_experts_defect_category() {
        let hash = "abc123";
        let review = ErReview {
            version: 1,
            diff_hash: hash.to_string(),
            created_at: String::new(),
            base_branch: String::new(),
            head_branch: String::new(),
            files: HashMap::new(),
            file_hashes: HashMap::new(),
        };
        let experts = vec![ExpertReview {
            version: 1,
            expert_id: "security".to_string(),
            diff_hash: hash.to_string(),
            diff_scope: "branch".to_string(),
            created_at: String::new(),
            summary: String::new(),
            files: HashMap::from([(
                "src/a.rs".to_string(),
                ExpertFileReview {
                    findings: vec![sample_finding("1")],
                },
            )]),
        }];

        let review = project(review, &experts, hash);

        let f = &review.files["src/a.rs"].findings[0];
        assert_eq!(f.category, "correctness", "defect kind was overwritten");
        assert_eq!(f.lens, "security");
    }

    #[test]
    fn merge_adds_to_existing_file_entry() {
        let hash = "h";
        let review = ErReview {
            version: 1,
            diff_hash: hash.to_string(),
            created_at: String::new(),
            base_branch: String::new(),
            head_branch: String::new(),
            files: HashMap::from([(
                "x.rs".to_string(),
                ErFileReview {
                    risk: RiskLevel::Low,
                    risk_reason: String::new(),
                    summary: "s".to_string(),
                    findings: vec![sample_finding("f-1")],
                },
            )]),
            file_hashes: HashMap::new(),
        };
        let experts = vec![ExpertReview {
            version: 1,
            expert_id: "api".to_string(),
            diff_hash: hash.to_string(),
            diff_scope: String::new(),
            created_at: String::new(),
            summary: String::new(),
            files: HashMap::from([(
                "x.rs".to_string(),
                ExpertFileReview {
                    findings: vec![sample_finding("2")],
                },
            )]),
        }];
        let review = project(review, &experts, hash);
        assert_eq!(review.files["x.rs"].findings.len(), 2);
        assert!(review.files["x.rs"]
            .findings
            .iter()
            .any(|f| f.id == "api-2"));
    }

    #[test]
    fn merge_marks_only_experts_outside_the_review_and_tab_hashes() {
        let review = ErReview {
            version: 1,
            diff_hash: "scoped".to_string(),
            created_at: String::new(),
            base_branch: String::new(),
            head_branch: String::new(),
            files: HashMap::new(),
            file_hashes: HashMap::new(),
        };
        let expert = |id: &str, hash: &str| ExpertReview {
            version: 1,
            expert_id: id.to_string(),
            diff_hash: hash.to_string(),
            diff_scope: String::new(),
            created_at: String::new(),
            summary: String::new(),
            files: HashMap::from([(
                "m.sql".to_string(),
                ExpertFileReview {
                    findings: vec![sample_finding("1")],
                },
            )]),
        };
        let experts = vec![expert("reliability", "scoped"), expert("security", "older")];
        let review = project(review, &experts, "full");
        let lenses: Vec<(&str, bool)> = review.files["m.sql"]
            .findings
            .iter()
            .map(|f| (f.lens.as_str(), f.earlier_review))
            .collect();
        assert_eq!(lenses, vec![("reliability", false), ("security", true)]);
        assert!(
            !expert_hash_accepted(&experts[0], "", "full"),
            "without a review hash only the tab's own hash is accepted"
        );
    }

    fn review_with_one_finding(line: usize, title: &str) -> ErReview {
        let mut finding = sample_finding("f-1");
        finding.title = title.to_string();
        finding.line_start = Some(line);
        ErReview {
            version: 1,
            diff_hash: "hash".to_string(),
            created_at: "t0".to_string(),
            base_branch: String::new(),
            head_branch: String::new(),
            files: HashMap::from([(
                "src/a.rs".to_string(),
                ErFileReview {
                    risk: RiskLevel::Medium,
                    risk_reason: String::new(),
                    summary: String::new(),
                    findings: vec![finding],
                },
            )]),
            file_hashes: HashMap::new(),
        }
    }

    fn verdict(id: String) -> ArbiterReview {
        ArbiterReview {
            version: 1,
            diff_hash: "hash".to_string(),
            created_at: "t1".to_string(),
            run_id: String::new(),
            verdicts: vec![ArbiterVerdict {
                id,
                file: "src/a.rs".to_string(),
                verdict: ArbiterRuling::Dropped,
                confidence: None,
                merged_into: None,
                rationale: String::new(),
                raised_by: Vec::new(),
                providers: Vec::new(),
                origin: None,
            }],
        }
    }

    fn project_with_validation(
        review: ErReview,
        validation: &crate::validation::ValidationReview,
        arbiter: &ArbiterReview,
    ) -> FindingsProjection {
        build_findings_projection(ProjectionInputs {
            general: Some(review),
            accepted: &[],
            accepted_outcomes: &[],
            experts: &[],
            professor: None,
            arbiter: Some(arbiter),
            validation: Some(validation),
            rounds: None,
            dismissed: &[],
            current_diff_hash: "hash",
        })
    }

    #[test]
    fn no_repeat_runs_after_arbiter_and_skips_dropped_count() {
        use crate::identity::no_repeat_key;
        use crate::review_rounds::{ReviewRound, ReviewRounds};
        let mut review = review_with_one_finding(4, "claim");
        let mut graded_away = sample_finding("f-2");
        graded_away.title = "graded away".to_string();
        graded_away.line_start = Some(8);
        review
            .files
            .get_mut("src/a.rs")
            .expect("the file")
            .findings
            .push(graded_away);
        let mut arbiter = verdict(finding_key("src/a.rs", Some(8), None, "graded away"));
        let mut kept = arbiter.verdicts[0].clone();
        kept.id = finding_key("src/a.rs", Some(4), None, "claim");
        kept.verdict = ArbiterRuling::Kept;
        arbiter.verdicts.push(kept);
        let rounds = ReviewRounds {
            rounds: ["2026-12-01T00:00:00Z", "2026-12-03T00:00:00Z"]
                .into_iter()
                .map(|started_at| ReviewRound {
                    started_at: started_at.to_string(),
                    ..ReviewRound::default()
                })
                .collect(),
            ..ReviewRounds::default()
        };
        let dismissed = ["claim", "graded away"].map(|title| Dismissal {
            key: no_repeat_key("src/a.rs", title),
            fixed: false,
            recorded_at: "2026-12-02T00:00:00Z".to_string(),
        });

        let projection = build_findings_projection(ProjectionInputs {
            general: Some(review),
            accepted: &[],
            accepted_outcomes: &[],
            experts: &[],
            professor: None,
            arbiter: Some(&arbiter),
            validation: None,
            rounds: Some(&rounds),
            dismissed: &dismissed,
            current_diff_hash: "hash",
        });

        assert_eq!(projection.arbiter_effect.dropped, 1);
        assert_eq!(projection.arbiter_effect.kept, 1);
        assert_eq!(projection.repeat_effect.not_posted, 1);
        let rows = &projection.review.expect("a review").files["src/a.rs"].findings;
        assert!(rows.iter().all(|row| row.confidence == Confidence::Dropped));
        assert!(projection.arbiter_graded_keys.contains(&finding_key(
            "src/a.rs",
            Some(4),
            None,
            "claim"
        )));
    }

    #[test]
    fn a_shifted_finding_loses_an_arbiter_verdict_keyed_to_its_old_anchor() {
        use crate::validation::{
            ValidationOutcome, ValidationPatch, ValidationResult, ValidationReview,
        };
        let old_key = finding_key("src/a.rs", Some(9), None, "claim");
        let mut shifted = ValidationOutcome {
            key: old_key,
            result: ValidationResult::Shifted,
            file: "src/a.rs".to_string(),
            patch: ValidationPatch::default(),
        };
        shifted.patch.line_start = Some(12);
        let validation = ValidationReview {
            version: 1,
            diff_hash: "hash".to_string(),
            review_created_at: "t0".to_string(),
            created_at: "t1".to_string(),
            outcomes: vec![shifted],
        };
        let old_anchor_verdict = verdict(finding_key("src/a.rs", Some(9), None, "claim"));

        let projection = project_with_validation(
            review_with_one_finding(9, "claim"),
            &validation,
            &old_anchor_verdict,
        );

        assert_eq!(projection.validation_effect.applied, 1);
        assert_eq!(projection.arbiter_effect.unmatched, 1);
        let row = &projection.review.expect("a review").files["src/a.rs"].findings[0];
        assert_eq!(row.line_start, Some(12));
        assert!(row.is_active(), "the dropped verdict did not land");
    }

    #[test]
    fn an_arbiter_verdict_keyed_to_the_shifted_anchor_still_applies() {
        use crate::validation::{
            ValidationOutcome, ValidationPatch, ValidationResult, ValidationReview,
        };
        let old_key = finding_key("src/a.rs", Some(9), None, "claim");
        let mut shifted = ValidationOutcome {
            key: old_key,
            result: ValidationResult::Shifted,
            file: "src/a.rs".to_string(),
            patch: ValidationPatch::default(),
        };
        shifted.patch.line_start = Some(12);
        let validation = ValidationReview {
            version: 1,
            diff_hash: "hash".to_string(),
            review_created_at: "t0".to_string(),
            created_at: "t1".to_string(),
            outcomes: vec![shifted],
        };
        let shifted_verdict = verdict(finding_key("src/a.rs", Some(12), None, "claim"));

        let projection = project_with_validation(
            review_with_one_finding(9, "claim"),
            &validation,
            &shifted_verdict,
        );

        assert_eq!(projection.arbiter_effect.unmatched, 0);
        let row = &projection.review.expect("a review").files["src/a.rs"].findings[0];
        assert_eq!(row.confidence, Confidence::Dropped);
        assert!(!row.is_active());
    }

    fn general_at(hash: &str) -> ErReview {
        ErReview {
            version: 1,
            diff_hash: hash.to_string(),
            created_at: String::new(),
            base_branch: String::new(),
            head_branch: String::new(),
            files: HashMap::new(),
            file_hashes: HashMap::new(),
        }
    }

    fn expert_at(id: &str, hash: &str, path: &str) -> ExpertReview {
        ExpertReview {
            version: 1,
            expert_id: id.to_string(),
            diff_hash: hash.to_string(),
            diff_scope: String::new(),
            created_at: String::new(),
            summary: String::new(),
            files: HashMap::from([(
                path.to_string(),
                ExpertFileReview {
                    findings: vec![sample_finding("1")],
                },
            )]),
        }
    }

    fn professor_at(hash: &str) -> ProfessorReview {
        ProfessorReview {
            version: 1,
            diff_hash: hash.to_string(),
            diff_scope: String::new(),
            created_at: String::new(),
            focus_prompt: String::new(),
            summary: String::new(),
            files: HashMap::from([(
                "p.rs".to_string(),
                crate::professor::ProfessorFileReview {
                    findings: vec![sample_finding("1")],
                },
            )]),
        }
    }

    fn projected(
        general: Option<ErReview>,
        experts: &[ExpertReview],
        professor: Option<&ProfessorReview>,
        current: &str,
    ) -> ErReview {
        build_findings_projection(ProjectionInputs {
            general,
            accepted: &[],
            accepted_outcomes: &[],
            experts,
            professor,
            arbiter: None,
            validation: None,
            rounds: None,
            dismissed: &[],
            current_diff_hash: current,
        })
        .review
        .expect("a projected review")
    }

    fn marks(review: &ErReview, path: &str) -> Vec<(String, bool)> {
        review.files[path]
            .findings
            .iter()
            .map(|f| (f.id.clone(), f.earlier_review))
            .collect()
    }

    #[test]
    fn professor_findings_from_an_earlier_head_are_kept_and_marked() {
        let professor = professor_at("old");
        let review = projected(Some(general_at("new")), &[], Some(&professor), "new");
        assert_eq!(marks(&review, "p.rs"), vec![("prof-1".to_string(), true)]);

        let alone = projected(None, &[], Some(&professor), "new");
        assert_eq!(marks(&alone, "p.rs"), vec![("prof-1".to_string(), true)]);
    }

    #[test]
    fn expert_only_run_from_an_earlier_head_is_kept_and_marked() {
        let experts = [expert_at("security", "old", "a.rs")];
        let review = projected(None, &experts, None, "new");
        assert_eq!(marks(&review, "a.rs"), vec![("sec-1".to_string(), true)]);
    }

    #[test]
    fn experts_from_before_a_general_rerun_are_kept_and_marked() {
        let experts = [expert_at("security", "old", "a.rs")];
        let review = projected(Some(general_at("new")), &experts, None, "new");
        assert_eq!(marks(&review, "a.rs"), vec![("sec-1".to_string(), true)]);
    }

    #[test]
    fn a_lens_at_the_current_hash_is_not_marked() {
        let experts = [
            expert_at("security", "new", "a.rs"),
            expert_at("patterns", "reviewed", "b.rs"),
        ];
        let professor = professor_at("new");
        let review = projected(
            Some(general_at("reviewed")),
            &experts,
            Some(&professor),
            "new",
        );
        assert_eq!(marks(&review, "a.rs"), vec![("sec-1".to_string(), false)]);
        assert_eq!(marks(&review, "b.rs"), vec![("pat-1".to_string(), false)]);
        assert_eq!(marks(&review, "p.rs"), vec![("prof-1".to_string(), false)]);
    }

    #[test]
    fn earlier_review_is_never_serialized() {
        let experts = [expert_at("security", "old", "a.rs")];
        let mut review = projected(None, &experts, None, "new");
        let finding = &mut review.files.get_mut("a.rs").unwrap().findings[0];
        assert!(finding.earlier_review);
        finding.place = crate::attach::Place::detached(crate::attach::DetachReason::LineGone);
        let json = serde_json::to_string(&review).unwrap();
        assert!(!json.contains("earlier_review"), "{json}");
        assert!(!json.contains("place"), "{json}");
        let back: ErReview = serde_json::from_str(&json).unwrap();
        let read = &back.files["a.rs"].findings[0];
        assert!(!read.earlier_review);
        assert_eq!(read.place, crate::attach::Place::Original);
        let schema = serde_json::to_string(&schemars::schema_for!(ErReview)).unwrap();
        assert!(!schema.contains("earlier_review"));
        assert!(!schema.contains("\"place\""));
    }
}
