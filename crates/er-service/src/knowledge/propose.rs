use std::hash::BuildHasher;
use std::sync::atomic::{AtomicU64, Ordering};

use er_core::activity::{
    ActivityArea, ActivityChange, ActivityEntry, ActivityResult, ActivityTrigger,
};
use er_core::agent_text;
use er_core::clock;
use er_core::knowledge::{
    clean_pending, KnowledgeArtifact, PendingKind, PendingKnowledge, ProposalFrom, MAX_PENDING,
    MAX_REASON_CHARS,
};
use er_core::proposals::KnowledgeProposal;
use er_store::kinds::knowledge::KnowledgeStoreError;
use er_store::kinds::repo_txn::{with_repo_lock, RepoTxn};

use super::{KnowledgeEditError, KnowledgeRepo, Result};
use crate::activity::{journal_in, Journaled};

pub const VERIFY_REASON: &str = "The doc still matches the code";

static PENDING_SEQ: AtomicU64 = AtomicU64::new(0);

fn fresh_pending_id(held: &KnowledgeArtifact) -> String {
    loop {
        let seq = PENDING_SEQ.fetch_add(1, Ordering::Relaxed);
        let millis = clock::now_epoch_ms();
        let random = std::collections::hash_map::RandomState::new().hash_one((millis, seq));
        let id = format!("pending-{millis}-{seq}-{:08x}", random & 0xffff_ffff);
        if held.pending.iter().all(|item| item.id != id) {
            return id;
        }
    }
}

fn reason_with_section(section: Option<&str>, reason: &str) -> String {
    let joined = match section {
        Some(section) => format!("{section}: {reason}"),
        None => reason.to_string(),
    };
    joined.chars().take(MAX_REASON_CHARS).collect()
}

fn pending_of(
    held: &KnowledgeArtifact,
    proposal: KnowledgeProposal,
    from: &ProposalFrom,
    now: &str,
) -> Result<PendingKnowledge> {
    let kind = proposal.pending_kind();
    let (doc_id, body, reason, evidence) = match proposal {
        KnowledgeProposal::Verify { doc_id } => {
            (Some(doc_id), None, VERIFY_REASON.to_string(), Vec::new())
        }
        KnowledgeProposal::Change(change) => (
            change.doc_id,
            Some(change.body),
            reason_with_section(change.section.as_deref(), &change.reason),
            change.evidence,
        ),
    };
    if let Some(doc_id) = &doc_id {
        if held.doc(doc_id).is_none() {
            return Err(KnowledgeEditError::NoDoc(doc_id.clone()));
        }
    }
    let mut from = from.clone();
    for key in evidence {
        if !from.finding_keys.contains(&key) {
            from.finding_keys.push(key);
        }
    }
    clean_pending(PendingKnowledge {
        id: fresh_pending_id(held),
        doc_id,
        kind,
        body,
        reason,
        from,
        created_at: now.to_string(),
        extra: serde_json::Map::new(),
    })
    .map_err(|error| KnowledgeEditError::Store(KnowledgeStoreError::Invalid(error)))
}

fn same_ask(held: &PendingKnowledge, item: &PendingKnowledge) -> bool {
    held.kind == item.kind
        && held.doc_id == item.doc_id
        && held.body.as_deref().map(str::trim) == item.body.as_deref().map(str::trim)
}

fn kind_name(kind: &PendingKind) -> &'static str {
    match kind {
        PendingKind::Verify => "verification",
        PendingKind::Content => "content change",
        PendingKind::NewDoc => "new doc",
        PendingKind::Unknown(_) => "change",
    }
}

pub fn queue_proposal_in(
    artifact: &mut KnowledgeArtifact,
    proposal: KnowledgeProposal,
    from: &ProposalFrom,
    now: &str,
) -> Result<PendingKnowledge> {
    let item = pending_of(artifact, proposal, from, now)?;
    if artifact.pending.iter().any(|held| same_ask(held, &item)) {
        return Err(KnowledgeEditError::Refused(format!(
            "The same {} is already waiting for review{}",
            kind_name(&item.kind),
            item.doc_id
                .as_deref()
                .map(|id| format!(" on doc {}", agent_text::shown(id)))
                .unwrap_or_default()
        )));
    }
    artifact.pending.push(item.clone());
    Ok(item)
}

pub fn proposed_entry(trigger: ActivityTrigger, item: &PendingKnowledge) -> ActivityEntry {
    let subjects = std::iter::once(item.id.clone())
        .chain(item.doc_id.clone())
        .collect();
    ActivityEntry::new(
        ActivityArea::Knowledge,
        ActivityChange::new("knowledge_proposed", subjects),
        trigger,
        ActivityResult::Waiting,
    )
}

impl KnowledgeRepo<'_> {
    pub fn queue_proposals(
        &self,
        trigger: ActivityTrigger,
        from: ProposalFrom,
        proposals: Vec<KnowledgeProposal>,
    ) -> Result<Journaled<Vec<PendingKnowledge>>> {
        if proposals.is_empty() {
            return Err(KnowledgeEditError::Refused(
                "Propose at least one knowledge change".to_string(),
            ));
        }
        with_repo_lock(
            self.store,
            &self.owner,
            &self.repo,
            |txn: &mut RepoTxn<'_>| {
                let mut artifact = txn
                    .read_knowledge()?
                    .unwrap_or_else(|| KnowledgeArtifact::empty(txn.repo()));
                let now = clock::now_rfc3339();
                let mut queued: Vec<PendingKnowledge> = Vec::with_capacity(proposals.len());
                for proposal in proposals {
                    queued.push(queue_proposal_in(&mut artifact, proposal, &from, &now)?);
                }
                if artifact.pending.len() > MAX_PENDING {
                    return Err(KnowledgeEditError::Refused(format!(
                        "Knowledge already holds {} pending changes and the limit is \
                         {MAX_PENDING}; ask the user to review the pending changes in er \
                         before proposing more",
                        artifact.pending.len() - queued.len()
                    )));
                }
                txn.write_knowledge(artifact)?;
                let mut missed = None;
                for item in &queued {
                    if let Some(reason) = journal_in(txn, proposed_entry(trigger.clone(), item)) {
                        missed.get_or_insert(reason);
                    }
                }
                Ok(Journaled {
                    value: queued,
                    missed,
                })
            },
        )
    }
}
