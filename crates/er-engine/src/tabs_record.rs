//! Tab persistence — stores the open tab list as the app's `tabs` record in
//! the artifact store so the multi-tab layout survives app restart.
//!
//! A tab is reconstructed from a [`TabDescriptor`]: enough to recreate the
//! `TabState` via one of the engine's constructors (`new`, `new_local_branch`,
//! `new_remote`). Heavy state (diff content, AI sidecar files) is not persisted
//! — it's rederived on launch.
//!
//! The record lives in the engine's always-compiled half, where the service's
//! app registry saves it.

use anyhow::Result;
use er_store::Loaded;

pub use er_core::tabs_record::{TabDescriptor, TabKind, TabsFile};

pub(crate) fn register(registry: &mut er_store::Registry) -> Result<(), er_store::StoreError> {
    registry.register::<TabsFile>()
}

pub fn save_tabs(tabs: &[TabDescriptor], active_idx: usize) -> Result<()> {
    let key = crate::store_registry::app_key::<TabsFile>()?;
    let file = TabsFile {
        tabs: tabs.to_vec(),
        active_idx,
    };
    crate::store_registry::store().write(&key, &file)?;
    Ok(())
}

/// Load persisted tabs. Returns `None` if the record is missing or unreadable —
/// callers fall back to the default single-tab launch.
pub fn load_tabs() -> Option<TabsFile> {
    let key = crate::store_registry::app_key::<TabsFile>().ok()?;
    match crate::store_registry::store().read(&key).ok()? {
        Loaded::Found(stored) => Some(stored.value),
        Loaded::Absent | Loaded::Unreadable(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_serializes_and_deserializes() {
        let tabs = vec![
            TabDescriptor {
                kind: TabKind::Working,
                repo_root: "/tmp/repo-a".to_string(),
                branch: None,
                pr_owner: None,
                pr_repo: None,
                pr_number: None,
                pr_head_ref: None,
                base_ref: None,
                extra: serde_json::Map::new(),
            },
            TabDescriptor {
                kind: TabKind::LocalBranch,
                repo_root: "/tmp/repo-a".to_string(),
                branch: Some("feat/x".to_string()),
                pr_owner: None,
                pr_repo: None,
                pr_number: None,
                pr_head_ref: None,
                base_ref: None,
                extra: serde_json::Map::new(),
            },
            TabDescriptor {
                kind: TabKind::RemotePr,
                repo_root: String::new(),
                branch: None,
                pr_owner: Some("octo".to_string()),
                pr_repo: Some("cat".to_string()),
                pr_number: Some(42),
                pr_head_ref: None,
                base_ref: None,
                extra: serde_json::Map::new(),
            },
            TabDescriptor {
                kind: TabKind::LocalPr,
                repo_root: "/tmp/repo-b".to_string(),
                branch: Some("feat/no-checkout".to_string()),
                pr_owner: None,
                pr_repo: None,
                pr_number: Some(1110),
                pr_head_ref: Some("refs/er/pr/1110/head".to_string()),
                base_ref: Some("origin/main".to_string()),
                extra: serde_json::Map::new(),
            },
        ];

        let dir = tempfile::tempdir().expect("tempdir");
        crate::storage::with_test_storage_root(dir.path(), || {
            save_tabs(&tabs, 1).expect("save");

            let loaded = load_tabs().expect("a saved record");

            assert_eq!(loaded.tabs.len(), 4);
            assert_eq!(loaded.tabs, tabs);
            assert_eq!(loaded.active_idx, 1);
        });
    }

    #[test]
    fn tabs_round_trip_through_store() {
        let dir = tempfile::tempdir().expect("tempdir");
        crate::storage::with_test_storage_root(dir.path(), || {
            let tabs = vec![TabDescriptor {
                kind: TabKind::RemotePr,
                repo_root: String::new(),
                branch: None,
                pr_owner: Some("octo".to_string()),
                pr_repo: Some("cat".to_string()),
                pr_number: Some(42),
                pr_head_ref: None,
                base_ref: None,
                extra: serde_json::Map::new(),
            }];
            save_tabs(&tabs, 0).expect("save");

            let loaded = load_tabs().expect("a saved record");
            assert_eq!(loaded.tabs, tabs);
            assert_eq!(loaded.active_idx, 0);
        });
    }

    /// The desktop keeps each tab's browser URL and layout in `tabs.json`, in
    /// keys the engine does not read. A record written before the move loads
    /// and saves back with the same payload (key order aside), those keys and
    /// any unknown key included, and the reloaded descriptors come back equal.
    #[test]
    fn the_tabs_record_round_trips_a_pre_p46_file() {
        let payload = serde_json::json!({
            "tabs": [{
                "kind": "remote_pr",
                "repo_root": "",
                "branch": "feat/browser",
                "pr_owner": "octo",
                "pr_repo": "cat",
                "pr_number": 42,
                "pr_head_ref": null,
                "base_ref": "main",
                "browser_url": "http://localhost:5173/review",
                "browser_layout": "split",
                "written_by_a_newer_build": true
            }],
            "active_idx": 0
        });
        let dir = tempfile::tempdir().expect("tempdir");
        crate::storage::with_test_storage_root(dir.path(), || {
            let path = crate::store_registry::app_path::<TabsFile>().expect("tabs path");
            std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
            let record = serde_json::json!({
                "kind": "tabs", "version": 1, "diff_hash": null, "producer": "host",
                "written_at": "2026-11-14T20:28:49Z", "payload": payload,
            });
            std::fs::write(&path, record.to_string()).expect("write record");

            let file = load_tabs().expect("the pre-P46 record loads");
            assert_eq!(
                file.tabs[0].extra.get("browser_layout"),
                Some(&serde_json::json!("split")),
                "the desktop's keys load into the open map"
            );
            save_tabs(&file.tabs, file.active_idx).expect("save");
            let saved: serde_json::Value =
                serde_json::from_slice(&std::fs::read(&path).expect("read")).expect("json");
            assert_eq!(saved["payload"], payload, "the saved payload changed");
            assert_eq!(load_tabs().expect("reload").tabs, file.tabs);
        });
    }
}
