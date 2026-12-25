//! The owner's fetches: the PR-list refresh, one PR fetched on its own, and
//! the GitHub status fetch, with the bookkeeping `jobs` and `pr_status`
//! read. Each refresh or fetch that may wait on `gh` starts through a guard.
//! The kicks run on threads of their own, so their callers never wait;
//! `refresh_status_now` fetches on its caller's thread under the same guard,
//! so its caller waits for the status.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use er_github::GitHub;

use super::{lock, AppOwner};
use crate::app_records::sidebar::{GithubStatusRecord, PrInfo};
use crate::app_records::{gh_status_cache, pr_cache, status_fetch};
use crate::backoff::Backoff;

pub type StatusKey = (String, String, u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusFetched {
    Stored,
    Superseded,
    Failed,
}

pub type StatusSource = dyn Fn(&str, &str, u64) -> Option<GithubStatusRecord> + Send + Sync;

#[derive(Default)]
pub(super) struct Fetches {
    pr_list_running: AtomicBool,
    pr_list_clock: AtomicU64,
    /// Keys with a status fetch running; a second fetch of one is refused.
    in_flight: Mutex<HashSet<StatusKey>>,
    /// Every key a status fetch has started for, each with a count that
    /// moves when its fetch starts or ends, so only that PR's `pr_status`
    /// pushes. The relay keeps watching the keys after the fetch ends, so the
    /// end of a first fetch that stored nothing still reaches the page as
    /// `fetching: false`.
    clocks: Mutex<HashMap<StatusKey, u64>>,
    attempts: Mutex<HashMap<StatusKey, Attempt>>,
    /// Where a status fetch gets its status in place of `gh`, once set.
    #[cfg(any(test, feature = "test-support"))]
    source: std::sync::OnceLock<Box<StatusSource>>,
}

struct Attempt {
    retry_at: Instant,
    backoff: Backoff,
}

const READ_RETRY: Backoff = Backoff::new(Duration::from_secs(30), Duration::from_mins(5));

impl AppOwner {
    /// The PR cache, for readers; the owner is its one writer.
    pub fn pr_cache(&self) -> &pr_cache::PrCacheMap {
        &self.pr_cache
    }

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

    pub fn pr_list_running(&self) -> bool {
        self.fetches.pr_list_running.load(Ordering::Acquire)
    }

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
        after: impl FnOnce(Vec<(String, String)>) + Send + 'static,
    ) {
        let Some(refresh) = self.begin_pr_list_refresh() else {
            return;
        };
        let owner = Arc::clone(self);
        std::thread::spawn(move || {
            let failed = match &remote {
                None => owner.refresh_prs(github),
                Some(remote) => match owner.refresh_remote_prs(github, remote) {
                    Ok(()) => Vec::new(),
                    Err(error) => vec![(remote.clone(), error)],
                },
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

    pub fn status_fetching(&self, key: &StatusKey) -> bool {
        lock(&self.fetches.in_flight).contains(key)
    }

    pub fn status_fetched(&self) -> Vec<StatusKey> {
        lock(&self.fetches.clocks).keys().cloned().collect()
    }

    pub fn status_fetch_revision(&self, key: &StatusKey) -> u64 {
        lock(&self.fetches.clocks).get(key).copied().unwrap_or(0)
    }

    pub fn kick_github_status_refresh(
        self: &Arc<Self>,
        github: Arc<dyn GitHub>,
        owner: String,
        repo: String,
        number: u64,
    ) {
        let key = (owner.clone(), repo.clone(), number);
        let Some(fetch) = self.begin_status_fetch(&key) else {
            return;
        };
        let this = Arc::clone(self);
        std::thread::spawn(move || {
            let _fetch = fetch;
            if this.fetch_and_store_github_status(&*github, &owner, &repo, number)
                == StatusFetched::Stored
            {
                this.save_statuses();
            }
        });
    }

    pub fn kick_status_on_read(
        self: &Arc<Self>,
        github: Arc<dyn GitHub>,
        owner: String,
        repo: String,
        number: u64,
    ) {
        let key = (owner.clone(), repo.clone(), number);
        if self.claim_status_read(&key, Instant::now()) {
            self.kick_github_status_refresh(github, owner, repo, number);
        }
    }

    pub(super) fn claim_status_read(&self, key: &StatusKey, now: Instant) -> bool {
        let mut attempts = lock(&self.fetches.attempts);
        let attempt = attempts.entry(key.clone()).or_insert(Attempt {
            retry_at: now,
            backoff: READ_RETRY,
        });
        if now < attempt.retry_at {
            return false;
        }
        attempt.retry_at = now + attempt.backoff.wait();
        true
    }

    fn record_status_attempt(&self, key: &StatusKey, fetched: bool) {
        let now = Instant::now();
        let mut attempts = lock(&self.fetches.attempts);
        let attempt = attempts.entry(key.clone()).or_insert(Attempt {
            retry_at: now,
            backoff: READ_RETRY,
        });
        if fetched {
            attempt.backoff.succeeded();
        } else {
            attempt.backoff.failed();
        }
        attempt.retry_at = now + attempt.backoff.wait();
    }

    /// Fetches the status of `(owner, repo, number)` on the caller's thread,
    /// saves it and publishes, so a caller that answers after it shows the
    /// result. A kick would skip a key whose fetch already runs and leave the
    /// card on the state from before the caller's change until the next
    /// poll; the ticket keeps that older fetch from overwriting this one.
    pub fn refresh_status_now(
        self: &Arc<Self>,
        github: &dyn GitHub,
        owner: &str,
        repo: &str,
        number: u64,
    ) {
        let key = (owner.to_string(), repo.to_string(), number);
        // A fetch already running ends on its own guard; this one shows only
        // when it began the fetch.
        let _fetch = self.begin_status_fetch(&key);
        if self.fetch_and_store_github_status(github, owner, repo, number) == StatusFetched::Stored
        {
            self.save_statuses();
        }
        self.publish();
    }

    /// Has every status fetch from here on ask `source` in place of `gh`,
    /// so a test runs one with no subprocess. The first call wins.
    #[cfg(any(test, feature = "test-support"))]
    pub fn set_status_source(
        &self,
        source: impl Fn(&str, &str, u64) -> Option<GithubStatusRecord> + Send + Sync + 'static,
    ) {
        let _ = self.fetches.source.set(Box::new(source));
    }

    fn tick(&self, clock: &AtomicU64) {
        clock.fetch_add(1, Ordering::AcqRel);
        self.wake_relay();
    }

    fn tick_status(&self, key: &StatusKey) {
        *lock(&self.fetches.clocks).entry(key.clone()).or_insert(0) += 1;
        self.wake_relay();
    }

    pub fn wake_relay(&self) {
        if let Some(wake) = lock(&self.wake).as_ref() {
            let _ = wake.send(());
        }
    }
}

/// The status cache. The owner hands out no handle to it, so it has one
/// writer, and each store and prune publishes.
impl AppOwner {
    #[cfg(any(test, feature = "test-support"))]
    fn status_source(&self) -> Option<&StatusSource> {
        self.fetches.source.get().map(|source| &**source)
    }

    #[cfg(not(any(test, feature = "test-support")))]
    #[expect(
        clippy::unused_self,
        reason = "matches the test-support build's signature"
    )]
    fn status_source(&self) -> Option<&StatusSource> {
        None
    }

    /// The last fetched GitHub status of `key`. The cache itself stays
    /// private, so the owner is its one writer.
    pub fn status(&self, key: &StatusKey) -> Option<GithubStatusRecord> {
        lock(&self.gh_status).get(key).cloned()
    }

    pub fn save_statuses(&self) {
        gh_status_cache::save_persisted_gh_status_cache(&self.gh_status);
    }

    /// Fetches one PR's GitHub status and stores it under a ticket, which
    /// keeps an older fetch from overwriting a newer one, then publishes.
    /// Persisting is left to the caller. Answers whether it stored.
    pub fn fetch_and_store_github_status(
        &self,
        github: &dyn GitHub,
        owner: &str,
        repo: &str,
        number: u64,
    ) -> StatusFetched {
        let ticket = gh_status_cache::begin_fetch();
        let began_ms = er_core::clock::now_epoch_ms();
        let status = match self.status_source() {
            Some(source) => source(owner, repo, number),
            None => {
                status_fetch::fetch_github_status(github, owner, repo, number, self.change_hook())
            }
        };
        let key = (owner.to_string(), repo.to_string(), number);
        self.record_status_attempt(&key, status.is_some());
        let Some(status) = status else {
            return StatusFetched::Failed;
        };
        if self.store_status_begun(key, ticket, began_ms, status) {
            StatusFetched::Stored
        } else {
            StatusFetched::Superseded
        }
    }

    /// Stores a fetched status under its ticket, then publishes, so
    /// `pr_status` moves with the store and no later write has to wake it.
    /// Answers whether it stored.
    pub fn store_github_status(
        &self,
        key: StatusKey,
        ticket: u64,
        status: GithubStatusRecord,
    ) -> bool {
        let began_ms = er_core::clock::now_epoch_ms();
        self.store_status_begun(key, ticket, began_ms, status)
    }

    pub(crate) fn store_status_begun(
        &self,
        key: StatusKey,
        ticket: u64,
        began_ms: u64,
        status: GithubStatusRecord,
    ) -> bool {
        let me = lock(&self.gh_user).clone();
        let facts = pr_cache::ListedFacts::of(&status, me.as_deref());
        let stored = gh_status_cache::store_fetched(&self.gh_status, key, ticket, status);
        if stored {
            pr_cache::patch_listed_facts(&self.pr_cache, &self.pr_fetched_at, &facts, began_ms);
            self.publish();
        }
        stored
    }

    /// Drops every held status outside `keep`, publishes, then saves, so a
    /// pruned status leaves `pr_status` with the prune.
    pub fn prune_statuses(&self, keep: &HashSet<StatusKey>) {
        gh_status_cache::prune_gh_status_cache(&mut lock(&self.gh_status), keep);
        lock(&self.fetches.attempts).retain(|key, _| keep.contains(key));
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
