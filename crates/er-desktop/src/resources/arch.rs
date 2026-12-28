use std::collections::BTreeMap;
use std::sync::{Arc, PoisonError};

use er_protocol::{ArchPrChoice, ErError, ErErrorKind, Resource, ResourceKey};
use er_service::app_records::sidebar::PrInfo;
use er_service::app_records::SidebarOwner;
use er_service::arch::exception::MarkError;
use er_service::arch::resource::{
    arch_inside, arch_map, overlay_point, overlay_target, release_here, CompareError, OverlayKey,
    PartDoc, PrTip, PrTipOwned, Wake,
};
use er_service::arch::ArchError;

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
                commits_since: doc.commits_since,
            })
        })
        .collect()
}

fn choices(desktop: &DesktopState, remote: &str, root: &str) -> (u64, Vec<ArchPrChoice>) {
    desktop.arch.hold_root(remote, root);
    desktop
        .arch
        .see_release(remote, release_here(&*desktop.ports.git, root));
    let prs = open_prs(desktop, remote);
    let heads: Vec<&str> = prs.iter().map(|pr| pr.head_oid.as_str()).collect();
    let here = desktop.arch.heads_here(&*desktop.ports.git, root, &heads);
    let choices: Vec<ArchPrChoice> = prs
        .iter()
        .zip(here)
        .map(|(pr, available)| ArchPrChoice {
            available,
            number: pr.number,
            title: pr.title.clone(),
        })
        .collect();
    let held = desktop.arch.see_choices(
        remote,
        choices
            .iter()
            .map(|choice| (choice.number, choice.available))
            .collect(),
    );
    let owner = sidebar(desktop);
    let version = owner.arch_map_version(remote, root)
        + owner.knowledge_version(remote, root)
        + owner.prs(remote).0
        + held;
    (version, choices)
}

pub fn map(desktop: &DesktopState, remote: &str, root: &str) -> (u64, Resource) {
    let (version, prs) = choices(desktop, remote, root);
    let held = desktop.arch.map_held(remote);
    let mut value = arch_map(remote, root, &docs(desktop, remote, root));
    value.runtime = held.runtime;
    value.extracting = held.extracting;
    value.error = held.error.or(value.error);
    value.prs = prs;
    (value.release, value.compare) = desktop.arch.release_held(remote, value.commit.as_deref());
    (version, Resource::ArchMap(Box::new(value)))
}

pub fn files(desktop: &DesktopState, remote: &str, root: &str, query: &str) -> (u64, Resource) {
    let version = files_version(desktop, remote, root);
    let found = desktop.arch.file_hits(remote, version, query);
    (version, Resource::ArchFiles(found))
}

pub fn inside(desktop: &DesktopState, remote: &str, root: &str, part: &str) -> (u64, Resource) {
    let version = read_part_version(desktop, remote, root, part);
    (
        version,
        Resource::ArchPart(Box::new(arch_inside(remote, root, part))),
    )
}

pub fn files_version(desktop: &DesktopState, remote: &str, root: &str) -> u64 {
    sidebar(desktop).arch_map_version(remote, root)
}

pub fn read_part_version(desktop: &DesktopState, remote: &str, root: &str, part: &str) -> u64 {
    desktop.arch.hold_part(remote, root, part);
    part_version(desktop, remote, root)
}

pub fn part_version(desktop: &DesktopState, remote: &str, root: &str) -> u64 {
    files_version(desktop, remote, root) + desktop.arch.map_version(remote)
}

pub fn map_version(desktop: &DesktopState, remote: &str, root: &str) -> u64 {
    choices(desktop, remote, root).0
}

fn tip_of(prs: &[PrInfo], pr: u64) -> Option<PrTipOwned> {
    prs.iter()
        .find(|row| row.number == pr)
        .map(|row| PrTipOwned {
            head_oid: row.head_oid.clone(),
            base_ref: row.base_ref.clone(),
        })
}

fn borrowed(tip: Option<&PrTipOwned>) -> Option<PrTip<'_>> {
    tip.map(|tip| PrTip {
        head_oid: &tip.head_oid,
        base_ref: &tip.base_ref,
    })
}

fn overlay_key(remote: &str, root: &str, pr: u64) -> OverlayKey {
    (remote.to_string(), root.to_string(), pr)
}

pub fn overlay(desktop: &DesktopState, remote: &str, root: &str, pr: u64) -> (u64, Resource) {
    let tip = tip_of(&open_prs(desktop, remote), pr);
    let target = overlay_target(&*desktop.ports.git, root, borrowed(tip.as_ref()));
    let (version, value) = desktop.arch.overlay(
        Arc::clone(&desktop.ports.git),
        &overlay_key(remote, root, pr),
        target,
        wake(desktop),
    );
    (version, Resource::ArchOverlay(Box::new(value)))
}

pub fn overlay_version(desktop: &DesktopState, remote: &str, root: &str, pr: u64) -> u64 {
    let tip = tip_of(&open_prs(desktop, remote), pr);
    let point = overlay_point(&*desktop.ports.git, root, borrowed(tip.as_ref()));
    desktop
        .arch
        .overlay_version(&overlay_key(remote, root, pr), &point)
}

pub fn watched(desktop: &DesktopState) -> Vec<(Watched, u64)> {
    let mut prs: BTreeMap<String, Vec<PrInfo>> = BTreeMap::new();
    let versions = desktop
        .arch
        .watch_overlays(&*desktop.ports.git, |(remote, _, pr)| {
            let listed = prs
                .entry(remote.clone())
                .or_insert_with(|| open_prs(desktop, remote));
            tip_of(listed, *pr)
        });
    let overlays = versions.into_iter().map(|((remote, root, pr), version)| {
        let key = ResourceKey::ArchOverlay { remote, root, pr };
        (Watched::Sidebar(key), version)
    });
    let parts = desktop
        .arch
        .held_parts()
        .into_iter()
        .map(|(remote, root, part)| {
            let version = part_version(desktop, &remote, &root);
            let key = ResourceKey::ArchPart { remote, root, part };
            (Watched::Sidebar(key), version)
        });
    overlays.chain(parts).collect()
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

pub fn mark(desktop: &DesktopState, root: &str, from: &str, to: &str) -> Result<(), ErError> {
    let remote = remote_of(desktop, root)?;
    desktop
        .arch
        .mark_on_purpose(&remote, root, from, to)
        .map_err(|error| ErError {
            kind: match error {
                MarkError::NoMap | MarkError::NotOnMap { .. } => ErErrorKind::NotFound,
                MarkError::TooBig(_) | MarkError::Shape(_) => ErErrorKind::Invalid,
                MarkError::Unreadable(_) | MarkError::Write(_) => ErErrorKind::Refused,
            },
            message: error.to_string(),
        })?;
    Ok(())
}

pub fn compare(desktop: &DesktopState, root: &str, other_ref: &str) -> Result<(), ErError> {
    let remote = remote_of(desktop, root)?;
    desktop
        .arch
        .compare(&*desktop.ports.git, &remote, root, other_ref, wake(desktop))
        .map_err(|error| ErError {
            kind: match error {
                CompareError::NoRelease => ErErrorKind::NotFound,
                CompareError::NotTheRelease { .. } => ErErrorKind::Invalid,
            },
            message: error.to_string(),
        })?;
    Ok(())
}
