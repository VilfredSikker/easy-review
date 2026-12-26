//! The app owner: the one writer of the sidebar's resources.
//!
//! It publishes `projects`, each project's `branches`, each remote's `prs`,
//! each open root's `worktrees` and the `inbox` from the projects record, the
//! metadata cache, the PR cache, the tick's worktree listing and the inbox
//! state, and
//! stamps a key's version only when the value it builds differs from the one
//! it last published, so any row field that moves moves the version. It is
//! also the one writer of the metadata cache and of the PR cache: every
//! refresh, sweep and patch runs through it and publishes after, and so does
//! every inbox command, the inbox sweep, every task it files in the inbox
//! and every write of the projects record. The desktop keeps no handle to
//! the inbox, so it writes the inbox only through the owner. The owner
//! decides which items raise a native notification, and the desktop's
//! notifier shows them. Changes it does not make (another process writing
//! the projects record, the GitHub login arriving after launch) reach the
//! resources at the next publish, which the backend tick runs.
//!
//! The desktop's resource host reads the owner through [`SidebarOwner`], which
//! is why the move into the service changed neither the host's reads nor the
//! frontend.

use std::cmp::Reverse;
use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

use er_core::approval::approval_covers_older_commit;
use er_core::config::InboxConfig;
use er_protocol::{
    Branch, Branches, CheckRun, FailedCheck, GithubStatus, Inbox, InboxItem, InboxTarget, Memory,
    PrRow, PrStatus, Project, ProjectPrs, Projects, Prs, RepoAnalytics, RepoMerge, ResourceChanged,
    ResourceKey, ResourceVersion, StatusComment, StatusReview, StatusReviewer, Worktree, Worktrees,
};

use crate::analytics_resource::AnalyticsMark;
use crate::app_records::inbox::{InboxHandle, InboxState};
use crate::app_records::meta_refresh;
use crate::app_records::pr_cache::{self, PrCacheFetchedAtMap, PrCacheMap};
use crate::app_records::projects::{
    self, ProjectRecord, ProjectReviewSettingsPatch, ProjectsFile, TabProjectRef,
};
use crate::app_records::sidebar::{
    self, BranchInfo, ChangeHook, GhStatusCache, GhUser, GithubStatusRecord, MetaCache, PrInfo,
    ProjectMeta, WorktreeRecord,
};
use crate::repo_marks::{HeadMoved, HeldRepoFiles, MapQueue, RepoFilesMark, RepoHead};
use crate::setup::offer::RepoSetups;
use er_git::Git;
use er_github::GitHub;

mod fetches;
#[cfg(test)]
mod head_tests;
mod inbox_open;
mod inbox_sweep;
mod project_commands;
#[cfg(test)]
mod tests;

#[cfg(any(test, feature = "test-support"))]
pub use fetches::StatusSource;
pub use fetches::{PrListRefresh, StatusFetch, StatusFetched, StatusKey};
pub use inbox_open::InboxOpenTarget;
pub use inbox_sweep::{Notifier, SweepBumps};

pub trait SidebarOwner: Send + Sync {
    /// The projects at the version last stamped; empty at version 0 before
    /// the first publish.
    fn projects(&self) -> (u64, Projects);
    /// One project's branches at their version. A project the owner has not
    /// published reads empty at version 0, so a stale key in a batched fetch
    /// does not fail the keys beside it.
    fn branches(&self, project: &str) -> (u64, Branches);
    /// One remote's pull requests at their version; a remote the owner has
    /// not published reads empty at version 0.
    fn prs(&self, remote: &str) -> (u64, Prs);
    /// The worktrees of one open tab's root at their version; a root the
    /// tick has not listed reads empty at version 0.
    fn worktrees(&self, root: &str) -> (u64, Worktrees);
    /// The inbox at its version; empty at version 0 until the owner reads
    /// the inbox prefs.
    fn inbox(&self) -> (u64, Inbox);
    /// One PR's GitHub status at its version, by `owner/repo` and number; a
    /// PR the status cache holds nothing for reads none at version 0.
    fn pr_status(&self, remote: &str, number: u64) -> (u64, PrStatus);
    fn analytics(&self, remote: &str, window_days: Option<u32>) -> (u64, RepoAnalytics);
    fn memory(&self, remote: &str) -> (u64, Memory);
    fn knowledge_version(&self, remote: &str, root: &str) -> u64;
    fn activity_version(&self, remote: &str) -> u64;
    fn arch_map_version(&self, remote: &str, root: &str) -> u64;
    fn repo_head(&self, remote: &str, root: &str) -> Option<RepoHead>;
    fn versions(&self) -> Vec<(ResourceKey, u64)>;
}

type AnalyticsHeld = (String, Option<u32>);

pub struct AppOwner {
    meta: MetaCache,
    pr_cache: PrCacheMap,
    pr_fetched_at: PrCacheFetchedAtMap,
    gh_user: GhUser,
    worktrees: Mutex<BTreeMap<String, Worktrees>>,
    inbox: InboxHandle,
    /// Where the inbox's kind filter comes from, once the host sets it with
    /// `read_inbox_prefs_from`.
    inbox_prefs: OnceLock<InboxPrefs>,
    /// Where `pr_status` comes from: each PR's last fetched GitHub status.
    gh_status: GhStatusCache,
    /// The fetches' bookkeeping, which `jobs` and `pr_status` read.
    fetches: fetches::Fetches,
    published: Mutex<Published>,
    publishing: Mutex<()>,
    /// Wakes the resource relay after a publish that moved a version.
    wake: Mutex<Option<Sender<()>>>,
    /// Told after a publish that moved a version. The host that holds the
    /// owner sets it, so the move reaches the host's events.
    publish_hook: Mutex<Option<Box<dyn Fn() + Send + Sync>>>,
    /// Hears each PR-list fetch and sweep and each metadata refresh, with
    /// its kind and fields.
    change_hook: OnceLock<Box<ChangeHook>>,
    notifier: OnceLock<Box<Notifier>>,
    map_queue: OnceLock<Box<MapQueue>>,
}

