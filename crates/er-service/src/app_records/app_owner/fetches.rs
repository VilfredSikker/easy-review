//! The owner's fetches: the PR-list refresh, one PR fetched on its own, and
//! the GitHub status fetch, with the bookkeeping `jobs` and `pr_status`
//! read. Each refresh or fetch that may wait on `gh` starts through a guard.
//! The kicks run on threads of their own, so their callers never wait;
//! `refresh_status_now` fetches on its caller's thread under the same guard,
//! so its caller waits for the status.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use er_engine::github::GitHub;

use super::{lock, AppOwner};
use crate::app_records::sidebar::{GithubStatusSnapshot, PrInfo};
use crate::app_records::{gh_status_cache, pr_cache, status_fetch};

/// A status's key: `(owner, repo, number)`.
pub type StatusKey = (String, String, u64);

#[cfg(any(test, feature = "test-support"))]
/// What [`AppOwner::set_status_source`] takes: one PR's status, fetched.
pub type StatusSource = dyn Fn(&str, &str, u64) -> Option<GithubStatusSnapshot> + Send + Sync;

#[derive(Default)]
pub(super) struct Fetches {
    /// Whether a PR-list refresh is running, which `jobs` shows.
    pr_list_running: AtomicBool,
    /// Moves when a PR-list refresh starts or ends, so `jobs` pushes it.
    pr_list_clock: AtomicU64,
    /// Keys with a status fetch running; a second fetch of one is refused.
    in_flight: Mutex<HashSet<StatusKey>>,
    /// Every key a status fetch has started for, each with a count that
    /// moves when its fetch starts or ends, so only that PR's `pr_status`
    /// pushes. The relay keeps watching the keys after the fetch ends, so the
    /// end of a first fetch that stored nothing still reaches the page as
    /// `fetching: false`.
    clocks: Mutex<HashMap<StatusKey, u64>>,
    /// Where a status fetch gets its status in place of `gh`, once set.
    #[cfg(any(test, feature = "test-support"))]
    source: std::sync::OnceLock<Box<StatusSource>>,
}

impl AppOwner {
    /// The PR cache, for readers; the owner is its one writer.
    pub fn pr_cache(&self) -> &pr_cache::PrCacheMap {
        &self.pr_cache
    }

    /// The GitHub login, once known.
    pub fn gh_user(&self) -> &crate::app_records::sidebar::GhUser {
        &self.gh_user
    }

    /// Marks a PR-list refresh as running and moves `jobs`; None when one
    /// already runs. The check and the mark are one swap. Dropping the guard
    /// ends the refresh, so a panic or an early return cannot leave it on.
    pub fn begin_pr_list_refresh(self: &Arc<Self>) -> Option<PrListRefresh> {
        if self.fetches.pr_list_running.swap(true, Ordering::AcqRel) {
            return None;
        }
        self.tick(&self.fetches.pr_list_clock);
        Some(PrListRefresh(Arc::clone(self)))
    }

    /// Whether a PR-list refresh is running.
    pub fn pr_list_running(&self) -> bool {
        self.fetches.pr_list_running.load(Ordering::Acquire)
    }

    /// How many times a PR-list refresh started or ended.
    pub fn pr_list_revision(&self) -> u64 {
        self.fetches.pr_list_clock.load(Ordering::Acquire)
    }

    /// Starts a PR-list refresh on a thread of its own, of every project
    /// remote or of `remote` alone, then runs `after` with the remotes whose
    /// fetch failed, before the refresh ends. A refresh already running
    /// absorbs it.
    pub fn kick_pr_list_refresh(
        self: &Arc<Self>,
        github: Arc<dyn GitHub>,
        remote: Option<String>,
        after: impl FnOnce(Vec<String>) + Send + 'static,
    ) {
        let Some(refresh) = self.begin_pr_list_refresh() else {
            return;
        };
        let owner = Arc::clone(self);
        std::thread::spawn(move || {
            let failed = match &remote {
                None => owner.refresh_prs(github),
                Some(remote) if owner.refresh_remote_prs(github, remote) => Vec::new(),
                Some(remote) => vec![remote.clone()],
            };
            after(failed);
            drop(refresh);
        });
    }

    /// One PR of `remote`: the cached row, or a fetch that the cache then
    /// holds, so a prefetched open pays no network on the click.
    pub fn cache_single_pr_for_remote(
        &self,
        github: &dyn GitHub,
        remote: &str,
        number: u64,
    ) -> Result<PrInfo, String> {
        let cached = lock(&self.pr_cache)
            .get(remote)
            .and_then(|prs| prs.iter().find(|pr| pr.number == number).cloned());
        if let Some(pr) = cached {
            return Ok(pr);
        }
        let fetched = pr_cache::fetch_single_pr_for_remote(github, remote, number)?;
        self.cache_pr(remote, fetched.clone());
        Ok(fetched)
    }

    /// Marks the status fetch of `key` as running and moves its `pr_status`;
    /// None when it already runs. Dropping the guard ends the fetch.
    pub fn begin_status_fetch(self: &Arc<Self>, key: &StatusKey) -> Option<StatusFetch> {
        if !lock(&self.fetches.in_flight).insert(key.clone()) {
            return None;
        }
        self.tick_status(key);
        Some(StatusFetch {
            owner: Arc::clone(self),
            key: key.clone(),
        })
    }

    /// Whether the status fetch of `key` is running.
    pub fn status_fetching(&self, key: &StatusKey) -> bool {
        lock(&self.fetches.in_flight).contains(key)
    }

    /// Every key a status fetch has started for.
    pub fn status_fetched(&self) -> Vec<StatusKey> {
        lock(&self.fetches.clocks).keys().cloned().collect()
    }

