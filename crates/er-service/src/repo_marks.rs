use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use er_core::activity::{
    ActivityArea, ActivityChange, ActivityEntry, ActivityResult, ActivityTrigger, MAX_SUBJECTS,
};
use er_core::knowledge::KnowledgeArtifact;
use er_git::Git;
use er_protocol::ResourceKey;
use er_store::kinds::activity::JournalError;
use er_store::kinds::knowledge::load_knowledge;
use er_store::kinds::repo_txn::with_repo_lock;
use er_store::layout::{path_fingerprint, FileFingerprint};
use er_store::{Artifact, ArtifactStore, Scope, Slug};

use crate::setup::offer::RepoSetups;

pub const ACTIVITY_FILE: &str = "activity.json";
pub const ARCH_MAP_FILE: &str = "arch-map.json";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RepoFilesMark {
    pub knowledge: Option<FileFingerprint>,
    pub activity: Option<FileFingerprint>,
    pub arch_map: Option<FileFingerprint>,
}

pub fn repo_files_mark(store: &ArtifactStore, remote: &str) -> RepoFilesMark {
    let Some(dir) = repo_dir(store, remote) else {
        return RepoFilesMark::default();
    };
    let mark = |file: &str| path_fingerprint(&dir.join(file));
    RepoFilesMark {
        knowledge: mark(KnowledgeArtifact::FILE),
        activity: mark(ACTIVITY_FILE),
        arch_map: mark(ARCH_MAP_FILE),
    }
}

fn repo_dir(store: &ArtifactStore, remote: &str) -> Option<PathBuf> {
    let parsed = er_github::RepoSlug::parse(remote)?;
    let slug = er_core::slug::repo_storage_slug(&parsed.owner, &parsed.repo);
    let repo = Slug::new(&slug).ok()?;
    Some(store.scope_dir(&Scope::Repo { repo }))
}

