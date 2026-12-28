pub use er_service::front_end::watched::SnapshotDiff;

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
