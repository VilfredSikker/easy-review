use super::*;
use crate::github_posts::sync::parse_iso8601_secs;
use er_core::dispositions::{DispositionKind, FindingDisposition, FindingDispositions};
use er_core::identity::no_repeat_key;
use er_core::review::{Confidence, RiskLevel};
use er_core::review_flow::FlowDepth;
use er_core::review_rounds::{PendingRound, ReviewRound, ReviewRounds, RoundKind};
use er_store::{ArtifactKey, ArtifactStore, Scope, Slug};
use tempfile::TempDir;

fn temp_store() -> (TempDir, ArtifactStore) {
    let root = tempfile::tempdir().unwrap();
    let store = ArtifactStore::new(root.path());
    (root, store)
}

fn pr(number: u64) -> Scope {
    Scope::Pr {
        repo: Slug::new("owner-repo").unwrap(),
        number,
    }
}

fn round(
    n: u32,
    depth: FlowDepth,
    kind: RoundKind,
    diff_hash: &str,
    finished_at: &str,
    raised: &[&str],
) -> ReviewRound {
    ReviewRound {
        n,
        kind,
        depth,
        diff_hash: diff_hash.to_string(),
        finished_at: finished_at.to_string(),
        raised: raised.iter().map(|key| (*key).to_string()).collect(),
        ..ReviewRound::default()
    }
}

fn decided(
    key: &str,
    kind: DispositionKind,
    category: &str,
    diff_hash: &str,
    recorded_at: &str,
) -> FindingDisposition {
    FindingDisposition {
        key: key.to_string(),
        repeat_key: String::new(),
        finding_id: String::new(),
        file: "src/a.rs".to_string(),
        line_start: Some(1),
        title: String::new(),
        lens: String::new(),
        raised_by: Vec::new(),
        category: category.to_string(),
        severity: RiskLevel::Info,
        confidence: Confidence::Tentative,
        outside_diff: false,
        pre_existing: false,
        kind,
        reason: None,
        finding_kept: kind.keeps_finding(),
        diff_hash: diff_hash.to_string(),
        recorded_at: recorded_at.to_string(),
    }
}

fn write_bucket(
    store: &ArtifactStore,
    scope: &Scope,
    rounds: ReviewRounds,
    dispositions: Vec<FindingDisposition>,
) {
    let rounds_key = ArtifactKey::<ReviewRounds>::new(scope.clone(), ()).unwrap();
    store.write(&rounds_key, &rounds).unwrap();
    let dispositions_key = ArtifactKey::<FindingDispositions>::new(scope.clone(), ()).unwrap();
    store
        .write(&dispositions_key, &FindingDispositions { dispositions })
        .unwrap();
}

fn depths(rows: &[(FlowDepth, u64)]) -> Vec<DepthReviewCount> {
    rows.iter()
        .map(|&(depth, reviews)| DepthReviewCount { depth, reviews })
        .collect()
}

fn pure_bucket_of(rounds: ReviewRounds) -> Bucket {
    Bucket {
        rounds,
        dispositions: FindingDispositions::default(),
        categories: BTreeMap::new(),
        paths: BTreeMap::new(),
        pr: None,
        unreadable: false,
    }
}

fn bucket_with(
    store: &ArtifactStore,
    scope: &Scope,
    rounds: Vec<ReviewRound>,
    dispositions: Vec<FindingDisposition>,
) {
    write_bucket(
        store,
        scope,
        ReviewRounds {
            rounds,
            ..ReviewRounds::default()
        },
        dispositions,
    );
}

fn pure_bucket(rounds: Vec<ReviewRound>, dispositions: Vec<FindingDisposition>) -> Bucket {
    Bucket {
        rounds: ReviewRounds {
            rounds,
            ..ReviewRounds::default()
        },
        dispositions: FindingDispositions { dispositions },
        categories: BTreeMap::new(),
        paths: BTreeMap::new(),
        pr: None,
        unreadable: false,
    }
}

