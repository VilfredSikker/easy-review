pub mod freshness;

use std::collections::hash_map::RandomState;
use std::hash::BuildHasher;
use std::sync::atomic::{AtomicU64, Ordering};

use er_core::activity::{
    ActivityArea, ActivityChange, ActivityEntry, ActivityResult, ActivityTrigger,
};
use er_core::agent_text;
use er_core::clock;
use er_core::knowledge::{
    clean_doc, KnowledgeArtifact, KnowledgeDoc, KnowledgeSource, PendingKind, PendingKnowledge,
    MAX_TITLE_CHARS,
};
use er_core::proposals::restamp;
use er_core::routes;
use er_git::Git;
use er_store::kinds::knowledge::{read_knowledge, KnowledgeStoreError};
use er_store::kinds::repo_txn::{with_repo_lock, RepoTxn};
use er_store::{ArtifactStore, StoreError};

use crate::activity::{journal_in, Journaled};

pub mod parts;
mod propose;
pub mod refresh;
pub mod resource;
pub mod setup_docs;
pub mod suggest;

pub use propose::{proposed_entry, queue_proposal_in, VERIFY_REASON};

pub const SETTINGS_SUBJECT: &str = "knowledge_settings";

static DOC_SEQ: AtomicU64 = AtomicU64::new(0);

#[derive(Debug)]
pub enum KnowledgeEditError {
    Store(KnowledgeStoreError),
    NotGithub(String),
    NoDoc(String),
    NoPending(String),
    NoHead(String),
    Refused(String),
}

impl KnowledgeEditError {
    pub const fn is_damaged(&self) -> bool {
        matches!(
            self,
            Self::Store(
                KnowledgeStoreError::Unreadable(_) | KnowledgeStoreError::ForeignRepo { .. }
            )
        )
    }
}

impl std::fmt::Display for KnowledgeEditError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Store(error) => write!(f, "{error}"),
            Self::NotGithub(remote) => write!(
                f,
                "Knowledge needs a GitHub repository, not {}",
                agent_text::shown(remote)
            ),
            Self::NoDoc(id) => write!(f, "There is no knowledge doc {}", agent_text::shown(id)),
            Self::NoPending(id) => write!(
                f,
                "There is no pending knowledge change {}",
                agent_text::shown(id)
            ),
            Self::NoHead(reason) => {
                write!(f, "The default branch has no commit to stamp: {reason}")
            }
            Self::Refused(reason) => write!(f, "{reason}"),
        }
    }
}

impl std::error::Error for KnowledgeEditError {}

impl From<KnowledgeStoreError> for KnowledgeEditError {
    fn from(error: KnowledgeStoreError) -> Self {
        Self::Store(error)
    }
}

impl From<StoreError> for KnowledgeEditError {
    fn from(error: StoreError) -> Self {
        Self::Store(KnowledgeStoreError::Store(error))
    }
}

type Result<T> = std::result::Result<T, KnowledgeEditError>;

pub struct KnowledgeRepo<'a> {
    store: &'a ArtifactStore,
    owner: String,
    repo: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewDoc {
    pub title: String,
    pub body: String,
    pub routes: Vec<String>,
    pub part: Option<String>,
    pub follows_part: bool,
    pub source: KnowledgeSource,
    pub commit: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocEdit {
    pub title: String,
    pub body: String,
    pub routes: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoutedDoc {
    pub doc: KnowledgeDoc,
    pub paths: Vec<String>,
}

pub fn default_branch_head(git: &dyn Git, root: &str) -> Result<String> {
    let branch = crate::setup::default_branch(git, root)
        .map_err(|error| KnowledgeEditError::NoHead(format!("{error:#}")))?;
    git.rev_parse_commit(root, &branch)
        .map(|oid| oid.trim().to_string())
        .map_err(|error| KnowledgeEditError::NoHead(format!("{branch}: {error}")))
}

fn fresh_doc_id(held: &KnowledgeArtifact) -> String {
    loop {
        let seq = DOC_SEQ.fetch_add(1, Ordering::Relaxed);
        let millis = clock::now_epoch_ms();
        let random = RandomState::new().hash_one((millis, seq));
        let id = format!("doc-{millis}-{seq}-{:08x}", random & 0xffff_ffff);
        if held.doc(&id).is_none() {
            return id;
        }
    }
}

struct Logged {
    kind: &'static str,
    subjects: Vec<String>,
    result: ActivityResult,
}

fn applied(kind: &'static str, id: &str) -> Option<Logged> {
    Some(Logged {
        kind,
        subjects: vec![id.to_string()],
        result: ActivityResult::Applied,
    })
}

fn doc_mut<'a>(artifact: &'a mut KnowledgeArtifact, id: &str) -> Result<&'a mut KnowledgeDoc> {
    artifact
        .docs
        .iter_mut()
        .find(|doc| doc.id == id)
        .ok_or_else(|| KnowledgeEditError::NoDoc(id.to_string()))
}

