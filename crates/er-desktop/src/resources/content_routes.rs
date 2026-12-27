//! The routes for a tab's content: open a tab, refresh its diff, switch its
//! mode, select or parse its files, mark them reviewed, close it.
//!
//! Each route takes its key from the app registry's active tab and its context
//! from that tab's published content (ADR 0071).

use std::sync::Arc;

use er_service::front_end::tab_identity::{DiffMode, TabIdentity};
use er_service::front_end::tabs_record::{TabDescriptor, TabKind};
use er_service::front_end::TabKey;
use er_service::{
    same_pr, AppCommand, Command, OpenTarget, Reply, TabContent, TabContext, TabEntry, TabsView,
};

use crate::service::actor_key;
use crate::state::DesktopState;
use er_service::app_records::projects;

struct Active {
    key: TabKey,
    tab: TabDescriptor,
}

fn active(state: &DesktopState) -> Result<Active, String> {
    let view = state.service.registry().tabs_view();
    let entry = view.active_entry().ok_or("No tab is open")?;
    Ok(Active {
        key: entry.key,
        tab: entry.descriptor.clone(),
    })
}

fn unexpected(reply: &Reply) -> String {
    format!("The workspace answered with an unexpected reply: {reply:?}")
}

fn send(state: &DesktopState, tab: &TabDescriptor, command: Command) -> Result<Reply, String> {
    state
        .service
        .send_and_wait(&actor_key(tab), command)
        .map_err(|error| error.to_string())
}

fn cleared(reply: Reply) -> Result<usize, String> {
    match reply {
        Reply::ContentLoaded {
            reviewed_cleared, ..
        } => Ok(reviewed_cleared),
        other => Err(unexpected(&other)),
    }
}

/// Loads `key` and waits for the reply. The claim keeps the activation
/// follower from posting a second load once this one is on its way; the
/// route loads either way, since it answers with the result. The follower
/// can still claim first, when the tab change that opened `key` reaches it
/// before this call: the actor then refuses whichever first load lands
/// second, and a refused load whose key now holds content has loaded.
fn load(state: &DesktopState, key: TabKey, tab: &TabDescriptor) -> Result<usize, String> {
    let _ = state.service.claim_load(key);
    let command = Command::LoadTab {
        key,
        tab: tab.clone(),
        mode: None,
    };
    match send(state, tab, command) {
        Ok(reply) => cleared(reply),
        Err(_) if state.service.tab_content(key, tab).is_some() => Ok(0),
        Err(error) => Err(error),
    }
}

fn active_content(state: &DesktopState) -> Result<(Active, Arc<TabContent>), String> {
    let active = active(state)?;
    let content = content_of(state, &active)?;
    Ok((active, content))
}

fn listed(state: &DesktopState, key: TabKey) -> Result<Active, String> {
    let view = state.service.registry().tabs_view();
    let entry = view
        .tabs
        .iter()
        .find(|entry| entry.key == key)
        .ok_or("no open tab has that key")?;
    Ok(Active {
        key,
        tab: entry.descriptor.clone(),
    })
}

fn content_of(state: &DesktopState, entry: &Active) -> Result<Arc<TabContent>, String> {
    if let Some(content) = state.service.tab_content(entry.key, &entry.tab) {
        return Ok(content);
    }
    load(state, entry.key, &entry.tab)?;
    state
        .service
        .tab_content(entry.key, &entry.tab)
        .ok_or_else(|| "The tab's content did not load".to_string())
}

pub(crate) fn open(state: &DesktopState, tab: TabDescriptor, replace: bool) -> Result<(), String> {
    let current = state.service.registry().tabs_view();
    if let Some(open) = current
        .tabs
        .iter()
        .find(|entry| same_pr(&entry.descriptor, &tab))
    {
        app_command(state, AppCommand::SelectTab { key: open.key })?;
        if state
            .service
            .tab_content(open.key, &open.descriptor)
            .is_none()
        {
            opened_load(state, open.key, &open.descriptor)?;
        }
        return Ok(());
    }
    let replaced = current.active_entry().filter(|_| replace).cloned();
    let command = match &replaced {
        Some(old) => AppCommand::ReplaceTab {
            key: old.key,
            tab: tab.clone(),
        },
        None => AppCommand::NewTab { tab: tab.clone() },
    };
    let view = app_command(state, command)?;
    if let Some(old) = replaced {
        drop_content(state, &old)?;
    }
    let key = view.active.ok_or("The new tab did not become active")?;
    opened_load(state, key, &tab)
}

