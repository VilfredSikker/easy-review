use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crate::error::GhError;

pub type Clock = dyn Fn() -> u64 + Send + Sync;

type Listener = dyn Fn(RateBlock) + Send + Sync;

pub const UNKNOWN_RESET_SECS: u64 = 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RateBlock {
    pub until_epoch_secs: u64,
    pub reset_known: bool,
}

impl RateBlock {
    pub fn error(&self) -> GhError {
        GhError::RateLimited {
            reset_epoch_secs: self.reset_known.then_some(self.until_epoch_secs),
            message: String::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Caller {
    User,
    Background,
}

pub(crate) struct RateGate {
    clock: Arc<Clock>,
    block: Mutex<Option<RateBlock>>,
    listener: Mutex<Option<Arc<Listener>>>,
}

impl RateGate {
    pub(crate) fn new(clock: Arc<Clock>) -> Self {
        Self {
            clock,
            block: Mutex::new(None),
            listener: Mutex::new(None),
        }
    }

    pub(crate) fn blocked(&self) -> Option<RateBlock> {
        let now = (self.clock)();
        (*lock(&self.block)).filter(|block| block.until_epoch_secs > now)
    }

    pub(crate) fn admit(&self, caller: Caller) -> Result<(), GhError> {
        match (caller, self.blocked()) {
            (Caller::Background, Some(block)) => Err(block.error()),
            _ => Ok(()),
        }
    }

    pub(crate) fn observe<T>(&self, result: &Result<T, GhError>) {
        let Err(GhError::RateLimited {
            reset_epoch_secs, ..
        }) = result
        else {
            return;
        };
        let now = (self.clock)();
        let seen = match reset_epoch_secs {
            Some(reset) if *reset > now => RateBlock {
                until_epoch_secs: *reset,
                reset_known: true,
            },
            _ => RateBlock {
                until_epoch_secs: now.saturating_add(UNKNOWN_RESET_SECS),
                reset_known: false,
            },
        };
        let began = {
            let mut block = lock(&self.block);
            let current = (*block).filter(|held| held.until_epoch_secs > now);
            let next = match current {
                Some(held) if held.until_epoch_secs >= seen.until_epoch_secs => held,
                _ => seen,
            };
            *block = Some(next);
            current.is_none().then_some(next)
        };
        let listener = lock(&self.listener).clone();
        if let (Some(block), Some(listener)) = (began, listener) {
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
            message: "API rate limit exceeded".into(),
        })
    }

    #[test]
    fn a_known_reset_blocks_background_calls_until_it_passes() {
        let now = Arc::new(AtomicU64::new(1_000));
        let gate = gate_at(&now);
        gate.observe(&limited(Some(1_300)));
        assert_eq!(
            gate.admit(Caller::Background),
            Err(GhError::RateLimited {
                reset_epoch_secs: Some(1_300),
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
        gate.observe(&limited(Some(900)));
        assert_eq!(
            gate.blocked(),
            Some(RateBlock {
                until_epoch_secs: 1_000 + UNKNOWN_RESET_SECS,
                reset_known: false,
            })
        );
        assert_eq!(
            gate.admit(Caller::Background),
            Err(GhError::RateLimited {
                reset_epoch_secs: None,
                message: String::new(),
            })
        );
        now.store(1_000 + UNKNOWN_RESET_SECS, Ordering::SeqCst);
        assert_eq!(gate.blocked(), None);
    }

    #[test]
    fn other_errors_and_successes_leave_the_gate_open() {
        let now = Arc::new(AtomicU64::new(1_000));
        let gate = gate_at(&now);
        gate.observe::<()>(&Ok(()));
        gate.observe::<()>(&Err(GhError::Forbidden {
            message: "no".into(),
        }));
        assert_eq!(gate.blocked(), None);
    }

    #[test]
    fn a_later_reset_extends_the_block_and_an_earlier_one_does_not_shorten_it() {
        let now = Arc::new(AtomicU64::new(1_000));
        let gate = gate_at(&now);
        gate.observe(&limited(Some(1_500)));
        gate.observe(&limited(None));
        assert_eq!(gate.blocked().map(|b| b.until_epoch_secs), Some(1_500));
        gate.observe(&limited(Some(2_000)));
        assert_eq!(gate.blocked().map(|b| b.until_epoch_secs), Some(2_000));
    }

    #[test]
    fn the_listener_hears_each_block_once() {
        let now = Arc::new(AtomicU64::new(1_000));
        let gate = gate_at(&now);
        let heard = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&heard);
        gate.listen(Arc::new(move |block| lock(&sink).push(block)));
        gate.observe(&limited(Some(1_100)));
        gate.observe(&limited(Some(1_200)));
        gate.observe(&limited(None));
        now.store(1_200, Ordering::SeqCst);
        gate.observe(&limited(None));
        let heard = lock(&heard).clone();
        assert_eq!(
            heard,
            vec![
                RateBlock {
                    until_epoch_secs: 1_100,
                    reset_known: true,
                },
                RateBlock {
                    until_epoch_secs: 1_200 + UNKNOWN_RESET_SECS,
                    reset_known: false,
                },
            ]
        );
    }
}