#[derive(Default)]
struct Published {
    /// The last version stamped on any key. Every key draws from this one
    /// counter, so a project removed and added again under its id never
    /// repeats a version a reader already holds.
    stamp: u64,
    projects: Option<Stamped<Projects>>,
    branches: BTreeMap<String, Stamped<Branches>>,
    prs: BTreeMap<String, Stamped<Prs>>,
    worktrees: BTreeMap<String, Stamped<Worktrees>>,
    inbox: Option<Stamped<Inbox>>,
    pr_status: BTreeMap<(String, u64), Stamped<PrStatus>>,
    analytics: BTreeMap<AnalyticsHeld, Stamped<RepoAnalytics>>,
    analytics_read_at: BTreeMap<AnalyticsHeld, AnalyticsMark>,
    memory: BTreeMap<String, Stamped<Memory>>,
    repo_files: BTreeMap<String, HeldRepoFiles>,
}

type InboxPrefs = Box<dyn Fn() -> Option<InboxConfig> + Send + Sync>;

struct Stamped<T> {
    version: u64,
    value: T,
}

impl AppOwner {
    pub fn new(
        meta: MetaCache,
        pr_cache: PrCacheMap,
        pr_fetched_at: PrCacheFetchedAtMap,
        gh_user: GhUser,
        inbox: InboxState,
    ) -> Self {
        Self {
            meta,
            pr_cache,
            pr_fetched_at,
            gh_user,
            worktrees: Mutex::default(),
            inbox: Arc::new(Mutex::new(inbox)),
            inbox_prefs: OnceLock::new(),
            gh_status: GhStatusCache::default(),
            fetches: fetches::Fetches::default(),
            published: Mutex::default(),
            publishing: Mutex::default(),
            wake: Mutex::default(),
            publish_hook: Mutex::default(),
            change_hook: OnceLock::new(),
            notifier: OnceLock::new(),
            map_queue: OnceLock::new(),
        }
    }

    pub fn set_wake(&self, wake: Sender<()>) {
        *lock(&self.wake) = Some(wake);
    }

    /// Has `hook` hear each publish that moved a version. The last host
    /// built over the owner wins.
    pub(crate) fn on_publish(&self, hook: impl Fn() + Send + Sync + 'static) {
        *lock(&self.publish_hook) = Some(Box::new(hook));
    }

    /// Has `hook` hear each PR-list fetch and sweep and each metadata refresh
    /// the owner runs, with its kind and fields; the desktop logs them. The
    /// first call wins.
    pub fn set_change_hook(&self, hook: impl Fn(&str, &[(&str, String)]) + Send + Sync + 'static) {
        let _ = self.change_hook.set(Box::new(hook));
    }

    fn change_hook(&self) -> &ChangeHook {
        fn unheard(_: &str, _: &[(&str, String)]) {}
        self.change_hook
            .get()
            .map_or(&unheard, |hook| hook.as_ref())
    }

    /// Builds `inbox` from here on, with the kind filter `prefs` reads at
    /// each publish; while it answers none the held inbox stays as it is.
    /// The first call wins.
    pub fn read_inbox_prefs_from(
        &self,
        prefs: impl Fn() -> Option<InboxConfig> + Send + Sync + 'static,
    ) {
        let _ = self.inbox_prefs.set(Box::new(prefs));
    }

    pub fn restore_statuses(&self, statuses: HashMap<(String, String, u64), GithubStatusRecord>) {
        *lock(&self.gh_status) = statuses;
        self.publish();
    }

    pub fn read_inbox_item(
        &self,
        id: &str,
        now_ms: u64,
    ) -> Result<Option<crate::app_records::inbox::InboxTarget>, String> {
        let mut target = None;
        self.write_inbox(|inbox| {
            let item = inbox.items.iter().find(|i| i.id == id);
            target = item.map(|i| i.target.clone());
            inbox.mark_item_read(id, now_ms);
        })?;
        Ok(target)
    }

    pub fn mark_all_inbox_read(&self, now_ms: u64) -> Result<(), String> {
        self.write_inbox(|inbox| inbox.mark_all_read(now_ms))
    }

    pub fn mark_inbox_items_read(&self, ids: &[String], now_ms: u64) -> Result<(), String> {
        self.write_inbox(|inbox| inbox.mark_items_read(ids, now_ms))
    }

    pub fn clear_read_inbox(&self) -> Result<(), String> {
        self.write_inbox(InboxState::clear_read)
    }

