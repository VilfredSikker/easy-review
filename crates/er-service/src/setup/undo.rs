use std::collections::BTreeSet;

use anyhow::Context;
use er_core::activity::{
    ActivityArea, ActivityChange, ActivityEntry, ActivityJournal, ActivityResult, ActivityStep,
    ActivityTrigger, StepResult, UndoSnapshot, MAX_SUBJECTS, MAX_UNDO_BYTES,
};
use er_core::config::{ErConfig, RiskRulesArtifact};
use er_core::knowledge::{KnowledgeDoc, KnowledgeError};
use er_core::memory::MemoryEntry;
use er_core::repo_profile::RepoProfile;
use er_store::kinds::repo_profile::{read_repo_profile, ProfileState};
use er_store::kinds::repo_txn::{with_repo_lock, RepoTxn};
use er_store::ArtifactStore;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::activity::{KNOWLEDGE_SUBJECT, MEMORY_SUBJECT, PROFILE_SUBJECT, RISK_RULES_SUBJECT};

pub const UNDONE_KIND: &str = "setup_undone";
pub const STEP_UNDO_MEMORY: &str = "undo_memory";
pub const STEP_UNDO_PROFILE: &str = "undo_repo_profile";
pub const STEP_UNDO_RISK_RULES: &str = "undo_risk_rules";
pub const STEP_UNDO_DOCS: &str = "undo_knowledge";

