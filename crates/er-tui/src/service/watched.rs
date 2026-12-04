//! The watched files (P69.2). The list and the selected file's snapshot diff
//! and text are read on one worker thread through the service's watched-file
//! reads, so neither a key nor a frame waits on the disk. A snapshot save or a
//! delete is a service command; this module writes nothing.

use std::collections::HashMap;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use er_service::front_end::config::WatchedConfig;
use er_service::front_end::watched::{content, scan, snapshot_diff, SnapshotDiff, WatchedFile};
use er_service::front_end::{Git, TabKey};

use crate::screen::watched::{FileRead, WatchedContent, LARGE_FILE_BYTES};

/// How often the active tab's watched files are listed again.
const RESCAN_INTERVAL: Duration = Duration::from_secs(5);

/// A read the worker runs.
enum Request {
    Scan {
        key: TabKey,
        generation: u64,
        root: String,
        patterns: Vec<String>,
    },
    File {
        key: TabKey,
        root: String,
        path: String,
        size: u64,
        /// The snapshots directory in snapshot mode; `None` in content mode.
        snapshots: Option<String>,
    },
}

/// A read that landed.
pub enum Landed {
    Scanned {
        key: TabKey,
        generation: u64,
        files: Vec<WatchedFile>,
        not_ignored: Vec<String>,
    },
    File {
        key: TabKey,
        path: String,
        read: FileRead,
    },
}

/// The worker, and when the active tab's list was last asked for.
pub struct Reader {
    requests: Sender<Request>,
    landed: Receiver<Landed>,
    /// The tab, settings revision and time of the last scan.
    scanned: Option<(TabKey, u64, Instant)>,
    /// Raised when the tab or the settings revision moves, or the list is
    /// cleared, so a scan sent before lands as stale. The five-second rescan
    /// and the rescan after a write leave it: the worker answers in order,
    /// so a scan still in flight then is as current as the next one.
    generation: u64,
    /// A write landed, so the list is read again on the next tick.
    pub rescan: bool,
}

impl Reader {
    /// Starts the worker. It ends when the reader drops.
    pub fn spawn(git: Arc<dyn Git>) -> Self {
        let (requests, inbox) = mpsc::channel::<Request>();
        let (outbox, landed) = mpsc::channel();
        std::thread::spawn(move || {
            for request in inbox {
                if outbox.send(read(&*git, request)).is_err() {
                    return;
                }
            }
        });
        Self {
            requests,
            landed,
            scanned: None,
            generation: 0,
            rescan: false,
        }
    }

    /// The next landed read. A scan sent before a newer one was due is
    /// dropped: its patterns or its tab are no longer the ones shown, and
    /// applied after a clear it would put back a list the config emptied.
    pub fn try_landed(&self) -> Option<Landed> {
        loop {
            match self.landed.try_recv().ok()? {
                Landed::Scanned { generation, .. } if generation != self.generation => {}
                landed => return Some(landed),
            }
        }
    }

    /// Whether `key`'s list is due: on its first frame, after a write, every
    /// five seconds, and when the settings revision moves, so a hub edit to
    /// the watched paths shows.
    pub fn scan_due(&mut self, key: TabKey, settings_revision: u64, now: Instant) -> bool {
        let moved = self
            .scanned
            .is_none_or(|(tab, revision, _)| tab != key || revision != settings_revision);
        let due = std::mem::take(&mut self.rescan)
            || moved
            || self
                .scanned
                .is_some_and(|(_, _, at)| now.saturating_duration_since(at) >= RESCAN_INTERVAL);
        if moved {
            self.generation += 1;
        }
        if due {
            self.scanned = Some((key, settings_revision, now));
        }
        due
    }

    /// The list was cleared, so no scan in flight may fill it again.
    pub fn forget_scans(&mut self) {
        self.generation += 1;
    }

    pub fn scan(&self, key: TabKey, root: &str, config: &WatchedConfig) {
        let _ = self.requests.send(Request::Scan {
            key,
            generation: self.generation,
            root: root.to_string(),
            patterns: config.paths.clone(),
        });
    }

    /// Reads `file`: its diff against the snapshots under `er_dir` when one is
    /// given, and its text when the view shows it.
    pub fn read(&self, key: TabKey, root: &str, file: &WatchedFile, er_dir: Option<&str>) {
        let _ = self.requests.send(Request::File {
            key,
            root: root.to_string(),
            path: file.path.clone(),
            size: file.size,
            snapshots: er_dir.map(|er_dir| format!("{er_dir}/snapshots")),
        });
    }
}

fn read(git: &dyn Git, request: Request) -> Landed {
    match request {
        Request::Scan {
            key,
            generation,
            root,
            patterns,
        } => {
            let (files, not_ignored) = scan(git, &root, &patterns);
            Landed::Scanned {
                key,
                generation,
                files,
                not_ignored,
            }
        }
        Request::File {
            key,
            root,
            path,
            size,
            snapshots,
        } => {
            let diff = snapshots.map(|snapshots| snapshot_diff(&root, &path, &snapshots));
            // A diff that read draws alone; the view shows the text otherwise.
            let shows_text = !matches!(
                diff,
                Some(SnapshotDiff::Unchanged | SnapshotDiff::Changed(_))
            );
            let content = (shows_text && size <= LARGE_FILE_BYTES).then(|| text(&root, &path));
            let read = FileRead { diff, content };
            Landed::File { key, path, read }
        }
    }
}

