use anyhow::{bail, Context, Result};
use er_core::clock::now_rfc3339;
use er_core::memory::{fresh_user_entry_id, MemoryEntry, MemoryOrigin, MemorySource};
use er_store::kinds::memory::{load_memory, try_update_memory};
use er_store::ArtifactStore;

use super::agent_text;

pub const MAX_PROPOSALS: usize = 5;

pub fn managed_store() -> ArtifactStore {
    er_store::layout::store()
}

pub fn memory_entries(store: &ArtifactStore, owner: &str, repo: &str) -> Vec<MemoryEntry> {
    load_memory(owner, repo, store)
        .map(|memory| memory.entries)
        .unwrap_or_default()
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
        if let Some(repeat) = proposed
            .iter()
            .find(|entry| entries.iter().any(|held| held.text.trim() == entry.text))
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
