use std::collections::{BTreeMap, HashSet};

use anyhow::{bail, Result};
use er_core::accepted_findings::AcceptedFindings;
use er_core::review::ErReview;
use er_core::review_flow::FlowDepth;
use er_core::review_rounds::{
    abandon_round, last_round_start, plan_next_round, record_round, start_round, PendingRound,
    RoundKind, RoundPlan, StepBack,
};
use er_store::kinds::review_rounds::update_review_rounds;

use super::ReviewFlows;

pub struct StartedRound {
    pub(super) pending: PendingRound,
    step_back: Option<StepBack>,
}

enum Begun {
    Started(StartedRound),
    SteppedBack { after_round: u32 },
    NothingChanged { round: u32 },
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
                    begun = Some(Begun::SteppedBack {
                        after_round: step_back.after_round,
                    });
                    rounds.step_back = Some(step_back);
                    return;
                }
                RoundPlan::NothingChanged => {
                    begun = Some(Begun::NothingChanged {
                        round: rounds.last_round().map_or(0, |round| round.n),
                    });
                    return;
                }
                RoundPlan::FullByHand => RoundKind::FullByHand,
                RoundPlan::Full | RoundPlan::ChangesOnly { .. } => RoundKind::Full,
            };
            let pending = PendingRound {
                kind,
                diff_hash: diff_hash.to_owned(),
                file_hashes: file_hashes.clone(),
                started_at: now.clone(),
            };
            let step_back = start_round(rounds, pending.clone());
            begun = Some(Begun::Started(StartedRound { pending, step_back }));
        });
        if let Err(error) = written {
            log::warn!("review flow: could not count the review round: {error}");
            return Ok(None);
        }
        match begun {
            Some(Begun::Started(started)) => Ok(Some(started)),
            Some(Begun::SteppedBack { after_round }) => bail!(
                "Review stopped: the last {} review rounds, up to round {after_round}, each left an Important finding open. Step back and look at the repeated patterns, or use Review everything again",
                er_core::review_rounds::ROUND_CAP
            ),
            Some(Begun::NothingChanged { round }) => bail!(
                "Nothing changed since review round {round}; use Review everything again to review it anyway"
            ),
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
            record_round(
                rounds,
                start,
                depth.unwrap_or_default(),
                review.as_ref(),
                not_posted,
                &now,
            );
        });
        if let Err(error) = written {
            log::warn!("review flow: could not record the review round: {error}");
        }
    }

    pub(super) fn rerecord_review_round(er_dir: &str, diff_hash: &str) {
        let (review, not_posted) = projected_review(er_dir, diff_hash);
        let now = er_core::clock::now_rfc3339();
        let written = update_review_rounds(er_dir, |rounds| {
            let Some((start, depth)) = last_round_start(rounds) else {
                return;
            };
            if start.diff_hash != diff_hash {
                return;
            }
            record_round(rounds, &start, depth, review.as_ref(), not_posted, &now);
        });
        if let Err(error) = written {
            log::warn!("review flow: could not record the accepted review round: {error}");
        }
    }
}

fn projected_review(er_dir: &str, diff_hash: &str) -> (Option<ErReview>, usize) {
    let state = er_store::kinds::loader::load_ai_state(er_dir, diff_hash, None);
    let review = state.review.map(|mut review| {
        if review.diff_hash != diff_hash {
            let accepted: HashSet<String> =
                er_store::layout::read_found::<AcceptedFindings>(er_dir, ())
                    .map(|held| held.findings)
                    .unwrap_or_default()
                    .into_iter()
                    .filter(|row| row.run_diff_hash == diff_hash)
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
