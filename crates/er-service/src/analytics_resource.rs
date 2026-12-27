use std::collections::BTreeMap;

use er_core::arch::{self, ArchFacts};
use er_core::dispositions::{DispositionKind, FindingDispositions};
use er_core::review::ErReview;
use er_core::review_flow::FlowDepth;
use er_core::review_rounds::ReviewRounds;
use er_core::review_rounds::RoundKind;
use er_protocol as wire;
use er_store::kinds::activity::load_journal;
use er_store::kinds::arch_map::load_arch_map;
use er_store::layout::{artifact_fingerprint, FileFingerprint};
use er_store::{Artifact, ArtifactKey, ArtifactStore, Scope, Slug};

use crate::analytics::memory_helping::{memory_helping, MemoryHelping};
use crate::analytics::{Flow, PartStats, RepoMetrics};
use crate::repo_marks::{repo_files_mark, RepoFilesMark};

const SECS_PER_DAY: u64 = 86_400;

pub fn repo_analytics(
    store: &ArtifactStore,
    remote: &str,
    window_days: Option<u32>,
    now_secs: u64,
) -> wire::RepoAnalytics {
    let Some(repo) = repo_slug(remote) else {
        return wire::RepoAnalytics::default();
    };
    let since = window_days.map(|days| now_secs.saturating_sub(u64::from(days) * SECS_PER_DAY));
    let slug = er_github::RepoSlug::parse(remote);
    let facts = slug
        .as_ref()
        .and_then(|slug| load_arch_map(&slug.owner, &slug.repo, store))
        .and_then(|cache| cache.latest().cloned())
        .and_then(|run| ArchFacts::parse(&run.map).ok());
    let owner = |path: &str| {
        facts
            .as_ref()
            .and_then(|facts| facts.owner_of(path))
            .map(str::to_string)
    };
    let metrics =
        crate::analytics::repo_metrics_by_part(store, &scopes_of(store, &repo), since, &owner);
    let helping = slug
        .as_ref()
        .and_then(|slug| load_journal(&slug.owner, &slug.repo, store))
        .map(|journal| memory_helping(&journal, since))
        .unwrap_or_default();
    let labels: BTreeMap<String, String> = facts
        .as_ref()
        .map(|facts| {
            arch::parts(facts)
                .into_iter()
                .map(|part| (part.id, part.name))
                .collect()
        })
        .unwrap_or_default();
    wire_analytics(metrics, helping, &labels)
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AnalyticsMark {
    hour: Option<u64>,
    buckets: Vec<(Scope, [Option<FileFingerprint>; 3])>,
    repo_files: RepoFilesMark,
}

pub fn repo_mark(
    store: &ArtifactStore,
    remote: &str,
    window_days: Option<u32>,
    now_secs: u64,
) -> AnalyticsMark {
    let Some(repo) = repo_slug(remote) else {
        return AnalyticsMark::default();
    };
    let buckets = scopes_of(store, &repo)
        .into_iter()
        .map(|scope| {
            let marks = [
                mark_of::<ReviewRounds>(store, &scope),
                mark_of::<FindingDispositions>(store, &scope),
                mark_of::<ErReview>(store, &scope),
            ];
            (scope, marks)
        })
        .collect();
    AnalyticsMark {
        hour: window_days.map(|_| now_secs / 3600),
        buckets,
        repo_files: repo_files_mark(store, remote),
    }
}

fn scopes_of(store: &ArtifactStore, repo: &Slug) -> Vec<Scope> {
    let mut scopes = store.pr_scopes(repo);
    scopes.extend(store.branch_bucket_scopes(repo));
    scopes
}

fn mark_of<T: Artifact<Slot = ()>>(
    store: &ArtifactStore,
    scope: &Scope,
) -> Option<FileFingerprint> {
    let key = ArtifactKey::<T>::new(scope.clone(), ()).ok()?;
    artifact_fingerprint(store, &key)
}

pub(crate) fn repo_slug(remote: &str) -> Option<Slug> {
    let parsed = er_github::RepoSlug::parse(remote)?;
    let slug = er_core::slug::repo_storage_slug(&parsed.owner, &parsed.repo);
    Slug::new(&slug).ok()
}

fn wire_analytics(
    metrics: RepoMetrics,
    helping: MemoryHelping,
    labels: &BTreeMap<String, String>,
) -> wire::RepoAnalytics {
    wire::RepoAnalytics {
        reviews_by_flow: metrics
            .reviews_by_flow
            .into_iter()
            .map(flow_stats)
            .collect(),
        reviews_by_depth: metrics
            .reviews_by_depth
            .into_iter()
            .map(|row| wire::DepthReviewCount {
                depth: review_depth(row.depth),
                reviews: row.reviews,
            })
            .collect(),
        by_kind: metrics.by_kind.into_iter().map(kind_stats).collect(),
        findings: wire::FindingDecisions {
            kept: metrics.findings.kept,
            dismissed_wrong: metrics.findings.dismissed_wrong,
            dismissed_intentional: metrics.findings.dismissed_intentional,
            dismissed_does_not_matter: metrics.findings.dismissed_does_not_matter,
        },
        time_to_decide: wire::TimeToDecide {
            timed: metrics.time_to_decide.timed,
            not_timed: metrics.time_to_decide.not_timed,
            median_ms: metrics.time_to_decide.median_ms,
            p90_ms: metrics.time_to_decide.p90_ms,
        },
        dismissed_by_category: metrics
            .dismissed_by_category
            .into_iter()
            .map(|row| wire::CategoryDismissals {
                category: row.category,
                dismissed: row.dismissed,
                decided: row.decided,
            })
            .collect(),
        unreadable_buckets: metrics.unreadable_buckets,
        memory_helping: wire::MemoryHelping {
            proposals_kept: helping.proposals_kept,
            proposals_rejected: helping.proposals_rejected,
            reviews_recorded: helping.reviews_recorded,
            reviews_with_memory: helping.reviews_with_memory,
            reviews_with_out_of_date_doc: helping.reviews_with_out_of_date_doc,
        },
        by_part: metrics
            .by_part
            .into_iter()
            .map(|row| part_findings(row, labels))
            .collect(),
    }
}

fn part_findings(row: PartStats, labels: &BTreeMap<String, String>) -> wire::PartFindings {
    wire::PartFindings {
        label: labels
            .get(&row.part)
            .cloned()
            .unwrap_or_else(|| row.part.clone()),
        part: row.part,
        prs: row.prs,
        findings: row.findings,
        kept: row.kept,
        dismissed: row.dismissed,
    }
}

fn flow_stats(row: crate::analytics::FlowStats) -> wire::FlowReviewCount {
    wire::FlowReviewCount {
        flow: match row.flow {
            Flow::Default => wire::AnalyticsFlow::Default,
            Flow::Deep => wire::AnalyticsFlow::Deep,
        },
        reviews: row.reviews,
        findings: row.findings,
        kept: row.kept,
        dismissed: row.dismissed,
        median_ms: row.median_ms,
        wall_ms: row.wall_ms,
    }
}

fn kind_stats(row: crate::analytics::KindStats) -> wire::KindStats {
    wire::KindStats {
        category: row.category,
        raised: row.raised,
        kept: row.kept,
        dismissed: row.dismissed,
        top_reason: row.top_reason,
        top_dismissal: row.top_dismissal.map(disposition),
    }
}

const fn disposition(kind: DispositionKind) -> wire::Disposition {
    match kind {
        DispositionKind::Fixed => wire::Disposition::Fixed,
        DispositionKind::Wrong => wire::Disposition::Wrong,
        DispositionKind::Intentional => wire::Disposition::Intentional,
        DispositionKind::DoesNotMatter => wire::Disposition::DoesNotMatter,
    }
}

pub(crate) const fn review_depth(depth: FlowDepth) -> wire::ReviewDepth {
    match depth {
        FlowDepth::Quick => wire::ReviewDepth::Quick,
        FlowDepth::Standard => wire::ReviewDepth::Standard,
        FlowDepth::Deep => wire::ReviewDepth::Deep,
    }
}

pub(crate) const fn round_kind(kind: RoundKind) -> wire::ReviewRoundKind {
    match kind {
        RoundKind::Full => wire::ReviewRoundKind::Full,
        RoundKind::ChangesOnly => wire::ReviewRoundKind::ChangesOnly,
        RoundKind::FullByHand => wire::ReviewRoundKind::FullByHand,
    }
}

#[cfg(test)]
mod tests {
    use er_core::dispositions::{FindingDisposition, FindingDispositions};
    use er_core::review::{Confidence, RiskLevel};
    use er_core::review_flow::FlowDepth;
    use er_core::review_rounds::{ReviewRound, ReviewRounds, RoundKind};
    use er_store::{ArtifactKey, ArtifactStore, Scope, Slug};
    use tempfile::TempDir;

    use super::*;

    fn temp_store() -> (TempDir, ArtifactStore) {
        let root = tempfile::tempdir().unwrap();
        let store = ArtifactStore::new(root.path());
        (root, store)
    }

    fn write_bucket(
        store: &ArtifactStore,
        scope: &Scope,
        rounds: Vec<ReviewRound>,
        dispositions: Vec<FindingDisposition>,
    ) {
        let rounds_key = ArtifactKey::<ReviewRounds>::new(scope.clone(), ()).unwrap();
        store
            .write(
                &rounds_key,
                &ReviewRounds {
                    rounds,
                    ..ReviewRounds::default()
                },
            )
            .unwrap();
        let dispositions_key = ArtifactKey::<FindingDispositions>::new(scope.clone(), ()).unwrap();
        store
            .write(&dispositions_key, &FindingDispositions { dispositions })
            .unwrap();
    }

    const NOW: &str = "2026-03-31T00:00:00Z";

    fn now() -> u64 {
        crate::github_posts::sync::parse_iso8601_secs(NOW).unwrap()
    }

    fn repo() -> Slug {
        Slug::new(&er_core::slug::repo_storage_slug("northwind", "ledger")).unwrap()
    }

    fn pr_bucket(number: u64) -> Scope {
        Scope::Pr {
            repo: repo(),
            number,
        }
    }

    fn branch_bucket(branch: &str) -> Scope {
        Scope::Branch {
            repo: repo(),
            branch: Slug::new(branch).unwrap(),
            view: er_store::BranchView::Branch,
        }
    }

    fn reviewed(finished_at: &str) -> ReviewRound {
        ReviewRound {
            n: 1,
            kind: RoundKind::ChangesOnly,
            depth: FlowDepth::Standard,
            diff_hash: "h".to_string(),
            started_at: finished_at.to_string(),
            finished_at: finished_at.to_string(),
            raised: ["k".to_string()].into(),
            ..ReviewRound::default()
        }
    }

    fn dismissed(recorded_at: &str) -> FindingDisposition {
        FindingDisposition {
            key: "k".to_string(),
            repeat_key: String::new(),
            finding_id: String::new(),
            file: "src/a.rs".to_string(),
            line_start: Some(1),
            title: String::new(),
            lens: String::new(),
            raised_by: Vec::new(),
            category: String::new(),
            severity: RiskLevel::Info,
            confidence: Confidence::Tentative,
            outside_diff: false,
            pre_existing: false,
            kind: DispositionKind::DoesNotMatter,
            reason: None,
            finding_kept: false,
            diff_hash: "h".to_string(),
            recorded_at: recorded_at.to_string(),
        }
    }

    #[test]
    fn a_remote_reads_the_pr_and_branch_buckets_inside_the_window() {
        let (_root, store) = temp_store();
        for scope in [pr_bucket(7), branch_bucket("feature-a")] {
            write_bucket(
                &store,
                &scope,
                vec![reviewed("2026-03-30T00:00:00Z")],
                vec![dismissed("2026-03-30T00:01:00Z")],
            );
        }
        for scope in [pr_bucket(8), branch_bucket("feature-b")] {
            write_bucket(
                &store,
                &scope,
                vec![reviewed("2026-01-15T00:00:00Z")],
                vec![dismissed("2026-01-15T00:01:00Z")],
            );
        }

        let week = repo_analytics(&store, "northwind/ledger", Some(7), now());
        let quarter = repo_analytics(&store, "northwind/ledger", Some(90), now());
        let ever = repo_analytics(&store, "northwind/ledger", None, now());

        assert_eq!(
            week.reviews_by_depth,
            vec![wire::DepthReviewCount {
                depth: wire::ReviewDepth::Standard,
                reviews: 2,
            }]
        );
        assert_eq!(week.reviews_by_flow[0].flow, wire::AnalyticsFlow::Default);
        assert_eq!(week.reviews_by_flow[0].findings, 2);
        assert_eq!(week.reviews_by_flow[0].dismissed, 2);
        assert_eq!(week.findings.dismissed_does_not_matter, 2);
        assert_eq!(week.time_to_decide.timed, 2);
        assert_eq!(
            week.by_kind,
            vec![wire::KindStats {
                category: "uncategorised".to_string(),
                raised: 2,
                kept: 0,
                dismissed: 2,
                top_reason: None,
                top_dismissal: Some(wire::Disposition::DoesNotMatter),
            }]
        );
        assert_eq!(quarter.reviews_by_depth[0].reviews, 4);
        assert_eq!(quarter.findings.dismissed_does_not_matter, 4);
        assert_eq!(ever, quarter);
        assert_eq!(week.unreadable_buckets, 0);
    }

    const DECLARED: &str = include_str!("../../er-core/src/arch/fixtures/declared.er-arch.json");

    fn raised_in(finished_at: &str, raised: &[&str]) -> ReviewRound {
        ReviewRound {
            raised: raised.iter().map(ToString::to_string).collect(),
            ..reviewed(finished_at)
        }
    }

    fn decided(key: &str, file: &str, kind: DispositionKind) -> FindingDisposition {
        FindingDisposition {
            key: key.to_string(),
            file: file.to_string(),
            kind,
            finding_kept: kind.keeps_finding(),
            ..dismissed("2026-03-30T00:01:00Z")
        }
    }

    fn write_journal(store: &ArtifactStore) {
        use er_core::activity::{
            ActivityArea, ActivityChange, ActivityEntry, ActivityResult, ActivityTrigger, DocRead,
            ReadTally,
        };
        let user = |action: &str| ActivityTrigger::User {
            action: action.to_string(),
        };
        let entry = |area, subjects: &[&str], action: &str, result, at: &str| {
            let mut entry = ActivityEntry::new(
                area,
                ActivityChange::new(
                    "memory_edited",
                    subjects.iter().map(ToString::to_string).collect(),
                ),
                user(action),
                result,
            );
            entry.at = at.to_string();
            entry
        };
        let tally = |run: &str, memory: &[&str], out_of_date: bool, at: &str| {
            let mut tally = ReadTally::new(
                run,
                Some(7),
                "default",
                vec![DocRead::new("doc-ledger", out_of_date)],
                memory.iter().map(ToString::to_string).collect(),
            );
            tally.at = at.to_string();
            tally
        };
        er_store::kinds::repo_txn::with_repo_lock(store, "northwind", "ledger", |txn| {
            for entry in [
                entry(
                    ActivityArea::Memory,
                    &["m1", "m2"],
                    "keep_all_own_memory",
                    ActivityResult::Kept,
                    "2026-03-30T00:00:00Z",
                ),
                entry(
                    ActivityArea::Memory,
                    &["m3"],
                    "reject_memory",
                    ActivityResult::Rejected,
                    "2026-03-30T00:00:00Z",
                ),
                entry(
                    ActivityArea::Knowledge,
                    &["p1", "doc-ledger"],
                    "knowledge",
                    ActivityResult::KeptAfterEdit,
                    "2026-03-30T00:00:00Z",
                ),
                entry(
                    ActivityArea::Memory,
                    &["m4"],
                    "keep_memory",
                    ActivityResult::Kept,
                    "2026-01-15T00:00:00Z",
                ),
            ] {
                txn.journal(entry).unwrap();
            }
            for tally in [
                tally("run-1", &["m1"], false, "2026-03-30T00:00:00Z"),
                tally("run-2", &[], true, "2026-03-30T00:00:00Z"),
                tally("run-3", &["m1"], true, "2026-01-15T00:00:00Z"),
            ] {
                txn.record_reads(tally).unwrap();
            }
            Ok::<_, er_store::StoreError>(())
        })
        .unwrap();
    }

    fn write_part_buckets(store: &ArtifactStore) {
        write_bucket(
            store,
            &pr_bucket(7),
            vec![raised_in("2026-03-30T00:00:00Z", &["k1", "k2", "k3"])],
            vec![
                decided("k1", "src/ledger/post.rs", DispositionKind::Fixed),
                decided("k2", "src/ledger/entry.rs", DispositionKind::Wrong),
                decided("k3", "src/pay/card.rs", DispositionKind::Fixed),
            ],
        );
        write_bucket(
            store,
            &pr_bucket(8),
            vec![raised_in("2026-03-30T00:00:00Z", &["k1"])],
            vec![decided("k1", "src/ledger/post.rs", DispositionKind::Fixed)],
        );
    }

    #[test]
    fn the_journal_tells_whether_memory_is_helping_inside_the_window() {
        let (_root, store) = temp_store();
        write_journal(&store);

        let week = repo_analytics(&store, "northwind/ledger", Some(7), now());
        let ever = repo_analytics(&store, "northwind/ledger", None, now());

        assert_eq!(
            week.memory_helping,
            wire::MemoryHelping {
                proposals_kept: 3,
                proposals_rejected: 1,
                reviews_recorded: 2,
                reviews_with_memory: 1,
                reviews_with_out_of_date_doc: 1,
            }
        );
        assert_eq!(
            ever.memory_helping,
            wire::MemoryHelping {
                proposals_kept: 4,
                proposals_rejected: 1,
                reviews_recorded: 3,
                reviews_with_memory: 2,
                reviews_with_out_of_date_doc: 2,
            }
        );
    }

    #[test]
    fn findings_map_to_the_parts_of_the_stored_map() {
        let (_root, store) = temp_store();
        write_part_buckets(&store);
        let before = repo_mark(&store, "northwind/ledger", None, now());
        crate::arch::import_arch(&store, "northwind/ledger", DECLARED).unwrap();

        assert_ne!(repo_mark(&store, "northwind/ledger", None, now()), before);
        let analytics = repo_analytics(&store, "northwind/ledger", None, now());
        assert_eq!(
            analytics.by_part,
            vec![
                wire::PartFindings {
                    part: "ledger".to_string(),
                    label: "ledger".to_string(),
                    prs: 2,
                    findings: 3,
                    kept: 2,
                    dismissed: 1,
                },
                wire::PartFindings {
                    part: "pay".to_string(),
                    label: "pay".to_string(),
                    prs: 1,
                    findings: 1,
                    kept: 1,
                    dismissed: 0,
                },
            ]
        );
    }

    #[test]
    fn with_no_map_the_per_part_table_is_empty() {
        let (_root, store) = temp_store();
        write_part_buckets(&store);

        let analytics = repo_analytics(&store, "northwind/ledger", None, now());

        assert!(analytics.by_part.is_empty());
        assert_eq!(analytics.findings.kept, 3);
        assert_eq!(analytics.memory_helping, wire::MemoryHelping::default());
    }

    #[test]
    fn a_window_mark_moves_with_the_hour() {
        let (_root, store) = temp_store();
        let mark = |window, secs| repo_mark(&store, "northwind/ledger", window, secs);

        assert_eq!(mark(None, now()), mark(None, now() + 7200));
        assert_ne!(mark(Some(7), now()), mark(Some(7), now() + 7200));
    }

    #[test]
    fn a_remote_that_is_not_a_repo_answers_empty() {
        let (_root, store) = temp_store();

        assert_eq!(
            repo_analytics(&store, "not a remote", None, now()),
            wire::RepoAnalytics::default()
        );
    }
}
