use std::sync::Arc;

use er_protocol as wire;
use serde_json::json;

use super::{log_resource, log_version, LogCache};
use crate::content::TabContent;
use crate::front_end::TabKey;

pub(super) fn commit(hash: &str, date: &str) -> er_git::CommitInfo {
    serde_json::from_value(json!({
        "hash": hash, "short_hash": hash.chars().take(3).collect::<String>(), "subject": format!("commit {hash}"),
        "author": "dev", "date": date, "relative_date": "", "file_count": 0,
        "adds": 0, "dels": 0, "is_merge": false
    }))
    .unwrap()
}

pub(super) fn content_with(ai: serde_json::Value, commits: Vec<er_git::CommitInfo>) -> TabContent {
    let mut loaded = crate::content_tests::loaded_tab("/repo");
    if let Some(questions) = ai.get("questions") {
        loaded.ai.questions = Some(serde_json::from_value(questions.clone()).unwrap());
    }
    if let Some(comments) = ai.get("comments") {
        loaded.ai.github_comments = Some(serde_json::from_value(comments.clone()).unwrap());
    }
    if let Some(review) = ai.get("review") {
        loaded.ai.review = Some(serde_json::from_value(review.clone()).unwrap());
    }
    if let Some(dispositions) = ai.get("dispositions") {
        loaded.ai.dispositions = Some(serde_json::from_value(dispositions.clone()).unwrap());
    }
    loaded.pr.commits = commits;
    TabContent::from_loaded(TabKey::next(), *loaded, 1)
}

fn rows(log: &wire::Log) -> Vec<(String, Option<wire::LogStatus>)> {
    log.entries
        .iter()
        .map(|entry| match entry {
            wire::LogEntry::Commit(commit) => (commit.sha.clone(), None),
            wire::LogEntry::Item(item) => (item.id.clone(), Some(item.status)),
        })
        .collect()
}

pub(super) fn item<'a>(log: &'a wire::Log, id: &str) -> &'a wire::LogItem {
    log.entries
        .iter()
        .find_map(|entry| match entry {
            wire::LogEntry::Item(item) if item.id == id => Some(item),
            _ => None,
        })
        .unwrap()
}

pub(super) fn question(id: &str, at: &str, resolved: bool) -> serde_json::Value {
    json!({ "id": id, "timestamp": at, "file": "src/a.rs", "hunk_index": null,
        "line_start": 3, "line_content": "let x = 1;", "text": id, "resolved": resolved })
}

#[test]
fn items_and_commits_run_in_time_order_with_closed_items_kept() {
    let content = content_with(
        json!({
            "questions": { "version": 1, "diff_hash": "", "questions": [
                question("q-late", "2026-12-20T12:00:00Z", false),
                question("q-early", "2026-12-20T09:00:00Z", true),
            ] },
            "comments": { "version": 1, "diff_hash": "", "comments": [
                { "id": "c-1", "timestamp": "2026-12-20T11:30:00+01:00", "file": "src/a.rs",
                  "hunk_index": null, "line_start": 3, "comment": "c", "source": "github",
                  "author": "reviewer" },
            ] },
        }),
        vec![
            commit("bbb222", "2026-12-20T11:00:00+00:00"),
            commit("aaa111", "2026-12-20T10:00:00+00:00"),
        ],
    );
    let log = log_resource(&content);
    assert_eq!(
        rows(&log),
        [
            ("q-early".to_string(), Some(wire::LogStatus::Resolved)),
            ("aaa111".to_string(), None),
            ("c-1".to_string(), Some(wire::LogStatus::Open)),
            ("bbb222".to_string(), None),
            ("q-late".to_string(), Some(wire::LogStatus::Open)),
        ]
    );
    let resolved = item(&log, "q-early");
    assert_eq!(
        resolved
            .events
            .iter()
            .map(|event| event.kind)
            .collect::<Vec<_>>(),
        [wire::LogEventKind::Resolved]
    );
    assert_eq!(item(&log, "c-1").author, "reviewer");
}

