//! The selected watched file's diff against its snapshot, and its text. The
//! reader thread reads both, and the draw only shows what landed (ADR 0073).

pub use er_service::front_end::watched::SnapshotDiff;

/// Past this size the view names the file large and shows no text, so the
/// reader does not read it.
pub const LARGE_FILE_BYTES: u64 = 10 * 1024 * 1024;

/// A watched file's text as the reader found it.
pub enum WatchedContent {
    Text(String),
    Binary,
    /// The read failed; the view shows the error.
    Unreadable(String),
}

/// One read of the selected watched file: the snapshot diff in snapshot mode,
/// and the text whenever the view shows it.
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
