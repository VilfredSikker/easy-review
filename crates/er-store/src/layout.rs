use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use crate::root::{storage_base, storage_root, storage_root_override, ROOT_VERSION_DIR};
use crate::{Artifact, ArtifactKey, ArtifactStore, Loaded, Scope, StoreError};

#[derive(Clone, Debug)]
pub enum ErRoot {
    Managed {
        agent_dir: String,
        session_dir: String,
    },
}

impl ErRoot {
    pub fn managed(dir: impl Into<String>) -> Self {
        let dir = dir.into();
        Self::Managed {
            agent_dir: dir.clone(),
            session_dir: dir,
        }
    }

    pub fn er_dir(&self) -> String {
        let Self::Managed { agent_dir, .. } = self;
        agent_dir.clone()
    }

    pub fn snapshots_dir(&self) -> String {
        format!("{}/snapshots", self.er_dir())
    }

    pub fn debug_log_path(&self) -> String {
        format!("{}/debug-agent.log", self.er_dir())
    }
}

fn private_storage_root() -> PathBuf {
    static CLOSED: Mutex<BTreeSet<PathBuf>> = Mutex::new(BTreeSet::new());
    let root = storage_root();
    let mut closed = CLOSED.lock().unwrap_or_else(PoisonError::into_inner);
    if !closed.contains(&root) {
        if let Err(error) = close_to_others(&root) {
            log::warn!("could not make {} private: {error}", root.display());
        }
        closed.insert(root.clone());
    }
    root
}

#[cfg(unix)]
fn close_to_others(root: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    const OTHERS: u32 = 0o077;
    const STICKY: u32 = 0o1000;
    let _ = std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(root);
    let Ok(metadata) = std::fs::metadata(root) else {
        return Ok(());
    };
    let mode = metadata.permissions().mode();
    if mode & OTHERS == 0 || mode & STICKY != 0 {
        return Ok(());
    }
    std::fs::set_permissions(root, std::fs::Permissions::from_mode(0o700))
}

#[cfg(not(unix))]
fn close_to_others(_root: &Path) -> std::io::Result<()> {
    Ok(())
}

pub fn read_found<T: Artifact>(er_dir: &str, slot: T::Slot) -> Option<T> {
    if er_dir.is_empty() {
        return None;
    }
    let scope = Scope::dir(er_dir).ok()?;
    let key = ArtifactKey::<T>::new(scope, slot).ok()?;
    match store().read(&key).ok()? {
        Loaded::Found(stored) => Some(stored.value),
        _ => None,
    }
}

pub fn store() -> ArtifactStore {
    ArtifactStore::new(private_storage_root())
}

pub fn app_key<T: Artifact<Slot = ()>>() -> Result<ArtifactKey<T>, StoreError> {
    ArtifactKey::new(Scope::App, ())
}

pub fn app_path<T: Artifact<Slot = ()>>() -> Option<PathBuf> {
    app_key::<T>().ok().map(|key| store().path(&key))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileFingerprint {
    modified: std::time::SystemTime,
    len: u64,
    inode: u64,
}

impl FileFingerprint {
    fn of(metadata: &std::fs::Metadata) -> Option<Self> {
        #[cfg(unix)]
        let inode = std::os::unix::fs::MetadataExt::ino(metadata);
        #[cfg(not(unix))]
        let inode = 0;
        Some(Self {
            modified: metadata.modified().ok()?,
            len: metadata.len(),
            inode,
        })
    }
}

pub fn app_fingerprint<T: Artifact<Slot = ()>>() -> Option<FileFingerprint> {
    let path = app_path::<T>()?;
    FileFingerprint::of(&std::fs::metadata(path).ok()?)
}

pub fn path_fingerprint(path: &Path) -> Option<FileFingerprint> {
    FileFingerprint::of(&std::fs::metadata(path).ok()?)
}

pub fn artifact_fingerprint<T: Artifact>(
    store: &ArtifactStore,
    key: &ArtifactKey<T>,
) -> Option<FileFingerprint> {
    FileFingerprint::of(&std::fs::metadata(store.path(key)).ok()?)
}

pub fn legacy_root_entries() -> Vec<PathBuf> {
    let override_set = storage_root_override().is_some_and(|value| !value.is_empty());
    legacy_root_entries_in(&storage_base(), override_set)
}

pub fn legacy_root_entries_in(base: &Path, override_set: bool) -> Vec<PathBuf> {
    if override_set {
        return Vec::new();
    }
    let Ok(entries) = std::fs::read_dir(base) else {
        return Vec::new();
    };
    let mut out: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.file_name().and_then(|name| name.to_str()) != Some(ROOT_VERSION_DIR))
        .collect();
    out.sort();
    out
}

