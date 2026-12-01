use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use er_engine::git::CommitInfo;
use er_engine::github::PrOverviewData;

#[derive(Debug, Clone)]
pub struct RemotePrOpenEntry {
    pub base_branch: String,
    pub head_branch: String,
    pub raw_diff: String,
    pub pr_data: Option<PrOverviewData>,
    pub pr_commits: Vec<CommitInfo>,
    pub head_oid: Option<String>,
    pub last_touched: u64,
}

pub type RemotePrOpenCache = Arc<Mutex<HashMap<(String, String, u64), RemotePrOpenEntry>>>;
pub type RemotePrOpenInFlight = Arc<Mutex<std::collections::HashSet<(String, String, u64)>>>;

const REMOTE_PR_OPEN_CACHE_LIMIT: usize = 12;
const MAX_REMOTE_DIFF_BYTES: usize = 20_000_000;

pub fn get_remote_pr_open_entry(
    cache: &RemotePrOpenCache,
    owner: &str,
    repo: &str,
    number: u64,
) -> Option<RemotePrOpenEntry> {
    let mut guard = cache.lock().ok()?;
    let key = (owner.to_string(), repo.to_string(), number);
    let entry = guard.get(&key)?.clone();
    if let Some(e) = guard.get_mut(&key) {
        e.last_touched = now_tick();
    }
    Some(entry)
}

pub fn insert_remote_pr_open_entry(
    cache: &RemotePrOpenCache,
    owner: &str,
    repo: &str,
    number: u64,
    mut entry: RemotePrOpenEntry,
) {
    if entry.raw_diff.len() > MAX_REMOTE_DIFF_BYTES {
        log::warn!(
            "remote_pr_open: skipping oversized diff for {owner}/{repo}#{number} ({} bytes)",
            entry.raw_diff.len()
        );
        return;
    }
    entry.last_touched = now_tick();
    let Ok(mut guard) = cache.lock() else {
        return;
    };
    guard.insert((owner.to_string(), repo.to_string(), number), entry);
    if guard.len() > REMOTE_PR_OPEN_CACHE_LIMIT {
        let lru = guard
            .iter()
            .min_by_key(|(_, e)| e.last_touched)
            .map(|(k, _)| k.clone());
        if let Some(lru) = lru {
            guard.remove(&lru);
        }
    }
}

pub fn claim_remote_pr_open(
    in_flight: &RemotePrOpenInFlight,
    owner: &str,
    repo: &str,
    number: u64,
) -> bool {
    let Ok(mut guard) = in_flight.lock() else {
        return false;
    };
    guard.insert((owner.to_string(), repo.to_string(), number))
}

pub fn wait_for_remote_pr_open(
    in_flight: &RemotePrOpenInFlight,
    owner: &str,
    repo: &str,
    number: u64,
    budget: std::time::Duration,
) -> bool {
    let key = (owner.to_string(), repo.to_string(), number);
    let running = |in_flight: &RemotePrOpenInFlight| {
        in_flight.lock().map(|g| g.contains(&key)).unwrap_or(false)
    };
    if !running(in_flight) {
        return false;
    }
    let deadline = std::time::Instant::now() + budget;
    while running(in_flight) && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    true
}

pub fn release_remote_pr_open(
    in_flight: &RemotePrOpenInFlight,
    owner: &str,
    repo: &str,
    number: u64,
) {
    if let Ok(mut guard) = in_flight.lock() {
        guard.remove(&(owner.to_string(), repo.to_string(), number));
    }
}