fn opened_load(state: &DesktopState, key: TabKey, tab: &TabDescriptor) -> Result<(), String> {
    match load(state, key, tab) {
        Ok(_) => Ok(()),
        Err(_) if listed(state, key).is_err() => Ok(()),
        Err(error) => Err(error),
    }
}

pub(crate) fn app_command(state: &DesktopState, command: AppCommand) -> Result<TabsView, String> {
    let reply = state
        .service
        .registry()
        .send(command)
        .map_err(|error| error.to_string())?;
    match reply {
        Reply::Tabs(view) => Ok(view),
        other => Err(unexpected(&other)),
    }
}

/// Drops a closed or replaced tab's content on the actor that loaded it. An
/// actor that is not up holds no content and is not started for the drop.
fn drop_content(state: &DesktopState, entry: &TabEntry) -> Result<(), String> {
    let drop = Command::DropTab { key: entry.key };
    if let Some(dropped) = state
        .service
        .started(&actor_key(&entry.descriptor))
        .map(|actor| actor.send_and_wait(drop))
    {
        dropped.map_err(|error| error.to_string())?;
    }
    Ok(())
}

pub(crate) fn working_tab(repo_root: String) -> TabDescriptor {
    tab_of(TabKind::Working, repo_root)
}

pub(crate) fn branch_tab(project_id: &str, branch: String) -> Result<TabDescriptor, String> {
    let file = projects::load();
    let project = file
        .projects
        .iter()
        .find(|project| project.id == project_id)
        .ok_or_else(|| format!("Project not found: {project_id}"))?;
    Ok(TabDescriptor {
        branch: Some(branch),
        ..tab_of(TabKind::LocalBranch, project.root_path.clone())
    })
}

pub(crate) fn pr_tab(target: &OpenTarget) -> Result<TabDescriptor, String> {
    let (owner, repo, number) = match target {
        OpenTarget::PrUrl { url, .. } => {
            let pr = er_service::front_end::github::parse_github_pr_url(url)
                .ok_or_else(|| format!("Not a valid GitHub PR URL: {url}"))?;
            (pr.owner, pr.repo, pr.number)
        }
        OpenTarget::RemotePr {
            owner,
            repo,
            number,
            ..
        } => (owner.clone(), repo.clone(), *number),
        OpenTarget::PrReview {
            remote, pr_number, ..
        } => {
            let (owner, repo) = remote.split_once('/').unwrap_or_default();
            (owner.to_string(), repo.to_string(), *pr_number)
        }
    };
    let root = target.repo_root().to_string();
    let kind = if root.is_empty() {
        TabKind::RemotePr
    } else {
        TabKind::LocalPr
    };
    let remote = !owner.is_empty() && !repo.is_empty();
    Ok(TabDescriptor {
        pr_owner: remote.then_some(owner),
        pr_repo: remote.then_some(repo),
        pr_number: Some(number),
        ..tab_of(kind, root)
    })
}

fn tab_of(kind: TabKind, repo_root: String) -> TabDescriptor {
    TabDescriptor {
        kind,
        repo_root,
        branch: None,
        pr_owner: None,
        pr_repo: None,
        pr_number: None,
        pr_head_ref: None,
        base_ref: None,
        extra: serde_json::Map::new(),
    }
}

/// Closes the tab `key` names and drops its content. The descriptor is read
/// first, since the registry forgets it on close; an actor that is not up
/// holds no content and is not started for the drop.
pub(crate) fn close_key(state: &DesktopState, key: TabKey) -> Result<TabsView, String> {
    let view = state.service.registry().tabs_view();
    let entry = view
        .tabs
        .iter()
        .find(|tab| tab.key == key)
        .cloned()
        .ok_or("no open tab has that key")?;
    let closed = app_command(state, AppCommand::CloseTab { key: entry.key })?;
    drop_content(state, &entry)?;
    Ok(closed)
}

/// Refreshes `key`'s diff, or loads it if it never loaded, which is how a
/// tab whose first load failed tries again. Answers how many reviewed marks
/// the refresh cleared.
pub(crate) fn refresh_tab(state: &DesktopState, key: TabKey, force: bool) -> Result<usize, String> {
    let active = listed(state, key)?;
    if state.service.tab_content(active.key, &active.tab).is_none() {
        return load(state, active.key, &active.tab);
    }
    let command = Command::RefreshDiff {
        key,
        force,
        adopt_head_oid: None,
        background: false,
    };
    cleared(send(state, &active.tab, command)?)
}