#[test]
fn replies_are_events_on_their_root_oldest_first() {
    let mut late = question("q-r2", "2026-12-20T11:00:00Z", false);
    late["in_reply_to"] = json!("q-1");
    late["author"] = json!("ai");
    let mut early = question("q-r1", "2026-12-20T10:00:00Z", false);
    early["in_reply_to"] = json!("q-1");
    let content = content_with(
        json!({ "questions": { "version": 1, "diff_hash": "", "questions": [
            question("q-1", "2026-12-20T09:00:00Z", false), late, early,
        ] } }),
        Vec::new(),
    );
    let log = log_resource(&content);
    assert_eq!(rows(&log).len(), 1);
    let replies: Vec<_> = item(&log, "q-1")
        .events
        .iter()
        .map(|event| (event.kind, event.id.clone(), event.author.clone()))
        .collect();
    assert_eq!(
        replies,
        [
            (
                wire::LogEventKind::Reply,
                Some("q-r1".to_string()),
                "You".to_string()
            ),
            (
                wire::LogEventKind::Reply,
                Some("q-r2".to_string()),
                "ai".to_string()
            ),
        ]
    );
}

#[test]
fn code_at_the_time_is_the_line_with_its_context_and_empty_when_none_was_saved() {
    let mut saved = question("q-saved", "", false);
    saved["context_before"] = json!(["fn one() {}"]);
    let mut ranged = question("q-range", "", false);
    ranged["line_text"] = json!(["let x = 1;", "let y = 2;"]);
    ranged["commit"] = json!("abc");
    let mut none = question("q-none", "", false);
    none["line_content"] = json!("");
    let content = content_with(
        json!({ "questions": { "version": 1, "diff_hash": "", "questions": [saved, ranged, none] } }),
        Vec::new(),
    );
    let log = log_resource(&content);
    let code = |id: &str| -> Vec<(String, bool)> {
        item(&log, id)
            .code_at_the_time
            .iter()
            .map(|line| (line.text.clone(), line.own))
            .collect()
    };
    assert_eq!(
        code("q-saved"),
        [
            ("fn one() {}".to_string(), false),
            ("let x = 1;".to_string(), true)
        ]
    );
    assert_eq!(
        code("q-range"),
        [
            ("let x = 1;".to_string(), true),
            ("let y = 2;".to_string(), true)
        ]
    );
    assert_eq!(item(&log, "q-range").commit.as_deref(), Some("abc"));
    assert!(code("q-none").is_empty());
}

fn key(file: &str, line: Option<usize>, title: &str) -> String {
    er_core::identity::finding_key(file, line, None, title)
}

