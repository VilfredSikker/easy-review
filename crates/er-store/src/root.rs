use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

#[cfg(any(test, feature = "test-support"))]
use std::cell::RefCell;
#[cfg(any(test, feature = "test-support"))]
use std::collections::HashMap;

pub const ROOT_VERSION_DIR: &str = "v1";

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    static OVERRIDES: RefCell<HashMap<String, Option<String>>> = RefCell::new(HashMap::new());
}

#[cfg(any(test, feature = "test-support"))]
enum Previous {
    NoOverride,
    Value(Option<String>),
}

#[cfg(any(test, feature = "test-support"))]
pub fn with_var<R>(name: &str, value: impl Into<String>, f: impl FnOnce() -> R) -> R {
    with_override(name, Some(value.into()), f)
}

#[cfg(any(test, feature = "test-support"))]
pub fn with_var_unset<R>(name: &str, f: impl FnOnce() -> R) -> R {
    with_override(name, None, f)
}

#[cfg(any(test, feature = "test-support"))]
fn with_override<R>(name: &str, value: Option<String>, f: impl FnOnce() -> R) -> R {
    struct Restore {
        name: String,
        previous: Previous,
    }

    impl Drop for Restore {
        fn drop(&mut self) {
            let previous = std::mem::replace(&mut self.previous, Previous::NoOverride);
            OVERRIDES.with(|overrides| {
                let mut overrides = overrides.borrow_mut();
                match previous {
                    Previous::NoOverride => {
                        overrides.remove(&self.name);
                    }
                    Previous::Value(value) => {
                        overrides.insert(self.name.clone(), value);
                    }
                }
            });
        }
    }

    let previous =
        OVERRIDES.with(
            |overrides| match overrides.borrow_mut().insert(name.to_string(), value) {
                Some(value) => Previous::Value(value),
                None => Previous::NoOverride,
            },
        );
    let _restore = Restore {
        name: name.to_string(),
        previous,
    };
    f()
}

pub fn var(name: &str) -> Option<String> {
    #[cfg(any(test, feature = "test-support"))]
    {
        match explicit_var(name) {
            Some(value) => value,
            None => std::env::var(name).ok(),
        }
    }
    #[cfg(not(any(test, feature = "test-support")))]
    {
        std::env::var(name).ok()
    }
}

#[cfg(any(test, feature = "test-support"))]
pub fn explicit_var(name: &str) -> Option<Option<String>> {
    OVERRIDES.with(|overrides| overrides.borrow().get(name).cloned())
}

#[cfg(any(test, feature = "test-support"))]
pub fn with_test_storage_root<R>(root: impl Into<PathBuf>, f: impl FnOnce() -> R) -> R {
    let root = root.into();
    with_var(
        "ER_STORAGE_ROOT",
        root.to_string_lossy().into_owned(),
        || {
            with_var(
                "ER_LEGACY_CONFIG_DIR",
                root.join("legacy-config").to_string_lossy().into_owned(),
                f,
            )
        },
    )
}

#[cfg(any(test, feature = "test-support"))]
static PROCESS_STORAGE_ROOT: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

#[cfg(any(test, feature = "test-support"))]
static PROCESS_STORAGE_ROOT_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(any(test, feature = "test-support"))]
pub fn with_process_test_storage_root<R>(root: impl Into<PathBuf>, f: impl FnOnce() -> R) -> R {
    struct Restore {
        previous: Option<String>,
    }

    impl Drop for Restore {
        fn drop(&mut self) {
            *PROCESS_STORAGE_ROOT
                .lock()
                .unwrap_or_else(|e| e.into_inner()) = self.previous.take();
        }
    }

    let root = root.into();
    let _serial = PROCESS_STORAGE_ROOT_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let previous = PROCESS_STORAGE_ROOT
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .replace(root.to_string_lossy().into_owned());
    let _restore = Restore { previous };
    with_test_storage_root(root.as_path(), f)
}

pub fn storage_root_override() -> Option<String> {
    #[cfg(any(test, feature = "test-support"))]
    {
        if let Some(value) = explicit_var("ER_STORAGE_ROOT") {
            return value;
        }
        if std::thread::current().name().is_none() {
            if let Some(root) = PROCESS_STORAGE_ROOT
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone()
            {
                return Some(root);
            }
        }
        std::env::var("ER_STORAGE_ROOT").ok()
    }
    #[cfg(not(any(test, feature = "test-support")))]
    {
        std::env::var("ER_STORAGE_ROOT").ok()
    }
}

