use crate::layout::store;

pub fn cleanup_triage(er_dir: &str) -> Result<(), crate::StoreError> {
    let store = store();
    let scope = crate::Scope::dir(er_dir)?;
    let guard = store.lock_scope(&scope, crate::DEFAULT_LOCK_TIMEOUT)?;
    if let Ok(key) = crate::ArtifactKey::<er_core::triage::TriageReview>::new(scope, ()) {
        let _ = store.delete_locked(&guard, &key);
    }
    Ok(())
}

pub fn cleanup_review_artifacts(er_dir: &str) -> Result<(), crate::StoreError> {
    cleanup_sidecars(er_dir, true)
}

fn cleanup_sidecars(er_dir: &str, artifacts: bool) -> Result<(), crate::StoreError> {
    let store = store();
    let scope = crate::Scope::dir(er_dir)?;
    let guard = store.lock_scope(&scope, crate::DEFAULT_LOCK_TIMEOUT)?;
    delete_common_sidecars(&scope, &guard);
    if artifacts {
        unlink_linked_dirs(&store, &guard);
        delete_review_artifacts(&scope, &guard);
    }
    if let Ok(file) = crate::RelPath::new("summary.md") {
        let _ = store.delete_text_locked(&guard, &file);
    }
    if artifacts {
        if let Ok(file) = crate::RelPath::new("review-files.txt") {
            let _ = store.delete_text_locked(&guard, &file);
        }
        delete_raw_leftovers(&store, &guard);
    }
    Ok(())
}

fn delete_raw_leftovers(store: &crate::ArtifactStore, guard: &crate::ScopeGuard) {
    let experts = crate::RelPath::new("experts");
    if let Ok(entries) = experts.and_then(|dir| store.list_dir_locked(guard, &dir)) {
        for file in entries {
            if file.as_path().extension().is_some_and(|e| e == "json") {
                let _ = store.delete_text_locked(guard, &file);
            }
        }
    }
    if let Ok(scoped) = crate::RelPath::new("scoped") {
        let _ = store.remove_dir_locked(guard, &scoped);
    }
}

fn unlink_linked_dirs(store: &crate::ArtifactStore, guard: &crate::ScopeGuard) {
    for dir in ["experts", "scoped", "scoped/experts"] {
        if let Ok(path) = crate::RelPath::new(dir) {
            let _ = store.remove_link_locked(guard, &path);
        }
    }
}

fn delete_common_sidecars(scope: &crate::Scope, guard: &crate::ScopeGuard) {
    let store = store();
    if let Ok(key) = crate::ArtifactKey::<er_core::review::ErReview>::new(scope.clone(), ()) {
        let _ = store.delete_locked(guard, &key);
    }
    if let Ok(key) = crate::ArtifactKey::<er_core::checklist::ErOrder>::new(scope.clone(), ()) {
        let _ = store.delete_locked(guard, &key);
    }
    if let Ok(key) = crate::ArtifactKey::<er_core::checklist::ErChecklist>::new(scope.clone(), ()) {
        let _ = store.delete_locked(guard, &key);
    }
}

