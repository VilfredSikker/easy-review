//! `pr(tab)` and `pr_status(remote, number)`, and the two
//! PR card commands.
//!
//! `pr(tab)` follows `diff(tab)`'s rule: a loaded key answers its content's PR
//! section, a listed key nothing loaded posts `LoadTab` and answers empty at
//! version 0. `pr_status` is the app owner's, stamped from the status cache.
//! Which PR a tab's status is read for comes from the registry, the tab's
//! published content and the PR cache.

use er_protocol::{
    Ack, Command, ErError, ErErrorKind, Resource, ResourceChanged, ResourceKey, ResourceVersion,
    TabPr,
};
use er_service::front_end::tab_identity::TabIdentity;
use er_service::front_end::TabKey;
use er_service::{pr_resource, pr_version, resolve_tab_key, TabEntry};

use super::content_routes;
use super::diff::{listed, published, Published};
use super::routed::Routed;
use crate::service::actor_key;
use crate::state::DesktopState;
use er_service::app_records::SidebarOwner;

pub fn pr(desktop: &DesktopState, wire: er_protocol::TabKey) -> Result<(u64, Resource), ErError> {
    let entry = listed(desktop, wire)?;
    let (version, pr) = match published(desktop, &entry) {
        Published::Content(content) => (pr_version(&content), pr_resource(&content)),
        Published::Failed { revision, .. } => (revision, TabPr::default()),
        Published::Nothing => {
            desktop.service.request_load(entry.key, &entry.descriptor);
            (0, TabPr::default())
        }
    };
    Ok((version, Resource::Pr(Box::new(pr))))
}

pub fn published_version(desktop: &DesktopState, entry: &TabEntry) -> u64 {
    match published(desktop, entry) {
        Published::Content(content) => pr_version(&content),
        Published::Failed { revision, .. } => revision,
        Published::Nothing => 0,
    }
}

/// One PR's status as the owner last stamped it. A PR the cache holds no
/// status for answers none at version 0 and starts one background fetch,
/// which the push then brings, unless its last one is within its retry wait.
pub fn pr_status(desktop: &DesktopState, remote: &str, number: u64) -> (u64, Resource) {
    let (version, mut status) = desktop.app_owner.pr_status(remote, number);
    if status.status.is_none() {
        if let Some((owner, repo)) = remote.split_once('/') {
            kick_status_on_read(desktop, owner.to_string(), repo.to_string(), number);
        }
    }
    let version = status_version(desktop, remote, number, version);
    status.fetching = fetching(desktop, remote, number);
    (version, Resource::PrStatus(Box::new(status)))
}

/// `pr_status`'s version: the owner's for the stored status, plus each start
/// and end of a status fetch of this PR, which `fetching` follows.
pub fn status_version(desktop: &DesktopState, remote: &str, number: u64, stored: u64) -> u64 {
    match status_key_of(remote, number) {
        Some(key) => stored + desktop.app_owner.status_fetch_revision(&key),
        None => stored,
    }
}

fn status_key_of(remote: &str, number: u64) -> Option<(String, String, u64)> {
    let (owner, repo) = remote.split_once('/')?;
    Some((owner.to_string(), repo.to_string(), number))
}

fn fetching(desktop: &DesktopState, remote: &str, number: u64) -> bool {
    status_key_of(remote, number).is_some_and(|key| desktop.app_owner.status_fetching(&key))
}

pub fn fetched_keys(desktop: &DesktopState) -> Vec<ResourceKey> {
    desktop
        .app_owner
        .status_fetched()
        .into_iter()
        .map(|(owner, repo, number)| ResourceKey::PrStatus {
            remote: format!("{owner}/{repo}"),
            number,
        })
        .collect()
}

pub fn status_key(desktop: &DesktopState, key: TabKey) -> Option<(String, String, u64)> {
    let tabs = desktop.service.registry().tabs_view();
    let entry = tabs.tabs.iter().find(|entry| entry.key == key)?;
    let content = desktop.service.tab_content(entry.key, &entry.descriptor)?;
    status_key_of_tab(desktop, &content.tab.identity())
}

pub fn status_key_of_tab(
    desktop: &DesktopState,
    tab: &TabIdentity<'_>,
) -> Option<(String, String, u64)> {
    let numbered_view = tab.pr_number.is_some() && tab.local_branch_view.is_some();
    let origin = numbered_view
        .then(|| super::tabs::repo_slug(desktop, tab.repo_root))
        .flatten();
    let cache = desktop.app_owner.pr_cache().lock().ok()?;
    super::github_status_key::resolve_github_status_key_for(tab, origin.as_deref(), &cache)
}

pub fn active_status_key(desktop: &DesktopState) -> Option<(String, String, u64)> {
    let active = desktop.service.registry().tabs_view().active?;
    status_key(desktop, active)
}

fn kick_status_on_read(desktop: &DesktopState, owner: String, repo: String, number: u64) {
    let github = desktop.ports.github.background();
    desktop
        .app_owner
        .kick_status_on_read(github, owner, repo, number);
}

pub fn apply(desktop: &DesktopState, command: Command) -> Routed {
    match command {
        Command::RefreshStack { tab } => Routed::Applied(refresh_stack(desktop, tab)),
        Command::RefreshGithubStatus { tab } => Routed::Applied(refresh_status(desktop, tab)),
        other => Routed::Other(other),
    }
}

fn refresh_stack(desktop: &DesktopState, wire: er_protocol::TabKey) -> Result<Ack, ErError> {
    let key = resolve_tab_key(&desktop.service.registry().tabs_view(), wire)?;
    let (_, tab) = content_routes::keyed_content(desktop, key, None).map_err(refused)?;
    desktop
        .service
        .send_and_wait(&actor_key(&tab), er_service::Command::RefreshStack { key })
        .map_err(|error| refused(error.to_string()))?;
    let entry = listed(desktop, wire)?;
    Ok(Ack {
        changed: vec![ResourceChanged {
            key: ResourceKey::Pr { tab: wire },
            version: ResourceVersion(published_version(desktop, &entry)),
        }],
        created: None,
    })
}

/// Starts a fetch of the status the tab's card shows. Answers at once; the
/// push brings `pr_status`.
fn refresh_status(desktop: &DesktopState, wire: er_protocol::TabKey) -> Result<Ack, ErError> {
    let key = resolve_tab_key(&desktop.service.registry().tabs_view(), wire)?;
    if let Some((owner, repo, number)) = status_key(desktop, key) {
        let github = std::sync::Arc::clone(&desktop.ports.github);
        desktop
            .app_owner
            .kick_github_status_refresh(github, owner, repo, number);
    }
    Ok(Ack::default())
}

fn refused(message: String) -> ErError {
    ErError {
        kind: ErErrorKind::Refused,
        message,
    }
}
