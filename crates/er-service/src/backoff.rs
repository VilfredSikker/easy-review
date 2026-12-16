use std::hash::BuildHasher;
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Backoff {
    base: Duration,
    cap: Duration,
    failures: u32,
}

impl Backoff {
    pub const fn new(base: Duration, cap: Duration) -> Self {
        Self {
            base,
            cap,
            failures: 0,
        }
    }

    pub fn succeeded(&mut self) {
        self.failures = 0;
    }

    pub fn failed(&mut self) {
        self.failures = self.failures.saturating_add(1);
    }

    pub fn failures(&self) -> u32 {
        self.failures
    }

    pub fn wait(&self) -> Duration {
        self.wait_with(random())
    }

    pub fn wait_with(&self, jitter: u64) -> Duration {
        if self.failures == 0 {
            return self.base;
        }
        let grown = self
            .base
            .saturating_mul(1 << self.failures.min(16))
            .min(self.cap);
        let millis = u64::try_from(grown.as_millis()).unwrap_or(u64::MAX);
        let spread = jitter % (millis / 2 + 1);
        Duration::from_millis(millis / 4 * 3 + spread).clamp(self.base, self.cap)
    }
}

fn random() -> u64 {
    std::collections::hash_map::RandomState::new().hash_one(std::time::Instant::now())
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: Duration = Duration::from_secs(30);
    const CAP: Duration = Duration::from_mins(5);

    #[test]
    fn no_failure_waits_the_base_interval() {
        let backoff = Backoff::new(BASE, CAP);
        assert_eq!(backoff.wait_with(u64::MAX), BASE);
    }

    #[test]
    fn each_failure_grows_the_wait_within_its_jitter_band_up_to_the_cap() {
        let mut backoff = Backoff::new(BASE, CAP);
        let mut floors = Vec::new();
        for _ in 0..8 {
            backoff.failed();
            let low = backoff.wait_with(0);
            let high = backoff.wait_with(u64::MAX - 1);
            assert!(low <= high, "{low:?} > {high:?}");
            assert!(high <= CAP, "{high:?} past the cap");
            floors.push(low);
        }
        assert_eq!(floors[0], Duration::from_secs(45));
        assert!(
            floors.windows(2).all(|pair| pair[0] <= pair[1]),
            "{floors:?}"
        );
        assert_eq!(floors[7], Duration::from_secs(225));
        assert_eq!(backoff.wait_with(150_000), CAP);
    }

    #[test]
    fn a_success_resets_the_wait() {
        let mut backoff = Backoff::new(BASE, CAP);
        backoff.failed();
        backoff.failed();
        backoff.succeeded();
        assert_eq!(backoff.failures(), 0);
        assert_eq!(backoff.wait(), BASE);
    }
}
