use crate::agent_text;
use crate::artifact::Artifact;
use crate::clock;
use crate::knowledge::is_commit;
use schemars::JsonSchema;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value};
use std::collections::HashSet;
use std::fmt;

pub mod reads;

pub use reads::{DocRead, ReadRow, ReadTally, MAX_READS};

pub const MAX_ENTRIES: usize = 1000;
pub const MAX_SUBJECTS: usize = 50;
pub const MAX_STEPS: usize = 20;
pub const MAX_UNDO_BYTES: usize = 256 * 1024;
pub const MAX_UNDO_TOTAL_BYTES: usize = 4 * 1024 * 1024;
pub const MAX_JOURNAL_BYTES: usize = 8_000_000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ActivityArea {
    Knowledge,
    Memory,
    Map,
    Setup,
    #[serde(untagged)]
    Unknown(Value),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ActivityChange {
    pub kind: String,
    #[serde(default)]
    pub subjects: Vec<String>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl ActivityChange {
    pub fn new(kind: impl Into<String>, subjects: Vec<String>) -> Self {
        Self {
            kind: kind.into(),
            subjects,
            extra: Map::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ActivityTrigger {
    ReviewRun {
        run: String,
        #[serde(default)]
        pr: Option<u64>,
        flow: String,
    },
    User {
        action: String,
    },
    SetupRun {
        run: String,
    },
    Watcher {
        reason: String,
    },
    MapExtract {
        commit: String,
    },
    Mcp {
        tool: String,
    },
    #[serde(untagged)]
    Unknown(Value),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ActivityResult {
    Applied,
    Waiting,
    Kept,
    KeptAfterEdit,
    Rejected,
    MarkedOutOfDate,
    Undone,
    Invalid,
    #[serde(untagged)]
    Unknown(Value),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum StepResult {
    Done,
    Unchanged,
    Skipped,
    Failed,
    #[serde(untagged)]
    Unknown(Value),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ActivityStep {
    pub step: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
    #[serde(default)]
    pub wrote: Vec<String>,
    pub took_ms: u64,
    pub result: StepResult,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl ActivityStep {
    pub fn new(step: impl Into<String>, agent: Option<String>, result: StepResult) -> Self {
        Self {
            step: step.into(),
            agent,
            wrote: Vec::new(),
            took_ms: 0,
            result,
            note: None,
            extra: Map::new(),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct UndoSnapshot {
    #[serde(default)]
    pub before: Map<String, Value>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ActivityEntry {
    pub id: String,
    pub at: String,
    pub area: ActivityArea,
    pub change: ActivityChange,
    pub trigger: ActivityTrigger,
    pub result: ActivityResult,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub steps: Vec<ActivityStep>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub undo: Option<UndoSnapshot>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub undo_dropped: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub written_hash: Option<String>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl ActivityEntry {
    pub fn new(
        area: ActivityArea,
        change: ActivityChange,
        trigger: ActivityTrigger,
        result: ActivityResult,
    ) -> Self {
        Self {
            id: String::new(),
            at: clock::now_rfc3339(),
            area,
            change,
            trigger,
            result,
            steps: Vec::new(),
            undo: None,
            undo_dropped: false,
            written_hash: None,
            extra: Map::new(),
        }
    }

    fn undo_bytes(&self) -> usize {
        self.undo
            .as_ref()
            .and_then(|undo| serde_json::to_vec(undo).ok())
            .map_or(0, |bytes| bytes.len())
    }

    fn drop_undo(&mut self) {
        if self.undo.take().is_some() {
            self.undo_dropped = true;
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
pub struct ActivityJournal {
    pub repo: String,
    pub entries: Vec<ActivityEntry>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub reads: Vec<ReadRow>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
    #[serde(skip)]
    #[schemars(skip)]
    pub unread: Vec<String>,
}

impl Artifact for ActivityJournal {
    const KIND: &'static str = "activity";
    const VERSION: u32 = 1;
    const FILE: &'static str = "activity.json";
    type Slot = ();
}

#[derive(Deserialize)]
struct RawJournal {
    repo: String,
    #[serde(default)]
    entries: Vec<Value>,
    #[serde(default)]
    reads: Vec<Value>,
    #[serde(flatten)]
    extra: Map<String, Value>,
}

impl<'de> Deserialize<'de> for ActivityJournal {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = RawJournal::deserialize(deserializer)?;
        let mut unread = Vec::new();
        let entries = raw
            .entries
            .into_iter()
            .enumerate()
            .filter_map(|(index, value)| match serde_json::from_value(value) {
                Ok(entry) => Some(entry),
                Err(error) => {
                    unread.push(format!("entries[{index}]: {error}"));
                    None
                }
            })
            .collect();
        Ok(Self {
            repo: raw.repo,
            entries,
            reads: reads::read_rows(raw.reads),
            extra: raw.extra,
            unread,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActivityError {
    Unread(Vec<String>),
    TooMany { count: usize, max: usize },
    DuplicateId(String),
    Invalid { entry: String, reason: String },
}

impl fmt::Display for ActivityError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unread(entries) => write!(
                f,
                "{} entr{} could not be read: {}",
                entries.len(),
                if entries.len() == 1 { "y" } else { "ies" },
                entries.join("; ")
            ),
            Self::TooMany { count, max } => write!(f, "{count} entries; the limit is {max}"),
            Self::DuplicateId(id) => {
                write!(f, "two entries share the id {}", agent_text::shown(id))
            }
            Self::Invalid { entry, reason } => write!(f, "entry {entry}: {reason}"),
        }
    }
}

impl std::error::Error for ActivityError {}

impl ActivityJournal {
    pub fn empty(repo: impl Into<String>) -> Self {
        Self {
            repo: repo.into(),
            entries: Vec::new(),
            reads: Vec::new(),
            extra: Map::new(),
            unread: Vec::new(),
        }
    }

    pub fn check(&self) -> Result<(), ActivityError> {
        if !self.unread.is_empty() {
            return Err(ActivityError::Unread(self.unread.clone()));
        }
        if self.entries.len() > MAX_ENTRIES {
            return Err(ActivityError::TooMany {
                count: self.entries.len(),
                max: MAX_ENTRIES,
            });
        }
        let mut seen = HashSet::new();
        for entry in &self.entries {
            if !seen.insert(entry.id.as_str()) {
                return Err(ActivityError::DuplicateId(entry.id.clone()));
            }
            let clean = clean_entry(entry.clone())?;
            if clean != *entry {
                return Err(invalid(&entry.id, "it holds text that is not stored clean"));
            }
        }
        Ok(())
    }

    pub fn append(&mut self, entry: ActivityEntry) -> Result<String, ActivityError> {
        let mut entry = clean_entry(ActivityEntry {
            id: "pending".to_string(),
            ..entry
        })?;
        known_shape(&entry)?;
        entry.id = self.fresh_id();
        let id = entry.id.clone();
        self.entries.push(entry);
        if self.entries.len() > MAX_ENTRIES {
            let evicted = self.entries.len() - MAX_ENTRIES;
            self.entries.drain(..evicted);
        }
        let mut bytes = self.stored_bytes();
        if bytes > MAX_UNDO_TOTAL_BYTES && self.trim_undo() {
            bytes = self.stored_bytes();
        }
        self.trim_to_size(bytes);
        Ok(id)
    }

    pub fn tallies(&self) -> impl Iterator<Item = &ReadTally> {
        self.reads.iter().filter_map(ReadRow::tally)
    }

    pub fn record_reads(&mut self, tally: ReadTally) -> Result<(), ActivityError> {
        let tally = reads::clean_read(tally).map_err(|reason| ActivityError::Invalid {
            entry: "reads".to_string(),
            reason: reason.to_string(),
        })?;
        if !tally.extra.is_empty() || tally.docs.iter().any(|doc| !doc.extra.is_empty()) {
            return Err(invalid(
                "reads",
                "a field it carries is not one this build writes",
            ));
        }
        self.reads.push(ReadRow::Tally(tally));
        let over = self.reads.len().saturating_sub(MAX_READS);
        self.reads.drain(..over);
        self.trim_to_size(self.stored_bytes());
        Ok(())
    }

    pub fn stored_bytes(&self) -> usize {
        pretty_size(self).map_or(usize::MAX, |size| size.bytes)
    }

    fn trim_to_size(&mut self, mut bytes: usize) -> usize {
        while bytes > MAX_JOURNAL_BYTES && self.entries.len() > 1 {
            let each = bytes / self.entries.len();
            let over = (bytes - MAX_JOURNAL_BYTES).div_ceil(each.max(1));
            let evicted = over.clamp(1, self.entries.len() - 1);
            let freed: usize = self
                .entries
                .drain(..evicted)
                .map(|entry| bytes_in_entries_list(&entry))
                .sum();
            bytes = bytes.saturating_sub(freed);
            debug_assert_eq!(bytes, self.stored_bytes());
        }
        bytes
    }

    fn fresh_id(&self) -> String {
        let base = format!("j{}", clock::now_epoch_ms());
        let taken: HashSet<&str> = self.entries.iter().map(|entry| entry.id.as_str()).collect();
        if !taken.contains(base.as_str()) {
            return base;
        }
        (1..=self.entries.len())
            .map(|n| format!("{base}-{n}"))
            .find(|id| !taken.contains(id.as_str()))
            .unwrap_or(base)
    }

    fn trim_undo(&mut self) -> bool {
        let sizes: Vec<usize> = self.entries.iter().map(ActivityEntry::undo_bytes).collect();
        let mut total: usize = sizes.iter().sum();
        let mut dropped = false;
        for (entry, bytes) in self.entries.iter_mut().zip(sizes) {
            if total <= MAX_UNDO_TOTAL_BYTES {
                break;
            }
            if bytes > 0 {
                entry.drop_undo();
                total -= bytes;
                dropped = true;
            }
        }
        dropped
    }
}

const ENTRIES_LIST_INDENT: usize = 4;
const ENTRIES_LIST_SEPARATOR: usize = ",\n".len();

fn bytes_in_entries_list(entry: &ActivityEntry) -> usize {
    pretty_size(entry).map_or(0, |size| {
        size.bytes + ENTRIES_LIST_SEPARATOR + ENTRIES_LIST_INDENT * (size.newlines + 1)
    })
}

fn pretty_size(value: &impl Serialize) -> Option<ByteCount> {
    let mut counter = ByteCount {
        bytes: 0,
        newlines: 0,
    };
    serde_json::to_writer_pretty(&mut counter, value).ok()?;
    Some(counter)
}

struct ByteCount {
    bytes: usize,
    newlines: usize,
}

impl std::io::Write for ByteCount {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.bytes += bytes.len();
        self.newlines += bytes.split(|&byte| byte == b'\n').count() - 1;
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn known_shape(entry: &ActivityEntry) -> Result<(), ActivityError> {
    let refuse = |what: &str| {
        Err(invalid(
            &entry.id,
            format!("{what} is not one this build writes"),
        ))
    };
    if matches!(entry.area, ActivityArea::Unknown(_)) {
        return refuse("its area");
    }
    if matches!(entry.trigger, ActivityTrigger::Unknown(_)) {
        return refuse("its trigger");
    }
    if matches!(entry.result, ActivityResult::Unknown(_)) {
        return refuse("its result");
    }
    let undo_extra = entry
        .undo
        .as_ref()
        .is_some_and(|undo| !undo.extra.is_empty());
    if !entry.extra.is_empty() || !entry.change.extra.is_empty() || undo_extra {
        return refuse("a field it carries");
    }
    for step in &entry.steps {
        if matches!(step.result, StepResult::Unknown(_)) {
            return refuse("a step's result");
        }
        if !step.extra.is_empty() {
            return refuse("a field a step carries");
        }
    }
    Ok(())
}

fn invalid(id: &str, reason: impl fmt::Display) -> ActivityError {
    ActivityError::Invalid {
        entry: agent_text::shown(id),
        reason: reason.to_string(),
    }
}

fn label(raw: &str) -> anyhow::Result<String> {
    agent_text::item_id(raw).map(str::to_string)
}

fn clean_trigger(trigger: ActivityTrigger) -> anyhow::Result<ActivityTrigger> {
    Ok(match trigger {
        ActivityTrigger::ReviewRun { run, pr, flow } => ActivityTrigger::ReviewRun {
            run: label(&run)?,
            pr,
            flow: label(&flow)?,
        },
        ActivityTrigger::User { action } => ActivityTrigger::User {
            action: label(&action)?,
        },
        ActivityTrigger::SetupRun { run } => ActivityTrigger::SetupRun { run: label(&run)? },
        ActivityTrigger::Watcher { reason } => ActivityTrigger::Watcher {
            reason: label(&reason)?,
        },
        ActivityTrigger::MapExtract { commit } => {
            if !is_commit(&commit) {
                anyhow::bail!("commit {} is not an object id", agent_text::shown(&commit));
            }
            ActivityTrigger::MapExtract { commit }
        }
        ActivityTrigger::Mcp { tool } => ActivityTrigger::Mcp {
            tool: label(&tool)?,
        },
        unknown @ ActivityTrigger::Unknown(_) => unknown,
    })
}

fn clean_step(step: ActivityStep) -> anyhow::Result<ActivityStep> {
    if step.wrote.len() > MAX_SUBJECTS {
        anyhow::bail!(
            "a step wrote {} subjects; the limit is {MAX_SUBJECTS}",
            step.wrote.len()
        );
    }
    Ok(ActivityStep {
        step: label(&step.step)?,
        agent: step.agent.as_deref().map(label).transpose()?,
        note: step.note.as_deref().map(label).transpose()?,
        wrote: step
            .wrote
            .iter()
            .map(|subject| label(subject))
            .collect::<anyhow::Result<_>>()?,
        ..step
    })
}

pub fn clean_entry(mut entry: ActivityEntry) -> Result<ActivityEntry, ActivityError> {
    let at = entry.id.clone();
    let bad = |reason: anyhow::Error| invalid(&at, reason);
    entry.id = label(&entry.id).map_err(bad)?;
    if entry.at.trim() != entry.at || clock::parse_rfc3339_secs(&entry.at).is_none() {
        return Err(invalid(
            &at,
            format!(
                "at {} is not an RFC 3339 time",
                agent_text::shown(&entry.at)
            ),
        ));
    }
    entry.change.kind = label(&entry.change.kind).map_err(bad)?;
    if entry.change.subjects.len() > MAX_SUBJECTS {
        return Err(invalid(
            &at,
            format!(
                "{} subjects; the limit is {MAX_SUBJECTS}",
                entry.change.subjects.len()
            ),
        ));
    }
    entry.change.subjects = entry
        .change
        .subjects
        .iter()
        .map(|subject| label(subject))
        .collect::<anyhow::Result<_>>()
        .map_err(bad)?;
    entry.trigger = clean_trigger(entry.trigger).map_err(bad)?;
    if entry.steps.len() > MAX_STEPS {
        return Err(invalid(
            &at,
            format!("{} steps; the limit is {MAX_STEPS}", entry.steps.len()),
        ));
    }
    entry.steps = std::mem::take(&mut entry.steps)
        .into_iter()
        .map(clean_step)
        .collect::<anyhow::Result<_>>()
        .map_err(bad)?;
    entry.written_hash = entry
        .written_hash
        .as_deref()
        .map(label)
        .transpose()
        .map_err(bad)?;
    if entry.undo_bytes() > MAX_UNDO_BYTES {
        entry.drop_undo();
    }
    Ok(entry)
}

#[cfg(test)]
mod tests;
