use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

use crate::artifact::Artifact;
use crate::review::{AiResponse, Confidence, ErReview, Finding};

/// `.er/arbiter.json`
#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct ArbiterReview {
    pub version: u32,
    pub diff_hash: String,
    #[serde(default)]
    pub created_at: String,
    /// The arena run these verdicts came from, when there was one.
    #[serde(default)]
    pub run_id: String,
    #[serde(default, deserialize_with = "lenient_verdicts")]
    pub verdicts: Vec<ArbiterVerdict>,
}

fn lenient_verdicts<'de, D>(deserializer: D) -> Result<Vec<ArbiterVerdict>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let raw = Vec::<serde_json::Value>::deserialize(deserializer)?;
    Ok(raw
        .into_iter()
        .filter_map(|v| serde_json::from_value(v).ok())
        .collect())
}

/// What the arbiter decided about one finding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum ArbiterRuling {
    Kept,
    Escalated,
    /// Folded into another finding, which carries the claim from here on.
    Merged,
    /// The arbiter could not substantiate it.
    Dropped,
}

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct ArbiterVerdict {
    /// Content-addressed, so a verdict cannot attach to a different claim
    /// wearing a recycled positional id.
    pub id: String,
    #[serde(default)]
    pub file: String,
    pub verdict: ArbiterRuling,
    /// The arbiter's own grade, replacing the producer's self-report.
    #[serde(default)]
    pub confidence: Option<Confidence>,
    /// The surviving finding, when this one was merged away.
    #[serde(default)]
    pub merged_into: Option<String>,
    #[serde(default)]
    pub rationale: String,
    /// Every lens that raised this claim, so a finding several experts found
    /// reads as one row from all of them rather than one row from the first.
    #[serde(default)]
    pub raised_by: Vec<String>,
    /// Host-derived providers responsible for the surviving finding.
    #[serde(default)]
    pub providers: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<VerdictOrigin>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct VerdictOrigin {
    #[serde(default)]
    pub run_id: String,
    #[serde(default)]
    pub provider_id: String,
    #[serde(default)]
    pub model_id: String,
    #[serde(default)]
    pub ruled_at: String,
}

impl ArbiterReview {
    pub fn ruled_at<'a>(&'a self, verdict: &'a ArbiterVerdict) -> &'a str {
        verdict
            .origin
            .as_ref()
            .map(|origin| origin.ruled_at.as_str())
            .filter(|at| !at.is_empty())
            .unwrap_or(&self.created_at)
    }

    pub fn backfill_origins(&mut self, arbiter: Option<(String, String)>) {
        if self.run_id.is_empty() {
            return;
        }
        let (provider_id, model_id) = arbiter.unwrap_or_default();
        let origin = VerdictOrigin {
            run_id: self.run_id.clone(),
            provider_id,
            model_id,
            ruled_at: self.created_at.clone(),
        };
        for verdict in self.verdicts.iter_mut().filter(|v| v.origin.is_none()) {
            verdict.origin = Some(origin.clone());
        }
    }
}

impl Artifact for ArbiterReview {
    const KIND: &'static str = "arbiter";
    const VERSION: u32 = 1;
    const FILE: &'static str = "arbiter.json";
    type Slot = ();

    fn diff_hash(&self) -> Option<&str> {
        Some(&self.diff_hash)
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ArbiterEffect {
    pub dropped: usize,
    pub merged: usize,
    pub regraded: usize,
    pub kept: usize,
    pub unmatched: usize,
}

impl ArbiterEffect {
    pub const fn hidden(&self) -> usize {
        self.dropped + self.merged
    }

    pub const fn graded(&self) -> bool {
        self.dropped + self.merged + self.regraded + self.kept > 0
    }
}

pub fn is_arbiter_ruling(response: &AiResponse) -> bool {
    response.id.starts_with("arbiter-")
}

pub fn merge_arbiter_into_review(review: &mut ErReview, arbiter: &ArbiterReview) -> ArbiterEffect {
    let mut effect = ArbiterEffect::default();
    if arbiter.diff_hash != review.diff_hash {
        effect.unmatched = arbiter.verdicts.len();
        return effect;
    }

    let by_id: HashMap<&str, &ArbiterVerdict> = arbiter
        .verdicts
        .iter()
        .map(|v| (v.id.as_str(), v))
        .collect();

    let mut matched: HashSet<&str> = HashSet::new();
    for (path, file_review) in review.files.iter_mut() {
        for finding in &mut file_review.findings {
            let id = super::identity::finding_key(
                path,
                finding.line_start,
                finding.hunk_index,
                &finding.title,
            );
            let Some(verdict) = by_id.get(id.as_str()) else {
                continue;
            };
            let first_application = matched.insert(verdict.id.as_str());
            apply_verdict(finding, verdict, &mut effect, first_application);
        }
    }
    effect.unmatched = arbiter
        .verdicts
        .iter()
        .filter(|v| !matched.contains(v.id.as_str()))
        .count();
    effect
}

fn apply_verdict(
    finding: &mut Finding,
    verdict: &ArbiterVerdict,
    effect: &mut ArbiterEffect,
    first_application: bool,
) {
    if !verdict.raised_by.is_empty() {
        finding.raised_by = verdict.raised_by.clone();
        if let Some(primary) = verdict.raised_by.first() {
            if !verdict.raised_by.contains(&finding.lens) {
                finding.lens = primary.clone();
            }
        }
    }
    if !verdict.providers.is_empty() {
        finding.providers = verdict.providers.clone();
    }

    match verdict.verdict {
        ArbiterRuling::Dropped => {
            finding.confidence = Confidence::Dropped;
            if first_application {
                effect.dropped += 1;
            }
            return;
        }
        ArbiterRuling::Merged => {
            finding.confidence = Confidence::Dropped;
            if first_application {
                effect.merged += 1;
            }
            return;
        }
        ArbiterRuling::Kept | ArbiterRuling::Escalated => {
            if first_application {
                effect.kept += 1;
            }
        }
    }

    if let Some(confidence) = verdict.confidence {
        if confidence != finding.confidence {
            finding
                .responses
                .push(regrade_response(finding, confidence, verdict));
            finding.confidence = confidence;
            if first_application {
                effect.regraded += 1;
            }
        }
    }
}

// ADR 0035
pub fn regrade_response(
    finding: &Finding,
    confidence: Confidence,
    verdict: &ArbiterVerdict,
) -> AiResponse {
    let mut text = format!(
        "Arbiter regraded this from {} to {}",
        confidence_name(finding.confidence),
        confidence_name(confidence)
    );
    if !verdict.rationale.trim().is_empty() {
        text.push_str(": ");
        text.push_str(verdict.rationale.trim());
    }
    AiResponse {
        id: format!("arbiter-{}", finding.responses.len() + 1),
        in_reply_to: String::new(),
        timestamp: String::new(),
        text,
        new_findings: Vec::new(),
    }
}

const fn confidence_name(confidence: Confidence) -> &'static str {
    match confidence {
        Confidence::Confirmed => "confirmed",
        Confidence::Tentative => "tentative",
        Confidence::Informational => "informational",
        Confidence::Dropped => "dropped",
    }
}

// ADR 0107
pub fn carry_verdicts(
    next: &mut ArbiterReview,
    prior: Option<&ArbiterReview>,
    prior_hash: &str,
    scope_paths: &[String],
) {
    let Some(prior) = prior.filter(|prior| prior.diff_hash == prior_hash) else {
        return;
    };
    let scope: HashSet<&str> = scope_paths.iter().map(String::as_str).collect();
    let judged: HashSet<String> = next.verdicts.iter().map(|v| v.id.clone()).collect();
    next.verdicts.extend(
        prior
            .verdicts
            .iter()
            .filter(|verdict| !scope.contains(verdict.file.as_str()))
            .filter(|verdict| !judged.contains(&verdict.id))
            .cloned(),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::identity::finding_key;
    use crate::review::{ErFileReview, RiskLevel};

    const HASH: &str = "diff-hash";
    const TITLE: &str = "unchecked user input";

    const fn confidence_name(confidence: Confidence) -> &'static str {
        match confidence {
            Confidence::Confirmed => "confirmed",
            Confidence::Tentative => "tentative",
            Confidence::Informational => "informational",
            Confidence::Dropped => "dropped",
        }
    }

    fn finding(confidence: Confidence) -> Finding {
        serde_json::from_value(serde_json::json!({
            "id": "f-1",
            "severity": "high",
            "title": TITLE,
            "line_start": 10,
            "confidence": confidence_name(confidence),
        }))
        .expect("a minimal finding deserializes")
    }

    fn review_with(findings: Vec<Finding>) -> ErReview {
        ErReview {
            version: 1,
            diff_hash: HASH.to_string(),
            created_at: String::new(),
            base_branch: String::new(),
            head_branch: String::new(),
            files: HashMap::from([(
                "src/a.rs".to_string(),
                ErFileReview {
                    risk: RiskLevel::High,
                    risk_reason: String::new(),
                    summary: String::new(),
                    findings,
                },
            )]),
            file_hashes: HashMap::new(),
        }
    }

    fn verdict(ruling: ArbiterRuling, confidence: Option<Confidence>) -> ArbiterVerdict {
        ArbiterVerdict {
            id: finding_key("src/a.rs", Some(10), None, TITLE),
            file: "src/a.rs".to_string(),
            verdict: ruling,
            confidence,
            merged_into: None,
            rationale: "Reproduced against the diff.".to_string(),
            raised_by: Vec::new(),
            providers: Vec::new(),
            origin: None,
        }
    }

    fn arbiter(diff_hash: &str, verdicts: Vec<ArbiterVerdict>) -> ArbiterReview {
        ArbiterReview {
            version: 1,
            diff_hash: diff_hash.to_string(),
            created_at: String::new(),
            run_id: "arena-1".to_string(),
            verdicts,
        }
    }

    #[test]
    fn a_regrade_is_tagged_as_the_arbiters_own() {
        let response = regrade_response(
            &finding(Confidence::Tentative),
            Confidence::Confirmed,
            &verdict(ArbiterRuling::Kept, Some(Confidence::Confirmed)),
        );
        assert!(is_arbiter_ruling(&response), "id was {:?}", response.id);
        assert!(
            response.id.starts_with("arbiter-"),
            "the predicate and the assignment must agree on the format"
        );

        let plain = AiResponse {
            id: "r-1".to_string(),
            ..response
        };
        assert!(!is_arbiter_ruling(&plain));
    }

    #[test]
    fn arbiter_overlay_restores_host_provider_ids() {
        let mut review = review_with(vec![finding(Confidence::Tentative)]);
        let mut verdict = verdict(ArbiterRuling::Kept, Some(Confidence::Confirmed));
        verdict.providers = vec!["provider-a".into(), "provider-b".into()];
        merge_arbiter_into_review(&mut review, &arbiter(HASH, vec![verdict]));
        assert_eq!(
            review.files["src/a.rs"].findings[0].providers,
            ["provider-a", "provider-b"]
        );
    }

    #[test]
    fn legacy_arbiter_verdict_defaults_providers_to_empty() {
        let verdict: ArbiterVerdict = serde_json::from_value(serde_json::json!({
            "id": "claim", "verdict": "kept"
        }))
        .unwrap();
        assert!(verdict.providers.is_empty());
    }

    #[test]
    fn a_regrade_replaces_the_self_report_and_keeps_the_original() {
        let mut review = review_with(vec![finding(Confidence::Confirmed)]);
        let before = review.files["src/a.rs"].findings[0].confidence;

        let effect = merge_arbiter_into_review(
            &mut review,
            &arbiter(
                HASH,
                vec![verdict(ArbiterRuling::Kept, Some(Confidence::Tentative))],
            ),
        );

        let f = &review.files["src/a.rs"].findings[0];
        assert_eq!(f.confidence, Confidence::Tentative);
        assert_eq!(effect.regraded, 1);
        assert!(f.is_active(), "a regrade is not a drop");
        assert_eq!(f.responses.len(), 1, "the producer's grade is recoverable");
        assert!(f.responses[0].text.contains(confidence_name(before)));
        assert!(f.responses[0].text.contains("Reproduced against the diff."));
    }

    #[test]
    fn agreeing_verdicts_leave_the_finding_alone() {
        let mut review = review_with(vec![finding(Confidence::Confirmed)]);

        let effect = merge_arbiter_into_review(
            &mut review,
            &arbiter(
                HASH,
                vec![verdict(ArbiterRuling::Kept, Some(Confidence::Confirmed))],
            ),
        );

        let f = &review.files["src/a.rs"].findings[0];
        assert!(f.responses.is_empty(), "no regrade, no trail");
        assert_eq!(
            effect,
            ArbiterEffect {
                kept: 1,
                ..Default::default()
            }
        );
    }

    #[test]
    fn dropped_and_merged_findings_go_inactive_and_are_counted() {
        for (ruling, expected) in [
            (
                ArbiterRuling::Dropped,
                ArbiterEffect {
                    dropped: 1,
                    ..Default::default()
                },
            ),
            (
                ArbiterRuling::Merged,
                ArbiterEffect {
                    merged: 1,
                    ..Default::default()
                },
            ),
        ] {
            let mut review = review_with(vec![finding(Confidence::Confirmed)]);

            let effect =
                merge_arbiter_into_review(&mut review, &arbiter(HASH, vec![verdict(ruling, None)]));

            let f = &review.files["src/a.rs"].findings[0];
            assert!(
                !f.is_active(),
                "{ruling:?} must hide it — `is_active` is what every consumer reads"
            );
            assert_eq!(effect, expected);
            assert_eq!(
                effect.hidden(),
                1,
                "the UI can say how many it is not showing"
            );
        }
    }

    #[test]
    fn a_verdict_carries_the_full_raiser_set_onto_the_finding() {
        let mut review = review_with(vec![finding(Confidence::Confirmed)]);
        review.files.get_mut("src/a.rs").unwrap().findings[0].lens = "security".to_string();

        let mut v = verdict(ArbiterRuling::Kept, None);
        v.raised_by = vec!["reliability".to_string(), "security".to_string()];
        merge_arbiter_into_review(&mut review, &arbiter(HASH, vec![v]));

        let f = &review.files["src/a.rs"].findings[0];
        assert_eq!(f.raised_by, vec!["reliability", "security"]);
        assert_eq!(
            f.lens, "security",
            "the lens stays the one it is filed under"
        );
    }

    #[test]
    fn a_verdict_without_raisers_does_not_clear_the_findings_own() {
        let mut review = review_with(vec![finding(Confidence::Confirmed)]);
        review.files.get_mut("src/a.rs").unwrap().findings[0].raised_by =
            vec!["security".to_string()];

        merge_arbiter_into_review(
            &mut review,
            &arbiter(HASH, vec![verdict(ArbiterRuling::Kept, None)]),
        );

        assert_eq!(
            review.files["src/a.rs"].findings[0].raised_by,
            vec!["security"]
        );
    }

    #[test]
    fn one_verdict_over_two_rows_is_counted_once() {
        let mut review = review_with(vec![
            finding(Confidence::Confirmed),
            finding(Confidence::Confirmed),
        ]);

        let effect = merge_arbiter_into_review(
            &mut review,
            &arbiter(HASH, vec![verdict(ArbiterRuling::Dropped, None)]),
        );

        let rows = &review.files["src/a.rs"].findings;
        assert!(
            rows.iter().all(|f| !f.is_active()),
            "both rows take the ruling"
        );
        assert_eq!(effect.dropped, 1, "but it is one ruling, counted once");
        assert_eq!(effect.unmatched, 0);
    }

    #[test]
    fn a_dropped_finding_records_no_regrade() {
        let mut review = review_with(vec![finding(Confidence::Tentative)]);

        let effect = merge_arbiter_into_review(
            &mut review,
            &arbiter(
                HASH,
                vec![verdict(ArbiterRuling::Dropped, Some(Confidence::Confirmed))],
            ),
        );

        let f = &review.files["src/a.rs"].findings[0];
        assert_eq!(f.confidence, Confidence::Dropped);
        assert!(
            f.responses.is_empty(),
            "a hidden finding has no grade worth narrating"
        );
        assert_eq!(
            effect,
            ArbiterEffect {
                dropped: 1,
                ..Default::default()
            }
        );
    }

    #[test]
    fn verdicts_for_another_diff_are_ignored() {
        let mut review = review_with(vec![finding(Confidence::Confirmed)]);

        let effect = merge_arbiter_into_review(
            &mut review,
            &arbiter(
                "some-other-hash",
                vec![verdict(ArbiterRuling::Dropped, None)],
            ),
        );

        assert_eq!(
            effect,
            ArbiterEffect {
                unmatched: 1,
                ..Default::default()
            },
            "the verdict exists but describes another diff — reported, and nothing applied"
        );
        assert!(review.files["src/a.rs"].findings[0].is_active());
    }

    #[test]
    fn verdicts_that_match_no_finding_are_counted() {
        let mut review = review_with(vec![finding(Confidence::Confirmed)]);
        let mut orphan = verdict(ArbiterRuling::Dropped, None);
        orphan.id = finding_key("src/elsewhere.rs", Some(1), None, "a different claim");

        let effect = merge_arbiter_into_review(&mut review, &arbiter(HASH, vec![orphan]));

        assert_eq!(
            effect,
            ArbiterEffect {
                unmatched: 1,
                ..Default::default()
            },
            "nothing was applied — a stray drop here would pass the old assertion"
        );
        assert!(review.files["src/a.rs"].findings[0].is_active());
    }

    #[test]
    fn a_reworded_claim_does_not_inherit_the_verdict() {
        let mut review = review_with(vec![finding(Confidence::Confirmed)]);
        review.files.get_mut("src/a.rs").unwrap().findings[0].title =
            "unchecked user input reaches the cache key".to_string();

        let effect = merge_arbiter_into_review(
            &mut review,
            &arbiter(HASH, vec![verdict(ArbiterRuling::Dropped, None)]),
        );

        assert_eq!(
            effect,
            ArbiterEffect {
                unmatched: 1,
                ..Default::default()
            },
            "the verdict is orphaned by the new key, and says so"
        );
        assert!(review.files["src/a.rs"].findings[0].is_active());
    }

    #[test]
    fn the_overlay_is_not_accumulative_across_runs() {
        let load = || review_with(vec![finding(Confidence::Confirmed)]);
        let verdicts = || {
            arbiter(
                HASH,
                vec![verdict(ArbiterRuling::Kept, Some(Confidence::Tentative))],
            )
        };

        let mut once = load();
        merge_arbiter_into_review(&mut once, &verdicts());

        let mut twice = load();
        merge_arbiter_into_review(&mut twice, &verdicts());
        merge_arbiter_into_review(&mut twice, &verdicts());

        assert_eq!(
            once.files["src/a.rs"].findings[0].responses.len(),
            twice.files["src/a.rs"].findings[0].responses.len(),
            "the second pass sees an already-graded finding and adds nothing"
        );
    }

    #[test]
    fn a_changes_only_arbiter_keeps_earlier_verdicts_outside_its_scope() {
        let outside = ArbiterVerdict {
            id: finding_key("src/b.rs", Some(3), None, "Outside"),
            file: "src/b.rs".to_string(),
            ..verdict(ArbiterRuling::Dropped, None)
        };
        let inside = verdict(ArbiterRuling::Kept, None);
        let prior = arbiter("old", vec![inside.clone(), outside.clone()]);
        let scope = vec!["src/a.rs".to_string()];

        let mut next = arbiter("new", vec![]);
        carry_verdicts(&mut next, Some(&prior), "old", &scope);
        assert_eq!(next.diff_hash, "new");
        let ids: Vec<&str> = next.verdicts.iter().map(|v| v.id.as_str()).collect();
        assert_eq!(ids, [outside.id.as_str()]);

        let mut from_another_generation = arbiter("new", vec![]);
        carry_verdicts(&mut from_another_generation, Some(&prior), "older", &scope);
        assert!(from_another_generation.verdicts.is_empty());
    }

    #[test]
    fn a_verdict_without_an_origin_loads_and_saves_as_before() {
        let old: ArbiterVerdict =
            serde_json::from_value(serde_json::json!({"id": "v1", "verdict": "kept"})).unwrap();
        assert_eq!(old.origin, None);
        let raw = serde_json::to_value(&old).unwrap();
        assert!(raw.get("origin").is_none(), "{raw}");

        let mut stamped = old;
        stamped.origin = Some(VerdictOrigin {
            run_id: "run".into(),
            provider_id: "anthropic".into(),
            model_id: "opus".into(),
            ruled_at: "2026-10-23T10:00:00Z".into(),
        });
        let back: ArbiterVerdict =
            serde_json::from_value(serde_json::to_value(&stamped).unwrap()).unwrap();
        assert_eq!(back.origin, stamped.origin);
    }

    #[test]
    fn a_backfill_names_the_overlays_run_and_never_overwrites() {
        let own = VerdictOrigin {
            run_id: "deep".into(),
            ..VerdictOrigin::default()
        };
        let mut stamped = verdict(ArbiterRuling::Kept, None);
        stamped.origin = Some(own.clone());
        let mut overlay = arbiter(HASH, vec![stamped, verdict(ArbiterRuling::Dropped, None)]);
        overlay.run_id = "quick".into();
        overlay.created_at = "T".into();
        overlay.backfill_origins(Some(("openai".into(), "gpt".into())));
        assert_eq!(overlay.verdicts[0].origin, Some(own));
        assert_eq!(
            overlay.verdicts[1].origin,
            Some(VerdictOrigin {
                run_id: "quick".into(),
                provider_id: "openai".into(),
                model_id: "gpt".into(),
                ruled_at: "T".into(),
            })
        );

        let mut unnamed = arbiter(HASH, vec![verdict(ArbiterRuling::Kept, None)]);
        unnamed.run_id.clear();
        unnamed.backfill_origins(None);
        assert_eq!(unnamed.verdicts[0].origin, None);
    }
}