    pub fn clear_read_inbox_items(&self, ids: &[String]) -> Result<(), String> {
        self.write_inbox(|inbox| inbox.clear_read_items(ids))
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn seed_inbox(&self, write: impl FnOnce(&mut InboxState)) -> Result<(), String> {
        self.write_inbox(write)
    }

    fn write_inbox(&self, write: impl FnOnce(&mut InboxState)) -> Result<(), String> {
        {
            let mut inbox = self.inbox.lock().map_err(|e| e.to_string())?;
            write(&mut inbox);
        }
        self.publish();
        crate::app_records::inbox::save_inbox_state(&self.inbox);
        Ok(())
    }

    /// Refreshes every project's metadata, then publishes. Answers whether
    /// the cache's fingerprint moved, which the snapshot's revision follows.
    pub fn refresh_meta(&self, git: &dyn Git, active_root: &str) -> bool {
        let hook = self.change_hook();
        let moved = meta_refresh::refresh_meta_cache(git, active_root, &self.meta, hook);
        self.publish();
        moved
    }

    pub fn refresh_project_meta(&self, git: &dyn Git, project_id: &str) -> bool {
        let hook = self.change_hook();
        let moved = meta_refresh::refresh_meta_cache_for_project(git, project_id, &self.meta, hook);
        self.publish();
        moved
    }

    pub fn patch_pr_head_oid(&self, remote: &str, number: u64, head_oid: &str) -> bool {
        let changed = pr_cache::patch_pr_head_oid(&self.pr_cache, remote, number, head_oid);
        if changed {
            self.publish();
        }
        changed
    }

    pub fn refresh_prs(&self, github: Arc<dyn er_github::GitHub>) -> Vec<(String, String)> {
        let hook = self.change_hook();
        let failed = pr_cache::refresh_pr_cache(github, &self.pr_cache, &self.pr_fetched_at, hook);
        self.publish();
        failed
    }

    pub fn refresh_remote_prs(
        &self,
        github: Arc<dyn er_github::GitHub>,
        remote: &str,
    ) -> Result<(), String> {
        let fetched = pr_cache::refresh_pr_cache_for_remote(
            github,
            remote,
            &self.pr_cache,
            &self.pr_fetched_at,
            self.change_hook(),
        );
        self.publish();
        fetched
    }

    pub fn cache_pr(&self, remote: &str, pr: PrInfo) {
        pr_cache::cache_pr(&self.pr_cache, &self.pr_fetched_at, remote, pr);
        self.publish();
    }

    pub fn forget_remote_prs(&self, remote: &str) {
        pr_cache::forget_remote(&self.pr_cache, &self.pr_fetched_at, remote);
        self.publish();
    }

    pub fn restore_prs(&self, restored: pr_cache::PersistedPrCache) {
        let (prs, fetched_at) = restored;
        *lock(&self.pr_cache) = prs;
        *lock(&self.pr_fetched_at) = fetched_at;
        self.publish();
    }

    /// Holds `root`'s worktree list, as the tick listed it for the active
    /// tab, and drops the lists of roots no open tab shows. The tick
    /// publishes next.
    pub fn hold_worktrees(&self, root: &str, worktrees: Worktrees, open_roots: &BTreeSet<String>) {
        let mut held = lock(&self.worktrees);
        held.retain(|held_root, _| held_root == root || open_roots.contains(held_root));
        held.insert(root.to_string(), worktrees);
    }

    pub fn publish(&self) -> Vec<ResourceChanged> {
        self.publish_reading(crate::memory_page::memory_resource)
    }

    fn publish_reading(&self, read_memory: impl Fn(&str) -> Memory) -> Vec<ResourceChanged> {
        let turn = lock(&self.publishing);
        let held = lock(&self.published).analytics_read_at.clone();
        let analytics = rebuild_analytics(&held);
        let memories: Vec<String> = lock(&self.published).memory.keys().cloned().collect();
        let memory = memories
            .iter()
            .map(|remote| (remote.clone(), read_memory(remote)))
            .collect();
        let held_files: Vec<(String, RepoFilesMark)> = lock(&self.published)
            .repo_files
            .iter()
            .map(|(remote, held)| (remote.clone(), held.mark()))
            .collect();
        let files = rebuild_repo_files(&held_files);
        let changed = {
            // Held while building, so two publishes cannot stamp out of order.
            let mut published = lock(&self.published);
            let file = projects::load();
            let metas = lock(&self.meta).clone();
            let cache = lock(&self.pr_cache).clone();
            let fetched_at = lock(&self.pr_fetched_at).clone();
            let me = lock(&self.gh_user).clone();
            let branches = file
                .projects
                .iter()
                .map(|project| {
                    let prs = project.remote.as_ref().and_then(|remote| cache.get(remote));
                    let value = build_branches(
                        project,
                        metas.get(&project.id),
                        prs.map(Vec::as_slice),
                        me.as_deref(),
                    );
                    (project.id.clone(), value)
                })
                .collect();
            let prs = build_prs(&file, &cache, &fetched_at, me.as_deref());
            let worktrees = lock(&self.worktrees).clone();
            let inbox = self
                .inbox_prefs
                .get()
                .and_then(|prefs| prefs())
                .map(|prefs| build_inbox(&lock(&self.inbox), &prefs));
            let statuses = build_statuses(&lock(&self.gh_status), me.as_deref());
            let mut changed =
                published.replace(build_projects(&file), branches, prs, worktrees, inbox);
            published.replace_statuses(statuses, &mut changed);
            published.replace_analytics(analytics, &mut changed);
            published.replace_memory(memory, &mut changed);
            published.replace_repo_files(files, &mut changed);
            changed
        };
        drop(turn);
        self.announce(&changed);
        changed
    }

    fn announce(&self, changed: &[ResourceChanged]) {
        if changed.is_empty() {
            return;
        }
        if let Some(wake) = lock(&self.wake).as_ref() {
            let _ = wake.send(());
        }
        if let Some(hook) = lock(&self.publish_hook).as_ref() {
            hook();
        }
    }

    pub fn set_map_queue(&self, queue: impl Fn(&HeadMoved) -> bool + Send + Sync + 'static) {
        let _ = self.map_queue.set(Box::new(queue));
    }

    pub fn freshness_generation(&self, remote: &str) -> u64 {
        lock(&self.published)
            .repo_files
            .get(remote)
            .map_or(0, HeldRepoFiles::generation)
    }

    pub fn watch_heads(&self, git: &dyn Git, setups: &RepoSetups) -> Vec<HeadMoved> {
        let held: Vec<(String, String, Option<RepoHead>)> = lock(&self.published)
            .repo_files
            .iter()
            .flat_map(|(remote, files)| {
                files
                    .heads()
                    .into_iter()
                    .map(|(root, head)| (remote.clone(), root, head))
            })
            .collect();
        let read: Vec<(String, String, RepoHead)> = held
            .into_iter()
            .filter_map(|(remote, root, known)| {
                let head = crate::repo_marks::read_head(git, &root, known.as_ref())?;
                Some((remote, root, head))
            })
            .collect();
        let (moves, changed) = {
            let turn = lock(&self.publishing);
            let mut published = lock(&self.published);
            let published = &mut *published;
            let mut moves = Vec::new();
            let mut changed = Vec::new();
            for (remote, root, head) in read {
                let Some(files) = published.repo_files.get_mut(&remote) else {
                    continue;
                };
                if let Some((step, keys)) =
                    files.settle_head(&remote, &root, head, &mut published.stamp)
                {
                    moves.push(step);
                    changed.extend(keys.into_iter().map(|(key, version)| moved(key, version)));
                }
            }
            drop(turn);
            (moves, changed)
        };
        self.announce(&changed);
        let queue = self.map_queue.get().map(Box::as_ref);
        for step in &moves {
            crate::repo_marks::follow_head_move(git, setups, queue, step);
        }
        moves
    }
}

/// The projects record's writes. Each runs through `projects.rs`, under the
/// store's scope lock, then publishes, so the owner is the record's one
/// writer in its process.
impl AppOwner {
    pub fn auto_register(
        &self,
        github: &dyn GitHub,
        git: &dyn Git,
        path: &str,
    ) -> Option<ProjectRecord> {
        self.wrote(projects::auto_register(github, git, path))
    }

