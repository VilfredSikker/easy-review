use std::sync::Arc;

use er_protocol as wire;
use serde_json::json;

use super::log_resource;
use super::tests::{commit, content_with, item, question};
use crate::content::LoadedDiff;
use crate::content::TabContent;
use crate::front_end::TabKey;

const SHA_A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const SHA_B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

fn naming(hash: &str, date: &str, items: &[&str]) -> er_git::CommitInfo {
    let mut named = commit(hash, date);
    named.er_items = items.iter().map(ToString::to_string).collect();
    named
}

fn questions(rows: Vec<serde_json::Value>) -> serde_json::Value {
    json!({ "questions": { "version": 1, "diff_hash": "", "questions": rows } })
}

fn resolved_by(id: &str, sha: &str) -> serde_json::Value {
    let mut row = question(id, "2026-12-20T09:00:00Z", true);
    row["resolved_at"] = json!("2026-12-20T12:00:00Z");
    row["resolved_by_commit"] = json!(sha);
    row
}

fn links(log: &wire::Log, id: &str) -> Vec<(String, String)> {
    item(log, id)
        .events
        .iter()
        .filter(|event| event.kind == wire::LogEventKind::LinkedCommit)
        .map(|event| (event.commit.clone().unwrap_or_default(), event.at.clone()))
        .collect()
}

fn linked_items(log: &wire::Log) -> Vec<(String, Vec<String>)> {
    log.entries
        .iter()
        .filter_map(|entry| match entry {
            wire::LogEntry::Commit(commit) => Some((commit.sha.clone(), commit.items.clone())),
            wire::LogEntry::Item(_) => None,
        })
        .collect()
}

#[test]
fn an_mcp_resolve_links_its_commit_at_the_time_the_commit_was_made() {
    let content = content_with(
        questions(vec![resolved_by("q-1", SHA_A)]),
        vec![commit(SHA_A, "2026-12-20T11:00:00Z")],
    );
    let log = log_resource(&content);
    assert_eq!(
        links(&log, "q-1"),
        [(SHA_A.to_string(), "2026-12-20T11:00:00Z".to_string())]
    );
    assert_eq!(
        linked_items(&log),
        [(SHA_A.to_string(), vec!["q-1".to_string()])]
    );
    assert_eq!(item(&log, "q-1").status, wire::LogStatus::Resolved);
}

#[test]
fn an_mcp_resolve_whose_commit_the_tab_does_not_list_is_linked_at_the_resolve() {
    let content = content_with(questions(vec![resolved_by("q-1", SHA_B)]), Vec::new());
    let log = log_resource(&content);
    assert_eq!(
        links(&log, "q-1"),
        [(SHA_B.to_string(), "2026-12-20T12:00:00Z".to_string())]
    );
}

#[test]
fn a_stored_commit_that_is_not_a_whole_sha_links_nothing() {
    let content = content_with(
        questions(vec![
            resolved_by("q-prefix", "aaaaaaa"),
            resolved_by("q-ref", "HEAD~1"),
            resolved_by("q-long", &"a".repeat(41)),
        ]),
        vec![commit(SHA_A, "2026-12-20T11:00:00Z")],
    );
    let log = log_resource(&content);
    for id in ["q-prefix", "q-ref", "q-long"] {
        assert!(links(&log, id).is_empty(), "{id} linked a commit");
    }
    assert_eq!(linked_items(&log), [(SHA_A.to_string(), Vec::new())]);
}

#[test]
fn a_reopened_item_keeps_no_link_to_the_commit_it_was_resolved_by() {
    let mut reopened = resolved_by("q-1", SHA_A);
    reopened["resolved"] = json!(false);
    let content = content_with(
        questions(vec![reopened]),
        vec![commit(SHA_A, "2026-12-20T11:00:00Z")],
    );
    assert!(links(&log_resource(&content), "q-1").is_empty());
}

#[test]
fn a_trailer_links_the_one_item_it_names_and_changes_no_status() {
    let content = content_with(
        questions(vec![
            question("q-1", "2026-12-20T09:00:00Z", false),
            question("q-2", "2026-12-20T09:30:00Z", false),
        ]),
        vec![naming(SHA_A, "2026-12-20T11:00:00Z", &["q-1", "q-gone"])],
    );
    let log = log_resource(&content);
    assert_eq!(
        links(&log, "q-1"),
        [(SHA_A.to_string(), "2026-12-20T11:00:00Z".to_string())]
    );
    assert!(links(&log, "q-2").is_empty());
    assert_eq!(item(&log, "q-1").status, wire::LogStatus::Open);
    assert_eq!(
        linked_items(&log),
        [(SHA_A.to_string(), vec!["q-1".to_string()])]
    );
}