#[test]
fn a_fixed_finding_is_resolved_and_a_dismissed_one_stays_from_its_disposition() {
    let gone = key("src/b.rs", Some(7), "Gone");
    let content = content_with(
        json!({
            "review": { "version": 1, "diff_hash": "h", "created_at": "2026-12-20T08:00:00Z",
                "files": { "src/a.rs": { "risk": "low", "findings": [
                    { "id": "f-open", "severity": "high", "title": "Open", "confidence": "confirmed",
                      "line_content": "let x = 1;",
                      "responses": [{ "id": "r-1", "timestamp": "2026-12-20T08:30:00Z", "text": "why" }] },
                    { "id": "f-fixed", "severity": "medium", "title": "Fixed", "confidence": "confirmed",
                      "resolved": true },
                ] } } },
            "dispositions": { "dispositions": [
                { "key": key("src/a.rs", None, "Fixed"), "finding_id": "f-other", "file": "src/a.rs",
                  "title": "Fixed", "kind": "fixed", "reason": "added the check",
                  "recorded_at": "2026-12-20T09:00:00Z" },
                { "key": &gone, "finding_id": "f-gone", "file": "src/b.rs", "line_start": 7,
                  "title": "Gone", "severity": "low", "kind": "wrong", "reason": "not a bug",
                  "recorded_at": "2026-12-20T08:00:00+01:00" },
                { "key": &gone, "finding_id": "f-gone-again", "file": "src/b.rs", "line_start": 7,
                  "title": "Gone", "severity": "low", "kind": "intentional",
                  "recorded_at": "2026-12-20T07:30:00Z" },
            ] },
        }),
        Vec::new(),
    );
    let log = log_resource(&content);
    let gone_id = format!("dismissed:{gone}");
    let mut statuses = rows(&log);
    statuses.sort_by(|a, b| a.0.cmp(&b.0));
    let mut expected = vec![
        (gone_id.clone(), Some(wire::LogStatus::Dismissed)),
        ("f-fixed".to_string(), Some(wire::LogStatus::Resolved)),
        ("f-open".to_string(), Some(wire::LogStatus::Open)),
    ];
    expected.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(statuses, expected);
    assert_eq!(rows(&log)[0].0, gone_id);
    let fixed = &item(&log, "f-fixed").events[0];
    assert_eq!(
        (
            fixed.kind,
            fixed.at.as_str(),
            fixed.body_markdown.as_str(),
            fixed.disposition.as_deref()
        ),
        (
            wire::LogEventKind::Resolved,
            "2026-12-20T09:00:00Z",
            "added the check",
            Some("fixed")
        )
    );
    let dismissed = item(&log, &gone_id);
    assert_eq!(
        (dismissed.file.as_str(), dismissed.line),
        ("src/b.rs", Some(7))
    );
    assert!(dismissed.code_at_the_time.is_empty());
    assert_eq!(dismissed.events.len(), 1);
    assert_eq!(
        dismissed.events[0].disposition.as_deref(),
        Some("intentional")
    );
    let open = item(&log, "f-open");
    assert_eq!(open.events[0].kind, wire::LogEventKind::Reply);
    assert_eq!(open.code_at_the_time.len(), 1);
}

#[test]
fn a_dismissed_finding_whose_id_a_new_finding_reuses_keeps_its_own_row() {
    let content = content_with(
        json!({
            "review": { "version": 1, "diff_hash": "h2", "created_at": "2026-12-20T10:00:00Z",
                "files": { "src/a.rs": { "risk": "low", "findings": [
                    { "id": "f-1", "severity": "high", "title": "A new bug", "confidence": "confirmed",
                      "line_start": 9 },
                ] } } },
            "dispositions": { "dispositions": [
                { "key": key("src/a.rs", Some(3), "An old bug"), "finding_id": "f-1",
                  "file": "src/a.rs", "line_start": 3, "title": "An old bug", "kind": "wrong",
                  "diff_hash": "h1", "recorded_at": "2026-12-20T09:00:00Z" },
            ] },
        }),
        Vec::new(),
    );
    let log = log_resource(&content);
    let found: Vec<_> = log
        .entries
        .iter()
        .filter_map(|entry| match entry {
            wire::LogEntry::Item(item) => Some((item.id.clone(), item.title.clone(), item.status)),
            wire::LogEntry::Commit(_) => None,
        })
        .collect();
    assert_eq!(
        found,
        [
            (
                format!("dismissed:{}", key("src/a.rs", Some(3), "An old bug")),
                "An old bug".to_string(),
                wire::LogStatus::Dismissed
            ),
            (
                "f-1".to_string(),
                "A new bug".to_string(),
                wire::LogStatus::Open
            ),
        ]
    );
}

#[test]
fn a_dismissed_claim_raised_again_and_dropped_keeps_one_dismissed_row() {
    let stored = key("src/a.rs", Some(3), "Same claim");
    let content = content_with(
        json!({
            "review": { "version": 1, "diff_hash": "h2", "created_at": "2026-12-20T10:00:00Z",
                "files": { "src/a.rs": { "risk": "low", "findings": [
                    { "id": "f-again", "severity": "high", "title": "Same claim",
                      "confidence": "dropped", "line_start": 3 },
                ] } } },
            "dispositions": { "dispositions": [
                { "key": &stored, "finding_id": "f-1", "file": "src/a.rs", "line_start": 3,
                  "title": "Same claim", "kind": "wrong", "recorded_at": "2026-12-20T09:00:00Z" },
            ] },
        }),
        Vec::new(),
    );
    assert_eq!(
        rows(&log_resource(&content)),
        [(
            format!("dismissed:{stored}"),
            Some(wire::LogStatus::Dismissed)
        )]
    );
}

