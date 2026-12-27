use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};

use er_store::kinds::arch_map::{arch_map_key, load_arch_map};
use er_store::ArtifactStore;

use super::ArchRunner;
use crate::repo_marks::HeadMoved;

type Next = Option<(String, String)>;
type CacheStamp = (std::time::SystemTime, u64);

#[derive(Clone)]
pub struct ArchQueue {
    runner: ArchRunner,
    store: ArtifactStore,
    busy: Arc<Mutex<BTreeMap<String, Next>>>,
    mapped: Arc<Mutex<BTreeMap<String, (CacheStamp, bool)>>>,
}

impl ArchQueue {
    pub fn new(runner: ArchRunner, store: ArtifactStore) -> Self {
        Self {
            runner,
            store,
            busy: Arc::default(),
            mapped: Arc::default(),
        }
    }

    pub fn for_app() -> Self {
        Self::new(ArchRunner::new(), er_store::layout::store())
    }

    pub fn queue(&self, moved: &HeadMoved) -> bool {
        let Some(slug) = er_github::RepoSlug::parse(&moved.remote) else {
            return false;
        };
        let next = (moved.root.clone(), moved.to.clone());
        if self.wait_behind_running(&moved.remote, &next) {
            return true;
        }
        if !self.has_runs(&slug.owner, &slug.repo) {
            return false;
        }
        let mut busy = self.busy.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(waiting) = busy.get_mut(&moved.remote) {
            *waiting = Some(next);
            return true;
        }
        busy.insert(moved.remote.clone(), None);
        drop(busy);
        let queue = self.clone();
        let remote = moved.remote.clone();
        std::thread::spawn(move || queue.drain(&remote, next));
        true
    }

    fn wait_behind_running(&self, remote: &str, next: &(String, String)) -> bool {
        let mut busy = self.busy.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(waiting) = busy.get_mut(remote) else {
            return false;
        };
        *waiting = Some(next.clone());
        true
    }

    pub(super) fn has_runs(&self, owner: &str, repo: &str) -> bool {
        let key = format!("{owner}/{repo}");
        let stamp = arch_map_key(owner, repo).ok().and_then(|cache_key| {
            let meta = std::fs::metadata(self.store.path(&cache_key)).ok()?;
            Some((meta.modified().ok()?, meta.len()))
        });
        let Some(stamp) = stamp else {
            return false;
        };
        let mut mapped = self.mapped.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((seen, has_runs)) = mapped.get(&key) {
            if *seen == stamp {
                return *has_runs;
            }
        }
        let has_runs =
            load_arch_map(owner, repo, &self.store).is_some_and(|cache| !cache.runs.is_empty());
        mapped.insert(key, (stamp, has_runs));
        has_runs
    }

    fn drain(&self, remote: &str, first: (String, String)) {
        let mut next = Some(first);
        while let Some((root, commit)) = next {
            if let Err(error) = self
                .runner
                .extract_arch_at(&self.store, remote, &root, &commit)
            {
                log::warn!("er Map did not re-extract {remote} at {commit}: {error}");
            }
            let mut busy = self.busy.lock().unwrap_or_else(PoisonError::into_inner);
            next = busy.get_mut(remote).and_then(Option::take);
            if next.is_none() {
                busy.remove(remote);
            }
        }
    }

    pub fn is_idle(&self) -> bool {
        self.busy
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_empty()
    }
}
