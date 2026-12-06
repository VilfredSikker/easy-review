use crate::{ArtifactKey, Loaded, UpdateError};
use anyhow::Result;

pub use er_core::projects_pins::{ProjectRecord, ProjectsFile, RecentPrEntry, SavedPrEntry};
use std::path::PathBuf;
use std::time::SystemTime;

fn projects_key() -> Result<ArtifactKey<ProjectsFile>> {
    crate::layout::app_key::<ProjectsFile>()
        .map_err(|error| anyhow::anyhow!("projects record key: {error}"))
}

pub fn projects_artifact_path() -> Option<PathBuf> {
    crate::layout::app_path::<ProjectsFile>()
}

pub fn modified() -> Option<SystemTime> {
    crate::layout::app_modified::<ProjectsFile>()
}

#[derive(Debug)]
enum LegacyImportAborted {
    AlreadyPresent,
    UnreadableRecord,
}

pub fn import_legacy_projects_once() -> bool {
    let Ok(key) = projects_key() else {
        return false;
    };
    let store = crate::layout::store();
    if store.exists(&key) {
        return false;
    }
    let Some(legacy) = crate::legacy_projects::read_legacy_projects() else {
        return false;
    };
    let result = store.update_durable(&key, crate::DEFAULT_LOCK_TIMEOUT, |current| {
        if current.is_some() {
            return Err(LegacyImportAborted::AlreadyPresent);
        }
        if store.exists(&key) {
            return Err(LegacyImportAborted::UnreadableRecord);
        }
        Ok(legacy.clone())
    });
    match result {
        Ok(_) => {
            crate::legacy_projects::mark_imported();
            true
        }
        Err(UpdateError::Apply(_)) => false,
        Err(UpdateError::Store(error)) => {
            log::warn!("cannot import the old project list into the store: {error}");
            false
        }
    }
}

pub fn load() -> ProjectsFile {
    import_legacy_projects_once();
    let Ok(key) = projects_key() else {
        return ProjectsFile::default();
    };
    match crate::layout::store().read(&key) {
        Ok(Loaded::Found(stored)) => stored.value,
        Ok(Loaded::Absent | Loaded::Unreadable(_)) | Err(_) => ProjectsFile::default(),
    }
}

