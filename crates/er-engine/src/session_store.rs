//! The single writer for `session.json` and `reviewed.json`.
//!
//! Both are `Enveloped` artifacts; every read and write goes through
//! [`er_store::ArtifactStore`]. An unreadable or absent file reads as empty,
//! matching the pre-store behaviour.

use std::collections::HashMap;

use er_store::{
    Artifact, ArtifactKey, ArtifactStore, Loaded, Registry, Scope, StoreError, Unreadable,
    DEFAULT_LOCK_TIMEOUT,
};

pub use er_core::session::{ReviewedFiles, SessionState};

/// Register the session and reviewed kinds.
pub fn register(registry: &mut Registry) -> Result<(), StoreError> {
    registry.register::<SessionState>()?;
    registry.register::<ReviewedFiles>()?;
    Ok(())
}

pub(crate) fn key<T: Artifact<Slot = ()>>(scope: &Scope) -> Result<ArtifactKey<T>, StoreError> {
    ArtifactKey::<T>::new(scope.clone(), ())
}

/// The stored session, or `None` when it is absent or unreadable.
pub fn load_session(store: &ArtifactStore, scope: &Scope) -> Option<SessionState> {
    match store.read(&key::<SessionState>(scope).ok()?).ok()? {
        Loaded::Found(stored) => Some(stored.value),
        _ => None,
    }
}

pub fn save_session(
    store: &ArtifactStore,
    scope: &Scope,
    session: &SessionState,
) -> Result<(), StoreError> {
    store.write(&key(scope)?, session)
}

/// The reviewed marks. An absent or unreadable file is an empty map.
pub fn load_reviewed(
    store: &ArtifactStore,
    scope: &Scope,
) -> Result<HashMap<String, String>, StoreError> {
    match store.read(&key::<ReviewedFiles>(scope)?)? {
        Loaded::Found(stored) => Ok(stored.value.files),
        _ => Ok(HashMap::new()),
    }
}

/// Save the reviewed marks; an empty map deletes the file.
///
/// Deleting takes the lock and runs the same newer-version check as a write,
/// so an unmark cannot erase a file a newer build wrote.
pub fn save_reviewed(
    store: &ArtifactStore,
    scope: &Scope,
    files: &HashMap<String, String>,
) -> Result<(), StoreError> {
    let guard = store.lock_scope(scope, DEFAULT_LOCK_TIMEOUT)?;
    save_reviewed_locked(store, &guard, scope, files)
}

/// Reads the reviewed marks, runs `change` on them and saves them under one
/// hold of the scope lock, so a write running beside it cannot read the old
/// marks and save over this one. `change` answers how many marks it changed;
/// with none changed nothing is saved. Answers that count and the marks.
pub fn update_reviewed(
    store: &ArtifactStore,
    scope: &Scope,
    change: impl FnOnce(&mut HashMap<String, String>) -> usize,
) -> Result<(usize, HashMap<String, String>), StoreError> {
    let guard = store.lock_scope(scope, DEFAULT_LOCK_TIMEOUT)?;
    let mut files = load_reviewed(store, scope)?;
    let changed = change(&mut files);
    if changed > 0 {
        save_reviewed_locked(store, &guard, scope, &files)?;
    }
    Ok((changed, files))
}

