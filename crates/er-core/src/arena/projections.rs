use super::model::{
    ArbiterView, ArenaFinding, ArenaRun, FunnelCounts, FunnelStage, FunnelStages, MatrixRow,
    Verdict, ARENA_ARBITER_ROUND,
};
use super::model::{ReviewerRef, ARBITER_REVIEWER_ID};
use crate::config::AiHubConfig;
use crate::panel::PanelRun;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArenaRunSnapshot {
    pub run: ArenaRun,
    pub matrix: Vec<MatrixRow>,
    pub funnel: FunnelStages,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arbiter: Option<ArbiterView>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub panel: Option<PanelSummary>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PanelSummary {
    pub rounds: u8,
    pub round1_confirmed: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub round2_confirmed: Option<usize>,
    pub quorum_changed: bool,
}

impl PanelSummary {
    pub fn for_run(record: &PanelRun, run_id: &str) -> Option<Self> {
        if record.run_id != run_id {
            return None;
        }
        Some(Self {
            rounds: record.rounds,
            round1_confirmed: record.round1_quorum.confirmed.len(),
            round2_confirmed: record
                .round2_quorum
                .as_ref()
                .map(|agreement| agreement.confirmed.len()),
            quorum_changed: record.quorum_changed,
        })
    }
}

pub fn arbiter_display_label(hub: &AiHubConfig, arbiter: &ReviewerRef) -> String {
    hub.providers
        .get(&arbiter.provider_id)
        .and_then(|p| p.models.iter().find(|m| m.id == arbiter.model_id))
        .and_then(|m| m.label.clone())
        .unwrap_or_else(|| arbiter.model_id.clone())
}

pub fn build_arbiter_view(hub: &AiHubConfig, run: &ArenaRun) -> Option<ArbiterView> {
    if run.config.rounds < 2 || run.reviewers.len() < 2 {
        return None;
    }
    let label = arbiter_display_label(hub, &run.config.arbiter);
    Some(ArbiterView {
        label,
        provider_id: run.config.arbiter.provider_id.clone(),
        model_id: run.config.arbiter.model_id.clone(),
    })
}

pub fn build_snapshot_with_panel(
    hub: &AiHubConfig,
    run: ArenaRun,
    panel: Option<PanelSummary>,
) -> ArenaRunSnapshot {
    let arbiter = build_arbiter_view(hub, &run);
    let matrix = build_matrix(&run.findings);
    let funnel = build_funnel(&run.findings);
    ArenaRunSnapshot {
        run,
        matrix,
        funnel,
        arbiter,
        panel,
    }
}

pub fn build_snapshot(run: ArenaRun) -> ArenaRunSnapshot {
    let matrix = build_matrix(&run.findings);
    let funnel = build_funnel(&run.findings);
    ArenaRunSnapshot {
        run,
        matrix,
        funnel,
        arbiter: None,
        panel: None,
    }
}

fn arbiter_ballot(f: &ArenaFinding) -> (Option<super::model::Vote>, String) {
    for round in &f.rounds {
        if round.n == ARENA_ARBITER_ROUND {
            if let Some(b) = round.log.iter().find(|x| x.reviewer == ARBITER_REVIEWER_ID) {
                return (Some(b.vote.clone()), b.note.clone());
            }
        }
    }
    if !f.rationale.is_empty() {
        return (None, f.rationale.clone());
    }
    (None, String::new())
}

pub fn build_matrix(findings: &[ArenaFinding]) -> Vec<MatrixRow> {
    findings
        .iter()
        .map(|f| {
            let mut latest_vote = BTreeMap::new();
            for round in &f.rounds {
                for ballot in &round.log {
                    if ballot.reviewer == ARBITER_REVIEWER_ID {
                        continue;
                    }
                    latest_vote.insert(ballot.reviewer.clone(), ballot.vote.clone());
                }
            }
            let (arbiter_vote, arbiter_note) = arbiter_ballot(f);
            MatrixRow {
                finding_id: f.id.clone(),
                latest_vote,
                verdict: f.verdict.clone(),
                confidence: f.confidence,
                arbiter_vote,
                arbiter_note,
            }
        })
        .collect()
}

pub fn build_funnel(findings: &[ArenaFinding]) -> FunnelStages {
    let proposed = findings.len();
    let mut cross_checked = 0usize;
    let mut resolved = 0usize;
    let mut final_count = 0usize;
    let mut exited_at = BTreeMap::new();

    for f in findings {
        let has_round2 = f.rounds.iter().any(|r| r.n >= 2 && !r.log.is_empty());
        if has_round2 {
            cross_checked += 1;
        }
        if !matches!(f.verdict, Verdict::Pending) {
            resolved += 1;
        }
        match &f.verdict {
            Verdict::Kept | Verdict::Escalated => {
                final_count += 1;
            }
            Verdict::Merged { .. } => {
                final_count += 1;
                exited_at.insert(f.id.clone(), FunnelStage::Resolved);
            }
            Verdict::Dropped => {
                exited_at.insert(f.id.clone(), FunnelStage::CrossChecked);
            }
            Verdict::Pending => {}
        }
    }

    FunnelStages {
        counts: FunnelCounts {
            proposed,
            cross_checked,
            resolved,
            final_count,
        },
        exited_at,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::arena::model::{Ballot, RoundLog, Vote};
    use crate::review::RiskLevel;

    fn finding_with_votes(id: &str, ballots: Vec<Ballot>) -> ArenaFinding {
        ArenaFinding {
            id: id.into(),
            file: "f.rs".into(),
            line: None,
            hunk_index: None,
            title: "t".into(),
            body: "b".into(),
            severity_by_round: BTreeMap::from([(1, RiskLevel::High)]),
            raised_by: vec!["a".into()],
            verdict: Verdict::Kept,
            confidence: 0.8,
            rationale: String::new(),
            rounds: vec![RoundLog { n: 2, log: ballots }],
            merge_candidates: vec![],
            merged_children: vec![],
            evidence: vec![],
            override_: None,
            accepted_at: None,
            pre_existing: false,
        }
    }

    #[test]
    fn funnel_resolved_counts_verdict_not_round3_logs() {
        let f = finding_with_votes("x", vec![]);
        let funnel = build_funnel(&[f]);
        assert_eq!(funnel.counts.proposed, 1);
        assert_eq!(funnel.counts.resolved, 1);
        assert_eq!(funnel.counts.cross_checked, 0);
    }

    #[test]
    fn matrix_uses_latest_vote_per_reviewer() {
        let f = finding_with_votes(
            "x",
            vec![
                Ballot {
                    reviewer: "a".into(),
                    vote: Vote::Keep,
                    note: String::new(),
                    merge_target: None,
                },
                Ballot {
                    reviewer: "b".into(),
                    vote: Vote::Drop,
                    note: String::new(),
                    merge_target: None,
                },
            ],
        );
        let rows = build_matrix(&[f]);
        assert_eq!(rows[0].latest_vote.get("a"), Some(&Vote::Keep));
        assert_eq!(rows[0].latest_vote.get("b"), Some(&Vote::Drop));
    }
}
