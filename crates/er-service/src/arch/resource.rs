use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use er_agent::script_run::RuntimeKind;
use er_core::agent_text::shown;
use er_core::arch::{self, ArchFacts, Findings, LayeringStatus, PartLink, UnreferencedFolder};
use er_core::knowledge::is_commit;
use er_git::Git;
use er_protocol as wire;
use er_store::kinds::arch_map::load_arch_map;
use er_store::ArtifactStore;

use super::{import_arch, ArchError, ArchRunner, ChangeAt, Extracted};

pub const FETCH_IT: &str = "Open the PR to fetch it";
pub const NOT_LISTED: &str = "This pull request is not in the list";
pub const NO_RUNTIME: &str = "er Map needs node 18 or later, or bun, on PATH";
const MODELS: [&str; 2] = ["architecture.json", ".architecture.json"];
const MAX_MODEL_BYTES: usize = 1_000_000;
const EMPTY_MODEL: &[u8] = b"{}";

pub type Wake = Arc<dyn Fn() + Send + Sync>;
pub type OverlayKey = (String, String, u64);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PartDoc {
    pub part: String,
    pub doc_id: String,
    pub freshness: wire::Freshness,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrTip<'a> {
    pub head_oid: &'a str,
    pub base_ref: &'a str,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OverlayAt {
    pub head: String,
    pub merge_base: String,
    pub model: Vec<u8>,
}

pub type OverlayTarget = Result<OverlayAt, String>;

pub fn arch_map(remote: &str, root: &str, docs: &[PartDoc]) -> wire::ArchMap {
    map_in(&er_store::layout::store(), remote, root, docs)
}

pub fn map_in(store: &ArtifactStore, remote: &str, root: &str, docs: &[PartDoc]) -> wire::ArchMap {
    let mut map = wire::ArchMap {
        repo: remote.to_string(),
        root: root.to_string(),
        ..wire::ArchMap::default()
    };
    let Some(slug) = er_github::RepoSlug::parse(remote.trim()) else {
        map.error = Some(ArchError::NotGithub(remote.to_string()).to_string());
        return map;
    };
    let Some(run) =
        load_arch_map(&slug.owner, &slug.repo, store).and_then(|cache| cache.latest().cloned())
    else {
        return map;
    };
    map.commit = Some(run.commit);
    match ArchFacts::parse(&run.map) {
        Ok(facts) => {
            map.parts = parts(&facts, docs);
            map.edges = arch::links(&facts).into_iter().map(edge).collect();
            map.findings = findings(&arch::findings(&facts));
        }
        Err(error) => map.error = Some(format!("The stored map can't be read: {error}")),
    }
    map
}

fn parts(facts: &ArchFacts, docs: &[PartDoc]) -> Vec<wire::ArchPart> {
    arch::parts(facts)
        .into_iter()
        .map(|part| {
            let doc = docs.iter().find(|doc| doc.part == part.id);
            wire::ArchPart {
                label: part.name,
                layer: part.layer,
                files: part.files,
                doc_id: doc.map(|doc| doc.doc_id.clone()),
                doc_freshness: doc.map(|doc| doc.freshness),
                id: part.id,
            }
        })
        .collect()
}

fn edge(link: PartLink) -> wire::ArchEdge {
    wire::ArchEdge {
        from: link.from,
        to: link.to,
        references: link.references,
    }
}

fn percent(share: f64) -> String {
    format!("{:.0}%", share * 100.0)
}

fn finding(kind: wire::ArchFindingKind, summary: String) -> wire::ArchFinding {
    wire::ArchFinding {
        kind,
        summary,
        parts: Vec::new(),
        paths: Vec::new(),
        check_first: false,
    }
}