fn text(root: &str, path: &str) -> WatchedContent {
    match content(root, path) {
        Ok(Some(text)) => WatchedContent::Text(text),
        Ok(None) => WatchedContent::Binary,
        Err(error) => WatchedContent::Unreadable(error.to_string()),
    }
}

/// One tab's watched files.
#[derive(Default)]
pub struct TabWatched {
    /// Whether the section shows; until `W`, it shows when the config lists
    /// watched paths.
    pub shown: Option<bool>,
    pub files: Vec<WatchedFile>,
    pub not_ignored: Vec<String>,
    pub selected: Option<usize>,
    /// The path a delete prompt asks about.
    pub deleting: Option<String>,
    /// The last read of a file, and its path.
    last: Option<(String, FileRead)>,
    /// Paths whose delete was sent, with when, while a listing still shows
    /// the file as it was then. A read sent before the delete can land after
    /// it, and a first snapshot saved then would fail on the missing file.
    deleted: HashMap<String, SystemTime>,
    reading: bool,
    stale: bool,
}

impl TabWatched {
    /// Whether the section shows: `W` sets it, as does a switch to Hidden,
    /// and until then it follows the config.
    pub fn is_shown(&self, config: &WatchedConfig) -> bool {
        self.shown.unwrap_or(!config.paths.is_empty())
    }

    /// The listed files, filtered by the search, with their index.
    pub fn visible(&self, shown: bool, search: &str) -> Vec<(usize, &WatchedFile)> {
        if !shown {
            return Vec::new();
        }
        let search = search.to_lowercase();
        self.files
            .iter()
            .enumerate()
            .filter(|(_, file)| search.is_empty() || file.path.to_lowercase().contains(&search))
            .collect()
    }

    pub fn selected_file(&self) -> Option<&WatchedFile> {
        self.selected.and_then(|idx| self.files.get(idx))
    }

    /// The last read of the selected file.
    fn selected_read(&self) -> Option<&FileRead> {
        let path = &self.selected_file()?.path;
        match &self.last {
            Some((read, last)) if read == path => Some(last),
            _ => None,
        }
    }

    /// The snapshot diff read for the selected file.
    pub fn snapshot(&self) -> Option<&SnapshotDiff> {
        self.selected_read()?.diff.as_ref()
    }

    /// The text read for the selected file.
    pub fn content(&self) -> Option<&WatchedContent> {
        self.selected_read()?.content.as_ref()
    }

    /// `W`: shows or hides the section. Answers the status line's message,
    /// and whether the list must be read.
    pub fn toggle(&mut self, config: &WatchedConfig) -> (&'static str, bool) {
        if config.paths.is_empty() {
            return (
                "No watched paths configured — add them in the config hub (,)",
                false,
            );
        }
        let shown = !self.is_shown(config);
        self.shown = Some(shown);
        if shown {
            return ("Watched files shown", true);
        }
        self.clear();
        ("Watched files hidden", false)
    }

    /// The list is gone: the section is hidden or the config lists no
    /// paths.
    pub fn clear(&mut self) {
        self.files.clear();
        self.selected = None;
    }

    /// A listing landed. The selection is clamped, and the selected file's
    /// diff is read again. A listing that lands
    /// after `W` hid the section is dropped.
    pub fn scanned(&mut self, files: Vec<WatchedFile>, not_ignored: Vec<String>) {
        if self.shown == Some(false) {
            return;
        }
        // A file listed as modified since its delete was sent is a new one.
        self.deleted.retain(|path, sent| {
            (files.iter()).any(|file| file.path == *path && file.modified <= *sent)
        });
        self.files = files;
        self.not_ignored = not_ignored;
        if let Some(idx) = self.selected {
            self.selected = self.files.len().checked_sub(1).map(|last| idx.min(last));
        }
        self.stale = true;
    }

    /// A file read landed. Answers the path to save a snapshot of when
    /// the file had none, which the frame shows as created until the save
    /// lands and the diff is read again.
    pub fn read(&mut self, path: String, read: impl Into<FileRead>) -> Option<String> {
        let read = read.into();
        self.reading = false;
        let created = matches!(read.diff, Some(SnapshotDiff::Created));
        let created = (created && !self.deleted.contains_key(&path)).then(|| path.clone());
        self.last = Some((path, read));
        created
    }

    /// A delete of `path` was sent: no first snapshot is saved for it.
    pub fn delete_sent(&mut self, path: String) {
        self.deleted.insert(path, SystemTime::now());
    }

    /// A delete was refused and may have left its file in place, so that
    /// file's first snapshot saves again. The refusal does not name its
    /// path, so every record goes.
    pub fn delete_refused(&mut self) {
        self.deleted.clear();
    }

    /// The selected file's diff is read again on the next tick.
    pub fn reread(&mut self) {
        self.stale = true;
    }

    /// The file to read now: the selection reached a file this has not read
    /// in the current mode, or something asked for it again. A rescan asks,
    /// so a file edited on disk draws its new text.
    pub fn wants_read(&mut self, snapshot_mode: bool) -> Option<WatchedFile> {
        if self.reading {
            return None;
        }
        let file = self.selected_file()?.clone();
        let read = self
            .selected_read()
            .is_some_and(|read| read.diff.is_some() == snapshot_mode);
        if read && !self.stale {
            return None;
        }
        self.reading = true;
        self.stale = false;
        Some(file)
    }
}
