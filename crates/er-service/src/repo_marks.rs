use std::collections::BTreeSet;
use std::path::PathBuf;

use er_core::knowledge::KnowledgeArtifact;
use er_protocol::ResourceKey;
use er_store::layout::{path_fingerprint, FileFingerprint};
use er_store::{Artifact, ArtifactStore, Scope, Slug};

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

pub(crate) struct HeldRepoFiles {
    mark: RepoFilesMark,
    knowledge: u64,
    activity: u64,
    arch_map: u64,
    knowledge_roots: BTreeSet<String>,
    arch_map_roots: BTreeSet<String>,
    activity_held: bool,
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
            activity_floor: None,
        }
    }

    pub(crate) fn mark(&self) -> RepoFilesMark {
        self.mark
    }

    pub(crate) fn hold_knowledge(&mut self, root: &str) -> u64 {
        self.knowledge_roots.insert(root.to_string());
        self.knowledge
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
