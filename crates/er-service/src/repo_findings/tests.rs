use er_core::dispositions::{from_finding, Answer, DispositionKind, FindingDispositions, Stamp};
use er_core::review::{ErReview, Finding};
use er_store::{ArtifactKey, ArtifactStore, Scope, Slug};
use serde_json::{json, Value};

use super::*;

const REMOTE: &str = "northwind/ledger";

fn repo() -> Slug {
    Slug::new(&er_core::slug::repo_storage_slug("northwind", "ledger")).unwrap()
}

fn pr(number: u64) -> Scope {
    Scope::Pr {
        repo: repo(),
        number,
    }
}

fn finding(id: &str, severity: &str, title: &str, extra: Value) -> Value {
    let mut row = json!({ "id": id, "severity": severity, "title": title, "line_start": 3 });
    if let (Some(row), Some(extra)) = (row.as_object_mut(), extra.as_object()) {
        row.extend(extra.clone());
    }
    row
}

fn write_review(store: &ArtifactStore, scope: &Scope, findings: Value) {
    let review: ErReview = serde_json::from_value(json!({
        "version": 1,
        "diff_hash": "h",
        "head_branch": "feature/posting",
        "files": { "src/ledger.rs": { "risk": "high", "findings": findings } },
    }))
    .unwrap();
    let key = ArtifactKey::<ErReview>::new(scope.clone(), ()).unwrap();
    store.write(&key, &review).unwrap();
}

fn decide(store: &ArtifactStore, scope: &Scope, finding: Value) {
    let finding: Finding = serde_json::from_value(finding).unwrap();
    let record = from_finding(
        "src/ledger.rs",
        &finding,
        Answer {
            kind: DispositionKind::Wrong,
            reason: None,
        },
        Stamp {
            diff_hash: "h",
            recorded_at: "2026-12-05T00:00:00Z",
        },
    );
    let key = ArtifactKey::<FindingDispositions>::new(scope.clone(), ()).unwrap();
    let mut held = FindingDispositions::default();
    held.upsert(record);
    store.write(&key, &held).unwrap();
}

fn with_store(test: impl FnOnce(&ArtifactStore)) {
    let root = tempfile::tempdir().unwrap();
    er_store::root::with_test_storage_root(root.path(), || {
        test(&ArtifactStore::new(root.path()));
    });
}

fn ids(value: &wire::RepoFindings) -> Vec<(Option<u64>, Option<String>, String)> {
    value
        .findings
        .iter()
        .map(|row| (row.pr, row.branch.clone(), row.finding_id.clone()))
        .collect()
}

#[test]
fn three_pr_buckets_list_only_undecided_findings() {
    with_store(|store| {
        let dismissed = finding("a-2", "high", "Wrong one", json!({}));
        write_review(
            store,
            &pr(1),
            json!([finding("a-1", "low", "Nit", json!({})), dismissed]),
        );
        decide(store, &pr(1), dismissed);
        write_review(
            store,
            &pr(2),
            json!([
                finding("b-1", "high", "Open", json!({})),
                finding("b-2", "high", "Gone", json!({ "resolved": true })),
                finding("b-3", "high", "Refuted", json!({ "confidence": "dropped" })),
                finding("b-4", "high", "Lesson", json!({ "lens": "professor" })),
            ]),
        );
        let only = finding("c-1", "medium", "Answered", json!({}));
        write_review(store, &pr(3), json!([only]));
        decide(store, &pr(3), only);

        let (_, value) = RepoFindingsCache::default().read(REMOTE);

        assert_eq!(value.repo, REMOTE);
        assert_eq!(
            ids(&value),
            vec![
                (Some(2), None, "b-1".to_string()),
                (Some(1), None, "a-1".to_string()),
            ]
        );
        assert_eq!(value.findings[0].severity, "high");
        assert_eq!(value.findings[0].file, "src/ledger.rs");
        assert_eq!(value.findings[0].line, Some(3));
    });
}

#[test]
fn a_branch_bucket_names_its_head_branch() {
    with_store(|store| {
        let scope = Scope::Branch {
            repo: repo(),
            branch: Slug::new("feature-posting").unwrap(),
            view: er_store::BranchView::Branch,
        };
        write_review(
            store,
            &scope,
            json!([finding("a-1", "high", "Open", json!({}))]),
        );

        let (_, value) = RepoFindingsCache::default().read(REMOTE);

        assert_eq!(
            ids(&value),
            vec![(None, Some("feature/posting".to_string()), "a-1".to_string())]
        );
    });
}

#[test]
fn a_decision_moves_the_version_once() {
    with_store(|store| {
        let open = finding("a-1", "high", "Open", json!({}));
        write_review(store, &pr(1), json!([open]));
        let cache = RepoFindingsCache::default();
        let (first, _) = cache.read(REMOTE);
        assert!(cache.take_moved());
        assert!(!cache.take_moved());

        decide(store, &pr(1), open);

        assert!(cache.take_moved());
        let (second, value) = cache.read(REMOTE);
        assert!(second > first);
        assert!(value.findings.is_empty());
        assert_eq!(cache.versions(), vec![(REMOTE.to_string(), second)]);
    });
}
