use super::*;
use er_core::knowledge::{PendingKind, PendingKnowledge, ProposalFrom, ProposalTrigger};
use er_core::setup_digest::{SETUP_DIGEST_JSON_BEGIN, SETUP_DIGEST_JSON_END};
use serde_json::json;

const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";
const NOW: &str = "2026-12-20T00:00:00Z";

fn reply(docs: &Value) -> String {
    format!(
        "{SETUP_DIGEST_JSON_BEGIN}\n{}\n{SETUP_DIGEST_JSON_END}",
        json!({"entries": [], "docs": docs})
    )
}

fn parts() -> Vec<(String, Vec<String>)> {
    vec![("ledger/core".to_string(), vec!["crates/core".to_string()])]
}

fn doc(id: &str, source: KnowledgeSource, edited: bool) -> KnowledgeDoc {
    KnowledgeDoc {
        id: id.to_string(),
        title: format!("Doc {id}"),
        body: "Body.".to_string(),
        routes: vec!["src/**".to_string()],
        part: None,
        commit: Some(COMMIT.to_string()),
        checked_at: NOW.to_string(),
        source,
        edited,
        follows_part: false,
        extra: serde_json::Map::new(),
    }
}

#[test]
fn topic_and_part_docs_are_setup_docs_stamped_at_the_commit_read() {
    let parsed = parse_setup_docs(
        &reply(&json!([
            {"topic": "testing", "title": "Tests", "body": "Run `cargo test`.", "routes": ["tests/**", "bad{", "tests/**"]},
            {"topic": "part", "part": "ledger/core", "title": "Core", "body": "The ledger core."},
        ])),
        &parts(),
        COMMIT,
        NOW,
    );

    assert_eq!((parsed.offered, parsed.dropped), (2, 0));
    let testing = &parsed.docs[0];
    assert_eq!(testing.id, setup_doc_id("testing"));
    assert_eq!(testing.routes, ["tests/**"]);
    assert_eq!(testing.source, KnowledgeSource::Setup);
    assert_eq!(testing.commit.as_deref(), Some(COMMIT));
    assert!(!testing.edited && !testing.follows_part && testing.part.is_none());
    let core = &parsed.docs[1];
    assert_eq!(core.id, setup_part_doc_id("ledger/core"));
    assert_eq!(core.part.as_deref(), Some("ledger/core"));
    assert_eq!(core.routes, ["crates/core"]);
    assert!(core.follows_part);
}

#[test]
fn a_doc_that_breaks_the_rules_is_dropped_on_its_own() {
    let parsed = parse_setup_docs(
        &reply(&json!([
            {"topic": "architecture", "title": "Layout", "body": "Crates.", "routes": ["crates/**"]},
            {"topic": "architecture", "title": "Again", "body": "Twice.", "routes": ["crates/**"]},
            {"topic": "history", "title": "Old", "body": "Past.", "routes": ["**"]},
            {"topic": "testing", "title": "No routes", "body": "None.", "routes": ["bad{"]},
            {"topic": "testing", "title": "Missing routes", "body": "None."},
            {"topic": "conventions", "title": "Extra", "body": "x", "routes": ["**"], "enabled": false},
            {"topic": "conventions", "title": "Too big", "body": "x".repeat(MAX_SETUP_DOC_BYTES + 1), "routes": ["**"]},
            {"topic": "conventions", "title": "Empty", "body": "   ", "routes": ["**"]},
            {"topic": "part", "part": "ledger/elsewhere", "title": "Unknown", "body": "x"},
            {"topic": "part", "part": "ledger/core", "title": "Routed", "body": "x", "routes": ["**"]},
            "not an object",
        ])),
        &parts(),
        COMMIT,
        NOW,
    );

    let titles: Vec<&str> = parsed.docs.iter().map(|doc| doc.title.as_str()).collect();
    assert_eq!(titles, ["Layout"]);
    assert_eq!((parsed.offered, parsed.dropped), (11, 10));
}

#[test]
fn a_reply_without_docs_drafts_none() {
    let reply = format!(
        "{SETUP_DIGEST_JSON_BEGIN}\n{}\n{SETUP_DIGEST_JSON_END}",
        json!({"entries": []})
    );
    assert_eq!(
        parse_setup_docs(&reply, &parts(), COMMIT, NOW),
        SetupDocs::default()
    );
    assert_eq!(
        parse_setup_docs("no block", &parts(), COMMIT, NOW),
        SetupDocs::default()
    );
}

#[test]
fn a_rerun_replaces_only_setup_docs_that_were_not_edited() {
    let mut artifact = KnowledgeArtifact::empty("northwind/ledger");
    artifact.docs = vec![
        doc("setup-testing", KnowledgeSource::Setup, false),
        doc("setup-conventions", KnowledgeSource::Setup, true),
        doc("setup-architecture", KnowledgeSource::Setup, false),
        doc("doc-user", KnowledgeSource::User, false),
    ];
    artifact.pending = ["setup-architecture", "setup-conventions"]
        .into_iter()
        .map(|id| PendingKnowledge {
            id: format!("pending-{id}"),
            doc_id: Some(id.to_string()),
            kind: PendingKind::Verify,
            body: None,
            reason: "Checked.".to_string(),
            from: ProposalFrom {
                trigger: ProposalTrigger::ReviewRun,
                run: None,
                pr: Some(7),
                finding_keys: Vec::new(),
                from_contributor: false,
                extra: serde_json::Map::new(),
            },
            created_at: NOW.to_string(),
            extra: serde_json::Map::new(),
        })
        .collect();
    assert!(holds_replaceable(&artifact));
    let mut testing = doc("setup-testing", KnowledgeSource::Setup, false);
    testing.body = "Reread.".to_string();
    let mut conventions = doc("setup-conventions", KnowledgeSource::Setup, false);
    conventions.body = "Would overwrite an edit.".to_string();

    replace_setup_docs(
        &mut artifact,
        vec![
            testing.clone(),
            conventions,
            doc("setup-part-x", KnowledgeSource::Setup, false),
        ],
    );

    let ids: Vec<&str> = artifact.docs.iter().map(|doc| doc.id.as_str()).collect();
    assert_eq!(
        ids,
        [
            "setup-testing",
            "setup-conventions",
            "doc-user",
            "setup-part-x"
        ]
    );
    assert_eq!(artifact.docs[0], testing);
    assert!(artifact.docs[1].edited);
    assert_eq!(artifact.docs[1].body, "Body.");
    let pending: Vec<&str> = artifact
        .pending
        .iter()
        .filter_map(|item| item.doc_id.as_deref())
        .collect();
    assert_eq!(pending, ["setup-conventions"]);
    assert!(artifact.check().is_ok());
}

#[test]
fn listed_parts_skip_parts_with_no_usable_route_and_stop_at_the_cap() {
    let mut parts = PartRoutes::new();
    parts.insert("ledger/empty".to_string(), Vec::new());
    parts.insert("ledger has space".to_string(), vec!["src".to_string()]);
    for n in 0..MAX_SETUP_PART_DOCS + 3 {
        parts.insert(format!("ledger/p{n:02}"), vec![format!("crates/p{n:02}")]);
    }

    let listed = listed_parts(&parts);

    assert_eq!(listed.len(), MAX_SETUP_PART_DOCS);
    assert!(listed
        .iter()
        .all(|(part, routes)| part.starts_with("ledger/p") && !routes.is_empty()));
}