fn take_pending(artifact: &mut KnowledgeArtifact, id: &str) -> Result<PendingKnowledge> {
    let index = artifact
        .pending
        .iter()
        .position(|item| item.id == id)
        .ok_or_else(|| KnowledgeEditError::NoPending(id.to_string()))?;
    Ok(artifact.pending.remove(index))
}

fn cleaned(doc: KnowledgeDoc) -> Result<KnowledgeDoc> {
    clean_doc(doc).map_err(|error| KnowledgeEditError::Store(KnowledgeStoreError::Invalid(error)))
}

fn title_from(body: &str) -> String {
    let line = body
        .lines()
        .map(|line| line.trim().trim_start_matches('#').trim())
        .find(|line| !line.is_empty())
        .unwrap_or_default();
    let title: String = line.chars().take(MAX_TITLE_CHARS).collect();
    if agent_text::line_text(&title, "doc title", MAX_TITLE_CHARS).is_ok() {
        title
    } else {
        "Untitled doc".to_string()
    }
}

impl<'a> KnowledgeRepo<'a> {
    pub fn new(store: &'a ArtifactStore, owner: &str, repo: &str) -> Self {
        Self {
            store,
            owner: owner.to_string(),
            repo: repo.to_string(),
        }
    }

    pub fn for_remote(store: &'a ArtifactStore, remote: &str) -> Result<Self> {
        let slug = er_github::RepoSlug::parse(remote.trim())
            .ok_or_else(|| KnowledgeEditError::NotGithub(remote.to_string()))?;
        Ok(Self::new(store, &slug.owner, &slug.repo))
    }

    pub fn read(&self) -> Result<KnowledgeArtifact> {
        Ok(
            read_knowledge(&self.owner, &self.repo, self.store)?.unwrap_or_else(|| {
                KnowledgeArtifact::empty(er_core::slug::repo_name(&self.owner, &self.repo))
            }),
        )
    }

