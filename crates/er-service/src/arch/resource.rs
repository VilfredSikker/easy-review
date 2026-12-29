use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use er_agent::script_run::RuntimeKind;
use er_core::agent_text::shown;
use er_core::arch::{
    self, ArchFacts, Direction, FileIndex, Findings, LayeringStatus, PartLink, UnreferencedFolder,
};
use er_core::knowledge::is_commit;
use er_git::Git;
use er_protocol as wire;
use er_store::kinds::arch_map::load_arch_map;
use er_store::ArtifactStore;

use super::exception::{facts_with_marks, mark_on_purpose, MarkError, Marked};
use super::{import_arch, ArchError, ArchRunner, ChangeAt, Extracted};

mod change;
mod compare;

pub use change::{MapAt, MAX_BASES, MAX_CHANGED_PATHS, MAX_UNOWNED, MERGE_BASE};
pub use compare::{
    compare_of, newest_release, release_here, CompareError, ReleaseAt, NO_MAIN_MAP, RELEASES,
};

pub const FETCH_IT: &str = "Open the PR to fetch it";
pub const NOT_LISTED: &str = "This pull request is not in the list";
pub const NO_RUNTIME: &str = "er Map needs Node 18 or later, or Bun, on PATH";
pub const MAX_FILE_HITS: usize = 20;
pub const MAX_HELD_PARTS: usize = 8;
pub const BUILD_PANICKED: &str = "The overlay could not be built";
const MODELS: [&str; 2] = ["architecture.json", ".architecture.json"];
const MAX_MODEL_BYTES: usize = 1_000_000;
const EMPTY_MODEL: &[u8] = b"{}";

pub type Wake = Arc<dyn Fn() + Send + Sync>;
pub type OverlayKey = (String, String, u64);
pub type PartKey = (String, String, String);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PartDoc {
    pub part: String,
    pub doc_id: String,
    pub freshness: wire::Freshness,
    pub commits_since: Option<u64>,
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
pub type OverlayPoint = Result<(String, String), String>;
type Probe = (Option<PrTipOwned>, u64);

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct PrTipOwned {
    pub head_oid: String,
    pub base_ref: String,
}

fn point_of(target: &OverlayTarget) -> OverlayPoint {
    target
        .as_ref()
        .map(|at| (at.head.clone(), at.merge_base.clone()))
        .map_err(Clone::clone)
}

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
            let facts = facts_with_marks(facts, Path::new(root));
            map.parts = parts(&facts, docs);
            map.edges = arch::links(&facts).into_iter().map(edge).collect();
            map.layers_declared = arch::layers_declared(&facts);
            map.findings = findings(&arch::findings(&facts), map.layers_declared);
            map.ports = arch::declared_ports(&facts)
                .into_iter()
                .map(|port| wire::ArchPort {
                    system: port.system,
                    part: port.part,
                })
                .collect();
            map.systems = Some(
                arch::outside_systems(&facts)
                    .into_iter()
                    .map(|system| wire::ArchSystem {
                        id: system.id,
                        name: system.name,
                    })
                    .collect(),
            );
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
                rank: u64::try_from(part.rank).unwrap_or(u64::MAX),
                files: part.files,
                paths: part.paths,
                doc_id: doc.map(|doc| doc.doc_id.clone()),
                doc_freshness: doc.map(|doc| doc.freshness),
                doc_commits_since: doc.and_then(|doc| doc.commits_since),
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
        direction: link.direction.map(|direction| match direction {
            Direction::Down => wire::ArchDirection::Down,
            Direction::Skip => wire::ArchDirection::Skip,
            Direction::Side => wire::ArchDirection::Side,
            Direction::Up => wire::ArchDirection::Up,
        }),
        allowed: link.allowed,
        sites: link
            .sites
            .into_iter()
            .map(|site| wire::ArchSite {
                path: site.path,
                line: site.line,
            })
            .collect(),
    }
}

