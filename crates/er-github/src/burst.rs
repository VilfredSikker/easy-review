use std::sync::{Mutex, PoisonError};

use crate::error::{GhError, RateKind};

pub const BURST_CALLS: u64 = 60;
pub const BURST_REFILL_SECS: u64 = 3;

#[derive(Default)]
struct Spent {
    full_at: u64,
    refusing: bool,
}

#[derive(Default)]
pub(crate) struct BurstGuard {
    spent: Mutex<Spent>,
}

pub(crate) enum Refusal {
    First(GhError),
    Again(GhError),
}

impl BurstGuard {
    pub(crate) fn take(&self, now: u64) -> Result<(), Refusal> {
        let mut spent = self.spent.lock().unwrap_or_else(PoisonError::into_inner);
        let tolerance = (BURST_CALLS - 1) * BURST_REFILL_SECS;
        let full_at = spent.full_at.max(now);
        if full_at <= now + tolerance {
            if full_at <= now {
                spent.refusing = false;
            }
            spent.full_at = full_at + BURST_REFILL_SECS;
            return Ok(());
        }
        let error = GhError::RateLimited {
            reset_epoch_secs: Some(full_at - tolerance),
            kind: RateKind::OverBudget,
            message: String::new(),
        };
        let first = !std::mem::replace(&mut spent.refusing, true);
        Err(if first {
            Refusal::First(error)
        } else {
            Refusal::Again(error)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn taken(guard: &BurstGuard, now: u64, tries: u64) -> u64 {
        let mut passed = 0;
        for _ in 0..tries {
            if guard.take(now).is_ok() {
                passed += 1;
            }
        }
        passed
    }

    #[test]
    fn a_full_bucket_lets_a_burst_through_and_then_one_call_per_refill() {
        let guard = BurstGuard::default();
        assert_eq!(taken(&guard, 1_000, 100), BURST_CALLS);
        assert_eq!(taken(&guard, 1_001, 10), 0);
        assert_eq!(taken(&guard, 1_000 + BURST_REFILL_SECS, 10), 1);
    }

    #[test]
    fn a_refusal_names_when_the_next_call_may_run() {
        let guard = BurstGuard::default();
        taken(&guard, 1_000, BURST_CALLS);
        let Err(Refusal::First(GhError::RateLimited {
            reset_epoch_secs, ..
        })) = guard.take(1_000)
        else {
            panic!("the bucket did not refuse");
        };
        assert_eq!(reset_epoch_secs, Some(1_000 + BURST_REFILL_SECS));
        assert!(matches!(guard.take(1_000), Err(Refusal::Again(_))));
    }

    #[test]
    fn an_idle_bucket_fills_up_again() {
        let guard = BurstGuard::default();
        taken(&guard, 1_000, BURST_CALLS);
        let later = 1_000 + BURST_CALLS * BURST_REFILL_SECS;
        assert_eq!(taken(&guard, later, 100), BURST_CALLS);
    }

    #[test]
    fn a_loop_that_stays_over_the_cap_is_told_once_until_the_bucket_refills() {
        let guard = BurstGuard::default();
        let mut firsts = 0;
        for second in 0..600 {
            for _ in 0..10 {
                if matches!(guard.take(1_000 + second), Err(Refusal::First(_))) {
                    firsts += 1;
                }
            }
        }
        assert_eq!(firsts, 1);
        let refilled = 1_000 + 600 + BURST_CALLS * BURST_REFILL_SECS;
        assert!(guard.take(refilled).is_ok());
        assert_eq!(taken(&guard, refilled, BURST_CALLS - 1), BURST_CALLS - 1);
        assert!(matches!(guard.take(refilled), Err(Refusal::First(_))));
    }
}
