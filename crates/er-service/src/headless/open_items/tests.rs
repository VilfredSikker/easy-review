use er_core::annotations::{ErNotes, ErQuestions};
use er_core::review::ErReview;
use er_store::sidecar_fixtures::write_sidecar_json;
use serde_json::{json, Value};

use super::*;
use crate::headless::item_commit::{commit_on_branch, BranchCommit, ItemBranch, PrRef};
use crate::headless::pr_review_feedback::{reply_to_note_in_dir, resolve_item_in_dir, ThreadKind};

fn pr_commit(sha: &str) -> BranchCommit {
    let listed: er_core::commit::CommitInfo = serde_json::from_value(json!({
        "hash": sha, "short_hash": "", "subject": "", "author": "", "date": "",
        "relative_date": "", "file_count": 0, "adds": 0, "dels": 0, "is_merge": false
    }))
    .unwrap();
    let ports = er_github::ports::Ports::with_github(std::sync::Arc::new(
        er_github::FakeGitHub::default().with_commits_remote(Ok(vec![listed])),
    ));
    let pr = ItemBranch::Pr(PrRef {
        owner: "acme",
        repo: "widgets",
        number: 7,
    });
    commit_on_branch(&ports, pr, sha).unwrap()
}

fn row(id: &str, at: &str, text: &str) -> Value {
    json!({
        "id": id,
        "timestamp": at,
        "file": "src/a.rs",
        "hunk_index": 0,
        "line_start": 3,
        "line_content": "let a = 1;",
        "context_before": ["fn a() {"],
        "text": text,
    })
}

fn seeded(f: impl FnOnce(&str)) {
    let dir = tempfile::tempdir().unwrap();
    er_store::root::with_test_storage_root(dir.path(), || {
        let bucket = dir.path().join("bucket");
        std::fs::create_dir_all(&bucket).unwrap();
        let mut resolved = row("q-done", "2026-01-01T00:00:03Z", "Done?");
        resolved["resolved"] = json!(true);
        let mut reply = row("q-reply", "2026-01-01T00:00:05Z", "Because.");
        reply["in_reply_to"] = json!("q-open");
        let mut with_code = row("q-open", "2026-01-01T00:00:02Z", "Why?");
        with_code["commit"] = json!("abc1234");
        with_code["line_text"] = json!(["let a = 1;", "let b = 2;"]);
        write_sidecar_json::<ErQuestions>(
            &bucket,
            json!({ "version": 1, "diff_hash": "", "questions": [resolved, with_code, reply] }),
        );
        write_sidecar_json::<ErNotes>(
            &bucket,
            json!({ "version": 1, "diff_hash": "", "notes": [row("n-open", "2026-01-01T00:00:01Z", "Mirror it")] }),
        );
        write_sidecar_json::<ErReview>(
            &bucket,
            json!({
                "version": 1,
                "diff_hash": "",
                "created_at": "2026-01-01T00:00:04Z",
                "files": { "src/a.rs": {
                    "risk": "low",
                    "risk_reason": "",
                    "summary": "",
                    "findings": [
                        { "id": "f-open", "severity": "high", "title": "Leak", "description": "It leaks.",
                          "hunk_index": 0, "line_start": 3, "line_content": "let a = 1;" },
                        { "id": "f-done", "severity": "low", "title": "Done", "description": "",
                          "resolved": true },
                    ],
                } },
            }),
        );
        f(&bucket.to_string_lossy());
    });
}

#[test]
fn open_items_are_the_unresolved_questions_notes_and_findings_in_time_order() {
    seeded(|bucket| {
        let items = open_items_in_dir(bucket, None);
        let ids: Vec<(&str, OpenItemKind, bool)> = items
            .iter()
            .map(|item| (item.id.as_str(), item.kind, item.resolvable))
            .collect();
        assert_eq!(
            ids,
            [
                ("n-open", OpenItemKind::Note, true),
                ("q-open", OpenItemKind::Question, true),
                ("f-open", OpenItemKind::Finding, false),
            ]
        );
    });
}

#[test]
fn an_open_item_carries_its_code_at_the_time_commit_and_replies() {
    seeded(|bucket| {
        let items = open_items_in_dir(bucket, None);
        let question = items.iter().find(|item| item.id == "q-open").unwrap();
        assert_eq!(question.commit.as_deref(), Some("abc1234"));
        let code: Vec<(&str, bool)> = question
            .code_at_the_time
            .iter()
            .map(|line| (line.text.as_str(), line.own))
            .collect();
        assert_eq!(code, [("let a = 1;", true), ("let b = 2;", true)]);
        assert_eq!(question.replies.len(), 1);
        assert_eq!(question.replies[0].body, "Because.");

        let note = items.iter().find(|item| item.id == "n-open").unwrap();
        let code: Vec<(&str, bool)> = note
            .code_at_the_time
            .iter()
            .map(|line| (line.text.as_str(), line.own))
            .collect();
        assert_eq!(code, [("fn a() {", false), ("let a = 1;", true)]);

        let finding = items.iter().find(|item| item.id == "f-open").unwrap();
        assert_eq!(finding.title, "Leak");
        assert_eq!(finding.severity.as_deref(), Some("high"));
    });
}

#[test]
fn a_resolve_by_commit_closes_the_item_and_stores_when_and_which_commit() {
    seeded(|bucket| {
        let sha = "0123456789abcdef0123456789abcdef01234567";
        let commit = pr_commit(sha);
        let resolved =
            resolve_item_in_dir(bucket, ThreadKind::Note, "n-open", Some(&commit)).unwrap();
        assert!(!resolved.already_resolved);
        assert_eq!(resolved.resolved_by_commit.as_deref(), Some(sha));
        assert!(open_items_in_dir(bucket, None)
            .iter()
            .all(|item| item.id != "n-open"));

        let store = er_store::layout::store();
        let scope = er_store::Scope::dir(bucket).unwrap();
        let er_store::Loaded::Found(notes) =
            er_store::kinds::annotation_store::load_notes(&store, &scope).unwrap()
        else {
            panic!("notes are missing");
        };
        let row = &notes.value.notes[0];
        assert!(row.resolved);
        assert_eq!(row.resolved_by_commit.as_deref(), Some(sha));
        assert!(row
            .resolved_at
            .as_deref()
            .is_some_and(|at| at.starts_with("20")));

        let again = resolve_item_in_dir(bucket, ThreadKind::Note, "n-open", Some(&commit)).unwrap();
        assert!(again.already_resolved);
        assert_eq!(again.resolved_by_commit, None);
        assert!(again
            .note
            .as_deref()
            .is_some_and(|note| note.contains("was not recorded")));
    });
}

#[test]
fn a_reply_from_an_agent_is_cleaned_before_it_is_stored() {
    seeded(|bucket| {
        reply_to_note_in_dir(
            bucket,
            "n-open",
            "fixed\u{1b}[0m in\u{202E} abc",
            Some("bot\n1"),
        )
        .unwrap();
        let note = open_items_in_dir(bucket, None)
            .into_iter()
            .find(|item| item.id == "n-open")
            .unwrap();
        assert_eq!(note.replies[0].body, "fixed[0m in abc");
        assert_eq!(note.replies[0].author, "bot 1");
    });
}

#[test]
fn a_row_without_a_resolution_serializes_without_its_fields() {
    let row: er_core::annotations::PrivateAnnotation =
        serde_json::from_value(row("q-1", "2026-01-01T00:00:00Z", "Why?")).unwrap();
    let text = serde_json::to_string(&row).unwrap();
    assert!(!text.contains("resolved_at"));
    assert!(!text.contains("resolved_by_commit"));
}