#[test]
fn a_key_raised_before_a_push_is_timed_from_the_raising_round() {
    let (_root, store) = temp_store();
    let scope = pr(1);
    bucket_with(
        &store,
        &scope,
        vec![
            round(
                1,
                FlowDepth::Quick,
                RoundKind::Full,
                "h1",
                "2026-01-01T00:00:00Z",
                &["k1"],
            ),
            round(
                2,
                FlowDepth::Standard,
                RoundKind::ChangesOnly,
                "h2",
                "2026-01-01T01:00:00Z",
                &[],
            ),
        ],
        vec![decided(
            "k1",
            DispositionKind::Wrong,
            "correctness",
            "h2",
            "2026-01-01T00:15:00Z",
        )],
    );

    let metrics = repo_metrics(&store, &[scope], None);

    assert_eq!(
        metrics.reviews_by_depth,
        depths(&[(FlowDepth::Quick, 1), (FlowDepth::Standard, 1)])
    );
    assert_eq!(metrics.findings.dismissed_wrong, 1);
    assert_eq!(metrics.time_to_decide.timed, 1);
    assert_eq!(metrics.time_to_decide.not_timed, 0);
    assert_eq!(metrics.time_to_decide.median_ms, Some(900_000));
    assert_eq!(metrics.time_to_decide.p90_ms, Some(900_000));
    assert_eq!(
        metrics.dismissed_by_category,
        vec![CategoryDismissals {
            category: "correctness".to_string(),
            dismissed: 1,
            decided: 1,
        }]
    );
}

#[test]
fn the_diff_hash_fallback_times_a_key_no_round_raised() {
    let (_root, store) = temp_store();
    let scope = pr(1);
    bucket_with(
        &store,
        &scope,
        vec![
            round(
                1,
                FlowDepth::Standard,
                RoundKind::Full,
                "h1",
                "2026-01-01T00:00:00Z",
                &["other"],
            ),
            round(
                2,
                FlowDepth::Standard,
                RoundKind::Full,
                "h2",
                "2026-01-01T00:10:00Z",
                &[],
            ),
        ],
        vec![decided(
            "k1",
            DispositionKind::Intentional,
            "style",
            "h2",
            "2026-01-01T00:20:00Z",
        )],
    );

    let metrics = repo_metrics(&store, &[scope], None);

    assert_eq!(metrics.findings.dismissed_intentional, 1);
    assert_eq!(metrics.time_to_decide.timed, 1);
    assert_eq!(metrics.time_to_decide.not_timed, 0);
    assert_eq!(metrics.time_to_decide.median_ms, Some(600_000));
    assert_eq!(metrics.time_to_decide.p90_ms, Some(600_000));
    assert_eq!(
        metrics.dismissed_by_category,
        vec![CategoryDismissals {
            category: "style".to_string(),
            dismissed: 1,
            decided: 1,
        }]
    );
}

#[test]
fn a_key_with_no_round_is_not_timed() {
    let (_root, store) = temp_store();
    let scope = pr(1);
    bucket_with(
        &store,
        &scope,
        Vec::new(),
        vec![decided(
            "k1",
            DispositionKind::Wrong,
            "correctness",
            "h1",
            "2026-01-01T00:20:00Z",
        )],
    );

    let metrics = repo_metrics(&store, &[scope], None);

    assert_eq!(
        metrics.time_to_decide,
        TimeToDecide {
            timed: 0,
            not_timed: 1,
            median_ms: None,
            p90_ms: None,
        }
    );
    assert_eq!(metrics.findings.dismissed_wrong, 1);
    assert!(metrics.reviews_by_flow.is_empty());
}

#[test]
fn a_key_with_no_matching_round_is_not_timed() {
    let (_root, store) = temp_store();
    let scope = pr(1);
    bucket_with(
        &store,
        &scope,
        vec![round(
            1,
            FlowDepth::Standard,
            RoundKind::Full,
            "h1",
            "2026-01-01T00:00:00Z",
            &["other"],
        )],
        vec![decided(
            "k1",
            DispositionKind::Wrong,
            "correctness",
            "h2",
            "2026-01-01T00:05:00Z",
        )],
    );

    let metrics = repo_metrics(&store, &[scope], None);

    assert_eq!(
        metrics.time_to_decide,
        TimeToDecide {
            timed: 0,
            not_timed: 1,
            median_ms: None,
            p90_ms: None,
        }
    );
}

