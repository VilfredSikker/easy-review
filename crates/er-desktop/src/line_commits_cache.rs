//! The "Mark lines" attribution cache. `DesktopState` holds it, and
//! `direct/line_commits.rs` fills it from the blame it runs.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};

use er_service::front_end::git::LineAttribution;

/// Bounds memory across long sessions; one entry is one file of one range.
const CACHE_CAP: usize = 256;

pub type LineCommitsCache = Arc<Mutex<LineCommitsLru>>;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct CacheKey {
    pub(crate) root: String,
    pub(crate) start: Option<String>,
    pub(crate) end: String,
    pub(crate) working_tree: bool,
    pub(crate) path: String,
    pub(crate) old_path: Option<String>,
    /// The file's `FileRow.cache_key`.
    pub(crate) hunks_key: String,
}

#[derive(Default)]
pub struct LineCommitsLru {
    pub(crate) entries: HashMap<CacheKey, LineAttribution>,
    order: VecDeque<CacheKey>,
}

impl LineCommitsLru {
    pub(crate) fn get(&self, key: &CacheKey) -> Option<LineAttribution> {
        self.entries.get(key).cloned()
    }

    pub(crate) fn insert(&mut self, key: CacheKey, value: LineAttribution) {
        if self.entries.insert(key.clone(), value).is_none() {
            self.order.push_back(key);
        }
        while self.order.len() > CACHE_CAP {
            if let Some(old) = self.order.pop_front() {
                self.entries.remove(&old);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cache_evicts_oldest_past_the_cap() {
        let mut lru = LineCommitsLru::default();
        let key = |i: usize| CacheKey {
            root: String::new(),
            start: None,
            end: String::new(),
            working_tree: false,
            path: i.to_string(),
            old_path: None,
            hunks_key: String::new(),
        };
        for i in 0..=CACHE_CAP {
            lru.insert(key(i), LineAttribution::default());
        }
        assert_eq!(lru.entries.len(), CACHE_CAP);
        assert!(lru.get(&key(0)).is_none());
        assert!(lru.get(&key(CACHE_CAP)).is_some());
    }
}
