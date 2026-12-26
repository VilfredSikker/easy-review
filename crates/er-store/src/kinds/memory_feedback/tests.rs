use super::*;
use er_core::github_feedback::Authors;
use er_core::identity::{finding_key, no_repeat_key};
use er_core::memory_feedback::{FeedbackKind, FeedbackSubject};
use serde_json::json;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

const OWNER: &str = "northwind";
const REPO: &str = "ledger";

fn slug() -> Slug {
    Slug::new(&repo_storage_slug(OWNER, REPO)).unwrap()
}

fn pr_scope(number: u64) -> Scope {
    Scope::Pr {
        repo: slug(),
        number,
    }
}

fn branch_scope(branch: &str) -> Scope {
    Scope::Branch {
        repo: slug(),
        branch: Slug::new(branch).unwrap(),
        view: crate::BranchView::Branch,
    }
}

fn put<T: Artifact>(store: &ArtifactStore, scope: &Scope, slot: T::Slot, value: serde_json::Value) {
    let value: T = serde_json::from_value(value).unwrap();
    let key = ArtifactKey::<T>::new(scope.clone(), slot).unwrap();
    store.write(&key, &value).unwrap();
}

fn er_post_body(file: &str, title: &str) -> String {
    format!(
        "**Important** {title}\n\nbody\n\n<!-- er-finding:v1:{} -->",
        no_repeat_key(file, title)
    )
}

fn seed_pr(store: &ArtifactStore, number: u64) {
    let scope = pr_scope(number);
    put::<FindingDispositions>(
        store,
        &scope,
        (),
        json!({"dispositions": [
            {"key": "k1", "repeat_key": "r1", "finding_id": "f1", "file": "src/ledger.rs",
             "title": "Unchecked overflow", "kind": "does_not_matter",
             "reason": "balances never exceed i64", "recorded_at": "2026-12-02T00:00:00Z"}
        ]}),
    );
    put::<AcceptedFindings>(
        store,
        &scope,
        (),
        json!({"version": 1, "findings": [{
            "file": "src/post.rs", "run_finding_id": "kept-1", "run_id": "run-1",
            "run_diff_hash": "h", "accepted_at": "2026-12-03T00:00:00Z",
            "finding": {"id": "arena-run-1-kept-1", "severity": "high", "title": "Double posting"}
        }]}),
    );
    put::<ErReview>(
        store,
        &scope,
        (),
        json!({"version": 1, "diff_hash": "h", "files": {"src/ledger.rs": {
            "risk": "medium",
            "findings": [{
                "id": "f2", "severity": "low", "title": "Stale cache",
                "resolved": true, "resolved_at": "2026-12-04T00:00:00Z",
                "responses": [{"id": "fr-1", "timestamp": "2026-12-05T00:00:00Z",
                               "text": "Still applies after the refactor."}]
            }]
        }}}),
    );
    put::<ErGithubComments>(
        store,
        &scope,
        (),
        json!({"version": 1, "diff_hash": "h", "comments": [
            {"id": "gh-1", "file": "src/ledger.rs", "hunk_index": 0, "line_start": 3,
             "line_end": null, "comment": er_post_body("src/ledger.rs", "Unchecked overflow"),
             "source": "github", "author": "github-actions[bot]", "timestamp": "2026-12-01T00:00:00Z"},
            {"id": "gh-2", "file": "src/ledger.rs", "hunk_index": 0, "line_start": 3,
             "line_end": null, "comment": "We cap amounts upstream.", "in_reply_to": "gh-1",
             "source": "github", "author": "maintainer-ada", "timestamp": "2026-12-06T00:00:00Z"}
        ]}),
    );
}

fn seed_branch(store: &ArtifactStore) {
    let scope = branch_scope("feature-ledger");
    put::<ExpertReview>(
        store,
        &scope,
        crate::ExpertId::new("security").unwrap(),
        json!({"version": 1, "expert_id": "security", "diff_hash": "h", "files": {
            "src/auth.rs": {"findings": [{
                "id": "sec-1", "severity": "high", "title": "Token in log",
                "resolved": true, "resolved_at": "2026-12-07T00:00:00Z"
            }]}
        }}),
    );
}

fn snapshot(root: &Path) -> BTreeMap<PathBuf, (Vec<u8>, std::time::SystemTime)> {
    let mut out = BTreeMap::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else {
                let modified = entry.metadata().unwrap().modified().unwrap();
                out.insert(path.clone(), (std::fs::read(&path).unwrap(), modified));
            }
        }
    }
    out
}

