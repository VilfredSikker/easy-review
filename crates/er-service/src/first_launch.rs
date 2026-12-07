use std::path::Path;

const LEGACY_ROOT_MARKER: &str = ".legacy-root-noticed";
const RETIRED_SUMMARY_MARKER: &str = ".retired-summary-noticed";
const RETIRED_AUTO_TRIAGE_MARKER: &str = ".retired-auto-triage-noticed";

fn mark_notice_once(dir: &Path, marker: &str) {
    let _ = std::fs::create_dir_all(dir);
    let _ = std::fs::write(dir.join(marker), b"");
}

pub fn notice() -> Option<String> {
    er_store::kinds::projects_pins::import_legacy_projects_once();
    let base = er_store::root::storage_base();
    let root = er_store::root::storage_root();
    notice_in(&base, &root)
}

pub fn notice_in(base: &Path, root: &Path) -> Option<String> {
    if base == root {
        return None;
    }
    let mut messages: Vec<String> = Vec::new();

    if !root.join(LEGACY_ROOT_MARKER).exists() {
        let entries = er_store::layout::legacy_root_entries_in(base, false);
        let projects_imported = root
            .join(er_store::legacy_projects::IMPORTED_MARKER)
            .exists();
        if let Some(message) = legacy_root_notice(base, &entries, projects_imported) {
            mark_notice_once(root, LEGACY_ROOT_MARKER);
            messages.push(message);
        }
    }

    if !root.join(RETIRED_SUMMARY_MARKER).exists() {
        if let Some(message) = retired_summary_notice(&er_store::config_home::managed_config_path())
        {
            mark_notice_once(root, RETIRED_SUMMARY_MARKER);
            messages.push(message);
        }
    }

    if !root.join(RETIRED_AUTO_TRIAGE_MARKER).exists() {
        if let Some(path) = er_store::kinds::projects_pins::projects_artifact_path() {
            if let Some(message) = retired_auto_triage_notice(&path) {
                mark_notice_once(root, RETIRED_AUTO_TRIAGE_MARKER);
                messages.push(message);
            }
        }
    }

    (!messages.is_empty()).then(|| messages.join(" "))
}

fn legacy_root_notice(
    base: &Path,
    entries: &[std::path::PathBuf],
    projects_imported: bool,
) -> Option<String> {
    if entries.is_empty() {
        return None;
    }
    let base_text = base.display();
    let settings = if entries
        .iter()
        .any(|entry| entry.file_name().and_then(|name| name.to_str()) == Some("config.toml"))
    {
        format!(" (old settings: {base_text}/config.toml)")
    } else {
        String::new()
    };
    let projects = if projects_imported {
        " Your project list was imported into this version."
    } else {
        ""
    };
    Some(format!(
        "Easy Review 1.0 starts with empty storage. Data from the previous version is untouched in {base_text}{settings}. It is not read any more; delete it when you no longer need it.{projects}"
    ))
}

fn retired_summary_notice(config_path: &Path) -> Option<String> {
    if !retired_summary_command_set(config_path) {
        return None;
    }
    Some(format!(
        "The [commands].summary setting is no longer read: Generate summary now runs a built-in job. You can remove it from {}.",
        config_path.display()
    ))
}

fn retired_summary_command_set(path: &Path) -> bool {
    let Ok(text) = er_store::config_home::read_text(path) else {
        return false;
    };
    let Ok(value) = toml::from_str::<toml::Value>(&text) else {
        return false;
    };
    value
        .get("commands")
        .and_then(|commands| commands.get("summary"))
        .is_some()
}

