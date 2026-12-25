use super::*;
use crate::activity::tests::entries;
use crate::knowledge::{NewDoc, VERIFY_REASON};
use er_core::activity::{ActivityResult, ActivityTrigger};
use er_core::knowledge::PendingKind;
use er_store::kinds::knowledge::knowledge_key;
use serde_json::json;

const OWNER: &str = "northwind";
const REPO: &str = "ledger";
const STAMP: &str = "0123456789abcdef0123456789abcdef01234567";

fn store() -> (tempfile::TempDir, ArtifactStore) {
    let dir = tempfile::tempdir().unwrap();
    let store = ArtifactStore::new(dir.path());
    (dir, store)
}

fn seed_doc(store: &ArtifactStore) -> String {
    KnowledgeRepo::new(store, OWNER, REPO)
        .create_doc(
            crate::activity::user("knowledge_test"),
            NewDoc {
                title: "Posting".to_string(),
                body: "Entries post through the ledger journal.".to_string(),
                routes: vec!["crates/ledger/post/**".to_string()],
                part: None,
                follows_part: false,
                source: KnowledgeSource::Setup,
                commit: Some(STAMP.to_string()),
            },
        )
        .unwrap()
        .value
}

fn file_bytes(store: &ArtifactStore) -> Option<Vec<u8>> {
    std::fs::read(store.path(&knowledge_key(OWNER, REPO).unwrap())).ok()
}

#[test]
fn an_empty_repo_reads_no_docs() {
    let (_dir, store) = store();
    let read = knowledge_docs(&store, OWNER, REPO).unwrap();
    assert!(read.docs.is_empty());
    assert_eq!(read.pending, 0);
    assert_eq!(read.stale_threshold_pct, 30);
}

#[test]
fn knowledge_docs_carry_routes_the_stamp_and_unknown_freshness() {
    let (_dir, store) = store();
    let id = seed_doc(&store);
    let read = knowledge_docs(&store, OWNER, REPO).unwrap();
    let value = serde_json::to_value(&read).unwrap();
    assert_eq!(value["docs"][0]["id"], id.as_str());
    assert_eq!(value["docs"][0]["routes"], json!(["crates/ledger/post/**"]));
    assert_eq!(value["docs"][0]["stamp"], STAMP);
    assert_eq!(value["docs"][0]["source"], "setup");
    assert_eq!(value["docs"][0]["freshness"], "unknown");
}

#[test]
fn a_propose_queues_every_item_as_pending_and_journals_each_as_waiting() {
    let (_dir, store) = store();
    let doc = seed_doc(&store);
    let proposed = propose_knowledge(
        &store,
        OWNER,
        REPO,
        vec![
            json!({ "doc_id": doc, "verify": true }),
            json!({
                "doc_id": doc,
                "section": "Reversals",
                "body": "Reversals\u{200B} post a mirrored entry.",
                "reason": "The reversal path changed",
            }),
            json!({ "body": "Ledger exports run nightly.", "reason": "No doc covers exports" }),
        ],
    )
    .unwrap();
    assert_eq!(proposed.missed, None);
    let kinds: Vec<PendingKind> = proposed.value.iter().map(|p| p.kind.clone()).collect();
    assert_eq!(
        kinds,
        [
            PendingKind::Verify,
            PendingKind::Content,
            PendingKind::NewDoc
        ]
    );
    assert_eq!(proposed.value[0].reason, VERIFY_REASON);
    assert_eq!(
        proposed.value[1].body.as_deref(),
        Some("Reversals post a mirrored entry.")
    );
    assert_eq!(
        proposed.value[1].reason,
        "Reversals: The reversal path changed"
    );
    assert!(proposed
        .value
        .iter()
        .all(|p| p.from.trigger == ProposalTrigger::Mcp && p.from.from_contributor));

    let held = KnowledgeRepo::new(&store, OWNER, REPO).read().unwrap();
    assert_eq!(held.pending, proposed.value);
    assert_eq!(held.docs[0].commit.as_deref(), Some(STAMP));
    assert!(!held.docs[0].edited);

    let journal: Vec<_> = entries(&store, OWNER, REPO)
        .into_iter()
        .filter(|entry| entry.change.kind == "knowledge_proposed")
        .collect();
    assert_eq!(journal.len(), 3);
    for (entry, item) in journal.iter().zip(&proposed.value) {
        assert_eq!(entry.result, ActivityResult::Waiting);
        assert_eq!(
            entry.trigger,
            ActivityTrigger::Mcp {
                tool: PROPOSE_TOOL.to_string()
            }
        );
        assert_eq!(entry.change.subjects[0], item.id);
    }
}

