use std::collections::BTreeSet;

use er_core::proposals::{validate, KnowledgeProposal, ProposalContext, Proposals, MAX_EVIDENCE};

use super::{ProposalHandling, ReviewFlowContext, ReviewFlowHost};
use crate::agent_jobs::proposals_commit::{commit_checked, known_doc_ids, repo_of, ProposalRun};
use crate::agent_jobs::stage_job::StagedProposals;

pub(super) const FLOW: &str = "review_flow";
const LABEL: &str = "Review flow";

#[derive(Debug, Clone)]
pub(super) struct FinderProposals {
    pub(super) lens: String,
    pub(super) staged: StagedProposals,
}

pub(super) fn settle(
    host: &mut dyn ReviewFlowHost,
    context: &ReviewFlowContext,
    finders: &[FinderProposals],
) -> Option<Proposals> {
    let ports = host.ports().clone();
    let store = er_store::layout::store();
    let evidence: BTreeSet<String> = finders
        .iter()
        .flat_map(|finder| finder.staged.evidence.iter().cloned())
        .collect();
    let run = ProposalRun {
        store: &store,
        git: &*ports.git,
        github: &*ports.github,
        repo_root: &context.target.repo_root,
        work_dir: &context.repo_root,
        remote_repo: context.target.remote_repo.as_deref(),
        pr: context.target.pr_number,
        flow: FLOW,
        label: LABEL,
        diff: Some(&context.raw_diff),
        evidence: &evidence,
        suggest_flagged: context.config.repo_setup.suggest_on_flagged_docs,
    };
    match context.proposal_handling {
        ProposalHandling::ListOnly => Some(listed(&run, finders)),
        ProposalHandling::Commit => {
            let committed = commit_checked(&run, |doc_ids| merge(finders, doc_ids));
            for notice in committed.notices {
                host.notify_long(&notice);
            }
            None
        }
    }
}

fn listed(run: &ProposalRun<'_>, finders: &[FinderProposals]) -> Proposals {
    let doc_ids = repo_of(run)
        .and_then(|(owner, repo)| known_doc_ids(run.store, &owner, &repo).ok())
        .unwrap_or_default();
    merge(finders, &doc_ids).unwrap_or_else(|reason| Proposals {
        dropped: vec![reason],
        ..Proposals::default()
    })
}

pub(super) fn merge(
    finders: &[FinderProposals],
    doc_ids: &BTreeSet<String>,
) -> Result<Proposals, String> {
    let mut merged = Proposals::default();
    let mut refused = Vec::new();
    let mut checked_any = false;
    for finder in finders {
        let checked = finder.staged.raw.clone().and_then(|raw| {
            validate(
                &raw,
                &ProposalContext {
                    doc_ids,
                    run_evidence: &finder.staged.evidence,
                },
            )
            .map_err(|error| error.to_string())
        });
        match checked {
            Ok(proposals) => {
                checked_any = true;
                fold_in(&mut merged, proposals, &finder.lens);
            }
            Err(reason) => refused.push(format!("{}: {reason}", finder.lens)),
        }
    }
    if !checked_any && !refused.is_empty() {
        return Err(refused.join("; "));
    }
    refused.append(&mut merged.dropped);
    merged.dropped = refused;
    Ok(merged)
}

fn fold_in(merged: &mut Proposals, proposals: Proposals, lens: &str) {
    for memory in proposals.memory {
        match merged
            .memory
            .iter_mut()
            .find(|held| folded(&held.text) == folded(&memory.text))
        {
            Some(held) => join_evidence(&mut held.evidence, memory.evidence),
            None => merged.memory.push(memory),
        }
    }
    for knowledge in proposals.knowledge {
        match merged
            .knowledge
            .iter_mut()
            .find(|held| same_ask(held, &knowledge))
        {
            Some(KnowledgeProposal::Change(held)) => {
                if let KnowledgeProposal::Change(change) = knowledge {
                    join_evidence(&mut held.evidence, change.evidence);
                }
            }
            Some(KnowledgeProposal::Verify { .. }) => {}
            None => merged.knowledge.push(knowledge),
        }
    }
    merged.dropped.extend(
        proposals
            .dropped
            .into_iter()
            .map(|note| format!("{lens}: {note}")),
    );
}

fn same_ask(held: &KnowledgeProposal, other: &KnowledgeProposal) -> bool {
    match (held, other) {
        (KnowledgeProposal::Verify { doc_id: a }, KnowledgeProposal::Verify { doc_id: b }) => {
            a == b
        }
        (KnowledgeProposal::Change(a), KnowledgeProposal::Change(b)) => {
            a.doc_id == b.doc_id && a.section == b.section && folded(&a.body) == folded(&b.body)
        }
        _ => false,
    }
}

fn folded(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn join_evidence(held: &mut Vec<String>, more: Vec<String>) {
    for key in more {
        if held.len() >= MAX_EVIDENCE {
            return;
        }
        if !held.contains(&key) {
            held.push(key);
        }
    }
}

#[cfg(test)]
mod tests;
