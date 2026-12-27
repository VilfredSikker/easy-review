use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

pub const DEBOUNCE: Duration = Duration::from_millis(40);

pub const PERIOD: Duration = Duration::from_millis(80);

pub fn follow(
    counter: &AtomicU64,
    stop: &AtomicBool,
    emit: &dyn Fn(u64, u64),
    after_emit: &dyn Fn(),
) {
    let mut last_emitted = u64::MAX;
    while !stop.load(Ordering::Relaxed) {
        if counter.load(Ordering::Relaxed) != last_emitted {
            std::thread::sleep(DEBOUNCE);
            let coalesced = counter.load(Ordering::Relaxed);
            let delta = coalesced.wrapping_sub(last_emitted);
            last_emitted = coalesced;
            emit(coalesced, delta);
            after_emit();
        }
        std::thread::sleep(PERIOD);
    }
}
