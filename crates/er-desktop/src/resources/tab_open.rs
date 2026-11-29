//! The tab-open routes: each takes a target the page named, resolves the
//! app records it needs (projects, the inbox) and opens or prefetches it
//! through the registry and the workspace actors.

use super::content_routes;
use super::pr_open_freshness::{freshness_from_hint, open_hint, PrOpenHint};
use crate::state::DesktopState;
use er_service::app_records::app_owner::InboxOpenTarget;
use er_service::app_records::projects::{self, normalize_remote_slug};

fn now_ms() -> u64 {
    er_service::app_records::inbox::now_epoch_ms()
}

fn find_project_id_for_remote(file: &projects::ProjectsFile, remote_slug: &str) -> Option<String> {
    let target = normalize_remote_slug(remote_slug);
    file.projects.iter().find_map(|p| {
        if p.root_path.is_empty() {
            return None;
        }
        p.remote
            .as_ref()
            .filter(|r| normalize_remote_slug(r) == target)
            .map(|_| p.id.clone())
    })
}

/// The local project for `remote`, which decides whether a PR URL opens as a
/// local review or a remote PR. It never picks an actor: the opened tab's own
/// descriptor does.
fn project_root_for_remote(remote: &str) -> String {
    let file = projects::load();
    find_project_id_for_remote(&file, remote)
        .and_then(|id| {
            file.projects
                .iter()
                .find(|project| project.id == id)
                .map(|project| project.root_path.clone())
        })
        .unwrap_or_default()
}

/// The desktop side of the service's open path. App-scoped records are
/// resolved here, where they live, so the actor's command carries the repo
/// root and the remote and the service never reads the store. The actor is
/// the one the opened tab keys, so the open and the tab's content meet there.
pub(crate) fn service_open(
    state: &DesktopState,
    target: er_service::OpenTarget,
    replace: Option<bool>,
) -> Result<(), String> {
    let tab = content_routes::pr_tab(&target)?;
    let reply = state
        .service
        .send_and_wait(
            &tab.workspace_key(),
            er_service::Command::OpenTarget {
                target,
                replace: replace.unwrap_or(false),
            },
        )
        .map_err(|error| error.to_string())?;
    // The open path answers with the opened target; the other replies belong
    // to the annotation commands.
    if let er_service::Reply::TargetOpened(_) = reply {}
    // The PR becomes a registry tab whose content the actor loads.
    content_routes::open(state, tab, replace.unwrap_or(false))
}

pub(crate) fn service_open_pr_url(
    state: &DesktopState,
    url: String,
    replace: Option<bool>,
) -> Result<(), String> {
    let pr_ref = er_engine::github::parse_github_pr_url(&url)
        .ok_or_else(|| format!("Not a valid GitHub PR URL: {url}"))?;
    let remote = format!("{}/{}", pr_ref.owner, pr_ref.repo);
    let repo_root = project_root_for_remote(&remote);
    service_open(
        state,
        er_service::OpenTarget::PrUrl { url, repo_root },
        replace,
    )
}

pub(crate) fn service_open_remote_pr(
    state: &DesktopState,
    owner: String,
    repo: String,
    number: u64,
    replace: Option<bool>,
) -> Result<(), String> {
    // A remote PR opens as a remote tab even when a project tracks its repo,
    // so it carries no local root.
    service_open(
        state,
        er_service::OpenTarget::RemotePr {
            owner,
            repo,
            number,
            repo_root: String::new(),
        },
        replace,
    )
}

pub(crate) fn service_open_pr_review(
    state: &DesktopState,
    project_id: String,
    pr_number: u64,
    replace: Option<bool>,
) -> Result<(), String> {
    let file = projects::load();
    let project = file
        .projects
        .iter()
        .find(|project| project.id == project_id);
    let repo_root = project
        .map(|project| project.root_path.clone())
        .unwrap_or_default();
    let remote = project
        .and_then(|project| project.remote.clone())
        .unwrap_or_default();
    service_open(
        state,
        er_service::OpenTarget::PrReview {
            project_id,
            remote,
            pr_number,
            repo_root,
        },
        replace,
    )
}

/// Opens a Working tab on a picked folder, registering it as a project.
pub(crate) fn service_open_folder(state: &DesktopState, path: String) -> Result<(), String> {
    let _ = state
        .app_owner
        .auto_register(&*state.ports.github, &*state.ports.git, &path);
    content_routes::open(state, content_routes::working_tab(path), false)
}

/// The app registry warms its own cache through the ports.
pub(crate) fn prefetch_pr_open_impl(
    project_id: String,
    pr_number: u64,
    hint: PrOpenHint,
    state: &DesktopState,
) -> Result<(), String> {
    let file = projects::load();
    let Some(proj) = file.projects.iter().find(|p| p.id == project_id) else {
        return Ok(());
    };
    let command = er_service::AppCommand::PrefetchOpenTarget {
        repo_root: proj.root_path.clone(),
        project_id,
        pr_number,
        freshness: freshness_from_hint(&hint),
    };
    state
        .service
        .registry()
        .send(command)
        .map(|_| ())
        .map_err(|e| e.to_string())
}

