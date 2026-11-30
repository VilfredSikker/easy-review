//! Clearing what no kind names below a scope: a leftover snapshot, a
//! directory an older kind left behind, a link that points out of the
//! bucket. Each call runs under the caller's scope lock and resolves below the
//! guard's directory, refusing a link on the way, so a cleanup never lists or
//! deletes through a link out of the bucket.

use crate::error::StoreError;
use crate::key::RelPath;
use crate::lock::ScopeGuard;
use crate::recovery::checked_below;
use crate::store::ArtifactStore;

impl ArtifactStore {
    /// The entries directly in `dir`, as paths below the scope. A missing
    /// directory has none, and an entry whose name no `RelPath` takes is
    /// skipped, so one odd name does not hide the rest from a cleanup.
    pub fn list_dir_locked(
        &self,
        guard: &ScopeGuard,
        dir: &RelPath,
    ) -> Result<Vec<RelPath>, StoreError> {
        let path = checked_below(guard.scope_dir(), dir.as_path())?;
        let entries = match std::fs::read_dir(&path) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(error.into()),
        };
        let mut found = Vec::new();
        for entry in entries {
            if let Ok(file) = RelPath::new(dir.as_path().join(entry?.file_name())) {
                found.push(file);
            }
        }
        Ok(found)
    }

    /// Remove `dir` and everything below it. A missing directory is not an
    /// error, so a cleanup can run on a bucket that never had one.
    pub fn remove_dir_locked(&self, guard: &ScopeGuard, dir: &RelPath) -> Result<(), StoreError> {
        let path = checked_below(guard.scope_dir(), dir.as_path())?;
        match std::fs::remove_dir_all(&path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error.into()),
        }
    }

    /// Remove `path` when it is a link, and never what it points at. Answers
    /// whether a link was removed; a real file or directory stays.
    pub fn remove_link_locked(
        &self,
        guard: &ScopeGuard,
        path: &RelPath,
    ) -> Result<bool, StoreError> {
        let (Some(parent), Some(name)) = (path.as_path().parent(), path.as_path().file_name())
        else {
            return Ok(false);
        };
        let link = checked_below(guard.scope_dir(), parent)?.join(name);
        match std::fs::symlink_metadata(&link) {
            Ok(metadata) if metadata.file_type().is_symlink() => {
                std::fs::remove_file(&link)?;
                Ok(true)
            }
            Ok(_) => Ok(false),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(error) => Err(error.into()),
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::os::unix::fs::symlink;

    use tempfile::TempDir;

    use crate::key::{RelPath, Scope};
    use crate::lock::DEFAULT_LOCK_TIMEOUT;
    use crate::store::ArtifactStore;

    fn rel(path: &str) -> RelPath {
        RelPath::new(path).unwrap_or_else(|error| panic!("test path {path}: {error}"))
    }

    /// A bucket and a directory beside it that a link in the bucket points at.
    fn bucket_and_outside() -> (TempDir, std::path::PathBuf, std::path::PathBuf) {
        let staged = || -> std::io::Result<_> {
            let root = TempDir::new()?;
            let (bucket, outside) = (root.path().join("bucket"), root.path().join("outside"));
            std::fs::create_dir_all(&bucket)?;
            std::fs::create_dir_all(&outside)?;
            std::fs::write(outside.join("keep.json"), "{}")?;
            Ok((root, bucket, outside))
        };
        staged().unwrap_or_else(|error| panic!("test bucket: {error}"))
    }

    #[test]
    fn a_listing_names_each_entry_and_never_reads_through_a_link() {
        let (_root, bucket, outside) = bucket_and_outside();
        std::fs::create_dir_all(bucket.join("experts")).unwrap();
        std::fs::write(bucket.join("experts/a.prev.json"), "{}").unwrap();
        std::fs::write(bucket.join("experts/odd\\name.json"), "{}").unwrap();
        symlink(&outside, bucket.join("linked")).unwrap();
        let store = ArtifactStore::new(&bucket);
        let guard = store
            .lock_scope(&Scope::dir(&bucket).unwrap(), DEFAULT_LOCK_TIMEOUT)
            .unwrap();

        let listed = store.list_dir_locked(&guard, &rel("experts")).unwrap();
        assert_eq!(listed, [rel("experts/a.prev.json")]);
        assert!(store
            .list_dir_locked(&guard, &rel("missing"))
            .unwrap()
            .is_empty());
        assert!(store.list_dir_locked(&guard, &rel("linked")).is_err());
    }

    #[test]
    fn a_removed_directory_takes_its_tree_and_a_linked_one_is_refused() {
        let (_root, bucket, outside) = bucket_and_outside();
        std::fs::create_dir_all(bucket.join("scoped/experts")).unwrap();
        std::fs::write(bucket.join("scoped/experts/sec.json"), "{}").unwrap();
        symlink(&outside, bucket.join("linked")).unwrap();
        let store = ArtifactStore::new(&bucket);
        let guard = store
            .lock_scope(&Scope::dir(&bucket).unwrap(), DEFAULT_LOCK_TIMEOUT)
            .unwrap();

        store.remove_dir_locked(&guard, &rel("scoped")).unwrap();
        assert!(!bucket.join("scoped").exists());
        store.remove_dir_locked(&guard, &rel("scoped")).unwrap();
        assert!(store.remove_dir_locked(&guard, &rel("linked")).is_err());
        assert!(outside.join("keep.json").exists());
    }

    #[test]
    fn only_a_link_is_unlinked_and_its_target_stays() {
        let (_root, bucket, outside) = bucket_and_outside();
        std::fs::create_dir_all(bucket.join("experts")).unwrap();
        symlink(&outside, bucket.join("linked")).unwrap();
        let store = ArtifactStore::new(&bucket);
        let guard = store
            .lock_scope(&Scope::dir(&bucket).unwrap(), DEFAULT_LOCK_TIMEOUT)
            .unwrap();

        assert!(store.remove_link_locked(&guard, &rel("linked")).unwrap());
        assert!(std::fs::symlink_metadata(bucket.join("linked")).is_err());
        assert!(outside.join("keep.json").exists());
        assert!(!store.remove_link_locked(&guard, &rel("experts")).unwrap());
        assert!(bucket.join("experts").is_dir());
        assert!(!store.remove_link_locked(&guard, &rel("missing")).unwrap());
    }

    #[test]
    fn a_link_below_a_linked_parent_is_refused_and_stays() {
        let (_root, bucket, outside) = bucket_and_outside();
        symlink(outside.join("keep.json"), outside.join("back")).unwrap();
        symlink(&outside, bucket.join("linkdir")).unwrap();
        let store = ArtifactStore::new(&bucket);
        let guard = store
            .lock_scope(&Scope::dir(&bucket).unwrap(), DEFAULT_LOCK_TIMEOUT)
            .unwrap();

        assert!(store
            .remove_link_locked(&guard, &rel("linkdir/back"))
            .is_err());
        assert!(std::fs::symlink_metadata(outside.join("back"))
            .unwrap()
            .file_type()
            .is_symlink());
    }
}