#[test]
fn a_repos_buckets_become_feedback_events() {
    let dir = tempfile::tempdir().unwrap();
    let store = ArtifactStore::new(dir.path());
    seed_pr(&store, 12);
    seed_branch(&store);

    let events = collect_feedback(&store, OWNER, REPO, &Authors::default());
    let kinds: Vec<(FeedbackKind, &FeedbackScope)> = events
        .iter()
        .map(|event| (event.kind, &event.scope))
        .collect();
    let pr = FeedbackScope::Pr { number: 12 };
    let branch = FeedbackScope::Branch {
        branch_slug: "feature-ledger".to_string(),
        bucket: "branch".to_string(),
    };
    assert_eq!(
        kinds,
        vec![
            (FeedbackKind::Resolved, &branch),
            (FeedbackKind::GithubReply, &pr),
            (FeedbackKind::ValidationReply, &pr),
            (FeedbackKind::Resolved, &pr),
            (FeedbackKind::Accepted, &pr),
            (FeedbackKind::Dismissed, &pr),
        ]
    );
    let reply = &events[1];
    assert_eq!(reply.excerpt, "We cap amounts upstream.");
    assert_eq!(
        reply.repeat_key,
        no_repeat_key("src/ledger.rs", "Unchecked overflow")
    );
    assert_eq!(
        reply.subject,
        FeedbackSubject::Comment {
            id: "gh-2".to_string()
        }
    );
    let dismissed = &events[5];
    assert_eq!(
        dismissed.reason.as_deref(),
        Some("balances never exceed i64")
    );
    assert!(events.iter().all(|event| !event.file.starts_with('/')
        && !event.excerpt.contains(&*dir.path().to_string_lossy())));
}

#[test]
fn replies_are_read_only_under_a_configured_bot_login() {
    let dir = tempfile::tempdir().unwrap();
    let store = ArtifactStore::new(dir.path());
    seed_pr(&store, 12);
    let replies = |authors: &Authors| {
        collect_feedback(&store, OWNER, REPO, authors)
            .iter()
            .filter(|event| event.kind == FeedbackKind::GithubReply)
            .count()
    };
    let other = Authors {
        bot_logins: vec!["northwind-review[bot]".to_string()],
        viewer: None,
    };
    assert_eq!((replies(&Authors::default()), replies(&other)), (1, 0));
}

#[test]
fn collecting_writes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let store = ArtifactStore::new(dir.path());
    seed_pr(&store, 12);
    seed_branch(&store);
    let before = snapshot(dir.path());
    let events = collect_feedback(&store, OWNER, REPO, &Authors::default());
    assert!(!events.is_empty());
    assert_eq!(snapshot(dir.path()), before);
}

#[test]
fn corrupt_and_odd_entries_are_skipped_without_a_panic() {
    let dir = tempfile::tempdir().unwrap();
    let store = ArtifactStore::new(dir.path());
    seed_pr(&store, 12);
    let broken = store.scope_dir(&pr_scope(13));
    std::fs::create_dir_all(&broken).unwrap();
    std::fs::write(broken.join("review.json"), b"{not json").unwrap();
    std::fs::write(broken.join("finding-dispositions.json"), b"").unwrap();
    std::fs::create_dir_all(broken.join("github-comments.json")).unwrap();
    std::fs::write(
        broken.join("accepted-findings.json"),
        br#"{"kind":"accepted-findings","version":99,"payload":{}}"#,
    )
    .unwrap();
    let prs = broken.parent().unwrap().to_path_buf();
    std::fs::create_dir_all(prs.join("pr-012")).unwrap();
    std::fs::write(prs.join("pr-5"), b"").unwrap();
    let branches = store
        .scope_dir(&Scope::Repo { repo: slug() })
        .join("branches");
    std::fs::create_dir_all(&branches).unwrap();
    std::fs::write(branches.join("not-a-dir"), b"").unwrap();
    std::fs::create_dir_all(branches.join("empty-branch")).unwrap();
    std::fs::create_dir_all(branches.join("feature-ledger/view-buckets/not-a-view")).unwrap();
    std::fs::write(branches.join("feature-ledger/view-buckets/staged"), b"").unwrap();

    let events = collect_feedback(&store, OWNER, REPO, &Authors::default());
    assert_eq!(events.len(), 5);
    assert!(events
        .iter()
        .all(|event| event.scope == FeedbackScope::Pr { number: 12 }));
}

