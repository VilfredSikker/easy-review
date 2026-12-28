use std::sync::{Mutex, PoisonError};

use er_core::knowledge::freshness::{Freshness, FreshnessState, UnknownReason};
use er_core::knowledge::{
    KnowledgeArtifact, KnowledgeDoc, KnowledgeSource, PendingKind, PendingKnowledge,
};
use er_git::Git;
use er_protocol as wire;
use er_store::ArtifactStore;

use super::freshness::FreshnessCache;
use super::{default_branch_head, DocEdit, KnowledgeEditError, KnowledgeRepo, NewDoc};
use crate::activity::user;

const NO_HEAD: &str = "no default branch commit";
const GIT_FAILED: &str = "git could not read it";

#[derive(Debug, Default)]
pub struct KnowledgeFreshness(Mutex<FreshnessCache>);

pub struct HeadAt<'a> {
    pub root: &'a str,
    pub sha: Option<&'a str>,
    pub generation: u64,
}

pub fn knowledge_resource(
    git: &dyn Git,
    cache: &KnowledgeFreshness,
    remote: &str,
    head: &HeadAt<'_>,
) -> wire::Knowledge {
    knowledge_in(&er_store::layout::store(), git, cache, remote, head)
}

fn knowledge_in(
    store: &ArtifactStore,
    git: &dyn Git,
    cache: &KnowledgeFreshness,
    remote: &str,
    head: &HeadAt<'_>,
) -> wire::Knowledge {
    let empty = wire::Knowledge {
        repo: remote.to_string(),
        head: head.sha.map(str::to_string),
        ..wire::Knowledge::default()
    };
    let held = match KnowledgeRepo::for_remote(store, remote).and_then(|repo| repo.read()) {
        Ok(held) => held,
        Err(error) if error.is_damaged() => {
            log::warn!("The knowledge of {remote} can't be read: {error}");
            return wire::Knowledge {
                damaged: true,
                ..empty
            };
        }
        Err(error) => {
            log::warn!("The knowledge of {remote} was not read: {error}");
            return empty;
        }
    };
    let threshold = held.settings.stale_threshold_pct;
    let docs = held
        .docs
        .iter()
        .map(|doc| wire::KnowledgeRow {
            commits_since: commits_since(git, cache, head, doc),
            ..row(doc, &held, doc_freshness(git, cache, head, doc, threshold))
        })
        .collect();
    wire::Knowledge {
        docs,
        pending: held.pending.iter().filter_map(pending).collect(),
        stale_threshold_pct: u32::from(threshold),
        ..empty
    }
}

fn doc_freshness(
    git: &dyn Git,
    cache: &KnowledgeFreshness,
    head: &HeadAt<'_>,
    doc: &KnowledgeDoc,
    threshold: u8,
) -> Result<Freshness, &'static str> {
    let sha = head.sha.ok_or(NO_HEAD)?;
    let mut cache = cache.0.lock().unwrap_or_else(PoisonError::into_inner);
    cache
        .doc_freshness(git, head.root, sha, head.generation, doc, threshold)
        .map_err(|error| {
            log::warn!(
                "The freshness of knowledge doc {} was not read: {error}",
                doc.id
            );
            GIT_FAILED
        })
}

fn commits_since(
    git: &dyn Git,
    cache: &KnowledgeFreshness,
    head: &HeadAt<'_>,
    doc: &KnowledgeDoc,
) -> Option<u64> {
    let (sha, commit) = (head.sha?, doc.commit.as_deref()?);
    let mut cache = cache.0.lock().unwrap_or_else(PoisonError::into_inner);
    cache.commits_since(git, head.root, sha, head.generation, commit)
}

fn row(
    doc: &KnowledgeDoc,
    held: &KnowledgeArtifact,
    freshness: Result<Freshness, &'static str>,
) -> wire::KnowledgeRow {
    let (state, unknown_reason, freshness) = match freshness {
        Ok(freshness) => {
            let (state, reason) = state(freshness.state);
            (state, reason, freshness)
        }
        Err(reason) => (
            wire::Freshness::Unknown,
            Some(reason.to_string()),
            Freshness::unknown(UnknownReason::NoStamp),
        ),
    };
    wire::KnowledgeRow {
        id: doc.id.clone(),
        title: doc.title.clone(),
        body: doc.body.clone(),
        routes: doc.routes.clone(),
        part: doc.part.clone(),
        commit: doc.commit.clone(),
        checked_at: Some(doc.checked_at.clone()).filter(|at| !at.is_empty()),
        source: source(&doc.source),
        edited: doc.edited,
        follows_part: doc.follows_part,
        freshness: state,
        changed_pct: freshness.changed_pct,
        approximate: freshness.approximate,
        unknown_reason,
        new_files: freshness.new_files,
        most_changed: freshness
            .most_changed
            .into_iter()
            .map(|file| wire::KnowledgeChangedFile {
                path: file.path,
                lines: file.lines,
            })
            .collect(),
        last_flag: last_flag(held, &doc.id),
        commits_since: None,
    }
}

