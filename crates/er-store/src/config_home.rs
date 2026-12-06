use std::path::{Path, PathBuf};

use crate::lock::{ScopeGuard, DEFAULT_LOCK_TIMEOUT};
use crate::Scope;

pub const AGENTS_FILE: &str = "agents.toml";

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    static TEST_CONFIG_PATH: std::cell::RefCell<Option<PathBuf>> =
        const { std::cell::RefCell::new(None) };
}

#[cfg(any(test, feature = "test-support"))]
pub fn with_managed_config_path<R>(path: &Path, f: impl FnOnce() -> R) -> R {
    struct Restore(Option<PathBuf>);
    impl Drop for Restore {
        fn drop(&mut self) {
            TEST_CONFIG_PATH.with(|slot| {
                *slot.borrow_mut() = self.0.take();
            });
        }
    }
    let previous = TEST_CONFIG_PATH.with(|slot| slot.replace(Some(path.to_path_buf())));
    let _restore = Restore(previous);
    f()
}

fn env(name: &str) -> Option<String> {
    #[cfg(any(test, feature = "test-support"))]
    {
        crate::root::var(name)
    }
    #[cfg(not(any(test, feature = "test-support")))]
    {
        std::env::var(name).ok()
    }
}

pub fn managed_config_path() -> PathBuf {
    #[cfg(any(test, feature = "test-support"))]
    if let Some(path) = TEST_CONFIG_PATH.with(|slot| slot.borrow().clone()) {
        return path;
    }
    if let Some(override_path) = env("ER_CONFIG_PATH") {
        if !override_path.is_empty() {
            return PathBuf::from(override_path);
        }
    }
    crate::root::storage_root().join("config.toml")
}

pub fn global_config_dir() -> Option<PathBuf> {
    if let Some(xdg) = env("XDG_CONFIG_HOME") {
        if !xdg.is_empty() {
            return Some(PathBuf::from(xdg).join("er"));
        }
    }
    if let Some(home) = env("HOME") {
        if !home.is_empty() {
            return Some(PathBuf::from(home).join(".config").join("er"));
        }
    }
    dirs::config_dir().map(|d| d.join("er"))
}

pub fn agents_path(config_path: &Path) -> PathBuf {
    config_path.with_file_name(AGENTS_FILE)
}

pub fn read_text(path: &Path) -> std::io::Result<String> {
    std::fs::read_to_string(path)
}

pub fn write_durable(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    crate::atomic::write_atomic_durable(path, bytes)
}

pub fn lock_config_dir(config_path: &Path) -> Option<ScopeGuard> {
    let parent = config_path.parent()?;
    if parent.as_os_str().is_empty() || !parent.is_dir() {
        return None;
    }
    let scope = Scope::dir(parent).ok()?;
    crate::layout::store()
        .lock_scope(&scope, DEFAULT_LOCK_TIMEOUT)
        .ok()
}

fn newest_identical_backup(path: &Path, reason: &str, bytes: &[u8]) -> Option<PathBuf> {
    let name = path.file_name()?.to_str()?;
    let prefix = format!("{name}.{reason}-");
    let mut newest: Option<(String, PathBuf)> = None;
    for entry in std::fs::read_dir(path.parent()?).ok()? {
        let entry = entry.ok()?;
        let file_name = entry.file_name();
        let Some(suffix) = file_name
            .to_str()
            .and_then(|name| name.strip_prefix(&prefix))
        else {
            continue;
        };
        if std::fs::read(entry.path()).ok().as_deref() != Some(bytes) {
            continue;
        }
        if newest
            .as_ref()
            .is_none_or(|(best, _)| suffix > best.as_str())
        {
            newest = Some((suffix.to_string(), entry.path()));
        }
    }
    newest.map(|(_, path)| path)
}

pub fn backup_copy(path: &Path, reason: &str) -> (Option<PathBuf>, Option<String>) {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_nanos())
        .unwrap_or(0);
    backup_copy_stamped(path, reason, stamp)
}

fn backup_copy_stamped(
    path: &Path,
    reason: &str,
    stamp: u128,
) -> (Option<PathBuf>, Option<String>) {
    let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
        return (None, Some("the config path has no file name".to_string()));
    };
    if let Ok(bytes) = std::fs::read(path) {
        if let Some(existing) = newest_identical_backup(path, reason, &bytes) {
            return (Some(existing), None);
        }
    }
    for attempt in 0..100u32 {
        let candidate = path.with_file_name(if attempt == 0 {
            format!("{name}.{reason}-{stamp}")
        } else {
            format!("{name}.{reason}-{stamp}-{attempt}")
        });
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(mut backup) => {
                let copied = std::fs::File::open(path)
                    .and_then(|mut source| std::io::copy(&mut source, &mut backup).map(|_| ()));
                return match copied {
                    Ok(()) => (Some(candidate), None),
                    Err(error) => {
                        let _ = std::fs::remove_file(&candidate);
                        (None, Some(error.to_string()))
                    }
                };
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => return (None, Some(error.to_string())),
        }
    }
    (None, Some("could not find a free backup name".to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_config_write_is_durable() {
        let source = include_str!("config_home.rs");
        let body = source
            .split("pub fn write_durable")
            .nth(1)
            .expect("write_durable is in this file")
            .split("\n}\n")
            .next()
            .expect("write_durable has a body");
        assert!(
            body.contains("write_atomic_durable"),
            "a config save must fsync the file and its directory"
        );
    }

    #[test]
    fn config_bytes_round_trip_unchanged() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let bytes = "[display]\ntheme = \"paper\"\n\n[agent]\ncommand = \"x\"\n";
        write_durable(&path, bytes.as_bytes()).unwrap();
        assert_eq!(read_text(&path).unwrap(), bytes);
        assert_eq!(std::fs::read(&path).unwrap(), bytes.as_bytes());
    }

    #[test]
    fn the_managed_path_override_applies_to_this_thread_only() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        with_managed_config_path(&path, || {
            assert_eq!(managed_config_path(), path);
            let other = std::thread::spawn(|| {
                crate::root::with_var("ER_CONFIG_PATH", "/elsewhere/config.toml", || {
                    managed_config_path()
                })
            })
            .join()
            .unwrap();
            assert_eq!(other, PathBuf::from("/elsewhere/config.toml"));
        });
    }

    #[test]
    fn a_backup_never_overwrites_a_name_already_taken() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(&path, "{").unwrap();
        let taken = dir.path().join("config.toml.invalid-7");
        std::fs::write(&taken, "earlier").unwrap();

        let (backup, error) = backup_copy_stamped(&path, "invalid", 7);

        assert_eq!(error, None);
        assert_eq!(backup, Some(dir.path().join("config.toml.invalid-7-1")));
        assert_eq!(std::fs::read_to_string(&taken).unwrap(), "earlier");
        assert_eq!(
            std::fs::read_to_string(dir.path().join("config.toml.invalid-7-1")).unwrap(),
            "{"
        );
    }

    #[test]
    fn a_failed_copy_is_reported_and_leaves_no_backup() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::create_dir(&path).unwrap();

        let (backup, error) = backup_copy_stamped(&path, "invalid", 7);

        assert_eq!(backup, None);
        assert!(error.is_some());
        assert!(!dir.path().join("config.toml.invalid-7").exists());
    }
}
