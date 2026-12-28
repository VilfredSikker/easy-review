use std::collections::BTreeSet;

use er_core::activity::{
    ActivityArea, ActivityEntry, ActivityJournal, ActivityResult, ActivityTrigger,
};

use super::within;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MemoryHelping {
    pub proposals_kept: u64,
    pub proposals_rejected: u64,
    pub reviews_recorded: u64,
    pub reviews_with_memory: u64,
    pub reviews_with_out_of_date_doc: u64,
}

const NOT_A_PROPOSAL: &str = "dismiss_finding";

pub fn memory_helping(journal: &ActivityJournal, since: Option<u64>) -> MemoryHelping {
    let mut helping = MemoryHelping::default();
    for entry in journal
        .entries
        .iter()
        .filter(|entry| within(&entry.at, since))
    {
        let Some(kept) = decided(entry) else {
            continue;
        };
        let count = proposals_in(entry);
        if kept {
            helping.proposals_kept += count;
        } else {
            helping.proposals_rejected += count;
        }
    }
    let mut runs: BTreeSet<&str> = BTreeSet::new();
    let mut with_memory: BTreeSet<&str> = BTreeSet::new();
    let mut out_of_date: BTreeSet<&str> = BTreeSet::new();
    for tally in journal
        .reads
        .iter()
        .filter_map(|row| row.tally())
        .filter(|tally| within(&tally.at, since))
    {
        let run = tally.run.as_str();
        runs.insert(run);
        if !tally.memory.is_empty() {
            with_memory.insert(run);
        }
        if tally.docs.iter().any(|doc| doc.out_of_date) {
            out_of_date.insert(run);
        }
    }
    helping.reviews_recorded = runs.len() as u64;
    helping.reviews_with_memory = with_memory.len() as u64;
    helping.reviews_with_out_of_date_doc = out_of_date.len() as u64;
    helping
}

fn decided(entry: &ActivityEntry) -> Option<bool> {
    if matches!(&entry.trigger, ActivityTrigger::User { action } if action == NOT_A_PROPOSAL) {
        return None;
    }
    match entry.result {
        ActivityResult::Kept | ActivityResult::KeptAfterEdit => Some(true),
        ActivityResult::Rejected => Some(false),
        _ => None,
    }
}

fn proposals_in(entry: &ActivityEntry) -> u64 {
    match entry.area {
        ActivityArea::Memory => entry.change.subjects.len().max(1) as u64,
        _ => 1,
    }
}

#[cfg(test)]
mod tests;