fn state(state: FreshnessState) -> (wire::Freshness, Option<String>) {
    match state {
        FreshnessState::Current => (wire::Freshness::Current, None),
        FreshnessState::Aging => (wire::Freshness::Aging, None),
        FreshnessState::OutOfDate => (wire::Freshness::OutOfDate, None),
        FreshnessState::Unknown(reason) => {
            (wire::Freshness::Unknown, Some(reason.label().to_string()))
        }
    }
}

fn source(source: &KnowledgeSource) -> wire::KnowledgeSource {
    match source {
        KnowledgeSource::User => wire::KnowledgeSource::User,
        KnowledgeSource::Setup => wire::KnowledgeSource::Setup,
        KnowledgeSource::Agent => wire::KnowledgeSource::Agent,
        KnowledgeSource::Map => wire::KnowledgeSource::Map,
        KnowledgeSource::Unknown(_) => wire::KnowledgeSource::Other,
    }
}

fn last_flag(held: &KnowledgeArtifact, doc_id: &str) -> Option<wire::KnowledgeFlag> {
    held.pending
        .iter()
        .filter(|item| item.kind == PendingKind::Content && item.doc_id.as_deref() == Some(doc_id))
        .max_by(|a, b| a.created_at.cmp(&b.created_at))
        .map(|item| wire::KnowledgeFlag {
            pending_id: item.id.clone(),
            reason: item.reason.clone(),
            pr: item.from.pr,
            run: item.from.run.clone(),
            created_at: item.created_at.clone(),
        })
}

fn pending(item: &PendingKnowledge) -> Option<wire::KnowledgePending> {
    let kind = match item.kind {
        PendingKind::Verify => wire::KnowledgePendingKind::Verify,
        PendingKind::Content => wire::KnowledgePendingKind::Content,
        PendingKind::NewDoc => wire::KnowledgePendingKind::NewDoc,
        PendingKind::Unknown(_) => return None,
    };
    Some(wire::KnowledgePending {
        id: item.id.clone(),
        doc_id: item.doc_id.clone(),
        kind,
        body: item.body.clone(),
        reason: item.reason.clone(),
        pr: item.from.pr,
        run: item.from.run.clone(),
        from_contributor: item.from.from_contributor,
        created_at: item.created_at.clone(),
    })
}

pub fn apply_knowledge_edit(
    git: &dyn Git,
    root: Option<&str>,
    remote: &str,
    edit: wire::KnowledgeEdit,
) -> Result<Option<String>, KnowledgeEditError> {
    apply_knowledge_edit_in(&er_store::layout::store(), git, root, remote, edit)
}

fn apply_knowledge_edit_in(
    store: &ArtifactStore,
    git: &dyn Git,
    root: Option<&str>,
    remote: &str,
    edit: wire::KnowledgeEdit,
) -> Result<Option<String>, KnowledgeEditError> {
    use wire::KnowledgeEdit as Edit;
    let repo = KnowledgeRepo::for_remote(store, remote)?;
    let missed = match edit {
        Edit::Add {
            title,
            body,
            routes,
        } => {
            let commit = root.and_then(|root| default_branch_head(git, root).ok());
            let new = NewDoc {
                title,
                body,
                routes,
                part: None,
                follows_part: false,
                source: KnowledgeSource::User,
                commit,
            };
            repo.create_doc(user("add_knowledge_doc"), new)?.missed
        }
        Edit::Edit {
            id,
            title,
            body,
            routes,
        } => {
            let edit = DocEdit {
                title,
                body,
                routes,
            };
            repo.edit_doc(user("edit_knowledge_doc"), &id, edit)?.missed
        }
        Edit::Delete { id } => repo.delete_doc(user("delete_knowledge_doc"), &id)?.missed,
        Edit::MarkChecked { id } => {
            let root = root.ok_or_else(|| {
                KnowledgeEditError::NoHead(format!("no checkout of {remote} is open"))
            })?;
            repo.mark_checked(user("mark_knowledge_checked"), git, root, &id)?
                .missed
        }
        Edit::FollowPart { id } => repo.follow_part(user("follow_knowledge_part"), &id)?.missed,
        Edit::Keep { pending_id } => {
            let trigger = user("keep_knowledge_pending");
            repo.accept_pending(trigger, git, root, &pending_id, None)?
                .missed
        }
        Edit::KeepEdited { pending_id, body } => {
            let trigger = user("keep_knowledge_pending");
            repo.accept_pending(trigger, git, root, &pending_id, Some(body))?
                .missed
        }
        Edit::Reject { pending_id } => {
            repo.reject_pending(user("reject_knowledge_pending"), &pending_id)?
                .missed
        }
        Edit::SetThreshold { pct } => {
            repo.set_threshold(user("set_knowledge_threshold"), pct)?
                .missed
        }
    };
    Ok(missed)
}

#[cfg(test)]
mod tests;