#[test]
fn the_latest_disposition_decides_and_the_earliest_recorded_at_ends_the_time() {
    let (_root, store) = temp_store();
    let scope = pr(1);
    bucket_with(
        &store,
        &scope,
        vec![round(
            1,
            FlowDepth::Standard,
            RoundKind::Full,
            "h1",
            "2026-01-01T00:00:00Z",
            &["k1"],
        )],
        vec![
            decided(
                "k1",
                DispositionKind::Wrong,
                "correctness",
                "h1",
                "2026-01-01T00:05:00Z",
            ),
            decided(
                "k1",
                DispositionKind::Fixed,
                "correctness",
                "h1",
                "2026-01-01T00:10:00Z",
            ),
        ],
    );

    let metrics = repo_metrics(&store, &[scope], None);

    assert_eq!(metrics.findings.kept, 1);
    assert_eq!(metrics.findings.dismissed_wrong, 0);
    assert_eq!(metrics.findings.decided(), 1);
    assert_eq!(metrics.time_to_decide.timed, 1);
    assert_eq!(metrics.time_to_decide.median_ms, Some(300_000));
    assert_eq!(metrics.time_to_decide.p90_ms, Some(300_000));
    assert!(metrics.dismissed_by_category.is_empty());
}

#[test]
fn the_newer_disposition_wins_even_when_it_comes_first_in_the_file() {
    let (_root, store) = temp_store();
    let scope = pr(1);
    bucket_with(
        &store,
        &scope,
        vec![round(
            1,
            FlowDepth::Standard,
            RoundKind::Full,
            "h1",
            "2026-01-01T00:00:00Z",
            &["k1"],
        )],
        vec![
            decided(
                "k1",
                DispositionKind::Fixed,
                "correctness",
                "h1",
                "2026-01-01T00:10:00Z",
            ),
            decided(
                "k1",
                DispositionKind::Wrong,
                "correctness",
                "h1",
                "2026-01-01T00:05:00Z",
            ),
        ],
    );

    let metrics = repo_metrics(&store, &[scope], None);

    assert_eq!(metrics.findings.kept, 1);
    assert_eq!(metrics.findings.dismissed_wrong, 0);
    assert_eq!(metrics.findings.decided(), 1);
    assert_eq!(metrics.time_to_decide.timed, 1);
    assert_eq!(metrics.time_to_decide.median_ms, Some(300_000));
    assert_eq!(metrics.time_to_decide.p90_ms, Some(300_000));
    assert!(metrics.dismissed_by_category.is_empty());
}

#[test]
fn unparseable_times_are_not_timed() {
    let (_root, store) = temp_store();
    let scope = pr(1);
    bucket_with(
        &store,
        &scope,
        vec![
            round(
                1,
                FlowDepth::Standard,
                RoundKind::Full,
                "h1",
                "2026-01-01T00:00:00Z",
                &["k1", "k2"],
            ),
            round(
                2,
                FlowDepth::Standard,
                RoundKind::Full,
                "h2",
                "not-a-time",
                &["k3"],
            ),
        ],
        vec![
            decided(
                "k1",
                DispositionKind::Wrong,
                "correctness",
                "h1",
                "whenever",
            ),
            decided(
                "k2",
                DispositionKind::Wrong,
                "correctness",
                "h1",
                "2026-01-01T00:05:00Z",
            ),
            decided(
                "k3",
                DispositionKind::Wrong,
                "correctness",
                "h2",
                "2026-01-01T00:10:00Z",
            ),
        ],
    );

    let metrics = repo_metrics(&store, &[scope], None);

    assert_eq!(metrics.findings.dismissed_wrong, 3);
    assert_eq!(metrics.time_to_decide.timed, 1);
    assert_eq!(metrics.time_to_decide.not_timed, 2);
    assert_eq!(metrics.time_to_decide.median_ms, Some(300_000));
    assert_eq!(metrics.time_to_decide.p90_ms, Some(300_000));
}