fn ensure_dir(path: &Path) {
    private_storage_root();
    if let Err(error) = std::fs::create_dir_all(path) {
        log::warn!("could not create {}: {error}", path.display());
    }
}

pub fn branch_dir(repo_slug: &str, branch_slug: &str) -> PathBuf {
    storage_root()
        .join("repos")
        .join(repo_slug)
        .join("branches")
        .join(branch_slug)
}

pub fn resolve_managed_root_from_slugs(repo_slug: &str, branch_slug: &str) -> ErRoot {
    let branch_path = branch_dir(repo_slug, branch_slug);
    ensure_dir(&branch_path);
    let path_str = branch_path.to_string_lossy().into_owned();
    ErRoot::Managed {
        agent_dir: path_str.clone(),
        session_dir: path_str,
    }
}

pub fn view_bucket_dir(repo_slug: &str, branch_slug: &str, bucket: &str) -> PathBuf {
    storage_root()
        .join("repos")
        .join(repo_slug)
        .join("branches")
        .join(branch_slug)
        .join("view-buckets")
        .join(bucket)
}

pub fn pr_dir_name(pr_number: u64) -> String {
    format!("pr-{pr_number}")
}

pub fn parse_pr_dir_name(name: &str) -> Option<u64> {
    let number = name.strip_prefix("pr-")?.parse().ok()?;
    (pr_dir_name(number) == name).then_some(number)
}

pub fn pr_bucket_dir(owner_repo_slug: &str, pr_number: u64) -> PathBuf {
    storage_root()
        .join("repos")
        .join(owner_repo_slug)
        .join("prs")
        .join(pr_dir_name(pr_number))
}

pub fn resolve_managed_root_for_view_bucket(
    repo_slug: &str,
    branch_slug: &str,
    bucket: &str,
) -> ErRoot {
    let dir = view_bucket_dir(repo_slug, branch_slug, bucket);
    ensure_dir(&dir);
    let path_str = dir.to_string_lossy().into_owned();
    ErRoot::Managed {
        agent_dir: path_str.clone(),
        session_dir: path_str,
    }
}

