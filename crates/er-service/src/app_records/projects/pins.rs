use anyhow::{bail, Context, Result};
use er_store::kinds::projects_pins::load;
#[cfg(test)]
use er_store::kinds::projects_pins::update;
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub use er_core::projects_pins::{ProjectRecord, ProjectsFile, SavedPrEntry};

#[cfg(test)]
const MAX_PR_HISTORY: usize = 50;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PinnedPr {
    pub number: u64,
    pub saved_at_ms: u64,
    #[serde(default)]
    pub title: String,
}

pub(crate) fn retired_auto_triage_set() -> bool {
    load().projects.iter().any(|project| {
        project
            .extra
            .get("auto_triage")
            .and_then(Value::as_bool)
            .unwrap_or(false)
    })
}

fn valid_remote_slug(remote: &str) -> Option<String> {
    er_github::RepoSlug::parse(remote).map(|slug| slug.key())
}

#[cfg(test)]
fn sanitize_id(name: &str) -> String {
    let s: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    let trimmed = s.trim_matches('-').to_string();
    if trimmed.is_empty() {
        "project".to_string()
    } else {
        trimmed
    }
}

pub fn review_ignore_globs_for_repo(repo_root: &str, remote: Option<&str>) -> Vec<String> {
    er_core::projects_pins::review_ignore_globs_in(&load(), repo_root, remote, valid_remote_slug)
}

fn find_project_by_id<'a>(file: &'a ProjectsFile, project_id: &str) -> Option<&'a ProjectRecord> {
    file.projects.iter().find(|p| p.id == project_id)
}

fn project_by_id(project_id: &str) -> Result<(String, String)> {
    let file = load();
    let project = find_project_by_id(&file, project_id)
        .with_context(|| format!("Project not found: {project_id}"))?;
    Ok((project.id.clone(), project.name.clone()))
}

fn find_by_remote(file: &ProjectsFile, remote: &str) -> Result<Option<(String, String)>> {
    for project in &file.projects {
        let existing = project.remote.as_deref().and_then(valid_remote_slug);
        if existing.as_deref() == Some(remote) {
            if project.id.is_empty() {
                bail!("project for {remote} has empty id");
            }
            let name = if project.name.is_empty() {
                remote.to_string()
            } else {
                project.name.clone()
            };
            return Ok(Some((project.id.clone(), name)));
        }
    }
    Ok(None)
}

pub fn find_project_for_remote(owner: &str, repo: &str) -> Result<Option<(String, String)>> {
    let remote = valid_remote_slug(&format!("{owner}/{repo}"))
        .with_context(|| format!("invalid GitHub remote slug: {owner}/{repo}"))?;
    find_by_remote(&load(), &remote)
}

#[cfg(test)]
fn unique_remote_project_id(file: &ProjectsFile, remote: &str) -> String {
    let base_id = format!("remote-{}", sanitize_id(remote));
    let mut unique_id = base_id.clone();
    let mut n = 2;
    while file.projects.iter().any(|p| p.id == unique_id) {
        unique_id = format!("{base_id}-{n}");
        n += 1;
    }
    unique_id
}

#[cfg(test)]
pub fn ensure_project_for_remote(owner: &str, repo: &str) -> Result<(String, String)> {
    let remote = valid_remote_slug(&format!("{owner}/{repo}"))
        .with_context(|| format!("invalid GitHub remote slug: {owner}/{repo}"))?;
    let mut found: Option<(String, String)> = None;
    update(|file| {
        if let Some(existing) = find_by_remote(file, &remote)? {
            found = Some(existing);
            return Ok(true);
        }
        let id = unique_remote_project_id(file, &remote);
        file.projects.push(ProjectRecord {
            id: id.clone(),
            name: remote.clone(),
            root_path: String::new(),
            remote: Some(remote.clone()),
            ..Default::default()
        });
        found = Some((id, remote.clone()));
        Ok(true)
    })?;
    found.context("project was not created")
}

#[cfg(test)]
pub fn resolve_project_for_pin(
    project_id: Option<&str>,
    owner: &str,
    repo: &str,
) -> Result<(String, String)> {
    match project_id {
        Some(id) => project_by_id(id),
        None => ensure_project_for_remote(owner, repo),
    }
}

pub fn resolve_project_for_list(
    project_id: Option<&str>,
    owner: &str,
    repo: &str,
) -> Result<Option<(String, String)>> {
    if let Some(id) = project_id {
        return project_by_id(id).map(Some);
    }
    find_project_for_remote(owner, repo)
}

