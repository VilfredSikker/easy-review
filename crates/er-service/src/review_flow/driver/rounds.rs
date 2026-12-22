use std::collections::{BTreeMap, HashMap, HashSet};

use anyhow::Result;
use er_core::accepted_findings::{AcceptedFinding, AcceptedFindings};
use er_core::review::ErReview;
use er_core::review_flow::FlowDepth;
use er_core::review_rounds::{
    abandon_round, add_late_findings, changes_only_depth, last_round_start, plan_next_round,
    record_round_without, round_of_run, start_round, PendingRound, ReviewRounds, RoundKind,
    RoundPlan, StepBack,
};
use er_store::kinds::review_rounds::update_review_rounds;

use super::ReviewFlows;

pub struct StartedRound {
    pub(super) pending: PendingRound,
    step_back: Option<StepBack>,
    pub(super) changes_only: Option<ChangesOnlyPlan>,
}

#[derive(Debug, Clone)]
pub struct ChangesOnlyPlan {
    pub(super) paths: Vec<String>,
    pub(super) depth: FlowDepth,
    pub(super) lenses: Vec<String>,
    pub(super) prior_hash: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RoundRefused {
    StepBack { after_round: u32 },
    NothingChanged { round: u32 },
}

impl std::fmt::Display for RoundRefused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::StepBack { after_round } => write!(
                f,
                "Review stopped: the last {} review rounds, up to round {after_round}, each left an Important finding open. Step back and look at the repeated patterns, or use Review everything again",
                er_core::review_rounds::ROUND_CAP
            ),
            Self::NothingChanged { round } => write!(
                f,
                "Nothing changed since review round {round}; use Review everything again to review it anyway"
            ),
        }
    }
}

impl RoundRefused {
    pub fn note(&self) -> String {
        match self {
            Self::StepBack { after_round } => format!(
                "Step back: the review rounds up to round {after_round} each left an Important finding open. The step-back card in Findings lists the repeated patterns; Review everything again reviews it anyway."
            ),
            Self::NothingChanged { round } => format!(
                "Up to date: nothing changed since review round {round}. Review everything again reviews it anyway."
            ),
        }
    }
}

impl std::error::Error for RoundRefused {}

enum Begun {
    Started(Box<StartedRound>),
    Refused(RoundRefused),
}

impl ReviewFlows {
    pub(super) fn begin_review_round(
        er_dir: &str,
        raw_diff: &str,
        diff_hash: &str,
        by_hand: bool,
    ) -> Result<Option<StartedRound>> {
        let file_hashes: BTreeMap<String, String> =
            er_core::hash::compute_per_file_hashes(raw_diff)
                .into_iter()
                .collect();
        let now = er_core::clock::now_rfc3339();
        let mut begun = None;
        let written = update_review_rounds(er_dir, |rounds| {
            let kind = match plan_next_round(rounds, diff_hash, &file_hashes, by_hand, &now) {
                RoundPlan::StepBack(step_back) => {
                    begun = Some(Begun::Refused(RoundRefused::StepBack {
                        after_round: step_back.after_round,
                    }));
                    rounds.step_back = Some(step_back);
                    return;
                }
                RoundPlan::NothingChanged => {
                    begun = Some(Begun::Refused(RoundRefused::NothingChanged {
                        round: rounds.last_round().map_or(0, |round| round.n),
                    }));
                    return;
                }
                RoundPlan::FullByHand => (RoundKind::FullByHand, None),
                RoundPlan::ChangesOnly { paths } => {
                    match changes_only_plan(er_dir, rounds, raw_diff, &file_hashes, paths) {
                        Some(plan) => (RoundKind::ChangesOnly, Some(plan)),
                        None => (RoundKind::Full, None),
                    }
                }
                RoundPlan::Full => (RoundKind::Full, None),
            };
            let (kind, changes_only) = kind;
            let pending = PendingRound {
                kind,
                diff_hash: diff_hash.to_owned(),
                file_hashes: file_hashes.clone(),
                started_at: now.clone(),
            };
            let step_back = start_round(rounds, pending.clone());
            begun = Some(Begun::Started(Box::new(StartedRound {
                pending,
                step_back,
                changes_only,
            })));
        });
        if let Err(error) = written {
            log::warn!("review flow: could not count the review round: {error}");
            return Ok(None);
        }
        match begun {
            Some(Begun::Started(started)) => Ok(Some(*started)),
            Some(Begun::Refused(refused)) => Err(refused.into()),
            None => Ok(None),
        }
    }

    pub(super) fn abandon_review_round(er_dir: &str, started: Option<&StartedRound>) {
        let Some(started) = started else {
            return;
        };
        let written = update_review_rounds(er_dir, |rounds| {
            abandon_round(rounds, &started.pending, started.step_back.clone());
        });
        if let Err(error) = written {
            log::warn!("review flow: could not clear the unfinished review round: {error}");
        }
    }

    pub(super) fn record_review_round(
        er_dir: &str,
        start: &PendingRound,
        depth: Option<FlowDepth>,
    ) {
        let (review, not_posted) = projected_review(er_dir, &start.diff_hash);
        let now = er_core::clock::now_rfc3339();
        let written = update_review_rounds(er_dir, |rounds| {
            let late = accepted_for_earlier_rounds(er_dir, rounds, start, |row| {
                row.raised_on(&start.diff_hash)
            });
            record_round_without(
                rounds,
                start,
                depth.unwrap_or_default(),
                review.as_ref(),
                &late,
                not_posted,
                &now,
            );
        });
        if let Err(error) = written {
            log::warn!("review flow: could not record the review round: {error}");
        }
    }

