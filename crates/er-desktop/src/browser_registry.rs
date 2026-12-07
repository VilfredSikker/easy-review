use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use er_service::front_end::TabKey;

pub const REVIEW_BROWSER_LABEL_PREFIX: &str = "review-browser";

pub fn webview_label(key: TabKey) -> String {
    format!("{REVIEW_BROWSER_LABEL_PREFIX}-{}", key.get())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrowserEntry {
    pub label: String,
    pub generation: u64,
}

#[derive(Default)]
struct Entries {
    by_key: HashMap<TabKey, BrowserEntry>,
    last_generation: u64,
}

impl Entries {
    fn next_generation(&mut self) -> u64 {
        self.last_generation += 1;
        self.last_generation
    }
}

#[derive(Clone, Default)]
pub struct BrowserRegistry {
    entries: Arc<Mutex<Entries>>,
}

impl BrowserRegistry {
    fn lock(&self) -> MutexGuard<'_, Entries> {
        self.entries.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn entry(&self, key: TabKey) -> BrowserEntry {
        let mut entries = self.lock();
        if let Some(entry) = entries.by_key.get(&key) {
            return entry.clone();
        }
        let entry = BrowserEntry {
            label: webview_label(key),
            generation: entries.next_generation(),
        };
        entries.by_key.insert(key, entry.clone());
        entry
    }

    pub fn bump(&self, key: TabKey) -> u64 {
        let mut entries = self.lock();
        let generation = entries.next_generation();
        entries
            .by_key
            .entry(key)
            .and_modify(|entry| entry.generation = generation)
            .or_insert_with(|| BrowserEntry {
                label: webview_label(key),
                generation,
            });
        generation
    }

    pub fn remove(&self, key: TabKey) -> Option<BrowserEntry> {
        self.lock().by_key.remove(&key)
    }

    pub fn tab_for_label(&self, label: &str) -> Option<(TabKey, u64)> {
        self.lock()
            .by_key
            .iter()
            .find(|(_, entry)| entry.label == label)
            .map(|(key, entry)| (*key, entry.generation))
    }

    pub fn keys(&self) -> Vec<TabKey> {
        self.lock().by_key.keys().copied().collect()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn labels_are_unique_across_a_thousand_keys() {
        let registry = BrowserRegistry::default();
        let labels: HashSet<String> = (0..1000)
            .map(|_| registry.entry(TabKey::next()).label)
            .collect();
        assert_eq!(labels.len(), 1000);
    }

    #[test]
    fn the_label_is_built_from_the_key() {
        let registry = BrowserRegistry::default();
        let key = TabKey::next();
        assert_eq!(
            registry.entry(key).label,
            format!("review-browser-{}", key.get())
        );
        assert_eq!(registry.entry(key).label, webview_label(key));
    }

    #[test]
    fn each_bump_raises_the_generation() {
        let registry = BrowserRegistry::default();
        let key = TabKey::next();
        let mut last = registry.entry(key).generation;
        for _ in 0..5 {
            let next = registry.bump(key);
            assert!(next > last, "{next} after {last}");
            assert_eq!(registry.entry(key).generation, next);
            last = next;
        }
    }

    #[test]
    fn a_label_names_its_tab_and_generation() {
        let registry = BrowserRegistry::default();
        let key = TabKey::next();
        let label = registry.entry(key).label;
        let generation = registry.bump(key);
        assert_eq!(registry.tab_for_label(&label), Some((key, generation)));
    }

    #[test]
    fn an_unknown_or_removed_label_names_no_tab() {
        let registry = BrowserRegistry::default();
        let key = TabKey::next();
        assert_eq!(registry.tab_for_label(&webview_label(key)), None);
        assert_eq!(registry.tab_for_label("main"), None);
        let label = registry.entry(key).label;
        assert!(registry.remove(key).is_some());
        assert_eq!(registry.tab_for_label(&label), None);
        assert!(registry.remove(key).is_none());
        assert!(!registry.keys().contains(&key));
    }

    #[test]
    fn a_removed_keys_next_entry_has_a_higher_generation() {
        let registry = BrowserRegistry::default();
        let key = TabKey::next();
        registry.entry(key);
        let old = registry.bump(key);
        registry.remove(key);
        assert!(registry.entry(key).generation > old);
    }

    #[test]
    fn the_capability_names_every_review_browser_by_pattern() {
        let raw = include_str!("../capabilities/browser-remote.json");
        let capability: serde_json::Value = serde_json::from_str(raw).unwrap_or_default();
        assert_eq!(
            capability["webviews"],
            serde_json::json!(["review-browser-*"])
        );
        assert!(!raw.contains("review-browser-0"), "{raw}");
        let prefix = capability["webviews"][0]
            .as_str()
            .and_then(|pattern| pattern.strip_suffix('*'))
            .unwrap_or_default();
        assert!(!prefix.is_empty(), "{raw}");
        let high = std::iter::repeat_with(TabKey::next)
            .find(|key| key.get() > 1000)
            .map(webview_label)
            .unwrap_or_default();
        assert!(high.starts_with(prefix), "{high}");
    }
}
