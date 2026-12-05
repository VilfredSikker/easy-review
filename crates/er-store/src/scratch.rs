use std::io;
use std::path::{Path, PathBuf};

use crate::error::StoreError;
use crate::key::{RelPath, Scope};
use crate::recovery::checked_below;
use crate::store::ArtifactStore;

const SCRATCH_FILES: [&str; 1] = ["review-files.txt"];

impl ArtifactStore {
    pub fn create_bucket_dir(&self, scope: &Scope) -> io::Result<()> {
        let bucket = self.bucket_below_root(scope).map_err(into_io)?;
        std::fs::create_dir_all(bucket)
    }

    pub fn create_scratch_dir(&self, scope: &Scope, dir: &RelPath) -> io::Result<()> {
        let bucket = self.bucket_below_root(scope).map_err(into_io)?;
        let path = checked_below(&bucket, dir.as_path()).map_err(into_io)?;
        std::fs::create_dir_all(path)
    }

    pub fn write_scratch(&self, scope: &Scope, file: &RelPath, text: &str) -> io::Result<()> {
        if !SCRATCH_FILES
            .iter()
            .any(|name| file.as_path() == Path::new(name))
        {
            return Err(into_io(StoreError::InvalidPath {
                value: file.as_path().display().to_string(),
            }));
        }
        let bucket = self.bucket_below_root(scope).map_err(into_io)?;
        let path = checked_below(&bucket, file.as_path()).map_err(into_io)?;
        crate::atomic::write_atomic(&path, text.as_bytes())
    }

    fn bucket_below_root(&self, scope: &Scope) -> Result<PathBuf, StoreError> {
        let bucket = self.scope_dir(scope);
        let raw = self.root();
        let canonical = match std::fs::canonicalize(raw) {
            Ok(root) => root,
            Err(error) if error.kind() == io::ErrorKind::NotFound => raw.to_path_buf(),
            Err(error) => return Err(error.into()),
        };
        let (root, below) = match bucket.strip_prefix(&canonical) {
            Ok(below) => (canonical.as_path(), below),
            Err(_) => (
                raw,
                bucket
                    .strip_prefix(raw)
                    .map_err(|_| StoreError::InvalidPath {
                        value: bucket.display().to_string(),
                    })?,
            ),
        };
        checked_below(root, RelPath::new(below)?.as_path())
    }
}

