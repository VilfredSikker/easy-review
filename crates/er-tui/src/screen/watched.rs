//! The selected watched file's diff against its snapshot, and its text. The
//! reader thread reads both, and the draw only shows what landed (ADR 0073).

pub use er_service::front_end::watched::SnapshotDiff;

/// Past this size the view names the file large and shows no text, so the
/// reader does not read it.
pub const LARGE_FILE_BYTES: u64 = 10 * 1024 * 1024;

pub enum WatchedContent {
    Text(String),
    Binary,
    Unreadable(String),
}

#[derive(Default)]
pub struct FileRead {
    pub diff: Option<SnapshotDiff>,
    pub content: Option<WatchedContent>,
}

impl From<SnapshotDiff> for FileRead {
    fn from(diff: SnapshotDiff) -> Self {
        Self {
            diff: Some(diff),
            content: None,
        }
    }
}