const ABSENT: &str = "absent";

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetupBefore {
    #[serde(default)]
    pub rules_key: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub memory: Vec<Restore>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<Restore>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub risk_rules: Option<Restore>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub docs: Vec<Restore>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Restore {
    pub id: String,
    pub before: Option<Value>,
    pub written: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UndoFailure {
    pub area: String,
    pub reason: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UndoOutcome {
    pub restored: Vec<String>,
    pub kept: Vec<String>,
    pub failed: Vec<UndoFailure>,
    pub missed: Option<String>,
}

impl UndoOutcome {
    pub fn failed_message(&self) -> Option<String> {
        if self.failed.is_empty() {
            return None;
        }
        let reasons: Vec<String> = self
            .failed
            .iter()
            .map(|failure| format!("{}: {}", failure.area, failure.reason))
            .collect();
        let areas: Vec<&str> = self
            .failed
            .iter()
            .map(|failure| failure.area.as_str())
            .collect();
        Some(format!(
            "Undo could not put back {}. Undo the run again to retry.\n{}",
            areas.join(", "),
            reasons.join("\n")
        ))
    }
}

pub fn completes_undo(entry: &ActivityEntry) -> bool {
    entry.result == ActivityResult::Undone
        && !entry
            .steps
            .iter()
            .any(|step| step.result == StepResult::Failed)
}

pub fn state_hash(value: Option<&Value>) -> String {
    value.map_or_else(
        || ABSENT.to_string(),
        |value| er_core::hash::compute_diff_hash(&value.to_string()),
    )
}

fn value_of<T: Serialize>(item: &T) -> Option<Value> {
    serde_json::to_value(item).ok()
}

pub fn diff<T: Serialize>(before: &[T], after: &[T], id: impl Fn(&T) -> &str) -> Vec<Restore> {
    let ids: BTreeSet<&str> = before.iter().chain(after).map(&id).collect();
    ids.into_iter()
        .filter_map(|wanted| {
            let find = |items: &[T]| {
                items
                    .iter()
                    .find(|item| id(item) == wanted)
                    .and_then(value_of)
            };
            let (was, now) = (find(before), find(after));
            (was != now).then(|| Restore {
                id: wanted.to_string(),
                written: state_hash(now.as_ref()),
                before: was,
            })
        })
        .collect()
}

pub fn whole(id: &str, before: Option<Value>, after: Option<&Value>) -> Option<Restore> {
    (before.as_ref() != after).then(|| Restore {
        id: id.to_string(),
        before,
        written: state_hash(after),
    })
}

pub fn risk_state(store: &ArtifactStore, rules_key: &str, config: &ErConfig) -> Value {
    serde_json::json!({
        "artifact": crate::activity::risk_rules_snapshot(store, rules_key),
        "config": config.risk.items.get(rules_key),
    })
}

pub fn risk_restore(
    rules_key: &str,
    before: Option<Value>,
    store: &ArtifactStore,
    config: &ErConfig,
) -> Option<Restore> {
    let after = crate::activity::risk_rules_snapshot(store, rules_key);
    (before != after).then(|| Restore {
        id: RISK_RULES_SUBJECT.to_string(),
        before,
        written: state_hash(Some(&risk_state(store, rules_key, config))),
    })
}

pub fn profile_value(store: &ArtifactStore, owner: &str, repo: &str) -> Option<Value> {
    match read_repo_profile(owner, repo, store) {
        Ok(ProfileState::Found(profile)) => value_of(&profile),
        _ => None,
    }
}

pub fn memory_entries(txn: &RepoTxn<'_>) -> anyhow::Result<Vec<MemoryEntry>> {
    Ok(txn
        .read_memory()?
        .map(|memory| memory.entries)
        .unwrap_or_default())
}

pub fn knowledge_docs(txn: &RepoTxn<'_>) -> Option<Vec<KnowledgeDoc>> {
    txn.read_knowledge()
        .ok()
        .map(|held| held.map(|held| held.docs).unwrap_or_default())
}

impl SetupBefore {
    pub fn is_empty(&self) -> bool {
        self.memory.is_empty()
            && self.profile.is_none()
            && self.risk_rules.is_none()
            && self.docs.is_empty()
    }

    fn all(&self) -> impl Iterator<Item = &Restore> {
        self.memory
            .iter()
            .chain(&self.profile)
            .chain(&self.risk_rules)
            .chain(&self.docs)
    }

    pub fn written_hash(&self) -> String {
        let joined: Vec<String> = self
            .all()
            .map(|restore| format!("{}={}", restore.id, restore.written))
            .collect();
        er_core::hash::compute_diff_hash(&joined.join("\n"))
    }

    pub fn snapshot(&self) -> Option<UndoSnapshot> {
        if self.is_empty() {
            return None;
        }
        match serde_json::to_value(self).ok()? {
            Value::Object(before) => Some(UndoSnapshot {
                before,
                ..UndoSnapshot::default()
            }),
            _ => None,
        }
    }

    pub fn from_snapshot(snapshot: &UndoSnapshot) -> anyhow::Result<Self> {
        serde_json::from_value(Value::Object(snapshot.before.clone()))
            .context("the run's undo snapshot cannot be read")
    }

    pub fn past_cap(&self) -> bool {
        self.snapshot()
            .and_then(|snapshot| serde_json::to_vec(&snapshot).ok())
            .is_some_and(|bytes| bytes.len() > MAX_UNDO_BYTES)
    }
}

fn runs_entry<'a>(journal: &'a ActivityJournal, run_id: &str) -> anyhow::Result<&'a ActivityEntry> {
    let of_run = |entry: &&ActivityEntry| {
        entry.area == ActivityArea::Setup
            && matches!(&entry.trigger, ActivityTrigger::SetupRun { run } if run == run_id)
    };
    let held: Vec<&ActivityEntry> = journal.entries.iter().filter(of_run).collect();
    if held.is_empty() {
        anyhow::bail!("The journal holds no setup run {run_id}");
    }
    if held.iter().any(|entry| completes_undo(entry)) {
        anyhow::bail!("That setup run was already undone");
    }
    if let Some(entry) = held.iter().rev().find(|entry| entry.undo.is_some()) {
        return Ok(entry);
    }
    if held.iter().any(|entry| entry.undo_dropped) {
        anyhow::bail!(
            "That setup run can't be undone: what it replaced was past the snapshot's size cap"
        );
    }
    anyhow::bail!("That setup run wrote nothing that can be undone")
}

fn held_journal(store: &ArtifactStore, owner: &str, repo: &str) -> anyhow::Result<ActivityJournal> {
    Ok(er_store::kinds::activity::read_journal(owner, repo, store)
        .map_err(|error| anyhow::anyhow!("The journal can't be read: {error}"))?
        .unwrap_or_else(|| ActivityJournal::empty(er_core::slug::repo_name(owner, repo))))
}

fn read_before(
    store: &ArtifactStore,
    owner: &str,
    repo: &str,
    run_id: &str,
) -> anyhow::Result<SetupBefore> {
    let journal = held_journal(store, owner, repo)?;
    let snapshot = runs_entry(&journal, run_id)?
        .undo
        .as_ref()
        .context("That setup run wrote nothing that can be undone")?;
    SetupBefore::from_snapshot(snapshot)
}

#[derive(Default)]
struct Rows {
    steps: Vec<ActivityStep>,
    outcome: UndoOutcome,
}

impl Rows {
    fn area(&mut self, step: &str, subject: &str, restored: Vec<String>, kept: Vec<String>) {
        if !restored.is_empty() {
            self.outcome.restored.push(subject.to_string());
            self.row(step, StepResult::Done, restored);
        }
        if !kept.is_empty() {
            self.outcome.kept.push(subject.to_string());
            self.row(step, StepResult::Skipped, kept);
        }
    }

    fn failed(&mut self, step: &str, subject: &str, error: &anyhow::Error) {
        log::warn!("Undoing setup's {subject} failed: {error:#}");
        self.outcome.failed.push(UndoFailure {
            area: subject.to_string(),
            reason: format!("{error:#}"),
        });
        self.row(step, StepResult::Failed, Vec::new());
    }

    fn row(&mut self, step: &str, result: StepResult, wrote: Vec<String>) {
        let wrote = wrote
            .into_iter()
            .filter(|id| er_core::agent_text::item_id(id).is_ok())
            .take(MAX_SUBJECTS)
            .collect();
        self.steps.push(ActivityStep {
            wrote,
            ..ActivityStep::new(step, None, result)
        });
    }
}

fn split(
    restores: &[Restore],
    current: impl Fn(&str) -> Option<Value>,
) -> (Vec<&Restore>, Vec<String>) {
    let (back, kept): (Vec<&Restore>, Vec<&Restore>) = restores.iter().partition(|restore| {
        let now = current(&restore.id);
        state_hash(now.as_ref()) == restore.written || now == restore.before
    });
    (
        back,
        kept.into_iter().map(|restore| restore.id.clone()).collect(),
    )
}

fn put_back<T: for<'de> Deserialize<'de>>(
    items: &mut Vec<T>,
    restore: &Restore,
    id: impl Fn(&T) -> &str,
) -> anyhow::Result<()> {
    let before = restore
        .before
        .clone()
        .map(serde_json::from_value::<T>)
        .transpose()
        .with_context(|| format!("{} cannot be read back", restore.id))?;
    let at = items.iter().position(|item| id(item) == restore.id);
    match (at, before) {
        (Some(at), Some(before)) => items[at] = before,
        (Some(at), None) => {
            items.remove(at);
        }
        (None, Some(before)) => items.push(before),
        (None, None) => {}
    }
    Ok(())
}

fn undo_memory(txn: &RepoTxn<'_>, restores: &[Restore], rows: &mut Rows) {
    if restores.is_empty() {
        return;
    }
    let mut chosen = (Vec::new(), Vec::new());
    let done = txn.try_update_memory(|entries| {
        let (back, kept) = split(restores, |id| {
            entries
                .iter()
                .find(|entry| entry.id == id)
                .and_then(value_of)
        });
        for restore in &back {
            put_back(entries, restore, |entry: &MemoryEntry| &entry.id)?;
        }
        chosen = (
            back.iter().map(|restore| restore.id.clone()).collect(),
            kept,
        );
        Ok(())
    });
    match done {
        Ok(_) => rows.area(STEP_UNDO_MEMORY, MEMORY_SUBJECT, chosen.0, chosen.1),
        Err(error) => rows.failed(STEP_UNDO_MEMORY, MEMORY_SUBJECT, &error),
    }
}

fn undo_profile(
    txn: &RepoTxn<'_>,
    store: &ArtifactStore,
    owner: &str,
    repo: &str,
    restore: Option<&Restore>,
    rows: &mut Rows,
) {
    let Some(restore) = restore else {
        return;
    };
    let current = profile_value(store, owner, repo);
    if state_hash(current.as_ref()) != restore.written && current != restore.before {
        rows.area(
            STEP_UNDO_PROFILE,
            PROFILE_SUBJECT,
            Vec::new(),
            vec![PROFILE_SUBJECT.into()],
        );
        return;
    }
    let done = restore
        .before
        .clone()
        .map(serde_json::from_value::<RepoProfile>)
        .transpose()
        .context("the earlier profile cannot be read back")
        .and_then(|before| txn.restore_repo_profile(before));
    match done {
        Ok(()) => rows.area(
            STEP_UNDO_PROFILE,
            PROFILE_SUBJECT,
            vec![PROFILE_SUBJECT.into()],
            Vec::new(),
        ),
        Err(error) => rows.failed(STEP_UNDO_PROFILE, PROFILE_SUBJECT, &error),
    }
}

fn undo_docs(txn: &RepoTxn<'_>, restores: &[Restore], rows: &mut Rows) {
    if restores.is_empty() {
        return;
    }
    let mut chosen = (Vec::new(), Vec::new());
    let done = txn.update_knowledge(|held| {
        let (back, kept) = split(restores, |id| held.doc(id).and_then(value_of));
        for restore in &back {
            put_back(&mut held.docs, restore, |doc: &KnowledgeDoc| &doc.id).map_err(|error| {
                KnowledgeError::Invalid {
                    entry: restore.id.clone(),
                    reason: error.to_string(),
                }
            })?;
        }
        chosen = (
            back.iter().map(|restore| restore.id.clone()).collect(),
            kept,
        );
        Ok(())
    });
    match done {
        Ok(_) => rows.area(STEP_UNDO_DOCS, KNOWLEDGE_SUBJECT, chosen.0, chosen.1),
        Err(error) => rows.failed(
            STEP_UNDO_DOCS,
            KNOWLEDGE_SUBJECT,
            &anyhow::anyhow!("{error}"),
        ),
    }
}

fn undo_risk_rules(
    store: &ArtifactStore,
    repo: &str,
    before: &SetupBefore,
    config: &ErConfig,
    rows: &mut Rows,
) {
    let Some(restore) = &before.risk_rules else {
        return;
    };
    let rules_key = er_core::slug::slugify(repo);
    if before.rules_key != rules_key {
        rows.failed(
            STEP_UNDO_RISK_RULES,
            RISK_RULES_SUBJECT,
            &anyhow::anyhow!(
                "the run's snapshot names the risk rules of {:?}, not {rules_key:?}",
                before.rules_key
            ),
        );
        return;
    }
    let current = risk_state(store, &rules_key, config);
    let put_back = crate::activity::risk_rules_snapshot(store, &rules_key) == restore.before;
    if state_hash(Some(&current)) != restore.written && !put_back {
        rows.area(
            STEP_UNDO_RISK_RULES,
            RISK_RULES_SUBJECT,
            Vec::new(),
            vec![RISK_RULES_SUBJECT.into()],
        );
        return;
    }
    let done = restore
        .before
        .clone()
        .map(serde_json::from_value::<RiskRulesArtifact>)
        .transpose()
        .context("the earlier risk rules cannot be read back")
        .and_then(|artifact| {
            er_store::kinds::risk_rules::restore_risk_rules(&rules_key, store, artifact)
        });
    match done {
        Ok(()) => rows.area(
            STEP_UNDO_RISK_RULES,
            RISK_RULES_SUBJECT,
            vec![RISK_RULES_SUBJECT.into()],
            Vec::new(),
        ),
        Err(error) => rows.failed(STEP_UNDO_RISK_RULES, RISK_RULES_SUBJECT, &error),
    }
}

pub fn undo_setup_run(
    store: &ArtifactStore,
    owner: &str,
    repo: &str,
    run_id: &str,
    config: &ErConfig,
) -> anyhow::Result<UndoOutcome> {
    let before = read_before(store, owner, repo, run_id)?;
    let mut rows = Rows::default();
    undo_risk_rules(store, repo, &before, config, &mut rows);
    with_repo_lock(store, owner, repo, |txn| {
        runs_entry(&held_journal(store, owner, repo)?, run_id)?;
        undo_memory(txn, &before.memory, &mut rows);
        undo_profile(txn, store, owner, repo, before.profile.as_ref(), &mut rows);
        undo_docs(txn, &before.docs, &mut rows);
        let mut rows = std::mem::take(&mut rows);
        let entry = ActivityEntry {
            steps: std::mem::take(&mut rows.steps),
            ..ActivityEntry::new(
                ActivityArea::Setup,
                ActivityChange::new(UNDONE_KIND, rows.outcome.restored.clone()),
                crate::activity::setup_run(run_id),
                ActivityResult::Undone,
            )
        };
        rows.outcome.missed = crate::activity::journal_in(txn, entry);
        Ok(rows.outcome)
    })
}

pub fn undo_setup_run_for(
    remote: &str,
    run_id: &str,
    config: &ErConfig,
) -> Result<(String, String, UndoOutcome), String> {
    let slug = er_github::RepoSlug::parse(remote.trim())
        .ok_or_else(|| format!("Undoing setup needs a GitHub repository, not {remote:?}"))?;
    let outcome = undo_setup_run(
        &er_store::layout::store(),
        &slug.owner,
        &slug.repo,
        run_id,
        config,
    )
    .map_err(|error| format!("{error:#}"))?;
    Ok((slug.owner, slug.repo, outcome))
}

#[cfg(test)]
mod tests;
