use std::collections::{BTreeMap, BTreeSet};

use er_core::dispositions::{DispositionKind, FindingDisposition, FindingDispositions};
use er_core::identity::no_repeat_key;
use er_core::review::ErReview;
use er_core::review_flow::FlowDepth;
use er_core::review_rounds::{ReviewRound, ReviewRounds};
use er_store::{Artifact, ArtifactKey, ArtifactStore, Loaded, Scope};
use serde::{Deserialize, Serialize};

use crate::github_posts::sync::parse_iso8601_secs;

pub mod memory_helping;

pub type PartOwner<'a> = dyn Fn(&str) -> Option<String> + 'a;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepoMetrics {
    pub reviews_by_flow: Vec<FlowStats>,
    pub reviews_by_depth: Vec<DepthReviewCount>,
    pub by_kind: Vec<KindStats>,
    pub findings: FindingDecisions,
    pub time_to_decide: TimeToDecide,
    pub dismissed_by_category: Vec<CategoryDismissals>,
    pub unreadable_buckets: u64,
    pub by_part: Vec<PartStats>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PartStats {
    pub part: String,
    pub prs: u64,
    pub findings: u64,
    pub kept: u64,
    pub dismissed: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Flow {
    Default,
    Deep,
}

impl Flow {
    const fn of(depth: FlowDepth) -> Self {
        match depth {
            FlowDepth::Quick | FlowDepth::Standard => Self::Default,
            FlowDepth::Deep => Self::Deep,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FlowStats {
    pub flow: Flow,
    pub reviews: u64,
    pub findings: u64,
    pub kept: u64,
    pub dismissed: u64,
    pub median_ms: Option<u64>,
    pub wall_ms: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DepthReviewCount {
    pub depth: FlowDepth,
    pub reviews: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KindStats {
    pub category: String,
    pub raised: u64,
    pub kept: u64,
    pub dismissed: u64,
    pub top_reason: Option<String>,
    pub top_dismissal: Option<DispositionKind>,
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
    pub categories: BTreeMap<String, String>,
    pub paths: BTreeMap<String, String>,
    pub pr: Option<u64>,
    pub unreadable: bool,
}

pub fn read_bucket(store: &ArtifactStore, scope: &Scope) -> Bucket {
    let (rounds, rounds_unreadable) = read_artifact(store, scope);
    let (dispositions, dispositions_unreadable) = read_artifact(store, scope);
    let (review, _) = read_optional::<ErReview>(store, scope);
    let (categories, paths) = review_findings(review);
    Bucket {
        rounds,
        dispositions,
        categories,
        paths,
        pr: match scope {
            Scope::Pr { number, .. } => Some(*number),
            _ => None,
        },
        unreadable: rounds_unreadable || dispositions_unreadable,
    }
}

type FindingMaps = (BTreeMap<String, String>, BTreeMap<String, String>);

fn review_findings(review: Option<ErReview>) -> FindingMaps {
    let mut categories = BTreeMap::new();
    let mut paths = BTreeMap::new();
    for (path, file) in review.into_iter().flat_map(|review| review.files) {
        for finding in file.findings {
            let key = no_repeat_key(&path, &finding.title);
            paths.insert(key.clone(), path.clone());
            categories.insert(key, finding.category);
        }
    }
    (categories, paths)
}

pub fn repo_metrics(store: &ArtifactStore, scopes: &[Scope], since: Option<u64>) -> RepoMetrics {
    repo_metrics_by_part(store, scopes, since, &|_| None)
}

pub fn repo_metrics_by_part(
    store: &ArtifactStore,
    scopes: &[Scope],
    since: Option<u64>,
    owner: &PartOwner<'_>,
) -> RepoMetrics {
    let buckets: Vec<Bucket> = scopes
        .iter()
        .map(|scope| read_bucket(store, scope))
        .collect();
    aggregate_by_part(&buckets, since, owner)
}

fn read_artifact<T>(store: &ArtifactStore, scope: &Scope) -> (T, bool)
where
    T: Artifact<Slot = ()> + Default,
{
    let (value, unreadable) = read_optional(store, scope);
    (value.unwrap_or_default(), unreadable)
}

fn read_optional<T>(store: &ArtifactStore, scope: &Scope) -> (Option<T>, bool)
where
    T: Artifact<Slot = ()>,
{
    let Ok(key) = ArtifactKey::<T>::new(scope.clone(), ()) else {
        return (None, true);
    };
    match store.read(&key) {
        Ok(Loaded::Found(stored)) => (Some(stored.value), false),
        Ok(Loaded::Absent) => (None, false),
        Ok(Loaded::Unreadable(_)) | Err(_) => (None, true),
    }
}

#[derive(Default)]
struct Totals {
    flows: BTreeMap<Flow, FlowTally>,
    depths: BTreeMap<u8, u64>,
    kinds: BTreeMap<String, KindTally>,
    categories: BTreeMap<String, (u64, u64)>,
    timed_ms: Vec<u64>,
    parts: BTreeMap<String, PartTally>,
    part_of: BTreeMap<String, Option<String>>,
}

#[derive(Default)]
struct PartTally {
    prs: BTreeSet<u64>,
    findings: u64,
    kept: u64,
    dismissed: u64,
}

#[derive(Default)]
struct FlowTally {
    reviews: u64,
    findings: u64,
    kept: u64,
    dismissed: u64,
    timed_ms: Vec<u64>,
    wall_ms: Option<u64>,
}

#[derive(Default)]
struct KindTally {
    raised: u64,
    kept: u64,
    dismissed: u64,
    reasons: BTreeMap<String, (u64, String)>,
    dismissals: [u64; 3],
}

type Records<'a> = BTreeMap<String, Vec<&'a FindingDisposition>>;

pub fn aggregate(buckets: &[Bucket], since: Option<u64>) -> RepoMetrics {
    aggregate_by_part(buckets, since, &|_| None)
}

pub fn aggregate_by_part(
    buckets: &[Bucket],
    since: Option<u64>,
    owner: &PartOwner<'_>,
) -> RepoMetrics {
    let mut metrics = RepoMetrics::default();
    let mut totals = Totals::default();
    for bucket in buckets {
        if bucket.unreadable {
            metrics.unreadable_buckets += 1;
        }
        add_decisions(&mut metrics, &mut totals, bucket, since);
        add_rounds(&mut totals, bucket, since, owner);
    }
    finish(metrics, totals)
}

fn within(at: &str, since: Option<u64>) -> bool {
    since.is_none_or(|since| parse_iso8601_secs(at).is_some_and(|at| at >= since))
}

fn latest<'a>(records: &[&'a FindingDisposition]) -> Option<&'a FindingDisposition> {
    records
        .iter()
        .copied()
        .max_by_key(|record| recorded_rank(record))
}

fn repeat_key_of(record: &FindingDisposition) -> String {
    if record.repeat_key.is_empty() {
        no_repeat_key(&record.file, &record.title)
    } else {
        record.repeat_key.clone()
    }
}

fn category_name(category: &str) -> String {
    let category = category.trim();
    if category.is_empty() {
        "uncategorised".to_string()
    } else {
        category.to_string()
    }
}

fn add_decisions(
    metrics: &mut RepoMetrics,
    totals: &mut Totals,
    bucket: &Bucket,
    since: Option<u64>,
) {
    let mut by_key: BTreeMap<&str, Vec<&FindingDisposition>> = BTreeMap::new();
    for record in &bucket.dispositions.dispositions {
        by_key.entry(record.key.as_str()).or_default().push(record);
    }
    for records in by_key.into_values() {
        let Some(latest) = latest(&records) else {
            continue;
        };
        if !within(&latest.recorded_at, since) {
            continue;
        }
        match latest.kind {
            DispositionKind::Fixed => metrics.findings.kept += 1,
            DispositionKind::Wrong => metrics.findings.dismissed_wrong += 1,
            DispositionKind::Intentional => metrics.findings.dismissed_intentional += 1,
            DispositionKind::DoesNotMatter => metrics.findings.dismissed_does_not_matter += 1,
        }
        let entry = totals
            .categories
            .entry(category_name(&latest.category))
            .or_default();
        entry.1 += 1;
        if !latest.kind.keeps_finding() {
            entry.0 += 1;
        }
        match decided_after(bucket, &records) {
            Some(secs) => totals.timed_ms.push(secs * 1000),
            None => metrics.time_to_decide.not_timed += 1,
        }
    }
}

fn add_rounds(totals: &mut Totals, bucket: &Bucket, since: Option<u64>, owner: &PartOwner<'_>) {
    let mut rounds: Vec<&ReviewRound> = bucket
        .rounds
        .rounds
        .iter()
        .filter(|round| !round.finished_at.is_empty() && within(&round.finished_at, since))
        .collect();
    rounds.sort_by_key(|round| round.n);
    let mut by_key: Records = BTreeMap::new();
    let mut by_repeat: Records = BTreeMap::new();
    for record in &bucket.dispositions.dispositions {
        by_key.entry(record.key.clone()).or_default().push(record);
        by_repeat
            .entry(repeat_key_of(record))
            .or_default()
            .push(record);
    }
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    for round in rounds {
        *totals.depths.entry(depth_rank(round.depth)).or_default() += 1;
        let flow = totals.flows.entry(Flow::of(round.depth)).or_default();
        flow.reviews += 1;
        if let Some(wall) = wall_ms(round) {
            flow.wall_ms = Some(flow.wall_ms.unwrap_or(0) + wall);
        }
        for key in &round.raised {
            if !seen.insert(key.as_str()) {
                continue;
            }
            let records = by_repeat.get(key).or_else(|| by_key.get(key));
            let decision = records.and_then(|records| latest(records));
            let category = decision
                .map(|record| record.category.as_str())
                .filter(|category| !category.trim().is_empty())
                .or_else(|| bucket.categories.get(key).map(String::as_str))
                .unwrap_or_default();
            let path = decision
                .map(|record| record.file.as_str())
                .filter(|file| !file.trim().is_empty())
                .or_else(|| bucket.paths.get(key).map(String::as_str));
            let part = path.and_then(|path| {
                totals
                    .part_of
                    .entry(path.to_string())
                    .or_insert_with(|| owner(path))
                    .clone()
            });
            let mut part = part.map(|part| totals.parts.entry(part).or_default());
            let kind = totals.kinds.entry(category_name(category)).or_default();
            flow.findings += 1;
            kind.raised += 1;
            if let Some(part) = part.as_mut() {
                part.findings += 1;
                part.prs.extend(bucket.pr);
            }
            let (Some(records), Some(decision)) = (records, decision) else {
                continue;
            };
            if decision.kind.keeps_finding() {
                flow.kept += 1;
                kind.kept += 1;
                if let Some(part) = part {
                    part.kept += 1;
                }
            } else {
                flow.dismissed += 1;
                kind.dismissed += 1;
                if let Some(part) = part {
                    part.dismissed += 1;
                }
                add_reason(kind, decision);
            }
            if let Some(secs) = decided_after(bucket, records) {
                flow.timed_ms.push(secs * 1000);
            }
        }
    }
}

fn wall_ms(round: &ReviewRound) -> Option<u64> {
    let start = parse_iso8601_secs(&round.started_at)?;
    let end = parse_iso8601_secs(&round.finished_at)?;
    Some(end.checked_sub(start)? * 1000)
}

const DISMISSALS: [DispositionKind; 3] = [
    DispositionKind::Wrong,
    DispositionKind::Intentional,
    DispositionKind::DoesNotMatter,
];

fn add_reason(tally: &mut KindTally, record: &FindingDisposition) {
    if let Some(slot) = DISMISSALS.iter().position(|kind| *kind == record.kind) {
        tally.dismissals[slot] += 1;
    }
    let Some(reason) = record.reason.as_deref().map(str::trim) else {
        return;
    };
    if reason.is_empty() {
        return;
    }
    let entry = tally
        .reasons
        .entry(reason.to_lowercase())
        .or_insert_with(|| (0, reason.to_string()));
    entry.0 += 1;
}

fn finish(mut metrics: RepoMetrics, mut totals: Totals) -> RepoMetrics {
    metrics.reviews_by_flow = totals
        .flows
        .into_iter()
        .map(|(flow, mut tally)| FlowStats {
            flow,
            reviews: tally.reviews,
            findings: tally.findings,
            kept: tally.kept,
            dismissed: tally.dismissed,
            median_ms: median(&mut tally.timed_ms),
            wall_ms: tally.wall_ms,
        })
        .collect();
    metrics.reviews_by_depth = totals
        .depths
        .into_iter()
        .map(|(depth, reviews)| DepthReviewCount {
            depth: depth_of(depth),
            reviews,
        })
        .collect();
    metrics.by_kind = top_kinds(totals.kinds);
    metrics.time_to_decide.timed = totals.timed_ms.len() as u64;
    metrics.time_to_decide.median_ms = median(&mut totals.timed_ms);
    if !totals.timed_ms.is_empty() {
        let count = totals.timed_ms.len();
        let rank = (count * 9).div_ceil(10);
        let index = rank.saturating_sub(1).min(count - 1);
        metrics.time_to_decide.p90_ms = Some(totals.timed_ms[index]);
    }
    metrics.dismissed_by_category = top_categories(totals.categories);
    metrics.by_part = part_rows(totals.parts);
    metrics
}

fn part_rows(parts: BTreeMap<String, PartTally>) -> Vec<PartStats> {
    let mut rows: Vec<PartStats> = parts
        .into_iter()
        .map(|(part, tally)| PartStats {
            part,
            prs: tally.prs.len() as u64,
            findings: tally.findings,
            kept: tally.kept,
            dismissed: tally.dismissed,
        })
        .collect();
    rows.sort_by(|left, right| {
        right
            .findings
            .cmp(&left.findings)
            .then_with(|| left.part.cmp(&right.part))
    });
    rows
}

fn median(values: &mut [u64]) -> Option<u64> {
    values.sort_unstable();
    let count = values.len();
    let upper = *values.get(count / 2)?;
    if count % 2 == 1 {
        return Some(upper);
    }
    Some(u64::midpoint(values[count / 2 - 1], upper))
}

fn top_kinds(kinds: BTreeMap<String, KindTally>) -> Vec<KindStats> {
    let mut rows: Vec<KindStats> = kinds
        .into_iter()
        .map(|(category, tally)| KindStats {
            category,
            raised: tally.raised,
            kept: tally.kept,
            dismissed: tally.dismissed,
            top_reason: tally
                .reasons
                .into_values()
                .max_by(|left, right| left.0.cmp(&right.0).then_with(|| right.1.cmp(&left.1)))
                .map(|(_, reason)| reason),
            top_dismissal: DISMISSALS
                .into_iter()
                .zip(tally.dismissals)
                .rev()
                .max_by_key(|(_, count)| *count)
                .filter(|(_, count)| *count > 0)
                .map(|(kind, _)| kind),
        })
        .collect();
    rows.sort_by(|left, right| {
        right
            .raised
            .cmp(&left.raised)
            .then_with(|| left.category.cmp(&right.category))
    });
    rows.truncate(10);
    rows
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

fn decided_after(bucket: &Bucket, records: &[&FindingDisposition]) -> Option<u64> {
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
    let round = start_round(bucket, first)?;
    let start = parse_iso8601_secs(&round.finished_at)?;
    end.checked_sub(start)
}

fn start_round<'a>(bucket: &'a Bucket, first: &FindingDisposition) -> Option<&'a ReviewRound> {
    let finished = || {
        bucket
            .rounds
            .rounds
            .iter()
            .enumerate()
            .filter(|(_, round)| !round.finished_at.is_empty())
    };
    let repeat = repeat_key_of(first);
    let raised = finished()
        .filter(|(_, round)| round.raised.contains(&repeat) || round.raised.contains(&first.key))
        .min_by_key(|(index, round)| (round.n, *index))
        .map(|(_, round)| round);
    if raised.is_some() || first.diff_hash.is_empty() {
        return raised;
    }
    finished()
        .filter(|(_, round)| round.diff_hash == first.diff_hash)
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

#[cfg(test)]
mod tests;
