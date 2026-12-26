use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};

use er_store::kinds::arch_map::load_arch_map;
use er_store::ArtifactStore;

use super::ArchRunner;
use crate::repo_marks::HeadMoved;

type Next = Option<(String, String)>;

#[derive(Clone)]
pub struct ArchQueue {
    runner: ArchRunner,
    store: ArtifactStore,
    busy: Arc<Mutex<BTreeMap<String, Next>>>,
}

impl ArchQueue {
    pub fn new(runner: ArchRunner, store: ArtifactStore) -> Self {
        Self {
            runner,
            store,
            busy: Arc::default(),
        }
    }

    pub fn for_app() -> Self {
        Self::new(ArchRunner::new(), er_store::layout::store())
    }

    pub fn queue(&self, moved: &HeadMoved) -> bool {
        let Some(slug) = er_github::RepoSlug::parse(&moved.remote) else {
            return false;
        };
        let mapped = load_arch_map(&slug.owner, &slug.repo, &self.store)
            .is_some_and(|cache| !cache.runs.is_empty());
        if !mapped {
            return false;
        }
        let next = (moved.root.clone(), moved.to.clone());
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
