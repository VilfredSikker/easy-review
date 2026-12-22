use std::collections::BTreeMap;

use er_core::dispositions::{DispositionKind, FindingDisposition, FindingDispositions};
use er_core::review_flow::FlowDepth;
use er_core::review_rounds::{ReviewRound, ReviewRounds, RoundKind};
use er_store::{Artifact, ArtifactKey, ArtifactStore, Loaded, Scope};
use serde::{Deserialize, Serialize};

use crate::github_posts::sync::parse_iso8601_secs;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepoMetrics {
    pub reviews_by_flow: Vec<FlowReviewCount>,
    pub findings: FindingDecisions,
    pub time_to_decide: TimeToDecide,
    pub dismissed_by_category: Vec<CategoryDismissals>,
    pub unreadable_buckets: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FlowReviewCount {
    pub depth: FlowDepth,
    pub kind: RoundKind,
    pub reviews: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FindingDecisions {
    pub kept: u64,
    pub dismissed_wrong: u64,
    pub dismissed_intentional: u64,
    pub dismissed_does_not_matter: u64,
}

impl FindingDecisions {
    pub fn dismissed(&self) -> u64 {
        self.dismissed_wrong + self.dismissed_intentional + self.dismissed_does_not_matter
    }

    pub fn decided(&self) -> u64 {
        self.kept + self.dismissed()
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimeToDecide {
    pub timed: u64,
    pub not_timed: u64,
    pub median_ms: Option<u64>,
    pub p90_ms: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CategoryDismissals {
    pub category: String,
    pub dismissed: u64,
    pub decided: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Bucket {
    pub rounds: ReviewRounds,
    pub dispositions: FindingDispositions,
    pub unreadable: bool,
}

pub fn read_bucket(store: &ArtifactStore, scope: &Scope) -> Bucket {
    let (rounds, rounds_unreadable) = read_artifact(store, scope);
    let (dispositions, dispositions_unreadable) = read_artifact(store, scope);
    Bucket {
        rounds,
        dispositions,
        unreadable: rounds_unreadable || dispositions_unreadable,
    }
}

pub fn repo_metrics(store: &ArtifactStore, scopes: &[Scope]) -> RepoMetrics {
    let buckets: Vec<Bucket> = scopes
        .iter()
        .map(|scope| read_bucket(store, scope))
        .collect();
    aggregate(&buckets)
}

fn read_artifact<T>(store: &ArtifactStore, scope: &Scope) -> (T, bool)
where
    T: Artifact<Slot = ()> + Default,
{
    let Ok(key) = ArtifactKey::<T>::new(scope.clone(), ()) else {
        return (T::default(), true);
    };
    match store.read(&key) {
        Ok(Loaded::Found(stored)) => (stored.value, false),
        Ok(Loaded::Absent) => (T::default(), false),
        Ok(Loaded::Unreadable(_)) | Err(_) => (T::default(), true),
    }
}

pub fn aggregate(buckets: &[Bucket]) -> RepoMetrics {
    let mut metrics = RepoMetrics::default();
    let mut reviews: BTreeMap<(u8, u8), u64> = BTreeMap::new();
    let mut categories: BTreeMap<String, (u64, u64)> = BTreeMap::new();
    let mut timed_ms: Vec<u64> = Vec::new();

    for bucket in buckets {
        if bucket.unreadable {
            metrics.unreadable_buckets += 1;
        }
        for round in &bucket.rounds.rounds {
            if round.finished_at.is_empty() {
                continue;
            }
            let slot = (depth_rank(round.depth), kind_rank(round.kind));
            *reviews.entry(slot).or_default() += 1;
        }
        let mut by_key: BTreeMap<&str, Vec<&FindingDisposition>> = BTreeMap::new();
        for record in &bucket.dispositions.dispositions {
            by_key.entry(record.key.as_str()).or_default().push(record);
        }
        for (key, records) in by_key {
            let Some(latest) = records
                .iter()
                .copied()
                .max_by_key(|record| recorded_rank(record))
            else {
                continue;
            };
            match latest.kind {
                DispositionKind::Fixed => metrics.findings.kept += 1,
                DispositionKind::Wrong => metrics.findings.dismissed_wrong += 1,
                DispositionKind::Intentional => metrics.findings.dismissed_intentional += 1,
                DispositionKind::DoesNotMatter => metrics.findings.dismissed_does_not_matter += 1,
            }
            let category = latest.category.trim();
            let category = if category.is_empty() {
                "uncategorised".to_string()
            } else {
                category.to_string()
            };
            let entry = categories.entry(category).or_default();
            entry.1 += 1;
            if !latest.kind.keeps_finding() {
                entry.0 += 1;
            }
            match decided_after(bucket, key, &records) {
                Some(secs) => timed_ms.push(secs * 1000),
                None => metrics.time_to_decide.not_timed += 1,
            }
        }
    }

    metrics.reviews_by_flow = reviews
        .into_iter()
        .map(|((depth, kind), count)| FlowReviewCount {
            depth: depth_of(depth),
            kind: kind_of(kind),
            reviews: count,
        })
        .collect();
    metrics.time_to_decide.timed = timed_ms.len() as u64;
    if !timed_ms.is_empty() {
        timed_ms.sort_unstable();
        let count = timed_ms.len();
        let median_ms = if count % 2 == 1 {
            timed_ms[count / 2]
        } else {
            u64::midpoint(timed_ms[count / 2 - 1], timed_ms[count / 2])
        };
        let rank = (count * 9).div_ceil(10);
        let index = rank.saturating_sub(1).min(count - 1);
        metrics.time_to_decide.median_ms = Some(median_ms);
        metrics.time_to_decide.p90_ms = Some(timed_ms[index]);
    }
    metrics.dismissed_by_category = top_categories(categories);
    metrics
}

fn top_categories(categories: BTreeMap<String, (u64, u64)>) -> Vec<CategoryDismissals> {
    let mut rows: Vec<CategoryDismissals> = categories
        .into_iter()
        .filter(|(_, (dismissed, _))| *dismissed > 0)
        .map(|(category, (dismissed, decided))| CategoryDismissals {
            category,
            dismissed,
            decided,
        })
        .collect();
    rows.sort_by(|left, right| {
        right
            .dismissed
            .cmp(&left.dismissed)
            .then_with(|| right.decided.cmp(&left.decided))
            .then_with(|| left.category.cmp(&right.category))
    });
    rows.truncate(10);
    rows
}

fn decided_after(bucket: &Bucket, key: &str, records: &[&FindingDisposition]) -> Option<u64> {
    let mut end: Option<u64> = None;
    for record in records {
        let recorded = parse_iso8601_secs(&record.recorded_at)?;
        end = Some(match end {
            Some(current) => current.min(recorded),
            None => recorded,
        });
    }
    let end = end?;
    let first = records
        .iter()
        .copied()
        .min_by_key(|record| recorded_rank(record))?;
    let round = start_round(bucket, key, &first.diff_hash)?;
    let start = parse_iso8601_secs(&round.finished_at)?;
    end.checked_sub(start)
}

fn start_round<'a>(bucket: &'a Bucket, key: &str, diff_hash: &str) -> Option<&'a ReviewRound> {
    let finished = || {
        bucket
            .rounds
            .rounds
            .iter()
            .enumerate()
            .filter(|(_, round)| !round.finished_at.is_empty())
    };
    let raised = finished()
        .filter(|(_, round)| round.raised.contains(key))
        .min_by_key(|(index, round)| (round.n, *index))
        .map(|(_, round)| round);
    if raised.is_some() || diff_hash.is_empty() {
        return raised;
    }
    finished()
        .filter(|(_, round)| round.diff_hash == diff_hash)
        .min_by_key(|(index, round)| (round.n, *index))
        .map(|(_, round)| round)
}

fn recorded_rank(record: &FindingDisposition) -> (bool, u64, &str) {
    let parsed = parse_iso8601_secs(&record.recorded_at);
    (
        parsed.is_some(),
        parsed.unwrap_or(0),
        record.recorded_at.as_str(),
    )
}

const fn depth_rank(depth: FlowDepth) -> u8 {
    match depth {
        FlowDepth::Quick => 0,
        FlowDepth::Standard => 1,
        FlowDepth::Deep => 2,
    }
}

const fn depth_of(rank: u8) -> FlowDepth {
    match rank {
        0 => FlowDepth::Quick,
        1 => FlowDepth::Standard,
        _ => FlowDepth::Deep,
    }
}

const fn kind_rank(kind: RoundKind) -> u8 {
    match kind {
        RoundKind::Full => 0,
        RoundKind::ChangesOnly => 1,
        RoundKind::FullByHand => 2,
    }
}

const fn kind_of(rank: u8) -> RoundKind {
    match rank {
        0 => RoundKind::Full,
        1 => RoundKind::ChangesOnly,
        _ => RoundKind::FullByHand,
    }
}

#[cfg(test)]
mod tests;
