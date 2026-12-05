//! Records written before the app record kinds moved to er-core still read
//! back and save with the same payload. The files under
//! `fixtures/app_records/` are the stored format as the engine wrote it.

use std::path::{Path, PathBuf};
use std::time::Duration;

use er_engine::pr_open_cache::{load_persisted_pr_open_cache, save_persisted_pr_open_cache};
use er_engine::projects_pins::{self, ProjectsFile};
use er_engine::release_update::{load_cached_release, save_cached_release};
use er_engine::store_registry::app_path;
use er_engine::tabs_record::{load_tabs, save_tabs, TabKind, TabsFile};
use serde_json::Value;

fn fixture(name: &str) -> String {
    let path = format!(
        "{}/tests/fixtures/app_records/{name}",
        env!("CARGO_MANIFEST_DIR")
    );
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"))
}

fn app_dir() -> PathBuf {
    app_path::<TabsFile>()
        .expect("tabs path")
        .parent()
        .expect("app dir")
        .to_path_buf()
}

fn install(name: &str) -> PathBuf {
    let dir = app_dir();
    std::fs::create_dir_all(&dir).expect("mkdir");
    let path = dir.join(name);
    std::fs::write(&path, fixture(name)).expect("write fixture");
    path
}

fn record(path: &Path) -> Value {
    serde_json::from_slice(&std::fs::read(path).expect("read record")).expect("record json")
}

fn payload_of(name: &str) -> Value {
    serde_json::from_str::<Value>(&fixture(name)).expect("fixture json")["payload"].clone()
}

fn scoped(f: impl FnOnce()) {
    let dir = tempfile::tempdir().expect("tempdir");
    er_engine::storage::with_test_storage_root(dir.path(), f);
}

#[test]
fn the_projects_record_reads_and_saves_with_the_same_payload() {
    scoped(|| {
        let path = install("projects.json");
        let file = projects_pins::load();
        assert_eq!(file.active_id.as_deref(), Some("easy-review"));
        let project = &file.projects[0];
        assert_eq!(project.recent_prs[0].number, 10);
        assert_eq!(project.saved_prs[0].title, "Fix other");
        assert_eq!(project.auto_triage_max_diff_kb, 512);
        assert_eq!(project.extra["auto_triage"], Value::Bool(true));

        projects_pins::update(|_: &mut ProjectsFile| Ok(true)).expect("update");
        assert_eq!(record(&path)["payload"], payload_of("projects.json"));
    });
}

#[test]
fn the_tabs_record_reads_and_saves_with_the_same_payload() {
    scoped(|| {
        let path = install("tabs.json");
        let file = load_tabs().expect("the fixture loads");
        assert_eq!(file.active_idx, 2);
        assert_eq!(file.tabs[3].kind, TabKind::LocalPr);
        assert_eq!(file.tabs[2].extra["browser_layout"], "split");

        save_tabs(&file.tabs, file.active_idx).expect("save");
        assert_eq!(record(&path)["payload"], payload_of("tabs.json"));
    });
}

#[test]
fn the_pr_open_cache_reads_and_saves_with_the_same_payload() {
    scoped(|| {
        let path = install("pr-open-cache.json");
        let cache = load_persisted_pr_open_cache()
            .expect("load")
            .expect("the fixture loads");
        assert_eq!(cache.len(), 1);
        let entry = cache.values().next().expect("one entry");
        assert_eq!(entry.freshness.head_oid, "abc123");
        assert_eq!(entry.last_touched, 7);
        let data = entry.pr_data.as_ref().expect("overview");
        assert_eq!(data.checks[1].conclusion, None);
        assert_eq!(entry.pr_commits.as_ref().expect("commits")[0].adds, 10);

        save_persisted_pr_open_cache(&std::sync::Arc::new(std::sync::Mutex::new(cache)));
        assert_eq!(record(&path)["payload"], payload_of("pr-open-cache.json"));
    });
}

#[test]
fn the_update_check_reads_and_saves_the_same_release() {
    scoped(|| {
        let path = install("update-check.json");
        let release = load_cached_release(Duration::from_secs(u64::MAX / 2))
            .expect("the fixture loads");
        assert_eq!(release.tag, "v1.2.3");

        save_cached_release(&release).expect("save");
        let saved = record(&path)["payload"].clone();
        assert_eq!(saved["release"], payload_of("update-check.json")["release"]);
        let mut keys: Vec<&String> = saved.as_object().expect("object").keys().collect();
        keys.sort();
        assert_eq!(keys, ["checked_at_unix", "release"]);
    });
}
