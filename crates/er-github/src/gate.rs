use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crate::error::{GhError, RateKind};

pub type Clock = dyn Fn() -> u64 + Send + Sync;

type Listener = dyn Fn(RateBlock) + Send + Sync;

pub const UNKNOWN_RESET_SECS: u64 = 60;
pub const UNKNOWN_RESET_MAX_SECS: u64 = 15 * 60;
pub const LONGEST_HOLD_SECS: u64 = 65 * 60;
pub const EPISODE_GAP_SECS: u64 = 10 * 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RateBlock {
    pub until_epoch_secs: u64,
    pub reset_known: bool,
    pub kind: RateKind,
}

impl RateBlock {
    pub fn error(&self) -> GhError {
        GhError::RateLimited {
            reset_epoch_secs: (self.reset_known || self.kind == RateKind::SlowDown)
                .then_some(self.until_epoch_secs),
            kind: self.kind,
            message: String::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Caller {
    User,
    Background,
}

impl Caller {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Background => "background",
        }
    }
}

#[derive(Default)]
struct Held {
    block: Option<RateBlock>,
    unknown_streak: u32,
    succeeded_since: bool,
}

pub(crate) struct RateGate {
    clock: Arc<Clock>,
    held: Mutex<Held>,
    listener: Mutex<Option<Arc<Listener>>>,
}

impl RateGate {
    pub(crate) fn new(clock: Arc<Clock>) -> Self {
        Self {
            clock,
            held: Mutex::new(Held::default()),
            listener: Mutex::new(None),
        }
    }

    pub(crate) fn blocked(&self) -> Option<RateBlock> {
        let now = (self.clock)();
        lock(&self.held)
            .block
            .filter(|block| block.until_epoch_secs > now)
    }

    pub(crate) fn admit(&self, caller: Caller) -> Result<(), GhError> {
        match (caller, self.blocked()) {
            (Caller::Background, Some(block)) => Err(block.error()),
            _ => Ok(()),
        }
    }

    pub(crate) fn observe<T>(&self, reached_api: bool, result: &Result<T, GhError>) {
        let (reset, kind) = match result {
            Ok(_) if !reached_api => return,
            Ok(_) => {
                let mut held = lock(&self.held);
                held.unknown_streak = 0;
                held.succeeded_since = true;
                return;
            }
            Err(GhError::RateLimited {
                kind: RateKind::OverBudget,
                ..
            }) => return,
            Err(GhError::RateLimited {
                reset_epoch_secs,
                kind,
                ..
            }) => (*reset_epoch_secs, *kind),
            Err(_) => return,
        };
        let now = (self.clock)();
        let told = {
            let mut held = lock(&self.held);
            let current = held.block.filter(|block| block.until_epoch_secs > now);
            let ended = held.block.filter(|block| block.until_epoch_secs <= now);
            let soon_after =
                ended.is_some_and(|block| now - block.until_epoch_secs <= EPISODE_GAP_SECS);
            let seen = match reset {
                Some(reset) if reset > now => {
                    let longest = now.saturating_add(LONGEST_HOLD_SECS);
                    RateBlock {
                        until_epoch_secs: reset.min(longest),
                        reset_known: reset <= longest,
                        kind,
                    }
                }
                _ => {
                    if current.is_none() {
                        held.unknown_streak = if soon_after && !held.succeeded_since {
                            held.unknown_streak.saturating_add(1)
                        } else {
                            0
                        };
                    }
                    let secs = UNKNOWN_RESET_SECS
                        .saturating_mul(1 << held.unknown_streak.min(16))
                        .min(UNKNOWN_RESET_MAX_SECS);
                    RateBlock {
                        until_epoch_secs: now.saturating_add(secs),
                        reset_known: false,
                        kind,
                    }
                }
            };
            let next = match current {
                Some(block) if block.until_epoch_secs >= seen.until_epoch_secs => block,
                _ => seen,
            };
            held.block = Some(next);
            if current.is_none() {
                held.succeeded_since = false;
            }
            let episode = current.or(ended.filter(|_| soon_after));
            episode
                .is_none_or(|block| block.kind != next.kind)
                .then_some(next)
        };
        let listener = lock(&self.listener).clone();
        if let (Some(block), Some(listener)) = (told, listener) {
            listener(block);
        }
    }