pub fn update(op: impl FnOnce(&mut ProjectsFile) -> Result<bool>) -> Result<()> {
    let key = projects_key()?;
    let store = crate::layout::store();
    let mut imported = false;
    let result = store.update_durable(&key, crate::DEFAULT_LOCK_TIMEOUT, |current| {
        if current.is_none() && store.exists(&key) {
            return Err(anyhow::anyhow!("the projects record is unreadable"));
        }
        let mut file = match current {
            Some(file) => file,
            None => match crate::legacy_projects::read_legacy_projects() {
                Some(legacy) => {
                    imported = true;
                    legacy
                }
                None => ProjectsFile::default(),
            },
        };
        op(&mut file)?;
        Ok(file)
    });
    let outcome = match result {
        Ok(_) => Ok(()),
        Err(UpdateError::Apply(error)) => Err(error),
        Err(UpdateError::Store(error)) => Err(error.into()),
    };
    if outcome.is_ok() && imported {
        crate::legacy_projects::mark_imported();
    }
    outcome
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn with_temp_store<F: FnOnce()>(f: F) {
        let dir = tempfile::tempdir().unwrap();
        crate::root::with_test_storage_root(dir.path(), f);
    }

    fn write_projects(file: &ProjectsFile) {
        let key = projects_key().unwrap();
        crate::layout::store().write_durable(&key, file).unwrap();
    }

    fn project(id: &str, root_path: &str, remote: Option<&str>, globs: &[&str]) -> ProjectRecord {
        ProjectRecord {
            id: id.to_string(),
            name: id.to_string(),
            root_path: root_path.to_string(),
            remote: remote.map(str::to_string),
            review_ignore_globs: globs.iter().map(|glob| glob.to_string()).collect(),
            ..Default::default()
        }
    }

    #[test]
    fn an_old_record_parses_and_keeps_the_retired_auto_triage_fields() {
        let old = r#"{
            "active_id": "p1",
            "projects": [{
                "id": "p1",
                "name": "One",
                "root_path": "/repos/one",
                "auto_triage": true,
                "auto_triage_own_prs": true,
                "auto_triage_when": "new-only"
            }]
        }"#;

        let file: ProjectsFile = serde_json::from_str(old).expect("an old record parses");
        let record = &file.projects[0];
        assert_eq!(record.extra["auto_triage"], json!(true));
        assert_eq!(record.auto_triage_max_diff_kb, 0);

        let text = serde_json::to_string(&file).unwrap();
        let again: ProjectsFile = serde_json::from_str(&text).unwrap();
        assert_eq!(again.projects[0].extra["auto_triage"], json!(true));
        assert_eq!(again.projects[0].extra["auto_triage_own_prs"], json!(true));
        assert_eq!(
            again.projects[0].extra["auto_triage_when"],
            json!("new-only")
        );
        assert_eq!(again.projects[0].auto_triage_max_diff_kb, 0);
    }

    #[test]
    fn update_refuses_an_unreadable_record_without_replacing_it() {
        with_temp_store(|| {
            let path = projects_artifact_path().unwrap();
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, b"{").unwrap();

            let error = update(|_| Ok(true)).unwrap_err();

            assert!(error.to_string().contains("unreadable"), "{error}");
            assert_eq!(
                std::fs::read(&path).unwrap(),
                b"{",
                "the unreadable record must not be replaced"
            );
        });
    }

    #[test]
    fn projects_load_of_missing_record_is_empty_not_error() {
        with_temp_store(|| {
            let file = load();
            assert!(file.projects.is_empty());
            assert_eq!(file.active_id, None);
        });
    }

    fn with_legacy_env<F: FnOnce(&std::path::Path, &std::path::Path)>(f: F) {
        let store = tempfile::tempdir().unwrap();
        let config = tempfile::tempdir().unwrap();
        let store_path = store.path().to_path_buf();
        let config_path = config.path().to_path_buf();
        crate::root::with_test_storage_root(&store_path, || {
            crate::root::with_var(
                "ER_LEGACY_CONFIG_DIR",
                config_path.to_string_lossy().into_owned(),
                || f(&store_path, &config_path),
            );
        });
    }

    fn write_legacy(config: &std::path::Path, text: &str) -> std::path::PathBuf {
        let dir = config.join("er");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("projects.json");
        std::fs::write(&path, text).unwrap();
        path
    }

    fn legacy_json() -> String {
        serde_json::json!({
            "active_id": "p1",
            "projects": [
                {
                    "id": "p1",
                    "name": "One",
                    "root_path": "/repos/one",
                    "remote": "acme/one",
                    "tracked_branches": ["main"],
                    "tracked_prs": [7],
                    "saved_prs": [{"number": 42, "saved_at_ms": 111, "title": "Fix"}]
                },
                {"id": "p2", "name": "Two", "root_path": "/repos/two"}
            ]
        })
        .to_string()
    }

    #[test]
    fn an_absent_record_imports_the_old_project_list() {
        with_legacy_env(|_store, config| {
            write_legacy(config, &legacy_json());

            let file = load();

            assert_eq!(file.active_id.as_deref(), Some("p1"));
            assert_eq!(file.projects.len(), 2);
            let one = &file.projects[0];
            assert_eq!(one.id, "p1");
            assert_eq!(one.remote.as_deref(), Some("acme/one"));
            assert_eq!(one.tracked_branches, ["main"]);
            assert_eq!(one.tracked_prs, [7]);
            assert_eq!(one.saved_prs[0].number, 42);
            assert_eq!(one.saved_prs[0].saved_at_ms, 111);
            assert_eq!(one.saved_prs[0].title, "Fix");
            assert!(projects_artifact_path().unwrap().exists());
        });
    }

    #[test]
    fn an_existing_record_never_reads_the_old_file() {
        with_legacy_env(|_store, config| {
            write_projects(&ProjectsFile {
                active_id: Some("keep".into()),
                projects: vec![project("keep", "/repos/keep", None, &[])],
            });
            write_legacy(config, &legacy_json());

            let file = load();

            assert_eq!(file.active_id.as_deref(), Some("keep"));
            assert_eq!(file.projects.len(), 1);
            assert_eq!(file.projects[0].id, "keep");
        });
    }

    #[test]
    fn deleting_every_project_does_not_reimport() {
        with_legacy_env(|_store, config| {
            write_legacy(config, &legacy_json());
            assert_eq!(load().projects.len(), 2);

            update(|file| {
                file.projects.clear();
                file.active_id = None;
                Ok(true)
            })
            .unwrap();

            assert!(load().projects.is_empty());
        });
    }

    #[test]
    fn an_unparseable_old_file_imports_nothing_and_keeps_the_old_bytes() {
        with_legacy_env(|_store, config| {
            let path = write_legacy(config, "{ not json");
            let before = std::fs::read(&path).unwrap();

            assert!(load().projects.is_empty());
            assert_eq!(std::fs::read(&path).unwrap(), before);
            assert!(!projects_artifact_path().unwrap().exists());
        });
    }

    #[test]
    fn an_unreadable_record_does_not_import() {
        with_legacy_env(|_store, config| {
            let record = projects_artifact_path().unwrap();
            std::fs::create_dir_all(record.parent().unwrap()).unwrap();
            std::fs::write(&record, b"not a projects envelope").unwrap();
            write_legacy(config, &legacy_json());

            assert!(load().projects.is_empty());
            assert_eq!(
                std::fs::read(&record).unwrap(),
                b"not a projects envelope",
                "the unreadable record must keep its bytes"
            );
        });
    }

    #[test]
    fn the_old_file_is_never_modified() {
        with_legacy_env(|_store, config| {
            let path = write_legacy(config, &legacy_json());
            let before = std::fs::read(&path).unwrap();
            let before_mtime = std::fs::metadata(&path).unwrap().modified().unwrap();

            assert_eq!(load().projects.len(), 2);

            assert_eq!(std::fs::read(&path).unwrap(), before);
            assert_eq!(
                std::fs::metadata(&path).unwrap().modified().unwrap(),
                before_mtime
            );
        });
    }
}
