use anyhow::Result;
use notify::{RecommendedWatcher, RecursiveMode};
use notify_debouncer_mini::{new_debouncer, DebouncedEventKind};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;

#[derive(Debug, Clone)]
pub enum WatchEvent {
    FilesChanged(Vec<String>),
}

pub struct FileWatcher {
    _plan: Arc<Mutex<WatchPlan>>,
}

impl FileWatcher {
    pub fn new(root: &Path, debounce_ms: u64, tx: mpsc::Sender<WatchEvent>) -> Result<Self> {
        let repo = WatchedRepo::new(root);
        let plan = Arc::new(Mutex::new(WatchPlan {
            debouncer: None,
            root: root.to_path_buf(),
            trees: HashSet::new(),
        }));
        let followed = Arc::downgrade(&plan);
        let mut debouncer = new_debouncer(
            Duration::from_millis(debounce_ms),
            move |result: std::result::Result<
                Vec<notify_debouncer_mini::DebouncedEvent>,
                notify::Error,
            >| {
                if let Ok(events) = result {
                    let changed: Vec<String> = events
                        .iter()
                        .filter(|e| e.kind == DebouncedEventKind::Any)
                        .map(|e| e.path.to_string_lossy().to_string())
                        .collect();
                    let touched = repo.touched_top_level(&changed);
                    if let Some(plan) = followed.upgrade() {
                        if let Ok(mut plan) = plan.lock() {
                            plan.follow(&er_git::CliGit, &touched);
                        }
                    }
                    let paths: Vec<String> =
                        changed.into_iter().filter(|p| is_reported(p)).collect();
                    let paths = repo.without_gitignored(&er_git::CliGit, paths);

                    if !paths.is_empty() {
                        let _ = tx.send(WatchEvent::FilesChanged(paths));
                    }
                }
            },
        )?;

        debouncer
            .watcher()
            .watch(root, RecursiveMode::NonRecursive)?;
        let git_dir = root.join(".git");
        if git_dir.is_dir() {
            debouncer
                .watcher()
                .watch(&git_dir, RecursiveMode::NonRecursive)?;
            let refs = git_dir.join("refs");
            if refs.is_dir() {
                debouncer.watcher().watch(&refs, RecursiveMode::Recursive)?;
            }
        }
        {
            let mut plan = plan
                .lock()
                .map_err(|_| anyhow::anyhow!("File watcher plan is poisoned"))?;
            plan.debouncer = Some(debouncer);
            plan.replan(&er_git::CliGit, &[])?;
        }

        Ok(Self { _plan: plan })
    }

    #[cfg(test)]
    fn trees(&self) -> Vec<PathBuf> {
        let mut trees: Vec<PathBuf> = self._plan.lock().unwrap().trees.iter().cloned().collect();
        trees.sort();
        trees
    }
}

// ADR 0217
struct WatchPlan {
    debouncer: Option<notify_debouncer_mini::Debouncer<RecommendedWatcher>>,
    root: PathBuf,
    trees: HashSet<PathBuf>,
}

impl WatchPlan {
    fn follow(&mut self, git: &dyn er_git::Git, touched: &[String]) {
        let replans = touched.iter().any(|name| {
            name == ".gitignore"
                || self.root.join(name).is_dir()
                || self.trees.contains(&self.root.join(name))
        });
        if replans {
            let _ = self.replan(git, touched);
        }
    }

    fn replan(&mut self, git: &dyn er_git::Git, touched: &[String]) -> Result<()> {
        let wanted = planned_trees(git, &self.root);
        let Some(debouncer) = self.debouncer.as_mut() else {
            return Ok(());
        };
        let watcher = debouncer.watcher();
        for gone in self.trees.difference(&wanted) {
            let _ = watcher.unwatch(gone);
        }
        let mut trees = HashSet::new();
        for dir in wanted {
            let rewatch = touched.iter().any(|name| self.root.join(name) == dir);
            if self.trees.contains(&dir) && !rewatch {
                trees.insert(dir);
                continue;
            }
            match watcher.watch(&dir, RecursiveMode::Recursive) {
                Ok(()) => {
                    trees.insert(dir);
                }
                Err(error) if vanished(&error) => {}
                Err(error) => {
                    self.trees = trees;
                    return Err(error.into());
                }
            }
        }
        self.trees = trees;
        Ok(())
    }
}

