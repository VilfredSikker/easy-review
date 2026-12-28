use std::collections::BTreeMap;
use std::sync::Arc;

use er_protocol::{ErError, ErErrorKind, FileHunks, Resource, ResourceKey};
use er_service::{read_hunks, Command, HunkRead, TabContent, TabEntry};

use crate::service::actor_key;
use crate::state::DesktopState;

pub fn hunks(
    desktop: &DesktopState,
    wire: er_protocol::TabKey,
    path: &str,
    hash: &str,
) -> Result<(u64, Resource), ErError> {
    let entry = super::diff::listed(desktop, wire)?;
    let read = || Ok(read_hunks(&*content(desktop, &entry)?, path, hash));
    let parse_stub = || parse(desktop, &entry, vec![path.to_string()]);
    answer(read, parse_stub, path, hash).map(|hunks| (0, Resource::Hunks(hunks)))
}

// ADR 0129
pub(crate) fn answer(
    read: impl Fn() -> Result<HunkRead, ErError>,
    mut parse: impl FnMut() -> Result<bool, ErError>,
    path: &str,
    hash: &str,
) -> Result<FileHunks, ErError> {
    let mut refused = false;
    for _ in 0..2 {
        match read()? {
            HunkRead::Hunks(hunks) => return Ok(hunks),
            HunkRead::Stale => return Err(stale(path)),
            HunkRead::Unparsed => {
                refused = !parse()?;
                if !refused {
                    break;
                }
            }
        }
    }
    match read()? {
        HunkRead::Hunks(hunks) => Ok(hunks),
        HunkRead::Unparsed if !refused => Ok(FileHunks {
            hash: hash.to_string(),
            hunks: Vec::new(),
        }),
        HunkRead::Unparsed | HunkRead::Stale => Err(stale(path)),
    }
}

pub fn parse_asked(desktop: &DesktopState, keys: &[ResourceKey]) {
    let mut asked: BTreeMap<er_protocol::TabKey, Vec<(String, String)>> = BTreeMap::new();
    for key in keys {
        if let ResourceKey::Hunks { tab, path, hash } = key {
            asked
                .entry(*tab)
                .or_default()
                .push((path.clone(), hash.clone()));
        }
    }
    for (wire, files) in asked {
        let Ok(entry) = super::diff::listed(desktop, wire) else {
            continue;
        };
        let Ok(content) = content(desktop, &entry) else {
            continue;
        };
        let paths: Vec<String> = files
            .into_iter()
            .filter(|(path, hash)| read_hunks(&content, path, hash) == HunkRead::Unparsed)
            .map(|(path, _)| path)
            .collect();
        if !paths.is_empty() {
            let _ = parse(desktop, &entry, paths);
        }
    }
}

fn parse(desktop: &DesktopState, entry: &TabEntry, paths: Vec<String>) -> Result<bool, ErError> {
    let key = entry.key;
    let command = Command::ParseFiles {
        key,
        paths,
        expand: false,
    };
    match desktop
        .service
        .send_and_wait(&actor_key(&entry.descriptor), command)
    {
        Ok(_) => Ok(true),
        Err(er_service::WorkspaceError::Failed(_)) => Ok(false),
        Err(error) => Err(ErError::from(error)),
    }
}

fn content(desktop: &DesktopState, entry: &TabEntry) -> Result<Arc<TabContent>, ErError> {
    match desktop.service.tab_content(entry.key, &entry.descriptor) {
        Some(content) => Ok(content),
        None => {
            desktop.service.request_load(entry.key, &entry.descriptor);
            Err(ErError {
                kind: ErErrorKind::Stale,
                message: "the tab's diff is not loaded yet".into(),
            })
        }
    }
}

fn stale(path: &str) -> ErError {
    ErError {
        kind: ErErrorKind::Stale,
        message: format!("{path} changed since the diff was read"),
    }
}