#[test]
fn a_negative_span_is_not_timed() {
    let (_root, store) = temp_store();
    let scope = pr(1);
    bucket_with(
        &store,
        &scope,
        vec![round(
            1,
            FlowDepth::Standard,
            RoundKind::Full,
            "h1",
            "2026-01-01T00:10:00Z",
            &["k1"],
        )],
        vec![decided(
            "k1",
            DispositionKind::Wrong,
            "correctness",
            "h1",
            "2026-01-01T00:00:00Z",
        )],
    );

    let metrics = repo_metrics(&store, &[scope], None);

    assert_eq!(
        metrics.time_to_decide,
        TimeToDecide {
            timed: 0,
            not_timed: 1,
            median_ms: None,
            p90_ms: None,
        }
    );
}

#[test]
fn median_and_p90_come_from_the_timed_findings() {
    let (_root, store) = temp_store();
    let scope = pr(1);
    let mut first = round(
        1,
        FlowDepth::Standard,
        RoundKind::Full,
        "h1",
        "2026-01-01T00:00:00Z",
        &[],
    );
    first.raised = (1..=10).map(|i| format!("k{i}")).collect();
    let dispositions = (1..=10)
        .map(|i| {
            decided(
                &format!("k{i}"),
                DispositionKind::Wrong,
                "correctness",
                "h1",
                &format!("2026-01-01T00:00:{i:02}Z"),
            )
        })
        .collect();
    bucket_with(&store, &scope, vec![first], dispositions);

    let metrics = repo_metrics(&store, &[scope], None);

    assert_eq!(metrics.time_to_decide.timed, 10);
    assert_eq!(metrics.time_to_decide.not_timed, 0);
    assert_eq!(metrics.time_to_decide.median_ms, Some(5_500));
    assert_eq!(metrics.time_to_decide.p90_ms, Some(9_000));
}

#[test]
fn median_of_an_odd_count_is_the_middle_timed_finding() {
    let (_root, store) = temp_store();
    let scope = pr(1);
    let mut first = round(
        1,
        FlowDepth::Standard,
        RoundKind::Full,
        "h1",
        "2026-01-01T00:00:00Z",
        &[],
    );
    first.raised = ["k1", "k2", "k3"].into_iter().map(str::to_string).collect();
    let dispositions = ["01", "05", "20"]
        .into_iter()
        .enumerate()
        .map(|(index, seconds)| {
            decided(
                &format!("k{}", index + 1),
                DispositionKind::Wrong,
                "correctness",
                "h1",
                &format!("2026-01-01T00:00:{seconds}Z"),
            )
        })
        .collect();
    bucket_with(&store, &scope, vec![first], dispositions);

    let metrics = repo_metrics(&store, &[scope], None);

    assert_eq!(metrics.time_to_decide.timed, 3);
    assert_eq!(metrics.time_to_decide.not_timed, 0);
    assert_eq!(metrics.time_to_decide.median_ms, Some(5_000));
    assert_eq!(metrics.time_to_decide.p90_ms, Some(20_000));
}

