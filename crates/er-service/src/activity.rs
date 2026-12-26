use std::collections::{BTreeMap, BTreeSet};

use er_core::activity::{
    ActivityArea, ActivityChange, ActivityEntry, ActivityResult, ActivityStep, ActivityTrigger,
    UndoSnapshot, MAX_SUBJECTS,
};
use er_core::memory::MemoryEntry;
use er_store::kinds::activity::JournalError;
use er_store::kinds::repo_txn::{with_repo_lock, RepoTxn};
use er_store::{ArtifactStore, StoreError};

pub mod resource;

pub const RISK_RULES_SUBJECT: &str = "risk_rules";
pub const PROFILE_SUBJECT: &str = "repo_profile";
pub const MEMORY_SUBJECT: &str = "memory";
pub const DISMISSAL_SUBJECT: &str = "setup_dismissal";
pub const KNOWLEDGE_SUBJECT: &str = "knowledge";

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Journaled<T> {
    pub value: T,
    pub missed: Option<String>,
}

pub fn user(action: &str) -> ActivityTrigger {
    ActivityTrigger::User {
        action: action.to_string(),
    }
}

pub fn mcp(tool: &str) -> ActivityTrigger {
    ActivityTrigger::Mcp {
        tool: tool.to_string(),
    }
}

pub fn setup_run(run: &str) -> ActivityTrigger {
    ActivityTrigger::SetupRun {
        run: run.to_string(),
    }
}

fn subjects(ids: impl IntoIterator<Item = String>) -> Vec<String> {
    let ids: BTreeSet<String> = ids.into_iter().collect();
    ids.into_iter().take(MAX_SUBJECTS).collect()
}

pub fn memory_change(before: &[MemoryEntry], after: &[MemoryEntry]) -> Option<ActivityChange> {
    let held: BTreeMap<&str, &MemoryEntry> = before.iter().map(|e| (e.id.as_str(), e)).collect();
    let now: BTreeMap<&str, &MemoryEntry> = after.iter().map(|e| (e.id.as_str(), e)).collect();
    let mut kinds: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for (id, entry) in &now {
        let kind = match held.get(id) {
            None => "memory_added",
            Some(old) if old == entry => continue,
            Some(old) if old.text == entry.text && !old.enabled && entry.enabled => {
                "memory_enabled"
            }
            Some(old) if old.text == entry.text && old.enabled && !entry.enabled => {
                "memory_disabled"
            }
            Some(_) => "memory_edited",
        };
        kinds.entry(kind).or_default().push((*id).to_string());
    }
    for id in held.keys().filter(|id| !now.contains_key(*id)) {
        kinds
            .entry("memory_deleted")
            .or_default()
            .push((*id).to_string());
    }
    let kind = match kinds.keys().collect::<Vec<_>>().as_slice() {
        [] => return None,
        [one] => (*one).to_string(),
        _ => "memory_changed".to_string(),
    };
    Some(ActivityChange::new(
        kind,
        subjects(kinds.into_values().flatten()),
    ))
}

fn shown_reason(error: &JournalError) -> String {
    match error {
        JournalError::Store(StoreError::Locked { .. } | StoreError::LeaseHeld { .. }) => {
            "the journal was busy".to_string()
        }
        JournalError::Store(StoreError::AlreadyLocked { .. }) => {
            "another write still held its lock".to_string()
        }
        JournalError::Store(_) => "the journal could not be written".to_string(),
        other => other.to_string(),
    }
}

fn missed(error: &JournalError) -> String {
    log::warn!("The change was made, but the journal did not record it: {error}");
    format!(
        "The change was made, but the journal did not record it: {}",
        shown_reason(error)
    )
}

pub fn journal_in(txn: &RepoTxn<'_>, entry: ActivityEntry) -> Option<String> {
    txn.journal(entry).err().map(|error| missed(&error))
}

pub fn update_memory_journaled(
    store: &ArtifactStore,
    owner: &str,
    repo: &str,
    trigger: ActivityTrigger,
    result: ActivityResult,
    change: impl FnOnce(&mut Vec<MemoryEntry>) -> anyhow::Result<()>,
) -> anyhow::Result<Journaled<bool>> {
    with_repo_lock(store, owner, repo, |txn| {
        let mut diff = None;
        let wrote = txn.try_update_memory(|entries| {
            let before = entries.clone();
            change(entries)?;
            diff = memory_change(&before, entries);
            Ok(())
        })?;
        let missed = match diff.filter(|_| wrote) {
            Some(change) => journal_in(
                txn,
                ActivityEntry::new(ActivityArea::Memory, change, trigger, result),
            ),
            None => None,
        };
        Ok(Journaled {
            value: wrote,
            missed,
        })
    })
}

pub fn risk_rules_snapshot(store: &ArtifactStore, rules_key: &str) -> Option<serde_json::Value> {
    er_store::kinds::risk_rules::load_risk_rules_artifact(rules_key, store)
        .and_then(|rules| serde_json::to_value(rules).ok())
}

pub fn journal_risk_rules(
    store: &ArtifactStore,
    owner: &str,
    repo: &str,
    trigger: ActivityTrigger,
    steps: Vec<ActivityStep>,
) -> Option<String> {
    journal_risk_rules_undoable(store, owner, repo, trigger, steps, None)
}

pub fn journal_risk_rules_undoable(
    store: &ArtifactStore,
    owner: &str,
    repo: &str,
    trigger: ActivityTrigger,
    steps: Vec<ActivityStep>,
    undo: Option<UndoSnapshot>,
) -> Option<String> {
    let entry = ActivityEntry {
        steps,
        undo,
        ..ActivityEntry::new(
            ActivityArea::Setup,
            ActivityChange::new("risk_rules_written", vec![RISK_RULES_SUBJECT.to_string()]),
            trigger,
            ActivityResult::Applied,
        )
    };
    with_repo_lock(store, owner, repo, |txn| txn.journal(entry))
        .err()
        .map(|error| missed(&error))
}

pub fn start_new_journal(remote: &str) -> Result<(), String> {
    let slug = er_github::RepoSlug::parse(remote.trim())
        .ok_or_else(|| format!("The journal needs a GitHub repository, not {remote:?}"))?;
    er_store::kinds::activity::start_new_journal(
        &slug.owner,
        &slug.repo,
        &er_store::layout::store(),
    )
    .map_err(|error| {
        log::warn!("Starting a new journal failed: {error}");
        shown_reason(&error)
    })
}

#[cfg(test)]
pub(crate) mod tests;
