use super::*;
use serde_json::json;

fn pr(number: u64) -> FeedbackScope {
    FeedbackScope::Pr { number }
}

fn finding(id: &str, title: &str, extra: serde_json::Value) -> Finding {
    let mut value = json!({"id": id, "severity": "medium", "title": title});
    if let (Some(base), Some(more)) = (value.as_object_mut(), extra.as_object()) {
        base.extend(more.clone());
    }
    serde_json::from_value(value).unwrap()
}

fn dispositions(records: serde_json::Value) -> FindingDispositions {
    serde_json::from_value(json!({ "dispositions": records })).unwrap()
}

fn comments(rows: serde_json::Value) -> ErGithubComments {
    serde_json::from_value(json!({"version": 1, "diff_hash": "h", "comments": rows})).unwrap()
}

fn er_post(id: &str, title: &str) -> serde_json::Value {
    json!({
        "id": id,
        "file": "src/ledger.rs",
        "hunk_index": 0,
        "line_start": 4,
        "line_end": null,
        "comment": format!(
            "**Important** {title}\n\nbody\n\n<!-- er-finding:v1:{} -->",
            no_repeat_key("src/ledger.rs", title)
        ),
        "source": "github",
        "author": "er-bot",
        "timestamp": "2026-12-01T00:00:00Z",
    })
}

fn reply(id: &str, to: &str, body: &str, at: &str) -> serde_json::Value {
    json!({
        "id": id,
        "file": "src/ledger.rs",
        "hunk_index": 0,
        "line_start": 4,
        "line_end": null,
        "comment": body,
        "in_reply_to": to,
        "source": "github",
        "author": "maintainer-ada",
        "timestamp": at,
    })
}

#[test]
fn dispositions_become_dismissed_and_resolved_events() {
    let bucket = BucketSignals {
        dispositions: Some(dispositions(json!([
            {"key": "k1", "repeat_key": "r1", "finding_id": "f1", "file": "src/ledger.rs",
             "title": "Unchecked overflow", "kind": "wrong", "reason": "  saturating   add  ",
             "recorded_at": "2026-12-02T00:00:00Z"},
            {"key": "k2", "repeat_key": "r2", "finding_id": "f2", "file": "src/ledger.rs",
             "title": "Missing lock", "kind": "fixed", "recorded_at": "2026-12-03T00:00:00Z"},
        ]))),
        ..BucketSignals::default()
    };
    let events = bucket_events(&pr(7), &bucket);
    assert_eq!(events.len(), 2);
    assert_eq!(events[0].kind, FeedbackKind::Dismissed);
    assert_eq!(events[0].disposition, Some(DispositionKind::Wrong));
    assert_eq!(events[0].reason.as_deref(), Some("saturating add"));
    assert_eq!(events[0].repeat_key, "r1");
    assert_eq!(events[0].scope, pr(7));
    assert_eq!(events[1].kind, FeedbackKind::Resolved);
    assert_eq!(
        events[1].subject,
        FeedbackSubject::Finding {
            id: "f2".to_string()
        }
    );
}

#[test]
fn a_resolved_finding_counts_once_when_its_fixed_disposition_is_held() {
    let bucket = BucketSignals {
        dispositions: Some(dispositions(json!([
            {"key": "k", "finding_id": "f1", "file": "src/ledger.rs", "title": "Missing lock",
             "kind": "fixed", "recorded_at": "2026-12-03T00:00:00Z"},
        ]))),
        findings: vec![
            (
                "src/ledger.rs".to_string(),
                finding(
                    "f1",
                    "Missing lock",
                    json!({"resolved": true, "resolved_at": "2026-12-03T00:00:00Z"}),
                ),
            ),
            (
                "src/ledger.rs".to_string(),
                finding(
                    "f9",
                    "Legacy resolve",
                    json!({"resolved": true, "resolved_at": "2026-11-03T00:00:00Z"}),
                ),
            ),
        ],
        ..BucketSignals::default()
    };
    let events = bucket_events(&pr(1), &bucket);
    let resolved: Vec<&FeedbackSubject> = events
        .iter()
        .filter(|event| event.kind == FeedbackKind::Resolved)
        .map(|event| &event.subject)
        .collect();
    assert_eq!(
        resolved,
        vec![
            &FeedbackSubject::Finding {
                id: "f1".to_string()
            },
            &FeedbackSubject::Finding {
                id: "f9".to_string()
            },
        ]
    );
    assert_eq!(
        events[1].repeat_key,
        no_repeat_key("src/ledger.rs", "Legacy resolve")
    );
}

#[test]
fn accepted_rows_and_validation_replies_become_events() {
    let accepted: AcceptedFindings = serde_json::from_value(json!({
        "version": 1,
        "findings": [{
            "file": "src/ledger.rs", "run_finding_id": "kept-1", "run_id": "run-1",
            "run_diff_hash": "h", "accepted_at": "2026-12-04T00:00:00Z",
            "finding": {"id": "arena-run-1-kept-1", "severity": "high", "title": "Double spend"}
        }]
    }))
    .unwrap();
    let bucket = BucketSignals {
        accepted: Some(accepted),
        findings: vec![(
            "src/ledger.rs".to_string(),
            finding(
                "f1",
                "Rounding error",
                json!({"responses": [
                    {"id": "fr-1", "timestamp": "2026-12-05T00:00:00Z",
                     "text": "Not a bug: amounts are integer cents."},
                    {"id": "fr-2", "timestamp": "2026-12-05T00:00:01Z", "text": "   "}
                ]}),
            ),
        )],
        ..BucketSignals::default()
    };
    let events = bucket_events(&pr(2), &bucket);
    assert_eq!(events.len(), 2);
    assert_eq!(events[0].kind, FeedbackKind::Accepted);
    assert_eq!(events[0].at, "2026-12-04T00:00:00Z");
    assert_eq!(events[0].excerpt, "Double spend");
    assert_eq!(events[1].kind, FeedbackKind::ValidationReply);
    assert_eq!(events[1].excerpt, "Not a bug: amounts are integer cents.");
    assert_eq!(
        events[1].subject,
        FeedbackSubject::Response {
            finding_id: "f1".to_string(),
            response_id: "fr-1".to_string()
        }
    );
}

