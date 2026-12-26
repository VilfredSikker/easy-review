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
    current_branch: String,
    head_oid: Option<String>,
}

impl ReadScope {
    pub fn of(context: &TabContext, current_branch: &str, head_oid: Option<String>) -> Self {
        Self {
            repo_root: context.repo_root.clone(),
            is_remote: context.is_remote,
            remote_repo: context.remote_repo.clone(),
            pr_number: context.pr_number,
            pr_head_ref: context.pr_head_ref.clone(),
            local_branch_view: context.local_branch_view.clone(),
            current_branch: current_branch.to_string(),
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

#[derive(Default)]
struct Answers {
    held: HashMap<TabKey, Held>,
    writes: u64,
    tab_writes: HashMap<TabKey, u64>,
    pr_writes: HashMap<PrRef, u64>,
}

impl Answers {
    fn wrote(&mut self, tab: Option<TabKey>, pr: Option<&PrRef>) {
        self.writes += 1;
        if let Some(tab) = tab {
            self.tab_writes.insert(tab, self.writes);
        }
        if let Some(pr) = pr {
            self.pr_writes.insert(pr.clone(), self.writes);
        }
    }

    fn unwritten_since(&self, started: u64, tab: TabKey, pr: &PrRef) -> bool {
        let last = |at: Option<&u64>| at.copied().unwrap_or(0);
        last(self.tab_writes.get(&tab)) <= started && last(self.pr_writes.get(pr)) <= started
    }
}

// ADR 0123
#[derive(Clone)]
pub struct PendingReviews {
    answers: Arc<Mutex<Answers>>,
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
            answers: Arc::default(),
            now: Arc::new(now),
        }
    }

    pub fn read<E>(
        &self,
        tab: TabKey,
        scope: ReadScope,
        fetch: impl FnOnce() -> Result<(PrRef, Review), E>,
    ) -> Result<(PrRef, Review), E> {
        let started = {
            let now = (self.now)();
            let answers = self.lock();
            if let Some(entry) = answers.held.get(&tab) {
                if entry.scope == scope && now.saturating_duration_since(entry.at) < HELD_FOR {
                    return Ok((entry.pr.clone(), entry.review.clone()));
                }
            }
            answers.writes
        };
        let (pr, review) = fetch()?;
        let now = (self.now)();
        let mut answers = self.lock();
        if answers.unwritten_since(started, tab, &pr) {
            prune(&mut answers.held, now);
            answers.held.insert(
                tab,
                Held {
                    scope,
                    pr: pr.clone(),
                    review: review.clone(),
                    at: now,
                },
            );
        }
        Ok((pr, review))
    }

    pub fn hold(&self, tab: TabKey, scope: ReadScope, pr: PrRef, review: Review) {
        let at = (self.now)();
        let mut answers = self.lock();
        answers.wrote(Some(tab), Some(&pr));
        prune(&mut answers.held, at);
        answers.held.insert(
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
        let mut answers = self.lock();
        answers.wrote(None, Some(pr));
        answers.held.retain(|_, held| held.pr != *pr);
    }

    pub fn forget_tab(&self, tab: TabKey) {
        let mut answers = self.lock();
        answers.wrote(Some(tab), None);
        answers.held.remove(&tab);
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        self.lock().held.len()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Answers> {
        self.answers.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn prune(held: &mut HashMap<TabKey, Held>, now: Instant) {
    held.retain(|_, entry| now.saturating_duration_since(entry.at) < HELD_FOR);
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
            head_oid: None,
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
            let scope = ReadScope::of(&context(), "topic", Some(head.into()));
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

    #[test]
    fn a_working_tab_that_switches_branch_reads_again() {
        let reads = Window::new();
        let on = |branch: &str| ReadScope::of(&context(), branch, None);
        let fetch = || Ok::<_, ()>((pr(), Review::default()));
        assert!(reads.held.read(reads.tab, on("a"), fetch).is_ok());
        let mut called = false;
        let read = reads.held.read(reads.tab, on("b"), || {
            called = true;
            fetch()
        });
        assert!(read.is_ok());
        assert!(called, "branch b was served branch a's review");
    }

    #[test]
    fn a_read_that_lands_after_a_write_back_leaves_the_write_back() {
        let reads = Window::new();
        let scope = ReadScope::of(&context(), "topic", None);
        let written = Review {
            review_id: Some(2),
            ..Review::default()
        };
        let stale = reads.held.read(reads.tab, scope.clone(), || {
            reads
                .held
                .hold(reads.tab, scope.clone(), pr(), written.clone());
            Ok::<_, ()>((pr(), Review::default()))
        });
        assert!(stale.is_ok());
        let after = reads
            .held
            .read(reads.tab, scope, || Err(()))
            .map(|(_, review)| review.review_id);
        assert_eq!(after, Ok(Some(2)));
    }

    #[test]
    fn a_write_on_another_pr_leaves_a_read_in_flight_to_be_kept() {
        let reads = Window::new();
        let scope = ReadScope::of(&context(), "topic", None);
        let other = PrRef { number: 8, ..pr() };
        let read = reads.held.read(reads.tab, scope.clone(), || {
            reads.held.forget(&other);
            reads.held.hold(
                TabKey::next(),
                scope.clone(),
                other.clone(),
                Review::default(),
            );
            Ok::<_, ()>((pr(), Review::default()))
        });
        assert!(read.is_ok());
        let again = reads.held.read(reads.tab, scope, || Err(()));
        assert!(again.is_ok(), "the read was not kept");
    }

    #[test]
    fn a_write_on_the_same_pr_from_another_tab_drops_a_read_in_flight() {
        let reads = Window::new();
        let scope = ReadScope::of(&context(), "topic", None);
        let read = reads.held.read(reads.tab, scope.clone(), || {
            reads
                .held
                .hold(TabKey::next(), scope.clone(), pr(), Review::default());
            Ok::<_, ()>((pr(), Review::default()))
        });
        assert!(read.is_ok());
        assert!(reads.held.read(reads.tab, scope, || Err(())).is_err());
    }

    #[test]
    fn an_answer_older_than_the_window_is_dropped_on_the_next_hold() {
        let reads = Window::new();
        let scope = ReadScope::of(&context(), "topic", None);
        reads
            .held
            .hold(TabKey::next(), scope.clone(), pr(), Review::default());
        reads.wait(HELD_FOR.as_secs());
        reads.held.hold(reads.tab, scope, pr(), Review::default());
        assert_eq!(reads.held.len(), 1);
    }
}
