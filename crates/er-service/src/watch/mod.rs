use anyhow::Result;
use notify::{RecommendedWatcher, RecursiveMode};
use notify_debouncer_mini::{new_debouncer, DebouncedEventKind};
use std::path::Path;
use std::sync::mpsc;
use std::time::Duration;

#[derive(Debug, Clone)]
pub enum WatchEvent {
    FilesChanged(Vec<String>),
}

pub struct FileWatcher {
    _watcher: notify_debouncer_mini::Debouncer<RecommendedWatcher>,
}

impl FileWatcher {
    pub fn new(root: &Path, debounce_ms: u64, tx: mpsc::Sender<WatchEvent>) -> Result<Self> {
        let mut debouncer = new_debouncer(
            Duration::from_millis(debounce_ms),
            move |result: std::result::Result<
                Vec<notify_debouncer_mini::DebouncedEvent>,
                notify::Error,
            >| {
                if let Ok(events) = result {
                    let paths: Vec<String> = events
                        .iter()
                        .filter(|e| e.kind == DebouncedEventKind::Any)
                        .map(|e| e.path.to_string_lossy().to_string())
                        .filter(|p| is_reported(p))
                        .collect();

                    if !paths.is_empty() {
                        let _ = tx.send(WatchEvent::FilesChanged(paths));
                    }
                }
            },
        )?;

        debouncer.watcher().watch(root, RecursiveMode::Recursive)?;

        Ok(Self {
            _watcher: debouncer,
        })
    }
}

fn is_reported(p: &str) -> bool {
    if p.contains("/.er/") {
        return false;
    }
    let git_noise =
        p.contains("/.git/") && !(p.ends_with("/.git/index") || p.contains("/.git/refs/"));
    !git_noise
}

pub struct StoreWatcher {
    _watcher: notify_debouncer_mini::Debouncer<RecommendedWatcher>,
}

impl StoreWatcher {
    pub fn new(
        root: &Path,
        registry: er_store::Registry,
        ignore: Vec<er_store::Pattern>,
        debounce_ms: u64,
        tx: mpsc::Sender<er_store::StoreEvent>,
    ) -> Result<Self> {
        std::fs::create_dir_all(root)?;
        let root = std::fs::canonicalize(root)?;
        let watched_root = root.clone();
        let mut debouncer = new_debouncer(
            Duration::from_millis(debounce_ms),
            move |result: std::result::Result<
                Vec<notify_debouncer_mini::DebouncedEvent>,
                notify::Error,
            >| {
                let Ok(events) = result else { return };
                let mut found = Vec::new();
                for event in events
                    .iter()
                    .filter(|event| event.kind == DebouncedEventKind::Any)
                {
                    collect_store_events(
                        &watched_root,
                        &event.path,
                        &registry,
                        &ignore,
                        &mut found,
                    );
                }
                for store_event in found {
                    let _ = tx.send(store_event);
                }
            },
        )?;
        debouncer.watcher().watch(&root, RecursiveMode::Recursive)?;
        Ok(Self {
            _watcher: debouncer,
        })
    }
}

fn collect_store_events(
    root: &Path,
    path: &Path,
    registry: &er_store::Registry,
    ignore: &[er_store::Pattern],
    out: &mut Vec<er_store::StoreEvent>,
) {
    if path.is_dir() {
        let Ok(entries) = std::fs::read_dir(path) else {
            return;
        };
        for entry in entries.flatten() {
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            if file_type.is_dir() {
                collect_store_events(root, &entry.path(), registry, ignore, out);
            } else if file_type.is_file() {
                push_event(root, &entry.path(), registry, ignore, out);
            }
        }
    } else {
        push_event(root, path, registry, ignore, out);
    }
}

fn push_event(
    root: &Path,
    path: &Path,
    registry: &er_store::Registry,
    ignore: &[er_store::Pattern],
    out: &mut Vec<er_store::StoreEvent>,
) {
    if let Some(event) = er_store::event_for_path(root, path, registry, ignore) {
        if !out.contains(&event) {
            out.push(event);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;
    use std::time::Duration;

    use er_store::{ArtifactStore, BranchView, Pattern, Registry, RelPath, Scope, Slug};

    use super::{collect_store_events, is_reported, StoreWatcher};

    #[test]
    fn store_watcher_reports_a_bucket_write() {
        let root = tempfile::TempDir::new().unwrap();
        let store = ArtifactStore::new(root.path());
        let scope = Scope::Branch {
            repo: Slug::new("my-repo").unwrap(),
            branch: Slug::new("feature-x").unwrap(),
            view: BranchView::Branch,
        };

        let mut registry = Registry::new();
        registry.register_text("test", "notes.txt").unwrap();
        let ignore = vec![Pattern::new(".lock"), Pattern::new(".lease")];
        let (tx, rx) = mpsc::channel();
        let _watcher = StoreWatcher::new(root.path(), registry, ignore, 100, tx).unwrap();

        store
            .write_text(&scope, &RelPath::new("notes.txt").unwrap(), "hi")
            .unwrap();

        let event = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(event.scope, scope);
        assert_eq!(event.kind, "test");
    }

    #[test]
    fn a_write_under_an_er_dir_is_not_reported() {
        assert!(!is_reported("/repo/.er/session.json"));
        assert!(is_reported("/repo/src/main.rs"));
    }

    #[test]
    fn the_git_index_and_refs_are_reported_and_other_git_paths_are_not() {
        assert!(is_reported("/repo/.git/index"));
        assert!(is_reported("/repo/.git/refs/heads/main"));
        assert!(!is_reported("/repo/.git/objects/ab/cdef"));
        assert!(!is_reported("/repo/.git/logs/HEAD"));
    }

    #[test]
    fn a_directory_event_reports_the_files_already_inside_it() {
        let root = tempfile::TempDir::new().unwrap();
        let store = ArtifactStore::new(root.path());
        let scope = Scope::Branch {
            repo: Slug::new("my-repo").unwrap(),
            branch: Slug::new("feature-x").unwrap(),
            view: BranchView::Branch,
        };
        store
            .write_text(&scope, &RelPath::new("notes.txt").unwrap(), "hi")
            .unwrap();
        let mut registry = Registry::new();
        registry.register_text("test", "notes.txt").unwrap();
        let root_path = std::fs::canonicalize(root.path()).unwrap();
        let mut found = Vec::new();
        collect_store_events(&root_path, &root_path, &registry, &[], &mut found);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].scope, scope);
        assert_eq!(found[0].kind, "test");
    }
}