#[test]
fn a_bad_item_refuses_the_whole_call_and_writes_nothing() {
    let (_dir, store) = store();
    let doc = seed_doc(&store);
    let before = file_bytes(&store);
    let journal_before = entries(&store, OWNER, REPO).len();
    let good = json!({ "body": "Ledger exports run nightly.", "reason": "No doc covers exports" });
    for items in [
        vec![],
        vec![
            good.clone(),
            json!({ "doc_id": "doc-missing", "verify": true }),
        ],
        vec![
            good.clone(),
            json!({ "body": "x", "reason": "y", "evidence": ["src/a.rs::leak"] }),
        ],
        vec![
            good.clone(),
            json!({ "body": "x", "reason": "y", "tone": "urgent" }),
        ],
        vec![json!({ "doc_id": doc, "verify": true, "body": "x" })],
        vec![good.clone(); 6],
    ] {
        let error = propose_knowledge(&store, OWNER, REPO, items.clone()).unwrap_err();
        assert!(!format!("{error:#}").is_empty(), "{items:?}");
        assert_eq!(file_bytes(&store), before, "{items:?}");
        assert_eq!(
            entries(&store, OWNER, REPO).len(),
            journal_before,
            "{items:?}"
        );
    }
}

#[test]
fn the_same_ask_waiting_already_is_refused() {
    let (_dir, store) = store();
    let doc = seed_doc(&store);
    let verify = json!({ "doc_id": doc, "verify": true });
    propose_knowledge(&store, OWNER, REPO, vec![verify.clone()]).unwrap();
    let before = file_bytes(&store);
    let error = propose_knowledge(&store, OWNER, REPO, vec![verify]).unwrap_err();
    assert!(
        format!("{error:#}").contains("already waiting"),
        "{error:#}"
    );
    assert_eq!(file_bytes(&store), before);
}

#[test]
fn the_pending_cap_refuses_the_call() {
    let (_dir, store) = store();
    for n in 0..er_core::knowledge::MAX_PENDING {
        propose_knowledge(
            &store,
            OWNER,
            REPO,
            vec![json!({ "body": format!("Note {n} on exports."), "reason": "No doc covers it" })],
        )
        .unwrap();
    }
    let before = file_bytes(&store);
    let error = propose_knowledge(
        &store,
        OWNER,
        REPO,
        vec![json!({ "body": "One more note.", "reason": "No doc covers it" })],
    )
    .unwrap_err();
    assert!(format!("{error:#}").contains("ask the user"), "{error:#}");
    assert_eq!(file_bytes(&store), before);
}

#[test]
fn a_damaged_file_refuses_read_and_propose() {
    let (_dir, store) = store();
    let path = store.path(&knowledge_key(OWNER, REPO).unwrap());
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(
        &path,
        b"{ \"kind\": \"knowledge\", \"version\": 1, \"payload\": [",
    )
    .unwrap();
    assert!(knowledge_docs(&store, OWNER, REPO).is_err());
    let error = propose_knowledge(
        &store,
        OWNER,
        REPO,
        vec![json!({ "body": "Exports run nightly.", "reason": "No doc covers it" })],
    )
    .unwrap_err();
    assert!(format!("{error:#}").contains("damaged"), "{error:#}");
    assert_eq!(
        std::fs::read(&path).unwrap(),
        b"{ \"kind\": \"knowledge\", \"version\": 1, \"payload\": [".to_vec()
    );
}