    pub fn sync_projects_from_refs(
        &self,
        github: &dyn GitHub,
        git: &dyn Git,
        refs: &[TabProjectRef],
    ) {
        projects::sync_projects_from_refs(github, git, refs);
        self.publish();
    }

    pub fn ensure_remote_project(&self, remote: &str) -> anyhow::Result<String> {
        self.wrote(projects::ensure_remote_project(remote))
    }

    pub fn delete_project(&self, project: &str) -> anyhow::Result<()> {
        self.wrote(projects::delete_project(project))
    }

    pub fn reorder_projects(&self, ordered: &[String]) -> anyhow::Result<()> {
        self.wrote(projects::reorder_projects(ordered))
    }

    pub fn set_active_project(&self, project: &str) {
        projects::set_active(project);
        self.publish();
    }

    pub fn patch_project_review_settings(
        &self,
        project: &str,
        patch: ProjectReviewSettingsPatch,
    ) -> anyhow::Result<()> {
        self.wrote(projects::patch_project_review_settings(project, patch))
    }

    pub fn add_tracked_branch(&self, project: &str, name: &str) -> anyhow::Result<()> {
        self.wrote(projects::add_tracked_branch(project, name))
    }

    pub fn remove_tracked_branch(&self, project: &str, name: &str) -> anyhow::Result<()> {
        self.wrote(projects::remove_tracked_branch(project, name))
    }

    pub fn dismiss_pr(&self, project: &str, number: u64) {
        projects::dismiss_pr(project, number);
        self.publish();
    }

    pub fn undismiss_pr(&self, project: &str, number: u64) -> anyhow::Result<()> {
        self.wrote(projects::undismiss_pr(project, number))
    }

    pub fn track_pr(&self, project: &str, number: u64) -> anyhow::Result<()> {
        self.wrote(projects::track_pr(project, number))
    }

    pub fn untrack_pr(&self, project: &str, number: u64) -> anyhow::Result<()> {
        self.wrote(projects::untrack_pr(project, number))
    }

    pub fn save_pr(&self, project: &str, number: u64, title: &str) -> anyhow::Result<()> {
        self.wrote(projects::save_pr(project, number, title))
    }

    pub fn unsave_pr(&self, project: &str, number: u64) -> anyhow::Result<()> {
        self.wrote(projects::unsave_pr(project, number))
    }

    fn wrote<T>(&self, answer: T) -> T {
        self.publish();
        answer
    }
}

impl AppOwner {
    pub fn edit_memory(
        &self,
        remote: &str,
        edit: er_protocol::MemoryEdit,
    ) -> Result<Option<String>, String> {
        SidebarOwner::memory(self, remote);
        crate::memory_page::edit_memory(remote, edit)
    }

    pub fn knowledge_root(&self, remote: &str) -> Option<String> {
        lock(&self.published)
            .repo_files
            .get(remote)
            .and_then(HeldRepoFiles::knowledge_root)
    }

    pub fn decide_memory_proposal(
        &self,
        remote: &str,
        action: er_protocol::MemoryProposalAction,
    ) -> Result<Option<String>, String> {
        SidebarOwner::memory(self, remote);
        crate::memory_page::decide_memory_proposal(remote, action, &self.own_prs(remote))
    }

    fn own_prs(&self, remote: &str) -> BTreeSet<u64> {
        let Some(me) = lock(&self.gh_user).clone() else {
            return BTreeSet::new();
        };
        let mut own: BTreeSet<u64> = lock(&self.pr_cache)
            .get(remote)
            .into_iter()
            .flatten()
            .filter(|pr| pr.author.eq_ignore_ascii_case(&me))
            .map(|pr| pr.number)
            .collect();
        own.extend(
            lock(&self.published)
                .pr_status
                .iter()
                .filter(|((held, _), stamped)| {
                    held == remote
                        && stamped
                            .value
                            .status
                            .as_ref()
                            .is_some_and(|status| status.is_authored_by_me)
                })
                .map(|((_, number), _)| *number),
        );
        own
    }

    pub fn activity_floor(&self, remote: &str) -> Option<String> {
        lock(&self.published)
            .repo_files
            .get(remote)
            .and_then(HeldRepoFiles::activity_floor)
    }

    pub fn set_activity_floor(&self, remote: &str, floor: Option<String>) {
        SidebarOwner::activity_version(self, remote);
        let moved = {
            let mut published = lock(&self.published);
            let published = &mut *published;
            published
                .repo_files
                .get_mut(remote)
                .is_some_and(|held| held.set_activity_floor(floor, &mut published.stamp))
        };
        if moved {
            self.wake_relay();
        }
    }
}

impl SidebarOwner for AppOwner {
    fn projects(&self) -> (u64, Projects) {
        lock(&self.published)
            .projects
            .as_ref()
            .map(|stamped| (stamped.version, stamped.value.clone()))
            .unwrap_or_default()
    }

    fn branches(&self, project: &str) -> (u64, Branches) {
        lock(&self.published)
            .branches
            .get(project)
            .map(|stamped| (stamped.version, stamped.value.clone()))
            .unwrap_or_default()
    }

    fn prs(&self, remote: &str) -> (u64, Prs) {
        lock(&self.published)
            .prs
            .get(remote)
            .map(|stamped| (stamped.version, stamped.value.clone()))
            .unwrap_or_default()
    }

    fn worktrees(&self, root: &str) -> (u64, Worktrees) {
        lock(&self.published)
            .worktrees
            .get(root)
            .map(|stamped| (stamped.version, stamped.value.clone()))
            .unwrap_or_default()
    }

    fn inbox(&self) -> (u64, Inbox) {
        lock(&self.published)
            .inbox
            .as_ref()
            .map(|stamped| (stamped.version, stamped.value.clone()))
            .unwrap_or_default()
    }

    fn pr_status(&self, remote: &str, number: u64) -> (u64, PrStatus) {
        lock(&self.published)
            .pr_status
            .get(&(remote.to_string(), number))
            .map(|stamped| (stamped.version, stamped.value.clone()))
            .unwrap_or_default()
    }