#[derive(Debug)]
pub(crate) struct Synced {
    pub reviewed_cleared: usize,
    pub repo_root: String,
    /// The PR whose GitHub status the caller refreshes. The merge box compares
    /// that status with the synced head, so a stale one blocks the merge.
    pub status_key: Option<(String, String, u64)>,
}

/// Refetches `key`'s diff as a sync does, and lines the stale pill's
/// baselines up with what the pill compares: a PR tab adopts the PR list's
/// head, and a branch view records the base it just fetched as the probed one.
pub(crate) fn sync_tab(state: &DesktopState, key: TabKey) -> Result<Synced, String> {
    let active = listed(state, key)?;
    let content = content_of(state, &active)?;
    let adopt_head_oid = listed_head_oid(state, &content.tab.identity());
    let command = Command::RefreshDiff {
        key,
        force: true,
        adopt_head_oid,
        background: false,
    };
    let reviewed_cleared = cleared(send(state, &active.tab, command)?)?;
    // The refresh may have resolved the base again.
    let synced = state
        .service
        .tab_content(key, &active.tab)
        .unwrap_or(content);
    let tab = &synced.tab;
    let status_key = super::github_status_key::status_key_of_tab(state, &tab.identity());
    Ok(Synced {
        reviewed_cleared,
        repo_root: tab.repo_root.clone(),
        status_key,
    })
}

/// The views the workspace loads, by the names the page sends.
pub(crate) fn routed_mode(mode: &str) -> Option<DiffMode> {
    match mode {
        "branch" => Some(DiffMode::Branch),
        "unstaged" => Some(DiffMode::Unstaged),
        "staged" => Some(DiffMode::Staged),
        "history" => Some(DiffMode::History),
        "conflicts" => Some(DiffMode::Conflicts),
        "hidden" => Some(DiffMode::Hidden),
        "pr" | "pr_diff" => Some(DiffMode::PrDiff),
        "tour" => Some(DiffMode::Tour),
        _ => None,
    }
}

const SWITCH_TRIES: u8 = 3;

/// Shows `key` in `mode`, under the same feature gate as the active tab's
/// switch.
pub(crate) fn set_tab_mode(
    state: &DesktopState,
    key: TabKey,
    name: &str,
    mode: DiffMode,
    pr_number: Option<u64>,
) -> Result<(), String> {
    let features = state.service.settings().view().config.features.clone();
    if !feature_allows_mode_str(&features, name) {
        return Err(format!("'{name}' view is disabled in settings"));
    }
    let entry = listed(state, key)?;
    let overtakes = state
        .view
        .lock()
        .is_ok_and(|mut view| view.ask_mode(key, mode));
    let switched = switch_tab(state, &entry, mode, pr_number, overtakes);
    if let Ok(mut view) = state.view.lock() {
        view.switch_settled(key);
    }
    switched
}

fn switch_tab(
    state: &DesktopState,
    entry: &Active,
    mode: DiffMode,
    pr_number: Option<u64>,
    mut overtakes: bool,
) -> Result<(), String> {
    let key = entry.key;
    let mut tries = 0;
    loop {
        if content_of(state, entry)?.tab.mode == mode && !overtakes {
            return Ok(());
        }
        overtakes = false;
        let command = Command::SetDiffMode {
            key,
            mode,
            pr_number,
        };
        match send(state, &entry.tab, command) {
            Err(error)
                if er_service::refused_as_moved(&error) && !still_asked(state, key, mode) =>
            {
                return Ok(());
            }
            Err(error) if tries < SWITCH_TRIES && er_service::refused_as_moved(&error) => {
                tries += 1;
            }
            sent => return sent.map(drop),
        }
    }
}

fn still_asked(state: &DesktopState, key: TabKey, mode: DiffMode) -> bool {
    state
        .view
        .lock()
        .ok()
        .is_none_or(|view| view.mode_asked(key) == Some(mode))
}

pub(crate) fn select_tab_commit(
    state: &DesktopState,
    key: TabKey,
    sha: &str,
) -> Result<(), String> {
    let features = state.service.settings().view().config.features.clone();
    if !feature_allows_mode_str(&features, "history") {
        return Err("'history' view is disabled in settings".to_string());
    }
    let entry = listed(state, key)?;
    content_of(state, &entry)?;
    let sha = sha.to_string();
    send(state, &entry.tab, Command::SelectCommit { key, sha })?;
    Ok(())
}

pub(crate) fn exit_tab_history(state: &DesktopState, key: TabKey) -> Result<(), String> {
    let entry = listed(state, key)?;
    content_of(state, &entry)?;
    send(state, &entry.tab, Command::ExitHistory { key })?;
    Ok(())
}

