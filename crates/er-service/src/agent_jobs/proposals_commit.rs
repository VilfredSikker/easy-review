use std::collections::BTreeSet;

use er_core::activity::{
    ActivityArea, ActivityChange, ActivityEntry, ActivityResult, ActivityTrigger,
};
use er_core::clock;
use er_core::knowledge::{
    KnowledgeArtifact, PendingKind, ProposalFrom, ProposalTrigger, MAX_PENDING,
};
use er_core::memory::{
    fresh_agent_entry_id, MemoryEntry, MemoryOrigin, MemoryProposal as Provenance, MemorySource,
};
use er_core::proposals::{
    restamp, validate, verify_applies, KnowledgeProposal, MemoryProposal, ProposalContext,
    Proposals, RunTarget, VerifyContext, VerifyOutcome, PROPOSALS_FILE,
};
use er_git::Git;
use er_github::GitHub;
use er_store::kinds::repo_txn::{with_repo_lock, RepoTxn};
use er_store::ArtifactStore;

use crate::activity::journal_in;
use crate::headless::repo_memory::admit_memory_proposals;
use crate::knowledge::parts::{part_route, part_routes, PartRoutes};
use crate::knowledge::suggest::{refresh_suggestion, FLAGGED};
use crate::knowledge::{
    default_branch_head, proposed_entry, queue_proposal_in, KnowledgeEditError, KnowledgeRepo,
};

pub const INVALID_KIND: &str = "proposals_invalid";
pub const CHECKED_KIND: &str = "knowledge_doc_checked";
pub const MEMORY_KIND: &str = "memory_added";

const SHOWN_DROPS: usize = 3;

pub struct ProposalRun<'a> {
    pub store: &'a ArtifactStore,
    pub git: &'a dyn Git,
    pub github: &'a dyn GitHub,
    pub repo_root: &'a str,
    pub work_dir: &'a str,
    pub remote_repo: Option<&'a str>,
    pub pr: Option<u64>,
    pub flow: &'a str,
    pub label: &'a str,
    pub diff: Option<&'a str>,
    pub evidence: &'a BTreeSet<String>,
    pub suggest_flagged: bool,
}

pub struct RunFacts<'a> {
    pub run: String,
    pub pr: Option<u64>,
    pub flow: String,
    pub label: String,
    pub target: RunTarget,
    pub pr_paths: Option<Vec<String>>,
    pub merge_base: Option<String>,
    pub parts: Option<PartRoutes>,
    pub is_ancestor: &'a dyn Fn(&str, &str) -> anyhow::Result<bool>,
    pub suggest_flagged: bool,
}

impl RunFacts<'_> {
    fn trigger(&self) -> ActivityTrigger {
        ActivityTrigger::ReviewRun {
            run: self.run.clone(),
            pr: self.pr,
            flow: self.flow.clone(),
        }
    }

    const fn is_contributor(&self) -> bool {
        !matches!(
            self.target,
            RunTarget::Pr {
                authored_by_me: true
            }
        )
    }

    fn from(&self) -> ProposalFrom {
        ProposalFrom {
            trigger: ProposalTrigger::ReviewRun,
            run: Some(self.run.clone()),
            pr: self.pr,
            finding_keys: Vec::new(),
            from_contributor: self.is_contributor(),
            extra: serde_json::Map::new(),
        }
    }
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ProposalsCommitted {
    pub memory: Vec<String>,
    pub pending: Vec<String>,
    pub checked: Vec<String>,
    pub notices: Vec<String>,
}

pub fn commit_proposals(run: &ProposalRun<'_>, staging: &str) -> ProposalsCommitted {
    let Some(raw) = super::job_commit::staged_proposals(staging) else {
        return ProposalsCommitted::default();
    };
    commit_checked(run, |doc_ids| {
        raw.and_then(|raw| {
            validate(
                &raw,
                &ProposalContext {
                    doc_ids,
                    run_evidence: run.evidence,
                },
            )
            .map_err(|error| error.to_string())
        })
    })
}

