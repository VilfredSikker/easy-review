use anyhow::{bail, Context, Result};
use er_core::clock::now_rfc3339;
use er_core::memory::{
    fresh_user_entry_id, MemoryArtifact, MemoryEntry, MemoryOrigin, MemorySource,
};
use er_core::slug::{repo_name, repo_storage_slug};
use er_store::kinds::memory::try_update_memory;
use er_store::{ArtifactKey, ArtifactStore, Loaded, Scope, Slug};

use super::agent_text;

pub const MAX_PROPOSALS: usize = 5;
pub const MAX_PENDING_PROPOSALS: usize = 50;

pub fn managed_store() -> ArtifactStore {
    er_store::layout::store()
}

pub fn memory_entries(store: &ArtifactStore, owner: &str, repo: &str) -> Result<Vec<MemoryEntry>> {
    let slug = Slug::new(&repo_storage_slug(owner, repo))?;
    let key = ArtifactKey::<MemoryArtifact>::new(Scope::Repo { repo: slug }, ())?;
    let name = repo_name(owner, repo);
    match store.read(&key)? {
        Loaded::Absent => Ok(Vec::new()),
        Loaded::Found(stored) if same_repo(&name, &stored.value.repo) => Ok(stored.value.entries),
        Loaded::Found(stored) => bail!(
            "memory file for {name} holds repo {}; refusing to read it",
            stored.value.repo
        ),
        Loaded::Unreadable(why) => bail!("memory file for {name} cannot be read ({why:?})"),
    }
}

fn same_repo(name: &str, stored: &str) -> bool {
    stored
        .split_once('/')
        .is_some_and(|(owner, repo)| repo_name(owner, repo) == name)
}

fn folded(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn is_pending_proposal(entry: &MemoryEntry) -> bool {
    entry.source == MemorySource::User && !entry.enabled && !entry.edited
}

pub fn propose_memory_entries(
    store: &ArtifactStore,
    owner: &str,
    repo: &str,
    texts: &[String],
) -> Result<Vec<MemoryEntry>> {
    if texts.is_empty() {
        bail!("propose at least one entry");
    }
    if texts.len() > MAX_PROPOSALS {
        bail!(
            "{} entries proposed; the limit per call is {MAX_PROPOSALS}",
            texts.len()
        );
    }
    let mut cleaned: Vec<String> = Vec::with_capacity(texts.len());
    for (at, raw) in texts.iter().enumerate() {
        let text = agent_text::memory_text(raw).with_context(|| format!("entry {}", at + 1))?;
        if cleaned.contains(&text) {
            bail!("entry {} repeats an earlier entry of this call", at + 1);
        }
        cleaned.push(text);
    }
    let now = now_rfc3339();
    let proposed: Vec<MemoryEntry> = cleaned
        .into_iter()
        .map(|text| MemoryEntry {
            id: fresh_user_entry_id(),
            text,
            source: MemorySource::User,
            origin: MemoryOrigin::User,
            evidence: Vec::new(),
            enabled: false,
            created_at: now.clone(),
            updated_at: now.clone(),
            edited: false,
            extra: serde_json::Map::new(),
        })
        .collect();
    let written = proposed.clone();
    try_update_memory(owner, repo, store, move |entries| {
        let pending = entries
            .iter()
            .filter(|held| is_pending_proposal(held))
            .count();
        if pending + proposed.len() > MAX_PENDING_PROPOSALS {
            bail!(
                "memory already holds {pending} pending proposals and the limit is \
                 {MAX_PENDING_PROPOSALS}; ask the user to review the pending proposals in er \
                 before proposing more"
            );
        }
        if let Some(repeat) = proposed
            .iter()
            .find(|entry| entries.iter().any(|held| folded(&held.text) == entry.text))
        {
            bail!(
                "memory already holds an entry with the text {}",
                agent_text::shown(&repeat.text)
            );
        }
        entries.extend(proposed);
        Ok(())
    })?;
    Ok(written)
}

#[cfg(test)]
mod tests;