    fn analytics(&self, remote: &str, window_days: Option<u32>) -> (u64, RepoAnalytics) {
        let held = (remote.to_string(), window_days);
        {
            let published = lock(&self.published);
            if let Some(stamped) = published.analytics.get(&held) {
                return (stamped.version, stamped.value.clone());
            }
        }
        let store = er_store::ArtifactStore::new(er_store::root::storage_root());
        let now = er_core::clock::now_epoch_secs();
        let mark = crate::analytics_resource::repo_mark(&store, remote, window_days, now);
        let value = crate::analytics_resource::repo_analytics(&store, remote, window_days, now);
        let mut published = lock(&self.published);
        if let Some(stamped) = published.analytics.get(&held) {
            return (stamped.version, stamped.value.clone());
        }
        published.stamp += 1;
        let version = published.stamp;
        published.analytics_read_at.insert(held.clone(), mark);
        published.analytics.insert(
            held,
            Stamped {
                version,
                value: value.clone(),
            },
        );
        (version, value)
    }

    fn memory(&self, remote: &str) -> (u64, Memory) {
        {
            let published = lock(&self.published);
            if let Some(stamped) = published.memory.get(remote) {
                return (stamped.version, stamped.value.clone());
            }
        }
        let value = crate::memory_page::memory_resource(remote);
        let mut published = lock(&self.published);
        if let Some(stamped) = published.memory.get(remote) {
            return (stamped.version, stamped.value.clone());
        }
        published.stamp += 1;
        let version = published.stamp;
        published.memory.insert(
            remote.to_string(),
            Stamped {
                version,
                value: value.clone(),
            },
        );
        (version, value)
    }

    fn knowledge_version(&self, remote: &str, root: &str) -> u64 {
        self.hold_repo_files(remote, |held| held.hold_knowledge(root))
    }

    fn activity_version(&self, remote: &str) -> u64 {
        self.hold_repo_files(remote, HeldRepoFiles::hold_activity)
    }

    fn arch_map_version(&self, remote: &str, root: &str) -> u64 {
        self.hold_repo_files(remote, |held| held.hold_arch_map(root))
    }

    fn repo_head(&self, remote: &str, root: &str) -> Option<RepoHead> {
        self.hold_repo_files(remote, |held| held.hold_head(root))
    }

    fn versions(&self) -> Vec<(ResourceKey, u64)> {
        let published = lock(&self.published);
        let statuses = published
            .pr_status
            .iter()
            .map(|((remote, number), stamped)| {
                let key = ResourceKey::PrStatus {
                    remote: remote.clone(),
                    number: *number,
                };
                (key, stamped.version)
            });
        let projects = published
            .projects
            .as_ref()
            .map(|stamped| (ResourceKey::Projects, stamped.version));
        let branches = published.branches.iter().map(|(project, stamped)| {
            let key = ResourceKey::Branches {
                project: project.clone(),
            };
            (key, stamped.version)
        });
        let prs = published.prs.iter().map(|(remote, stamped)| {
            let key = ResourceKey::Prs {
                remote: remote.clone(),
            };
            (key, stamped.version)
        });
        let worktrees = published.worktrees.iter().map(|(root, stamped)| {
            let key = ResourceKey::Worktrees { root: root.clone() };
            (key, stamped.version)
        });
        let inbox = published
            .inbox
            .as_ref()
            .map(|stamped| (ResourceKey::Inbox, stamped.version));
        let analytics = published.analytics.iter().map(|((remote, days), stamped)| {
            (
                ResourceKey::Analytics {
                    remote: remote.clone(),
                    window_days: *days,
                },
                stamped.version,
            )
        });
        let memory = published.memory.iter().map(|(remote, stamped)| {
            (
                ResourceKey::Memory {
                    remote: remote.clone(),
                },
                stamped.version,
            )
        });
        let repo_files = published
            .repo_files
            .iter()
            .flat_map(|(remote, held)| held.keys(remote));
        projects
            .into_iter()
            .chain(branches)
            .chain(prs)
            .chain(worktrees)
            .chain(inbox)
            .chain(statuses)
            .chain(analytics)
            .chain(memory)
            .chain(repo_files)
            .collect()
    }
}

impl AppOwner {
    fn hold_repo_files<T>(&self, remote: &str, hold: impl FnOnce(&mut HeldRepoFiles) -> T) -> T {
        {
            let mut published = lock(&self.published);
            if let Some(held) = published.repo_files.get_mut(remote) {
                return hold(held);
            }
        }
        let store = er_store::ArtifactStore::new(er_store::root::storage_root());
        let mark = crate::repo_marks::repo_files_mark(&store, remote);
        let mut published = lock(&self.published);
        let published = &mut *published;
        let held = match published.repo_files.entry(remote.to_string()) {
            Entry::Occupied(held) => held.into_mut(),
            Entry::Vacant(slot) => {
                published.stamp += 1;
                slot.insert(HeldRepoFiles::new(mark, published.stamp))
            }
        };
        hold(held)
    }
}

impl Published {
    /// Replaces each value that differs from the one held, under a new
    /// version, and drops the keys of projects and remotes that left. No
    /// inbox leaves the held one as it is.
    fn replace(
        &mut self,
        projects: Projects,
        branches: BTreeMap<String, Branches>,
        prs: BTreeMap<String, Prs>,
        worktrees: BTreeMap<String, Worktrees>,
        inbox: Option<Inbox>,
    ) -> Vec<ResourceChanged> {
        let mut changed = Vec::new();
        if self.projects.as_ref().map(|held| &held.value) != Some(&projects) {
            self.stamp += 1;
            self.projects = Some(Stamped {
                version: self.stamp,
                value: projects,
            });
            changed.push(moved(ResourceKey::Projects, self.stamp));
        }
        let branches_key = |project| ResourceKey::Branches { project };
        replace_keyed(
            &mut self.stamp,
            &mut self.branches,
            branches,
            branches_key,
            &mut changed,
        );
        let prs_key = |remote| ResourceKey::Prs { remote };
        replace_keyed(&mut self.stamp, &mut self.prs, prs, prs_key, &mut changed);
        let worktrees_key = |root| ResourceKey::Worktrees { root };
        replace_keyed(
            &mut self.stamp,
            &mut self.worktrees,
            worktrees,
            worktrees_key,
            &mut changed,
        );
        if let Some(inbox) = inbox {
            if self.inbox.as_ref().map(|held| &held.value) != Some(&inbox) {
                self.stamp += 1;
                self.inbox = Some(Stamped {
                    version: self.stamp,
                    value: inbox,
                });
                changed.push(moved(ResourceKey::Inbox, self.stamp));
            }
        }
        changed
    }
}

impl Published {
    fn replace_analytics(
        &mut self,
        built: BTreeMap<AnalyticsHeld, (AnalyticsMark, RepoAnalytics)>,
        changed: &mut Vec<ResourceChanged>,
    ) {
        for (key, (mark, value)) in built {
            self.analytics_read_at.insert(key.clone(), mark);
            if self.analytics.get(&key).map(|held| &held.value) == Some(&value) {
                continue;
            }
            self.stamp += 1;
            let version = self.stamp;
            self.analytics
                .insert(key.clone(), Stamped { version, value });
            let (remote, window_days) = key;
            changed.push(moved(
                ResourceKey::Analytics {
                    remote,
                    window_days,
                },
                version,
            ));
        }
    }

