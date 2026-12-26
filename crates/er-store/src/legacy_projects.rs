use std::path::{Path, PathBuf};
use std::sync::Mutex;

use er_core::projects_pins::ProjectsFile;

pub const IMPORTED_MARKER: &str = ".legacy-projects-imported";

static FAILED_PATH: Mutex<Option<PathBuf>> = Mutex::new(None);

fn config_dir_override() -> Option<String> {
    #[cfg(any(test, feature = "test-support"))]
    {
        crate::root::var("ER_LEGACY_CONFIG_DIR")
    }
    #[cfg(not(any(test, feature = "test-support")))]
    {
        std::env::var("ER_LEGACY_CONFIG_DIR").ok()
    }
}

fn legacy_projects_path() -> Option<PathBuf> {
    if let Some(dir) = config_dir_override().filter(|dir| !dir.is_empty()) {
        return Some(PathBuf::from(dir).join("er").join("projects.json"));
    }
    #[cfg(any(test, feature = "test-support"))]
    {
        None
    }
    #[cfg(not(any(test, feature = "test-support")))]
    {
        dirs::config_dir().map(|dir| dir.join("er").join("projects.json"))
    }
}

fn remember_failure(path: &Path) {
    if let Ok(mut failed) = FAILED_PATH.lock() {
        *failed = Some(path.to_path_buf());
    }
}

fn failed_already(path: &Path) -> bool {
    FAILED_PATH
        .lock()
        .is_ok_and(|failed| failed.as_deref() == Some(path))
}

pub fn read_legacy_projects() -> Option<ProjectsFile> {
    let path = legacy_projects_path()?;
    if failed_already(&path) {
        return None;
    }
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return None,
        Err(error) => {
            remember_failure(&path);
            log::warn!(
                "cannot read the old project list at {}: {error}",
                path.display()
            );
            return None;
        }
    };
    match serde_json::from_str(&text) {
        Ok(file) => Some(file),
        Err(error) => {
            remember_failure(&path);
            log::warn!(
                "cannot parse the old project list at {}: {error}",
                path.display()
            );
            None
        }
    }
}

pub fn mark_imported() {
    let root = crate::root::storage_root();
    let _ = std::fs::create_dir_all(&root);
    let _ = std::fs::write(root.join(IMPORTED_MARKER), b"");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_test_build_never_resolves_the_real_config_dir() {
        assert!(config_dir_override().is_none());
        assert!(legacy_projects_path().is_none());
        assert!(read_legacy_projects().is_none());
    }

    #[test]
    fn a_failed_read_is_remembered_for_the_process() {
        let config = tempfile::tempdir().unwrap();
        let dir = config.path().join("er");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("projects.json");
        std::fs::write(&path, "{ not json").unwrap();

        crate::root::with_var(
            "ER_LEGACY_CONFIG_DIR",
            config.path().to_string_lossy().into_owned(),
            || {
                assert!(read_legacy_projects().is_none());
                std::fs::write(&path, r#"{"projects":[],"active_id":null}"#).unwrap();
                assert!(read_legacy_projects().is_none());
            },
        );
    }
}