#[test]
fn another_repos_buckets_and_a_missing_repo_yield_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let store = ArtifactStore::new(dir.path());
    seed_pr(&store, 12);
    assert!(collect_feedback(&store, OWNER, "payroll", &Authors::default()).is_empty());
    assert!(collect_feedback(&store, "southwind", REPO, &Authors::default()).is_empty());
    let empty = tempfile::tempdir().unwrap();
    assert!(collect_feedback(
        &ArtifactStore::new(empty.path()),
        OWNER,
        REPO,
        &Authors::default()
    )
    .is_empty());
}

const SHIFTED_FILE: &str = "src/ledger.rs";

fn shifted_row(id: &str) -> serde_json::Value {
    json!({"id": id, "severity": "medium", "title": "Old title", "line_start": 10,
           "resolved": true, "resolved_at": "2026-12-08T00:00:00Z"})
}

fn resolved_after_shift(
    general: &[&str],
    security: &[&str],
    fixed_id: &str,
) -> Vec<FeedbackSubject> {
    let dir = tempfile::tempdir().unwrap();
    let store = ArtifactStore::new(dir.path());
    let scope = pr_scope(21);
    let file = SHIFTED_FILE;
    let rows = |ids: &[&str]| ids.iter().map(|id| shifted_row(id)).collect::<Vec<_>>();
    put::<ErReview>(
        &store,
        &scope,
        (),
        json!({"version": 1, "diff_hash": "h1", "created_at": "2026-12-07T00:00:00Z",
               "files": {file: {"risk": "medium", "findings": rows(general)}}}),
    );
    if !security.is_empty() {
        put::<ExpertReview>(
            &store,
            &scope,
            crate::ExpertId::new("security").unwrap(),
            json!({"version": 1, "expert_id": "security", "diff_hash": "h1",
                   "files": {file: {"findings": rows(security)}}}),
        );
    }
    put::<er_core::validation::ValidationReview>(
        &store,
        &scope,
        (),
        json!({"version": 1, "diff_hash": "h2", "review_created_at": "2026-12-07T00:00:00Z",
        "outcomes": [{
            "key": finding_key(file, Some(10), None, "Old title"),
            "result": "shifted", "file": file,
            "patch": {"title": "New title", "line_start": 20}
        }]}),
    );
    put::<FindingDispositions>(
        &store,
        &scope,
        (),
        json!({"dispositions": [
            {"key": finding_key(file, Some(20), None, "New title"), "finding_id": fixed_id,
             "file": file, "title": "New title", "line_start": 20, "kind": "fixed",
             "diff_hash": "h2", "recorded_at": "2026-12-08T00:00:00Z"}
        ]}),
    );
    collect_feedback(&store, OWNER, REPO, &Authors::default())
        .into_iter()
        .filter(|event| event.kind == FeedbackKind::Resolved)
        .map(|event| event.subject)
        .collect()
}

fn finding_subject(id: &str) -> FeedbackSubject {
    FeedbackSubject::Finding { id: id.to_string() }
}

#[test]
fn a_shifted_validation_patch_on_a_graded_pair_counts_one_resolve() {
    assert_eq!(
        resolved_after_shift(&["f1", "f1b"], &[], "f1"),
        vec![finding_subject("f1")]
    );
}

#[test]
fn an_unprefixed_expert_pair_is_matched_under_its_prefixed_id() {
    assert_eq!(
        resolved_after_shift(&[], &["1", "2"], "sec-1"),
        vec![finding_subject("sec-1")]
    );
}

#[test]
fn a_general_and_an_expert_row_in_one_graded_group_count_one_resolve() {
    assert_eq!(
        resolved_after_shift(&["f1"], &["1"], "f1"),
        vec![finding_subject("f1")]
    );
}

#[test]
fn a_resolved_expert_row_is_reported_under_its_prefixed_id() {
    let dir = tempfile::tempdir().unwrap();
    let store = ArtifactStore::new(dir.path());
    put::<ExpertReview>(
        &store,
        &pr_scope(22),
        crate::ExpertId::new("security").unwrap(),
        json!({"version": 1, "expert_id": "security", "diff_hash": "h1",
               "files": {SHIFTED_FILE: {"findings": [shifted_row("7")]}}}),
    );
    let subjects: Vec<FeedbackSubject> = collect_feedback(&store, OWNER, REPO, &Authors::default())
        .into_iter()
        .map(|event| event.subject)
        .collect();
    assert_eq!(subjects, vec![finding_subject("sec-7")]);
}