fn stored_facts(
    store: &ArtifactStore,
    remote: &str,
) -> Option<(String, Result<ArchFacts, String>)> {
    let slug = er_github::RepoSlug::parse(remote.trim())?;
    let run = load_arch_map(&slug.owner, &slug.repo, store)?
        .latest()
        .cloned()?;
    let facts = ArchFacts::parse(&run.map).map_err(|error| error.to_string());
    Some((run.commit, facts))
}

pub fn arch_inside(remote: &str, root: &str, part: &str) -> wire::ArchInside {
    inside_in(&er_store::layout::store(), remote, root, part)
}

pub fn inside_in(store: &ArtifactStore, remote: &str, root: &str, part: &str) -> wire::ArchInside {
    let mut found = wire::ArchInside {
        repo: remote.to_string(),
        root: root.to_string(),
        part: part.to_string(),
        ..wire::ArchInside::default()
    };
    let Some((commit, facts)) = stored_facts(store, remote) else {
        return found;
    };
    found.commit = Some(commit);
    let facts = match facts {
        Ok(facts) => facts_with_marks(facts, Path::new(root)),
        Err(error) => {
            found.error = Some(format!("The stored map can't be read: {error}"));
            return found;
        }
    };
    let Some(inside) = arch::inside(&facts, part) else {
        found.error = Some(format!("{} has no files on the stored map", shown(part)));
        return found;
    };
    let names: BTreeMap<String, String> = arch::parts(&facts)
        .into_iter()
        .map(|view| (view.id, view.name))
        .collect();
    let layer = |rank: usize| arch::INSIDE_LAYERS[rank].to_string();
    let wide = |rank: usize| u64::try_from(rank).unwrap_or(u64::MAX);
    found.folder = inside.folder;
    found.parts = inside
        .parts
        .into_iter()
        .map(|child| wire::ArchPart {
            label: child.name,
            layer: layer(child.rank),
            rank: wide(child.rank),
            files: child.files,
            paths: vec![child.path],
            doc_id: None,
            doc_freshness: None,
            doc_commits_since: None,
            id: child.id,
        })
        .chain(
            inside
                .doors
                .iter()
                .filter(|door| names.contains_key(&door.id))
                .map(|door| wire::ArchPart {
                    label: names.get(&door.id).cloned().unwrap_or_default(),
                    layer: layer(door.rank),
                    rank: wide(door.rank),
                    files: 0,
                    paths: Vec::new(),
                    doc_id: None,
                    doc_freshness: None,
                    doc_commits_since: None,
                    id: door.id.clone(),
                }),
        )
        .collect();
    found.doors = inside.doors.into_iter().map(|door| door.id).collect();
    found.edges = inside.links.into_iter().map(edge).collect();
    found.findings = Some(inside.findings.into_iter().map(inside_finding).collect());
    found
}

fn inside_finding(found: arch::InsideFinding) -> wire::ArchFinding {
    let call = Some(wire::ArchCall {
        from: found.from.clone(),
        to: found.to.clone(),
    });
    match found.rule {
        arch::InsideRule::PortBypass { port } => wire::ArchFinding {
            parts: vec![found.from.clone(), port.clone()],
            summary: format!("Reaches {} without going through {port}", found.to),
            port: Some(port),
            paths: found.files,
            edge: call,
            declared: true,
            ..finding(wire::ArchFindingKind::PortBypass, String::new())
        },
        arch::InsideRule::Upward { declared } => wire::ArchFinding {
            parts: vec![found.from.clone(), found.to.clone()],
            paths: found.files,
            edge: call,
            declared,
            ..finding(
                wire::ArchFindingKind::Layering,
                format!("{} imports {}, which sits above it", found.from, found.to),
            )
        },
    }
}

fn file_index(store: &ArtifactStore, remote: &str) -> Option<FileIndex> {
    let slug = er_github::RepoSlug::parse(remote.trim())?;
    let run = load_arch_map(&slug.owner, &slug.repo, store)?
        .latest()
        .cloned()?;
    ArchFacts::parse(&run.map)
        .ok()
        .map(|facts| FileIndex::new(&facts))
}

