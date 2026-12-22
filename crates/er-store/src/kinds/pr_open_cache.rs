use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

use crate::Loaded;
use anyhow::Result;
use er_core::pr_open_entry::{PrOpenCacheEntry, PrOpenCacheKey};

pub use er_core::pr_open_cache::{PersistedPrOpenEntry, PersistedPrOpenFile};

const PR_OPEN_CACHE_MAX_PERSISTED_DIFF_BYTES: usize = 2 * 1024 * 1024;

fn build_persisted_entries(
    cache: &HashMap<PrOpenCacheKey, PrOpenCacheEntry>,
) -> Vec<PersistedPrOpenEntry> {
    cache
        .iter()
        .filter(|(_, entry)| entry.raw_diff.len() <= PR_OPEN_CACHE_MAX_PERSISTED_DIFF_BYTES)
        .map(|(key, entry)| PersistedPrOpenEntry {
            key: key.clone(),
            entry: entry.clone(),
        })
        .collect()
}

pub fn prune_pr_open_cache(
    map: &mut HashMap<PrOpenCacheKey, PrOpenCacheEntry>,
    keep: &HashSet<(String, u64)>,
) {
    map.retain(|k, _| keep.contains(&(k.project_id.clone(), k.pr_number)));
}

pub fn load_persisted_pr_open_cache() -> Result<Option<HashMap<PrOpenCacheKey, PrOpenCacheEntry>>> {
    let key = crate::layout::app_key::<PersistedPrOpenFile>()?;
    let parsed = match crate::layout::store().read(&key)? {
        Loaded::Found(stored) => stored.value,
        Loaded::Absent | Loaded::Unreadable(_) => return Ok(None),
    };
    Ok(Some(
        parsed
            .entries
            .into_iter()
            .map(|e| (e.key, e.entry))
            .collect(),
    ))
}