fn into_io(error: StoreError) -> io::Error {
    match error {
        StoreError::Io(error) => error,
        other => io::Error::other(other),
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::os::unix::fs::symlink;
    use std::path::{Path, PathBuf};

    use tempfile::TempDir;

    use crate::key::{RelPath, Scope};
    use crate::store::ArtifactStore;

    fn rel(path: &str) -> RelPath {
        RelPath::new(path).unwrap_or_else(|error| panic!("test path {path}: {error}"))
    }

    fn scope(dir: &Path) -> Scope {
        Scope::dir(dir).unwrap_or_else(|error| panic!("test scope {}: {error}", dir.display()))
    }

    struct Layout {
        _temp: TempDir,
        root: PathBuf,
        bucket: PathBuf,
        outside: PathBuf,
    }

    fn layout() -> Layout {
        let staged = || -> std::io::Result<Layout> {
            let temp = TempDir::new()?;
            let base = std::fs::canonicalize(temp.path())?;
            let (root, outside) = (base.join("root"), base.join("outside"));
            std::fs::create_dir_all(&root)?;
            std::fs::create_dir_all(&outside)?;
            let bucket = root.join("repos/r/prs/pr-1");
            Ok(Layout {
                _temp: temp,
                root,
                bucket,
                outside,
            })
        };
        staged().unwrap_or_else(|error| panic!("test layout: {error}"))
    }

    #[test]
    fn a_bucket_is_made_below_the_root_and_one_past_it_is_refused() {
        let at = layout();
        let store = ArtifactStore::new(&at.root);

        store.create_bucket_dir(&scope(&at.bucket)).unwrap();
        assert!(at.bucket.is_dir());

        let past = at.outside.join("bucket");
        assert!(store.create_bucket_dir(&scope(&past)).is_err());
        assert!(!past.exists());
    }

    #[test]
    fn a_bucket_through_a_link_below_the_root_is_refused() {
        let at = layout();
        symlink(&at.outside, at.root.join("repos")).unwrap();
        let store = ArtifactStore::new(&at.root);

        assert!(store.create_bucket_dir(&scope(&at.bucket)).is_err());
        assert!(!at.outside.join("r").exists());
    }

    #[test]
    fn a_scratch_dir_is_made_below_the_bucket_and_never_through_a_link() {
        let at = layout();
        let store = ArtifactStore::new(&at.root);
        store.create_bucket_dir(&scope(&at.bucket)).unwrap();
        symlink(&at.outside, at.bucket.join("linked")).unwrap();

        store
            .create_scratch_dir(&scope(&at.bucket), &rel("scoped/experts"))
            .unwrap();
        assert!(at.bucket.join("scoped/experts").is_dir());
        assert!(store
            .create_scratch_dir(&scope(&at.bucket), &rel("linked/diagrams"))
            .is_err());
        assert!(!at.outside.join("diagrams").exists());
        assert!(store
            .create_scratch_dir(&scope(&at.outside), &rel("diagrams"))
            .is_err());
        assert!(!at.outside.join("diagrams").exists());
    }

    #[test]
    fn scratch_is_written_below_the_bucket_and_never_through_a_link() {
        let at = layout();
        let store = ArtifactStore::new(&at.root);
        store.create_bucket_dir(&scope(&at.bucket)).unwrap();
        symlink(&at.outside, at.bucket.join("linked")).unwrap();

        store
            .write_scratch(&scope(&at.bucket), &rel("review-files.txt"), "a.rs\n")
            .unwrap();
        assert_eq!(
            std::fs::read_to_string(at.bucket.join("review-files.txt")).unwrap(),
            "a.rs\n"
        );
        std::fs::remove_file(at.bucket.join("review-files.txt")).unwrap();
        symlink(
            at.outside.join("review-files.txt"),
            at.bucket.join("review-files.txt"),
        )
        .unwrap();
        assert!(store
            .write_scratch(&scope(&at.bucket), &rel("review-files.txt"), "x")
            .is_err());
        assert!(!at.outside.join("review-files.txt").exists());
        assert!(store
            .write_scratch(&scope(&at.outside), &rel("review-files.txt"), "x")
            .is_err());
        assert!(!at.outside.join("review-files.txt").exists());
    }

    #[test]
    fn scratch_never_takes_a_lock_file_or_a_file_other_code_owns() {
        let at = layout();
        let store = ArtifactStore::new(&at.root);
        store.create_bucket_dir(&scope(&at.bucket)).unwrap();

        for name in [
            ".lock",
            ".lease",
            "ui-annotations.json",
            "finding-promotions.json",
            "browser-annotations.json",
            "snapshots/x",
            "flow-backups/x",
            "arena/x",
            "linked/review-files.txt",
        ] {
            let path = at.bucket.join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, "held").unwrap();
            assert!(store
                .write_scratch(&scope(&at.bucket), &rel(name), "x")
                .is_err());
            assert_eq!(std::fs::read_to_string(&path).unwrap(), "held");
        }
    }

    #[test]
    fn every_scratch_name_stays_outside_the_registry_scan() {
        let ignored = crate::ignore_patterns();
        for name in super::SCRATCH_FILES {
            assert!(ignored
                .iter()
                .any(|pattern| pattern.matches_ignore(Path::new(name))));
        }
    }

    #[test]
    fn scratch_never_takes_a_name_an_artifact_uses() {
        let at = layout();
        let store = ArtifactStore::new(&at.root);
        store.create_bucket_dir(&scope(&at.bucket)).unwrap();

        for name in ["review.json", "experts/security.json", "diagrams/flow.json"] {
            assert!(store
                .write_scratch(&scope(&at.bucket), &rel(name), "{}")
                .is_err());
            assert!(!at.bucket.join(name).exists());
        }
    }

    #[test]
    fn a_failed_mkdir_reads_as_the_os_error() {
        let at = layout();
        let store = ArtifactStore::new(&at.root);
        store.create_bucket_dir(&scope(&at.bucket)).unwrap();
        std::fs::write(at.bucket.join("diagrams"), "").unwrap();

        let ours = store
            .create_scratch_dir(&scope(&at.bucket), &rel("diagrams/x"))
            .unwrap_err();
        let os = std::fs::create_dir_all(at.bucket.join("diagrams/x")).unwrap_err();
        assert_eq!(ours.to_string(), os.to_string());
    }
}
