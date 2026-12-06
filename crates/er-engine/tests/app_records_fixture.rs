#![expect(
    clippy::unwrap_used,
    reason = "integration-test scaffolding: a failed setup step should abort the test"
)]

use std::path::{Path, PathBuf};

use er_core::tabs_record::TabsFile;
use er_engine::projects_pins::{self, ProjectsFile};
use er_engine::store_registry::app_path;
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
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf()
}

fn install(name: &str) -> PathBuf {
    let dir = app_dir();
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(name);
    std::fs::write(&path, fixture(name)).unwrap();
    path
}

fn record(path: &Path) -> Value {
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

fn payload_of(name: &str) -> Value {
    serde_json::from_str::<Value>(&fixture(name)).unwrap()["payload"].clone()
}

fn scoped(f: impl FnOnce()) {
    let dir = tempfile::tempdir().unwrap();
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

        projects_pins::update(|_: &mut ProjectsFile| Ok(true)).unwrap();
        assert_eq!(record(&path)["payload"], payload_of("projects.json"));
    });
}
