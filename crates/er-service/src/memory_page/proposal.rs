use std::collections::BTreeSet;

use er_core::activity::ActivityResult;
use er_core::clock::now_rfc3339;
use er_core::memory::{MemoryEntry, MemorySource};
use er_core::memory_edits;
use er_protocol as wire;

use super::status;

pub(crate) fn source_pr(entry: &MemoryEntry) -> Option<u64> {
    entry.proposal.as_ref()?.pr
}

fn from_contributor(entry: &MemoryEntry) -> bool {
    entry
        .proposal
        .as_ref()
        .is_some_and(|proposal| proposal.from_contributor)
}

fn is_proposal(entry: &MemoryEntry) -> bool {
    entry.source == MemorySource::Learned
        || entry.proposed_by_agent()
        || status(entry) == wire::MemoryStatus::Waiting
}

fn proposal_entry<'a>(
    entries: &'a mut [MemoryEntry],
    id: &str,
) -> Result<&'a mut MemoryEntry, String> {
    let entry = entries
        .iter_mut()
        .find(|entry| entry.id == id)
        .ok_or_else(|| format!("No memory entry has the id {id}"))?;
    if !is_proposal(entry) {
        return Err(format!(
            "The memory entry {id} was not proposed by a review, so it has nothing to keep or reject"
        ));
    }
    Ok(entry)
}

fn adopt(entry: &mut MemoryEntry, text: Option<String>) {
    let mut moved = !entry.enabled;
    entry.enabled = true;
    if let Some(text) = text {
        moved |= entry.text != text || !entry.edited;
        entry.text = text;
        entry.edited = true;
    }
    if moved {
        entry.updated_at = now_rfc3339();
    }
}

fn reject(entry: &mut MemoryEntry) {
    if entry.enabled || !entry.edited {
        entry.enabled = false;
        entry.edited = true;
        entry.updated_at = now_rfc3339();
    }
}

pub(crate) fn decide(
    entries: &mut [MemoryEntry],
    action: wire::MemoryProposalAction,
    own_prs: &BTreeSet<u64>,
) -> Result<(), String> {
    match action {
        wire::MemoryProposalAction::Keep { id } => adopt(proposal_entry(entries, &id)?, None),
        wire::MemoryProposalAction::KeepEdited { id, text } => {
            let text = memory_edits::entry_text(&text).map_err(|error| error.to_string())?;
            adopt(proposal_entry(entries, &id)?, Some(text));
        }
        wire::MemoryProposalAction::Reject { id } => reject(proposal_entry(entries, &id)?),
        wire::MemoryProposalAction::KeepAllOwn => entries
            .iter_mut()
            .filter(|entry| status(entry) == wire::MemoryStatus::Waiting)
            .filter(|entry| !from_contributor(entry))
            .filter(|entry| source_pr(entry).is_some_and(|pr| own_prs.contains(&pr)))
            .for_each(|entry| adopt(entry, None)),
    }
    Ok(())
}

fn journaled_as(action: &wire::MemoryProposalAction) -> (&'static str, ActivityResult) {
    match action {
        wire::MemoryProposalAction::Keep { .. } => ("keep_memory", ActivityResult::Kept),
        wire::MemoryProposalAction::KeepEdited { .. } => {
            ("keep_edited_memory", ActivityResult::KeptAfterEdit)
        }
        wire::MemoryProposalAction::Reject { .. } => ("reject_memory", ActivityResult::Rejected),
        wire::MemoryProposalAction::KeepAllOwn => ("keep_all_own_memory", ActivityResult::Kept),
    }
}

pub fn decide_memory_proposal(
    remote: &str,
    action: wire::MemoryProposalAction,
    own_prs: &BTreeSet<u64>,
) -> Result<Option<String>, String> {
    let (name, result) = journaled_as(&action);
    super::changed(remote, name, result, |entries| {
        decide(entries, action, own_prs)
    })
}