fn delete_review_artifacts(scope: &crate::Scope, guard: &crate::ScopeGuard) {
    let store = store();
    if let Ok(key) =
        crate::ArtifactKey::<er_core::professor::ProfessorReview>::new(scope.clone(), ())
    {
        let _ = store.delete_locked(guard, &key);
    }
    if let Ok(slots) = store.list::<er_core::experts::ExpertReview>(scope) {
        for slot in slots {
            if let Ok(key) =
                crate::ArtifactKey::<er_core::experts::ExpertReview>::new(scope.clone(), slot)
            {
                let _ = store.delete_locked(guard, &key);
            }
        }
    }
    if let Ok(key) =
        crate::ArtifactKey::<er_core::validation::ValidationReview>::new(scope.clone(), ())
    {
        let _ = store.delete_locked(guard, &key);
    }
    if let Ok(key) = crate::ArtifactKey::<er_core::scoped::ScopedReview>::new(scope.clone(), ()) {
        let _ = store.delete_locked(guard, &key);
    }
    if let Ok(key) =
        crate::ArtifactKey::<er_core::scoped::ScopedProfessorReview>::new(scope.clone(), ())
    {
        let _ = store.delete_locked(guard, &key);
    }
    if let Ok(slots) = store.list::<er_core::scoped::ScopedExpertReview>(scope) {
        for slot in slots {
            if let Ok(key) =
                crate::ArtifactKey::<er_core::scoped::ScopedExpertReview>::new(scope.clone(), slot)
            {
                let _ = store.delete_locked(guard, &key);
            }
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn a_linked_expert_directory_is_unlinked_and_never_walked() {
        let dir = tempfile::tempdir().unwrap();
        crate::root::with_test_storage_root(dir.path(), || {
            let (bucket, outside) = (dir.path().join("bucket"), dir.path().join("outside"));
            let (experts, scoped) = (outside.join("experts"), outside.join("scoped"));
            for at in [&bucket.join("scoped"), &experts, &scoped] {
                std::fs::create_dir_all(at).unwrap();
            }
            for file in [
                experts.join("sec.json"),
                experts.join("keep.json"),
                scoped.join("sec.json"),
            ] {
                std::fs::write(file, "{}").unwrap();
            }
            std::os::unix::fs::symlink(&experts, bucket.join("experts")).unwrap();
            std::os::unix::fs::symlink(&scoped, bucket.join("scoped/experts")).unwrap();

            cleanup_review_artifacts(bucket.to_str().unwrap()).unwrap();

            for kept in ["experts/sec.json", "experts/keep.json", "scoped/sec.json"] {
                assert!(
                    outside.join(kept).exists(),
                    "{kept} outside the bucket was deleted"
                );
            }
            assert!(std::fs::symlink_metadata(bucket.join("experts")).is_err());
            assert!(!bucket.join("scoped").exists());
        });
    }

    #[test]
    fn the_full_cleanup_removes_the_leftover_snapshots_and_the_scoped_directory() {
        let dir = tempfile::tempdir().unwrap();
        crate::root::with_test_storage_root(dir.path(), || {
            let bucket = dir.path().join("bucket");
            for at in [bucket.join("experts"), bucket.join("scoped/old")] {
                std::fs::create_dir_all(at).unwrap();
            }
            for file in [
                "experts/sec.prev.json",
                "experts/notes.txt",
                "scoped/old/kind.json",
            ] {
                std::fs::write(bucket.join(file), "{}").unwrap();
            }

            cleanup_review_artifacts(bucket.to_str().unwrap()).unwrap();

            assert!(!bucket.join("experts/sec.prev.json").exists());
            assert!(bucket.join("experts/notes.txt").exists());
            assert!(!bucket.join("scoped").exists());
        });
    }

    #[test]
    fn a_linked_scoped_directory_is_unlinked_and_never_walked() {
        let dir = tempfile::tempdir().unwrap();
        crate::root::with_test_storage_root(dir.path(), || {
            let (bucket, outside) = (dir.path().join("bucket"), dir.path().join("outside"));
            std::fs::create_dir_all(&bucket).unwrap();
            std::fs::create_dir_all(outside.join("experts")).unwrap();
            std::fs::write(outside.join("experts/sec.json"), "{}").unwrap();
            std::os::unix::fs::symlink(&outside, bucket.join("scoped")).unwrap();

            cleanup_review_artifacts(bucket.to_str().unwrap()).unwrap();

            assert!(
                outside.join("experts/sec.json").exists(),
                "experts/sec.json outside the bucket was deleted"
            );
            assert!(std::fs::symlink_metadata(bucket.join("scoped")).is_err());
        });
    }
}