    pub(crate) fn listen(&self, listener: Arc<Listener>) {
        *lock(&self.listener) = Some(listener);
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    fn gate_at(now: &Arc<AtomicU64>) -> RateGate {
        let now = Arc::clone(now);
        RateGate::new(Arc::new(move || now.load(Ordering::SeqCst)))
    }

    fn limited(reset: Option<u64>) -> Result<(), GhError> {
        Err(GhError::RateLimited {
            reset_epoch_secs: reset,
            kind: RateKind::Exhausted,
            message: "API rate limit exceeded".into(),
        })
    }

    fn slowed(retry_at: Option<u64>) -> Result<(), GhError> {
        Err(GhError::RateLimited {
            reset_epoch_secs: retry_at,
            kind: RateKind::SlowDown,
            message: "You have exceeded a secondary rate limit".into(),
        })
    }

    fn hearing(gate: &RateGate) -> Arc<Mutex<Vec<RateBlock>>> {
        let heard = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&heard);
        gate.listen(Arc::new(move |block| lock(&sink).push(block)));
        heard
    }

    fn until(gate: &RateGate) -> Option<u64> {
        gate.blocked().map(|block| block.until_epoch_secs)
    }

    const API: bool = true;

    #[test]
    fn a_known_reset_blocks_background_calls_until_it_passes() {
        let now = Arc::new(AtomicU64::new(1_000));
        let gate = gate_at(&now);
        gate.observe(API, &limited(Some(1_300)));
        assert_eq!(
            gate.admit(Caller::Background),
            Err(GhError::RateLimited {
                reset_epoch_secs: Some(1_300),
                kind: RateKind::Exhausted,
                message: String::new(),
            })
        );
        assert_eq!(gate.admit(Caller::User), Ok(()));
        now.store(1_300, Ordering::SeqCst);
        assert_eq!(gate.admit(Caller::Background), Ok(()));
    }

    #[test]
    fn an_unknown_or_past_reset_blocks_for_a_minute_and_says_so() {
        let now = Arc::new(AtomicU64::new(1_000));
        let gate = gate_at(&now);
        gate.observe(API, &limited(Some(900)));
        assert_eq!(
            gate.blocked(),
            Some(RateBlock {
                until_epoch_secs: 1_000 + UNKNOWN_RESET_SECS,
                reset_known: false,
                kind: RateKind::Exhausted,
            })
        );
        assert_eq!(
            gate.admit(Caller::Background),
            Err(GhError::RateLimited {
                reset_epoch_secs: None,
                kind: RateKind::Exhausted,
                message: String::new(),
            })
        );
        now.store(1_000 + UNKNOWN_RESET_SECS, Ordering::SeqCst);
        assert_eq!(gate.blocked(), None);
    }

    #[test]
    fn a_reset_far_in_the_future_holds_for_about_an_hour_at_most() {
        let now = Arc::new(AtomicU64::new(1_000));
        let gate = gate_at(&now);
        gate.observe(API, &limited(Some(1_000 + 5 * 24 * 3600)));
        assert_eq!(
            gate.blocked(),
            Some(RateBlock {
                until_epoch_secs: 1_000 + LONGEST_HOLD_SECS,
                reset_known: false,
                kind: RateKind::Exhausted,
            })
        );
        now.store(1_000 + LONGEST_HOLD_SECS, Ordering::SeqCst);
        assert_eq!(gate.admit(Caller::Background), Ok(()));
    }

    #[test]
    fn other_errors_and_successes_leave_the_gate_open() {
        let now = Arc::new(AtomicU64::new(1_000));
        let gate = gate_at(&now);
        gate.observe::<()>(API, &Ok(()));
        gate.observe::<()>(
            API,
            &Err(GhError::Forbidden {
                message: "no".into(),
            }),
        );
        assert_eq!(gate.blocked(), None);
    }

    #[test]
    fn a_success_inside_a_block_does_not_clear_it() {
        let now = Arc::new(AtomicU64::new(1_000));
        let gate = gate_at(&now);
        gate.observe(API, &limited(Some(1_500)));
        gate.observe::<()>(API, &Ok(()));
        assert_eq!(until(&gate), Some(1_500));
    }

    #[test]
    fn a_later_reset_extends_the_block_and_an_earlier_one_does_not_shorten_it() {
        let now = Arc::new(AtomicU64::new(1_000));
        let gate = gate_at(&now);
        gate.observe(API, &limited(Some(1_500)));
        gate.observe(API, &limited(None));
        assert_eq!(until(&gate), Some(1_500));
        gate.observe(API, &limited(Some(2_000)));
        assert_eq!(until(&gate), Some(2_000));
    }