    fn change<T>(
        &self,
        trigger: ActivityTrigger,
        work: impl FnOnce(&mut KnowledgeArtifact) -> Result<(T, Option<Logged>)>,
    ) -> Result<Journaled<T>> {
        with_repo_lock(
            self.store,
            &self.owner,
            &self.repo,
            |txn: &mut RepoTxn<'_>| {
                let mut artifact = txn
                    .read_knowledge()?
                    .unwrap_or_else(|| KnowledgeArtifact::empty(txn.repo()));
                let (value, logged) = work(&mut artifact)?;
                let wrote = txn.write_knowledge(artifact)?;
                let missed = match logged.filter(|_| wrote) {
                    Some(logged) => journal_in(
                        txn,
                        ActivityEntry::new(
                            ActivityArea::Knowledge,
                            ActivityChange::new(logged.kind, logged.subjects),
                            trigger,
                            logged.result,
                        ),
                    ),
                    None => None,
                };
                Ok(Journaled { value, missed })
            },
        )
    }

    pub fn create_doc(&self, trigger: ActivityTrigger, new: NewDoc) -> Result<Journaled<String>> {
        self.change(trigger, |artifact| {
            let id = fresh_doc_id(artifact);
            let doc = cleaned(KnowledgeDoc {
                id: id.clone(),
                title: new.title,
                body: new.body,
                routes: new.routes,
                part: new.part,
                commit: new.commit,
                checked_at: clock::now_rfc3339(),
                source: new.source,
                edited: false,
                follows_part: new.follows_part,
                extra: serde_json::Map::new(),
            })?;
            artifact.docs.push(doc);
            let logged = applied("knowledge_doc_added", &id);
            Ok((id, logged))
        })
    }

    pub fn edit_doc(
        &self,
        trigger: ActivityTrigger,
        id: &str,
        edit: DocEdit,
    ) -> Result<Journaled<bool>> {
        self.change(trigger, |artifact| {
            let doc = doc_mut(artifact, id)?;
            let mut next = doc.clone();
            next.title = edit.title;
            next.body = edit.body;
            next.routes = edit.routes;
            let mut next = cleaned(next)?;
            if next.title == doc.title && next.body == doc.body && next.routes == doc.routes {
                return Ok((false, None));
            }
            next.edited = true;
            *doc = next;
            Ok((true, applied("knowledge_doc_edited", id)))
        })
    }

    pub fn delete_doc(&self, trigger: ActivityTrigger, id: &str) -> Result<Journaled<bool>> {
        self.change(trigger, |artifact| {
            doc_mut(artifact, id)?;
            artifact.docs.retain(|doc| doc.id != id);
            artifact
                .pending
                .retain(|item| item.doc_id.as_deref() != Some(id));
            Ok((true, applied("knowledge_doc_deleted", id)))
        })
    }

    pub fn mark_checked(
        &self,
        trigger: ActivityTrigger,
        git: &dyn Git,
        root: &str,
        id: &str,
    ) -> Result<Journaled<String>> {
        self.read()?;
        let head = default_branch_head(git, root)?;
        self.change(trigger, |artifact| {
            restamp(doc_mut(artifact, id)?, &head, &clock::now_rfc3339());
            Ok((head, applied("knowledge_doc_checked", id)))
        })
    }

    pub fn follow_part(&self, trigger: ActivityTrigger, id: &str) -> Result<Journaled<bool>> {
        let held = self.read()?;
        let part = held
            .doc(id)
            .ok_or_else(|| KnowledgeEditError::NoDoc(id.to_string()))?
            .part
            .clone()
            .ok_or_else(|| KnowledgeEditError::Refused("This doc names no part".to_string()))?;
        let routes = er_store::kinds::arch_map::load_arch_map(&self.owner, &self.repo, self.store)
            .and_then(|cache| cache.latest().and_then(|run| parts::part_routes(&run.map)))
            .and_then(|map| parts::part_route(&map, &part))
            .ok_or_else(|| {
                KnowledgeEditError::Refused(format!(
                    "The part {} is not in the stored map",
                    agent_text::shown(&part)
                ))
            })?;
        self.change(trigger, |artifact| {
            let doc = doc_mut(artifact, id)?;
            if doc.part.as_deref() != Some(part.as_str()) {
                return Err(KnowledgeEditError::Refused(
                    "The doc's part changed while following it".to_string(),
                ));
            }
            if doc.follows_part && !doc.edited && doc.routes == routes {
                return Ok((false, None));
            }
            doc.follows_part = true;
            doc.edited = false;
            doc.routes = routes;
            Ok((true, applied(parts::PART_FOLLOWED, id)))
        })
    }

    pub fn set_threshold(&self, trigger: ActivityTrigger, pct: u8) -> Result<Journaled<bool>> {
        self.change(trigger, |artifact| {
            if artifact.settings.stale_threshold_pct == pct {
                return Ok((false, None));
            }
            artifact.settings.stale_threshold_pct = pct;
            Ok((true, applied("knowledge_threshold_set", SETTINGS_SUBJECT)))
        })
    }

    pub fn accept_pending(
        &self,
        trigger: ActivityTrigger,
        git: &dyn Git,
        root: Option<&str>,
        id: &str,
        edited_body: Option<String>,
    ) -> Result<Journaled<String>> {
        let held = self.read()?;
        let item = held
            .pending
            .iter()
            .find(|item| item.id == id)
            .ok_or_else(|| KnowledgeEditError::NoPending(id.to_string()))?;
        let head = match item.kind {
            PendingKind::Verify | PendingKind::NewDoc => {
                let root = root.ok_or_else(|| {
                    KnowledgeEditError::NoHead(format!(
                        "no checkout of {}/{} is open",
                        self.owner, self.repo
                    ))
                })?;
                Some(default_branch_head(git, root)?)
            }
            PendingKind::Content | PendingKind::Unknown(_) => None,
        };
        self.change(trigger, |artifact| {
            let item = take_pending(artifact, id)?;
            let result = if edited_body.is_some() {
                ActivityResult::KeptAfterEdit
            } else {
                ActivityResult::Kept
            };
            let now = clock::now_rfc3339();
            let doc_id = match (&item.kind, item.doc_id.as_deref()) {
                (PendingKind::Verify, Some(doc_id)) => {
                    if edited_body.is_some() {
                        return Err(KnowledgeEditError::Refused(
                            "A verification carries no text to edit".to_string(),
                        ));
                    }
                    let head = head
                        .as_deref()
                        .ok_or_else(|| KnowledgeEditError::NoHead(doc_id.to_string()))?;
                    restamp(doc_mut(artifact, doc_id)?, head, &now);
                    doc_id.to_string()
                }
                (PendingKind::Content, Some(doc_id)) => {
                    let body = edited_body.or(item.body).unwrap_or_default();
                    let doc = doc_mut(artifact, doc_id)?;
                    let mut next = doc.clone();
                    next.body = body;
                    next.edited = true;
                    *doc = cleaned(next)?;
                    doc_id.to_string()
                }
                (PendingKind::NewDoc, None) => {
                    let body = edited_body.or(item.body).unwrap_or_default();
                    let doc_id = fresh_doc_id(artifact);
                    let doc = cleaned(KnowledgeDoc {
                        id: doc_id.clone(),
                        title: title_from(&body),
                        body,
                        routes: Vec::new(),
                        part: None,
                        commit: head.clone(),
                        checked_at: now,
                        source: KnowledgeSource::Agent,
                        edited: false,
                        follows_part: false,
                        extra: serde_json::Map::new(),
                    })?;
                    artifact.docs.push(doc);
                    doc_id
                }
                _ => {
                    return Err(KnowledgeEditError::Refused(format!(
                        "The pending change {} is of a kind this build does not apply",
                        agent_text::shown(id)
                    )))
                }
            };
            let logged = Logged {
                kind: "knowledge_pending_kept",
                subjects: vec![id.to_string(), doc_id.clone()],
                result,
            };
            Ok((doc_id, Some(logged)))
        })
    }

    pub fn reject_pending(&self, trigger: ActivityTrigger, id: &str) -> Result<Journaled<bool>> {
        self.change(trigger, |artifact| {
            let item = take_pending(artifact, id)?;
            let subjects = std::iter::once(id.to_string()).chain(item.doc_id).collect();
            let logged = Logged {
                kind: "knowledge_pending_rejected",
                subjects,
                result: ActivityResult::Rejected,
            };
            Ok((true, Some(logged)))
        })
    }

    pub fn docs_for_paths(&self, paths: &[String]) -> Result<Vec<RoutedDoc>> {
        Ok(routed_docs(self.read()?, paths))
    }
}

pub fn routed_docs(artifact: KnowledgeArtifact, paths: &[String]) -> Vec<RoutedDoc> {
    let table: Vec<(usize, &[String])> = artifact
        .docs
        .iter()
        .enumerate()
        .map(|(index, doc)| (index, doc.routes.as_slice()))
        .collect();
    let mut owned: Vec<Vec<String>> = vec![Vec::new(); artifact.docs.len()];
    for path in paths {
        if let Some(&index) = routes::owner_of(path, &table) {
            if let Some(held) = owned.get_mut(index) {
                if !held.contains(path) {
                    held.push(path.clone());
                }
            }
        }
    }
    artifact
        .docs
        .into_iter()
        .zip(owned)
        .filter(|(_, paths)| !paths.is_empty())
        .map(|(doc, paths)| RoutedDoc { doc, paths })
        .collect()
}

#[cfg(test)]
mod tests;
