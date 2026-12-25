use er_core::arch_map::{ArchMapCache, ArchRun};
use er_core::slug::{repo_name, repo_storage_slug};

use crate::{ArtifactKey, ArtifactStore, Loaded, Scope, ScopeGuard, Slug, StoreError, Unreadable};

pub fn arch_map_key(owner: &str, repo: &str) -> Result<ArtifactKey<ArchMapCache>, StoreError> {
    let slug = Slug::new(&repo_storage_slug(owner, repo))?;
    ArtifactKey::<ArchMapCache>::new(Scope::Repo { repo: slug }, ())
}

fn repo_matches(owner: &str, repo: &str, stored: &str) -> bool {
    let Some((stored_owner, stored_repo)) = stored.split_once('/') else {
        return false;
    };
    repo_name(owner, repo) == repo_name(stored_owner, stored_repo)
}

pub fn load_arch_map(owner: &str, repo: &str, store: &ArtifactStore) -> Option<ArchMapCache> {
    let key = arch_map_key(owner, repo).ok()?;
    match store.read(&key).ok()? {
        Loaded::Found(stored) if repo_matches(owner, repo, &stored.value.repo) => {
            Some(stored.value)
        }
        _ => None,
    }
}

// ADR 0158
pub fn store_arch_run_locked(
    store: &ArtifactStore,
    guard: &ScopeGuard,
    owner: &str,
    repo: &str,
    run: ArchRun,
) -> anyhow::Result<()> {
    let key = arch_map_key(owner, repo)?;
    let mut cache = match store.read(&key)? {
        Loaded::Found(stored) if repo_matches(owner, repo, &stored.value.repo) => stored.value,
        Loaded::Unreadable(Unreadable::NewerVersion { found }) => anyhow::bail!(
            "{} is version {found}, newer than this build reads; nothing is written over it",
            <ArchMapCache as crate::Artifact>::FILE
        ),
        _ => ArchMapCache::empty(repo_name(owner, repo)),
    };
    cache.put(run);
    store.write_locked(guard, &key, &cache)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use er_core::arch_map::ArchSource;

    fn run(commit: char) -> ArchRun {
        ArchRun {
            commit: commit.to_string().repeat(40),
            extractor: "d44e4bdc99".to_string(),
            source: ArchSource::Extract,
            at: "2026-12-25T00:00:00Z".to_string(),
            warnings: 0,
            map: "{}".to_string(),
        }
    }

    fn put(store: &ArtifactStore, run: ArchRun) -> anyhow::Result<()> {
        let key = arch_map_key("northwind", "ledger")?;
        let guard = store.lock_scope(key.scope(), crate::DEFAULT_LOCK_TIMEOUT)?;
        store_arch_run_locked(store, &guard, "northwind", "ledger", run)
    }

    #[test]
    fn runs_are_kept_per_repo() {
        let dir = tempfile::tempdir().unwrap();
        let store = ArtifactStore::new(dir.path());
        assert!(load_arch_map("northwind", "ledger", &store).is_none());
        put(&store, run('a')).unwrap();
        put(&store, run('b')).unwrap();
        let cache = load_arch_map("Northwind", "ledger.git", &store).unwrap();
        assert_eq!(cache.repo, "northwind/ledger");
        assert_eq!(cache.runs.len(), 2);
        assert_eq!(cache.latest().unwrap().commit, "b".repeat(40));
        assert!(load_arch_map("acme", "ledger", &store).is_none());
    }

    #[test]
    fn a_damaged_cache_is_replaced_by_the_next_run() {
        let dir = tempfile::tempdir().unwrap();
        let store = ArtifactStore::new(dir.path());
        let key = arch_map_key("northwind", "ledger").unwrap();
        let path = store.path(&key);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "not json").unwrap();
        assert!(load_arch_map("northwind", "ledger", &store).is_none());
        put(&store, run('c')).unwrap();
        let cache = load_arch_map("northwind", "ledger", &store).unwrap();
        assert_eq!(cache.runs.len(), 1);
    }

    #[test]
    fn a_newer_cache_is_not_written_over() {
        let dir = tempfile::tempdir().unwrap();
        let store = ArtifactStore::new(dir.path());
        let key = arch_map_key("northwind", "ledger").unwrap();
        let path = store.path(&key);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let newer = serde_json::json!({
            "kind": "arch-map",
            "version": 99,
            "written_at": "2026-12-25T00:00:00Z",
            "payload": {"repo": "northwind/ledger", "runs": []}
        });
        std::fs::write(&path, newer.to_string()).unwrap();
        assert!(put(&store, run('d')).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), newer.to_string());
    }
}
