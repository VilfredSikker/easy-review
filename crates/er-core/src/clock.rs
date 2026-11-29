//! The wall clock as epoch numbers.
//!
//! The one place a crate reads `SystemTime::now()` for a stored or compared
//! timestamp. A clock set before 1970 reads as 0, so a caller never sees an
//! error for a fault it cannot act on.

use std::time::{SystemTime, UNIX_EPOCH};

/// Milliseconds since the Unix epoch, 0 on a clock set before it.
pub fn now_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
        .unwrap_or(0)
}

/// Seconds since the Unix epoch, 0 on a clock set before it.
pub fn now_epoch_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_two_clocks_agree_on_the_same_instant() {
        let before = now_epoch_secs();
        let ms = now_epoch_ms();
        let after = now_epoch_secs();
        assert!(ms / 1000 >= before && ms / 1000 <= after);
    }
}