fn vanished(error: &notify::Error) -> bool {
    match &error.kind {
        notify::ErrorKind::PathNotFound => true,
        notify::ErrorKind::Io(io) => io.kind() == std::io::ErrorKind::NotFound,
        _ => false,
    }
}

fn planned_trees(git: &dyn er_git::Git, root: &Path) -> HashSet<PathBuf> {
    let Ok(entries) = std::fs::read_dir(root) else {
        return HashSet::new();
    };
    let names: Vec<String> = entries
        .flatten()
        .filter(|entry| entry.path().is_dir())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name != ".git")
        .collect();
    let ignored = git.gitignored_paths(&root.to_string_lossy(), &names);
    names
        .into_iter()
        .filter(|name| !ignored.contains(name))
        .map(|name| root.join(name))
        .collect()
}

struct WatchedRepo {
    root: String,
    prefixes: Vec<PathBuf>,
}

impl WatchedRepo {
    fn new(root: &Path) -> Self {
        let mut prefixes = vec![root.to_path_buf()];
        prefixes.extend(std::fs::canonicalize(root).ok().filter(|real| real != root));
        Self {
            root: root.to_string_lossy().into_owned(),
            prefixes,
        }
    }

    fn relative(&self, path: &str) -> Option<String> {
        if path.contains("/.git/") {
            return None;
        }
        let path = Path::new(path);
        self.prefixes
            .iter()
            .find_map(|prefix| path.strip_prefix(prefix).ok())
            .filter(|rel| !rel.as_os_str().is_empty())
            .map(|rel| rel.to_string_lossy().into_owned())
    }

    fn touched_top_level(&self, paths: &[String]) -> Vec<String> {
        let mut names: Vec<String> = paths
            .iter()
            .filter_map(|path| self.relative(path))
            .filter(|rel| !rel.contains('/') && rel != ".git")
            .collect();
        names.sort();
        names.dedup();
        names
    }