pub(crate) fn change_tab_base(state: &DesktopState, key: TabKey, base: &str) -> Result<(), String> {
    let entry = listed(state, key)?;
    content_of(state, &entry)?;
    let base = base.to_string();
    send(state, &entry.tab, Command::ChangeBase { key, base })?;
    let changed = state
        .service
        .tab_content(key, &entry.tab)
        .ok_or("The tab's content did not load")?;
    let base_ref = changed.tab.base_branch.clone();
    app_command(state, AppCommand::SetBaseRef { key, base_ref })?;
    Ok(())
}

/// Expands `path` in `key`'s diff in full, or compacts it again. Either
/// choice is kept across the tab's later loads.
pub(crate) fn set_file_compacted(
    state: &DesktopState,
    key: TabKey,
    path: &str,
    compacted: bool,
) -> Result<(), String> {
    let entry = listed(state, key)?;
    content_of(state, &entry)?;
    let paths = vec![path.to_string()];
    let command = if compacted {
        Command::CompactFiles { key, paths }
    } else {
        Command::ParseFiles {
            key,
            paths,
            expand: true,
        }
    };
    send(state, &entry.tab, command)?;
    Ok(())
}

/// Sends a reviewed write the page painted on `key` with the context of
/// that tab's content. Refused when `key` is not the registry's active tab
/// (decision A), and, for a write that names the view it was painted on,
/// when the content shows another one.
pub(crate) fn write_keyed(
    state: &DesktopState,
    key: TabKey,
    view: Option<&er_protocol::PaintedView>,
    build: impl FnOnce(TabContext) -> Command,
) -> Result<(), String> {
    let (active, content) = active_content(state)?;
    if active.key != key {
        return Err(MOVED.to_string());
    }
    if view.is_some_and(|view| !er_service::painted_view_matches(&content, view)) {
        return Err(MOVED.to_string());
    }
    send(state, &active.tab, build(content.context.clone()))?;
    Ok(())
}

/// Sends an annotation write the page painted on `key` to that tab's own
/// workspace, with the context of its content, whichever tab the registry
/// has active: a tab the page still shows is written, the one it left is
/// not. Refused when the content shows another view than `view`, since
/// what the write names (a line, a thread) belongs to the painted view.
/// `build` reads the content it is handed. Answers the
/// workspace's reply and the tab the write went to.
pub(crate) fn write_on_key(
    state: &DesktopState,
    key: TabKey,
    view: Option<&er_protocol::PaintedView>,
    build: impl FnOnce(&TabContent) -> Result<Command, String>,
) -> Result<(Reply, TabDescriptor), String> {
    let (content, tab) = keyed_content(state, key, view)?;
    let reply = send(state, &tab, build(&content)?)?;
    Ok((reply, tab))
}

pub(crate) fn keyed_content(
    state: &DesktopState,
    key: TabKey,
    view: Option<&er_protocol::PaintedView>,
) -> Result<(Arc<TabContent>, TabDescriptor), String> {
    let entry = listed(state, key)?;
    let content = content_of(state, &entry)?;
    if view.is_some_and(|view| !er_service::painted_view_matches(&content, view)) {
        return Err(MOVED.to_string());
    }
    Ok((content, entry.tab))
}

pub(crate) const MOVED: &str = "The active view changed; the annotation was not written";

fn feature_allows_mode_str(
    features: &er_service::front_end::config::FeatureFlags,
    mode: &str,
) -> bool {
    match mode {
        "unstaged" => features.view_unstaged,
        "staged" => features.view_staged,
        "history" => features.view_history,
        "conflicts" => features.view_conflicts,
        "hidden" => features.view_hidden,
        "tour" => features.view_tour,
        "pr" | "pr_diff" => features.view_branch,
        _ => features.view_branch,
    }
}

// ADR 0040
fn listed_head_oid(state: &DesktopState, tab: &TabIdentity<'_>) -> Option<String> {
    let number = tab.pr_number?;
    let shown = match tab.remote_repo {
        Some(slug) => slug.to_string(),
        None => {
            let ports = &state.ports;
            let shown = ports
                .github
                .pr_repository(&*ports.git, tab.repo_root, number)
                .ok()?;
            format!("{}/{}", shown.owner, shown.repo)
        }
    };
    let cache = state.app_owner.pr_cache().lock().ok()?;
    cache
        .iter()
        .filter(|(slug, _)| slug.eq_ignore_ascii_case(&shown))
        .flat_map(|(_, prs)| prs)
        .find(|p| p.number == number)
        .map(|p| p.head_oid.clone())
        .filter(|oid| !oid.is_empty())
}
