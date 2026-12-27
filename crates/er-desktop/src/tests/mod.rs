use er_service::test_support::er_github;
use std::collections::HashMap;
use std::sync::atomic::AtomicU64;

use crate::state::DesktopState;

mod activity_resource_tests;
mod ai_ask_tests;
mod annotation_write_tests;
mod annotations_resource_tests;
mod arch_resource_tests;
mod arena_resource_tests;
mod arena_wire_tests;
mod browser_annotation_write_tests;
mod browser_draft_capture_tests;
mod browser_draft_tests;
mod browser_messages_tests;
mod capability_tests;
mod content_route_tests;
mod diff_command_tests;
mod diff_resource_tests;
mod direct_tests;
mod finding_write_tests;
mod flow_resource_tests;
mod flow_wire_tests;
mod github_sender_tests;
mod hunks_tests;
mod knowledge_resource_tests;
mod log_resource_tests;
mod memory_proposal_tests;
mod pr_resource_tests;
mod preview_tests;
mod repo_home_stub_tests;
mod repo_setup_settings_tests;
mod resource_tests;
mod reviewed_resource_tests;
mod session_resource_tests;
mod settings_resource_tests;
mod setup_undo_tests;
mod sidebar_inbox_tests;
mod sidebar_pr_tests;
mod sidebar_tests;
mod sync_command_tests;
mod tab_key_tests;
mod tab_load_tests;
mod tab_menu_tests;
mod tab_resource_tests;
mod task_tests;
mod terminal_tests;
mod the_split_files_are_gone;
mod watcher_tests;
mod workspace_key_tests;

pub(crate) struct ReviewFlowTestDir(tempfile::TempDir);

impl ReviewFlowTestDir {
    pub(crate) fn new() -> Self {
        Self(tempfile::tempdir().expect("review flow test dir"))
    }

    pub(crate) fn path(&self) -> &std::path::Path {
        self.0.path()
    }
}

#[cfg(test)]
fn git_fixture_command(repo: &std::path::Path, args: &[&str]) {
    let output = std::process::Command::new("git")
        .args(args)
        .current_dir(repo)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "git {:?} failed: {}",
        args,
        String::from_utf8_lossy(&output.stderr)
    );
}

pub(crate) fn review_flow_test_state(dir: &ReviewFlowTestDir) -> DesktopState {
    use std::sync::{Arc, Mutex};

    let desktop_revision = Arc::new(AtomicU64::new(0));
    let pr_cache = Arc::new(Mutex::new(HashMap::new()));
    let gh_user = Arc::new(Mutex::new(None));
    let app_owner = Arc::new(er_service::app_records::AppOwner::new(
        Default::default(),
        Arc::clone(&pr_cache),
        Default::default(),
        Arc::clone(&gh_user),
        Default::default(),
    ));
    let watch_status = Arc::new(Mutex::new(crate::watcher::WatchStatusRecord::default()));
    let desktop = DesktopState {
        ports: er_github::Ports::for_test(),
        service: crate::service::test_host(
            er_github::Ports::for_test(),
            dir.path().join("settings").join("config.toml"),
            &app_owner,
        ),
        view: Default::default(),
        app_owner,
        terminals: Arc::new(Mutex::new(HashMap::new())),
        pending_ai_replies: Default::default(),
        desktop_revision,
        watch_status,
        tauri_app_handle: Arc::new(Mutex::new(None)),
        auto_triage_in_flight: Arc::new(Mutex::new(std::collections::HashSet::new())),
        line_commits_cache: Arc::default(),
        log_cache: Default::default(),
        repo_findings: Default::default(),
        knowledge_freshness: Arc::default(),
        arch: Arc::new(er_service::arch::resource::ArchResources::new(
            er_service::arch::ArchRunner::on_path(
                dir.path().join("arch-tools"),
                std::env::var_os("PATH").unwrap_or_default(),
            ),
        )),
        session: Default::default(),
        live_jobs: Default::default(),
        live_tabs: Default::default(),
        pending_reviews: Default::default(),
    };
    crate::app_owner::startup::read_inbox_prefs_from_settings(&desktop);
    desktop
}

/// Runs `body` on another thread. A body that blocks trips the deadline
/// instead of hanging the suite.
fn on_a_thread<T: Send + 'static>(
    state: &DesktopState,
    what: &str,
    body: impl FnOnce(&DesktopState) -> T + Send + 'static,
) -> T {
    use std::time::Duration;

    let (done_tx, done_rx) = std::sync::mpsc::channel();
    let calling_state = state.clone();
    std::thread::spawn(move || {
        let _ = done_tx.send(body(&calling_state));
    });
    let Ok(result) = done_rx.recv_timeout(Duration::from_secs(10)) else {
        panic!("{what} did not return");
    };
    result
}

fn active_key(state: &DesktopState) -> er_service::front_end::TabKey {
    let active = state.service.registry().tabs_view().active;
    active.unwrap_or_else(|| panic!("no active tab"))
}

/// er-desktop builds one path. A `v1-service` feature in its manifest
/// would bring back a build without the service, which the page cannot
/// read; the flag stays on er-tui alone.
#[test]
fn the_manifest_declares_no_v1_service_feature() {
    let manifest = include_str!("../../Cargo.toml");
    assert!(
        !manifest.contains("v1-service"),
        "er-desktop's Cargo.toml names v1-service"
    );
}