    fn replace_memory(
        &mut self,
        built: BTreeMap<String, Memory>,
        changed: &mut Vec<ResourceChanged>,
    ) {
        for (remote, value) in built {
            if self.memory.get(&remote).map(|held| &held.value) == Some(&value) {
                continue;
            }
            self.stamp += 1;
            let version = self.stamp;
            self.memory
                .insert(remote.clone(), Stamped { version, value });
            changed.push(moved(ResourceKey::Memory { remote }, version));
        }
    }

    fn replace_repo_files(
        &mut self,
        built: BTreeMap<String, RepoFilesMark>,
        changed: &mut Vec<ResourceChanged>,
    ) {
        for (remote, mark) in built {
            let Some(held) = self.repo_files.get_mut(&remote) else {
                continue;
            };
            let keys = held.replace(&remote, mark, &mut self.stamp);
            changed.extend(keys.into_iter().map(|(key, version)| moved(key, version)));
        }
    }

    fn replace_statuses(
        &mut self,
        built: BTreeMap<(String, u64), PrStatus>,
        changed: &mut Vec<ResourceChanged>,
    ) {
        self.pr_status.retain(|key, _| built.contains_key(key));
        for ((remote, number), value) in built {
            let key = (remote, number);
            if self.pr_status.get(&key).map(|held| &held.value) == Some(&value) {
                continue;
            }
            self.stamp += 1;
            let version = self.stamp;
            let (remote, number) = key.clone();
            self.pr_status.insert(key, Stamped { version, value });
            changed.push(moved(ResourceKey::PrStatus { remote, number }, version));
        }
    }
}

fn rebuild_analytics(
    held: &BTreeMap<AnalyticsHeld, AnalyticsMark>,
) -> BTreeMap<AnalyticsHeld, (AnalyticsMark, RepoAnalytics)> {
    if held.is_empty() {
        return BTreeMap::new();
    }
    let store = er_store::ArtifactStore::new(er_store::root::storage_root());
    let now = er_core::clock::now_epoch_secs();
    held.iter()
        .filter_map(|(key, read_at)| {
            let (remote, window_days) = key;
            let mark = crate::analytics_resource::repo_mark(&store, remote, *window_days, now);
            if mark == *read_at {
                return None;
            }
            let value =
                crate::analytics_resource::repo_analytics(&store, remote, *window_days, now);
            Some((key.clone(), (mark, value)))
        })
        .collect()
}

fn rebuild_repo_files(held: &[(String, RepoFilesMark)]) -> BTreeMap<String, RepoFilesMark> {
    if held.is_empty() {
        return BTreeMap::new();
    }
    let store = er_store::ArtifactStore::new(er_store::root::storage_root());
    held.iter()
        .filter_map(|(remote, read_at)| {
            let mark = crate::repo_marks::repo_files_mark(&store, remote);
            (mark != *read_at).then(|| (remote.clone(), mark))
        })
        .collect()
}

/// Each cached status under its `owner/repo` and number. `me` decides
/// `is_authored_by_me` as the snapshot does: while no login is known the
/// stored flag stands.
fn build_statuses(
    cache: &HashMap<(String, String, u64), GithubStatusRecord>,
    me: Option<&str>,
) -> BTreeMap<(String, u64), PrStatus> {
    cache
        .iter()
        .map(|((owner, repo, number), status)| {
            let status = PrStatus {
                status: Some(github_status(status, me)),
                fetching: false,
            };
            ((format!("{owner}/{repo}"), *number), status)
        })
        .collect()
}

pub fn github_status(status: &GithubStatusRecord, me: Option<&str>) -> GithubStatus {
    let count = |n: usize| u64::try_from(n).unwrap_or(u64::MAX);
    GithubStatus {
        owner: status.owner.clone(),
        repo: status.repo.clone(),
        number: status.number,
        url: status.url.clone(),
        state: status.state.clone(),
        is_draft: status.is_draft,
        title: status.title.clone(),
        body: status.body.clone(),
        body_gaps: status.body_gaps.clone(),
        failed_checks: status
            .failed_checks
            .iter()
            .map(|check| FailedCheck {
                name: check.name.clone(),
                summary: check.summary.clone(),
                url: check.url.clone(),
            })
            .collect(),
        author: status.author.clone(),
        head_ref: status.head_ref.clone(),
        base_ref: status.base_ref.clone(),
        review_decision: status.review_decision.clone(),
        mergeable: status.mergeable.clone(),
        labels: status.labels.clone(),
        checks: status
            .checks
            .iter()
            .map(|check| CheckRun {
                name: check.name.clone(),
                status: check.status.clone(),
                conclusion: check.conclusion.clone(),
                url: check.url.clone(),
                started_at: check.started_at.clone(),
                completed_at: check.completed_at.clone(),
                duration_secs: check.duration_secs,
                description: check.description.clone(),
            })
            .collect(),
        comments_count: count(status.comments_count),
        reviews_count: count(status.reviews_count),
        recent_comments: status
            .recent_comments
            .iter()
            .map(|c| StatusComment {
                author: c.author.clone(),
                body: c.body.clone(),
                created_at: c.created_at.clone(),
                url: c.url.clone(),
            })
            .collect(),
        recent_reviews: status
            .recent_reviews
            .iter()
            .map(|r| StatusReview {
                author: r.author.clone(),
                state: r.state.clone(),
                body: r.body.clone(),
                submitted_at: r.submitted_at.clone(),
            })
            .collect(),
        last_updated: status.last_updated.clone(),
        is_authored_by_me: me.map_or(status.is_authored_by_me, |login| {
            status.author.eq_ignore_ascii_case(login)
        }),
        merge_state_status: status.merge_state_status.clone(),
        head_oid: status.head_oid.clone(),
        is_cross_repository: status.is_cross_repository,
        auto_merge_method: status.auto_merge_method.clone(),
        head_branch_exists: status.head_branch_exists,
        repo_merge: status.repo_merge.as_ref().map(|m| RepoMerge {
            merge_commit_allowed: m.merge_commit_allowed,
            squash_merge_allowed: m.squash_merge_allowed,
            rebase_merge_allowed: m.rebase_merge_allowed,
            delete_branch_on_merge: m.delete_branch_on_merge,
            auto_merge_allowed: m.auto_merge_allowed,
            viewer_permission: m.viewer_permission.clone(),
        }),
        in_merge_queue: status.in_merge_queue,
        base_has_merge_queue: status.base_has_merge_queue,
        can_bypass_rules: status.can_bypass_rules,
        created_at: status.created_at.clone(),
        commit_count: count(status.commit_count),
        reviewers: status
            .reviewers
            .iter()
            .map(|r| StatusReviewer {
                reviewer: r.reviewer.clone(),
                is_team: r.is_team,
                requested: r.requested,
                state: r.state.clone(),
                commit_oid: r.commit_oid.clone(),
                covers_older_commit: approval_covers_older_commit(
                    r.state.as_deref().unwrap_or_default(),
                    r.commit_oid.as_deref(),
                    Some(&status.head_oid),
                ),
            })
            .collect(),
    }
}

fn replace_keyed<T: PartialEq>(
    stamp: &mut u64,
    held: &mut BTreeMap<String, Stamped<T>>,
    built: BTreeMap<String, T>,
    key: impl Fn(String) -> ResourceKey,
    changed: &mut Vec<ResourceChanged>,
) {
    held.retain(|id, _| built.contains_key(id));
    for (id, value) in built {
        if held.get(&id).map(|stamped| &stamped.value) == Some(&value) {
            continue;
        }
        *stamp += 1;
        let version = *stamp;
        held.insert(id.clone(), Stamped { version, value });
        changed.push(moved(key(id), version));
    }
}

fn moved(key: ResourceKey, version: u64) -> ResourceChanged {
    ResourceChanged {
        key,
        version: ResourceVersion(version),
    }
}

/// The project rows, in the record's order.
pub fn build_projects(file: &ProjectsFile) -> Projects {
    Projects {
        projects: file
            .projects
            .iter()
            .map(|project| Project {
                id: project.id.clone(),
                name: project.name.clone(),
                root_path: project.root_path.clone(),
                remote: project.remote.clone(),
                remote_only: remote_only(project),
                auto_triage_max_diff_kb: project.auto_triage_max_diff_kb,
                review_ignore_globs: project.review_ignore_globs.clone(),
            })
            .collect(),
    }
}

/// One project's branches from its metadata, each named with the open pull
/// request whose head it is. A project known only by its remote has none.
pub fn build_branches(
    project: &ProjectRecord,
    meta: Option<&ProjectMeta>,
    prs: Option<&[PrInfo]>,
    me: Option<&str>,
) -> Branches {
    let Some(meta) = meta.filter(|_| !remote_only(project)) else {
        return Branches::default();
    };
    let (mine, to_review) = listed_open_prs(prs.unwrap_or_default(), &project.dismissed_prs, me);
    let open: Vec<&PrInfo> = mine.into_iter().chain(to_review).collect();
    let wire = |branches: &[BranchInfo]| -> Vec<Branch> {
        branches
            .iter()
            .map(|branch| Branch {
                name: branch.name.clone(),
                upstream: branch.upstream.clone(),
                is_merged: branch.is_merged,
                worktree_path: branch.worktree_path.clone(),
                pr_number: open
                    .iter()
                    .find(|pr| pr.head_ref == branch.name)
                    .map(|pr| pr.number),
            })
            .collect()
    };
    Branches {
        current_branch: meta.current_branch.clone(),
        local_branches: wire(&meta.local_branches),
        auto_branches: wire(&meta.auto_branches),
    }
}

/// The open pull requests the sidebar lists as mine and as to review: the
/// ones a branch row takes its number from, mine first.
fn listed_open_prs<'a>(
    prs: &'a [PrInfo],
    dismissed: &[u64],
    me: Option<&str>,
) -> (Vec<&'a PrInfo>, Vec<&'a PrInfo>) {
    let open: Vec<&PrInfo> = prs
        .iter()
        .filter(|pr| pr.state == "OPEN" && !dismissed.contains(&pr.number))
        .collect();
    let reviewed_by_me = |pr: &PrInfo, states: &[&str]| {
        me.is_some_and(|login| {
            pr.latest_reviewer_states
                .iter()
                .any(|(reviewer, state)| reviewer == login && states.contains(&state.as_str()))
        })
    };
    // With no login the cached flag stands, as the snapshot leaves it.
    let approved_by_me = |pr: &PrInfo| match me {
        Some(_) => reviewed_by_me(pr, &["APPROVED"]),
        None => pr.approved_by_me,
    };
    let mine = open
        .iter()
        .filter(|pr| me.is_some_and(|login| pr.author == login));
    let to_review = open.iter().filter(|pr| {
        !pr.is_draft
            && me.is_none_or(|login| pr.author != login)
            && !approved_by_me(pr)
            && !reviewed_by_me(pr, &["APPROVED", "CHANGES_REQUESTED"])
    });
    (mine.copied().collect(), to_review.copied().collect())
}

