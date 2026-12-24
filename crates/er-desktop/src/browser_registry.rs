use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use er_service::front_end::TabKey;

pub const REVIEW_BROWSER_LABEL_PREFIX: &str = "review-browser";

pub fn webview_label(key: TabKey, generation: u64) -> String {
    format!("{REVIEW_BROWSER_LABEL_PREFIX}-{}-{generation}", key.get())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrowserEntry {
    pub label: String,
    pub generation: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sender {
    Current { tab: TabKey, generation: u64 },
    OldGeneration { tab: TabKey },
    ClosedTab,
    Unknown,
}

fn label_parts(label: &str) -> Option<(u64, u64)> {
    let rest = label
        .strip_prefix(REVIEW_BROWSER_LABEL_PREFIX)?
        .strip_prefix('-')?;
    let (key, generation) = rest.split_once('-')?;
    let digits = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
    if !digits(key) || !digits(generation) {
        return None;
    }
    Some((key.parse().ok()?, generation.parse().ok()?))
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
        let generation = entries.next_generation();
        let entry = BrowserEntry {
            label: webview_label(key, generation),
            generation,
        };
        entries.by_key.insert(key, entry.clone());
        entry
    }

    pub fn bump(&self, key: TabKey) -> BrowserEntry {
        let mut entries = self.lock();
        let generation = entries.next_generation();
        let entry = BrowserEntry {
            label: webview_label(key, generation),
            generation,
        };
        entries.by_key.insert(key, entry.clone());
        entry
    }

    pub fn label(&self, key: TabKey) -> Option<String> {
        self.lock()
            .by_key
            .get(&key)
            .map(|entry| entry.label.clone())
    }

    pub fn labels(&self) -> Vec<String> {
        self.lock()
            .by_key
            .values()
            .map(|entry| entry.label.clone())
            .collect()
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

    pub fn sender(&self, label: &str) -> Sender {
        let Some((key, _)) = label_parts(label) else {
            return Sender::Unknown;
        };
        let entries = self.lock();
        let Some((tab, entry)) = entries.by_key.iter().find(|(tab, _)| tab.get() == key) else {
            return Sender::ClosedTab;
        };
        if entry.label == label {
            Sender::Current {
                tab: *tab,
                generation: entry.generation,
            }
        } else {
            Sender::OldGeneration { tab: *tab }
        }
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
    fn the_label_is_built_from_the_key_and_generation() {
        let registry = BrowserRegistry::default();
        let key = TabKey::next();
        let entry = registry.entry(key);
        assert_eq!(
            entry.label,
            format!("review-browser-{}-{}", key.get(), entry.generation)
        );
        assert_eq!(entry.label, webview_label(key, entry.generation));
        assert_eq!(registry.label(key), Some(entry.label));
    }

    #[test]
    fn each_bump_raises_the_generation_and_renames_the_child() {
        let registry = BrowserRegistry::default();
        let key = TabKey::next();
        let mut last = registry.entry(key);
        for _ in 0..5 {
            let next = registry.bump(key);
            assert!(next.generation > last.generation, "{next:?} after {last:?}");
            assert_ne!(next.label, last.label);
            assert_eq!(registry.entry(key), next);
            last = next;
        }
    }

    #[test]
    fn only_the_current_label_names_its_tab() {
        let registry = BrowserRegistry::default();
        let key = TabKey::next();
        let old = registry.entry(key).label;
        let current = registry.bump(key);
        assert_eq!(
            registry.tab_for_label(&current.label),
            Some((key, current.generation))
        );
        assert_eq!(registry.tab_for_label(&old), None);
        assert_eq!(registry.labels(), vec![current.label]);
    }

    #[test]
    fn an_unknown_or_removed_label_names_no_tab() {
        let registry = BrowserRegistry::default();
        let key = TabKey::next();
        assert_eq!(registry.tab_for_label(&webview_label(key, 1)), None);
        assert_eq!(registry.label(key), None);
        assert_eq!(registry.tab_for_label("main"), None);
        let label = registry.entry(key).label;
        assert!(registry.remove(key).is_some());
        assert_eq!(registry.tab_for_label(&label), None);
        assert!(registry.remove(key).is_none());
        assert!(!registry.keys().contains(&key));
    }

    #[test]
    fn a_sender_is_named_by_its_label_alone() {
        let registry = BrowserRegistry::default();
        let key = TabKey::next();
        let old = registry.entry(key).label;
        let current = registry.bump(key);
        assert_eq!(
            registry.sender(&current.label),
            Sender::Current {
                tab: key,
                generation: current.generation
            }
        );
        assert_eq!(registry.sender(&old), Sender::OldGeneration { tab: key });
        registry.remove(key);
        assert_eq!(registry.sender(&current.label), Sender::ClosedTab);
        for label in [
            "main",
            "",
            "review-browser",
            "review-browser-",
            "review-browser-1",
            "review-browser-x-1",
            "review-browser-1-",
            "review-browser-1-2-3",
            "review-browser-+1-2",
            "review-browser-99999999999999999999999-1",
            "xreview-browser-1-1",
        ] {
            assert_eq!(registry.sender(label), Sender::Unknown, "{label}");
        }
    }

    #[test]
    fn a_removed_keys_next_entry_has_a_higher_generation() {
        let registry = BrowserRegistry::default();
        let key = TabKey::next();
        registry.entry(key);
        let old = registry.bump(key).generation;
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
            .map(|key| webview_label(key, u64::MAX))
            .unwrap_or_default();
        assert!(high.starts_with(prefix), "{high}");
    }
}
