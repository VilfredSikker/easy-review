use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::artifact::Artifact;
use crate::dispositions::{DispositionKind, FindingDispositions};
use crate::identity::no_repeat_key;
use crate::review::{Confidence, ErReview, Finding};
use crate::review_flow::FlowDepth;

#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum RoundKind {
    #[default]
    Full,
    ChangesOnly,
    FullByHand,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct ReviewRound {
    #[serde(default)]
    pub n: u32,
    #[serde(default)]
    pub kind: RoundKind,
    #[serde(default)]
    pub depth: FlowDepth,
    #[serde(default)]
    pub diff_hash: String,
    #[serde(default)]
    pub file_hashes: BTreeMap<String, String>,
    #[serde(default)]
    pub finished_at: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum LedgerState {
    Raised,
    Fixed,
    Promoted,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct LedgerEntry {
    pub state: LedgerState,
    #[serde(default)]
    pub pattern: String,
    #[serde(default)]
    pub round: u32,
    #[serde(default)]
    pub recurring: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[schemars(
    description = "The review rounds er counted for one view, and what became of each finding key across them."
)]
pub struct ReviewRounds {
    #[serde(default)]
    pub rounds: Vec<ReviewRound>,
    #[serde(default)]
    pub ledger: BTreeMap<String, LedgerEntry>,
}

impl Artifact for ReviewRounds {
    const KIND: &'static str = "review-rounds";
    const VERSION: u32 = 1;
    const FILE: &'static str = "review-rounds.json";
    type Slot = ();
}

impl ReviewRounds {
    pub fn generation(&self) -> u32 {
        u32::try_from(self.rounds.len()).unwrap_or(u32::MAX)
    }

    fn generation_at(&self, recorded_at: &str) -> u32 {
        let finished = self
            .rounds
            .iter()
            .filter(|round| round.finished_at.as_str() <= recorded_at)
            .count();
        u32::try_from(finished).unwrap_or(u32::MAX)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dismissal {
    pub key: String,
    pub fixed: bool,
    pub recorded_at: String,
}

pub fn dismissals(held: &FindingDispositions) -> Vec<Dismissal> {
    held.dispositions
        .iter()
        .map(|record| Dismissal {
            key: if record.repeat_key.is_empty() {
                no_repeat_key(&record.file, &record.title)
            } else {
                record.repeat_key.clone()
            },
            fixed: record.kind == DispositionKind::Fixed,
            recorded_at: record.recorded_at.clone(),
        })
        .collect()
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RepeatEffect {
    pub not_posted: usize,
    pub recurring: usize,
}

// ADR 0107
pub fn apply_no_repeat(
    review: &mut ErReview,
    rounds: &ReviewRounds,
    dismissed: &[Dismissal],
) -> RepeatEffect {
    let mut effect = RepeatEffect::default();
    let generation = rounds.generation();
    if generation == 0 {
        return effect;
    }
    let earlier = |dismissal: &Dismissal| rounds.generation_at(&dismissal.recorded_at) < generation;
    for (path, file_review) in &mut review.files {
        for finding in &mut file_review.findings {
            if !finding.is_active() {
                continue;
            }
            let key = no_repeat_key(path, &finding.title);
            let ledger = rounds
                .ledger
                .get(&key)
                .filter(|entry| entry.round < generation);
            let answered = |fixed: bool| {
                dismissed
                    .iter()
                    .any(|d| d.key == key && d.fixed == fixed && earlier(d))
            };
            if ledger.is_some_and(|entry| entry.state == LedgerState::Promoted) || answered(false) {
                finding.confidence = Confidence::Dropped;
                effect.not_posted += 1;
            } else if ledger.is_some_and(|entry| entry.state == LedgerState::Fixed)
                || answered(true)
            {
                finding.recurring = true;
                effect.recurring += 1;
            }
        }
    }
    effect
}

pub fn mark_promoted(rounds: &mut ReviewRounds, file: &str, finding: &Finding) {
    let round = rounds.generation();
    rounds.ledger.insert(
        no_repeat_key(file, &finding.title),
        LedgerEntry {
            state: LedgerState::Promoted,
            pattern: finding.pattern.clone(),
            round,
            recurring: false,
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::review::ErFileReview;
    use std::collections::HashMap;

    fn finding(title: &str, line: usize) -> Finding {
        serde_json::from_value(serde_json::json!({
            "id": format!("f-{line}"),
            "severity": "high",
            "title": title,
            "line_start": line,
            "confidence": "confirmed",
        }))
        .unwrap()
    }

    fn review(rows: Vec<Finding>) -> ErReview {
        ErReview {
            version: 1,
            diff_hash: "h2".to_string(),
            created_at: String::new(),
            base_branch: String::new(),
            head_branch: String::new(),
            files: HashMap::from([(
                "src/a.rs".to_string(),
                ErFileReview {
                    risk: crate::review::RiskLevel::High,
                    risk_reason: String::new(),
                    summary: String::new(),
                    findings: rows,
                },
            )]),
            file_hashes: HashMap::new(),
        }
    }

    fn round(n: u32, finished_at: &str) -> ReviewRound {
        ReviewRound {
            n,
            finished_at: finished_at.to_string(),
            ..ReviewRound::default()
        }
    }

    fn rounds(finished: &[&str]) -> ReviewRounds {
        ReviewRounds {
            rounds: finished
                .iter()
                .zip(1..)
                .map(|(at, n)| round(n, at))
                .collect(),
            ledger: BTreeMap::new(),
        }
    }

    fn dismissal(title: &str, fixed: bool, recorded_at: &str) -> Dismissal {
        Dismissal {
            key: no_repeat_key("src/a.rs", title),
            fixed,
            recorded_at: recorded_at.to_string(),
        }
    }

    fn rows(review: &ErReview) -> &[Finding] {
        &review.files["src/a.rs"].findings
    }

    #[test]
    fn no_repeat_key_ignores_line() {
        let mut review = review(vec![finding("Missing null check", 400)]);
        let effect = apply_no_repeat(
            &mut review,
            &rounds(&["2026-12-01T00:00:00Z", "2026-12-03T00:00:00Z"]),
            &[dismissal(
                "missing  NULL check",
                false,
                "2026-12-02T00:00:00Z",
            )],
        );
        assert_eq!(effect.not_posted, 1);
        assert_eq!(rows(&review)[0].confidence, Confidence::Dropped);
    }

    #[test]
    fn dismissed_key_hidden_and_counted() {
        let mut review = review(vec![finding("claim", 1), finding("other", 2)]);
        let effect = apply_no_repeat(
            &mut review,
            &rounds(&["2026-12-01T00:00:00Z", "2026-12-03T00:00:00Z"]),
            &[dismissal("claim", false, "2026-12-02T00:00:00Z")],
        );
        assert_eq!(
            effect,
            RepeatEffect {
                not_posted: 1,
                recurring: 0
            }
        );
        let rows = rows(&review);
        assert!(!rows[0].is_active());
        assert!(rows[1].is_active());
        assert!(!rows[0].recurring);
    }

    #[test]
    fn a_dismissal_in_the_latest_round_hides_nothing() {
        let mut review = review(vec![finding("claim", 7)]);
        let effect = apply_no_repeat(
            &mut review,
            &rounds(&["2026-12-01T00:00:00Z"]),
            &[
                dismissal("claim", false, "2026-12-02T00:00:00Z"),
                dismissal("claim", true, "2026-12-02T00:00:00Z"),
            ],
        );
        assert_eq!(effect, RepeatEffect::default());
        assert!(rows(&review)[0].is_active());
        assert!(!rows(&review)[0].recurring);
    }

    #[test]
    fn without_a_counted_round_nothing_is_hidden() {
        let mut review = review(vec![finding("claim", 1)]);
        let effect = apply_no_repeat(
            &mut review,
            &ReviewRounds::default(),
            &[dismissal("claim", false, "")],
        );
        assert_eq!(effect, RepeatEffect::default());
        assert!(rows(&review)[0].is_active());
    }

    #[test]
    fn promoted_key_hidden() {
        let mut held = rounds(&["2026-12-01T00:00:00Z"]);
        mark_promoted(&mut held, "src/a.rs", &finding("claim", 3));
        assert_eq!(held.ledger.values().next().map(|e| e.round), Some(1));

        let mut same_round = review(vec![finding("claim", 9)]);
        assert_eq!(
            apply_no_repeat(&mut same_round, &held, &[]),
            RepeatEffect::default()
        );

        held.rounds.push(round(2, "2026-12-03T00:00:00Z"));
        let mut later = review(vec![finding("claim", 9)]);
        let effect = apply_no_repeat(&mut later, &held, &[]);
        assert_eq!(effect.not_posted, 1);
        assert_eq!(rows(&later)[0].confidence, Confidence::Dropped);
    }

    #[test]
    fn fixed_outcome_returns_as_recurring() {
        let mut review = review(vec![finding("claim", 5)]);
        let effect = apply_no_repeat(
            &mut review,
            &rounds(&["2026-12-01T00:00:00Z", "2026-12-03T00:00:00Z"]),
            &[dismissal("claim", true, "2026-12-02T00:00:00Z")],
        );
        assert_eq!(
            effect,
            RepeatEffect {
                not_posted: 0,
                recurring: 1
            }
        );
        let row = &rows(&review)[0];
        assert!(row.is_active());
        assert!(row.recurring);
    }

    #[test]
    fn a_fixed_ledger_key_that_returns_is_recurring() {
        let mut held = rounds(&["2026-12-01T00:00:00Z", "2026-12-03T00:00:00Z"]);
        held.ledger.insert(
            no_repeat_key("src/a.rs", "claim"),
            LedgerEntry {
                state: LedgerState::Fixed,
                pattern: String::new(),
                round: 1,
                recurring: false,
            },
        );
        let mut review = review(vec![finding("claim", 5)]);
        assert_eq!(apply_no_repeat(&mut review, &held, &[]).recurring, 1);
    }

    #[test]
    fn a_dropped_or_resolved_row_is_left_alone() {
        let mut dropped = finding("claim", 1);
        dropped.confidence = Confidence::Dropped;
        let mut resolved = finding("claim", 2);
        resolved.resolved = true;
        let mut review = review(vec![dropped, resolved]);
        let effect = apply_no_repeat(
            &mut review,
            &rounds(&["2026-12-01T00:00:00Z", "2026-12-03T00:00:00Z"]),
            &[
                dismissal("claim", false, "2026-12-02T00:00:00Z"),
                dismissal("claim", true, "2026-12-02T00:00:00Z"),
            ],
        );
        assert_eq!(effect, RepeatEffect::default());
        assert!(rows(&review)[1].resolved);
        assert!(!rows(&review)[1].recurring);
    }

    #[test]
    fn dismissals_read_the_repeat_key_and_fall_back_to_file_and_title() {
        let held: FindingDispositions = serde_json::from_value(serde_json::json!({
            "dispositions": [
                {"key": "k1", "file": "src/a.rs", "title": "Claim", "kind": "wrong", "recorded_at": "t1"},
                {"key": "k2", "repeat_key": "rk", "file": "src/a.rs", "title": "x", "kind": "fixed"}
            ]
        }))
        .unwrap();
        assert_eq!(
            dismissals(&held),
            [
                Dismissal {
                    key: no_repeat_key("src/a.rs", "claim"),
                    fixed: false,
                    recorded_at: "t1".to_string(),
                },
                Dismissal {
                    key: "rk".to_string(),
                    fixed: true,
                    recorded_at: String::new(),
                },
            ]
        );
    }

    #[test]
    fn an_empty_record_reads_and_writes_in_key_order() {
        let held: ReviewRounds = serde_json::from_value(serde_json::json!({})).unwrap();
        assert_eq!(held, ReviewRounds::default());
        let mut held = rounds(&["2026-12-01T00:00:00Z"]);
        mark_promoted(&mut held, "src/b.rs", &finding("b", 1));
        mark_promoted(&mut held, "src/a.rs", &finding("a", 1));
        let text = serde_json::to_string(&held).unwrap();
        let back: ReviewRounds = serde_json::from_str(&text).unwrap();
        assert_eq!(back, held);
        assert!(text.contains(r#""kind":"full""#));
        assert!(text.contains(r#""depth":"standard""#));
        assert!(text.contains(r#""state":"promoted""#));
    }
}
