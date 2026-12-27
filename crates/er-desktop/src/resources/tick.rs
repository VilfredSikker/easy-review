use std::collections::BTreeSet;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::Duration;

use er_service::Command;

use crate::cadence::{self, Window};
use crate::service::actor_key;
use crate::state::DesktopState;

pub const INTERVAL: Duration = Duration::from_secs(2);

pub struct TickWake(Sender<()>);

impl TickWake {
    pub fn wake(&self) {
        let _ = self.0.send(());
    }
}

pub fn spawn(desktop: DesktopState, interval: Duration) -> TickWake {
    let (tx, wakes) = mpsc::channel();
    // ADR 0163
    let _ = std::thread::Builder::new().spawn(move || loop {
        match wakes.recv_timeout(interval) {
            Ok(()) | Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        while wakes.try_recv().is_ok() {}
        run(&desktop);
    });
    TickWake(tx)
}

pub fn follow_revisions(
    desktop: DesktopState,
    interval: Duration,
    stop: &AtomicBool,
    emit: &dyn Fn(u64, u64),
) {
    let counter = Arc::clone(&desktop.desktop_revision);
    let wake = spawn(desktop, interval);
    crate::revision_watcher::follow(&counter, stop, emit, &|| wake.wake());
}

pub fn run(desktop: &DesktopState) {
    run_for(desktop, cadence::shared().window());
}

pub fn run_for(desktop: &DesktopState, window: Window) {
    reload_loaded_tabs(desktop);
    crate::task_hooks::poll(desktop);
    crate::resources::repo_findings::wake_if_moved(desktop);
    if window != Window::Hidden {
        if let Some((root, base)) = warm_target(desktop) {
            hold_worktrees(desktop, &root, &base);
        }
    }
    desktop
        .app_owner
        .watch_heads(&*desktop.ports.git, desktop.service.repo_setups());
    desktop.app_owner.publish();
}

fn warm_target(desktop: &DesktopState) -> Option<(String, String)> {
    let tabs = desktop.service.registry().tabs_view();
    let active = tabs.active_entry()?;
    let content = desktop
        .service
        .tab_content(active.key, &active.descriptor)?;
    Some((
        content.tab.repo_root.clone(),
        content.tab.base_branch.clone(),
    ))
}

fn hold_worktrees(desktop: &DesktopState, root: &str, base: &str) {
    let (github, git) = (&*desktop.ports.github, &*desktop.ports.git);
    let rows =
        er_service::app_records::meta_refresh::build_worktrees(github, git, root, base, root);
    let open: BTreeSet<String> = desktop
        .service
        .registry()
        .tabs_view()
        .tabs
        .iter()
        .map(|tab| tab.descriptor.repo_root.clone())
        .collect();
    let rows = er_service::app_records::app_owner::worktree_rows(rows);
    desktop.app_owner.hold_worktrees(root, rows, &open);
}

pub fn reload_loaded_tabs(desktop: &DesktopState) -> usize {
    let tabs = desktop.service.registry().tabs_view();
    tabs.tabs
        .iter()
        .filter(|entry| {
            desktop
                .service
                .tab_content(entry.key, &entry.descriptor)
                .is_some()
        })
        .filter(|entry| {
            let command = Command::ReloadSidecars { key: entry.key };
            desktop
                .service
                .post_if_started(&actor_key(&entry.descriptor), command)
        })
        .count()
}
