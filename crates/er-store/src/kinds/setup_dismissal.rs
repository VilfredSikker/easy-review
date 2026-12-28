use er_core::clock::now_rfc3339;
use er_core::setup_dismissal::SetupDismissal;
use er_core::slug::{repo_name, repo_storage_slug};

use crate::{ArtifactKey, ArtifactStore, Loaded, Scope, ScopeGuard, Slug, DEFAULT_LOCK_TIMEOUT};

fn dismissal_key(owner: &str, repo: &str) -> anyhow::Result<ArtifactKey<SetupDismissal>> {
    let slug = Slug::new(&repo_storage_slug(owner, repo))?;
    Ok(ArtifactKey::<SetupDismissal>::new(
        Scope::Repo { repo: slug },
        (),
    )?)
}

pub fn load_setup_dismissal(
    owner: &str,
    repo: &str,
    store: &ArtifactStore,
) -> Option<SetupDismissal> {
    let key = dismissal_key(owner, repo).ok()?;
    match store.read(&key).ok()? {
        Loaded::Found(stored) if stored.value.repo == repo_name(owner, repo) => Some(stored.value),
        _ => None,
    }
}

pub fn setup_dismissal_present(owner: &str, repo: &str, store: &ArtifactStore) -> bool {
    dismissal_key(owner, repo).is_ok_and(|key| store.exists(&key))
}

pub fn record_setup_dismissal(
    owner: &str,
    repo: &str,
    store: &ArtifactStore,
) -> anyhow::Result<()> {
    let key = dismissal_key(owner, repo)?;
    let dismissal = SetupDismissal {
        repo: repo_name(owner, repo),
        dismissed_at: now_rfc3339(),
    };
    Ok(store.write_durable(&key, &dismissal)?)
}

pub fn clear_setup_dismissal(owner: &str, repo: &str, store: &ArtifactStore) -> anyhow::Result<()> {
    let key = dismissal_key(owner, repo)?;
    if store.exists(&key) {
        let guard = store.lock_scope(key.scope(), DEFAULT_LOCK_TIMEOUT)?;
        clear_setup_dismissal_locked(store, &guard, owner, repo)?;
    }
    Ok(())
}

pub(crate) fn clear_setup_dismissal_locked(
    store: &ArtifactStore,
    guard: &ScopeGuard,
    owner: &str,
    repo: &str,
) -> anyhow::Result<bool> {
    let key = dismissal_key(owner, repo)?;
    if !store.exists(&key) {
        return Ok(false);
    }
    store.delete_locked(guard, &key)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dismissal_is_kept_per_repo_until_it_is_cleared() {
        let dir = tempfile::tempdir().unwrap();
        let store = ArtifactStore::new(dir.path());
        assert!(load_setup_dismissal("acme", "widgets", &store).is_none());
        clear_setup_dismissal("acme", "widgets", &store).unwrap();

        record_setup_dismissal("Acme", "Widgets.git", &store).unwrap();
        assert!(load_setup_dismissal("acme", "widgets", &store).is_some());
        assert!(load_setup_dismissal("other", "widgets", &store).is_none());

        clear_setup_dismissal("acme", "widgets", &store).unwrap();
        assert!(load_setup_dismissal("acme", "widgets", &store).is_none());
    }

    #[test]
    fn a_marker_er_cannot_read_does_not_hide_the_offer() {
        let dir = tempfile::tempdir().unwrap();
        let store = ArtifactStore::new(dir.path());
        record_setup_dismissal("acme", "widgets", &store).unwrap();
        let path = store.path(&dismissal_key("acme", "widgets").unwrap());
        std::fs::write(&path, b"{ not json").unwrap();
        assert!(load_setup_dismissal("acme", "widgets", &store).is_none());

        record_setup_dismissal("acme", "widgets", &store).unwrap();
        assert!(load_setup_dismissal("acme", "widgets", &store).is_some());
    }
}
