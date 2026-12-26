pub mod freshness;
pub mod prompt;

use crate::agent_text;
use crate::artifact::Artifact;
use crate::clock;
use crate::routes;
use schemars::JsonSchema;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value};
use std::collections::HashSet;
use std::fmt;

pub const MAX_DOCS: usize = 200;
pub const MAX_PENDING: usize = 50;
pub const MAX_BODY_BYTES: usize = agent_text::MAX_DOC_BYTES;
pub const MAX_TITLE_CHARS: usize = 200;
pub const MAX_REASON_CHARS: usize = 500;
pub const MAX_ROUTES_PER_DOC: usize = 64;
pub const MAX_FINDING_KEYS: usize = 50;
pub const DEFAULT_STALE_THRESHOLD_PCT: u8 = 30;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum KnowledgeSource {
    User,
    Setup,
    Agent,
    Map,
    #[serde(untagged)]
    Unknown(Value),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PendingKind {
    Verify,
    Content,
    NewDoc,
    #[serde(untagged)]
    Unknown(Value),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ProposalTrigger {
    ReviewRun,
    SetupRun,
    Refresh,
    Mcp,
    #[serde(untagged)]
    Unknown(Value),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct KnowledgeDoc {
    pub id: String,
    pub title: String,
    pub body: String,
    #[serde(default)]
    pub routes: Vec<String>,
    #[serde(default)]
    pub part: Option<String>,
    #[serde(default)]
    pub commit: Option<String>,
    pub checked_at: String,
    pub source: KnowledgeSource,
    #[serde(default)]
    pub edited: bool,
    #[serde(default)]
    pub follows_part: bool,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ProposalFrom {
    pub trigger: ProposalTrigger,
    #[serde(default)]
    pub run: Option<String>,
    #[serde(default)]
    pub pr: Option<u64>,
    #[serde(default)]
    pub finding_keys: Vec<String>,
    #[serde(default = "unknown_is_a_contributor")]
    pub from_contributor: bool,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

fn unknown_is_a_contributor() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PendingKnowledge {
    pub id: String,
    #[serde(default)]
    pub doc_id: Option<String>,
    pub kind: PendingKind,
    #[serde(default)]
    pub body: Option<String>,
    pub reason: String,
    pub from: ProposalFrom,
    pub created_at: String,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct KnowledgeSettings {
    #[serde(default = "default_threshold")]
    pub stale_threshold_pct: u8,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

fn default_threshold() -> u8 {
    DEFAULT_STALE_THRESHOLD_PCT
}

impl Default for KnowledgeSettings {
    fn default() -> Self {
        Self {
            stale_threshold_pct: DEFAULT_STALE_THRESHOLD_PCT,
            extra: Map::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
pub struct KnowledgeArtifact {
    pub repo: String,
    pub docs: Vec<KnowledgeDoc>,
    pub pending: Vec<PendingKnowledge>,
    pub settings: KnowledgeSettings,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
    #[serde(skip)]
    #[schemars(skip)]
    pub unread: Vec<String>,
}

impl Artifact for KnowledgeArtifact {
    const KIND: &'static str = "knowledge";
    const VERSION: u32 = 1;
    const FILE: &'static str = "knowledge.json";
    type Slot = ();
}

#[derive(Deserialize)]
struct RawKnowledge {
    repo: String,
    #[serde(default)]
    docs: Vec<Value>,
    #[serde(default)]
    pending: Vec<Value>,
    #[serde(default)]
    settings: Option<Value>,
    #[serde(flatten)]
    extra: Map<String, Value>,
}

impl<'de> Deserialize<'de> for KnowledgeArtifact {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = RawKnowledge::deserialize(deserializer)?;
        let mut unread = Vec::new();
        let docs = lenient(raw.docs, "docs", &mut unread);
        let pending = lenient(raw.pending, "pending", &mut unread);
        let settings = match raw.settings {
            None => KnowledgeSettings::default(),
            Some(value) => serde_json::from_value(value).unwrap_or_else(|error| {
                unread.push(format!("settings: {error}"));
                KnowledgeSettings::default()
            }),
        };
        Ok(Self {
            repo: raw.repo,
            docs,
            pending,
            settings,
            extra: raw.extra,
            unread,
        })
    }
}

fn lenient<T: for<'a> Deserialize<'a>>(
    values: Vec<Value>,
    field: &str,
    unread: &mut Vec<String>,
) -> Vec<T> {
    values
        .into_iter()
        .enumerate()
        .filter_map(|(index, value)| match serde_json::from_value(value) {
            Ok(entry) => Some(entry),
            Err(error) => {
                unread.push(format!("{field}[{index}]: {error}"));
                None
            }
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KnowledgeError {
    Unread(Vec<String>),
    TooMany {
        what: &'static str,
        count: usize,
        max: usize,
    },
    DuplicateId {
        what: &'static str,
        id: String,
    },
    Invalid {
        entry: String,
        reason: String,
    },
    Threshold(u8),
}

impl fmt::Display for KnowledgeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unread(entries) => write!(
                f,
                "{} entr{} could not be read: {}",
                entries.len(),
                if entries.len() == 1 { "y" } else { "ies" },
                entries.join("; ")
            ),
            Self::TooMany { what, count, max } => {
                write!(f, "{count} {what}; the limit is {max}")
            }
            Self::DuplicateId { what, id } => {
                write!(f, "two {what} share the id {}", agent_text::shown(id))
            }
            Self::Invalid { entry, reason } => write!(f, "{entry}: {reason}"),
            Self::Threshold(pct) => write!(
                f,
                "the stale threshold is {pct}%; it must be between 1 and 100"
            ),
        }
    }
}

impl std::error::Error for KnowledgeError {}

impl KnowledgeArtifact {
    pub fn empty(repo: impl Into<String>) -> Self {
        Self {
            repo: repo.into(),
            docs: Vec::new(),
            pending: Vec::new(),
            settings: KnowledgeSettings::default(),
            extra: Map::new(),
            unread: Vec::new(),
        }
    }

    pub fn check(&self) -> Result<(), KnowledgeError> {
        if !self.unread.is_empty() {
            return Err(KnowledgeError::Unread(self.unread.clone()));
        }
        within("docs", self.docs.len(), MAX_DOCS)?;
        within("pending items", self.pending.len(), MAX_PENDING)?;
        let pct = self.settings.stale_threshold_pct;
        if !(1..=100).contains(&pct) {
            return Err(KnowledgeError::Threshold(pct));
        }
        unique("docs", self.docs.iter().map(|doc| doc.id.as_str()))?;
        unique(
            "pending items",
            self.pending.iter().map(|item| item.id.as_str()),
        )?;
        for doc in &self.docs {
            let clean = clean_doc(doc.clone())?;
            if let Some(field) = unclean_doc_field(doc, &clean) {
                return Err(invalid_doc(
                    &doc.id,
                    format!("its {field} holds text that is not stored clean"),
                ));
            }
        }
        for item in &self.pending {
            let clean = clean_pending(item.clone())?;
            if let Some(field) = unclean_pending_field(item, &clean) {
                return Err(invalid_pending(
                    &item.id,
                    format!("its {field} holds text that is not stored clean"),
                ));
            }
        }
        Ok(())
    }

    pub fn doc(&self, id: &str) -> Option<&KnowledgeDoc> {
        self.docs.iter().find(|doc| doc.id == id)
    }
}

fn within(what: &'static str, count: usize, max: usize) -> Result<(), KnowledgeError> {
    if count > max {
        return Err(KnowledgeError::TooMany { what, count, max });
    }
    Ok(())
}

fn unique<'a>(
    what: &'static str,
    ids: impl Iterator<Item = &'a str>,
) -> Result<(), KnowledgeError> {
    let mut seen = HashSet::new();
    for id in ids {
        if !seen.insert(id) {
            return Err(KnowledgeError::DuplicateId {
                what,
                id: id.to_string(),
            });
        }
    }
    Ok(())
}

fn unclean_doc_field(stored: &KnowledgeDoc, clean: &KnowledgeDoc) -> Option<&'static str> {
    let fields = [
        ("id", stored.id != clean.id),
        ("title", stored.title != clean.title),
        ("body", stored.body != clean.body),
        ("part", stored.part != clean.part),
        ("entry", stored != clean),
    ];
    fields
        .into_iter()
        .find_map(|(field, differs)| differs.then_some(field))
}

fn unclean_pending_field(
    stored: &PendingKnowledge,
    clean: &PendingKnowledge,
) -> Option<&'static str> {
    let fields = [
        ("id", stored.id != clean.id),
        ("doc id", stored.doc_id != clean.doc_id),
        ("body", stored.body != clean.body),
        ("reason", stored.reason != clean.reason),
        ("run", stored.from.run != clean.from.run),
        (
            "finding keys",
            stored.from.finding_keys != clean.from.finding_keys,
        ),
        ("entry", stored != clean),
    ];
    fields
        .into_iter()
        .find_map(|(field, differs)| differs.then_some(field))
}

fn timestamp(raw: &str, what: &str) -> Result<(), String> {
    if raw.trim() == raw && clock::parse_rfc3339_secs(raw).is_some() {
        return Ok(());
    }
    Err(format!(
        "{what} {} is not an RFC 3339 time",
        agent_text::shown(raw)
    ))
}

fn invalid_doc(id: &str, reason: impl fmt::Display) -> KnowledgeError {
    KnowledgeError::Invalid {
        entry: format!("doc {}", agent_text::shown(id)),
        reason: reason.to_string(),
    }
}

fn invalid_pending(id: &str, reason: impl fmt::Display) -> KnowledgeError {
    KnowledgeError::Invalid {
        entry: format!("pending item {}", agent_text::shown(id)),
        reason: reason.to_string(),
    }
}

fn clean_id(raw: &str) -> anyhow::Result<String> {
    agent_text::item_id(raw).map(str::to_string)
}

pub fn clean_doc(mut doc: KnowledgeDoc) -> Result<KnowledgeDoc, KnowledgeError> {
    let at = doc.id.clone();
    let bad = |reason: anyhow::Error| invalid_doc(&at, reason);
    doc.id = clean_id(&doc.id).map_err(bad)?;
    doc.title = agent_text::line_text(&doc.title, "doc title", MAX_TITLE_CHARS).map_err(bad)?;
    doc.body = agent_text::doc_text(&doc.body).map_err(bad)?;
    if doc.routes.len() > MAX_ROUTES_PER_DOC {
        return Err(invalid_doc(
            &at,
            format!(
                "{} routes; the limit is {MAX_ROUTES_PER_DOC}",
                doc.routes.len()
            ),
        ));
    }
    for route in &doc.routes {
        if !agent_text::is_plain_line(route) {
            return Err(invalid_doc(
                &at,
                format!(
                    "route {} holds a hidden or control character",
                    agent_text::shown(route)
                ),
            ));
        }
        routes::validate(route).map_err(|error| {
            invalid_doc(&at, format!("route {}: {error}", agent_text::shown(route)))
        })?;
    }
    doc.part = doc.part.as_deref().map(clean_id).transpose().map_err(bad)?;
    if let Some(commit) = &doc.commit {
        if !is_commit(commit) {
            return Err(invalid_doc(
                &at,
                format!("commit {} is not an object id", agent_text::shown(commit)),
            ));
        }
    }
    timestamp(&doc.checked_at, "checked_at").map_err(|reason| invalid_doc(&at, reason))?;
    if doc.follows_part && doc.part.is_none() {
        return Err(invalid_doc(&at, "follows a part but names none"));
    }
    Ok(doc)
}

pub fn clean_pending(mut item: PendingKnowledge) -> Result<PendingKnowledge, KnowledgeError> {
    let at = item.id.clone();
    let bad = |reason: anyhow::Error| invalid_pending(&at, reason);
    item.id = clean_id(&item.id).map_err(bad)?;
    item.doc_id = item
        .doc_id
        .as_deref()
        .map(clean_id)
        .transpose()
        .map_err(bad)?;
    item.body = item
        .body
        .as_deref()
        .map(agent_text::doc_text)
        .transpose()
        .map_err(bad)?;
    item.reason =
        agent_text::line_text(&item.reason, "pending reason", MAX_REASON_CHARS).map_err(bad)?;
    item.from.run = item
        .from
        .run
        .as_deref()
        .map(clean_id)
        .transpose()
        .map_err(bad)?;
    if item.from.finding_keys.len() > MAX_FINDING_KEYS {
        return Err(invalid_pending(
            &at,
            format!(
                "{} finding keys; the limit is {MAX_FINDING_KEYS}",
                item.from.finding_keys.len()
            ),
        ));
    }
    item.from.finding_keys = item
        .from
        .finding_keys
        .iter()
        .map(|key| clean_id(key))
        .collect::<anyhow::Result<_>>()
        .map_err(bad)?;
    timestamp(&item.created_at, "created_at").map_err(|reason| invalid_pending(&at, reason))?;
    let shape = match (&item.kind, item.doc_id.is_some(), item.body.is_some()) {
        (PendingKind::Verify, true, false)
        | (PendingKind::Content, true, true)
        | (PendingKind::NewDoc, false, true)
        | (PendingKind::Unknown(_), _, _) => Ok(()),
        (PendingKind::Verify, _, _) => Err("a verification names a doc and carries no body"),
        (PendingKind::Content, _, _) => Err("a content change names a doc and carries a body"),
        (PendingKind::NewDoc, _, _) => Err("a new doc carries a body and names no doc"),
    };
    shape.map_err(|reason| invalid_pending(&at, reason))?;
    Ok(item)
}

pub fn is_commit(raw: &str) -> bool {
    matches!(raw.len(), 40 | 64)
        && raw
            .chars()
            .all(|c| c.is_ascii_digit() || matches!(c, 'a'..='f'))
}

#[cfg(test)]
mod tests;
