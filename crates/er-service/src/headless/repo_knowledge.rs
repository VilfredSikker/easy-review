use std::collections::BTreeSet;

use anyhow::{bail, Result};
use er_core::knowledge::{
    KnowledgeDoc, KnowledgeSource, PendingKnowledge, ProposalFrom, ProposalTrigger,
};
use er_core::proposals::{validate, ProposalContext};
use er_protocol::Freshness;
use er_store::ArtifactStore;
use serde::Serialize;
use serde_json::Value;

use crate::activity::Journaled;
use crate::knowledge::KnowledgeRepo;

pub const PROPOSE_TOOL: &str = "knowledge_propose";

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct KnowledgeRead {
    pub stale_threshold_pct: u8,
    pub docs: Vec<DocRead>,
    pub pending: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DocRead {
    pub id: String,
    pub title: String,
    pub body: String,
    pub routes: Vec<String>,
    pub part: Option<String>,
    pub stamp: Option<String>,
    pub checked_at: String,
    pub source: KnowledgeSource,
    pub edited: bool,
    pub follows_part: bool,
    pub freshness: Freshness,
}

impl From<KnowledgeDoc> for DocRead {
    fn from(doc: KnowledgeDoc) -> Self {
        Self {
            id: doc.id,
            title: doc.title,
            body: doc.body,
            routes: doc.routes,
            part: doc.part,
            stamp: doc.commit,
            checked_at: doc.checked_at,
            source: doc.source,
            edited: doc.edited,
            follows_part: doc.follows_part,
            freshness: Freshness::Unknown,
        }
    }
}

pub fn knowledge_docs(store: &ArtifactStore, owner: &str, repo: &str) -> Result<KnowledgeRead> {
    let artifact = KnowledgeRepo::new(store, owner, repo).read()?;
    Ok(KnowledgeRead {
        stale_threshold_pct: artifact.settings.stale_threshold_pct,
        pending: artifact.pending.len(),
        docs: artifact.docs.into_iter().map(DocRead::from).collect(),
    })
}

fn mcp_from() -> ProposalFrom {
    ProposalFrom {
        trigger: ProposalTrigger::Mcp,
        run: None,
        pr: None,
        finding_keys: Vec::new(),
        from_contributor: true,
        extra: serde_json::Map::new(),
    }
}

pub fn propose_knowledge(
    store: &ArtifactStore,
    owner: &str,
    repo: &str,
    items: Vec<Value>,
) -> Result<Journaled<Vec<PendingKnowledge>>> {
    if items.is_empty() {
        bail!("propose at least one knowledge change");
    }
    let knowledge = KnowledgeRepo::new(store, owner, repo);
    let doc_ids: BTreeSet<String> = knowledge
        .read()?
        .docs
        .into_iter()
        .map(|doc| doc.id)
        .collect();
    let run_evidence = BTreeSet::new();
    let raw = serde_json::json!({ "knowledge": items }).to_string();
    let proposals = validate(
        &raw,
        &ProposalContext {
            doc_ids: &doc_ids,
            run_evidence: &run_evidence,
        },
    )?;
    if !proposals.dropped.is_empty() {
        bail!("nothing was proposed: {}", proposals.dropped.join("; "));
    }
    Ok(knowledge.queue_proposals(
        crate::activity::mcp(PROPOSE_TOOL),
        mcp_from(),
        proposals.knowledge,
    )?)
}

#[cfg(test)]
mod tests;