fn hits_in(index: Option<&FileIndex>, query: &str) -> wire::ArchFiles {
    let mut found = wire::ArchFiles {
        query: query.to_string(),
        ..wire::ArchFiles::default()
    };
    let Some(index) = index else {
        return found;
    };
    let hits = index.find(query, MAX_FILE_HITS);
    found.more = hits.more;
    found.files = hits
        .files
        .into_iter()
        .map(|hit| wire::ArchFileHit {
            path: hit.path,
            part: hit.part,
        })
        .collect();
    found
}

fn percent(share: f64) -> String {
    format!("{:.0}%", share * 100.0)
}

fn upward_text(up: u64) -> String {
    match up {
        0 => "none go up a layer".to_owned(),
        1 => "1 goes up a layer".to_owned(),
        n => format!("{n} go up a layer"),
    }
}

fn sideways_text(share: f64) -> String {
    if share <= 0.0 {
        return "none go sideways".to_owned();
    }
    let shown = (share * 100.0).round();
    if shown < 1.0 {
        "under 1% go sideways".to_owned()
    } else {
        format!("{shown:.0}% go sideways")
    }
}

fn finding(kind: wire::ArchFindingKind, summary: String) -> wire::ArchFinding {
    wire::ArchFinding {
        kind,
        summary,
        parts: Vec::new(),
        paths: Vec::new(),
        check_first: false,
        edge: None,
        port: None,
        declared: false,
    }
}

