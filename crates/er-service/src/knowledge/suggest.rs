use std::collections::BTreeSet;

use er_core::activity::{
    ActivityArea, ActivityChange, ActivityEntry, ActivityJournal, ActivityResult, ActivityTrigger,
    MAX_SUBJECTS,
};
use er_core::knowledge::freshness::{doc_routes, FreshnessState};
use er_git::Git;
use er_store::kinds::activity::JournalError;
use er_store::kinds::knowledge::load_knowledge;
use er_store::kinds::repo_txn::{with_repo_lock, RepoTxn};
use er_store::ArtifactStore;

use super::freshness::FreshnessCache;
use crate::activity::journal_in;

pub const REFRESH_OFFERED: &str = "knowledge_refresh_offered";
pub const SETUP_OFFERED: &str = "setup_offered";
pub const OUT_OF_DATE: &str = "doc_out_of_date";
pub const FLAGGED: &str = "review_flagged";
pub const INSTRUCTION_FILES: &str = "instruction_file_changed";

pub fn suggestion(
    area: ActivityArea,
    kind: &str,
    reason: &str,
    subjects: Vec<String>,
) -> ActivityEntry {
    ActivityEntry::new(
        area,
        ActivityChange::new(kind, subjects),
        ActivityTrigger::Watcher {
            reason: reason.to_string(),
        },
        ActivityResult::Waiting,
    )
}

pub fn refresh_suggestion(reason: &str, doc_id: &str, at: &str) -> ActivityEntry {
    suggestion(
        ActivityArea::Knowledge,
        REFRESH_OFFERED,
        reason,
        vec![doc_id.to_string(), at.to_string()],
    )
}

pub fn ids(paths: impl IntoIterator<Item = String>) -> Vec<String> {
    paths
        .into_iter()
        .filter(|path| er_core::agent_text::item_id(path).is_ok_and(|id| id == path))
        .collect::<BTreeSet<String>>()
        .into_iter()
        .take(MAX_SUBJECTS)
        .collect()
}

fn is_suggestion(entry: &ActivityEntry, kind: &str) -> bool {
    entry.change.kind == kind && matches!(entry.trigger, ActivityTrigger::Watcher { .. })
}

pub fn refresh_suggested(journal: Option<&ActivityJournal>, subjects: &[String]) -> bool {
    journal.is_some_and(|journal| {
        journal
            .entries
            .iter()
            .any(|entry| is_suggestion(entry, REFRESH_OFFERED) && entry.change.subjects == subjects)
    })
}

pub fn setup_suggested(journal: Option<&ActivityJournal>, subjects: &[String]) -> bool {
    journal
        .and_then(|journal| {
            journal.entries.iter().rev().find(|entry| {
                entry.area == ActivityArea::Setup
                    && (is_suggestion(entry, SETUP_OFFERED)
                        || matches!(entry.trigger, ActivityTrigger::SetupRun { .. }))
            })
        })
        .is_some_and(|entry| {
            is_suggestion(entry, SETUP_OFFERED) && entry.change.subjects == subjects
        })
}

pub fn journal_once(
    store: &ArtifactStore,
    owner: &str,
    repo: &str,
    entries: Vec<ActivityEntry>,
    held: impl Fn(Option<&ActivityJournal>, &ActivityEntry) -> bool,
) -> Vec<ActivityEntry> {
    if entries.is_empty() {
        return entries;
    }
    let journaled = with_repo_lock(store, owner, repo, |txn: &mut RepoTxn<'_>| {
        let journal = txn.read_journal()?;
        let mut kept = Vec::new();
        for entry in entries {
            if held(journal.as_ref(), &entry) {
                continue;
            }
            if let Some(reason) = journal_in(txn, entry.clone()) {
                log::warn!("A suggestion was not journaled: {reason}");
                continue;
            }
            kept.push(entry);
        }
        Ok::<_, JournalError>(kept)
    });
    journaled.unwrap_or_else(|error| {
        log::warn!("Suggestions were not journaled: {error}");
        Vec::new()
    })
}

pub struct HeadDocs<'a> {
    pub git: &'a dyn Git,
    pub store: &'a ArtifactStore,
    pub owner: &'a str,
    pub repo: &'a str,
    pub root: &'a str,
    pub head: &'a str,
}

pub fn suggest_out_of_date_docs(at: &HeadDocs<'_>, files: &BTreeSet<String>) -> Vec<String> {
    let Some(knowledge) = load_knowledge(at.owner, at.repo, at.store) else {
        return Vec::new();
    };
    let threshold = knowledge.settings.stale_threshold_pct;
    let mut cache = FreshnessCache::new();
    let entries: Vec<ActivityEntry> = knowledge
        .docs
        .iter()
        .filter(|doc| {
            let routes = doc_routes(doc);
            files.iter().any(|file| routes.matches(file))
        })
        .filter_map(|doc| {
            let commit = doc.commit.as_deref()?;
            let fresh = cache
                .doc_freshness(at.git, at.root, at.head, 0, doc, threshold)
                .ok()?;
            (fresh.state == FreshnessState::OutOfDate)
                .then(|| refresh_suggestion(OUT_OF_DATE, &doc.id, commit))
        })
        .collect();
    journal_once(at.store, at.owner, at.repo, entries, |journal, entry| {
        refresh_suggested(journal, &entry.change.subjects)
    })
    .into_iter()
    .filter_map(|entry| entry.change.subjects.into_iter().next())
    .collect()
}

#[cfg(test)]
mod tests;