pub fn repo_of(run: &ProposalRun<'_>) -> Option<(String, String)> {
    crate::memory_prompt::owner_repo(run.git, run.repo_root, run.remote_repo)
}

pub fn known_doc_ids(
    store: &ArtifactStore,
    owner: &str,
    repo: &str,
) -> Result<BTreeSet<String>, String> {
    KnowledgeRepo::new(store, owner, repo)
        .read()
        .map(|artifact| artifact.docs.into_iter().map(|doc| doc.id).collect())
        .map_err(|error| error.to_string())
}

pub fn commit_checked(
    run: &ProposalRun<'_>,
    check: impl FnOnce(&BTreeSet<String>) -> Result<Proposals, String>,
) -> ProposalsCommitted {
    let Some((owner, repo)) = repo_of(run) else {
        return told(format!(
            "{}: its proposals were not kept, because memory and knowledge are kept per GitHub \
             repository and this one has no GitHub remote",
            run.label
        ));
    };
    let doc_ids = match known_doc_ids(run.store, &owner, &repo) {
        Ok(doc_ids) => doc_ids,
        Err(error) => {
            return told(format!(
                "{}: its proposals were not kept: {error}",
                run.label
            ))
        }
    };
    let checked = check(&doc_ids);
    let is_ancestor = |a: &str, b: &str| {
        run.git
            .is_ancestor(run.work_dir, a, b)
            .map_err(anyhow::Error::from)
    };
    let facts = run_facts(run, &owner, &repo, checked.as_ref().ok(), &is_ancestor);
    record(run.store, &owner, &repo, checked, &facts)
}

fn told(notice: String) -> ProposalsCommitted {
    ProposalsCommitted {
        notices: vec![notice],
        ..ProposalsCommitted::default()
    }
}

fn has_items(proposals: &Proposals) -> bool {
    !proposals.memory.is_empty() || !proposals.knowledge.is_empty()
}

fn run_facts<'a>(
    run: &ProposalRun<'_>,
    owner: &str,
    repo: &str,
    proposals: Option<&Proposals>,
    is_ancestor: &'a dyn Fn(&str, &str) -> anyhow::Result<bool>,
) -> RunFacts<'a> {
    let mut facts = RunFacts {
        run: crate::knowledge_prompt::fresh_run_id(),
        pr: run.pr,
        flow: run.flow.to_string(),
        label: run.label.to_string(),
        target: RunTarget::LocalBranch,
        pr_paths: run.diff.map(crate::knowledge_prompt::diff_paths),
        merge_base: None,
        parts: None,
        is_ancestor,
        suggest_flagged: run.suggest_flagged,
    };
    let (Some(number), Some(proposals)) = (run.pr, proposals.filter(|p| has_items(p))) else {
        return facts;
    };
    let head = own_pr_head(run.github, owner, repo, number);
    facts.target = RunTarget::Pr {
        authored_by_me: head.is_some(),
    };
    let verifies = proposals
        .knowledge
        .iter()
        .any(|item| matches!(item, KnowledgeProposal::Verify { .. }));
    if let Some(head) = head.filter(|_| verifies) {
        facts.merge_base = reviewed_merge_base(run, &head);
        facts.parts = er_store::kinds::arch_map::load_arch_map(owner, repo, run.store)
            .and_then(|cache| cache.latest().and_then(|latest| part_routes(&latest.map)));
    }
    facts
}

fn own_pr_head(github: &dyn GitHub, owner: &str, repo: &str, number: u64) -> Option<String> {
    let login = github.current_login().ok().flatten()?;
    let summary = github.pr_summary(owner, repo, number).ok()?;
    (!login.trim().is_empty() && summary.author.eq_ignore_ascii_case(login.trim()))
        .then_some(summary.head_oid)
}

fn reviewed_merge_base(run: &ProposalRun<'_>, pr_head: &str) -> Option<String> {
    if run.work_dir.is_empty() {
        return None;
    }
    let head = run.git.rev_parse_commit(run.work_dir, "HEAD").ok()?;
    if head.trim() != pr_head.trim() {
        return None;
    }
    let default_head = default_branch_head(run.git, run.work_dir).ok()?;
    run.git
        .merge_base(run.work_dir, &default_head, head.trim())
        .ok()
        .map(|oid| oid.trim().to_string())
}

