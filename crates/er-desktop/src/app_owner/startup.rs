//! The sidebar steps `main.rs` runs, kept in the library so the tests run
//! the code the app runs. They read only what the registry and the settings
//! actor publish.

use std::sync::atomic::AtomicU64;
use std::sync::Arc;
use std::time::Duration;

use er_service::app_records::AppOwner;
use er_service::front_end::config::InboxConfig;

use crate::state::DesktopState;

/// How long the metadata loop waits before its next refresh: twice as long
/// while the active tab is a remote PR.
pub fn meta_refresh_interval(state: &DesktopState) -> Duration {
    let remote = state
        .service
        .registry()
        .tabs_view()
        .active_entry()
        .is_some_and(|tab| {
            tab.descriptor.kind == er_service::front_end::tabs_record::TabKind::RemotePr
        });
    Duration::from_secs(if remote { 120 } else { 60 })
}

/// The root the first metadata pass reads on the service path: the
/// registry's active tab's, read once the restore has run, or `fallback` when
/// that tab has no local root (a remote PR) or no tab is open.
pub fn launch_root(registry: &er_service::AppRegistry, fallback: Option<&str>) -> String {
    use er_service::front_end::tabs_record::TabKind;

    registry
        .tabs_view()
        .active_entry()
        .map(|tab| &tab.descriptor)
        .filter(|tab| tab.kind != TabKind::RemotePr && !tab.repo_root.is_empty())
        .map(|tab| tab.repo_root.clone())
        .or_else(|| fallback.map(str::to_string))
        .unwrap_or_default()
}

/// The active tab's PR as `(owner/repo, number)` for the head probe.
/// None when the tab shows no PR or its origin cannot be resolved, which skips
/// this tick. The registry's active tab names it, so no lock skips one.
pub fn pr_head_probe_target(state: &DesktopState) -> Option<(String, u64)> {
    let (remote, number, root) = {
        let view = state.service.registry().tabs_view();
        let tab = &view.active_entry()?.descriptor;
        let remote = match (&tab.kind, &tab.pr_owner, &tab.pr_repo) {
            (er_service::front_end::tabs_record::TabKind::RemotePr, Some(owner), Some(repo)) => {
                Some(format!("{owner}/{repo}"))
            }
            _ => None,
        };
        (remote, tab.pr_number?, tab.repo_root.clone())
    };
    // A remote tab names its repository; a local PR tab resolves it from origin.
    if let Some(slug) = remote {
        return slug.split_once('/').map(|_| (slug.clone(), number));
    }
    if root.is_empty() {
        return None;
    }
    let ports = &state.ports;
    let (owner, repo) = ports.github.get_repo_info(&*ports.git, &root).ok()?;
    Some((format!("{owner}/{repo}"), number))
}

/// The inbox prefs the PR sweep and the setup hook's flush read, from the
/// settings actor's view, which owns the config.
pub fn inbox_prefs(state: &DesktopState) -> InboxConfig {
    settings_inbox_prefs(state)
}

/// The inbox prefs as the settings actor last published them.
pub fn settings_inbox_prefs(desktop: &DesktopState) -> InboxConfig {
    desktop.service.settings().view().config.inbox.clone()
}

/// Has the sidebar's owner build `inbox` with the settings actor's prefs.
/// A publish never starts the actor: until something starts it, the owner
/// holds the inbox it has.
pub fn read_inbox_prefs_from_settings(desktop: &DesktopState) {
    let service = std::sync::Arc::clone(&desktop.service);
    desktop.app_owner.read_inbox_prefs_from(move || {
        let settings = service.settings_if_started()?;
        Some(settings.view().config.inbox.clone())
    });
}

/// The setup hook's step: shows the inbox items the sweep added before the
/// window had a handle to notify through.
pub fn flush_pending_notifications(state: &DesktopState) {
    state.app_owner.flush_notifications(&inbox_prefs(state));
}

/// Registers the project of every tab the registry lists, and, while no
/// project is registered at all, the active tab's repository; then
/// publishes. It reads the registry's list, which holds every restored tab.
pub fn register_open_projects(state: &DesktopState) {
    use er_service::app_records::projects::{self, TabProjectRef};
    let owner = &state.app_owner;

    let view = state.service.registry().tabs_view();
    let refs: Vec<TabProjectRef> = view
        .tabs
        .iter()
        .map(|tab| TabProjectRef::from_descriptor(&tab.descriptor))
        .collect();
    let (github, git) = (&*state.ports.github, &*state.ports.git);
    owner.sync_projects_from_refs(github, git, &refs);
    if projects::load().projects.is_empty() {
        if let Some(tab) = view.active_entry() {
            let root = &tab.descriptor.repo_root;
            if !root.is_empty() {
                let _ = owner.auto_register(github, git, root);
            }
        }
    }
    owner.publish();
}

/// Runs the owner's inbox sweep after a PR-list refresh, and bumps the
/// desktop revision for each change it reports.
pub fn sweep_inbox(
    owner: &AppOwner,
    github: &dyn er_service::front_end::github::GitHub,
    desktop_revision: &Arc<AtomicU64>,
    prefs: &InboxConfig,
    refresh_failed: Option<(String, String)>,
) {
    for reason in owner.sweep_inbox(github, prefs, refresh_failed) {
        crate::profile_log::bump_desktop_revision(desktop_revision, reason);
    }
}

pub fn active_pr(state: &DesktopState) -> Option<crate::cadence::ActivePr> {
    use er_service::front_end::tabs_record::TabKind;
    let view = state.service.registry().tabs_view();
    let tab = &view.active_entry()?.descriptor;
    tab.pr_number?;
    let slug = match (&tab.kind, &tab.pr_owner, &tab.pr_repo) {
        (TabKind::RemotePr, Some(owner), Some(repo)) => Some(format!("{owner}/{repo}")),
        _ => None,
    };
    Some(crate::cadence::ActivePr {
        remote: slug.and_then(|slug| project_remote(&slug)),
    })
}

fn project_remote(slug: &str) -> Option<String> {
    use er_service::app_records::projects;
    let wanted = projects::normalize_remote_slug(slug);
    projects::load()
        .projects
        .into_iter()
        .filter_map(|project| project.remote)
        .find(|remote| projects::normalize_remote_slug(remote) == wanted)
}

pub fn list_age(
    fetched_at: &er_service::app_records::pr_cache::PrCacheFetchedAtMap,
    remote: &str,
) -> Option<Duration> {
    use er_service::app_records::projects::normalize_remote_slug;
    let wanted = normalize_remote_slug(remote);
    let at = fetched_at
        .lock()
        .ok()?
        .iter()
        .find(|(key, _)| normalize_remote_slug(key) == wanted)
        .map(|(_, at)| *at)?;
    let now = er_service::clock::now_epoch_ms();
    Some(Duration::from_millis(now.saturating_sub(at)))
}