#[test]
fn only_replies_in_threads_er_started_carry_signal() {
    let bucket = BucketSignals {
        github_comments: Some(comments(json!([
            er_post("gh-1", "Unchecked overflow"),
            reply("gh-2", "gh-1", "We saturate here on purpose.", "2026-12-06T00:00:00Z"),
            reply("gh-3", "gh-2", "Agreed.", "2026-12-06T00:01:00Z"),
            {"id": "gh-10", "file": "src/other.rs", "hunk_index": null, "line_start": 1,
             "line_end": null, "comment": "a person's own thread", "source": "github",
             "author": "reviewer-bo"},
            reply("gh-11", "gh-10", "replying to a person", "2026-12-06T00:00:00Z"),
            {"id": "c-local", "file": "src/ledger.rs", "hunk_index": 0, "line_start": 4,
             "line_end": null, "comment": "unsent draft", "in_reply_to": "gh-1",
             "source": "local"},
            reply("gh-12", "gh-missing", "orphan", "2026-12-06T00:00:00Z"),
        ]))),
        ..BucketSignals::default()
    };
    let events = bucket_events(&pr(3), &bucket);
    let ids: Vec<&FeedbackSubject> = events.iter().map(|event| &event.subject).collect();
    assert_eq!(
        ids,
        vec![
            &FeedbackSubject::Comment {
                id: "gh-2".to_string()
            },
            &FeedbackSubject::Comment {
                id: "gh-3".to_string()
            },
        ]
    );
    assert_eq!(
        events[0].repeat_key,
        no_repeat_key("src/ledger.rs", "Unchecked overflow")
    );
    assert_eq!(events[0].author.as_deref(), Some("maintainer-ada"));
    assert!(events
        .iter()
        .all(|event| event.kind == FeedbackKind::GithubReply));
}

#[test]
fn a_reply_cycle_yields_no_event_and_no_hang() {
    let bucket = BucketSignals {
        github_comments: Some(comments(json!([
            reply("gh-1", "gh-2", "a", "2026-12-06T00:00:00Z"),
            reply("gh-2", "gh-1", "b", "2026-12-06T00:00:00Z"),
        ]))),
        ..BucketSignals::default()
    };
    assert!(bucket_events(&pr(4), &bucket).is_empty());
}

#[test]
fn excerpts_are_capped_on_a_character_boundary() {
    let long = "é".repeat(FEEDBACK_EXCERPT_MAX_CHARS * 3);
    let cut = excerpt(&long);
    assert_eq!(cut.chars().count(), FEEDBACK_EXCERPT_MAX_CHARS);
    let words = "word ".repeat(FEEDBACK_EXCERPT_MAX_CHARS);
    assert!(excerpt(&words).chars().count() <= FEEDBACK_EXCERPT_MAX_CHARS);
    assert_eq!(excerpt(" a \n\t b "), "a b");
}

#[test]
fn fold_orders_newest_first_and_drops_duplicates() {
    let older = BucketSignals {
        dispositions: Some(dispositions(json!([
            {"key": "k", "finding_id": "f1", "file": "a.rs", "title": "t", "kind": "wrong",
             "recorded_at": "2026-11-01T00:00:00Z"},
        ]))),
        ..BucketSignals::default()
    };
    let newer = BucketSignals {
        dispositions: Some(dispositions(json!([
            {"key": "k", "finding_id": "f1", "file": "a.rs", "title": "t",
             "kind": "does_not_matter", "recorded_at": "2026-12-01T00:00:00Z"},
            {"key": "k", "finding_id": "f1", "file": "a.rs", "title": "t",
             "kind": "does_not_matter", "recorded_at": "2026-12-01T00:00:00Z"},
        ]))),
        ..BucketSignals::default()
    };
    let branch = FeedbackScope::Branch {
        branch: "feature-ledger".to_string(),
        bucket: "branch".to_string(),
    };
    let events = fold([(pr(1), older), (branch.clone(), newer)]);
    assert_eq!(events.len(), 2);
    assert_eq!(events[0].scope, branch);
    assert_eq!(events[1].scope, pr(1));
}

#[test]
fn fold_keeps_at_most_the_newest_cap() {
    let records: Vec<serde_json::Value> = (0..FEEDBACK_MAX_EVENTS + 5)
        .map(|index| {
            json!({"key": format!("k{index}"), "finding_id": format!("f{index}"),
                   "file": "a.rs", "title": "t", "kind": "wrong",
                   "recorded_at": format!("2026-12-01T00:00:{:02}Z", index % 60)})
        })
        .collect();
    let bucket = BucketSignals {
        dispositions: Some(dispositions(json!(records))),
        ..BucketSignals::default()
    };
    assert_eq!(fold([(pr(9), bucket)]).len(), FEEDBACK_MAX_EVENTS);
}