fn save_reviewed_locked(
    store: &ArtifactStore,
    guard: &er_store::ScopeGuard,
    scope: &Scope,
    files: &HashMap<String, String>,
) -> Result<(), StoreError> {
    let key = key::<ReviewedFiles>(scope)?;
    if files.is_empty() {
        if let Loaded::Unreadable(Unreadable::NewerVersion { found }) = store.read(&key)? {
            return Err(StoreError::NewerVersion {
                path: store.path(&key),
                found,
                expected: ReviewedFiles::VERSION,
            });
        }
        return store.delete_locked(guard, &key);
    }
    store.write_locked(
        guard,
        &key,
        &ReviewedFiles {
            files: files.clone(),
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn store_and_scope(tmp: &TempDir) -> (ArtifactStore, Scope) {
        (
            ArtifactStore::new(tmp.path()),
            Scope::dir(tmp.path()).unwrap(),
        )
    }

    fn reviewed_path(store: &ArtifactStore, scope: &Scope) -> std::path::PathBuf {
        store.path(&key::<ReviewedFiles>(scope).unwrap())
    }

    #[test]
    fn reviewed_round_trips_through_an_envelope() {
        let tmp = TempDir::new().unwrap();
        let (store, scope) = store_and_scope(&tmp);
        let files = HashMap::from([
            ("a.rs".to_string(), "hash-a".to_string()),
            ("b.rs".to_string(), "hash-b".to_string()),
        ]);
        save_reviewed(&store, &scope, &files).unwrap();

        let raw = std::fs::read_to_string(reviewed_path(&store, &scope)).unwrap();
        let document: serde_json::Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(document["kind"], "reviewed");
        assert_eq!(document["payload"]["files"]["a.rs"], "hash-a");
        assert_eq!(document["payload"]["files"]["b.rs"], "hash-b");

        assert_eq!(load_reviewed(&store, &scope).unwrap(), files);
    }

    #[test]
    fn saving_an_empty_reviewed_map_removes_the_file() {
        let tmp = TempDir::new().unwrap();
        let (store, scope) = store_and_scope(&tmp);
        let files = HashMap::from([("a.rs".to_string(), "hash-a".to_string())]);
        save_reviewed(&store, &scope, &files).unwrap();
        assert!(reviewed_path(&store, &scope).is_file());

        save_reviewed(&store, &scope, &HashMap::new()).unwrap();
        assert!(!reviewed_path(&store, &scope).exists());
        assert!(load_reviewed(&store, &scope).unwrap().is_empty());
    }

    #[test]
    fn an_empty_hash_entry_survives_a_round_trip() {
        let tmp = TempDir::new().unwrap();
        let (store, scope) = store_and_scope(&tmp);
        let files = HashMap::from([("a.rs".to_string(), String::new())]);
        save_reviewed(&store, &scope, &files).unwrap();
        assert_eq!(
            load_reviewed(&store, &scope).unwrap(),
            HashMap::from([("a.rs".to_string(), String::new())])
        );
    }

    #[test]
    fn unmarking_refuses_a_newer_reviewed_file() {
        let tmp = TempDir::new().unwrap();
        let (store, scope) = store_and_scope(&tmp);
        let path = reviewed_path(&store, &scope);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let newer = r#"{"kind":"reviewed","version":99,"payload":{"files":{"a.rs":"hash-a"}}}"#;
        std::fs::write(&path, newer).unwrap();

        let error = save_reviewed(&store, &scope, &HashMap::new()).unwrap_err();
        assert!(matches!(error, StoreError::NewerVersion { found: 99, .. }));
        assert_eq!(std::fs::read_to_string(path).unwrap(), newer);
    }

    #[test]
    fn a_session_with_an_unknown_version_is_ignored() {
        let tmp = TempDir::new().unwrap();
        let (store, scope) = store_and_scope(&tmp);
        let path = store.path(&key::<SessionState>(&scope).unwrap());
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(
            path,
            r#"{"kind":"session","version":99,"payload":{"diff_hash":"hash"}}"#,
        )
        .unwrap();
        assert!(load_session(&store, &scope).is_none());
    }
    /// Every other field has a serde default.
    fn a_session(fields: serde_json::Value) -> SessionState {
        serde_json::from_value(fields).unwrap()
    }

    #[test]
    fn a_newer_session_is_not_overwritten() {
        let tmp = TempDir::new().unwrap();
        let (store, scope) = store_and_scope(&tmp);
        let path = store.path(&key::<SessionState>(&scope).unwrap());
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let newer = r#"{"kind":"session","version":99,"payload":{"diff_hash":"hash"}}"#;
        std::fs::write(&path, newer).unwrap();

        let error = save_session(
            &store,
            &scope,
            &a_session(serde_json::json!({"diff_hash": "hash"})),
        )
        .unwrap_err();
        assert!(matches!(error, StoreError::NewerVersion { found: 99, .. }));
        assert!(load_session(&store, &scope).is_none());
        assert_eq!(std::fs::read_to_string(path).unwrap(), newer);
    }

    #[test]
    fn saving_a_session_takes_the_scope_lock() {
        let tmp = TempDir::new().unwrap();
        let (store, scope) = store_and_scope(&tmp);
        let guard = store.lock_scope(&scope, DEFAULT_LOCK_TIMEOUT).unwrap();
        let error = save_session(
            &store,
            &scope,
            &a_session(serde_json::json!({"diff_hash": "hash"})),
        )
        .unwrap_err();
        assert!(matches!(error, StoreError::AlreadyLocked { .. }));
        drop(guard);
    }

    /// Restoring only onto the same diff is the TUI's check
    /// (`er-tui` `service/loop_tests.rs`); the store keeps the hash it was given.
    #[test]
    fn a_session_round_trips_through_the_store() {
        let tmp = TempDir::new().unwrap();
        let (store, scope) = store_and_scope(&tmp);
        let session = a_session(serde_json::json!({"diff_hash": "hash-a", "selected_file": 3}));
        save_session(&store, &scope, &session).unwrap();

        let loaded = load_session(&store, &scope).expect("the saved session");
        assert_eq!(loaded.diff_hash, "hash-a");
        assert_eq!(loaded.selected_file, 3);
    }
}
