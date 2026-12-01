use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use anyhow::Result;
use serde::{Deserialize, Serialize};

use crate::snapshot::GithubStatusSnapshot;

type GithubStatusCache = HashMap<(String, String, u64), GithubStatusSnapshot>;

static NEXT_FETCH_TICKET: AtomicU64 = AtomicU64::new(1);

pub fn begin_fetch() -> u64 {
    NEXT_FETCH_TICKET.fetch_add(1, Ordering::Relaxed)
}

pub fn store_fetched(
    cache: &Mutex<GithubStatusCache>,
    key: (String, String, u64),
    ticket: u64,
    mut snap: GithubStatusSnapshot,
) -> bool {
    let Ok(mut g) = cache.lock() else {
        return false;
    };
    if g.get(&key).is_some_and(|held| held.fetch_ticket > ticket) {
        return false;
    }
    snap.fetch_ticket = ticket;
    g.insert(key, snap);
    true
}

const GH_STATUS_CACHE_SCHEMA_VERSION: u32 = 2;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PersistedGhStatusFile {
    version: u32,
    entries: Vec<PersistedGhStatusEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PersistedGhStatusEntry {
    key: (String, String, u64),
    entry: GithubStatusSnapshot,
}

fn gh_status_cache_path() -> Option<PathBuf> {
    let dir = dirs::config_dir()?.join("er");
    Some(dir.join("gh-status-cache.json"))
}

fn build_persisted_entries(cache: &GithubStatusCache) -> Vec<PersistedGhStatusEntry> {
    cache
        .iter()
        .map(|(key, entry)| PersistedGhStatusEntry {
            key: key.clone(),
            entry: entry.clone(),
        })
        .collect()
}

fn parse_persisted(content: &str) -> Option<GithubStatusCache> {
    let parsed: PersistedGhStatusFile = serde_json::from_str(content).ok()?;
    if parsed.version != GH_STATUS_CACHE_SCHEMA_VERSION {
        return None;
    }
    Some(
        parsed
            .entries
            .into_iter()
            .map(|e| (e.key, e.entry))
            .collect(),
    )
}

pub fn load_persisted_gh_status_cache() -> Result<Option<GithubStatusCache>> {
    let Some(path) = gh_status_cache_path() else {
        return Ok(None);
    };
    if !path.exists() {
        return Ok(None);
    }
    let content = std::fs::read_to_string(&path)?;
    Ok(parse_persisted(&content))
}

pub fn save_persisted_gh_status_cache(cache: &Arc<Mutex<GithubStatusCache>>) {
    let Some(path) = gh_status_cache_path() else {
        return;
    };
    let cache_map = cache.lock().ok().map(|g| g.clone()).unwrap_or_default();
    let payload = PersistedGhStatusFile {
        version: GH_STATUS_CACHE_SCHEMA_VERSION,
        entries: build_persisted_entries(&cache_map),
    };
    if let Err(e) = crate::persist::save_json_atomic(&path, &payload) {
        log::error!(
            "[gh-status-cache] failed to persist GitHub status cache at {}: {e}",
            path.display()
        );
    }
}

pub fn prune_gh_status_cache(map: &mut GithubStatusCache, keep: &HashSet<(String, String, u64)>) {
    map.retain(|(owner, repo, number), _| {
        keep.contains(&(
            owner.to_ascii_lowercase(),
            repo.to_ascii_lowercase(),
            *number,
        ))
    });
}

pub fn status_is_fresh(last_updated: Option<&str>, now_secs: u64, ttl_secs: u64) -> bool {
    let Some(raw) = last_updated else {
        return false;
    };
    let Ok(parsed) = raw.parse::<u64>() else {
        return false;
    };
    now_secs.saturating_sub(parsed) < ttl_secs
}

pub fn now_epoch_secs() -> u64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_snapshot(owner: &str, repo: &str, number: u64) -> GithubStatusSnapshot {
        GithubStatusSnapshot {
            owner: owner.to_string(),
            repo: repo.to_string(),
            number,
            url: format!("https://github.com/{owner}/{repo}/pull/{number}"),
            state: "OPEN".to_string(),
            is_draft: false,
            title: format!("PR #{number}"),
            body: "## Summary\ntest PR".to_string(),
            author: "alice".to_string(),
            head_ref: "feature-branch".to_string(),
            base_ref: "main".to_string(),
            review_decision: Some("REVIEW_REQUIRED".to_string()),
            mergeable: Some("MERGEABLE".to_string()),
            labels: vec!["bug".to_string(), "priority".to_string()],
            checks: vec![
                crate::snapshot::CheckSummary {
                    name: "ci/build".to_string(),
                    status: "COMPLETED".to_string(),
                    conclusion: "SUCCESS".to_string(),
                    url: Some("https://ci.example.com/build/1".to_string()),
                    started_at: Some("2024-01-02T10:00:00Z".to_string()),
                    completed_at: Some("2024-01-02T10:01:52Z".to_string()),
                    duration_secs: Some(112),
                    description: None,
                },
                crate::snapshot::CheckSummary {
                    name: "ci/test".to_string(),
                    status: "COMPLETED".to_string(),
                    conclusion: "FAILURE".to_string(),
                    url: None,
                    started_at: None,
                    completed_at: None,
                    duration_secs: None,
                    description: None,
                },
            ],
            comments_count: 3,
            reviews_count: 1,
            recent_comments: vec![crate::snapshot::GhCommentSummary {
                author: "bob".to_string(),
                body: "LGTM".to_string(),
                created_at: "2024-01-02T10:00:00Z".to_string(),
                url: "https://github.com/comment/1".to_string(),
            }],
            recent_reviews: vec![crate::snapshot::GhReviewSummary {
                author: "carol".to_string(),
                state: "APPROVED".to_string(),
                body: "Looks good".to_string(),
                submitted_at: "2024-01-02T11:00:00Z".to_string(),
            }],
            last_updated: Some("2024-01-02T11:00:00Z".to_string()),
            is_authored_by_me: false,
            merge_state_status: Some("CLEAN".to_string()),
            head_oid: "abc123".to_string(),
            is_cross_repository: false,
            auto_merge_method: None,
            head_branch_exists: None,
            repo_merge: None,
            in_merge_queue: false,
            base_has_merge_queue: false,
            can_bypass_rules: false,
            created_at: Some("2024-01-01T09:00:00Z".to_string()),
            commit_count: 1,
            reviewers: Vec::new(),
            fetch_ticket: 0,
        }
    }

    #[test]
    fn a_fetch_that_started_earlier_cannot_overwrite_a_later_one() {
        let cache = Mutex::new(GithubStatusCache::new());
        let key = ("race-owner".to_string(), "race-repo".to_string(), 1);
        let background = begin_fetch();
        let after_action = begin_fetch();

        let mut merged = make_snapshot("race-owner", "race-repo", 1);
        merged.state = "MERGED".to_string();
        assert!(store_fetched(&cache, key.clone(), after_action, merged));
        let stale = make_snapshot("race-owner", "race-repo", 1);
        assert!(!store_fetched(&cache, key.clone(), background, stale));
        assert_eq!(cache.lock().unwrap()[&key].state, "MERGED");

        let next = make_snapshot("race-owner", "race-repo", 1);
        assert!(store_fetched(&cache, key.clone(), begin_fetch(), next));
        assert_eq!(cache.lock().unwrap()[&key].state, "OPEN");
    }

    #[test]
    fn round_trip_preserves_entries() {
        let mut cache: GithubStatusCache = HashMap::new();
        cache.insert(
            ("myorg".to_string(), "myrepo".to_string(), 42),
            make_snapshot("myorg", "myrepo", 42),
        );
        cache.insert(
            ("otherorg".to_string(), "otherrepo".to_string(), 7),
            make_snapshot("otherorg", "otherrepo", 7),
        );

        let payload = PersistedGhStatusFile {
            version: GH_STATUS_CACHE_SCHEMA_VERSION,
            entries: build_persisted_entries(&cache),
        };
        let json = serde_json::to_string_pretty(&payload).expect("serialize");
        let loaded = parse_persisted(&json).expect("parse");

        assert_eq!(loaded.len(), 2);

        let k42 = ("myorg".to_string(), "myrepo".to_string(), 42);
        let s42 = loaded.get(&k42).expect("entry (myorg, myrepo, 42) present");
        assert_eq!(s42.checks[0].name, "ci/build");
        assert_eq!(s42.checks[0].conclusion, "SUCCESS");
        assert_eq!(s42.recent_reviews[0].author, "carol");
        assert_eq!(s42.recent_reviews[0].state, "APPROVED");

        let k7 = ("otherorg".to_string(), "otherrepo".to_string(), 7);
        let s7 = loaded
            .get(&k7)
            .expect("entry (otherorg, otherrepo, 7) present");
        assert_eq!(s7.owner, "otherorg");
        assert_eq!(s7.number, 7);
    }

    #[test]
    fn schema_mismatch_returns_none() {
        let payload = PersistedGhStatusFile {
            version: GH_STATUS_CACHE_SCHEMA_VERSION + 99,
            entries: Vec::new(),
        };
        let json = serde_json::to_string_pretty(&payload).expect("serialize");
        assert!(parse_persisted(&json).is_none());
    }

    #[test]
    fn a_version_one_cache_file_is_dropped() {
        let mut cache: GithubStatusCache = HashMap::new();
        cache.insert(
            ("o".to_string(), "r".to_string(), 1),
            make_snapshot("o", "r", 1),
        );
        let payload = PersistedGhStatusFile {
            version: 1,
            entries: build_persisted_entries(&cache),
        };
        let json = serde_json::to_string(&payload).expect("serialize");
        assert!(parse_persisted(&json).is_none());
    }

    #[test]
    fn prune_retains_only_kept() {
        let mut map: GithubStatusCache = HashMap::new();
        let k1 = ("org".to_string(), "repo".to_string(), 1);
        let k2 = ("org".to_string(), "repo".to_string(), 2);
        let k3 = ("org".to_string(), "repo".to_string(), 3);

        map.insert(k1.clone(), make_snapshot("org", "repo", 1));
        map.insert(k2.clone(), make_snapshot("org", "repo", 2));
        map.insert(k3.clone(), make_snapshot("org", "repo", 3));

        let mut keep = HashSet::new();
        keep.insert(k2.clone());

        prune_gh_status_cache(&mut map, &keep);

        assert_eq!(map.len(), 1);
        assert!(map.contains_key(&k2), "kept key survives");
        assert!(!map.contains_key(&k1), "unpruned key 1 removed");
        assert!(!map.contains_key(&k3), "unpruned key 3 removed");
    }

    #[test]
    fn prune_matches_case_insensitively() {
        let mut map: GithubStatusCache = HashMap::new();
        let mixed = ("MyOrg".to_string(), "MyRepo".to_string(), 5);
        let other = ("OtherOrg".to_string(), "OtherRepo".to_string(), 9);
        map.insert(mixed.clone(), make_snapshot("MyOrg", "MyRepo", 5));
        map.insert(other.clone(), make_snapshot("OtherOrg", "OtherRepo", 9));

        let mut keep = HashSet::new();
        keep.insert(("myorg".to_string(), "myrepo".to_string(), 5));

        prune_gh_status_cache(&mut map, &keep);

        assert_eq!(
            map.len(),
            1,
            "case-insensitive match retains the mixed-case key"
        );
        assert!(
            map.contains_key(&mixed),
            "mixed-case cache key kept despite lowercase keep-set"
        );
        assert!(
            !map.contains_key(&other),
            "unkept entry dropped even though it is also mixed-case"
        );
    }

    #[test]
    fn status_is_fresh_within_ttl() {
        assert!(status_is_fresh(Some("1000"), 1050, 90));
    }

    #[test]
    fn status_is_fresh_stale_beyond_ttl() {
        assert!(!status_is_fresh(Some("1000"), 1200, 90));
    }

    #[test]
    fn status_is_fresh_none_is_stale() {
        assert!(!status_is_fresh(None, 1000, 90));
    }

    #[test]
    fn status_is_fresh_non_numeric_is_stale() {
        assert!(!status_is_fresh(Some("2024-01-02T11:00:00Z"), 1000, 90));
    }

    #[test]
    fn status_is_fresh_exactly_at_ttl_boundary_is_stale() {
        assert!(!status_is_fresh(Some("1000"), 1090, 90));
    }

    #[test]
    fn status_is_fresh_one_second_inside_boundary_is_fresh() {
        assert!(status_is_fresh(Some("1000"), 1089, 90));
    }

    #[test]
    fn status_is_fresh_max_now_sentinel_is_stale() {
        assert!(!status_is_fresh(Some("1750000000"), u64::MAX, 90));
    }
}