fn findings(found: &Findings) -> Vec<wire::ArchFinding> {
    let mut out = Vec::new();
    if let Some(layering) = &found.layering {
        let verdict = match layering.status {
            LayeringStatus::Holds => "The layers hold",
            LayeringStatus::Partly => "The layers partly hold",
            LayeringStatus::Against => "The layers do not hold",
        };
        out.push(finding(
            wire::ArchFindingKind::Layering,
            format!(
                "{verdict}: of {} references, {} go up and {} sideways",
                layering.references,
                percent(layering.up_share),
                percent(layering.side_share)
            ),
        ));
    }
    for central in &found.central_parts {
        let mut summary = format!(
            "Reaches {} of {} other parts and starts {} of the references",
            central.reaches,
            central.other_parts,
            percent(central.reference_share)
        );
        if central.too_big {
            summary.push_str(&format!(
                ", and holds {} of the code",
                percent(central.code_share)
            ));
        }
        out.push(wire::ArchFinding {
            parts: vec![central.part.clone()],
            ..finding(wire::ArchFindingKind::CentralPart, summary)
        });
    }
    for bypass in &found.port_bypasses {
        out.push(wire::ArchFinding {
            parts: vec![bypass.from.clone(), bypass.port.clone()],
            paths: bypass.files.clone(),
            ..finding(
                wire::ArchFindingKind::PortBypass,
                format!(
                    "Reaches {} without going through {}",
                    bypass.to, bypass.port
                ),
            )
        });
    }
    let folders = |list: &[UnreferencedFolder], check_first: bool| {
        list.iter()
            .map(|folder| {
                let parts: BTreeSet<String> =
                    folder.files.iter().map(|file| file.part.clone()).collect();
                let summary = if check_first {
                    format!(
                        "Nothing seems to reach {}; check before deleting it",
                        folder.folder
                    )
                } else {
                    format!("Nothing reaches {}", folder.folder)
                };
                wire::ArchFinding {
                    parts: parts.into_iter().collect(),
                    paths: folder.files.iter().map(|file| file.path.clone()).collect(),
                    check_first,
                    ..finding(wire::ArchFindingKind::UnreferencedFolder, summary)
                }
            })
            .collect::<Vec<_>>()
    };
    out.extend(folders(&found.unreferenced.dead, false));
    out.extend(folders(&found.unreferenced.check_first, true));
    out
}

fn commit_here(git: &dyn Git, root: &str, rev: &str) -> Option<String> {
    git.rev_parse_verify(root, &format!("{rev}^{{commit}}"))
        .ok()
        .flatten()
}

fn branch_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with(['-', '/'])
        && !name.contains("..")
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "/._-".contains(c))
}

pub fn head_here(git: &dyn Git, root: &str, head_oid: &str) -> bool {
    is_commit(head_oid) && commit_here(git, root, head_oid).is_some()
}

pub fn overlay_target(git: &dyn Git, root: &str, tip: Option<PrTip<'_>>) -> OverlayTarget {
    let tip = tip.ok_or_else(|| NOT_LISTED.to_string())?;
    if !head_here(git, root, tip.head_oid) {
        return Err(FETCH_IT.to_string());
    }
    let missing_base = || format!("The base branch {} is not here", shown(tip.base_ref));
    if !branch_name(tip.base_ref) {
        return Err(missing_base());
    }
    let base = [
        format!("refs/remotes/origin/{}", tip.base_ref),
        format!("refs/heads/{}", tip.base_ref),
    ]
    .iter()
    .find_map(|rev| commit_here(git, root, rev))
    .ok_or_else(missing_base)?;
    let merge_base = git
        .merge_base(root, &base, tip.head_oid)
        .ok()
        .filter(|sha| is_commit(sha))
        .ok_or_else(|| {
            format!(
                "{} shares no history with this PR here",
                shown(tip.base_ref)
            )
        })?;
    let model = MODELS
        .iter()
        .find_map(|file| {
            git.read_local_blob(root, &format!("{merge_base}:{file}"), MAX_MODEL_BYTES)
                .ok()
        })
        .unwrap_or_else(|| EMPTY_MODEL.to_vec());
    Ok(OverlayAt {
        head: tip.head_oid.to_string(),
        merge_base,
        model,
    })
}

pub fn overlay_of(text: &str, at: &OverlayAt) -> Result<wire::ArchOverlay, String> {
    let facts =
        ArchFacts::parse(text).map_err(|error| format!("The overlay was not read: {error}"))?;
    if facts.commit != at.head {
        return Err(format!(
            "The overlay is of commit {}, not {}",
            shown(&facts.commit),
            shown(&at.head)
        ));
    }
    let change = arch::pr_change(&facts).unwrap_or_default();
    Ok(wire::ArchOverlay {
        available: true,
        head: Some(at.head.clone()),
        merge_base: Some(at.merge_base.clone()),
        touched: change.touched,
        importing: change.importing,
        new_edges: change.new_links.into_iter().map(edge).collect(),
        new_bypasses: change.new_bypasses.into_iter().map(edge).collect(),
        ..wire::ArchOverlay::default()
    })
}