/// Each remote's pull requests: every remote the cache holds or a project
/// names, keyed by the exact string the record and the cache use.
pub fn build_prs(
    file: &ProjectsFile,
    cache: &HashMap<String, Vec<PrInfo>>,
    fetched_at: &HashMap<String, u64>,
    me: Option<&str>,
) -> BTreeMap<String, Prs> {
    let named = file.projects.iter().filter_map(|p| p.remote.as_ref());
    let remotes: BTreeSet<&String> = cache.keys().chain(named).collect();
    remotes
        .into_iter()
        .map(|remote| {
            let cached = cache.get(remote).map(Vec::as_slice).unwrap_or_default();
            let mut rows: Vec<PrRow> = cached.iter().map(|pr| pr_row(pr, me)).collect();
            let projects = file
                .projects
                .iter()
                .filter(|project| project.remote.as_ref() == Some(remote))
                .map(|project| project_prs(project, cached, me, &mut rows))
                .collect();
            let prs = Prs {
                rows,
                fetched_at_ms: fetched_at.get(remote).copied(),
                projects,
            };
            (remote.clone(), prs)
        })
        .collect()
}

/// One project's lists over its remote's cached rows, with its dismissed
/// numbers left out of mine, to review and recently merged. A project known
/// only by its remote lists only what it saved and opened.
fn project_prs(
    project: &ProjectRecord,
    cached: &[PrInfo],
    me: Option<&str>,
    rows: &mut Vec<PrRow>,
) -> ProjectPrs {
    let numbers = |prs: Vec<&PrInfo>| prs.iter().map(|pr| pr.number).collect();
    let dismissed = &project.dismissed_prs;
    let (mine, to_review, recently_merged) = if remote_only(project) {
        Default::default()
    } else {
        let (mine, to_review) = listed_open_prs(cached, dismissed, me);
        let shown = cached.iter().filter(|pr| !dismissed.contains(&pr.number));
        let merged = sidebar::recently_merged_prs(shown.cloned().collect());
        (
            numbers(mine),
            numbers(to_review),
            merged.iter().map(|pr| pr.number).collect(),
        )
    };
    let mut saved: Vec<_> = project.saved_prs.iter().collect();
    saved.sort_by_key(|entry| Reverse(entry.saved_at_ms));
    let saved = saved
        .into_iter()
        .filter_map(|entry| entry_row(entry.number, &entry.title, cached, rows))
        .collect();
    let mut recent: Vec<_> = project.recent_prs.iter().collect();
    recent.sort_by_key(|entry| Reverse(entry.viewed_at_ms));
    let recent = recent
        .into_iter()
        .filter_map(|entry| entry_row(entry.number, &entry.title, cached, rows))
        .collect();
    ProjectPrs {
        project: project.id.clone(),
        mine,
        to_review,
        recently_merged,
        saved,
        recent,
        dismissed: dismissed.clone(),
    }
}

