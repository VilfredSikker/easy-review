use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

pub use er_store::kinds::annotation_store::*;

static ANNOTATION_SEQ: AtomicU64 = AtomicU64::new(0);

/// A new question or note id. The prefix includes the dash (`"q-"` or `"n-"`).
///
/// The sequence suffix keeps two ids created in the same millisecond apart; the
/// wire format stays `q-<millis>-<seq>` / `n-<millis>-<seq>`.
pub fn new_annotation_id(prefix: &str) -> String {
    let seq = ANNOTATION_SEQ.fetch_add(1, Ordering::Relaxed);
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis())
        .unwrap_or(0);
    format!("{prefix}{millis}-{seq}")
}