    /// How many times a status fetch of `key` started or ended.
    pub fn status_fetch_revision(&self, key: &StatusKey) -> u64 {
        lock(&self.fetches.clocks).get(key).copied().unwrap_or(0)
    }

    /// Starts a status fetch of `(owner, repo, number)` on a thread of its
    /// own and saves the cache when it stored. A fetch of the key already
    /// running absorbs it.
    pub fn kick_github_status_refresh(self: &Arc<Self>, owner: String, repo: String, number: u64) {
        let key = (owner.clone(), repo.clone(), number);
        let Some(fetch) = self.begin_status_fetch(&key) else {
            return;
        };
        let this = Arc::clone(self);
        std::thread::spawn(move || {
            let _fetch = fetch;
            if this.fetch_and_store_github_status(&owner, &repo, number) {
                this.save_statuses();
            }
        });
    }

    /// Fetches the status of `(owner, repo, number)` on the caller's thread,
    /// saves it and publishes, so a caller that answers after it shows the
    /// result. A kick would skip a key whose fetch already runs and leave the
    /// card on the state from before the caller's change until the next
    /// poll; the ticket keeps that older fetch from overwriting this one.
    pub fn refresh_status_now(self: &Arc<Self>, owner: &str, repo: &str, number: u64) {
        let key = (owner.to_string(), repo.to_string(), number);
        // A fetch already running ends on its own guard; this one shows only
        // when it began the fetch.
        let _fetch = self.begin_status_fetch(&key);
        if self.fetch_and_store_github_status(owner, repo, number) {
            self.save_statuses();
        }
        self.publish();
    }

    /// Has every status fetch from here on ask `source` in place of `gh`,
    /// so a test runs one with no subprocess. The first call wins.
    #[cfg(any(test, feature = "test-support"))]
    pub fn set_status_source(
        &self,
        source: impl Fn(&str, &str, u64) -> Option<GithubStatusSnapshot> + Send + Sync + 'static,
    ) {
        let _ = self.fetches.source.set(Box::new(source));
    }

    /// Moves `clock` and wakes the relay.
    fn tick(&self, clock: &AtomicU64) {
        clock.fetch_add(1, Ordering::AcqRel);
        self.wake_relay();
    }

    /// Moves the status clock of `key` alone and wakes the relay.
    fn tick_status(&self, key: &StatusKey) {
        *lock(&self.fetches.clocks).entry(key.clone()).or_insert(0) += 1;
        self.wake_relay();
    }

    fn wake_relay(&self) {
        if let Some(wake) = lock(&self.wake).as_ref() {
            let _ = wake.send(());
        }
    }
}

/// The status cache. The owner hands out no handle to it, so it has one
/// writer, and each store and prune publishes.
impl AppOwner {
    /// The last fetched GitHub status of `key`. The cache itself stays
    /// private, so the owner is its one writer.
    pub fn status(&self, key: &StatusKey) -> Option<GithubStatusSnapshot> {
        lock(&self.gh_status).get(key).cloned()
    }

    /// Saves the held statuses to disk.
    pub fn save_statuses(&self) {
        gh_status_cache::save_persisted_gh_status_cache(&self.gh_status);
    }

    /// Fetches one PR's GitHub status and stores it under a ticket, which
    /// keeps an older fetch from overwriting a newer one, then publishes.
    /// Persisting is left to the caller. Answers whether it stored.
    pub fn fetch_and_store_github_status(&self, owner: &str, repo: &str, number: u64) -> bool {
        let ticket = gh_status_cache::begin_fetch();
        #[cfg(any(test, feature = "test-support"))]
        let scripted = self
            .fetches
            .source
            .get()
            .map(|source| source(owner, repo, number));
        #[cfg(not(any(test, feature = "test-support")))]
        let scripted: Option<Option<GithubStatusSnapshot>> = None;
        let status = scripted.unwrap_or_else(|| {
            status_fetch::fetch_github_status(owner, repo, number, self.change_hook())
        });
        let Some(status) = status else {
            return false;
        };
        let key = (owner.to_string(), repo.to_string(), number);
        self.store_github_status(key, ticket, status)
    }

    /// Stores a fetched status under its ticket, then publishes, so
    /// `pr_status` moves with the store and no later write has to wake it.
    /// Answers whether it stored.
    pub fn store_github_status(
        &self,
        key: StatusKey,
        ticket: u64,
        status: GithubStatusSnapshot,
    ) -> bool {
        let stored = gh_status_cache::store_fetched(&self.gh_status, key, ticket, status);
        if stored {
            self.publish();
        }
        stored
    }

    /// Drops every held status outside `keep`, publishes, then saves, so a
    /// pruned status leaves `pr_status` with the prune.
    pub fn prune_statuses(&self, keep: &HashSet<StatusKey>) {
        gh_status_cache::prune_gh_status_cache(&mut lock(&self.gh_status), keep);
        self.publish();
        self.save_statuses();
    }
}

/// A running PR-list refresh. Dropping it marks the refresh as done and
/// moves `jobs`.
#[must_use = "dropping the guard ends the refresh"]
pub struct PrListRefresh(Arc<AppOwner>);

impl Drop for PrListRefresh {
    fn drop(&mut self) {
        let fetches = &self.0.fetches;
        fetches.pr_list_running.store(false, Ordering::Release);
        self.0.tick(&fetches.pr_list_clock);
    }
}

/// A running status fetch. Dropping it marks the fetch as done and moves its
/// PR's `pr_status`.
#[must_use = "dropping the guard ends the fetch"]
pub struct StatusFetch {
    owner: Arc<AppOwner>,
    key: StatusKey,
}

impl Drop for StatusFetch {
    fn drop(&mut self) {
        lock(&self.owner.fetches.in_flight).remove(&self.key);
        self.owner.tick_status(&self.key);
    }
}