/// A saved or recent entry's number, once a row holds it: the cached row, or
/// a title-only one added for an entry the cache lacks. An entry with
/// neither a row nor a title is left out, as the snapshot leaves it out.
fn entry_row(number: u64, title: &str, cached: &[PrInfo], rows: &mut Vec<PrRow>) -> Option<u64> {
    if cached.iter().any(|pr| pr.number == number) {
        return Some(number);
    }
    if title.is_empty() {
        return None;
    }
    if !rows.iter().any(|row| row.number == number) {
        rows.push(pr_row(&sidebar::minimal_pr_info(number, title), None));
    }
    Some(number)
}

/// The wire row for a cached PR. With a login, whether it approved is read
/// from the latest reviews, as the snapshot reads it; without one the
/// cached flag stands.
pub fn pr_row(pr: &PrInfo, me: Option<&str>) -> PrRow {
    let approved_by_me = match me {
        Some(login) => pr
            .latest_reviewer_states
            .iter()
            .any(|(reviewer, state)| reviewer == login && state == "APPROVED"),
        None => pr.approved_by_me,
    };
    PrRow {
        number: pr.number,
        title: pr.title.clone(),
        head_ref: pr.head_ref.clone(),
        base_ref: pr.base_ref.clone(),
        head_oid: pr.head_oid.clone(),
        state: pr.state.clone(),
        is_draft: pr.is_draft,
        author: pr.author.clone(),
        assignees: pr.assignees.clone(),
        reviewers: pr.reviewers.clone(),
        checks_state: pr.checks_state.clone(),
        review_decision: pr.review_decision.clone(),
        merged_at: pr.merged_at.clone(),
        updated_at: pr.updated_at.clone(),
        approved_by_me,
    }
}

/// The inbox as the snapshot shows it: the kinds `prefs` hides are left out
/// of the items and of the unread count.
pub fn build_inbox(state: &InboxState, prefs: &InboxConfig) -> Inbox {
    let items: Vec<InboxItem> = state
        .items
        .iter()
        .filter(|item| prefs.shows(&item.kind))
        .map(|item| InboxItem {
            id: item.id.clone(),
            kind: item.kind.clone(),
            category: crate::app_records::inbox::category_for_kind(&item.kind)
                .as_str()
                .to_string(),
            severity: item.severity.clone(),
            title: item.title.clone(),
            body: item.body.clone(),
            source: item.source.clone(),
            target: InboxTarget {
                project_id: item.target.project_id.clone(),
                repo_root: item.target.repo_root.clone(),
                remote: item.target.remote.clone(),
                pr_number: item.target.pr_number,
                branch: item.target.branch.clone(),
                url: item.target.url.clone(),
            },
            created_at_ms: item.created_at_ms,
            read_at_ms: item.read_at_ms,
            dedupe_key: item.dedupe_key.clone(),
        })
        .collect();
    let unread = items
        .iter()
        .filter(|item| item.read_at_ms.is_none())
        .count();
    Inbox {
        items,
        unread_count: u64::try_from(unread).unwrap_or(u64::MAX),
        last_refresh_ms: state.last_refresh_ms,
    }
}

/// The wire form of the snapshot's worktree rows, without which one is
/// current.
pub fn worktree_rows(rows: Vec<WorktreeRecord>) -> Worktrees {
    Worktrees {
        worktrees: rows
            .into_iter()
            .map(|row| Worktree {
                path: row.path,
                branch: row.branch,
                is_pr: row.is_pr,
                pr_number: row.pr_number,
                is_merged: row.is_merged,
                remote: row.remote,
            })
            .collect(),
    }
}

fn remote_only(project: &ProjectRecord) -> bool {
    project.root_path.is_empty() && project.remote.is_some()
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