#[test]
fn reviews_group_by_depth_and_flow_and_skip_pending_rounds() {
    let rounds = ReviewRounds {
        rounds: vec![
            round(
                1,
                FlowDepth::Quick,
                RoundKind::Full,
                "h",
                "2026-01-01T00:00:01Z",
                &[],
            ),
            round(
                2,
                FlowDepth::Quick,
                RoundKind::Full,
                "h",
                "2026-01-01T00:00:02Z",
                &[],
            ),
            round(
                3,
                FlowDepth::Quick,
                RoundKind::FullByHand,
                "h",
                "2026-01-01T00:00:03Z",
                &[],
            ),
            round(
                4,
                FlowDepth::Standard,
                RoundKind::Full,
                "h",
                "2026-01-01T00:00:04Z",
                &[],
            ),
            round(
                5,
                FlowDepth::Deep,
                RoundKind::ChangesOnly,
                "h",
                "2026-01-01T00:00:05Z",
                &[],
            ),
            round(6, FlowDepth::Standard, RoundKind::Full, "h", "", &[]),
        ],
        pending: Some(PendingRound {
            kind: RoundKind::Full,
            diff_hash: "h".to_string(),
            started_at: "2026-01-01T00:00:06Z".to_string(),
            ..PendingRound::default()
        }),
        ..ReviewRounds::default()
    };
    let metrics = aggregate(&[pure_bucket_of(rounds)], None);

    assert_eq!(
        metrics.reviews_by_depth,
        depths(&[
            (FlowDepth::Quick, 3),
            (FlowDepth::Standard, 1),
            (FlowDepth::Deep, 1),
        ])
    );
    let flows: Vec<(Flow, u64)> = metrics
        .reviews_by_flow
        .iter()
        .map(|row| (row.flow, row.reviews))
        .collect();
    assert_eq!(flows, vec![(Flow::Default, 4), (Flow::Deep, 1)]);
}

#[test]
fn dismissed_categories_are_ranked_and_capped_at_ten() {
    let mut dispositions = Vec::new();
    let mut key = 0u32;
    let mut push = |category: &str, kind: DispositionKind, count: u32| {
        for _ in 0..count {
            key += 1;
            dispositions.push(decided(
                &format!("k{key}"),
                kind,
                category,
                "h1",
                "2026-01-01T00:00:00Z",
            ));
        }
    };
    push("correctness", DispositionKind::Wrong, 5);
    push("correctness", DispositionKind::Fixed, 2);
    push("security", DispositionKind::Wrong, 4);
    push("style", DispositionKind::Intentional, 3);
    push("docs", DispositionKind::DoesNotMatter, 2);
    push("", DispositionKind::Wrong, 2);
    for category in ["build", "layout", "naming", "other", "perf", "tests", "ux"] {
        push(category, DispositionKind::Wrong, 1);
    }

    let metrics = aggregate(&[pure_bucket(Vec::new(), dispositions)], None);

    assert_eq!(metrics.findings.kept, 2);
    assert_eq!(metrics.findings.dismissed_wrong, 18);
    assert_eq!(metrics.findings.dismissed_intentional, 3);
    assert_eq!(metrics.findings.dismissed_does_not_matter, 2);
    assert_eq!(metrics.findings.dismissed(), 23);
    assert_eq!(metrics.findings.decided(), 25);
    let rows: Vec<(String, u64, u64)> = metrics
        .dismissed_by_category
        .iter()
        .map(|row| (row.category.clone(), row.dismissed, row.decided))
        .collect();
    let expected: Vec<(String, u64, u64)> = [
        ("correctness", 5, 7),
        ("security", 4, 4),
        ("style", 3, 3),
        ("docs", 2, 2),
        ("uncategorised", 2, 2),
        ("build", 1, 1),
        ("layout", 1, 1),
        ("naming", 1, 1),
        ("other", 1, 1),
        ("perf", 1, 1),
    ]
    .into_iter()
    .map(|(category, dismissed, decided)| (category.to_string(), dismissed, decided))
    .collect();
    assert_eq!(rows, expected);
    assert_eq!(metrics.time_to_decide.not_timed, 25);
}

#[test]
fn an_absent_bucket_reads_as_empty() {
    let (_root, store) = temp_store();

    let metrics = repo_metrics(&store, &[pr(1)], None);

    assert_eq!(metrics, RepoMetrics::default());
    assert_eq!(
        read_bucket(&store, &pr(2)),
        Bucket {
            pr: Some(2),
            ..Bucket::default()
        }
    );
}

