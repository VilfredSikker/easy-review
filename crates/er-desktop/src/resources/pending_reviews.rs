use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use er_protocol::PendingReview as Review;
use er_service::front_end::TabKey;
use er_service::{PrRef, TabContext};

pub const HELD_FOR: Duration = Duration::from_secs(15);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadScope {
    repo_root: String,
    is_remote: bool,
    remote_repo: Option<String>,
    pr_number: Option<u64>,
    pr_head_ref: Option<String>,
    local_branch_view: Option<String>,
    head_oid: Option<String>,
}

impl ReadScope {
    pub fn of(context: &TabContext, head_oid: Option<String>) -> Self {
        Self {
            repo_root: context.repo_root.clone(),
            is_remote: context.is_remote,
            remote_repo: context.remote_repo.clone(),
            pr_number: context.pr_number,
            pr_head_ref: context.pr_head_ref.clone(),
            local_branch_view: context.local_branch_view.clone(),
            head_oid,
        }
    }
}

struct Held {
    scope: ReadScope,
    pr: PrRef,
    review: Review,
    at: Instant,
}

// ADR 0123
#[derive(Clone)]
pub struct PendingReviews {
    held: Arc<Mutex<HashMap<TabKey, Held>>>,
    now: Arc<dyn Fn() -> Instant + Send + Sync>,
}

impl Default for PendingReviews {
    fn default() -> Self {
        Self::with_clock(Instant::now)
    }
}

impl PendingReviews {
    pub fn with_clock(now: impl Fn() -> Instant + Send + Sync + 'static) -> Self {
        Self {
            held: Arc::default(),
            now: Arc::new(now),
        }
    }

    pub fn read<E>(
        &self,
        tab: TabKey,
        scope: ReadScope,
        fetch: impl FnOnce() -> Result<(PrRef, Review), E>,
    ) -> Result<(PrRef, Review), E> {
        if let Some(held) = self.fresh(tab, &scope) {
            return Ok(held);
        }
        let (pr, review) = fetch()?;
        self.hold(tab, scope, pr.clone(), review.clone());
        Ok((pr, review))
    }

    pub fn hold(&self, tab: TabKey, scope: ReadScope, pr: PrRef, review: Review) {
        let at = (self.now)();
        self.lock().insert(
            tab,
            Held {
                scope,
                pr,
                review,
                at,
            },
        );
    }

    pub fn forget(&self, pr: &PrRef) {
        self.lock().retain(|_, held| held.pr != *pr);
    }

    pub fn forget_tab(&self, tab: TabKey) {
        self.lock().remove(&tab);
    }

    fn fresh(&self, tab: TabKey, scope: &ReadScope) -> Option<(PrRef, Review)> {
        let now = (self.now)();
        let held = self.lock();
        let entry = held.get(&tab)?;
        (entry.scope == *scope && now.saturating_duration_since(entry.at) < HELD_FOR)
            .then(|| (entry.pr.clone(), entry.review.clone()))
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<TabKey, Held>> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    fn context() -> TabContext {
        TabContext {
            er_dir: String::new(),
            comments_dir: String::new(),
            is_remote: true,
            repo_root: "/repo".into(),
            base_branch: "main".into(),
            scope: String::new(),
            remote_repo: Some("acme/widgets".into()),
            pr_number: Some(7),
            pr_head_ref: Some("topic".into()),
            local_branch_view: None,
            checkout_root: None,
            branch_diff_hash: String::new(),
            diff_hash: String::new(),
        }
    }

    fn pr() -> PrRef {
        PrRef {
            owner: "acme".into(),
            repo: "widgets".into(),
            number: 7,
        }
    }

    struct Window {
        tab: TabKey,
        held: PendingReviews,
        secs: Arc<AtomicU64>,
        calls: AtomicU64,
    }

    impl Window {
        fn new() -> Self {
            let start = Instant::now();
            let secs = Arc::new(AtomicU64::new(0));
            let clock = Arc::clone(&secs);
            Self {
                tab: TabKey::next(),
                held: PendingReviews::with_clock(move || {
                    start + Duration::from_secs(clock.load(Ordering::SeqCst))
                }),
                secs,
                calls: AtomicU64::new(0),
            }
        }

        fn read(&self, head: &str) {
            let scope = ReadScope::of(&context(), Some(head.into()));
            let read = self.held.read(self.tab, scope, || {
                self.calls.fetch_add(1, Ordering::SeqCst);
                Ok::<_, ()>((pr(), Review::default()))
            });
            assert!(read.is_ok());
        }

        fn calls(&self) -> u64 {
            self.calls.load(Ordering::SeqCst)
        }

        fn wait(&self, secs: u64) {
            self.secs.fetch_add(secs, Ordering::SeqCst);
        }
    }

    #[test]
    fn a_read_within_the_window_is_served_from_the_last_answer() {
        let reads = Window::new();
        reads.read("a");
        reads.wait(HELD_FOR.as_secs() - 1);
        reads.read("a");
        assert_eq!(reads.calls(), 1);
        reads.wait(1);
        reads.read("a");
        assert_eq!(reads.calls(), 2);
    }

    #[test]
    fn a_new_head_or_a_write_reads_again() {
        let reads = Window::new();
        reads.read("a");
        reads.read("b");
        assert_eq!(reads.calls(), 2);
        reads.held.forget(&pr());
        reads.read("b");
        assert_eq!(reads.calls(), 3);
        reads.held.forget_tab(reads.tab);
        reads.read("b");
        assert_eq!(reads.calls(), 4);
    }
}