#[test]
fn an_empty_github_author_is_not_you() {
    let content = content_with(
        json!({ "comments": { "version": 1, "diff_hash": "", "comments": [
            { "id": "c-gh", "timestamp": "", "file": "src/a.rs", "hunk_index": null,
              "line_start": 3, "comment": "c", "source": "github", "author": "" },
            { "id": "c-local", "timestamp": "", "file": "src/a.rs", "hunk_index": null,
              "line_start": 3, "comment": "c", "source": "local", "author": "" },
        ] } }),
        Vec::new(),
    );
    let log = log_resource(&content);
    assert_eq!(item(&log, "c-gh").author, "");
    assert_eq!(item(&log, "c-local").author, "You");
}

#[test]
fn the_cache_answers_the_built_log_until_the_version_moves() {
    let content = content_with(
        json!({ "questions": { "version": 1, "diff_hash": "", "questions": [
            question("q-1", "2026-12-20T09:00:00Z", false),
        ] } }),
        Vec::new(),
    );
    let cache = LogCache::default();
    let (version, first) = cache.log(&content, Default::default);
    let (again, second) = cache.log(&content, Default::default);
    assert_eq!((version, again), (log_version(&content), version));
    assert!(Arc::ptr_eq(&first, &second));

    let mut moved = content.clone();
    let mut ai = er_core::ai_state::AiState::clone(&content.ai.state);
    ai.questions = None;
    moved.ai = Arc::new(crate::content::AiSection {
        revision: version + 1,
        written: content.ai.written,
        state: ai,
        reattachment: Arc::clone(&content.ai.reattachment),
        stamp: content.ai.stamp.clone(),
        extras: content.ai.extras.clone(),
    });
    let (next, rebuilt) = cache.log(&moved, || std::iter::once(moved.key).collect());
    assert!(next > version);
    assert!(rebuilt.entries.is_empty());

    let (_, kept) = cache.log(&moved, Default::default);
    assert!(Arc::ptr_eq(&rebuilt, &kept));

    let other = content_with(json!({}), Vec::new());
    let _ = cache.log(&other, || std::iter::once(other.key).collect());
    let (_, fresh) = cache.log(&moved, Default::default);
    assert!(!Arc::ptr_eq(&rebuilt, &fresh));
}

#[test]
fn a_resolve_with_a_time_is_placed_at_it_among_the_replies() {
    let mut root = question("q-1", "2026-12-20T09:00:00Z", true);
    root["resolved_at"] = json!("2026-12-20T10:00:00Z");
    root["resolved_by_commit"] = json!("0123456789abcdef0123456789abcdef01234567");
    let mut reply = question("q-r1", "2026-12-20T11:00:00Z", false);
    reply["in_reply_to"] = json!("q-1");
    let content = content_with(
        json!({ "questions": { "version": 1, "diff_hash": "", "questions": [root, reply] } }),
        Vec::new(),
    );
    let log = log_resource(&content);
    let events: Vec<_> = item(&log, "q-1")
        .events
        .iter()
        .map(|event| (event.kind, event.at.clone()))
        .collect();
    assert_eq!(
        events,
        [
            (
                wire::LogEventKind::Resolved,
                "2026-12-20T10:00:00Z".to_string()
            ),
            (
                wire::LogEventKind::LinkedCommit,
                "2026-12-20T10:00:00Z".to_string()
            ),
            (
                wire::LogEventKind::Reply,
                "2026-12-20T11:00:00Z".to_string()
            ),
        ]
    );
}