pub const HEAD_MOVED: &str = "head_moved";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RepoHead {
    pub branch: String,
    pub sha: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeadMoved {
    pub remote: String,
    pub root: String,
    pub branch: String,
    pub from: String,
    pub to: String,
}

pub type MapQueue = dyn Fn(&HeadMoved) -> bool + Send + Sync;

pub fn read_head(git: &dyn Git, root: &str, known: Option<&RepoHead>) -> Option<RepoHead> {
    let at = |branch: &str| {
        git.rev_parse_verify(root, branch)
            .ok()
            .flatten()
            .map(|sha| RepoHead {
                branch: branch.to_string(),
                sha,
            })
    };
    if let Some(head) = known.and_then(|known| at(&known.branch)) {
        return Some(head);
    }
    let branch = crate::setup::default_branch(git, root).ok()?;
    at(&branch)
}

pub(crate) struct HeldRepoFiles {
    mark: RepoFilesMark,
    knowledge: u64,
    activity: u64,
    arch_map: u64,
    knowledge_roots: BTreeSet<String>,
    arch_map_roots: BTreeSet<String>,
    activity_held: bool,
    heads: BTreeMap<String, Option<RepoHead>>,
    generation: u64,
    activity_floor: Option<String>,
}

impl HeldRepoFiles {
    pub(crate) fn new(mark: RepoFilesMark, version: u64) -> Self {
        Self {
            mark,
            knowledge: version,
            activity: version,
            arch_map: version,
            knowledge_roots: BTreeSet::new(),
            arch_map_roots: BTreeSet::new(),
            activity_held: false,
            heads: BTreeMap::new(),
            generation: 0,
            activity_floor: None,
        }
    }

    pub(crate) fn mark(&self) -> RepoFilesMark {
        self.mark
    }

    pub(crate) fn hold_knowledge(&mut self, root: &str) -> u64 {
        self.knowledge_roots.insert(root.to_string());
        self.hold_head_of(root);
        self.knowledge
    }

    pub(crate) fn knowledge_root(&self) -> Option<String> {
        self.knowledge_roots.first().cloned()
    }

    pub(crate) fn hold_head(&mut self, root: &str) -> Option<RepoHead> {
        self.hold_head_of(root).cloned()
    }

    fn hold_head_of(&mut self, root: &str) -> Option<&RepoHead> {
        self.heads.entry(root.to_string()).or_default().as_ref()
    }

    pub(crate) fn generation(&self) -> u64 {
        self.generation
    }

    pub(crate) fn heads(&self) -> Vec<(String, Option<RepoHead>)> {
        self.heads
            .iter()
            .map(|(root, head)| (root.clone(), head.clone()))
            .collect()
    }

    pub(crate) fn settle_head(
        &mut self,
        remote: &str,
        root: &str,
        head: RepoHead,
        stamp: &mut u64,
    ) -> Option<(HeadMoved, Vec<(ResourceKey, u64)>)> {
        let held = self.heads.get_mut(root)?;
        let before = held.replace(head.clone())?;
        if before.sha == head.sha {
            return None;
        }
        self.generation += 1;
        *stamp += 1;
        self.knowledge = *stamp;
        let keys = self
            .knowledge_roots
            .iter()
            .map(|root| (knowledge_key(remote, root), *stamp))
            .collect();
        let moved = HeadMoved {
            remote: remote.to_string(),
            root: root.to_string(),
            branch: head.branch,
            from: before.sha,
            to: head.sha,
        };
        Some((moved, keys))
    }

    pub(crate) fn hold_activity(&mut self) -> u64 {
        self.activity_held = true;
        self.activity
    }

    pub(crate) fn activity_floor(&self) -> Option<String> {
        self.activity_floor.clone()
    }

    pub(crate) fn set_activity_floor(&mut self, floor: Option<String>, stamp: &mut u64) -> bool {
        if floor == self.activity_floor {
            return false;
        }
        self.activity_floor = floor;
        *stamp += 1;
        self.activity = *stamp;
        true
    }

    pub(crate) fn hold_arch_map(&mut self, root: &str) -> u64 {
        self.arch_map_roots.insert(root.to_string());
        self.hold_head_of(root);
        self.arch_map
    }

    pub(crate) fn keys(&self, remote: &str) -> Vec<(ResourceKey, u64)> {
        let knowledge = self
            .knowledge_roots
            .iter()
            .map(|root| (knowledge_key(remote, root), self.knowledge));
        let activity = self
            .activity_held
            .then(|| (activity_key(remote), self.activity));
        let arch_map = self
            .arch_map_roots
            .iter()
            .map(|root| (arch_map_key(remote, root), self.arch_map));
        knowledge.chain(activity).chain(arch_map).collect()
    }

    pub(crate) fn replace(
        &mut self,
        remote: &str,
        mark: RepoFilesMark,
        stamp: &mut u64,
    ) -> Vec<(ResourceKey, u64)> {
        let mut moved = Vec::new();
        if mark.knowledge != self.mark.knowledge {
            *stamp += 1;
            self.knowledge = *stamp;
            moved.extend(
                self.knowledge_roots
                    .iter()
                    .map(|root| (knowledge_key(remote, root), *stamp)),
            );
        }
        if mark.activity != self.mark.activity {
            *stamp += 1;
            self.activity = *stamp;
            if self.activity_held {
                moved.push((activity_key(remote), *stamp));
            }
        }
        if mark.arch_map != self.mark.arch_map {
            *stamp += 1;
            self.arch_map = *stamp;
            moved.extend(
                self.arch_map_roots
                    .iter()
                    .map(|root| (arch_map_key(remote, root), *stamp)),
            );
        }
        self.mark = mark;
        moved
    }
}

pub fn follow_head_move(
    git: &dyn Git,
    setups: &RepoSetups,
    map_queue: Option<&MapQueue>,
    moved: &HeadMoved,
) -> Option<ActivityArea> {
    let files = changed_files(git, moved);
    let store = er_store::layout::store();
    let slug = er_github::RepoSlug::parse(&moved.remote);
    let knowledge = slug
        .as_ref()
        .is_some_and(|slug| docs_touched(&store, &slug.owner, &slug.repo, &files));
    let map = map_queue.is_some_and(|queue| queue(moved));
    let setup = setups.state(&moved.root).is_some();
    if setup {
        setups.recheck(&moved.root);
    }
    let area = if knowledge {
        ActivityArea::Knowledge
    } else if setup {
        ActivityArea::Setup
    } else if map {
        ActivityArea::Map
    } else {
        return None;
    };
    let slug = slug?;
    let entry = ActivityEntry::new(
        area.clone(),
        ActivityChange::new(HEAD_MOVED, subjects(files.clone())),
        ActivityTrigger::Watcher {
            reason: HEAD_MOVED.to_string(),
        },
        ActivityResult::Applied,
    );
    let journaled = with_repo_lock(&store, &slug.owner, &slug.repo, |txn| {
        Ok::<_, JournalError>(crate::activity::journal_in(txn, entry))
    });
    if let Err(error) = journaled {
        log::warn!("The default branch moved, but the journal did not record it: {error}");
    }
    if knowledge && setups.suggest_again().suggest_on_out_of_date_docs {
        crate::knowledge::suggest::suggest_out_of_date_docs(
            &crate::knowledge::suggest::HeadDocs {
                git,
                store: &store,
                owner: &slug.owner,
                repo: &slug.repo,
                root: &moved.root,
                head: &moved.to,
            },
            &files,
        );
    }
    Some(area)
}

fn changed_files(git: &dyn Git, moved: &HeadMoved) -> BTreeSet<String> {
    git.diff_numstat(&moved.root, &moved.from, &moved.to, &[])
        .unwrap_or_default()
        .into_iter()
        .flat_map(|stat| stat.old_path.into_iter().chain([stat.path]))
        .collect()
}

fn docs_touched(store: &ArtifactStore, owner: &str, repo: &str, files: &BTreeSet<String>) -> bool {
    let Some(knowledge) = load_knowledge(owner, repo, store) else {
        return false;
    };
    let table: Vec<((), &[String])> = knowledge
        .docs
        .iter()
        .map(|doc| ((), doc.routes.as_slice()))
        .collect();
    files
        .iter()
        .any(|file| er_core::routes::owner_of(file, &table).is_some())
}

fn subjects(files: BTreeSet<String>) -> Vec<String> {
    files
        .into_iter()
        .filter(|file| er_core::agent_text::item_id(file).is_ok_and(|id| id == file))
        .take(MAX_SUBJECTS)
        .collect()
}

fn knowledge_key(remote: &str, root: &str) -> ResourceKey {
    ResourceKey::Knowledge {
        remote: remote.to_string(),
        root: root.to_string(),
    }
}

fn activity_key(remote: &str) -> ResourceKey {
    ResourceKey::Activity {
        remote: remote.to_string(),
    }
}

fn arch_map_key(remote: &str, root: &str) -> ResourceKey {
    ResourceKey::ArchMap {
        remote: remote.to_string(),
        root: root.to_string(),
    }
}
