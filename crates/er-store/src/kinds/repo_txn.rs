use er_core::activity::{ActivityEntry, ActivityJournal, ReadTally};
use er_core::arch_map::{ArchMapCache, ArchRun};
use er_core::knowledge::{KnowledgeArtifact, KnowledgeError};
use er_core::memory::MemoryEntry;
use er_core::slug::{repo_name, repo_storage_slug};

use super::activity::{self, JournalError};
use super::arch_map;
use super::knowledge::{self, KnowledgeStoreError};
use super::memory;
use super::repo_profile;
use super::setup_dismissal;
use crate::{ArtifactStore, Scope, ScopeGuard, Slug, StoreError, DEFAULT_LOCK_TIMEOUT};

pub struct RepoTxn<'a> {
    store: &'a ArtifactStore,
    guard: ScopeGuard,
    owner: &'a str,
    repo: &'a str,
}

pub fn with_repo_lock<'a, T, E: From<StoreError>>(
    store: &'a ArtifactStore,
    owner: &'a str,
    repo: &'a str,
    work: impl FnOnce(&mut RepoTxn<'a>) -> Result<T, E>,
) -> Result<T, E> {
    let scope = Scope::Repo {
        repo: Slug::new(&repo_storage_slug(owner, repo))?,
    };
    if let Some(path) = crate::lock::write_lock_held_here() {
        return Err(StoreError::AlreadyLocked { path }.into());
    }
    let guard = store.lock_scope(&scope, DEFAULT_LOCK_TIMEOUT)?;
    let mut txn = RepoTxn {
        store,
        guard,
        owner,
        repo,
    };
    work(&mut txn)
}

impl RepoTxn<'_> {
    pub fn repo(&self) -> String {
        repo_name(self.owner, self.repo)
    }

    pub fn read_memory(&self) -> anyhow::Result<Option<er_core::memory::MemoryArtifact>> {
        memory::read_memory(self.owner, self.repo, self.store)
    }

    pub fn try_update_memory(
        &self,
        change: impl FnOnce(&mut Vec<MemoryEntry>) -> anyhow::Result<()>,
    ) -> anyhow::Result<bool> {
        memory::update_memory_locked(self.store, &self.guard, self.owner, self.repo, change)
    }

    pub fn update_memory(
        &self,
        change: impl FnOnce(&mut Vec<MemoryEntry>),
    ) -> anyhow::Result<bool> {
        self.try_update_memory(|entries| {
            change(entries);
            Ok(())
        })
    }

    pub fn store_repo_profile(
        &self,
        profile: er_core::repo_profile::RepoProfile,
    ) -> anyhow::Result<bool> {
        repo_profile::store_repo_profile_locked(
            self.store,
            &self.guard,
            self.owner,
            self.repo,
            profile,
        )
    }

    pub fn restore_repo_profile(
        &self,
        profile: Option<er_core::repo_profile::RepoProfile>,
    ) -> anyhow::Result<()> {
        repo_profile::restore_repo_profile_locked(
            self.store,
            &self.guard,
            self.owner,
            self.repo,
            profile,
        )
    }

    pub fn clear_setup_dismissal(&self) -> anyhow::Result<bool> {
        setup_dismissal::clear_setup_dismissal_locked(
            self.store,
            &self.guard,
            self.owner,
            self.repo,
        )
    }

    pub fn read_knowledge(&self) -> Result<Option<KnowledgeArtifact>, KnowledgeStoreError> {
        knowledge::read_knowledge(self.owner, self.repo, self.store)
    }

    pub fn write_knowledge(
        &self,
        artifact: KnowledgeArtifact,
    ) -> Result<bool, KnowledgeStoreError> {
        knowledge::write_knowledge_locked(self.store, &self.guard, self.owner, self.repo, artifact)
    }

    pub fn update_knowledge(
        &self,
        change: impl FnOnce(&mut KnowledgeArtifact) -> Result<(), KnowledgeError>,
    ) -> Result<bool, KnowledgeStoreError> {
        let mut artifact = self
            .read_knowledge()?
            .unwrap_or_else(|| KnowledgeArtifact::empty(self.repo()));
        change(&mut artifact).map_err(KnowledgeStoreError::Invalid)?;
        self.write_knowledge(artifact)
    }

    pub fn read_arch_map(&self) -> Option<ArchMapCache> {
        arch_map::load_arch_map(self.owner, self.repo, self.store)
    }

    pub fn store_arch_run(&self, run: ArchRun) -> anyhow::Result<()> {
        arch_map::store_arch_run_locked(self.store, &self.guard, self.owner, self.repo, run)
    }

    pub fn read_journal(&self) -> Result<Option<ActivityJournal>, JournalError> {
        activity::read_journal(self.owner, self.repo, self.store)
    }

    pub fn journal(&self, entry: ActivityEntry) -> Result<String, JournalError> {
        activity::append_journal_locked(self.store, &self.guard, self.owner, self.repo, entry)
    }

    pub fn record_reads(&self, tally: ReadTally) -> Result<(), JournalError> {
        activity::record_reads_locked(self.store, &self.guard, self.owner, self.repo, tally)
    }
}

#[cfg(test)]
mod tests;