pub fn resolve_managed_root_for_pr_bucket(owner_repo_slug: &str, pr_number: u64) -> ErRoot {
    let dir = pr_bucket_dir(owner_repo_slug, pr_number);
    ensure_dir(&dir);
    let path_str = dir.to_string_lossy().into_owned();
    ErRoot::Managed {
        agent_dir: path_str.clone(),
        session_dir: path_str,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::root::with_test_storage_root;
    use tempfile::TempDir;

    #[cfg(unix)]
    fn mode_of(path: &Path) -> u32 {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path).unwrap().permissions().mode()
    }

    #[cfg(unix)]
    #[test]
    fn a_new_storage_root_is_closed_to_other_users() {
        let tmp = TempDir::new().unwrap();
        let root = tmp.path().join("data/easy-review/v1");
        with_test_storage_root(&root, || {
            let bucket = resolve_managed_root_for_pr_bucket("acme-widgets", 7).er_dir();
            crate::atomic::write_atomic(&Path::new(&bucket).join("notes.json"), b"{}").unwrap();

            assert_eq!(mode_of(&root) & 0o077, 0, "{:o}", mode_of(&root));
        });
    }

    #[cfg(unix)]
    #[test]
    fn an_open_storage_root_is_closed_when_the_store_is_first_used() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = TempDir::new().unwrap();
        let root = tmp.path().join("v1");
        std::fs::create_dir(&root).unwrap();
        std::fs::set_permissions(&root, std::fs::Permissions::from_mode(0o755)).unwrap();
        with_test_storage_root(&root, || {
            let _ = store();

            assert_eq!(mode_of(&root) & 0o7777, 0o700, "{:o}", mode_of(&root));
        });
    }

    #[cfg(unix)]
    #[test]
    fn a_sticky_directory_given_as_the_root_keeps_its_mode() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = TempDir::new().unwrap();
        let root = tmp.path().join("shared");
        std::fs::create_dir(&root).unwrap();
        std::fs::set_permissions(&root, std::fs::Permissions::from_mode(0o1777)).unwrap();
        with_test_storage_root(&root, || {
            let _ = store();

            assert_eq!(mode_of(&root) & 0o7777, 0o1777);
        });
    }

    #[test]
    fn a_storage_root_that_cannot_be_made_does_not_stop_the_store() {
        let tmp = TempDir::new().unwrap();
        let blocker = tmp.path().join("file");
        std::fs::write(&blocker, b"").unwrap();
        with_test_storage_root(blocker.join("v1"), || {
            assert_eq!(store().root(), blocker.join("v1"));
        });
    }

    #[test]
    fn legacy_entries_are_every_child_of_the_base_except_v1() {
        let tmp = TempDir::new().unwrap();
        std::fs::create_dir_all(tmp.path().join("repos")).unwrap();
        std::fs::write(tmp.path().join("config.toml"), "x").unwrap();
        std::fs::create_dir_all(tmp.path().join("v1")).unwrap();

        let entries = legacy_root_entries_in(tmp.path(), false);
        let names: Vec<String> = entries
            .iter()
            .map(|path| {
                path.file_name()
                    .and_then(|name| name.to_str())
                    .unwrap()
                    .to_string()
            })
            .collect();

        assert_eq!(names, ["config.toml", "repos"]);
    }

    #[test]
    fn no_legacy_entries_when_the_base_is_missing_or_holds_only_v1_or_the_override_is_set() {
        let missing = TempDir::new().unwrap().path().join("not-there");
        assert!(legacy_root_entries_in(&missing, false).is_empty());

        let only_v1 = TempDir::new().unwrap();
        std::fs::create_dir_all(only_v1.path().join("v1")).unwrap();
        assert!(legacy_root_entries_in(only_v1.path(), false).is_empty());

        let with_data = TempDir::new().unwrap();
        std::fs::create_dir_all(with_data.path().join("repos")).unwrap();
        assert!(legacy_root_entries_in(with_data.path(), true).is_empty());
    }

    #[test]
    fn resolve_managed_root_creates_branch_dir() {
        let tmp = TempDir::new().unwrap();
        with_test_storage_root(tmp.path(), || {
            let root = resolve_managed_root_from_slugs("test-repo", "feature-branch");
            let ErRoot::Managed {
                agent_dir,
                session_dir,
            } = root;
            assert_eq!(agent_dir, session_dir);
            assert!(agent_dir.contains("test-repo"));
            assert!(agent_dir.contains("feature-branch"));
            assert!(Path::new(&agent_dir).is_dir());
        });
    }

    #[test]
    fn view_bucket_dir_contains_expected_components() {
        let tmp = TempDir::new().unwrap();
        with_test_storage_root(tmp.path(), || {
            let dir = view_bucket_dir("my-repo", "feature-branch", "unstaged");
            let s = dir.to_string_lossy();
            assert!(s.contains("my-repo"), "missing repo slug: {s}");
            assert!(s.contains("feature-branch"), "missing branch slug: {s}");
            assert!(
                s.contains("view-buckets/unstaged"),
                "missing bucket path: {s}"
            );
        });
    }

    #[test]
    fn pr_bucket_dir_contains_expected_components() {
        let tmp = TempDir::new().unwrap();
        with_test_storage_root(tmp.path(), || {
            let dir = pr_bucket_dir("myorg-myrepo", 42);
            let s = dir.to_string_lossy();
            assert!(s.contains("myorg-myrepo"), "missing owner-repo slug: {s}");
            assert!(s.contains("prs/pr-42"), "missing pr path: {s}");
        });
    }

    #[test]
    fn resolve_managed_root_for_view_bucket_creates_dir() {
        let tmp = TempDir::new().unwrap();
        with_test_storage_root(tmp.path(), || {
            let root = resolve_managed_root_for_view_bucket("test-repo", "main", "branch");
            let ErRoot::Managed {
                agent_dir,
                session_dir,
            } = root;
            assert_eq!(agent_dir, session_dir);
            assert!(
                agent_dir.contains("view-buckets/branch"),
                "unexpected path: {agent_dir}"
            );
            assert!(
                agent_dir.contains("test-repo"),
                "missing repo slug: {agent_dir}"
            );
            assert!(Path::new(&agent_dir).is_dir());
        });
    }

    #[test]
    fn resolve_managed_root_for_pr_bucket_creates_dir() {
        let tmp = TempDir::new().unwrap();
        with_test_storage_root(tmp.path(), || {
            let root = resolve_managed_root_for_pr_bucket("myorg-myrepo", 7);
            let ErRoot::Managed {
                agent_dir,
                session_dir,
            } = root;
            assert_eq!(agent_dir, session_dir);
            assert!(
                agent_dir.contains("prs/pr-7"),
                "unexpected path: {agent_dir}"
            );
            assert!(
                agent_dir.contains("myorg-myrepo"),
                "missing slug: {agent_dir}"
            );
        });
    }

    #[test]
    fn a_failed_mkdir_still_names_the_managed_path() {
        let tmp = TempDir::new().unwrap();
        let blocker = tmp.path().join("blocker");
        std::fs::write(&blocker, b"not a directory").unwrap();
        with_test_storage_root(blocker.join("root"), || {
            let root = resolve_managed_root_for_view_bucket("r", "b", "branch");
            let expected = view_bucket_dir("r", "b", "branch");

            assert_eq!(root.er_dir(), expected.to_string_lossy());
        });
    }

    struct CaptureLogger;

    static RECORDS: std::sync::Mutex<Vec<(std::thread::ThreadId, String)>> =
        std::sync::Mutex::new(Vec::new());
    static INSTALL: std::sync::Once = std::sync::Once::new();

    impl log::Log for CaptureLogger {
        fn enabled(&self, metadata: &log::Metadata<'_>) -> bool {
            metadata.level() <= log::Level::Warn
        }

        fn log(&self, record: &log::Record<'_>) {
            if !self.enabled(record.metadata()) {
                return;
            }
            RECORDS
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .push((std::thread::current().id(), record.args().to_string()));
        }

        fn flush(&self) {}
    }

    fn install_capture_logger() {
        INSTALL.call_once(|| {
            let logger: &'static CaptureLogger = Box::leak(Box::new(CaptureLogger));
            if log::set_logger(logger).is_ok() {
                log::set_max_level(log::LevelFilter::Warn);
            }
        });
    }

    fn warnings_on_this_thread() -> Vec<String> {
        let thread = std::thread::current().id();
        RECORDS
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .iter()
            .filter(|(logged, _)| *logged == thread)
            .map(|(_, message)| message.clone())
            .collect()
    }

    #[test]
    fn a_failed_mkdir_is_logged_with_the_path_and_the_resolved_root_is_unchanged() {
        let tmp = TempDir::new().unwrap();
        let blocker = tmp.path().join("blocker");
        std::fs::write(&blocker, b"not a directory").unwrap();
        install_capture_logger();

        with_test_storage_root(blocker.join("root"), || {
            let branch = resolve_managed_root_from_slugs("r", "b");
            let view = resolve_managed_root_for_view_bucket("r", "b", "branch");
            let pr = resolve_managed_root_for_pr_bucket("r", 7);

            let expected = [
                branch_dir("r", "b"),
                view_bucket_dir("r", "b", "branch"),
                pr_bucket_dir("r", 7),
            ];
            let actual = [branch.er_dir(), view.er_dir(), pr.er_dir()];
            let warnings = warnings_on_this_thread();

            assert_eq!(warnings.len(), expected.len(), "warnings: {warnings:?}");
            for ((warning, expected), actual) in warnings.iter().zip(&expected).zip(&actual) {
                let expected = expected.to_string_lossy().into_owned();
                assert_eq!(actual, &expected);
                assert!(
                    warning.contains(&expected),
                    "warning {warning:?} does not name {expected}"
                );
            }
        });
    }

    #[test]
    fn store_scope_paths_equal_the_bucket_dirs() {
        use crate::{BranchView, Slug};
        use schemars::JsonSchema;
        use serde::{Deserialize, Serialize};

        #[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
        struct ScopeTestArtifact {
            version: u32,
            diff_hash: String,
        }

        impl Artifact for ScopeTestArtifact {
            const KIND: &'static str = "scope-test";
            const VERSION: u32 = 1;
            const FILE: &'static str = "scope-test.json";
            type Slot = ();
        }

        let tmp = TempDir::new().unwrap();
        with_test_storage_root(tmp.path(), || {
            let store = ArtifactStore::new(storage_root());

            let repo = Slug::new("my-repo").unwrap();
            let branch = Slug::new("feature-x").unwrap();
            for view in [
                BranchView::Branch,
                BranchView::Unstaged,
                BranchView::Staged,
                BranchView::History,
            ] {
                let key = ArtifactKey::<ScopeTestArtifact>::new(
                    Scope::Branch {
                        repo: repo.clone(),
                        branch: branch.clone(),
                        view,
                    },
                    (),
                )
                .unwrap();
                assert_eq!(
                    store.path(&key).parent().unwrap(),
                    view_bucket_dir("my-repo", "feature-x", view.as_str()).as_path()
                );
            }

            let pr = Scope::Pr {
                repo: Slug::new("owner-repo").unwrap(),
                number: 42,
            };
            let key = ArtifactKey::<ScopeTestArtifact>::new(pr, ()).unwrap();
            assert_eq!(
                store.path(&key).parent().unwrap(),
                pr_bucket_dir("owner-repo", 42).as_path()
            );
        });
    }
}