fn now_tick() -> u64 {
    static TICK: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    TICK.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(raw: &str) -> RemotePrOpenEntry {
        RemotePrOpenEntry {
            base_branch: "main".to_string(),
            head_branch: "feature".to_string(),
            raw_diff: raw.to_string(),
            pr_data: None,
            pr_commits: Vec::new(),
            head_oid: None,
            last_touched: 0,
        }
    }

    fn cache() -> RemotePrOpenCache {
        Arc::new(Mutex::new(HashMap::new()))
    }

    #[test]
    fn round_trip_get_and_insert() {
        let c = cache();
        assert!(get_remote_pr_open_entry(&c, "o", "r", 1).is_none());
        insert_remote_pr_open_entry(&c, "o", "r", 1, entry("diff"));
        let got = get_remote_pr_open_entry(&c, "o", "r", 1).expect("present");
        assert_eq!(got.raw_diff, "diff");
        assert_eq!(got.base_branch, "main");
    }

    #[test]
    fn lru_evicts_least_recently_touched() {
        let c = cache();
        for i in 0..REMOTE_PR_OPEN_CACHE_LIMIT + 2 {
            insert_remote_pr_open_entry(&c, "o", "r", i as u64, entry(&format!("d{i}")));
        }
        let guard = c.lock().unwrap();
        assert_eq!(guard.len(), REMOTE_PR_OPEN_CACHE_LIMIT);
        assert!(!guard.contains_key(&("o".into(), "r".into(), 0)));
        assert!(!guard.contains_key(&("o".into(), "r".into(), 1)));
        assert!(guard.contains_key(&(
            "o".into(),
            "r".into(),
            REMOTE_PR_OPEN_CACHE_LIMIT as u64 + 1
        )));
    }

    #[test]
    fn oversized_diff_is_skipped() {
        let c = cache();
        let big = "x".repeat(MAX_REMOTE_DIFF_BYTES + 1);
        insert_remote_pr_open_entry(&c, "o", "r", 9, entry(&big));
        assert!(get_remote_pr_open_entry(&c, "o", "r", 9).is_none());
    }

    #[test]
    fn claim_is_exclusive_and_release_clears() {
        let inflight: RemotePrOpenInFlight = Arc::new(Mutex::new(std::collections::HashSet::new()));
        assert!(claim_remote_pr_open(&inflight, "o", "r", 3));
        assert!(!claim_remote_pr_open(&inflight, "o", "r", 3), "dedupes");
        release_remote_pr_open(&inflight, "o", "r", 3);
        assert!(claim_remote_pr_open(&inflight, "o", "r", 3), "released");
    }

    #[test]
    fn wait_returns_at_once_when_nothing_is_in_flight() {
        let inflight: RemotePrOpenInFlight = Arc::new(Mutex::new(Default::default()));
        let t = std::time::Instant::now();
        assert!(!wait_for_remote_pr_open(
            &inflight,
            "o",
            "r",
            3,
            std::time::Duration::from_secs(3)
        ));
        assert!(t.elapsed() < std::time::Duration::from_millis(50));
    }

    #[test]
    fn wait_blocks_until_the_prefetch_releases() {
        let inflight: RemotePrOpenInFlight = Arc::new(Mutex::new(Default::default()));
        assert!(claim_remote_pr_open(&inflight, "o", "r", 3));
        let releaser = Arc::clone(&inflight);
        let handle = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(150));
            release_remote_pr_open(&releaser, "o", "r", 3);
        });
        let t = std::time::Instant::now();
        assert!(wait_for_remote_pr_open(
            &inflight,
            "o",
            "r",
            3,
            std::time::Duration::from_secs(3)
        ));
        let waited = t.elapsed();
        handle.join().unwrap();
        assert!(waited >= std::time::Duration::from_millis(150));
        assert!(waited < std::time::Duration::from_secs(3));
    }

    #[test]
    fn wait_gives_up_after_the_budget() {
        let inflight: RemotePrOpenInFlight = Arc::new(Mutex::new(Default::default()));
        assert!(claim_remote_pr_open(&inflight, "o", "r", 3));
        let t = std::time::Instant::now();
        assert!(wait_for_remote_pr_open(
            &inflight,
            "o",
            "r",
            3,
            std::time::Duration::from_millis(100),
        ));
        let waited = t.elapsed();
        assert!(waited >= std::time::Duration::from_millis(100));
        assert!(waited < std::time::Duration::from_secs(1));
    }
}