fn invalid_entry(trigger: ActivityTrigger) -> ActivityEntry {
    ActivityEntry::new(
        ActivityArea::Knowledge,
        ActivityChange::new(INVALID_KIND, vec![PROPOSALS_FILE.to_string()]),
        trigger,
        ActivityResult::Invalid,
    )
}

fn dropped_notice(label: &str, dropped: &[String]) -> Option<String> {
    if dropped.is_empty() {
        return None;
    }
    let shown: Vec<&str> = dropped
        .iter()
        .take(SHOWN_DROPS)
        .map(String::as_str)
        .collect();
    let more = dropped.len().saturating_sub(SHOWN_DROPS);
    let rest = if more > 0 {
        format!(" and {more} more")
    } else {
        String::new()
    };
    Some(format!(
        "{label}: er left out part of its proposals: {}{rest}",
        shown.join("; ")
    ))
}

pub fn record(
    store: &ArtifactStore,
    owner: &str,
    repo: &str,
    checked: Result<Proposals, String>,
    facts: &RunFacts<'_>,
) -> ProposalsCommitted {
    let mut out = ProposalsCommitted::default();
    let proposals = match checked {
        Ok(proposals) => proposals,
        Err(reason) => {
            out.notices.push(format!(
                "{}: its proposals were not kept: {reason}",
                facts.label
            ));
            let journaled = with_repo_lock(store, owner, repo, |txn| {
                Ok::<_, er_store::StoreError>(journal_in(txn, invalid_entry(facts.trigger())))
            });
            match journaled {
                Ok(missed) => out.notices.extend(missed),
                Err(error) => out.notices.push(format!(
                    "{}: the journal did not record the refused proposals: {error}",
                    facts.label
                )),
            }
            return out;
        }
    };
    out.notices
        .extend(dropped_notice(&facts.label, &proposals.dropped));
    if !has_items(&proposals) {
        return out;
    }
    let committed = with_repo_lock(store, owner, repo, |txn| {
        let mut entries = memory_in(txn, &proposals.memory, facts, &mut out);
        match knowledge_in(txn, proposals.knowledge, facts, &mut out) {
            Ok(more) => entries.extend(more),
            Err(error) => out.notices.push(format!(
                "{}: its knowledge proposals were not kept: {error}",
                facts.label
            )),
        }
        let mut missed = None;
        for entry in entries {
            if let Some(reason) = journal_in(txn, entry) {
                missed.get_or_insert(reason);
            }
        }
        Ok::<_, er_store::StoreError>(missed)
    });
    match committed {
        Ok(missed) => out.notices.extend(missed),
        Err(error) => out.notices.push(format!(
            "{}: its proposals were not kept: {error}",
            facts.label
        )),
    }
    out
}

fn memory_entry(proposal: &MemoryProposal, facts: &RunFacts<'_>, now: &str) -> MemoryEntry {
    MemoryEntry {
        id: fresh_agent_entry_id(),
        text: proposal.text.clone(),
        source: MemorySource::User,
        origin: MemoryOrigin::User,
        evidence: Vec::new(),
        enabled: false,
        created_at: now.to_string(),
        updated_at: now.to_string(),
        edited: false,
        scope: proposal.scope.clone(),
        kind: proposal.kind.clone(),
        proposal: Some(Provenance {
            run: facts.run.clone(),
            pr: facts.pr,
            flow: facts.flow.clone(),
            from_contributor: facts.is_contributor(),
            finding_keys: proposal.evidence.clone(),
            votes_up: None,
            votes_down: None,
            prs: Vec::new(),
            extra: serde_json::Map::new(),
        }),
        extra: serde_json::Map::new(),
    }
}