#[derive(Default)]
struct MapState {
    version: u64,
    extracting: bool,
    error: Option<String>,
}

#[derive(Default)]
struct OverlayEntry {
    version: u64,
    seen: Option<OverlayTarget>,
    value: Option<(OverlayTarget, wire::ArchOverlay)>,
    running: Option<OverlayAt>,
}

#[derive(Default)]
struct Held {
    stamp: u64,
    roots: BTreeMap<String, String>,
    runtime: Option<wire::ArchRuntime>,
    maps: BTreeMap<String, MapState>,
    overlays: BTreeMap<OverlayKey, OverlayEntry>,
}

impl Held {
    fn bump(&mut self) -> u64 {
        self.stamp += 1;
        self.stamp
    }

    fn bump_map(&mut self, remote: &str) {
        let stamp = self.bump();
        self.maps.entry(remote.to_string()).or_default().version = stamp;
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapHeld {
    pub version: u64,
    pub extracting: bool,
    pub error: Option<String>,
    pub runtime: wire::ArchRuntime,
}

pub struct ArchResources {
    runner: ArchRunner,
    held: Mutex<Held>,
}

impl ArchResources {
    pub fn new(runner: ArchRunner) -> Self {
        Self {
            runner,
            held: Mutex::default(),
        }
    }

    pub fn for_app() -> Self {
        Self::new(ArchRunner::new())
    }

    fn held(&self) -> MutexGuard<'_, Held> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn hold_root(&self, remote: &str, root: &str) {
        self.held()
            .roots
            .insert(root.to_string(), remote.to_string());
    }

    pub fn remote_of(&self, root: &str) -> Option<String> {
        self.held().roots.get(root).cloned()
    }

    pub fn map_held(&self, remote: &str) -> MapHeld {
        let known = self.held().runtime;
        let runtime = known.unwrap_or_else(|| {
            let found = match self.runner.runtime().map(|runtime| runtime.kind) {
                Some(RuntimeKind::Node) => wire::ArchRuntime::Node,
                Some(RuntimeKind::Bun) => wire::ArchRuntime::Bun,
                None => wire::ArchRuntime::Missing,
            };
            self.held().runtime = Some(found);
            found
        });
        let held = self.held();
        let state = held.maps.get(remote);
        MapHeld {
            version: state.map_or(0, |state| state.version),
            extracting: state.is_some_and(|state| state.extracting),
            error: state.and_then(|state| state.error.clone()),
            runtime,
        }
    }

    pub fn map_version(&self, remote: &str) -> u64 {
        self.held()
            .maps
            .get(remote)
            .map_or(0, |state| state.version)
    }

    pub fn extract(
        self: &Arc<Self>,
        git: Arc<dyn Git>,
        remote: &str,
        root: &str,
        wake: Wake,
    ) -> bool {
        self.start_extract(git, er_store::layout::store(), remote, root, wake)
    }

    pub fn import_json(&self, remote: &str, json: &str) -> Result<Option<String>, ArchError> {
        self.import(&er_store::layout::store(), remote, json)
    }

    pub fn start_extract(
        self: &Arc<Self>,
        git: Arc<dyn Git>,
        store: ArtifactStore,
        remote: &str,
        root: &str,
        wake: Wake,
    ) -> bool {
        {
            let mut held = self.held();
            let state = held.maps.entry(remote.to_string()).or_default();
            if state.extracting {
                return false;
            }
            state.extracting = true;
            state.error = None;
            held.bump_map(remote);
        }
        let this = Arc::clone(self);
        let (remote, root) = (remote.to_string(), root.to_string());
        std::thread::spawn(move || {
            let result = this.runner.extract_arch(&*git, &store, &remote, &root);
            {
                let mut held = this.held();
                let state = held.maps.entry(remote.clone()).or_default();
                state.extracting = false;
                state.error = match &result {
                    Ok(Extracted::RuntimeMissing) => Some(NO_RUNTIME.to_string()),
                    Ok(_) => None,
                    Err(error) => Some(error.to_string()),
                };
                held.runtime = matches!(result, Ok(Extracted::RuntimeMissing))
                    .then_some(wire::ArchRuntime::Missing);
                held.bump_map(&remote);
            }
            wake();
        });
        true
    }

    pub fn import(
        &self,
        store: &ArtifactStore,
        remote: &str,
        json: &str,
    ) -> Result<Option<String>, ArchError> {
        let stored = import_arch(store, remote, json)?;
        let mut held = self.held();
        if let Some(state) = held.maps.get_mut(remote) {
            state.error = None;
        }
        held.bump_map(remote);
        Ok(stored.missed)
    }

    pub fn overlay(
        self: &Arc<Self>,
        key: &OverlayKey,
        target: OverlayTarget,
        wake: Wake,
    ) -> (u64, wire::ArchOverlay) {
        let base = wire::ArchOverlay {
            repo: key.0.clone(),
            root: key.1.clone(),
            pr: key.2,
            ..wire::ArchOverlay::default()
        };
        let mut held = self.held();
        let version = Self::see(&mut held, key, &target);
        let entry = held.overlays.entry(key.clone()).or_default();
        if let Some((built, value)) = &entry.value {
            if *built == target {
                return (version, value.clone());
            }
        }
        match target {
            Err(reason) => {
                let value = wire::ArchOverlay {
                    unavailable_reason: Some(reason.clone()),
                    ..base
                };
                entry.value = Some((Err(reason), value.clone()));
                (version, value)
            }
            Ok(at) => {
                let value = wire::ArchOverlay {
                    available: true,
                    extracting: true,
                    head: Some(at.head.clone()),
                    merge_base: Some(at.merge_base.clone()),
                    ..base.clone()
                };
                if entry.running.as_ref() != Some(&at) {
                    entry.running = Some(at.clone());
                    drop(held);
                    self.spawn_overlay(key.clone(), at, base, wake);
                }
                (version, value)
            }
        }
    }

    fn see(held: &mut Held, key: &OverlayKey, target: &OverlayTarget) -> u64 {
        let seen = held.overlays.get(key).and_then(|entry| entry.seen.as_ref()) == Some(target);
        if !seen {
            let stamp = held.bump();
            let entry = held.overlays.entry(key.clone()).or_default();
            entry.seen = Some(target.clone());
            entry.version = stamp;
        }
        held.overlays.get(key).map_or(0, |entry| entry.version)
    }

    pub fn overlay_version(&self, key: &OverlayKey, target: &OverlayTarget) -> u64 {
        Self::see(&mut self.held(), key, target)
    }

    fn spawn_overlay(
        self: &Arc<Self>,
        key: OverlayKey,
        at: OverlayAt,
        base: wire::ArchOverlay,
        wake: Wake,
    ) {
        let this = Arc::clone(self);
        std::thread::spawn(move || {
            let change = ChangeAt {
                head: &at.head,
                merge_base: &at.merge_base,
                model: &at.model,
            };
            let built = match this.runner.extract_change(&key.1, change) {
                Ok(Some(text)) => overlay_of(&text, &at),
                Ok(None) => Err(NO_RUNTIME.to_string()),
                Err(error) => Err(error.to_string()),
            };
            let value = match built {
                Ok(value) => wire::ArchOverlay {
                    repo: base.repo.clone(),
                    root: base.root.clone(),
                    pr: base.pr,
                    ..value
                },
                Err(error) => wire::ArchOverlay {
                    available: true,
                    error: Some(error),
                    head: Some(at.head.clone()),
                    merge_base: Some(at.merge_base.clone()),
                    ..base
                },
            };
            {
                let mut held = this.held();
                let stamp = held.bump();
                let entry = held.overlays.entry(key).or_default();
                if entry.running.as_ref() == Some(&at) {
                    entry.running = None;
                }
                entry.value = Some((Ok(at), value));
                entry.version = stamp;
            }
            wake();
        });
    }

    pub fn overlay_versions(&self) -> Vec<(OverlayKey, u64)> {
        self.held()
            .overlays
            .iter()
            .map(|(key, entry)| (key.clone(), entry.version))
            .collect()
    }
}

#[cfg(test)]
#[path = "resource/tests.rs"]
mod tests;
