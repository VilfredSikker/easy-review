//! The watched files (P69.2). The list and the selected file's snapshot diff
//! and text are read on one worker thread through the service's watched-file
//! reads, so neither a key nor a frame waits on the disk. A snapshot save or a
//! delete is a service command; this module writes nothing.

use std::collections::HashMap;
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use er_service::front_end::config::WatchedConfig;
use er_service::front_end::watched::{content, scan, snapshot_diff, SnapshotDiff, WatchedFile};
use er_service::front_end::{Git, TabKey};

use crate::screen::watched::{FileRead, WatchedContent, LARGE_FILE_BYTES};

const RESCAN_INTERVAL: Duration = Duration::from_secs(5);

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
        snapshots: Option<String>,
    },
}

pub enum Landed {
    Stopped,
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

pub struct Reader {
    requests: Sender<Request>,
    landed: Receiver<Landed>,
    scanned: Option<(TabKey, u64, Instant)>,
    /// Raised when the tab or the settings revision moves, or the list is
    /// cleared, so a scan sent before lands as stale. The five-second rescan
    /// and the rescan after a write leave it: the worker answers in order,
    /// so a scan still in flight then is as current as the next one.
    generation: u64,
    scanning: Option<u64>,
    stopped: bool,
    pub rescan: bool,
}

impl Reader {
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
            scanning: None,
            stopped: false,
            rescan: false,
        }
    }

    /// The next landed read. A scan sent before a newer one was due is
    /// dropped: its patterns or its tab are no longer the ones shown, and
    /// applied after a clear it would put back a list the config emptied.
    pub fn try_landed(&mut self) -> Option<Landed> {
        loop {
            let landed = match self.landed.try_recv() {
                Ok(landed) => landed,
                Err(TryRecvError::Disconnected) if !self.stopped => {
                    self.stopped = true;
                    return Some(Landed::Stopped);
                }
                Err(_) => return None,
            };
            if let Landed::Scanned { generation, .. } = &landed {
                if self.scanning == Some(*generation) {
                    self.scanning = None;
                }
                if *generation != self.generation {
                    continue;
                }
            }
            return Some(landed);
        }
    }

    pub fn scan_due(&mut self, key: TabKey, settings_revision: u64, now: Instant) -> bool {
        let moved = self
            .scanned
            .is_none_or(|(tab, revision, _)| tab != key || revision != settings_revision);
        if moved {
            self.generation += 1;
        }
        if self.scanning == Some(self.generation) {
            return false;
        }
        let due = std::mem::take(&mut self.rescan)
            || moved
            || self
                .scanned
                .is_some_and(|(_, _, at)| now.saturating_duration_since(at) >= RESCAN_INTERVAL);
        if due {
            self.scanned = Some((key, settings_revision, now));
        }
        due
    }

    /// The list was cleared, so no scan in flight may fill it again.
    pub fn forget_scans(&mut self) {
        self.generation += 1;
    }

    pub fn scan(&mut self, key: TabKey, root: &str, config: &WatchedConfig) {
        self.scanning = Some(self.generation);
        let _ = self.requests.send(Request::Scan {
            key,
            generation: self.generation,
            root: root.to_string(),
            patterns: config.paths.clone(),
        });
    }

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

#[derive(Default)]
pub struct TabWatched {
    pub shown: Option<bool>,
    pub files: Vec<WatchedFile>,
    pub not_ignored: Vec<String>,
    pub selected: Option<usize>,
    pub deleting: Option<String>,
    last: Option<(String, FileRead)>,
    /// Paths whose delete was sent, with when, while a listing still shows
    /// the file as it was then. A read sent before the delete can land after
    /// it, and a first snapshot saved then would fail on the missing file.
    deleted: HashMap<String, SystemTime>,
    reading: bool,
    stale: bool,
}

impl TabWatched {
    pub fn is_shown(&self, config: &WatchedConfig) -> bool {
        self.shown.unwrap_or(!config.paths.is_empty())
    }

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

    fn selected_read(&self) -> Option<&FileRead> {
        let path = &self.selected_file()?.path;
        match &self.last {
            Some((read, last)) if read == path => Some(last),
            _ => None,
        }
    }

    pub fn snapshot(&self) -> Option<&SnapshotDiff> {
        self.selected_read()?.diff.as_ref()
    }

    pub fn content(&self) -> Option<&WatchedContent> {
        self.selected_read()?.content.as_ref()
    }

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

    pub fn clear(&mut self) {
        self.files.clear();
        self.selected = None;
    }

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

    pub fn read(&mut self, path: String, read: impl Into<FileRead>) -> Option<String> {
        let read = read.into();
        self.reading = false;
        let created = matches!(read.diff, Some(SnapshotDiff::Created));
        let created = (created && !self.deleted.contains_key(&path)).then(|| path.clone());
        self.last = Some((path, read));
        created
    }

    pub fn delete_sent(&mut self, path: String) {
        self.deleted.insert(path, SystemTime::now());
    }

    /// A delete was refused and may have left its file in place, so that
    /// file's first snapshot saves again. The refusal does not name its
    /// path, so every record goes.
    pub fn delete_refused(&mut self) {
        self.deleted.clear();
    }

    pub fn reread(&mut self) {
        self.stale = true;
    }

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

#[cfg(test)]
mod tests {
    use super::*;

    fn reader() -> (Reader, Receiver<Request>, Sender<Landed>) {
        let (requests, inbox) = mpsc::channel();
        let (outbox, landed) = mpsc::channel();
        let reader = Reader {
            requests,
            landed,
            scanned: None,
            generation: 0,
            scanning: None,
            stopped: false,
            rescan: false,
        };
        (reader, inbox, outbox)
    }

    #[test]
    fn a_scan_in_flight_is_not_sent_again() {
        let (mut reader, inbox, outbox) = reader();
        let config = WatchedConfig::default();
        let (key, now) = (TabKey::next(), Instant::now());
        assert!(reader.scan_due(key, 1, now));
        reader.scan(key, "/northwind/ledger", &config);
        let later = now + RESCAN_INTERVAL * 3;
        reader.rescan = true;
        assert!(!reader.scan_due(key, 1, later));
        assert!(inbox.try_recv().is_ok() && inbox.try_recv().is_err());
        let landed = Landed::Scanned {
            key,
            generation: reader.generation,
            files: Vec::new(),
            not_ignored: Vec::new(),
        };
        assert!(outbox.send(landed).is_ok());
        assert!(reader.try_landed().is_some());
        assert!(reader.scan_due(key, 1, later), "the rescan asked for waits");
    }

    #[test]
    fn a_dead_reader_is_said_once() {
        let (mut reader, _inbox, outbox) = reader();
        drop(outbox);
        assert!(matches!(reader.try_landed(), Some(Landed::Stopped)));
        assert!(reader.try_landed().is_none());
    }
}