#[cfg(test)]
pub fn pin_pr(project_id: &str, number: u64, title: &str) -> Result<PinnedPr> {
    let entry = PinnedPr {
        number,
        saved_at_ms: er_core::clock::now_epoch_ms(),
        title: title.to_string(),
    };
    let mut written = false;
    update(|file| {
        let project = file
            .projects
            .iter_mut()
            .find(|p| p.id == project_id)
            .with_context(|| format!("Project not found: {project_id}"))?;
        project.saved_prs.retain(|e| e.number != number);
        project.saved_prs.insert(
            0,
            SavedPrEntry {
                number: entry.number,
                saved_at_ms: entry.saved_at_ms,
                title: entry.title.clone(),
            },
        );
        project.saved_prs.truncate(MAX_PR_HISTORY);
        written = true;
        Ok(true)
    })?;
    if !written {
        bail!("Project not found: {project_id}");
    }
    Ok(entry)
}

#[cfg(test)]
pub fn unpin_pr(project_id: &str, number: u64) -> Result<bool> {
    let mut removed = false;
    update(|file| {
        let project = file
            .projects
            .iter_mut()
            .find(|p| p.id == project_id)
            .with_context(|| format!("Project not found: {project_id}"))?;
        let before = project.saved_prs.len();
        project.saved_prs.retain(|e| e.number != number);
        removed = project.saved_prs.len() != before;
        Ok(removed)
    })?;
    Ok(removed)
}

fn saved_prs(project_id: &str) -> Result<Vec<PinnedPr>> {
    let file = load();
    let project = find_project_by_id(&file, project_id)
        .with_context(|| format!("Project not found: {project_id}"))?;
    Ok(project
        .saved_prs
        .iter()
        .map(|entry| PinnedPr {
            number: entry.number,
            saved_at_ms: entry.saved_at_ms,
            title: entry.title.clone(),
        })
        .collect())
}

pub fn list_pinned(project_id: &str) -> Result<Vec<PinnedPr>> {
    saved_prs(project_id)
}

