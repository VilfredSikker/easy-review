use anyhow::{bail, Context, Result};
use er_core::activity::ActivityResult;
use er_core::clock::now_rfc3339;
use er_core::memory::{fresh_agent_entry_id, MemoryEntry, MemoryOrigin, MemorySource};
use er_store::kinds::memory::read_memory;
use er_store::ArtifactStore;

use super::agent_text;

pub const MAX_PROPOSALS: usize = 5;
pub const MAX_PENDING_PROPOSALS: usize = 50;

pub fn managed_store() -> ArtifactStore {
    er_store::layout::store()
}

pub fn memory_entries(store: &ArtifactStore, owner: &str, repo: &str) -> Result<Vec<MemoryEntry>> {
    let memory = read_memory(owner, repo, store)?;
    Ok(memory.map_or_else(Vec::new, |memory| memory.entries))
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
) -> Result<crate::activity::Journaled<Vec<MemoryEntry>>> {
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
            id: fresh_agent_entry_id(),
            text,
            source: MemorySource::User,
            origin: MemoryOrigin::User,
            evidence: Vec::new(),
            enabled: false,
            created_at: now.clone(),
            updated_at: now.clone(),
            edited: false,
            scope: None,
            kind: None,
            proposal: None,
            extra: serde_json::Map::new(),
        })
        .collect();
    let mut written = Vec::new();
    let journaled = crate::activity::update_memory_journaled(
        store,
        owner,
        repo,
        crate::activity::mcp("memory_add"),
        ActivityResult::Waiting,
        |entries| {
            let rejected: Vec<String> = entries
                .iter()
                .filter(|held| {
                    crate::memory_page::status(held) == er_protocol::MemoryStatus::Rejected
                })
                .map(|held| folded(&held.text))
                .collect();
            let proposed: Vec<MemoryEntry> = proposed
                .into_iter()
                .filter(|entry| !rejected.contains(&folded(&entry.text)))
                .collect();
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
            if let Some(repeat) = proposed.iter().find(|entry| {
                entries
                    .iter()
                    .any(|held| folded(&held.text) == folded(&entry.text))
            }) {
                bail!(
                    "memory already holds an entry with the text {}",
                    agent_text::shown(&repeat.text)
                );
            }
            written.clone_from(&proposed);
            entries.extend(proposed);
            Ok(())
        },
    )?;
    Ok(crate::activity::Journaled {
        value: written,
        missed: journaled.missed,
    })
}

#[cfg(test)]
mod tests;
