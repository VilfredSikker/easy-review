use std::sync::{Arc, PoisonError};

use er_protocol::{ArchPrChoice, ErError, ErErrorKind, Resource, ResourceKey};
use er_service::app_records::sidebar::PrInfo;
use er_service::app_records::SidebarOwner;
use er_service::arch::resource::{
    arch_map, head_here, overlay_target, OverlayKey, OverlayTarget, PartDoc, PrTip, Wake,
};
use er_service::arch::ArchError;

use super::host::not_available_yet;
use super::Watched;
use crate::state::DesktopState;

fn sidebar(desktop: &DesktopState) -> &dyn SidebarOwner {
    &*desktop.app_owner
}

fn wake(desktop: &DesktopState) -> Wake {
    let owner = Arc::clone(&desktop.app_owner);
    Arc::new(move || owner.wake_relay())
}

fn open_prs(desktop: &DesktopState, remote: &str) -> Vec<PrInfo> {
    let cache = desktop
        .app_owner
        .pr_cache()
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    cache
        .get(remote)
        .into_iter()
        .flatten()
        .filter(|pr| pr.state.eq_ignore_ascii_case("open") && pr.merged_at.is_none())
        .cloned()
        .collect()
}

fn docs(desktop: &DesktopState, remote: &str, root: &str) -> Vec<PartDoc> {
    let (_, Resource::Knowledge(knowledge)) = super::knowledge::knowledge(desktop, remote, root)
    else {
        return Vec::new();
    };
    knowledge
        .docs
        .into_iter()
        .filter_map(|doc| {
            Some(PartDoc {
                part: doc.part?,
                doc_id: doc.id,
                freshness: doc.freshness,
            })
        })
        .collect()
}

pub fn map(desktop: &DesktopState, remote: &str, root: &str) -> (u64, Resource) {
    let version = map_version(desktop, remote, root);
    let held = desktop.arch.map_held(remote);
    let git = &*desktop.ports.git;
    let mut value = arch_map(remote, root, &docs(desktop, remote, root));
    value.runtime = held.runtime;
    value.extracting = held.extracting;
    value.error = held.error.or(value.error);
    value.prs = open_prs(desktop, remote)
        .into_iter()
        .map(|pr| ArchPrChoice {
            available: head_here(git, root, &pr.head_oid),
            number: pr.number,
            title: pr.title,
        })
        .collect();
    (version, Resource::ArchMap(Box::new(value)))
}

pub fn map_version(desktop: &DesktopState, remote: &str, root: &str) -> u64 {
    desktop.arch.hold_root(remote, root);
    let owner = sidebar(desktop);
    owner.arch_map_version(remote, root)
        + owner.knowledge_version(remote, root)
        + owner.prs(remote).0
        + desktop.arch.map_version(remote)
}

fn target(desktop: &DesktopState, remote: &str, root: &str, pr: u64) -> OverlayTarget {
    let prs = open_prs(desktop, remote);
    let tip = prs.iter().find(|row| row.number == pr).map(|row| PrTip {
        head_oid: &row.head_oid,
        base_ref: &row.base_ref,
    });
    overlay_target(&*desktop.ports.git, root, tip)
}

fn overlay_key(remote: &str, root: &str, pr: u64) -> OverlayKey {
    (remote.to_string(), root.to_string(), pr)
}

pub fn overlay(desktop: &DesktopState, remote: &str, root: &str, pr: u64) -> (u64, Resource) {
    let target = target(desktop, remote, root, pr);
    let (version, value) =
        desktop
            .arch
            .overlay(&overlay_key(remote, root, pr), target, wake(desktop));
    (version, Resource::ArchOverlay(Box::new(value)))
}

pub fn overlay_version(desktop: &DesktopState, remote: &str, root: &str, pr: u64) -> u64 {
    let target = target(desktop, remote, root, pr);
    desktop
        .arch
        .overlay_version(&overlay_key(remote, root, pr), &target)
}

pub fn watched(desktop: &DesktopState) -> impl Iterator<Item = (Watched, u64)> {
    desktop
        .arch
        .overlay_versions()
        .into_iter()
        .map(|((remote, root, pr), version)| {
            let key = ResourceKey::ArchOverlay { remote, root, pr };
            (Watched::Sidebar(key), version)
        })
}

fn remote_of(desktop: &DesktopState, root: &str) -> Result<String, ErError> {
    desktop
        .arch
        .remote_of(root)
        .or_else(|| {
            sidebar(desktop)
                .projects()
                .1
                .projects
                .into_iter()
                .find(|project| project.root_path == root)
                .and_then(|project| project.remote)
        })
        .ok_or_else(|| ErError {
            kind: ErErrorKind::NotFound,
            message: "No GitHub repository is open at that folder".to_string(),
        })
}

pub fn extract(desktop: &DesktopState, root: &str) -> Result<(), ErError> {
    let remote = remote_of(desktop, root)?;
    desktop
        .arch
        .extract(Arc::clone(&desktop.ports.git), &remote, root, wake(desktop));
    Ok(())
}

pub fn import(desktop: &DesktopState, root: &str, json: &str) -> Result<(), ErError> {
    let remote = remote_of(desktop, root)?;
    let missed = desktop
        .arch
        .import_json(&remote, json)
        .map_err(import_error)?;
    if let Some(missed) = missed {
        super::notice::tell_error(desktop, missed);
    }
    Ok(())
}

fn import_error(error: ArchError) -> ErError {
    let kind = match error {
        ArchError::NotGithub(_) | ArchError::Invalid(_) | ArchError::Script(_) => {
            ErErrorKind::Invalid
        }
        ArchError::NoHead(_) | ArchError::Install(_) | ArchError::Store(_) => ErErrorKind::Refused,
    };
    ErError {
        kind,
        message: error.to_string(),
    }
}

pub fn compare(_desktop: &DesktopState, _root: &str, _other_ref: &str) -> Result<(), ErError> {
    Err(not_available_yet("map compare"))
}