#[test]
fn a_repo_sums_metrics_across_its_buckets() {
    let (_root, store) = temp_store();
    let first = pr(1);
    bucket_with(
        &store,
        &first,
        vec![round(
            1,
            FlowDepth::Quick,
            RoundKind::Full,
            "h1",
            "2026-01-01T00:00:00Z",
            &["k1"],
        )],
        vec![decided(
            "k1",
            DispositionKind::Wrong,
            "correctness",
            "h1",
            "2026-01-01T00:05:00Z",
        )],
    );
    let second = pr(2);
    bucket_with(
        &store,
        &second,
        vec![round(
            1,
            FlowDepth::Standard,
            RoundKind::ChangesOnly,
            "h2",
            "2026-01-01T00:00:00Z",
            &["k2"],
        )],
        vec![decided(
            "k2",
            DispositionKind::Fixed,
            "security",
            "h2",
            "2026-01-01T00:10:00Z",
        )],
    );

    let metrics = repo_metrics(&store, &[first, second], None);

    assert_eq!(
        metrics.reviews_by_depth,
        depths(&[(FlowDepth::Quick, 1), (FlowDepth::Standard, 1)])
    );
    assert_eq!(metrics.findings.kept, 1);
    assert_eq!(metrics.findings.dismissed_wrong, 1);
    assert_eq!(metrics.time_to_decide.timed, 2);
    assert_eq!(metrics.time_to_decide.median_ms, Some(450_000));
    assert_eq!(metrics.time_to_decide.p90_ms, Some(600_000));
    assert_eq!(
        metrics.dismissed_by_category,
        vec![CategoryDismissals {
            category: "correctness".to_string(),
            dismissed: 1,
            decided: 1,
        }]
    );
}

#[test]
fn an_unreadable_bucket_is_counted_but_the_readable_ones_still_aggregate() {
    let (_root, store) = temp_store();
    let readable = pr(1);
    bucket_with(
        &store,
        &readable,
        vec![round(
            1,
            FlowDepth::Deep,
            RoundKind::Full,
            "h1",
            "2026-01-01T00:00:00Z",
            &["k1"],
        )],
        Vec::new(),
    );
    let broken = pr(2);
    let key = ArtifactKey::<ReviewRounds>::new(broken.clone(), ()).unwrap();
    let path = store.path(&key);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, "{").unwrap();

    let metrics = repo_metrics(&store, &[readable, broken], None);

    assert_eq!(metrics.unreadable_buckets, 1);
    assert_eq!(metrics.reviews_by_depth, depths(&[(FlowDepth::Deep, 1)]));
}

fn raised_by_title(title: &str) -> String {
    no_repeat_key("src/a.rs", title)
}

fn answered(title: &str, kind: DispositionKind, reason: &str) -> FindingDisposition {
    let mut record = decided(title, kind, "", "h1", "2026-01-01T00:10:00Z");
    record.title = title.to_string();
    record.repeat_key = raised_by_title(title);
    record.reason = Some(reason.to_string());
    record
}

#[test]
fn flows_and_kinds_count_raised_findings_once_with_their_decisions() {
    let keys: Vec<String> = ["one", "two", "three"]
        .iter()
        .map(|title| raised_by_title(title))
        .collect();
    let raised: Vec<&str> = keys.iter().map(String::as_str).collect();
    let mut first = round(
        1,
        FlowDepth::Standard,
        RoundKind::Full,
        "h1",
        "2026-01-01T00:05:00Z",
        &raised,
    );
    first.started_at = "2026-01-01T00:00:00Z".to_string();
    let again = round(
        2,
        FlowDepth::Deep,
        RoundKind::ChangesOnly,
        "h2",
        "2026-01-01T02:00:00Z",
        &raised,
    );
    let mut bucket = pure_bucket(
        vec![first, again],
        vec![
            answered("one", DispositionKind::Wrong, "Formatter owns this"),
            answered("two", DispositionKind::Fixed, ""),
        ],
    );
    bucket
        .categories
        .insert(raised_by_title("three"), "tests".to_string());

    let metrics = aggregate(&[bucket], None);

    let default = &metrics.reviews_by_flow[0];
    assert_eq!(
        (default.findings, default.kept, default.dismissed),
        (3, 1, 1)
    );
    assert_eq!(default.median_ms, Some(300_000));
    assert_eq!(default.wall_ms, Some(300_000));
    let deep = &metrics.reviews_by_flow[1];
    assert_eq!((deep.reviews, deep.findings, deep.wall_ms), (1, 0, None));
    assert_eq!(metrics.time_to_decide.timed, 2);
    let kinds: Vec<(&str, u64, u64, u64, Option<&str>)> = metrics
        .by_kind
        .iter()
        .map(|row| {
            (
                row.category.as_str(),
                row.raised,
                row.kept,
                row.dismissed,
                row.top_reason.as_deref(),
            )
        })
        .collect();
    assert_eq!(
        kinds,
        vec![
            ("uncategorised", 2, 1, 1, Some("Formatter owns this")),
            ("tests", 1, 0, 0, None),
        ]
    );
}

