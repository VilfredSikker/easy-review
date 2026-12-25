use er_core::dispositions::FindingDispositions;
use er_core::review_flow::FlowDepth;
use er_core::review_rounds::ReviewRounds;
use er_core::review_rounds::RoundKind;
use er_protocol as wire;
use er_store::layout::{artifact_fingerprint, FileFingerprint};
use er_store::{Artifact, ArtifactKey, ArtifactStore, Scope, Slug};

use crate::analytics::RepoMetrics;

pub fn repo_analytics(store: &ArtifactStore, remote: &str) -> wire::RepoAnalytics {
    let Some(repo) = repo_slug(remote) else {
        return wire::RepoAnalytics::default();
    };
    let scopes = store.pr_scopes(&repo);
    let metrics = crate::analytics::repo_metrics(store, &scopes);
    wire_analytics(metrics)
}

pub type AnalyticsMark = Vec<(Scope, Option<FileFingerprint>, Option<FileFingerprint>)>;

pub fn repo_mark(store: &ArtifactStore, remote: &str) -> AnalyticsMark {
    let Some(repo) = repo_slug(remote) else {
        return AnalyticsMark::new();
    };
    store
        .pr_scopes(&repo)
        .into_iter()
        .map(|scope| {
            let rounds = mark_of::<ReviewRounds>(store, &scope);
            let dispositions = mark_of::<FindingDispositions>(store, &scope);
            (scope, rounds, dispositions)
        })
        .collect()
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
            .map(flow_review)
            .collect(),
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

fn flow_review(row: crate::analytics::FlowReviewCount) -> wire::FlowReviewCount {
    wire::FlowReviewCount {
        depth: review_depth(row.depth),
        kind: round_kind(row.kind),
        reviews: row.reviews,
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
    use er_core::dispositions::{DispositionKind, FindingDisposition, FindingDispositions};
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

    #[test]
    fn a_remote_reads_the_buckets_of_its_repo() {
        let (_root, store) = temp_store();
        let repo = Slug::new(&er_core::slug::repo_storage_slug("acme", "widgets")).unwrap();
        write_bucket(
            &store,
            &Scope::Pr {
                repo: repo.clone(),
                number: 7,
            },
            vec![ReviewRound {
                n: 1,
                kind: RoundKind::ChangesOnly,
                depth: FlowDepth::Standard,
                diff_hash: "h".to_string(),
                finished_at: "2026-01-01T00:00:00Z".to_string(),
                ..ReviewRound::default()
            }],
            vec![FindingDisposition {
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
                recorded_at: "2026-01-01T00:01:00Z".to_string(),
            }],
        );

        let analytics = repo_analytics(&store, "acme/widgets");

        assert_eq!(
            analytics.reviews_by_flow,
            vec![wire::FlowReviewCount {
                depth: wire::ReviewDepth::Standard,
                kind: wire::ReviewRoundKind::ChangesOnly,
                reviews: 1,
            }]
        );
        assert_eq!(analytics.findings.dismissed_does_not_matter, 1);
        assert_eq!(analytics.time_to_decide.timed, 1);
        assert_eq!(
            analytics.dismissed_by_category,
            vec![wire::CategoryDismissals {
                category: "uncategorised".to_string(),
                dismissed: 1,
                decided: 1,
            }]
        );
        assert_eq!(analytics.unreadable_buckets, 0);
    }

    #[test]
    fn a_remote_that_is_not_a_repo_answers_empty() {
        let (_root, store) = temp_store();

        assert_eq!(
            repo_analytics(&store, "not a remote"),
            wire::RepoAnalytics::default()
        );
    }
}