fn retired_auto_triage_notice(projects_path: &Path) -> Option<String> {
    if !crate::app_records::projects::pins::retired_auto_triage_set() {
        return None;
    }
    Some(format!(
        "The project auto-triage setting is no longer read: triage starts from the sidebar. You can remove it from {}.",
        projects_path.display()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use er_core::projects_pins::{ProjectRecord, ProjectsFile};

    #[test]
    fn legacy_root_notice_names_the_base_and_the_old_config() {
        let base = std::path::PathBuf::from("/data/easy-review");
        let with_config = [base.join("repos"), base.join("config.toml")];
        let text = legacy_root_notice(&base, &with_config, false).expect("a notice");
        assert!(text.contains("/data/easy-review"), "{text}");
        assert!(text.contains("/data/easy-review/config.toml"), "{text}");
        assert!(!text.contains("project list"), "{text}");

        let without_config = [base.join("repos")];
        let text = legacy_root_notice(&base, &without_config, false).expect("a notice");
        assert!(text.contains("/data/easy-review"), "{text}");
        assert!(!text.contains("config.toml"), "{text}");

        let text = legacy_root_notice(&base, &without_config, true).expect("a notice");
        assert!(text.contains("project list was imported"), "{text}");
    }

    #[test]
    fn the_notice_imports_the_old_project_list() {
        let store = tempfile::tempdir().unwrap();
        let config = tempfile::tempdir().unwrap();
        let legacy_dir = config.path().join("er");
        std::fs::create_dir_all(&legacy_dir).unwrap();
        std::fs::write(
            legacy_dir.join("projects.json"),
            r#"{"active_id":null,"projects":[{"id":"p1","name":"One","root_path":"/repos/one"}]}"#,
        )
        .unwrap();
        let config_dir = config.path().to_string_lossy().into_owned();
        er_store::root::with_test_storage_root(store.path(), || {
            er_store::root::with_var("ER_LEGACY_CONFIG_DIR", config_dir, || {
                let record =
                    er_store::kinds::projects_pins::projects_artifact_path().expect("a path");
                assert!(!record.exists());
                assert_eq!(notice(), None, "the override has no previous version");
                assert!(record.exists(), "the old project list was not imported");
            });
        });
    }

    #[test]
    fn the_retired_summary_key_is_seen_in_the_raw_file() {
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join("config.toml");

        std::fs::write(&path, "[commands]\nsummary = \"claude -p\"\n").unwrap();
        assert!(retired_summary_command_set(&path));

        std::fs::write(&path, "[commands]\ntest = \"cargo test\"\n").unwrap();
        assert!(!retired_summary_command_set(&path));

        assert!(!retired_summary_command_set(
            &dir.path().join("missing.toml")
        ));

        std::fs::write(&path, "{ not toml").unwrap();
        assert!(!retired_summary_command_set(&path));
    }

    #[test]
    fn a_seen_legacy_notice_does_not_hide_the_auto_triage_notice() {
        let base = tempfile::tempdir().unwrap();
        let root = base.path().join("v1");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join(LEGACY_ROOT_MARKER), b"").unwrap();
        er_store::root::with_test_storage_root(&root, || {
            let mut record = ProjectRecord {
                id: "p1".into(),
                ..Default::default()
            };
            record
                .extra
                .insert("auto_triage".into(), serde_json::Value::Bool(true));
            let key = er_store::layout::app_key::<ProjectsFile>().unwrap();
            er_store::layout::store()
                .write_durable(
                    &key,
                    &ProjectsFile {
                        projects: vec![record],
                        active_id: None,
                    },
                )
                .unwrap();
            let text = notice_in(base.path(), &root).expect("a notice");
            assert!(text.contains("auto-triage"), "{text}");
            assert!(!text.contains("starts with empty storage"), "{text}");
        });
    }

    #[test]
    fn the_helper_never_names_a_registered_kind() {
        let production = include_str!("first_launch.rs")
            .split("#[cfg(test)]")
            .next()
            .unwrap_or_default();
        let registry = crate::store_registry::registry();
        for literal in production.split('"').skip(1).step_by(2) {
            if literal.is_empty() {
                continue;
            }
            assert!(
                registry.kind_for(std::path::Path::new(literal)).is_none(),
                "first_launch.rs names the registered kind for {literal}"
            );
        }
    }
}