    // ADR 0198
    fn without_gitignored(&self, git: &dyn er_git::Git, paths: Vec<String>) -> Vec<String> {
        let relative: Vec<Option<String>> = paths.iter().map(|path| self.relative(path)).collect();
        let checked: Vec<String> = relative.iter().flatten().cloned().collect();
        if checked.is_empty() {
            return paths;
        }
        let ignored: HashSet<String> = git.gitignored_paths(&self.root, &checked);
        paths
            .into_iter()
            .zip(relative)
            .filter(|(_, rel)| rel.as_ref().is_none_or(|rel| !ignored.contains(rel)))
            .map(|(path, _)| path)
            .collect()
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
    use std::path::Path;
    use std::sync::mpsc;
    use std::time::Duration;

    use er_store::{ArtifactStore, BranchView, Pattern, Registry, RelPath, Scope, Slug};

    use super::{
        collect_store_events, is_reported, planned_trees, FileWatcher, StoreWatcher, WatchEvent,
        WatchedRepo,
    };

    fn git_repo() -> tempfile::TempDir {
        let root = tempfile::TempDir::new().unwrap();
        let status = std::process::Command::new("git")
            .args(["init", "-q"])
            .current_dir(root.path())
            .status()
            .unwrap();
        assert!(status.success());
        root
    }

    fn wait_for(rx: &mpsc::Receiver<WatchEvent>, wanted: &Path) -> Vec<String> {
        let wanted = wanted.to_string_lossy().into_owned();
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        let mut seen = Vec::new();
        while let Some(left) = deadline.checked_duration_since(std::time::Instant::now()) {
            let Ok(WatchEvent::FilesChanged(paths)) = rx.recv_timeout(left) else {
                break;
            };
            seen.extend(paths);
            if seen.iter().any(|path| path == &wanted) {
                return seen;
            }
        }
        panic!("{wanted} was not reported; saw {seen:?}");
    }

    #[test]
    fn the_plan_watches_top_level_trees_the_repo_does_not_ignore() {
        let root = git_repo();
        std::fs::write(root.path().join(".gitignore"), "node_modules/\ntarget\n").unwrap();
        for dir in ["src", "docs", "node_modules/left-pad", "target/debug"] {
            std::fs::create_dir_all(root.path().join(dir)).unwrap();
        }
        std::fs::write(root.path().join("README.md"), "ledger\n").unwrap();

        let mut planned: Vec<_> = planned_trees(&er_git::CliGit, root.path())
            .into_iter()
            .collect();
        planned.sort();

        assert_eq!(planned, [root.path().join("docs"), root.path().join("src")]);
    }

    #[test]
    fn a_tree_that_appears_later_is_watched_unless_it_is_ignored() {
        let root = git_repo();
        std::fs::write(root.path().join(".gitignore"), "node_modules/\n").unwrap();
        std::fs::create_dir_all(root.path().join("src")).unwrap();
        let (tx, rx) = mpsc::channel();
        let watcher = FileWatcher::new(root.path(), 50, tx).unwrap();
        assert_eq!(watcher.trees(), [root.path().join("src")]);

        std::fs::create_dir_all(root.path().join("node_modules/left-pad")).unwrap();
        std::fs::create_dir_all(root.path().join("lib")).unwrap();
        wait_for(&rx, &root.path().join("lib"));
        assert_eq!(
            watcher.trees(),
            [root.path().join("lib"), root.path().join("src")]
        );

        let written = root.path().join("lib/ledger.rs");
        std::fs::write(&written, "fn main() {}\n").unwrap();
        let seen = wait_for(&rx, &written);
        assert!(
            !seen.iter().any(|path| path.contains("node_modules")),
            "{seen:?}"
        );
    }

    #[test]
    fn a_tree_the_repo_starts_ignoring_is_no_longer_watched() {
        let root = git_repo();
        std::fs::create_dir_all(root.path().join("vendor")).unwrap();
        let (tx, rx) = mpsc::channel();
        let watcher = FileWatcher::new(root.path(), 50, tx).unwrap();
        assert_eq!(watcher.trees(), [root.path().join("vendor")]);

        let ignore = root.path().join(".gitignore");
        std::fs::write(&ignore, "vendor/\n").unwrap();
        wait_for(&rx, &ignore);

        assert!(watcher.trees().is_empty(), "{:?}", watcher.trees());
    }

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
    fn a_write_under_a_gitignored_path_is_not_reported() {
        let root = tempfile::TempDir::new().unwrap();
        let git = |args: &[&str]| {
            let status = std::process::Command::new("git")
                .args(args)
                .current_dir(root.path())
                .output()
                .unwrap()
                .status;
            assert!(status.success(), "git {args:?}");
        };
        git(&["init", "-q"]);
        std::fs::write(root.path().join(".gitignore"), "target/\n*.log\n").unwrap();
        std::fs::create_dir_all(root.path().join("target/debug")).unwrap();
        let repo = WatchedRepo::new(root.path());
        let at = |rel: &str| root.path().join(rel).to_string_lossy().into_owned();
        let written = vec![
            at("src/main.rs"),
            at("target/debug/build.o"),
            at("target"),
            at("run.log"),
            at(".git/index"),
        ];

        let reported = repo.without_gitignored(&er_git::CliGit, written);

        assert_eq!(reported, [at("src/main.rs"), at(".git/index")]);
    }

    #[test]
    fn a_batch_with_nothing_to_check_asks_git_nothing() {
        let repo = WatchedRepo::new(Path::new("/repo"));
        let git = er_git::FakeGit::default();
        let paths = vec![
            "/repo/.git/index".to_string(),
            "/elsewhere/a.rs".to_string(),
        ];

        assert_eq!(repo.without_gitignored(&git, paths.clone()), paths);
        assert!(git.calls().is_empty());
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