fn memory_in(
    txn: &RepoTxn<'_>,
    proposals: &[MemoryProposal],
    facts: &RunFacts<'_>,
    out: &mut ProposalsCommitted,
) -> Vec<ActivityEntry> {
    if proposals.is_empty() {
        return Vec::new();
    }
    let now = clock::now_rfc3339();
    let proposed: Vec<MemoryEntry> = proposals
        .iter()
        .map(|proposal| memory_entry(proposal, facts, &now))
        .collect();
    let mut admitted = Vec::new();
    let updated = txn.try_update_memory(|entries| {
        admitted = admit_memory_proposals(entries, proposed)?;
        Ok(())
    });
    if let Err(error) = updated {
        out.notices.push(format!(
            "{}: its memory proposals were not kept: {error:#}",
            facts.label
        ));
        return Vec::new();
    }
    admitted
        .into_iter()
        .map(|entry| {
            out.memory.push(entry.id.clone());
            ActivityEntry::new(
                ActivityArea::Memory,
                ActivityChange::new(MEMORY_KIND, vec![entry.id]),
                facts.trigger(),
                ActivityResult::Waiting,
            )
        })
        .collect()
}

fn verified_at(artifact: &KnowledgeArtifact, doc_id: &str, facts: &RunFacts<'_>) -> Option<String> {
    let doc = artifact.doc(doc_id)?;
    let pr_paths = facts.pr_paths.as_deref()?;
    let part = doc
        .part
        .as_deref()
        .zip(facts.parts.as_ref())
        .and_then(|(part, parts)| part_route(parts, part));
    match verify_applies(&VerifyContext {
        target: facts.target,
        doc,
        part_routes: part.as_deref(),
        pr_paths,
        merge_base: facts.merge_base.as_deref(),
        is_ancestor: facts.is_ancestor,
    }) {
        VerifyOutcome::Apply { restamp } => Some(restamp),
        VerifyOutcome::Wait(_) => None,
    }
}

fn knowledge_in(
    txn: &RepoTxn<'_>,
    proposals: Vec<KnowledgeProposal>,
    facts: &RunFacts<'_>,
    out: &mut ProposalsCommitted,
) -> Result<Vec<ActivityEntry>, KnowledgeEditError> {
    if proposals.is_empty() {
        return Ok(Vec::new());
    }
    let mut artifact = txn
        .read_knowledge()?
        .unwrap_or_else(|| KnowledgeArtifact::empty(txn.repo()));
    let now = clock::now_rfc3339();
    let from = facts.from();
    let mut entries = Vec::new();
    let mut checked = Vec::new();
    let mut pending = Vec::new();
    for proposal in proposals {
        if let KnowledgeProposal::Verify { doc_id } = &proposal {
            if let Some(commit) = verified_at(&artifact, doc_id, facts) {
                if let Some(doc) = artifact.docs.iter_mut().find(|doc| doc.id == *doc_id) {
                    restamp(doc, &commit, &now);
                    entries.push(ActivityEntry::new(
                        ActivityArea::Knowledge,
                        ActivityChange::new(CHECKED_KIND, vec![doc_id.clone()]),
                        facts.trigger(),
                        ActivityResult::Applied,
                    ));
                    checked.push(doc_id.clone());
                }
                continue;
            }
        }
        if artifact.pending.len() >= MAX_PENDING {
            out.notices.push(format!(
                "{}: knowledge already holds {MAX_PENDING} pending changes, so a proposal was \
                 left out; review the pending changes in er",
                facts.label
            ));
            continue;
        }
        match queue_proposal_in(&mut artifact, proposal, &from, &now) {
            Ok(item) => {
                entries.push(proposed_entry(facts.trigger(), &item));
                if let Some(doc_id) = item
                    .doc_id
                    .as_deref()
                    .filter(|_| facts.suggest_flagged && item.kind == PendingKind::Content)
                {
                    entries.push(refresh_suggestion(FLAGGED, doc_id, &item.id));
                }
                pending.push(item.id);
            }
            Err(error) => out.notices.push(format!(
                "{}: a knowledge proposal was left out: {error}",
                facts.label
            )),
        }
    }
    if entries.is_empty() {
        return Ok(entries);
    }
    txn.write_knowledge(artifact)?;
    out.checked.extend(checked);
    out.pending.extend(pending);
    Ok(entries)
}

#[cfg(test)]
mod tests;