    pub(super) fn rerecord_review_round(er_dir: &str, run: &er_core::arena::ArenaRun) {
        let diff_hash = run.diff_hash.as_str();
        let same_head = |row: &AcceptedFinding| {
            row.raised_on(diff_hash)
                || run
                    .view_diff_hash
                    .as_deref()
                    .is_some_and(|view| row.raised_on(view))
        };
        let (review, not_posted) =
            projected_review_where(er_dir, diff_hash, same_head, |outcome| {
                outcome.checked_at <= run.created_at
                    || outcome.diff_hash == diff_hash
                    || Some(&outcome.diff_hash) == run.view_diff_hash.as_ref()
            });
        let now = er_core::clock::now_rfc3339();
        let written = update_review_rounds(er_dir, |rounds| {
            let Some((start, depth)) = last_round_start(rounds) else {
                return;
            };
            let Some(round) = round_of_run(rounds, diff_hash, &run.created_at) else {
                return;
            };
            let (n, recorded) = (round.n, round.finished_at.clone());
            if rounds.last_round() != Some(round) {
                let late = accepted_ids_where(er_dir, |row| {
                    row.run_id == run.id && row.accepted_at > recorded
                });
                add_late_findings(rounds, n, review.as_ref(), &late);
                return;
            }
            let late = accepted_for_earlier_rounds(er_dir, rounds, &start, same_head);
            record_round_without(
                rounds,
                &start,
                depth,
                review.as_ref(),
                &late,
                not_posted,
                &now,
            );
        });
        if let Err(error) = written {
            log::warn!("review flow: could not record the accepted review round: {error}");
        }
    }
}

fn accepted_for_earlier_rounds(
    er_dir: &str,
    rounds: &ReviewRounds,
    start: &PendingRound,
    same_head: impl Fn(&AcceptedFinding) -> bool,
) -> std::collections::BTreeSet<String> {
    accepted_ids_where(er_dir, |row| {
        let counted =
            (rounds.rounds.iter()).any(|round| round.late_blocking.contains(&row.finding.id));
        row.accepted_at > start.started_at && (counted || !same_head(row))
    })
}

fn accepted_ids_where(
    er_dir: &str,
    keep: impl Fn(&AcceptedFinding) -> bool,
) -> std::collections::BTreeSet<String> {
    er_store::layout::read_found::<AcceptedFindings>(er_dir, ())
        .into_iter()
        .flat_map(|held| held.findings)
        .filter(keep)
        .map(|row| row.finding.id)
        .collect()
}

// ADR 0107
fn changes_only_plan(
    er_dir: &str,
    rounds: &ReviewRounds,
    raw_diff: &str,
    file_hashes: &BTreeMap<String, String>,
    paths: Vec<String>,
) -> Option<ChangesOnlyPlan> {
    let last = rounds.last_round()?;
    let prior_hash = last.diff_hash.clone();
    if er_core::diff::filter_raw_diff_by_paths(raw_diff, &paths)
        .trim()
        .is_empty()
    {
        return None;
    }
    let triage = er_store::kinds::triage::load_triage_review(er_dir)?;
    let (_, lenses) = er_core::review_flow::plan_for_triage(&triage)?;
    let current: HashMap<String, String> = file_hashes.clone().into_iter().collect();
    let reviewed: HashMap<String, String> = last.file_hashes.clone().into_iter().collect();
    let (general, _) = er_store::kinds::loader::load_composed_general(er_dir, &prior_hash);
    let experts = er_store::kinds::loader::load_composed_experts(er_dir, &prior_hash);
    let reusable = |lens: &String| {
        if lens == "general" {
            general.as_ref().is_some_and(|review| {
                review.diff_hash == prior_hash
                    && er_core::scoped::base_survives_outside_scope(
                        &review.file_hashes,
                        review.files.keys(),
                        &paths,
                        &current,
                    )
            })
        } else {
            experts.iter().any(|expert| {
                expert.expert_id == *lens
                    && expert.diff_hash == prior_hash
                    && er_core::scoped::base_survives_outside_scope(
                        &reviewed,
                        expert.files.keys(),
                        &paths,
                        &current,
                    )
            })
        }
    };
    if lenses.is_empty() || !lenses.iter().all(reusable) {
        return None;
    }
    Some(ChangesOnlyPlan {
        paths,
        depth: changes_only_depth(last.depth),
        lenses,
        prior_hash,
    })
}

fn projected_review(er_dir: &str, diff_hash: &str) -> (Option<ErReview>, usize) {
    projected_review_where(er_dir, diff_hash, |row| row.raised_on(diff_hash), |_| true)
}

// ADR 0142
fn projected_review_where(
    er_dir: &str,
    diff_hash: &str,
    same_head: impl Fn(&AcceptedFinding) -> bool,
    counts: impl Fn(&er_core::accepted_validation::AcceptedOutcome) -> bool,
) -> (Option<ErReview>, usize) {
    let state = er_store::kinds::loader::load_ai_state_with_checks(er_dir, diff_hash, counts);
    let review = state.review.map(|mut review| {
        if review.diff_hash != diff_hash {
            let accepted: HashSet<String> =
                er_store::layout::read_found::<AcceptedFindings>(er_dir, ())
                    .map(|held| held.findings)
                    .unwrap_or_default()
                    .into_iter()
                    .filter(|row| same_head(row))
                    .map(|row| row.finding.id)
                    .collect();
            for file in review.files.values_mut() {
                file.findings.retain(|row| accepted.contains(&row.id));
            }
        }
        review
    });
    (review, state.repeat_effect.not_posted)
}
