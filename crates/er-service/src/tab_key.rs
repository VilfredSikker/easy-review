use std::sync::atomic::{AtomicU64, Ordering};

// ADR 0068
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TabKey(pub(crate) u64);

impl TabKey {
    pub fn next() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Self(NEXT.fetch_add(1, Ordering::Relaxed))
    }

    pub fn get(self) -> u64 {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_key_is_new() {
        let a = TabKey::next();
        let b = TabKey::next();
        assert_ne!(a, b);
    }
}
