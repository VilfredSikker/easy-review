use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::time::{Duration, Instant};

use er_service::front_end::watch::{FileWatcher, WatchEvent};
use er_service::front_end::TabKey;
use er_service::TabContent;

const DEBOUNCE: Duration = Duration::from_millis(200);
const WATCH_DEBOUNCE_MS: u64 = 500;

pub struct Watch {
    pub on: bool,
    watching: Option<(String, FileWatcher)>,
    building: Option<(String, Receiver<Built>)>,
    key: Option<TabKey>,
    tx: Sender<WatchEvent>,
    rx: Receiver<WatchEvent>,
    due: HashMap<TabKey, (Instant, usize)>,
    out: HashSet<TabKey>,
    seen: HashSet<TabKey>,
}

impl Default for Watch {
    fn default() -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            on: true,
            watching: None,
            building: None,
            key: None,
            tx,
            rx,
            due: HashMap::new(),
            out: HashSet::new(),
            seen: HashSet::new(),
        }
    }
}

type Built = Result<FileWatcher, String>;

fn root_of(content: &TabContent) -> Option<&str> {
    let tab = &content.tab;
    if tab.identity().is_remote() {
        return None;
    }
    Some(tab.checkout_root.as_deref().unwrap_or(&tab.repo_root))
}

impl Watch {
    pub fn watching(&self) -> bool {
        self.watching.is_some() || self.building.is_some()
    }

    pub fn follow(&mut self, active: Option<(TabKey, &TabContent)>, now: Instant) {
        let root = active.and_then(|(key, content)| Some((key, root_of(content)?)));
        let Some((key, root)) = root else {
            self.stop();
            return;
        };
        if self.key != Some(key) {
            if !self.seen.insert(key) && self.on {
                self.due.entry(key).or_insert((now, 0));
            }
            self.key = Some(key);
        }
        if !self.on {
            self.stop();
            return;
        }
        self.watch(root);
    }

    fn stop(&mut self) {
        if self.watching.is_some() || self.building.is_some() {
            (self.tx, self.rx) = mpsc::channel();
        }
        self.watching = None;
        self.building = None;
    }

    fn watch(&mut self, root: &str) {
        let watched = self.watching.as_ref().map(|(at, _)| at.as_str());
        let building = self.building.as_ref().map(|(at, _)| at.as_str());
        if building.or(watched) == Some(root) {
            return;
        }
        self.stop();
        let (done, built) = mpsc::channel();
        let (at, tx) = (root.to_string(), self.tx.clone());
        // ADR 0073
        std::thread::spawn(move || {
            let watcher = FileWatcher::new(at.as_ref(), WATCH_DEBOUNCE_MS, tx);
            let _ = done.send(watcher.map_err(|error| error.to_string()));
        });
        self.building = Some((root.to_string(), built));
    }

    pub fn built(&mut self) -> Option<String> {
        let (_, built) = self.building.as_ref()?;
        let built = match built.try_recv() {
            Ok(built) => built,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => Err("the watcher stopped".into()),
        };
        let (root, _) = self.building.take()?;
        match built {
            Ok(watcher) => {
                self.watching = Some((root, watcher));
                None
            }
            Err(error) => {
                self.on = false;
                Some(format!("Watch error: {error}"))
            }
        }
    }

    pub fn toggle(&mut self, key: TabKey, content: &TabContent) -> String {
        if content.tab.identity().is_remote() {
            return "Watch not available in remote mode".into();
        }
        if self.on {
            self.on = false;
            self.stop();
            return "Watch stopped".into();
        }
        self.on = true;
        if let Some(root) = root_of(content) {
            self.watch(root);
            self.key = Some(key);
        }
        "Watching for changes...".into()
    }

    pub fn count(&mut self, now: Instant) {
        while let Ok(WatchEvent::FilesChanged(paths)) = self.rx.try_recv() {
            let Some(key) = self.key else { continue };
            let files = self.due.get(&key).map_or(0, |(_, files)| *files) + paths.len();
            self.due.insert(key, (now + DEBOUNCE, files));
        }
    }

    pub fn ready(&mut self, now: Instant) -> Option<(TabKey, usize)> {
        let (&key, &(_, files)) = self.due.iter().find(|(key, (at, _))| {
            let arming = self.building.is_some() && self.key == Some(**key);
            *at <= now && !self.out.contains(key) && !arming
        })?;
        self.due.remove(&key);
        self.out.insert(key);
        Some((key, files))
    }

    pub fn landed(&mut self, key: TabKey) {
        self.out.remove(&key);
    }

    #[cfg(test)]
    pub fn root(&self) -> Option<&str> {
        self.watching.as_ref().map(|(root, _)| root.as_str())
    }

    #[cfg(test)]
    pub fn arming(&self) -> bool {
        self.building.is_some()
    }

    #[cfg(test)]
    pub fn sender(&self) -> Sender<WatchEvent> {
        self.tx.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn built(watch: &mut Watch) -> Option<String> {
        let deadline = Instant::now() + Duration::from_secs(10);
        while watch.arming() {
            assert!(Instant::now() < deadline, "the watcher never landed");
            if let Some(message) = watch.built() {
                return Some(message);
            }
            std::thread::yield_now();
        }
        None
    }

    #[test]
    fn a_watcher_is_built_off_the_caller_and_a_failure_is_said() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let root = dir.path().to_string_lossy().to_string();
        let mut watch = Watch::default();
        watch.watch(&root);
        assert!(watch.arming() && watch.watching());
        assert_eq!(built(&mut watch), None);
        assert_eq!(watch.root(), Some(root.as_str()));

        watch.watch(&format!("{root}/gone"));
        let message = built(&mut watch).expect("the failure is said");
        assert!(message.starts_with("Watch error: "), "{message}");
        assert!(!watch.on && !watch.watching());
    }

    #[test]
    fn a_dropped_watcher_cannot_report_for_the_tab_that_follows_it() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let root = dir.path().to_string_lossy().to_string();
        let mut watch = Watch::default();
        watch.watch(&root);
        let abandoned = watch.sender();
        watch.watch(&format!("{root}/gone"));
        let late = WatchEvent::FilesChanged(vec!["ledger.rs".into()]);
        assert!(abandoned.send(late).is_err());
    }
}
