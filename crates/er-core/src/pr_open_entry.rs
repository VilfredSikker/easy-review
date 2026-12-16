use std::collections::HashMap;

use crate::commit::CommitInfo;
use crate::pr_overview::PrOverviewData;

#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct PrOpenCacheKey {
    pub project_id: String,
    pub repo_root: String,
    pub pr_number: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PrOpenFreshness {
    pub base_branch: String,
    pub head_branch: String,
    pub head_oid: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct PrOpenCacheEntry {
    pub freshness: PrOpenFreshness,
    pub raw_diff: String,
    pub pr_data: Option<PrOverviewData>,
    pub pr_commits: Option<Vec<CommitInfo>>,
    #[serde(default)]
    pub last_touched: u64,
}

pub const PR_COMMIT_CACHE_LIMIT: usize = 250;

pub fn pr_open_clock() -> u64 {
    static CLOCK: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    CLOCK.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

pub const MAX_PR_OPEN_CACHE_ENTRIES: usize = 32;

pub fn evict_lru(map: &mut HashMap<PrOpenCacheKey, PrOpenCacheEntry>) {
    if map.len() <= MAX_PR_OPEN_CACHE_ENTRIES {
        return;
    }
    let evict_key = map
        .iter()
        .min_by_key(|(_, e)| e.last_touched)
        .map(|(k, _)| k.clone());
    if let Some(key) = evict_key {
        map.remove(&key);
    }
}

pub fn remember_pr_open_entry(
    map: &mut HashMap<PrOpenCacheKey, PrOpenCacheEntry>,
    key: PrOpenCacheKey,
    freshness: PrOpenFreshness,
    raw_diff: String,
    pr_data: Option<PrOverviewData>,
    pr_commits: Option<Vec<CommitInfo>>,
) {
    let pr_data = pr_data.or_else(|| {
        map.get(&key)
            .filter(|e| e.freshness == freshness)
            .and_then(|e| e.pr_data.clone())
    });
    let pr_commits = pr_commits.or_else(|| {
        map.get(&key)
            .filter(|e| e.freshness == freshness)
            .and_then(|e| e.pr_commits.clone())
    });
    map.insert(
        key,
        PrOpenCacheEntry {
            freshness,
            raw_diff,
            pr_data,
            pr_commits,
            last_touched: pr_open_clock(),
        },
    );
    evict_lru(map);
}
