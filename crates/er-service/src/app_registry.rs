use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, RwLock};
use std::thread::{self, ScopedJoinHandle};
use std::time::{Duration, Instant};

use crate::app_records::remote_pr_open_cache::{
    claim_remote_pr_open, get_remote_pr_open_entry, insert_remote_pr_open_entry,
    release_remote_pr_open, RemotePrOpenCache, RemotePrOpenEntry, RemotePrOpenInFlight,
};
use crate::recent_prs::RecentPrs;
use crate::tab_key::TabKey;
use er_core::pr_open_entry::{
    remember_pr_open_entry, PrOpenCacheEntry, PrOpenCacheKey, PrOpenFreshness,
    PR_COMMIT_CACHE_LIMIT,
};
use er_core::tab_identity::ResolvedTab;
use er_core::tabs_record::TabDescriptor;
use er_github::ports::Ports;
use er_github::GhError;
use er_store::kinds::pr_open_cache::{
    load_persisted_pr_open_cache, prune_pr_open_cache, save_persisted_pr_open_cache,
};
use er_store::kinds::tabs_record::{load_tabs, save_tabs};

use crate::content::TabContent;
use crate::error::WorkspaceError;
use crate::guard;
use crate::protocol::{Event, Reply};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TabEntry {
    pub key: TabKey,
    pub descriptor: TabDescriptor,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TabsView {
    pub revision: u64,
    pub tabs: Vec<TabEntry>,
    pub active: Option<TabKey>,
}

impl TabsView {
    pub fn key_at(&self, idx: usize) -> Option<TabKey> {
        self.tabs.get(idx).map(|tab| tab.key)
    }

    pub fn active_entry(&self) -> Option<&TabEntry> {
        let active = self.active?;
        self.tabs.iter().find(|tab| tab.key == active)
    }

    fn position(&self, key: TabKey) -> Result<usize, WorkspaceError> {
        self.tabs
            .iter()
            .position(|tab| tab.key == key)
            .ok_or_else(|| WorkspaceError::Failed("no open tab has that key".into()))
    }

    fn active_idx(&self) -> usize {
        self.active
            .and_then(|key| self.position(key).ok())
            .unwrap_or(0)
    }
}

pub fn wire_tab_key(key: TabKey) -> er_protocol::TabKey {
    er_protocol::TabKey(key.get())
}

pub fn resolve_tab_key(
    view: &TabsView,
    wire: er_protocol::TabKey,
) -> Result<TabKey, er_protocol::ErError> {
    view.tabs
        .iter()
        .map(|tab| tab.key)
        .find(|key| key.get() == wire.0)
        .ok_or_else(|| er_protocol::ErError {
            kind: er_protocol::ErErrorKind::NotFound,
            message: format!("no open tab has key {}", wire.0),
        })
}

pub fn tabs_resource(view: &TabsView) -> er_protocol::Tabs {
    er_protocol::Tabs {
        tabs: view.tabs.iter().map(tab_row).collect(),
        active: view.active.map(wire_tab_key),
    }
}

pub fn same_pr(open: &TabDescriptor, tab: &TabDescriptor) -> bool {
    fn repo(d: &TabDescriptor) -> Option<(&String, &String)> {
        d.pr_owner.as_ref().zip(d.pr_repo.as_ref())
    }
    tab.pr_number.is_some()
        && open.pr_number == tab.pr_number
        && match (repo(open), repo(tab)) {
            (Some((a_owner, a_repo)), Some((b_owner, b_repo))) => {
                a_owner.eq_ignore_ascii_case(b_owner) && a_repo.eq_ignore_ascii_case(b_repo)
            }
            _ => open.workspace_key() == tab.workspace_key(),
        }
}

fn tab_row(entry: &TabEntry) -> er_protocol::TabRow {
    use er_core::tabs_record::TabKind;

    let tab = &entry.descriptor;
    let folder = std::path::Path::new(&tab.repo_root)
        .file_name()
        .map_or_else(
            || tab.repo_root.clone(),
            |name| name.to_string_lossy().into_owned(),
        );
    let branch = match tab.kind {
        TabKind::LocalBranch | TabKind::LocalPr => tab.branch.clone().filter(|b| !b.is_empty()),
        TabKind::Working | TabKind::RemotePr => None,
    };
    let remote = match (&tab.kind, &tab.pr_owner, &tab.pr_repo) {
        (TabKind::RemotePr, Some(owner), Some(repo)) => Some(format!("{owner}/{repo}")),
        _ => None,
    };
    let numbered = |name: &str| match tab.pr_number {
        Some(number) => format!("{name}#{number}"),
        None => name.to_string(),
    };
    let label = match (&tab.kind, &branch, &tab.pr_repo) {
        (_, Some(branch), _) => branch.clone(),
        (TabKind::RemotePr, None, Some(repo)) => numbered(repo),
        (TabKind::LocalPr | TabKind::RemotePr, None, _) => numbered(&folder),
        _ => folder,
    };
    er_protocol::TabRow {
        key: wire_tab_key(entry.key),
        kind: match tab.kind {
            TabKind::Working => er_protocol::TabKind::Working,
            TabKind::LocalBranch => er_protocol::TabKind::LocalBranch,
            TabKind::LocalPr => er_protocol::TabKind::LocalPr,
            TabKind::RemotePr => er_protocol::TabKind::RemotePr,
        },
        label,
        repo_root: tab.repo_root.clone(),
        branch,
        pr_number: tab.pr_number,
        remote,
        live_branch: None,
        change_token: String::new(),
    }
}

pub fn live_tab_row(
    entry: &TabEntry,
    content: Option<&TabContent>,
    slug: impl FnOnce(&str) -> Option<String>,
) -> er_protocol::TabRow {
    let mut row = tab_row(entry);
    if entry.descriptor.kind == er_core::tabs_record::TabKind::LocalPr {
        row.remote = slug(&entry.descriptor.repo_root);
    }
    if let Some(content) = content {
        let tab = &content.tab;
        row.label = tab_name(tab);
        row.live_branch = Some(
            tab.local_branch_view
                .clone()
                .unwrap_or_else(|| tab.current_branch.clone()),
        );
        row.change_token = content.diff.meta.branch_diff_hash.clone();
    }
    row
}

fn tab_name(tab: &ResolvedTab) -> String {
    if let Some(branch) = &tab.local_branch_view {
        return branch.clone();
    }
    if let Some(slug) = &tab.remote_repo {
        let repo = slug.rsplit('/').next().unwrap_or(slug);
        return match tab.pr_number {
            Some(number) => format!("{repo}#{number}"),
            None => repo.to_string(),
        };
    }
    if !tab.current_branch.is_empty() {
        return tab.current_branch.clone();
    }
    std::path::Path::new(&tab.repo_root)
        .file_name()
        .map_or_else(
            || tab.repo_root.clone(),
            |name| name.to_string_lossy().into_owned(),
        )
}

#[derive(Clone, Debug)]
pub enum AppCommand {
    NewTab {
        tab: TabDescriptor,
    },
    CloseTab {
        key: TabKey,
    },
    ReplaceTab {
        key: TabKey,
        tab: TabDescriptor,
    },
    SelectTab {
        key: TabKey,
    },
    ReorderTabs {
        key: TabKey,
        to_idx: usize,
    },
    SetBaseRef {
        key: TabKey,
        base_ref: String,
    },
    PrefetchOpenTarget {
        project_id: String,
        repo_root: String,
        pr_number: u64,
        freshness: PrOpenFreshness,
    },
    PrefetchRemoteOpenTarget {
        owner: String,
        repo: String,
        number: u64,
    },
    PrunePrOpenCache {
        keep: HashSet<(String, u64)>,
    },
}

type OpenCache = Arc<Mutex<HashMap<PrOpenCacheKey, PrOpenCacheEntry>>>;

pub struct AppRegistry {
    ports: Ports,
    persists: bool,
    tabs: OnceLock<Mutex<TabsView>>,
    view: RwLock<Arc<TabsView>>,
    subscribers: Mutex<Vec<Sender<Event>>>,
    tabs_save: Mutex<()>,
    pr_open: OnceLock<OpenCache>,
    pr_open_in_flight: Mutex<HashSet<(String, u64)>>,
    pr_open_save: Mutex<()>,
    remote: RemotePrOpenCache,
    remote_in_flight: RemotePrOpenInFlight,
    failed: Mutex<HashMap<PrefetchKey, Instant>>,
    recent: RecentPrs,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum PrefetchKey {
    Local(String, u64, String, String),
    Remote(String, String, u64),
}

const PREFETCH_RETRY: Duration = Duration::from_mins(5);

impl AppRegistry {
    pub fn new(ports: Ports) -> Self {
        Self {
            ports,
            persists: true,
            tabs: OnceLock::new(),
            view: RwLock::new(Arc::new(TabsView::default())),
            subscribers: Mutex::new(Vec::new()),
            tabs_save: Mutex::new(()),
            pr_open: OnceLock::new(),
            pr_open_in_flight: Mutex::new(HashSet::new()),
            pr_open_save: Mutex::new(()),
            remote: Arc::default(),
            remote_in_flight: Arc::default(),
            failed: Mutex::new(HashMap::new()),
            recent: RecentPrs::default(),
        }
    }

    pub fn in_memory(ports: Ports) -> Self {
        Self {
            persists: false,
            ..Self::new(ports)
        }
    }

    pub fn send(self: &Arc<Self>, command: AppCommand) -> Result<Reply, WorkspaceError> {
        match command {
            AppCommand::PrefetchOpenTarget {
                project_id,
                repo_root,
                pr_number,
                freshness,
            } => {
                let key = PrOpenCacheKey {
                    project_id,
                    repo_root,
                    pr_number,
                };
                self.prefetch_local(key, freshness);
                Ok(Reply::Acknowledged)
            }
            AppCommand::PrefetchRemoteOpenTarget {
                owner,
                repo,
                number,
            } => {
                self.prefetch_remote(owner, repo, number);
                Ok(Reply::Acknowledged)
            }
            AppCommand::PrunePrOpenCache { keep } => {
                self.prune_pr_open_cache(&keep);
                Ok(Reply::Acknowledged)
            }
            tab_command => self.apply_tabs(tab_command).map(Reply::Tabs),
        }
    }

    pub(crate) fn recent_prs(&self) -> &RecentPrs {
        &self.recent
    }

    pub fn read_pr_list(&self, list: crate::app_records::pr_cache::PrCacheMap) {
        self.recent.read_list(list);
    }

    pub fn tabs_view(&self) -> Arc<TabsView> {
        self.loaded_tabs();
        match self.view.read() {
            Ok(view) => Arc::clone(&view),
            Err(poisoned) => Arc::clone(&poisoned.into_inner()),
        }
    }

    pub fn subscribe(&self) -> Receiver<Event> {
        let (tx, rx) = mpsc::channel();
        lock(&self.subscribers).push(tx);
        rx
    }

    pub fn pr_open_entry(&self, key: &PrOpenCacheKey) -> Option<PrOpenCacheEntry> {
        lock(self.pr_open()).get(key).cloned()
    }

    pub fn remote_pr_open_entry(
        &self,
        owner: &str,
        repo: &str,
        number: u64,
    ) -> Option<RemotePrOpenEntry> {
        get_remote_pr_open_entry(&self.remote, owner, repo, number)
    }

    pub(crate) fn prune_pr_open_cache(&self, keep: &HashSet<(String, u64)>) {
        prune_pr_open_cache(&mut lock(self.pr_open()), keep);
        self.save_pr_open();
    }

    fn loaded_tabs(&self) -> &Mutex<TabsView> {
        self.tabs.get_or_init(|| {
            let loaded = if self.persists {
                load_tabs().map(restored_view).unwrap_or_default()
            } else {
                TabsView::default()
            };
            self.publish(&loaded);
            Mutex::new(loaded)
        })
    }

    fn apply_tabs(&self, command: AppCommand) -> Result<TabsView, WorkspaceError> {
        let view = {
            let mut state = lock(self.loaded_tabs());
            apply_tab_command(&mut state, command)?;
            state.revision += 1;
            state.clone()
        };
        if let Err(error) = self.save_tabs_record() {
            self.report(&error);
        }
        self.publish(&view);
        self.broadcast(Event::TabsChanged {
            revision: view.revision,
        });
        Ok(view)
    }

    // ADR 0070
    fn save_tabs_record(&self) -> Result<(), WorkspaceError> {
        if !self.persists {
            return Ok(());
        }
        let _turn = lock(&self.tabs_save);
        let (descriptors, active_idx) = {
            let state = lock(self.loaded_tabs());
            let descriptors: Vec<TabDescriptor> = state
                .tabs
                .iter()
                .map(|tab| tab.descriptor.clone())
                .collect();
            (descriptors, state.active_idx())
        };
        save_tabs(&descriptors, active_idx).map_err(|e| WorkspaceError::Failed(e.to_string()))
    }

    fn publish(&self, view: &TabsView) {
        let mut current = match self.view.write() {
            Ok(current) => current,
            Err(poisoned) => poisoned.into_inner(),
        };
        if current.revision <= view.revision {
            *current = Arc::new(view.clone());
        }
    }

    fn broadcast(&self, event: Event) {
        lock(&self.subscribers).retain(|sender| sender.send(event.clone()).is_ok());
    }

    fn pr_open(&self) -> &OpenCache {
        self.pr_open.get_or_init(|| {
            let loaded = if self.persists {
                load_persisted_pr_open_cache().ok().flatten()
            } else {
                None
            };
            Arc::new(Mutex::new(loaded.unwrap_or_default()))
        })
    }

    fn save_pr_open(&self) {
        if !self.persists {
            return;
        }
        let _turn = lock(&self.pr_open_save);
        save_persisted_pr_open_cache(self.pr_open());
    }

    fn prefetch_local(self: &Arc<Self>, key: PrOpenCacheKey, freshness: PrOpenFreshness) {
        let fresh = lock(self.pr_open())
            .get(&key)
            .is_some_and(|entry| entry.freshness == freshness);
        let claim = (key.project_id.clone(), key.pr_number);
        let attempt = PrefetchKey::Local(
            key.project_id.clone(),
            key.pr_number,
            freshness.head_oid.clone(),
            freshness.updated_at.clone(),
        );
        if fresh
            || self.failed_recently(&attempt)
            || !lock(&self.pr_open_in_flight).insert(claim.clone())
        {
            return;
        }
        let (registry, release) = (Arc::clone(self), claim.clone());
        // ADR 0163
        let spawned = thread::Builder::new().spawn(move || {
            match fetch_local(&registry.ports.background(), &key, &freshness) {
                Ok((raw_diff, commits)) => {
                    remember_pr_open_entry(
                        &mut lock(registry.pr_open()),
                        key,
                        freshness,
                        raw_diff,
                        None,
                        Some(commits),
                    );
                    registry.save_pr_open();
                    registry.forget_failure(&attempt);
                }
                Err(error) => registry.failed(attempt, &error),
            }
            lock(&registry.pr_open_in_flight).remove(&claim);
        });
        if spawned.is_err() {
            lock(&self.pr_open_in_flight).remove(&release);
        }
    }

    fn prefetch_remote(self: &Arc<Self>, owner: String, repo: String, number: u64) {
        let attempt = PrefetchKey::Remote(owner.clone(), repo.clone(), number);
        if get_remote_pr_open_entry(&self.remote, &owner, &repo, number).is_some()
            || self.failed_recently(&attempt)
            || !claim_remote_pr_open(&self.remote_in_flight, &owner, &repo, number)
        {
            return;
        }
        let registry = Arc::clone(self);
        let (claim_owner, claim_repo) = (owner.clone(), repo.clone());
        // ADR 0163
        let spawned = thread::Builder::new().spawn(move || {
            match fetch_remote(&registry.ports.background(), &owner, &repo, number) {
                Ok(entry) => {
                    insert_remote_pr_open_entry(&registry.remote, &owner, &repo, number, entry);
                    registry.forget_failure(&attempt);
                }
                Err(error) => registry.failed(attempt, &error),
            }
            release_remote_pr_open(&registry.remote_in_flight, &owner, &repo, number);
        });
        if spawned.is_err() {
            release_remote_pr_open(&self.remote_in_flight, &claim_owner, &claim_repo, number);
        }
    }

    fn failed_recently(&self, attempt: &PrefetchKey) -> bool {
        let mut failed = lock(&self.failed);
        failed.retain(|_, at| at.elapsed() < PREFETCH_RETRY);
        failed.contains_key(attempt)
    }

    fn forget_failure(&self, attempt: &PrefetchKey) {
        lock(&self.failed).remove(attempt);
    }

    fn failed(&self, attempt: PrefetchKey, error: &WorkspaceError) {
        lock(&self.failed).insert(attempt, Instant::now());
        self.report(error);
    }

    fn report(&self, error: &WorkspaceError) {
        if matches!(error, WorkspaceError::Github(GhError::RateLimited { .. })) {
            return;
        }
        self.broadcast(Event::CommandFailed {
            message: error.to_string(),
        });
    }
}

fn fetch_local(
    ports: &Ports,
    key: &PrOpenCacheKey,
    freshness: &PrOpenFreshness,
) -> Result<(String, Vec<er_git::CommitInfo>), WorkspaceError> {
    guard::assert_off_actor();
    let (git, github) = (&*ports.git, &*ports.github);
    let (root, number) = (key.repo_root.as_str(), key.pr_number);
    warm_comment_bundle(ports, Some(root.to_string()), None, number);
    thread::scope(|s| {
        let diff = s.spawn(|| github.pr_diff(git, number, root));
        let base = s.spawn(|| {
            er_github::ensure_base_ref_available(git, root, &freshness.base_branch).map_err(|e| {
                GhError::Local {
                    message: e.to_string(),
                }
            })
        });
        let commits = s.spawn(|| github.pr_commits(root, number, PR_COMMIT_CACHE_LIMIT));
        let raw_diff = joined(diff)?;
        joined(base)?;
        Ok((raw_diff, joined(commits).unwrap_or_default()))
    })
}

fn fetch_remote(
    ports: &Ports,
    owner: &str,
    repo: &str,
    number: u64,
) -> Result<RemotePrOpenEntry, WorkspaceError> {
    guard::assert_off_actor();
    let (git, github) = (&*ports.git, &*ports.github);
    warm_comment_bundle(
        ports,
        None,
        Some((owner.to_string(), repo.to_string())),
        number,
    );
    let head_before = github.pr_head_oid_remote(owner, repo, number).ok();
    let (overview, diff, commits) = thread::scope(|s| {
        let overview = s.spawn(|| github.overview_remote(owner, repo, number));
        let diff = s.spawn(|| github.pr_diff_remote(git, owner, repo, number));
        let commits = s.spawn(|| github.commits_remote(owner, repo, number, PR_COMMIT_CACHE_LIMIT));
        (joined(overview), joined(diff), joined(commits))
    });
    let overview = overview?.ok_or_else(|| {
        WorkspaceError::Failed(format!("{owner}/{repo}#{number} returned no PR overview"))
    })?;
    let raw_diff = diff?;
    let head_after = github.pr_head_oid_remote(owner, repo, number).ok();
    Ok(RemotePrOpenEntry {
        base_branch: overview.base_branch.clone(),
        head_branch: overview.head_branch.clone(),
        raw_diff,
        pr_data: Some(overview),
        pr_commits: commits.unwrap_or_default(),
        head_oid: if head_before == head_after {
            head_before
        } else {
            None
        },
        last_touched: 0,
    })
}

// ADR 0163
fn warm_comment_bundle(
    ports: &Ports,
    repo_root: Option<String>,
    slug: Option<(String, String)>,
    number: u64,
) {
    let ports = ports.clone();
    let _ = thread::Builder::new().spawn(move || {
        let slug = slug.or_else(|| {
            let root = repo_root.as_deref()?;
            ports.github.get_repo_info(&*ports.git, root).ok()
        });
        if let Some((owner, repo)) = slug {
            let _ =
                ports
                    .github
                    .pr_comment_bundle_cached(&owner, &repo, number, repo_root.as_deref());
        }
    });
}

fn restored_view(file: er_core::tabs_record::TabsFile) -> TabsView {
    let tabs: Vec<TabEntry> = file
        .tabs
        .into_iter()
        .map(|descriptor| TabEntry {
            key: TabKey::next(),
            descriptor,
        })
        .collect();
    let active = tabs
        .get(file.active_idx.min(tabs.len().saturating_sub(1)))
        .map(|tab| tab.key);
    TabsView {
        revision: 0,
        tabs,
        active,
    }
}

fn apply_tab_command(state: &mut TabsView, command: AppCommand) -> Result<(), WorkspaceError> {
    match command {
        AppCommand::NewTab { tab } => {
            let key = TabKey::next();
            state.tabs.push(TabEntry {
                key,
                descriptor: tab,
            });
            state.active = Some(key);
        }
        AppCommand::CloseTab { key } => {
            let idx = state.position(key)?;
            if state.tabs.len() <= 1 {
                return Err(WorkspaceError::Failed("cannot close the last tab".into()));
            }
            state.tabs.remove(idx);
            if state.active == Some(key) {
                state.active = state.key_at(idx.saturating_sub(1));
            }
        }
        AppCommand::ReplaceTab { key, tab } => {
            let idx = state.position(key)?;
            let new = TabKey::next();
            state.tabs[idx] = TabEntry {
                key: new,
                descriptor: tab,
            };
            state.active = Some(new);
        }
        AppCommand::SelectTab { key } => {
            state.position(key)?;
            state.active = Some(key);
        }
        AppCommand::ReorderTabs { key, to_idx } => {
            let from = state.position(key)?;
            if to_idx >= state.tabs.len() {
                return Err(WorkspaceError::Failed(format!("no tab position {to_idx}")));
            }
            let tab = state.tabs.remove(from);
            state.tabs.insert(to_idx, tab);
        }
        AppCommand::SetBaseRef { key, base_ref } => {
            let idx = state.position(key)?;
            state.tabs[idx].descriptor.base_ref = Some(base_ref);
        }
        AppCommand::PrefetchOpenTarget { .. }
        | AppCommand::PrefetchRemoteOpenTarget { .. }
        | AppCommand::PrunePrOpenCache { .. } => {}
    }
    Ok(())
}

fn joined<T>(handle: ScopedJoinHandle<'_, Result<T, GhError>>) -> Result<T, WorkspaceError> {
    match handle.join() {
        Ok(result) => result.map_err(WorkspaceError::from),
        Err(_) => Err(WorkspaceError::Failed("a prefetch thread panicked".into())),
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    match mutex.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}

#[derive(Clone, Debug, Default)]
pub struct CachedPr {
    pub overview: Option<er_github::PrOverviewData>,
    pub commits: Option<Vec<er_git::CommitInfo>>,
    pub head_oid: Option<String>,
}

impl AppRegistry {
    pub fn cached_pr(
        &self,
        remote: Option<(&str, &str)>,
        repo_root: &str,
        number: u64,
    ) -> Option<CachedPr> {
        if let Some((owner, repo)) = remote {
            let key = (owner.to_string(), repo.to_string(), number);
            return lock(&self.remote).get(&key).map(|entry| CachedPr {
                overview: entry.pr_data.clone(),
                commits: Some(entry.pr_commits.clone()),
                head_oid: entry.head_oid.clone(),
            });
        }
        lock(self.pr_open())
            .iter()
            .find(|(key, _)| key.repo_root == repo_root && key.pr_number == number)
            .map(|(_, entry)| CachedPr {
                overview: entry.pr_data.clone(),
                commits: entry.pr_commits.clone(),
                head_oid: Some(entry.freshness.head_oid.clone()).filter(|oid| !oid.is_empty()),
            })
    }
}

impl AppRegistry {
    pub(crate) fn warmed_local_diff(
        &self,
        repo_root: &str,
        number: u64,
        head: &str,
    ) -> Option<String> {
        lock(self.pr_open())
            .iter()
            .find(|(key, entry)| {
                key.repo_root == repo_root
                    && key.pr_number == number
                    && entry.freshness.head_oid == head
            })
            .map(|(_, entry)| entry.raw_diff.clone())
    }
}

#[cfg(test)]
#[path = "app_registry_prefetch_tests.rs"]
mod prefetch_tests;
