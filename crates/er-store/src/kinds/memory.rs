use er_core::memory::{MemoryArtifact, MemoryEntry};
use er_core::slug::{repo_name, repo_storage_slug};

use super::repo_txn::with_repo_lock;
#[cfg(test)]
use crate::DEFAULT_LOCK_TIMEOUT;
use crate::{ArtifactKey, ArtifactStore, Loaded, Scope, ScopeGuard, Slug};

fn memory_key(owner: &str, repo: &str) -> anyhow::Result<ArtifactKey<MemoryArtifact>> {
    let slug = Slug::new(&repo_storage_slug(owner, repo))?;
    Ok(ArtifactKey::<MemoryArtifact>::new(
        Scope::Repo { repo: slug },
        (),
    )?)
}

fn repo_matches(owner: &str, repo: &str, stored: &str) -> bool {
    let Some((stored_owner, stored_repo)) = stored.split_once('/') else {
        return false;
    };
    repo_name(owner, repo) == repo_name(stored_owner, stored_repo)
}

pub fn load_memory(owner: &str, repo: &str, store: &ArtifactStore) -> Option<MemoryArtifact> {
    let key = memory_key(owner, repo).ok()?;
    match store.read(&key).ok()? {
        Loaded::Found(stored) if repo_matches(owner, repo, &stored.value.repo) => {
            Some(stored.value)
        }
        _ => None,
    }
}

pub fn read_memory(
    owner: &str,
    repo: &str,
    store: &ArtifactStore,
) -> anyhow::Result<Option<MemoryArtifact>> {
    let key = memory_key(owner, repo)?;
    match store.read(&key)? {
        Loaded::Absent => Ok(None),
        Loaded::Found(stored) if repo_matches(owner, repo, &stored.value.repo) => {
            Ok(Some(stored.value))
        }
        Loaded::Found(stored) => anyhow::bail!(
            "memory file for {} holds repo {}; refusing to read it",
            repo_name(owner, repo),
            stored.value.repo
        ),
        Loaded::Unreadable(reason) => anyhow::bail!(
            "memory file for {} cannot be read ({reason:?})",
            repo_name(owner, repo)
        ),
    }
}

pub fn memory_present(owner: &str, repo: &str, store: &ArtifactStore) -> anyhow::Result<bool> {
    Ok(read_memory(owner, repo, store)?.is_some())
}

pub fn update_memory(
    owner: &str,
    repo: &str,
    store: &ArtifactStore,
    change: impl FnOnce(&mut Vec<MemoryEntry>),
) -> anyhow::Result<bool> {
    try_update_memory(owner, repo, store, |entries| {
        change(entries);
        Ok(())
    })
}

pub fn try_update_memory(
    owner: &str,
    repo: &str,
    store: &ArtifactStore,
    change: impl FnOnce(&mut Vec<MemoryEntry>) -> anyhow::Result<()>,
) -> anyhow::Result<bool> {
    with_repo_lock(store, owner, repo, |txn| txn.try_update_memory(change))
}

