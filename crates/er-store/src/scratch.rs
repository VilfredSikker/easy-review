use std::io;
use std::path::{Component, Path, PathBuf};

use crate::error::StoreError;
use crate::key::{ExpertId, RelPath, Scope};
use crate::recovery::checked_below;
use crate::store::ArtifactStore;

const SCRATCH_FILES: [&str; 7] = [
    "review-files.txt",
    "diff-tmp",
    "diff-annotated",
    ".diff-tmp.sha256",
    ".diff-annotated.sha256",
    "change-facts.md",
    "review-md.md",
];

const PREV_FILES: [&str; 2] = ["review.prev.json", "professor.prev.json"];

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
        if !is_scratch(file) {
            return Err(refused(file));
        }
        let path = self.scratch_path(scope, file)?;
        crate::atomic::write_atomic(&path, text.as_bytes())
    }

    pub fn read_scratch(&self, scope: &Scope, file: &RelPath) -> io::Result<String> {
        let path = self.listed_path(scope, file)?;
        std::fs::read_to_string(path)
    }

    pub fn scratch_len(&self, scope: &Scope, file: &RelPath) -> io::Result<u64> {
        let path = self.listed_path(scope, file)?;
        std::fs::metadata(path).map(|metadata| metadata.len())
    }

    pub fn remove_scratch(&self, scope: &Scope, file: &RelPath) -> io::Result<()> {
        let path = self.listed_path(scope, file)?;
        match std::fs::remove_file(path) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            other => other,
        }
    }

    fn listed_path(&self, scope: &Scope, file: &RelPath) -> io::Result<PathBuf> {
        if !is_scratch(file) && !is_previous_overlay(file) {
            return Err(refused(file));
        }
        self.scratch_path(scope, file)
    }

    fn scratch_path(&self, scope: &Scope, file: &RelPath) -> io::Result<PathBuf> {
        let bucket = self.bucket_below_root(scope).map_err(into_io)?;
        checked_below(&bucket, file.as_path()).map_err(into_io)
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

pub fn bucket_dir(er_dir: &str, below: Option<&Path>) -> io::Result<()> {
    let store = crate::layout::store();
    let scope = Scope::dir(er_dir).map_err(io::Error::other)?;
    match below {
        None => store.create_bucket_dir(&scope),
        Some(dir) => {
            let dir = RelPath::new(dir).map_err(io::Error::other)?;
            store.create_scratch_dir(&scope, &dir)
        }
    }
}

fn is_scratch(file: &RelPath) -> bool {
    SCRATCH_FILES
        .iter()
        .any(|name| file.as_path() == Path::new(name))
}

fn is_previous_overlay(file: &RelPath) -> bool {
    if PREV_FILES
        .iter()
        .any(|name| file.as_path() == Path::new(name))
    {
        return true;
    }
    let mut parts = file.as_path().components();
    match (parts.next(), parts.next(), parts.next()) {
        (Some(Component::Normal(dir)), Some(Component::Normal(name)), None) => {
            dir == "experts"
                && name
                    .to_str()
                    .and_then(|name| name.strip_suffix(".prev.json"))
                    .is_some_and(|id| ExpertId::new(id).is_ok())
        }
        _ => false,
    }
}

fn refused(file: &RelPath) -> io::Error {
    into_io(StoreError::InvalidPath {
        value: file.as_path().display().to_string(),
    })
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
        for name in super::SCRATCH_FILES
            .into_iter()
            .chain(super::PREV_FILES)
            .chain(["experts/security.prev.json"])
        {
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

    #[test]
    fn scratch_reads_measures_and_removes_only_listed_names() {
        let at = layout();
        let store = ArtifactStore::new(&at.root);
        let bucket = scope(&at.bucket);
        store.create_bucket_dir(&bucket).unwrap();

        store
            .write_scratch(&bucket, &rel("diff-tmp"), "raw")
            .unwrap();
        assert_eq!(
            store.read_scratch(&bucket, &rel("diff-tmp")).unwrap(),
            "raw"
        );
        assert_eq!(store.scratch_len(&bucket, &rel("diff-tmp")).unwrap(), 3);
        store.remove_scratch(&bucket, &rel("diff-tmp")).unwrap();
        assert!(!at.bucket.join("diff-tmp").exists());
        store.remove_scratch(&bucket, &rel("diff-tmp")).unwrap();
        assert_eq!(
            store
                .read_scratch(&bucket, &rel("diff-tmp"))
                .unwrap_err()
                .kind(),
            std::io::ErrorKind::NotFound
        );

        std::fs::write(at.bucket.join("review.json"), "held").unwrap();
        assert!(store.read_scratch(&bucket, &rel("review.json")).is_err());
        assert!(store.scratch_len(&bucket, &rel("review.json")).is_err());
        assert!(store.remove_scratch(&bucket, &rel("review.json")).is_err());
        assert!(at.bucket.join("review.json").exists());
    }

    #[test]
    fn a_previous_overlay_is_removed_by_its_exact_name_only() {
        let at = layout();
        let store = ArtifactStore::new(&at.root);
        let bucket = scope(&at.bucket);
        store.create_bucket_dir(&bucket).unwrap();

        for name in [
            "review.prev.json",
            "professor.prev.json",
            "experts/security.prev.json",
        ] {
            let path = at.bucket.join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, "{}").unwrap();
            assert!(store.write_scratch(&bucket, &rel(name), "x").is_err());
            store.remove_scratch(&bucket, &rel(name)).unwrap();
            assert!(!path.exists(), "{name}");
        }

        for name in [
            "questions.prev.json",
            "notes.prev.json",
            "x.prev.json",
            "experts/Bad Id.prev.json",
            "experts/a/b.prev.json",
            "scoped/review.prev.json",
            "experts/security.json",
        ] {
            let path = at.bucket.join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, "held").unwrap();
            assert!(store.remove_scratch(&bucket, &rel(name)).is_err(), "{name}");
            assert_eq!(std::fs::read_to_string(&path).unwrap(), "held");
        }
    }

    #[test]
    fn a_scratch_read_never_follows_a_link() {
        let at = layout();
        let store = ArtifactStore::new(&at.root);
        let bucket = scope(&at.bucket);
        store.create_bucket_dir(&bucket).unwrap();
        std::fs::write(at.outside.join("diff-tmp"), "outside").unwrap();
        symlink(at.outside.join("diff-tmp"), at.bucket.join("diff-tmp")).unwrap();

        assert!(store.read_scratch(&bucket, &rel("diff-tmp")).is_err());
        assert!(store.scratch_len(&bucket, &rel("diff-tmp")).is_err());
        assert!(store.remove_scratch(&bucket, &rel("diff-tmp")).is_err());
        assert!(at.outside.join("diff-tmp").exists());
    }
}