fn findings(found: &Findings, layers_declared: bool) -> Vec<wire::ArchFinding> {
    let mut out = Vec::new();
    if let Some(layering) = &found.layering {
        let verdict = match layering.status {
            LayeringStatus::Holds => "The layers hold",
            LayeringStatus::Partly => "The layers partly hold",
            LayeringStatus::Against => "The layers do not hold",
        };
        out.push(wire::ArchFinding {
            declared: layers_declared,
            ..finding(
                wire::ArchFindingKind::Layering,
                format!(
                    "{verdict}: of {} references, {} and {}",
                    layering.references,
                    upward_text(layering.up),
                    sideways_text(layering.side_share)
                ),
            )
        });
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
            edge: Some(wire::ArchCall {
                from: bypass.from.clone(),
                to: bypass.to.clone(),
            }),
            port: Some(bypass.port.clone()),
            declared: true,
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

pub fn overlay_point(git: &dyn Git, root: &str, tip: Option<PrTip<'_>>) -> OverlayPoint {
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
    Ok((tip.head_oid.to_string(), merge_base))
}

pub fn overlay_target(git: &dyn Git, root: &str, tip: Option<PrTip<'_>>) -> OverlayTarget {
    let (head, merge_base) = overlay_point(git, root, tip)?;
    let model = MODELS
        .iter()
        .find_map(|file| {
            git.read_local_blob(root, &format!("{merge_base}:{file}"), MAX_MODEL_BYTES)
                .ok()
        })
        .unwrap_or_else(|| EMPTY_MODEL.to_vec());
    Ok(OverlayAt {
        head,
        merge_base,
        model,
    })
}

pub fn overlay_of(text: &str, at: &OverlayAt) -> Result<wire::ArchOverlay, String> {
    read_overlay(text, at).map(|(_, overlay)| overlay)
}

fn no_change(facts: &ArchFacts) -> Option<String> {
    facts
        .warnings
        .iter()
        .find(|warning| warning.starts_with("--base"))
        .cloned()
}

fn read_overlay(text: &str, at: &OverlayAt) -> Result<(ArchFacts, wire::ArchOverlay), String> {
    let facts =
        ArchFacts::parse(text).map_err(|error| format!("The overlay was not read: {error}"))?;
    if facts.commit != at.head {
        return Err(format!(
            "The overlay is of commit {}, not {}",
            shown(&facts.commit),
            shown(&at.head)
        ));
    }
    let change = match arch::pr_change(&facts) {
        Some(change) => change,
        None => match no_change(&facts) {
            Some(warning) => return Err(format!("No change was computed for this PR: {warning}")),
            None => arch::PrChange::default(),
        },
    };
    let overlay = wire::ArchOverlay {
        available: true,
        head: Some(at.head.clone()),
        merge_base: Some(at.merge_base.clone()),
        touched: change.touched,
        importing: change.importing,
        new_edges: change.new_links.into_iter().map(edge).collect(),
        new_bypasses: change.new_bypasses.into_iter().map(edge).collect(),
        changed: change::changed_parts(change.changed),
        ..wire::ArchOverlay::default()
    };
    Ok((facts, overlay))
}

#[derive(Default)]
struct MapState {
    version: u64,
    runs: u64,
    extracting: bool,
    error: Option<String>,
    choices: Option<Vec<(u64, bool)>>,
}

#[derive(Default)]
struct OverlayEntry {
    version: u64,
    seen: Option<OverlayPoint>,
    probed: Option<Probe>,
    value: Option<(OverlayPoint, wire::ArchOverlay)>,
    failed_at: Option<u64>,
    running: Option<OverlayPoint>,
    queued: Option<QueuedOverlay>,
}

struct QueuedOverlay {
    at: OverlayAt,
    base: wire::ArchOverlay,
    wake: Wake,
}

#[derive(Default)]
struct HeadsSeen {
    refs: Option<u64>,
    here: BTreeSet<String>,
    missing: BTreeSet<String>,
}

#[derive(Default)]
struct Held {
    stamp: u64,
    roots: BTreeMap<String, String>,
    runtime: Option<wire::ArchRuntime>,
    maps: BTreeMap<String, MapState>,
    overlays: BTreeMap<OverlayKey, OverlayEntry>,
    heads: BTreeMap<String, HeadsSeen>,
    compares: BTreeMap<String, compare::CompareState>,
    parts: Vec<PartKey>,
}

type FileIndexAt = ((u64, u64), Option<Arc<FileIndex>>);

impl Held {
    fn bump(&mut self) -> u64 {
        self.stamp += 1;
        self.stamp
    }

    fn bump_map(&mut self, remote: &str) {
        let stamp = self.bump();
        self.maps.entry(remote.to_string()).or_default().version = stamp;
    }

    fn ran(&mut self, remote: &str) {
        self.maps.entry(remote.to_string()).or_default().runs += 1;
        self.bump_map(remote);
    }

    fn runs(&self, remote: &str) -> u64 {
        self.maps.get(remote).map_or(0, |state| state.runs)
    }

    fn retry_failed(&mut self, key: &OverlayKey) {
        let runs = self.runs(&key.0);
        let stale = self
            .overlays
            .get(key)
            .and_then(|entry| entry.failed_at)
            .is_some_and(|at| at != runs);
        if stale {
            let stamp = self.bump();
            if let Some(entry) = self.overlays.get_mut(key) {
                entry.value = None;
                entry.failed_at = None;
                entry.version = stamp;
            }
        }
    }
}

pub fn refs_signal(git: &dyn Git, root: &str) -> Option<u64> {
    use std::hash::{Hash, Hasher};
    let refs = git
        .for_each_ref(root, "%(objectname) %(refname)", None, "refs/")
        .ok()?;
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    refs.hash(&mut hasher);
    Some(hasher.finish())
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
    store: Option<ArtifactStore>,
    held: Mutex<Held>,
    bases: Mutex<Vec<change::HeldBase>>,
    files: Mutex<BTreeMap<String, FileIndexAt>>,
    marking: Mutex<()>,
}

impl ArchResources {
    pub fn new(runner: ArchRunner) -> Self {
        Self {
            runner,
            store: None,
            held: Mutex::default(),
            bases: Mutex::default(),
            files: Mutex::default(),
            marking: Mutex::default(),
        }
    }

    pub fn in_store(runner: ArchRunner, store: ArtifactStore) -> Self {
        Self {
            runner,
            store: Some(store),
            held: Mutex::default(),
            bases: Mutex::default(),
            files: Mutex::default(),
            marking: Mutex::default(),
        }
    }

    pub fn for_app() -> Self {
        Self::new(ArchRunner::new())
    }

    fn store(&self) -> ArtifactStore {
        self.store.clone().unwrap_or_else(er_store::layout::store)
    }

    fn held(&self) -> MutexGuard<'_, Held> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn files(&self) -> MutexGuard<'_, BTreeMap<String, FileIndexAt>> {
        self.files.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn hold_root(&self, remote: &str, root: &str) {
        self.held()
            .roots
            .insert(root.to_string(), remote.to_string());
    }

    pub fn hold_part(&self, remote: &str, root: &str, part: &str) {
        let key = (remote.to_string(), root.to_string(), part.to_string());
        let parts = &mut self.held().parts;
        parts.retain(|held| *held != key);
        parts.insert(0, key);
        parts.truncate(MAX_HELD_PARTS);
    }

    pub fn held_parts(&self) -> Vec<PartKey> {
        self.held().parts.clone()
    }

    pub fn file_hits(&self, remote: &str, stored: u64, query: &str) -> wire::ArchFiles {
        let at = (stored, self.held().runs(remote));
        let held = match self.files().get(remote) {
            Some((held_at, index)) if *held_at == at => Some(index.clone()),
            _ => None,
        };
        let index = held.unwrap_or_else(|| {
            let index = file_index(&self.store(), remote).map(Arc::new);
            self.files().insert(remote.to_string(), (at, index.clone()));
            index
        });
        hits_in(index.as_deref(), query)
    }

    pub fn remote_of(&self, root: &str) -> Option<String> {
        self.held().roots.get(root).cloned()
    }

    fn runtime_kind(&self) -> wire::ArchRuntime {
        match self.runner.runtime().map(|runtime| runtime.kind) {
            Some(RuntimeKind::Node) => wire::ArchRuntime::Node,
            Some(RuntimeKind::Bun) => wire::ArchRuntime::Bun,
            None => wire::ArchRuntime::Missing,
        }
    }

    pub fn map_held(&self, remote: &str) -> MapHeld {
        let known = self.held().runtime;
        let runtime = known.unwrap_or_else(|| {
            let found = self.runtime_kind();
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
            let runtime_found = match &result {
                Ok(Extracted::RuntimeMissing) => wire::ArchRuntime::Missing,
                _ => this.runtime_kind(),
            };
            {
                let mut held = this.held();
                let state = held.maps.entry(remote.clone()).or_default();
                state.extracting = false;
                state.error = match &result {
                    Ok(Extracted::RuntimeMissing) => Some(NO_RUNTIME.to_string()),
                    Ok(_) => None,
                    Err(error) => Some(error.to_string()),
                };
                held.runtime = Some(runtime_found);
                held.ran(&remote);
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
        held.ran(remote);
        Ok(stored.missed)
    }

    pub fn mark_on_purpose_in(
        &self,
        store: &ArtifactStore,
        remote: &str,
        root: &str,
        from: &str,
        to: &str,
    ) -> Result<Marked, MarkError> {
        let _one_at_a_time = self.marking.lock().unwrap_or_else(PoisonError::into_inner);
        let facts = match stored_facts(store, remote) {
            Some((_, Ok(facts))) => facts,
            Some((_, Err(error))) => return Err(MarkError::Unreadable(error)),
            None => return Err(MarkError::NoMap),
        };
        let marked = mark_on_purpose(Path::new(root), &facts, from, to)?;
        self.held().bump_map(remote);
        Ok(marked)
    }

    pub fn mark_on_purpose(
        &self,
        remote: &str,
        root: &str,
        from: &str,
        to: &str,
    ) -> Result<Marked, MarkError> {
        self.mark_on_purpose_in(&er_store::layout::store(), remote, root, from, to)
    }

    pub fn heads_here(&self, git: &dyn Git, root: &str, heads: &[&str]) -> Vec<bool> {
        let refs = refs_signal(git, root);
        let (here, missing) = {
            let mut held = self.held();
            let seen = held.heads.entry(root.to_string()).or_default();
            if refs.is_none() || seen.refs != refs {
                seen.missing.clear();
                seen.refs = refs;
            }
            seen.here.retain(|head| heads.contains(&head.as_str()));
            seen.missing.retain(|head| heads.contains(&head.as_str()));
            (seen.here.clone(), seen.missing.clone())
        };
        let found: Vec<(String, bool)> = heads
            .iter()
            .map(|head| {
                let known = if here.contains(*head) {
                    true
                } else if missing.contains(*head) {
                    false
                } else {
                    head_here(git, root, head)
                };
                ((*head).to_string(), known)
            })
            .collect();
        let mut held = self.held();
        let seen = held.heads.entry(root.to_string()).or_default();
        for (head, known) in &found {
            if *known {
                seen.missing.remove(head);
                seen.here.insert(head.clone());
            } else {
                seen.missing.insert(head.clone());
            }
        }
        found.into_iter().map(|(_, known)| known).collect()
    }

    pub fn see_choices(&self, remote: &str, choices: Vec<(u64, bool)>) -> u64 {
        let mut held = self.held();
        let moved = held
            .maps
            .get(remote)
            .and_then(|state| state.choices.as_ref())
            != Some(&choices);
        if moved {
            held.bump_map(remote);
            held.maps.entry(remote.to_string()).or_default().choices = Some(choices);
        }
        held.maps.get(remote).map_or(0, |state| state.version)
    }

    pub fn overlay(
        self: &Arc<Self>,
        git: Arc<dyn Git>,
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
        let point = point_of(&target);
        let mut held = self.held();
        held.retry_failed(key);
        let version = Self::see(&mut held, key, &point);
        let entry = held.overlays.entry(key.clone()).or_default();
        if let Some((built, value)) = &entry.value {
            if *built == point {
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
                entry.failed_at = None;
                entry.queued = None;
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
                match &entry.running {
                    Some(running) if *running == point => entry.queued = None,
                    Some(_) => entry.queued = Some(QueuedOverlay { at, base, wake }),
                    None => {
                        entry.running = Some(point);
                        drop(held);
                        self.spawn_overlay(git, key.clone(), at, base, wake);
                    }
                }
                (version, value)
            }
        }
    }

    fn see(held: &mut Held, key: &OverlayKey, point: &OverlayPoint) -> u64 {
        let seen = held.overlays.get(key).and_then(|entry| entry.seen.as_ref()) == Some(point);
        if !seen {
            let stamp = held.bump();
            let entry = held.overlays.entry(key.clone()).or_default();
            entry.seen = Some(point.clone());
            entry.version = stamp;
        }
        held.overlays.get(key).map_or(0, |entry| entry.version)
    }

    pub fn overlay_version(&self, key: &OverlayKey, point: &OverlayPoint) -> u64 {
        let mut held = self.held();
        held.retry_failed(key);
        Self::see(&mut held, key, point)
    }

    pub fn watch_overlays(
        &self,
        git: &dyn Git,
        mut tip_of: impl FnMut(&OverlayKey) -> Option<PrTipOwned>,
    ) -> Vec<(OverlayKey, u64)> {
        let held: Vec<(OverlayKey, Option<Probe>)> = self
            .held()
            .overlays
            .iter()
            .map(|(key, entry)| (key.clone(), entry.probed.clone()))
            .collect();
        let mut refs: BTreeMap<String, Option<u64>> = BTreeMap::new();
        for (key, probed) in held {
            let tip = tip_of(&key);
            let signal = *refs
                .entry(key.1.clone())
                .or_insert_with(|| refs_signal(git, &key.1));
            let unchanged = signal.is_some_and(|signal| probed == Some((tip.clone(), signal)));
            let mut held = self.held();
            held.retry_failed(&key);
            if unchanged {
                continue;
            }
            drop(held);
            let point = overlay_point(
                git,
                &key.1,
                tip.as_ref().map(|tip| PrTip {
                    head_oid: &tip.head_oid,
                    base_ref: &tip.base_ref,
                }),
            );
            let mut held = self.held();
            Self::see(&mut held, &key, &point);
            if let Some(entry) = held.overlays.get_mut(&key) {
                entry.probed = signal.map(|signal| (tip, signal));
            }
        }
        self.overlay_versions()
    }

    fn base_facts(
        &self,
        remote: &str,
        root: &str,
        merge_base: &str,
    ) -> Result<Arc<ArchFacts>, String> {
        let held = self
            .bases
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .find(|(at_root, commit, _)| at_root == root && commit == merge_base)
            .map(|(.., facts)| Arc::clone(facts));
        if let Some(facts) = held {
            return Ok(facts);
        }
        let facts = match change::stored_at(&self.store(), remote, merge_base) {
            Some(facts) => facts,
            None => match self.runner.extract_unstored(root, merge_base) {
                Ok(Some(text)) => change::read_base(&text, merge_base)?,
                Ok(None) => return Err(NO_RUNTIME.to_string()),
                Err(error) => return Err(error.to_string()),
            },
        };
        let facts = Arc::new(facts);
        let mut bases = self.bases.lock().unwrap_or_else(PoisonError::into_inner);
        bases.retain(|(at_root, commit, _)| !(at_root == root && commit == merge_base));
        bases.insert(
            0,
            (root.to_string(), merge_base.to_string(), Arc::clone(&facts)),
        );
        bases.truncate(MAX_BASES);
        Ok(facts)
    }

    fn build_overlay(
        &self,
        git: &dyn Git,
        key: &OverlayKey,
        at: &OverlayAt,
    ) -> Result<wire::ArchOverlay, String> {
        let main = change::main_commit(&self.store(), &key.0);
        let change = ChangeAt {
            head: &at.head,
            merge_base: &at.merge_base,
            model: &at.model,
        };
        let (head, base) = std::thread::scope(|scope| {
            let base = scope.spawn(|| self.base_facts(&key.0, &key.1, &at.merge_base));
            let head = self.runner.extract_change(&key.1, change);
            let base = base
                .join()
                .unwrap_or_else(|_| Err("The base map could not be read".to_string()));
            (head, base)
        });
        let text = match head {
            Ok(Some(text)) => text,
            Ok(None) => return Err(NO_RUNTIME.to_string()),
            Err(error) => return Err(error.to_string()),
        };
        let (facts, overlay) = read_overlay(&text, at)?;
        let paths = change::changed_paths(git, &key.1, at);
        let map = MapAt {
            behind: main
                .as_deref()
                .and_then(|commit| change::map_behind(git, &key.1, commit, &at.merge_base)),
            commit: main,
        };
        Ok(change::with_change(
            overlay,
            &facts,
            base.as_deref().map_err(Clone::clone),
            at,
            paths.as_deref(),
            map,
        ))
    }

    fn spawn_overlay(
        self: &Arc<Self>,
        git: Arc<dyn Git>,
        key: OverlayKey,
        at: OverlayAt,
        base: wire::ArchOverlay,
        wake: Wake,
    ) {
        let this = Arc::clone(self);
        std::thread::spawn(move || {
            let built = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                this.build_overlay(&*git, &key, &at)
            }))
            .unwrap_or_else(|_| Err(BUILD_PANICKED.to_string()));
            let failed = built.is_err();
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
            let queued = {
                let mut held = this.held();
                let stamp = held.bump();
                let runs = held.runs(&key.0);
                let entry = held.overlays.entry(key.clone()).or_default();
                entry.value = Some((Ok((at.head, at.merge_base)), value));
                entry.failed_at = failed.then_some(runs);
                entry.version = stamp;
                entry.running = None;
                let queued = entry.queued.take();
                if let Some(next) = &queued {
                    entry.running = Some(Ok((next.at.head.clone(), next.at.merge_base.clone())));
                }
                queued
            };
            wake();
            if let Some(next) = queued {
                this.spawn_overlay(git, key, next.at, next.base, next.wake);
            }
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