pub fn pinned_numbers(project_id: &str) -> std::collections::HashSet<u64> {
    list_pinned(project_id)
        .map(|v| v.into_iter().map(|e| e.number).collect())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn with_temp_store<F: FnOnce()>(f: F) {
        let dir = tempfile::tempdir().unwrap();
        er_store::root::with_test_storage_root(dir.path(), f);
    }

    fn write_projects(file: &ProjectsFile) {
        let key = er_store::layout::app_key::<ProjectsFile>().unwrap();
        er_store::layout::store().write_durable(&key, file).unwrap();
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
    fn pin_unpin_list_round_trip() {
        with_temp_store(|| {
            let (id, name) = ensure_project_for_remote("Acme", "Widgets").unwrap();
            assert_eq!(name, "acme/widgets");
            assert!(id.starts_with("remote-"));

            let pinned = pin_pr(&id, 42, "Fix thing").unwrap();
            assert_eq!(pinned.number, 42);
            assert_eq!(pinned.title, "Fix thing");

            let list = list_pinned(&id).unwrap();
            assert_eq!(list.len(), 1);
            assert_eq!(list[0].number, 42);

            pin_pr(&id, 7, "Other").unwrap();
            pin_pr(&id, 42, "Fix thing v2").unwrap();
            let list = list_pinned(&id).unwrap();
            assert_eq!(list.len(), 2);
            assert_eq!(list[0].number, 42);
            assert_eq!(list[0].title, "Fix thing v2");
            assert_eq!(list[1].number, 7);

            assert!(unpin_pr(&id, 42).unwrap());
            assert!(!unpin_pr(&id, 42).unwrap());
            let list = list_pinned(&id).unwrap();
            assert_eq!(list.len(), 1);
            assert_eq!(list[0].number, 7);
        });
    }

    #[test]
    fn preserves_unknown_project_fields() {
        with_temp_store(|| {
            let mut extra = serde_json::Map::new();
            extra.insert("custom_future_field".into(), json!({"nested": true}));
            extra.insert("auto_triage".into(), json!(true));
            extra.insert("auto_triage_when".into(), json!("new-only"));
            let mut record = project("p1", "/tmp/widgets", Some("acme/widgets"), &[]);
            record.name = "Widgets".into();
            record.tracked_prs = vec![99];
            record.extra = extra;
            write_projects(&ProjectsFile {
                projects: vec![record],
                active_id: Some("p1".into()),
            });

            pin_pr("p1", 5, "Pinned").unwrap();

            let loaded = load();
            let p = &loaded.projects[0];
            assert_eq!(p.tracked_prs, vec![99]);
            assert_eq!(p.extra["auto_triage"], json!(true));
            assert_eq!(p.extra["auto_triage_when"], json!("new-only"));
            assert_eq!(p.extra["custom_future_field"], json!({"nested": true}));
            assert_eq!(p.root_path, "/tmp/widgets");
            assert_eq!(p.saved_prs.len(), 1);
            assert_eq!(p.saved_prs[0].number, 5);
            assert_eq!(loaded.active_id.as_deref(), Some("p1"));
        });
    }

    #[test]
    fn ensure_reuses_existing_remote_project() {
        with_temp_store(|| {
            let (id1, _) = ensure_project_for_remote("acme", "widgets").unwrap();
            let (id2, _) = ensure_project_for_remote("ACME", "Widgets").unwrap();
            assert_eq!(id1, id2);
            assert_eq!(load().projects.len(), 1);
        });
    }

    #[test]
    fn resolve_explicit_project_id() {
        with_temp_store(|| {
            let mut record = project("local-1", "/x", Some("acme/widgets"), &[]);
            record.name = "Local".into();
            write_projects(&ProjectsFile {
                projects: vec![record],
                active_id: None,
            });
            let (id, name) = resolve_project_for_pin(Some("local-1"), "acme", "widgets").unwrap();
            assert_eq!(id, "local-1");
            assert_eq!(name, "Local");
        });
    }

    #[test]
    fn review_ignore_globs_root_match_wins_even_when_empty() {
        with_temp_store(|| {
            write_projects(&ProjectsFile {
                projects: vec![
                    project("a", "/other", Some("acme/widgets"), &["remote/**"]),
                    project("b", "/repo", Some("other/repo"), &[]),
                    project("c", "/repo", None, &["later/**"]),
                ],
                active_id: None,
            });

            assert!(review_ignore_globs_for_repo("/repo", Some("acme/widgets")).is_empty());
            assert_eq!(
                review_ignore_globs_for_repo("/unmatched", Some("acme/widgets")),
                vec!["remote/**"]
            );
        });
    }

    #[test]
    fn review_ignore_globs_remote_accepts_https_ssh_and_slug_forms() {
        with_temp_store(|| {
            write_projects(&ProjectsFile {
                projects: vec![project(
                    "a",
                    "",
                    Some("ACME/Widgets.git"),
                    &["generated/**"],
                )],
                active_id: None,
            });

            for remote in [
                "https://github.com/acme/widgets.git",
                "git@github.com:acme/widgets.git",
                "acme/widgets",
            ] {
                assert_eq!(
                    review_ignore_globs_for_repo("/repo", Some(remote)),
                    vec!["generated/**"]
                );
            }
            assert!(
                review_ignore_globs_for_repo("/repo", Some("github.com/acme/widgets")).is_empty()
            );
            assert!(review_ignore_globs_for_repo("/repo", None).is_empty());
        });
    }

    #[test]
    fn review_ignore_globs_defaults_missing_field() {
        with_temp_store(|| {
            write_projects(&ProjectsFile {
                projects: vec![
                    project("a", "/mixed", None, &["one/**", "two.txt"]),
                    project("b", "/missing", None, &[]),
                ],
                active_id: None,
            });

            assert_eq!(
                review_ignore_globs_for_repo("/mixed", None),
                vec!["one/**", "two.txt"]
            );
            assert!(review_ignore_globs_for_repo("/missing", None).is_empty());
        });
    }

    #[test]
    fn review_ignore_globs_returns_empty_for_missing_unreadable_or_malformed_store() {
        with_temp_store(|| {
            assert!(review_ignore_globs_for_repo("/repo", None).is_empty());

            let path = er_store::kinds::projects_pins::projects_artifact_path().unwrap();
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, b"{").unwrap();
            assert!(review_ignore_globs_for_repo("/repo", None).is_empty());

            std::fs::remove_file(&path).unwrap();
            std::fs::create_dir(&path).unwrap();
            assert!(review_ignore_globs_for_repo("/repo", None).is_empty());
        });
    }

    #[test]
    fn review_ignore_globs_empty_root_does_not_match_empty_repo_root() {
        with_temp_store(|| {
            write_projects(&ProjectsFile {
                projects: vec![project("a", "", None, &["ignored/**"])],
                active_id: None,
            });

            assert!(review_ignore_globs_for_repo("", None).is_empty());
        });
    }

    fn with_legacy_env<F: FnOnce(&std::path::Path, &std::path::Path)>(f: F) {
        let store = tempfile::tempdir().unwrap();
        let config = tempfile::tempdir().unwrap();
        let store_path = store.path().to_path_buf();
        let config_path = config.path().to_path_buf();
        er_store::root::with_test_storage_root(&store_path, || {
            er_store::root::with_var(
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
    fn a_pin_before_load_still_imports_the_old_list() {
        with_legacy_env(|_store, config| {
            write_legacy(config, &legacy_json());

            let (id, _) = ensure_project_for_remote("Acme", "New").unwrap();

            let file = load();
            let ids: Vec<&str> = file.projects.iter().map(|p| p.id.as_str()).collect();
            assert_eq!(id, "remote-acme-new");
            assert!(ids.contains(&"remote-acme-new"), "{ids:?}");
            assert!(ids.contains(&"p1"), "legacy projects lost: {ids:?}");
            assert!(ids.contains(&"p2"), "legacy projects lost: {ids:?}");
        });
    }
}