#[test]
fn a_trailer_naming_a_reply_or_an_id_two_items_share_links_nothing() {
    let mut reply = question("q-r1", "2026-12-20T10:00:00Z", false);
    reply["in_reply_to"] = json!("q-1");
    let content = content_with(
        json!({
            "questions": { "version": 1, "diff_hash": "", "questions": [
                question("q-1", "2026-12-20T09:00:00Z", false),
                question("shared", "2026-12-20T09:00:00Z", false),
                reply,
            ] },
            "comments": { "version": 1, "diff_hash": "", "comments": [
                { "id": "shared", "timestamp": "2026-12-20T09:00:00Z", "file": "src/a.rs",
                  "hunk_index": null, "line_start": 3, "comment": "c", "source": "github",
                  "author": "reviewer" },
            ] },
        }),
        vec![naming(SHA_A, "2026-12-20T11:00:00Z", &["q-r1", "shared"])],
    );
    let log = log_resource(&content);
    assert!(links(&log, "q-1").is_empty());
    let shared_links = log
        .entries
        .iter()
        .filter_map(|entry| match entry {
            wire::LogEntry::Item(item) if item.id == "shared" => Some(item.events.iter()),
            _ => None,
        })
        .flatten()
        .filter(|event| event.kind == wire::LogEventKind::LinkedCommit)
        .count();
    assert_eq!(shared_links, 0);
    assert_eq!(linked_items(&log), [(SHA_A.to_string(), Vec::new())]);
}

#[test]
fn a_trailer_links_a_finding_only_from_a_commit_made_after_its_review() {
    let content = content_with(
        json!({
            "review": { "version": 1, "diff_hash": "h", "created_at": "2026-12-20T10:00:00Z",
                "files": { "src/a.rs": { "risk": "low", "findings": [
                    { "id": "f-1", "severity": "high", "title": "A bug", "confidence": "confirmed",
                      "line_start": 3 },
                ] } } },
        }),
        vec![
            naming(SHA_B, "2026-12-20T11:00:00Z", &["f-1"]),
            naming(SHA_A, "2026-12-20T09:00:00Z", &["f-1"]),
        ],
    );
    let log = log_resource(&content);
    assert_eq!(
        links(&log, "f-1"),
        [(SHA_B.to_string(), "2026-12-20T11:00:00Z".to_string())]
    );
}

#[test]
fn a_finding_trailer_on_a_commit_with_no_readable_time_links_nothing() {
    let content = content_with(
        json!({
            "review": { "version": 1, "diff_hash": "h", "created_at": "2026-12-20T10:00:00Z",
                "files": { "src/a.rs": { "risk": "low", "findings": [
                    { "id": "f-1", "severity": "high", "title": "A bug", "confidence": "confirmed",
                      "line_start": 3 },
                ] } } },
        }),
        vec![naming(SHA_A, "", &["f-1"])],
    );
    assert!(links(&log_resource(&content), "f-1").is_empty());
}

#[test]
fn a_commit_named_by_both_the_resolve_and_a_trailer_is_one_link() {
    let content = content_with(
        questions(vec![resolved_by("q-1", SHA_A)]),
        vec![naming(SHA_A, "2026-12-20T11:00:00Z", &["q-1"])],
    );
    let log = log_resource(&content);
    assert_eq!(links(&log, "q-1").len(), 1);
    assert_eq!(
        linked_items(&log),
        [(SHA_A.to_string(), vec!["q-1".to_string()])]
    );
}

#[test]
fn a_trailer_on_a_local_branch_commit_links_its_item() {
    let mut loaded = crate::content_tests::loaded_tab("/repo");
    loaded.ai.questions = Some(
        serde_json::from_value(
            questions(vec![question("q-1", "2026-12-20T09:00:00Z", false)])["questions"].clone(),
        )
        .unwrap(),
    );
    let LoadedDiff::Fresh { meta, .. } = &mut loaded.diff else {
        panic!("a loaded tab carries a fresh diff");
    };
    Arc::get_mut(meta).unwrap().commits = vec![er_git::history::ScrollerCommit {
        sha: SHA_A.to_string(),
        title: "Answer it".to_string(),
        author: "dev".to_string(),
        committed_at: "2026-12-20T11:00:00Z".to_string(),
        additions: None,
        deletions: None,
        unpushed: true,
        er_items: vec!["q-1".to_string()],
    }];
    let content = TabContent::from_loaded(TabKey::next(), *loaded, 1);
    let log = log_resource(&content);
    assert_eq!(
        links(&log, "q-1"),
        [(SHA_A.to_string(), "2026-12-20T11:00:00Z".to_string())]
    );
}