pub(crate) fn prefetch_remote_pr_open_impl(
    owner: String,
    repo: String,
    number: u64,
    state: &DesktopState,
) -> Result<(), String> {
    let command = er_service::AppCommand::PrefetchRemoteOpenTarget {
        owner,
        repo,
        number,
    };
    state
        .service
        .registry()
        .send(command)
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// What the open-cache prefetches take.
type PrefetchState = DesktopState;

/// Warms the open cache for the inbox item's PR; an item with no PR, or one
/// gone from the inbox, warms nothing.
pub(crate) fn prefetch_inbox_target(id: &str, state: &PrefetchState) -> Result<(), String> {
    let Some(target) = state.app_owner.inbox_target(id) else {
        return Ok(());
    };
    match state.app_owner.inbox_open_target(target) {
        Some(InboxOpenTarget::LocalPr {
            project_id,
            pr_number,
            hint: Some(pr),
        }) => prefetch_pr_open_impl(project_id, pr_number, open_hint(&pr), state),
        Some(InboxOpenTarget::RemotePr {
            owner,
            repo,
            number,
        }) => prefetch_remote_pr_open_impl(owner, repo, number, state),
        _ => Ok(()),
    }
}

const NO_INBOX_TARGET: &str =
    "Could not open notification target — add or select the project in Easy Review first";

/// `er_send`'s inbox open: the read, then the open a sidebar click takes. A
/// target no project holds is refused after the read has landed.
pub(crate) fn service_open_inbox_item(
    state: &DesktopState,
    id: &str,
    replace: bool,
) -> Result<(), String> {
    let read = state.app_owner.read_inbox_item(id, now_ms()).map_err(|e| {
        log::error!("[inbox] command=open_inbox_item failed to lock inbox: {e}");
        e
    })?;
    match read.and_then(|t| state.app_owner.inbox_open_target(t)) {
        Some(target) => service_open_inbox_target(state, target, Some(replace)),
        None => Err(NO_INBOX_TARGET.into()),
    }
}

/// An inbox open through the same helpers as a sidebar click.
fn service_open_inbox_target(
    state: &DesktopState,
    target: InboxOpenTarget,
    replace: Option<bool>,
) -> Result<(), String> {
    match target {
        InboxOpenTarget::LocalPr {
            project_id,
            pr_number,
            ..
        } => service_open_pr_review(state, project_id, pr_number, replace),
        InboxOpenTarget::RemotePr {
            owner,
            repo,
            number,
        } => service_open_remote_pr(state, owner, repo, number, replace),
        InboxOpenTarget::Branch { project_id, branch } => {
            let tab = content_routes::branch_tab(&project_id, branch)?;
            content_routes::open(state, tab, replace.unwrap_or(false))
        }
    }
}

pub(crate) fn service_open_project_branch(
    state: &DesktopState,
    project_id: String,
    branch: String,
    replace: bool,
) -> Result<(), String> {
    let tab = content_routes::branch_tab(&project_id, branch)?;
    content_routes::open(state, tab, replace)?;
    state.app_owner.set_active_project(&project_id);
    Ok(())
}

/// Opens a Working tab on the project's root through the registry, as the
/// other opens do.
pub(crate) fn service_set_active_project(state: &DesktopState, id: &str) -> Result<(), String> {
    let root = state.app_owner.project_root(id)?;
    content_routes::open(state, content_routes::working_tab(root), false)?;
    state.app_owner.set_active_project(id);
    Ok(())
}

/// A Working tab on the active tab's repo, read from the registry's view.
pub(crate) fn service_new_tab(state: &DesktopState) -> Result<(), String> {
    let view = state.service.registry().tabs_view();
    let root = new_tab_root(&view, project_root_for_remote)
        .ok_or_else(|| "Failed to open new tab: no open tab names a repo".to_string())?;
    let tab = content_routes::working_tab(root);
    let command = er_service::AppCommand::NewTab { tab };
    state
        .service
        .registry()
        .send(command)
        .map(drop)
        .map_err(|e| e.to_string())
}

/// The root a new Working tab opens on: the active tab's. A remote PR has no
/// local root, so it takes the root of the project that tracks its repo, and
/// failing that the first open tab that has one.
fn new_tab_root(
    view: &er_service::TabsView,
    project_root: impl Fn(&str) -> String,
) -> Option<String> {
    use er_engine::tabs_record::TabKind;

    let local = |tab: &crate::tabs::TabDescriptor| {
        (tab.kind != TabKind::RemotePr && !tab.repo_root.is_empty()).then(|| tab.repo_root.clone())
    };
    let active = &view.active_entry().or(view.tabs.first())?.descriptor;
    local(active)
        .or_else(|| {
            let (owner, repo) = active.pr_owner.as_ref().zip(active.pr_repo.as_ref())?;
            Some(project_root(&format!("{owner}/{repo}"))).filter(|root| !root.is_empty())
        })
        .or_else(|| view.tabs.iter().find_map(|tab| local(&tab.descriptor)))
}

#[cfg(test)]
mod tests;