    #[test]
    fn an_unknown_block_that_comes_straight_back_grows_until_a_success() {
        let now = Arc::new(AtomicU64::new(1_000));
        let gate = gate_at(&now);
        let mut lengths = Vec::new();
        for _ in 0..6 {
            gate.observe(API, &limited(None));
            let end = until(&gate).unwrap_or_default();
            lengths.push(end - now.load(Ordering::SeqCst));
            now.store(end + 5, Ordering::SeqCst);
        }
        assert_eq!(lengths, [60, 120, 240, 480, 900, 900]);
        gate.observe::<()>(API, &Ok(()));
        gate.observe(API, &limited(None));
        assert_eq!(until(&gate), Some(now.load(Ordering::SeqCst) + 60));
    }

    #[test]
    fn an_unknown_block_long_after_the_last_starts_short_again() {
        let now = Arc::new(AtomicU64::new(1_000));
        let gate = gate_at(&now);
        gate.observe(API, &limited(None));
        now.store(1_065, Ordering::SeqCst);
        gate.observe(API, &limited(None));
        assert_eq!(until(&gate), Some(1_065 + 120));
        now.store(1_185 + EPISODE_GAP_SECS + 1, Ordering::SeqCst);
        gate.observe(API, &limited(None));
        assert_eq!(until(&gate), Some(1_185 + EPISODE_GAP_SECS + 1 + 60));
    }

    #[test]
    fn the_listener_hears_once_per_episode_whoever_starts_it() {
        let now = Arc::new(AtomicU64::new(1_000));
        let gate = gate_at(&now);
        let heard = hearing(&gate);
        gate.observe(API, &limited(Some(1_100)));
        gate.observe(API, &limited(Some(1_200)));
        gate.observe(API, &limited(None));
        for _ in 0..5 {
            now.store(until(&gate).unwrap_or_default() + 30, Ordering::SeqCst);
            gate.observe(API, &limited(None));
        }
        let first = lock(&heard).clone();
        assert_eq!(
            first,
            [RateBlock {
                until_epoch_secs: 1_100,
                reset_known: true,
                kind: RateKind::Exhausted,
            }]
        );

        let after = until(&gate).unwrap_or_default() + EPISODE_GAP_SECS + 1;
        now.store(after, Ordering::SeqCst);
        gate.observe(API, &limited(None));
        let second = lock(&heard).clone();
        assert_eq!(second.len(), 2, "{second:?}");
        assert_eq!(second[1].until_epoch_secs, after + UNKNOWN_RESET_SECS);
    }

    #[test]
    fn a_local_success_does_not_reset_the_growth() {
        let now = Arc::new(AtomicU64::new(1_000));
        let gate = gate_at(&now);
        gate.observe(API, &limited(None));
        now.store(1_065, Ordering::SeqCst);
        gate.observe::<()>(!API, &Ok(()));
        gate.observe(API, &limited(None));
        assert_eq!(until(&gate), Some(1_065 + 120));
    }

    #[test]
    fn a_slow_down_holds_for_its_retry_after_and_is_heard_apart() {
        let now = Arc::new(AtomicU64::new(1_000));
        let gate = gate_at(&now);
        let heard = hearing(&gate);
        gate.observe(API, &slowed(Some(1_030)));
        assert_eq!(
            gate.blocked(),
            Some(RateBlock {
                until_epoch_secs: 1_030,
                reset_known: true,
                kind: RateKind::SlowDown,
            })
        );
        gate.observe(API, &slowed(Some(1_020)));
        gate.observe(API, &limited(Some(4_000)));
        assert_eq!(until(&gate), Some(4_000));
        let told: Vec<RateKind> = lock(&heard).iter().map(|block| block.kind).collect();
        assert_eq!(told, [RateKind::SlowDown, RateKind::Exhausted]);
    }

    #[test]
    fn a_slow_down_with_no_retry_after_waits_a_minute_and_grows() {
        let now = Arc::new(AtomicU64::new(1_000));
        let gate = gate_at(&now);
        let mut lengths = Vec::new();
        for _ in 0..3 {
            gate.observe(API, &slowed(None));
            let end = until(&gate).unwrap_or_default();
            lengths.push(end - now.load(Ordering::SeqCst));
            now.store(end + 5, Ordering::SeqCst);
        }
        assert_eq!(lengths, [60, 120, 240]);
    }

    #[test]
    fn an_over_budget_answer_never_blocks() {
        let now = Arc::new(AtomicU64::new(1_000));
        let gate = gate_at(&now);
        gate.observe::<()>(
            API,
            &Err(GhError::RateLimited {
                reset_epoch_secs: Some(1_003),
                kind: RateKind::OverBudget,
                message: String::new(),
            }),
        );
        assert_eq!(gate.blocked(), None);
    }
}