#[test]
fn a_window_drops_rounds_and_decisions_before_it() {
    let bucket = pure_bucket(
        vec![round(
            1,
            FlowDepth::Quick,
            RoundKind::Full,
            "h1",
            "2026-01-01T00:00:00Z",
            &["k1"],
        )],
        vec![decided(
            "k1",
            DispositionKind::Wrong,
            "style",
            "h1",
            "2026-01-01T00:01:00Z",
        )],
    );
    let since = parse_iso8601_secs("2026-02-01T00:00:00Z");

    let metrics = aggregate(&[bucket], since);

    assert!(metrics.reviews_by_depth.is_empty());
    assert!(metrics.by_kind.is_empty());
    assert!(metrics.dismissed_by_category.is_empty());
    assert_eq!(metrics.findings, FindingDecisions::default());
}

fn decided_in(key: &str, kind: DispositionKind, file: &str) -> FindingDisposition {
    FindingDisposition {
        file: file.to_string(),
        ..decided(key, kind, "", "h", "2026-03-30T00:05:00Z")
    }
}

fn part_bucket(pr: Option<u64>, raised: &[&str], dispositions: Vec<FindingDisposition>) -> Bucket {
    Bucket {
        pr,
        paths: [("k-review".to_string(), "src/pay/card.rs".to_string())].into(),
        ..pure_bucket(
            vec![round(
                1,
                FlowDepth::Standard,
                RoundKind::Full,
                "h",
                "2026-03-30T00:00:00Z",
                raised,
            )],
            dispositions,
        )
    }
}

fn ledger_parts(path: &str) -> Option<String> {
    ["ledger", "pay"]
        .into_iter()
        .find(|part| path.starts_with(&format!("src/{part}/")))
        .map(str::to_string)
}

#[test]
fn findings_are_counted_per_part_with_the_prs_that_raised_them() {
    let buckets = [
        part_bucket(
            Some(7),
            &["k1", "k2", "k-review", "k-outside"],
            vec![
                decided_in("k1", DispositionKind::Fixed, "src/ledger/post.rs"),
                decided_in("k2", DispositionKind::Wrong, "src/ledger/entry.rs"),
                decided_in("k-outside", DispositionKind::Fixed, "docs/readme.md"),
            ],
        ),
        part_bucket(
            Some(8),
            &["k1"],
            vec![decided_in(
                "k1",
                DispositionKind::Intentional,
                "src/ledger/post.rs",
            )],
        ),
        part_bucket(
            None,
            &["k1"],
            vec![decided_in(
                "k1",
                DispositionKind::Fixed,
                "src/ledger/post.rs",
            )],
        ),
    ];

    let metrics = aggregate_by_part(&buckets, None, &ledger_parts);

    assert_eq!(
        metrics.by_part,
        vec![
            PartStats {
                part: "ledger".to_string(),
                prs: 2,
                findings: 4,
                kept: 2,
                dismissed: 2,
            },
            PartStats {
                part: "pay".to_string(),
                prs: 1,
                findings: 1,
                kept: 0,
                dismissed: 0,
            },
        ]
    );
}

#[test]
fn without_a_map_the_per_part_table_is_empty() {
    let buckets = [part_bucket(
        Some(7),
        &["k1"],
        vec![decided_in(
            "k1",
            DispositionKind::Fixed,
            "src/ledger/post.rs",
        )],
    )];

    assert!(aggregate(&buckets, None).by_part.is_empty());
    assert_eq!(aggregate(&buckets, None).findings.kept, 1);
}