pub fn storage_base() -> PathBuf {
    storage_base_from(
        storage_root_override().as_deref(),
        dirs::data_dir(),
        dirs::home_dir(),
    )
}

pub fn storage_root() -> PathBuf {
    let override_path = storage_root_override();
    #[cfg(any(test, feature = "test-support"))]
    if override_path.as_deref().is_none_or(str::is_empty) {
        let thread = std::thread::current();
        let name = thread.name().unwrap_or("<unnamed>");
        panic!(
            "test resolved the real storage root (thread {name}); wrap it in er_store::root::with_test_storage_root"
        );
    }
    storage_root_from(override_path.as_deref(), dirs::data_dir(), dirs::home_dir())
}

pub(crate) fn private_storage_root() -> PathBuf {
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

pub fn storage_base_from(
    override_path: Option<&str>,
    data_dir: Option<PathBuf>,
    home: Option<PathBuf>,
) -> PathBuf {
    if let Some(path) = override_path.filter(|path| !path.is_empty()) {
        return PathBuf::from(path);
    }
    data_dir
        .unwrap_or_else(|| {
            home.unwrap_or_else(|| PathBuf::from("."))
                .join(".local")
                .join("share")
        })
        .join("easy-review")
}

pub fn storage_root_from(
    override_path: Option<&str>,
    data_dir: Option<PathBuf>,
    home: Option<PathBuf>,
) -> PathBuf {
    if let Some(path) = override_path.filter(|path| !path.is_empty()) {
        return PathBuf::from(path);
    }
    storage_base_from(None, data_dir, home).join(ROOT_VERSION_DIR)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn storage_root_is_the_v1_directory_under_the_base() {
        assert_eq!(
            storage_root_from(None, Some(PathBuf::from("/d")), None),
            PathBuf::from("/d/easy-review/v1")
        );
        assert_eq!(
            storage_base_from(None, Some(PathBuf::from("/d")), None),
            PathBuf::from("/d/easy-review")
        );
    }

    #[test]
    fn an_explicit_storage_root_is_used_as_given() {
        assert_eq!(
            storage_root_from(Some("/tmp/x"), Some(PathBuf::from("/d")), None),
            PathBuf::from("/tmp/x")
        );
        assert_eq!(
            storage_base_from(Some("/tmp/x"), Some(PathBuf::from("/d")), None),
            PathBuf::from("/tmp/x")
        );
    }

    #[test]
    fn an_empty_storage_root_override_is_ignored() {
        assert_eq!(
            storage_root_from(Some(""), Some(PathBuf::from("/d")), None),
            PathBuf::from("/d/easy-review/v1")
        );
        assert_eq!(
            storage_base_from(Some(""), Some(PathBuf::from("/d")), None),
            PathBuf::from("/d/easy-review")
        );
    }

    #[test]
    #[should_panic(expected = "test resolved the real storage root")]
    fn resolving_the_real_root_in_a_test_is_a_panic() {
        with_var_unset("ER_STORAGE_ROOT", storage_root);
    }

    #[test]
    fn a_named_thread_ignores_the_process_root() {
        let tmp = TempDir::new().unwrap();
        with_process_test_storage_root(tmp.path(), || {
            let err = std::thread::Builder::new()
                .name("named-worker".into())
                .spawn(storage_root)
                .unwrap()
                .join()
                .expect_err("a named thread must not borrow the process root");
            let message = err
                .downcast_ref::<String>()
                .cloned()
                .or_else(|| err.downcast_ref::<&str>().map(|text| text.to_string()))
                .unwrap_or_default();
            assert!(
                message.contains("test resolved the real storage root"),
                "{message}"
            );
        });
    }

    #[test]
    fn an_unnamed_thread_uses_the_process_root() {
        let tmp = TempDir::new().unwrap();
        with_process_test_storage_root(tmp.path(), || {
            let root = std::thread::spawn(storage_root).join().unwrap();
            assert_eq!(root, tmp.path());
        });
    }

    #[test]
    fn a_test_root_also_scopes_the_legacy_config_dir() {
        let tmp = TempDir::new().unwrap();
        with_test_storage_root(tmp.path(), || {
            assert_eq!(storage_root(), tmp.path());
            assert_eq!(
                var("ER_LEGACY_CONFIG_DIR").map(PathBuf::from),
                Some(tmp.path().join("legacy-config"))
            );
        });
    }
}
