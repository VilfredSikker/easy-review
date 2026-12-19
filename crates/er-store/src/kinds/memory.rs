use er_core::memory::{MemoryArtifact, MemoryEntry};
use er_core::slug::repo_storage_slug;

use crate::{ArtifactKey, ArtifactStore, Loaded, Scope, Slug, DEFAULT_LOCK_TIMEOUT};

fn memory_key(owner: &str, repo: &str) -> anyhow::Result<ArtifactKey<MemoryArtifact>> {
    let slug = Slug::new(&repo_storage_slug(owner, repo))?;
    Ok(ArtifactKey::<MemoryArtifact>::new(
        Scope::Repo { repo: slug },
        (),
    )?)
}

pub fn load_memory(owner: &str, repo: &str, store: &ArtifactStore) -> Option<MemoryArtifact> {
    let key = memory_key(owner, repo).ok()?;
    let expected = format!("{owner}/{repo}");
    match store.read(&key).ok()? {
        Loaded::Found(stored) if stored.value.repo == expected => Some(stored.value),
        _ => None,
    }
}

pub fn update_memory(
    owner: &str,
    repo: &str,
    store: &ArtifactStore,
    entries: Vec<MemoryEntry>,
) -> anyhow::Result<()> {
    let key = memory_key(owner, repo)?;
    let guard = store.lock_scope(key.scope(), DEFAULT_LOCK_TIMEOUT)?;
    let artifact = MemoryArtifact {
        repo: format!("{owner}/{repo}"),
        entries,
    };
    if let Loaded::Found(stored) = store.read(&key)? {
        if stored.value == artifact {
            return Ok(());
        }
    }
    store.write_durable_locked(&guard, &key, &artifact)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use er_core::memory::{MemoryOrigin, MemorySource};
    use std::time::Duration;

    fn entry(id: &str, text: &str) -> MemoryEntry {
        MemoryEntry {
            id: id.to_string(),
            text: text.to_string(),
            source: MemorySource::User,
            origin: MemoryOrigin::User,
            evidence: Vec::new(),
            enabled: true,
            created_at: "2026-12-01T00:00:00Z".to_string(),
            updated_at: "2026-12-01T00:00:00Z".to_string(),
            edited: false,
        }
    }

    #[test]
    fn a_round_trip_writes_and_reads_back() {
        let dir = tempfile::tempdir().unwrap();
        let store = ArtifactStore::new(dir.path());
        update_memory("acme", "widgets", &store, vec![entry("a", "remembered")]).unwrap();
        let loaded = load_memory("acme", "widgets", &store).expect("reads back");
        assert_eq!(loaded.repo, "acme/widgets");
        assert_eq!(loaded.entries.len(), 1);
        assert_eq!(loaded.entries[0].text, "remembered");
        assert!(load_memory("acme", "other", &store).is_none());
    }

    #[test]
    fn a_mismatched_repo_reads_as_absent() {
        let dir = tempfile::tempdir().unwrap();
        let store = ArtifactStore::new(dir.path());
        let key = memory_key("acme", "widgets").unwrap();
        let artifact = MemoryArtifact {
            repo: "other/widgets".to_string(),
            entries: vec![entry("a", "remembered")],
        };
        let guard = store.lock_scope(key.scope(), DEFAULT_LOCK_TIMEOUT).unwrap();
        store.write_durable_locked(&guard, &key, &artifact).unwrap();
        drop(guard);
        assert!(load_memory("acme", "widgets", &store).is_none());
    }

    #[test]
    fn an_unchanged_write_leaves_the_mtime_alone() {
        let dir = tempfile::tempdir().unwrap();
        let store = ArtifactStore::new(dir.path());
        let entries = vec![entry("a", "remembered")];
        update_memory("acme", "widgets", &store, entries.clone()).unwrap();
        let path = store.path(&memory_key("acme", "widgets").unwrap());
        let before = std::fs::metadata(&path).unwrap().modified().unwrap();
        std::thread::sleep(Duration::from_millis(50));
        update_memory("acme", "widgets", &store, entries).unwrap();
        let after = std::fs::metadata(&path).unwrap().modified().unwrap();
        assert_eq!(before, after);
    }

    #[test]
    fn a_case_mismatched_repo_reads_the_same_file() {
        let dir = tempfile::tempdir().unwrap();
        let store = ArtifactStore::new(dir.path());
        let key = memory_key("Acme", "Widgets").unwrap();
        let artifact = MemoryArtifact {
            repo: "Acme/Widgets".to_string(),
            entries: vec![entry("a", "remembered")],
        };
        let guard = store.lock_scope(key.scope(), DEFAULT_LOCK_TIMEOUT).unwrap();
        store.write_durable_locked(&guard, &key, &artifact).unwrap();
        drop(guard);
        let loaded =
            load_memory("acme", "widgets", &store).expect("reads back under a different case");
        assert_eq!(loaded.repo, "Acme/Widgets");
        assert_eq!(loaded.entries.len(), 1);
    }

    #[test]
    fn two_concurrent_updates_both_land() {
        let dir = tempfile::tempdir().unwrap();
        let store = ArtifactStore::new(dir.path());
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(2));
        let mut handles = Vec::new();
        for id in ["a", "b"] {
            let store = store.clone();
            let barrier = std::sync::Arc::clone(&barrier);
            handles.push(std::thread::spawn(move || {
                let current = load_memory("acme", "widgets", &store)
                    .map(|artifact| artifact.entries)
                    .unwrap_or_default();
                let mut entries = current;
                entries.push(entry(id, id));
                barrier.wait();
                update_memory("acme", "widgets", &store, entries).unwrap();
            }));
        }
        for handle in handles {
            handle.join().unwrap();
        }
        let loaded = load_memory("acme", "widgets", &store).expect("reads back");
        assert_eq!(loaded.entries.len(), 2, "both concurrent updates must land");
    }
}