pub fn save_persisted_pr_open_cache(cache: &Arc<Mutex<HashMap<PrOpenCacheKey, PrOpenCacheEntry>>>) {
    let Ok(key) = crate::layout::app_key::<PersistedPrOpenFile>() else {
        return;
    };
    let cache_map = cache.lock().ok().map(|g| g.clone()).unwrap_or_default();
    let payload = PersistedPrOpenFile {
        entries: build_persisted_entries(&cache_map),
    };
    if let Err(e) = crate::layout::store().write(&key, &payload) {
        log::error!("[pr-open-cache] failed to persist open-diff cache: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use er_core::commit::CommitInfo;
    use er_core::pr_open_entry::PrOpenFreshness;

    fn make_commit(short_hash: &str, subject: &str) -> CommitInfo {
        CommitInfo {
            hash: format!("{short_hash}0000000000000000000000000000000000"),
            short_hash: short_hash.to_string(),
            subject: subject.to_string(),
            author: "alice".to_string(),
            date: "2024-01-01".to_string(),
            relative_date: "1 day ago".to_string(),
            file_count: 2,
            adds: 10,
            dels: 3,
            is_merge: false,
            diffstat_known: true,
            er_items: Vec::new(),
        }
    }

    fn make_key(pr_number: u64) -> PrOpenCacheKey {
        PrOpenCacheKey {
            project_id: "proj".to_string(),
            repo_root: "/tmp/repo".to_string(),
            pr_number,
        }
    }

    fn make_entry(head_oid: &str, raw_diff: String) -> PrOpenCacheEntry {
        PrOpenCacheEntry {
            freshness: PrOpenFreshness {
                base_branch: "main".to_string(),
                head_branch: "feature".to_string(),
                head_oid: head_oid.to_string(),
                updated_at: "2024-01-01T00:00:00Z".to_string(),
            },
            raw_diff,
            pr_data: None,
            pr_commits: Some(vec![
                make_commit("aaa1111", "first commit"),
                make_commit("bbb2222", "second commit"),
            ]),
            last_touched: 0,
        }
    }

    fn stored_text(dir: &std::path::Path) -> String {
        let mut text = String::new();
        let mut pending = vec![dir.to_path_buf()];
        while let Some(at) = pending.pop() {
            for entry in std::fs::read_dir(&at).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    pending.push(path);
                } else if let Ok(read) = std::fs::read_to_string(&path) {
                    text.push_str(&read);
                }
            }
        }
        text
    }

    #[test]
    fn a_saved_cache_keeps_no_trailer_items_of_its_commits() {
        let tmp = tempfile::tempdir().unwrap();
        crate::root::with_test_storage_root(tmp.path(), || {
            let mut entry = make_entry("oid-33", "diff for 33".to_string());
            if let Some(commits) = entry.pr_commits.as_mut() {
                commits[0].er_items = vec!["q-named-1".to_string()];
            }
            let mut cache: HashMap<PrOpenCacheKey, PrOpenCacheEntry> = HashMap::new();
            cache.insert(make_key(33), entry);
            save_persisted_pr_open_cache(&Arc::new(Mutex::new(cache)));

            let stored = stored_text(tmp.path());
            assert!(stored.contains("first commit"), "the cache was not written");
            assert!(!stored.contains("er_items"), "{stored}");
            assert!(!stored.contains("q-named-1"), "{stored}");

            let loaded = load_persisted_pr_open_cache()
                .expect("load")
                .expect("a written cache");
            let commits = loaded[&make_key(33)].pr_commits.clone().unwrap_or_default();
            assert!(commits.iter().all(|commit| commit.er_items.is_empty()));
        });
    }

    #[test]
    fn round_trip_preserves_entries() {
        let tmp = tempfile::tempdir().unwrap();
        crate::root::with_test_storage_root(tmp.path(), || {
            let mut cache: HashMap<PrOpenCacheKey, PrOpenCacheEntry> = HashMap::new();
            cache.insert(
                make_key(11),
                make_entry("oid-11", "diff for 11".to_string()),
            );
            cache.insert(
                make_key(22),
                make_entry("oid-22", "diff for 22".to_string()),
            );
            save_persisted_pr_open_cache(&Arc::new(Mutex::new(cache)));

            let loaded = load_persisted_pr_open_cache()
                .expect("load")
                .expect("a written cache");

            assert_eq!(loaded.len(), 2);

            let e11 = loaded.get(&make_key(11)).expect("entry 11 present");
            assert_eq!(e11.raw_diff, "diff for 11");
            assert_eq!(e11.freshness.head_oid, "oid-11");
            let commits = e11.pr_commits.as_ref().expect("commits present");
            assert_eq!(commits.len(), 2);
            assert_eq!(commits[0].subject, "first commit");
            assert_eq!(commits[1].subject, "second commit");

            let e22 = loaded.get(&make_key(22)).expect("entry 22 present");
            assert_eq!(e22.raw_diff, "diff for 22");
            assert_eq!(e22.freshness.head_oid, "oid-22");
        });
    }

    #[test]
    fn schema_mismatch_returns_none() {
        let tmp = tempfile::tempdir().unwrap();
        crate::root::with_test_storage_root(tmp.path(), || {
            let path = crate::layout::app_path::<PersistedPrOpenFile>().expect("record path");
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(
                path,
                r#"{"kind":"pr-open-cache","version":100,"diff_hash":null,"producer":"host","written_at":"2026-01-01T00:00:00Z","payload":{"entries":[]}}"#,
            )
            .unwrap();
            assert!(load_persisted_pr_open_cache().expect("load").is_none());
        });
    }

    #[test]
    fn an_old_cache_whose_reviewers_lack_a_review_commit_loads() {
        let tmp = tempfile::tempdir().unwrap();
        crate::root::with_test_storage_root(tmp.path(), || {
            let path = crate::layout::app_path::<PersistedPrOpenFile>().expect("record path");
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(
                path,
                r#"{"kind":"pr-open-cache","version":1,"diff_hash":null,"producer":"host","written_at":"2026-01-01T00:00:00Z","payload":{"entries":[{"key":{"project_id":"proj","repo_root":"/tmp/repo","pr_number":7},"entry":{"freshness":{"base_branch":"main","head_branch":"feature","head_oid":"oid-7","updated_at":"2024-01-01T00:00:00Z"},"raw_diff":"diff 7","pr_data":{"number":7,"title":"t","body":"","state":"OPEN","author":"alice","url":"","base_branch":"main","head_branch":"feature","checks":[],"reviewers":[{"login":"bob","state":"APPROVED"}]},"pr_commits":null}}]}}"#,
            )
            .unwrap();
            let loaded = load_persisted_pr_open_cache()
                .expect("load")
                .expect("an old cache loads");
            let entry = loaded.get(&make_key(7)).expect("entry 7");
            let reviewer = &entry.pr_data.as_ref().expect("pr data").reviewers[0];
            assert_eq!(reviewer.state, "APPROVED");
            assert_eq!(reviewer.commit_oid, None);
        });
    }

    #[test]
    fn size_guard_skips_oversized_entry() {
        let mut cache: HashMap<PrOpenCacheKey, PrOpenCacheEntry> = HashMap::new();
        cache.insert(
            make_key(1),
            make_entry("small-oid", "tiny diff".to_string()),
        );
        let huge = "x".repeat(PR_OPEN_CACHE_MAX_PERSISTED_DIFF_BYTES + 1);
        cache.insert(make_key(2), make_entry("huge-oid", huge));

        let entries = build_persisted_entries(&cache);
        let loaded: HashMap<PrOpenCacheKey, PrOpenCacheEntry> =
            entries.into_iter().map(|e| (e.key, e.entry)).collect();

        assert_eq!(loaded.len(), 1, "only the small entry should persist");
        assert!(loaded.contains_key(&make_key(1)), "small entry survives");
        assert!(
            !loaded.contains_key(&make_key(2)),
            "oversized entry is skipped"
        );
    }

    #[test]
    fn prune_retains_only_kept() {
        let mut map: HashMap<PrOpenCacheKey, PrOpenCacheEntry> = HashMap::new();
        map.insert(make_key(11), make_entry("oid-11", "diff 11".to_string()));
        map.insert(make_key(22), make_entry("oid-22", "diff 22".to_string()));
        map.insert(make_key(33), make_entry("oid-33", "diff 33".to_string()));

        let keep: HashSet<(String, u64)> = [("proj".to_string(), 11), ("proj".to_string(), 33)]
            .into_iter()
            .collect();

        prune_pr_open_cache(&mut map, &keep);

        assert_eq!(map.len(), 2);
        assert!(map.contains_key(&make_key(11)));
        assert!(map.contains_key(&make_key(33)));
        assert!(!map.contains_key(&make_key(22)));
    }

    #[test]
    fn prune_empty_keep_clears_all() {
        let mut map: HashMap<PrOpenCacheKey, PrOpenCacheEntry> = HashMap::new();
        map.insert(make_key(1), make_entry("oid-1", "diff 1".to_string()));
        map.insert(make_key(2), make_entry("oid-2", "diff 2".to_string()));

        let keep: HashSet<(String, u64)> = HashSet::new();

        prune_pr_open_cache(&mut map, &keep);

        assert!(map.is_empty());
    }

    #[test]
    fn prune_keys_on_the_project_not_the_repo_root() {
        let mut map: HashMap<PrOpenCacheKey, PrOpenCacheEntry> = HashMap::new();
        let mut moved = make_key(11);
        moved.repo_root = "/elsewhere".to_string();
        map.insert(moved.clone(), make_entry("oid-11", "diff 11".to_string()));

        let keep: HashSet<(String, u64)> = [("proj".to_string(), 11)].into_iter().collect();

        prune_pr_open_cache(&mut map, &keep);

        assert!(map.contains_key(&moved));
    }
}