pub(crate) fn update_memory_locked(
    store: &ArtifactStore,
    guard: &ScopeGuard,
    owner: &str,
    repo: &str,
    change: impl FnOnce(&mut Vec<MemoryEntry>) -> anyhow::Result<()>,
) -> anyhow::Result<bool> {
    let key = memory_key(owner, repo)?;
    let mut entries = match store.read(&key)? {
        Loaded::Found(stored) if !repo_matches(owner, repo, &stored.value.repo) => {
            anyhow::bail!(
                "memory file for {} holds repo {}; refusing to overwrite it",
                repo_name(owner, repo),
                stored.value.repo
            );
        }
        Loaded::Found(stored) => stored.value.entries,
        Loaded::Unreadable(reason) => {
            anyhow::bail!(
                "memory file for {} cannot be read ({reason:?}); refusing to overwrite it",
                repo_name(owner, repo)
            );
        }
        Loaded::Absent => Vec::new(),
    };
    change(&mut entries)?;
    let artifact = MemoryArtifact {
        repo: repo_name(owner, repo),
        entries,
    };
    if let Loaded::Found(stored) = store.read(&key)? {
        if stored.value == artifact {
            return Ok(false);
        }
    }
    store.write_durable_locked(guard, &key, &artifact)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use er_core::memory::{upsert, MemoryOrigin, MemorySource};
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
            scope: None,
            kind: None,
            proposal: None,
            extra: serde_json::Map::new(),
        }
    }

    #[test]
    fn a_round_trip_writes_and_reads_back() {
        let dir = tempfile::tempdir().unwrap();
        let store = ArtifactStore::new(dir.path());
        update_memory("acme", "widgets", &store, |entries| {
            entries.push(entry("a", "remembered"));
        })
        .unwrap();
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
    fn an_update_refuses_a_file_that_holds_another_repo() {
        let dir = tempfile::tempdir().unwrap();
        let store = ArtifactStore::new(dir.path());
        let key = memory_key("acme", "widgets").unwrap();
        let artifact = MemoryArtifact {
            repo: "other/widgets".to_string(),
            entries: vec![entry("a", "theirs")],
        };
        let guard = store.lock_scope(key.scope(), DEFAULT_LOCK_TIMEOUT).unwrap();
        store.write_durable_locked(&guard, &key, &artifact).unwrap();
        drop(guard);
        let path = store.path(&key);
        let before = std::fs::read(&path).unwrap();
        let result = update_memory("acme", "widgets", &store, |entries| {
            entries.push(entry("b", "mine"));
        });
        assert!(result.is_err());
        assert_eq!(std::fs::read(&path).unwrap(), before);
    }

    #[test]
    fn an_update_refuses_a_file_it_cannot_read() {
        let dir = tempfile::tempdir().unwrap();
        let store = ArtifactStore::new(dir.path());
        assert!(!memory_present("acme", "widgets", &store).unwrap());
        let path = store.path(&memory_key("acme", "widgets").unwrap());
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, b"{ not json").unwrap();
        let result = update_memory("acme", "widgets", &store, |entries| {
            entries.push(entry("b", "mine"));
        });
        assert!(result.is_err());
        assert!(memory_present("acme", "widgets", &store).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"{ not json");
    }

    #[test]
    fn unknown_pieces_from_a_newer_writer_are_written_back_unchanged() {
        for source in [
            serde_json::json!("bot"),
            serde_json::json!({"bot": "x"}),
            serde_json::json!(0),
            serde_json::json!(null),
            serde_json::json!(["x"]),
        ] {
            round_trips_unchanged(source);
        }
    }

    fn round_trips_unchanged(source: serde_json::Value) {
        let dir = tempfile::tempdir().unwrap();
        let store = ArtifactStore::new(dir.path());
        let key = memory_key("acme", "widgets").unwrap();
        let newer = serde_json::json!({
            "id": "bot-1",
            "text": "from a newer writer",
            "source": source,
            "origin": {"kind": "bot", "handle": "crawler", "depth": 2},
            "evidence": [],
            "enabled": true,
            "created_at": "2026-12-01T00:00:00Z",
            "updated_at": "2026-12-01T00:00:00Z",
            "edited": false,
            "confidence": {"score": 0.5, "by": "bot"}
        });
        let artifact: MemoryArtifact = serde_json::from_value(serde_json::json!({
            "repo": "acme/widgets",
            "entries": [newer.clone(), serde_json::to_value(entry("a", "old")).unwrap()]
        }))
        .unwrap();
        let guard = store.lock_scope(key.scope(), DEFAULT_LOCK_TIMEOUT).unwrap();
        store.write_durable_locked(&guard, &key, &artifact).unwrap();
        drop(guard);
        let wrote = update_memory("acme", "widgets", &store, |entries| {
            let held = entries.iter_mut().find(|held| held.id == "a").unwrap();
            held.text = "new".to_string();
        })
        .unwrap();
        assert!(wrote);
        let raw: serde_json::Value =
            serde_json::from_slice(&std::fs::read(store.path(&key)).unwrap()).unwrap();
        let entries = raw["payload"]["entries"].as_array().unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0], newer);
        assert_eq!(entries[1]["text"], "new");
    }

    #[test]
    fn an_unchanged_write_leaves_the_mtime_alone() {
        let dir = tempfile::tempdir().unwrap();
        let store = ArtifactStore::new(dir.path());
        let wrote = update_memory("acme", "widgets", &store, |entries| {
            upsert(entries, entry("a", "remembered"));
        })
        .unwrap();
        assert!(wrote);
        let path = store.path(&memory_key("acme", "widgets").unwrap());
        let before = std::fs::metadata(&path).unwrap().modified().unwrap();
        std::thread::sleep(Duration::from_millis(50));
        let wrote_again = update_memory("acme", "widgets", &store, |entries| {
            upsert(entries, entry("a", "remembered"));
        })
        .unwrap();
        let after = std::fs::metadata(&path).unwrap().modified().unwrap();
        assert!(!wrote_again);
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
    fn a_case_or_dot_git_variant_is_not_a_change() {
        let dir = tempfile::tempdir().unwrap();
        let store = ArtifactStore::new(dir.path());
        update_memory("Acme", "Widgets", &store, |e| {
            upsert(e, entry("a", "remembered"));
        })
        .unwrap();
        let wrote = update_memory("acme", "widgets", &store, |_| {}).unwrap();
        assert!(!wrote);
        let wrote = update_memory("acme", "widgets.git", &store, |_| {}).unwrap();
        assert!(!wrote);
    }

    #[test]
    fn a_checked_update_refuses_an_unreadable_file_and_a_failed_change() {
        let dir = tempfile::tempdir().unwrap();
        let store = ArtifactStore::new(dir.path());
        let key = memory_key("acme", "widgets").unwrap();
        let path = store.path(&key);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, b"{ not json").unwrap();
        let result = try_update_memory("acme", "widgets", &store, |entries| {
            entries.push(entry("a", "mine"));
            Ok(())
        });
        assert!(result.unwrap_err().to_string().contains("cannot be read"));
        assert_eq!(std::fs::read(&path).unwrap(), b"{ not json");
        std::fs::remove_file(&path).unwrap();
        let result = try_update_memory("acme", "widgets", &store, |entries| {
            entries.push(entry("a", "mine"));
            anyhow::bail!("refused")
        });
        assert!(result.is_err());
        assert!(!path.exists());
    }

    #[test]
    fn two_concurrent_updates_both_land() {
        let dir = tempfile::tempdir().unwrap();
        let store = ArtifactStore::new(dir.path());
        let mut handles = Vec::new();
        for id in ["a", "b"] {
            let store = store.clone();
            handles.push(std::thread::spawn(move || {
                update_memory("acme", "widgets", &store, |entries| {
                    entries.push(entry(id, id));
                })
                .unwrap();
            }));
        }
        for handle in handles {
            handle.join().unwrap();
        }
        let loaded = load_memory("acme", "widgets", &store).expect("reads back");
        assert_eq!(loaded.entries.len(), 2, "both concurrent updates must land");
    }
}
