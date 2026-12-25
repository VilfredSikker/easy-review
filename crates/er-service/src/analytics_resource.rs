use er_core::dispositions::{DispositionKind, FindingDispositions};
use er_core::review::ErReview;
use er_core::review_flow::FlowDepth;
use er_core::review_rounds::ReviewRounds;
use er_core::review_rounds::RoundKind;
use er_protocol as wire;
use er_store::layout::{artifact_fingerprint, FileFingerprint};
use er_store::{Artifact, ArtifactKey, ArtifactStore, Scope, Slug};

use crate::analytics::{Flow, RepoMetrics};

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
    let metrics = crate::analytics::repo_metrics(store, &scopes_of(store, &repo), since);
    wire_analytics(metrics)
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AnalyticsMark {
    hour: Option<u64>,
    buckets: Vec<(Scope, [Option<FileFingerprint>; 3])>,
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

fn wire_analytics(metrics: RepoMetrics) -> wire::RepoAnalytics {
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
