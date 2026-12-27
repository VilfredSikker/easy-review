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
    in_flight: Mutex<HashSet<StatusKey>>,
    clocks: Mutex<HashMap<StatusKey, u64>>,
    attempts: Mutex<HashMap<StatusKey, Attempt>>,
    #[cfg(any(test, feature = "test-support"))]
    source: std::sync::OnceLock<Box<StatusSource>>,
}

struct Attempt {
    retry_at: Instant,
    backoff: Backoff,
}

const READ_RETRY: Backoff = Backoff::new(Duration::from_secs(30), Duration::from_mins(5));

impl AppOwner {
    pub fn pr_cache(&self) -> &pr_cache::PrCacheMap {
        &self.pr_cache
    }

    pub fn gh_user(&self) -> &crate::app_records::sidebar::GhUser {
        &self.gh_user
    }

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

    pub fn refresh_status_now(
        self: &Arc<Self>,
        github: &dyn GitHub,
        owner: &str,
        repo: &str,
        number: u64,
    ) {
        let key = (owner.to_string(), repo.to_string(), number);
        let _fetch = self.begin_status_fetch(&key);
        if self.fetch_and_store_github_status(github, owner, repo, number) == StatusFetched::Stored
        {
            self.save_statuses();
        }
        self.publish();
    }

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

    pub fn status(&self, key: &StatusKey) -> Option<GithubStatusRecord> {
        lock(&self.gh_status).get(key).cloned()
    }

    pub fn save_statuses(&self) {
        gh_status_cache::save_persisted_gh_status_cache(&self.gh_status);
    }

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

    pub fn prune_statuses(&self, keep: &HashSet<StatusKey>) {
        gh_status_cache::prune_gh_status_cache(&mut lock(&self.gh_status), keep);
        lock(&self.fetches.attempts).retain(|key, _| keep.contains(key));
        self.publish();
        self.save_statuses();
    }
}

#[must_use = "dropping the guard ends the refresh"]
pub struct PrListRefresh(Arc<AppOwner>);

impl Drop for PrListRefresh {
    fn drop(&mut self) {
        let fetches = &self.0.fetches;
        fetches.pr_list_running.store(false, Ordering::Release);
        self.0.tick(&fetches.pr_list_clock);
    }
}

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
