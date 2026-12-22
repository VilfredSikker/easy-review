use er_core::clock::now_rfc3339;
use er_core::setup_dismissal::SetupDismissal;
use er_core::slug::{repo_name, repo_storage_slug};

use crate::{ArtifactKey, ArtifactStore, Loaded, Scope, Slug};

fn dismissal_key(owner: &str, repo: &str) -> anyhow::Result<ArtifactKey<SetupDismissal>> {
    let slug = Slug::new(&repo_storage_slug(owner, repo))?;
    Ok(ArtifactKey::<SetupDismissal>::new(
        Scope::Repo { repo: slug },
        (),
    )?)
}

pub fn setup_dismissed(owner: &str, repo: &str, store: &ArtifactStore) -> bool {
    let Ok(key) = dismissal_key(owner, repo) else {
        return false;
    };
    matches!(
        store.read(&key),
        Ok(Loaded::Found(stored)) if stored.value.repo == repo_name(owner, repo)
    )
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
        store.delete(&key)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dismissal_is_kept_per_repo_until_it_is_cleared() {
        let dir = tempfile::tempdir().unwrap();
        let store = ArtifactStore::new(dir.path());
        assert!(!setup_dismissed("acme", "widgets", &store));
        clear_setup_dismissal("acme", "widgets", &store).unwrap();

        record_setup_dismissal("Acme", "Widgets.git", &store).unwrap();
        assert!(setup_dismissed("acme", "widgets", &store));
        assert!(!setup_dismissed("other", "widgets", &store));

        clear_setup_dismissal("acme", "widgets", &store).unwrap();
        assert!(!setup_dismissed("acme", "widgets", &store));
    }

    #[test]
    fn a_marker_er_cannot_read_does_not_hide_the_offer() {
        let dir = tempfile::tempdir().unwrap();
        let store = ArtifactStore::new(dir.path());
        record_setup_dismissal("acme", "widgets", &store).unwrap();
        let path = store.path(&dismissal_key("acme", "widgets").unwrap());
        std::fs::write(&path, b"{ not json").unwrap();
        assert!(!setup_dismissed("acme", "widgets", &store));

        record_setup_dismissal("acme", "widgets", &store).unwrap();
        assert!(setup_dismissed("acme", "widgets", &store));
    }
}
