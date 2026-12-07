use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use anyhow::Result;
use er_store::{Artifact, Loaded};
use serde::{Deserialize, Serialize};

use crate::app_records::sidebar::GithubStatusRecord;

type GithubStatusCache = HashMap<(String, String, u64), GithubStatusRecord>;

/// Ticket for a status fetch, taken when the fetch starts. Tickets only grow;
/// they number fetches within this process, so they are never persisted.
static NEXT_FETCH_TICKET: AtomicU64 = AtomicU64::new(1);

/// Take a ticket before fetching, so [`store_fetched`] can tell which of two
/// overlapping fetches started later.
pub fn begin_fetch() -> u64 {
    NEXT_FETCH_TICKET.fetch_add(1, Ordering::Relaxed)
}

/// Store a fetched status unless the entry already holds one from a fetch
/// that started later. Without this, a background fetch that began before a
/// PR action and finished after it would put the pre-action state back on
/// the card. Returns whether the entry was stored.
pub fn store_fetched(
    cache: &Mutex<GithubStatusCache>,
    key: (String, String, u64),
    ticket: u64,
    mut snap: GithubStatusRecord,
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

/// Version 2: entries carry PR metadata (opened time, review requests, commit
/// count, check timings). A version-1 entry would load with those empty and
/// show "0 commits" and no durations until the first refetch, so it is
/// dropped instead.
#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
struct PersistedGhStatusFile {
    entries: Vec<PersistedGhStatusEntry>,
}

impl Artifact for PersistedGhStatusFile {
    const KIND: &'static str = "gh-status-cache";
    const VERSION: u32 = 2;
    const FILE: &'static str = "gh-status-cache.json";
    type Slot = ();
}

pub(crate) fn register(registry: &mut er_store::Registry) -> Result<(), er_store::StoreError> {
    registry.register::<PersistedGhStatusFile>()
}

/// A `HashMap` with a tuple key can't serialize to a JSON object (keys must be
/// strings), so each entry is persisted as a flat `{ key, entry }` record where
/// `key` serializes as a JSON array. The map is rebuilt from these records on load.
#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
struct PersistedGhStatusEntry {
    key: (String, String, u64),
    entry: GithubStatusRecord,
}

/// Build the persisted records from the live cache. Pure (no I/O, no locks) so
/// the serialisation logic is testable. Status snapshots are small, so no size
/// guard is applied — every entry is persisted.
fn build_persisted_entries(cache: &GithubStatusCache) -> Vec<PersistedGhStatusEntry> {
    cache
        .iter()
        .map(|(key, entry)| PersistedGhStatusEntry {
            key: key.clone(),
            entry: entry.clone(),
        })
        .collect()
}

/// Load the persisted GitHub-status cache. A missing record, a version
/// mismatch, or a corrupt record all yield `Ok(None)` so a bad record never
/// crashes startup.
pub fn load_persisted_gh_status_cache() -> Result<Option<GithubStatusCache>> {
    let key = er_store::layout::app_key::<PersistedGhStatusFile>()?;
    let parsed = match er_store::layout::store().read(&key)? {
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

/// Persist the GitHub-status cache. Best-effort: failures are logged.
pub fn save_persisted_gh_status_cache(cache: &Arc<Mutex<GithubStatusCache>>) {
    let Ok(key) = er_store::layout::app_key::<PersistedGhStatusFile>() else {
        return;
    };
    let cache_map = cache.lock().ok().map(|g| g.clone()).unwrap_or_default();
    let payload = PersistedGhStatusFile {
        entries: build_persisted_entries(&cache_map),
    };
    if let Err(e) = er_store::layout::store().write(&key, &payload) {
        log::error!("[gh-status-cache] failed to persist GitHub status cache: {e}");
    }
}

/// Drop every entry whose key is not in `keep`. The (owner, repo) comparison is
///
/// case-insensitive: cache keys preserve the casing of the URL a PR was opened
/// with (`tab.remote_repo` is built from the raw `PrRef`), whereas `keep` is
/// derived from `project.remote`, which is always lowercased at registration
/// (`normalize_remote_slug`). GitHub treats owner/repo case-insensitively, so
/// the lowercased pair is the canonical PR identity — without this folding, a PR
/// opened via a mixed-case URL would be evicted on every restart. `keep` MUST
/// therefore contain lowercased (owner, repo) tuples (the PR number is exact).
///
/// Intended for startup pruning: callers build `keep` from each project's saved
/// PRs plus its top-10 recently opened PRs, so entries for deleted or long-idle
/// PRs age out automatically.
pub fn prune_gh_status_cache(map: &mut GithubStatusCache, keep: &HashSet<(String, String, u64)>) {
    map.retain(|(owner, repo, number), _| {
        keep.contains(&(
            owner.to_ascii_lowercase(),
            repo.to_ascii_lowercase(),
            *number,
        ))
    });
}

/// True only when `last_updated` parses as a u64 epoch-seconds string AND is
///
/// less than `ttl_secs` old relative to `now_secs`. Fails open — `None`,
/// non-numeric, or any other unparseable value returns `false` (= "stale, go
/// fetch"), never panics, never silently treats unknown freshness as fresh.
///
/// `now_secs.saturating_sub(parsed)` means a `last_updated` that is in the
/// future (clock skew) reads as age 0, i.e. "fresh" — both sides come from
/// `SystemTime::now()` on the same machine, so this is intentionally
/// permissive rather than a correctness gap worth guarding against here.
pub fn status_is_fresh(last_updated: Option<&str>, now_secs: u64, ttl_secs: u64) -> bool {
    let Some(raw) = last_updated else {
        return false;
    };
    let Ok(parsed) = raw.parse::<u64>() else {
        return false;
    };
    // `er_core::clock` reads a pre-epoch clock as 0. Age 0 would call every
    // stored `last_updated` fresh and skip the fetch, so no clock means stale.
    if now_secs == 0 {
        return false;
    }
    now_secs.saturating_sub(parsed) < ttl_secs
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_snapshot(owner: &str, repo: &str, number: u64) -> GithubStatusRecord {
        GithubStatusRecord {
            owner: owner.to_string(),
            repo: repo.to_string(),
            number,
            url: format!("https://github.com/{owner}/{repo}/pull/{number}"),
            state: "OPEN".to_string(),
            is_draft: false,
            title: format!("PR #{number}"),
            body: "## Summary\ntest PR".to_string(),
            body_gaps: Vec::new(),
            failed_checks: Vec::new(),
            author: "alice".to_string(),
            head_ref: "feature-branch".to_string(),
            base_ref: "main".to_string(),
            review_decision: Some("REVIEW_REQUIRED".to_string()),
            mergeable: Some("MERGEABLE".to_string()),
            labels: vec!["bug".to_string(), "priority".to_string()],
            checks: vec![
                crate::app_records::sidebar::CheckSummary {
                    name: "ci/build".to_string(),
                    status: "COMPLETED".to_string(),
                    conclusion: "SUCCESS".to_string(),
                    url: Some("https://ci.example.com/build/1".to_string()),
                    started_at: Some("2024-01-02T10:00:00Z".to_string()),
                    completed_at: Some("2024-01-02T10:01:52Z".to_string()),
                    duration_secs: Some(112),
                    description: None,
                },
                crate::app_records::sidebar::CheckSummary {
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
            recent_comments: vec![crate::app_records::sidebar::GhCommentSummary {
                author: "bob".to_string(),
                body: "LGTM".to_string(),
                created_at: "2024-01-02T10:00:00Z".to_string(),
                url: "https://github.com/comment/1".to_string(),
            }],
            recent_reviews: vec![crate::app_records::sidebar::GhReviewSummary {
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
    fn a_record_stored_before_body_gaps_and_failed_checks_still_loads() {
        let mut value = serde_json::to_value(make_snapshot("acme", "widgets", 7)).unwrap();
        let fields = value.as_object_mut().unwrap();
        assert!(fields.remove("body_gaps").is_some());
        assert!(fields.remove("failed_checks").is_some());
        let loaded: GithubStatusRecord = serde_json::from_value(value).unwrap();
        assert!(loaded.body_gaps.is_empty());
        assert!(loaded.failed_checks.is_empty());
    }

    #[test]
    fn status_entry_without_review_commit_loads() {
        let tmp = tempfile::tempdir().unwrap();
        er_engine::storage::with_test_storage_root(tmp.path(), || {
            let mut entry = serde_json::to_value(make_snapshot("acme", "widgets", 7)).unwrap();
            entry["reviewers"] = serde_json::json!([
                {"reviewer": "bob", "is_team": false, "requested": false, "state": "APPROVED"}
            ]);
            let file = serde_json::json!({
                "kind": "gh-status-cache", "version": 2, "diff_hash": null,
                "producer": "host", "written_at": "2026-01-01T00:00:00Z",
                "payload": {"entries": [{"key": ["acme", "widgets", 7], "entry": entry}]}
            });
            let path = er_engine::store_registry::app_path::<PersistedGhStatusFile>()
                .expect("record path");
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, file.to_string()).unwrap();

            let loaded = load_persisted_gh_status_cache()
                .expect("load")
                .expect("an old cache loads");
            let reviewer = &loaded[&("acme".to_string(), "widgets".to_string(), 7)].reviewers[0];
            assert_eq!(reviewer.state.as_deref(), Some("APPROVED"));
            assert_eq!(reviewer.commit_oid, None);
        });
    }

    #[test]
    fn a_review_commit_survives_the_cache_and_an_absent_one_is_not_written() {
        let mut record = make_snapshot("acme", "widgets", 7);
        record.reviewers = vec![
            crate::app_records::sidebar::GhReviewerSummary {
                reviewer: "bob".into(),
                is_team: false,
                requested: false,
                state: Some("APPROVED".into()),
                commit_oid: Some("abc1234".into()),
            },
            crate::app_records::sidebar::GhReviewerSummary {
                reviewer: "carol".into(),
                is_team: false,
                requested: true,
                state: None,
                commit_oid: None,
            },
        ];
        let value = serde_json::to_value(&record).unwrap();
        assert_eq!(value["reviewers"][0]["commit_oid"], "abc1234");
        assert!(value["reviewers"][1].get("commit_oid").is_none());
        let loaded: GithubStatusRecord = serde_json::from_value(value).unwrap();
        assert_eq!(loaded.reviewers[0].commit_oid.as_deref(), Some("abc1234"));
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
        let tmp = tempfile::tempdir().unwrap();
        er_engine::storage::with_test_storage_root(tmp.path(), || {
            let mut cache: GithubStatusCache = HashMap::new();
            cache.insert(
                ("myorg".to_string(), "myrepo".to_string(), 42),
                make_snapshot("myorg", "myrepo", 42),
            );
            cache.insert(
                ("otherorg".to_string(), "otherrepo".to_string(), 7),
                make_snapshot("otherorg", "otherrepo", 7),
            );
            save_persisted_gh_status_cache(&Arc::new(Mutex::new(cache)));

            let loaded = load_persisted_gh_status_cache()
                .expect("load")
                .expect("a written cache");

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
        });
    }

    fn write_raw_envelope(version: u32) {
        let path =
            er_engine::store_registry::app_path::<PersistedGhStatusFile>().expect("record path");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(
            path,
            format!(
                r#"{{"kind":"gh-status-cache","version":{version},"diff_hash":null,"producer":"host","written_at":"2026-01-01T00:00:00Z","payload":{{"entries":[]}}}}"#
            ),
        )
        .unwrap();
    }

    #[test]
    fn schema_mismatch_returns_none() {
        let tmp = tempfile::tempdir().unwrap();
        er_engine::storage::with_test_storage_root(tmp.path(), || {
            write_raw_envelope(2 + 99);
            assert!(load_persisted_gh_status_cache().expect("load").is_none());
        });
    }

    #[test]
    fn a_version_one_cache_file_is_dropped() {
        let tmp = tempfile::tempdir().unwrap();
        er_engine::storage::with_test_storage_root(tmp.path(), || {
            write_raw_envelope(1);
            assert!(load_persisted_gh_status_cache().expect("load").is_none());
        });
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
        // Cache keys preserve the casing of the URL a PR was opened with
        // (`tab.remote_repo` is built from the raw `PrRef`), so a mixed-case slug
        // lands a mixed-case key in the cache.
        let mut map: GithubStatusCache = HashMap::new();
        let mixed = ("MyOrg".to_string(), "MyRepo".to_string(), 5);
        let other = ("OtherOrg".to_string(), "OtherRepo".to_string(), 9);
        map.insert(mixed.clone(), make_snapshot("MyOrg", "MyRepo", 5));
        map.insert(other.clone(), make_snapshot("OtherOrg", "OtherRepo", 9));

        // The keep-set comes from `project.remote`, always lowercased at
        // registration (`normalize_remote_slug`). Only PR #5 is kept.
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
        // The ISO-string shape from the (unrepresentative) test fixture above —
        // confirms a format mismatch fails open rather than panicking.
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
    fn status_is_fresh_zero_now_from_a_pre_epoch_clock_is_stale() {
        assert!(!status_is_fresh(Some("0"), 0, 90));
        assert!(!status_is_fresh(Some("1750000000"), 0, 90));
    }

    #[test]
    fn status_is_fresh_max_now_sentinel_is_stale() {
        // a clock fault can hand the gate u64::MAX. A real
        // stored `last_updated` must then read as maximally-old (fail open →
        // fetch), never as fresh — the opposite of the old `unwrap_or(0)`.
        assert!(!status_is_fresh(Some("1750000000"), u64::MAX, 90));
    }
}
