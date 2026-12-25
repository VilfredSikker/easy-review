use super::*;
use er_core::knowledge::{KnowledgeDoc, KnowledgeSource};
use serde_json::json;
use std::time::Duration;

fn doc(id: &str, body: &str) -> KnowledgeDoc {
    KnowledgeDoc {
        id: id.to_string(),
        title: "Posting entries".to_string(),
        body: body.to_string(),
        routes: vec!["crates/ledger/post/**".to_string()],
        part: None,
        commit: Some("0123456789abcdef0123456789abcdef01234567".to_string()),
        checked_at: "2026-12-01T00:00:00Z".to_string(),
        source: KnowledgeSource::User,
        edited: false,
        follows_part: false,
        extra: serde_json::Map::new(),
    }
}

fn add(store: &ArtifactStore, id: &str, body: &str) -> Result<bool> {
    update_knowledge("northwind", "ledger", store, |artifact| {
        artifact.docs.retain(|held| held.id != id);
        artifact.docs.push(doc(id, body));
        Ok(())
    })
}

fn path(store: &ArtifactStore) -> std::path::PathBuf {
    store.path(&knowledge_key("northwind", "ledger").unwrap())
}

fn write_raw(store: &ArtifactStore, bytes: &[u8]) {
    let path = path(store);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, bytes).unwrap();
}

fn envelope(version: u32, payload: serde_json::Value) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "kind": "knowledge",
        "version": version,
        "written_at": "2026-12-01T00:00:00Z",
        "payload": payload
    }))
    .unwrap()
}

#[test]
fn a_round_trip_writes_the_enveloped_kind_under_the_repo_slug() {
    let dir = tempfile::tempdir().unwrap();
    let store = ArtifactStore::new(dir.path());
    assert!(add(&store, "posting", "Entries post through `ledger::post`.").unwrap());
    let path = path(&store);
    assert_eq!(path.file_name().unwrap(), "knowledge.json");
    assert_eq!(
        path.parent()
            .unwrap()
            .file_name()
            .unwrap()
            .to_str()
            .unwrap(),
        repo_storage_slug("northwind", "ledger")
    );
    let raw: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(raw["kind"], "knowledge");
    assert_eq!(raw["version"], 1);
    assert_eq!(raw["payload"]["repo"], "northwind/ledger");
    let read = read_knowledge("Northwind", "Ledger.git", &store)
        .unwrap()
        .expect("reads back");
    assert_eq!(read.docs[0].id, "posting");
    assert_eq!(load_knowledge("northwind", "ledger", &store), Some(read));
    assert_eq!(read_knowledge("northwind", "other", &store).unwrap(), None);
}

#[test]
fn a_file_that_holds_another_repo_is_refused_for_reads_and_writes() {
    let dir = tempfile::tempdir().unwrap();
    let store = ArtifactStore::new(dir.path());
    write_raw(
        &store,
        &envelope(1, json!({"repo": "contoso/billing", "docs": []})),
    );
    let before = std::fs::read(path(&store)).unwrap();
    assert!(matches!(
        read_knowledge("northwind", "ledger", &store),
        Err(KnowledgeStoreError::ForeignRepo { .. })
    ));
    assert!(load_knowledge("northwind", "ledger", &store).is_none());
    assert!(matches!(
        add(&store, "posting", "mine"),
        Err(KnowledgeStoreError::ForeignRepo { .. })
    ));
    assert_eq!(std::fs::read(path(&store)).unwrap(), before);
}

#[test]
fn a_damaged_file_refuses_every_write_and_stays_on_disk() {
    let mut half = serde_json::to_value(doc("posting", "text")).unwrap();
    half.as_object_mut().unwrap().remove("title");
    let mut dirty = serde_json::to_value(doc("posting", "text")).unwrap();
    dirty["body"] = json!("hidden\u{200B}text");
    let cases: Vec<Vec<u8>> = vec![
        b"{ not json".to_vec(),
        envelope(1, json!({"repo": "northwind/ledger", "docs": [half]})),
        envelope(1, json!({"repo": "northwind/ledger", "docs": [dirty]})),
        envelope(1, json!({"repo": "northwind/ledger", "docs": "none"})),
        envelope(2, json!({"repo": "northwind/ledger"})),
    ];
    for bytes in cases {
        let dir = tempfile::tempdir().unwrap();
        let store = ArtifactStore::new(dir.path());
        write_raw(&store, &bytes);
        assert!(matches!(
            read_knowledge("northwind", "ledger", &store),
            Err(KnowledgeStoreError::Unreadable(_))
        ));
        let error = add(&store, "other", "mine").unwrap_err();
        assert!(
            matches!(error, KnowledgeStoreError::Unreadable(_)),
            "{error}"
        );
        assert!(error.to_string().contains("nothing is written over it"));
        let key = knowledge_key("northwind", "ledger").unwrap();
        let guard = store.lock_scope(key.scope(), DEFAULT_LOCK_TIMEOUT).unwrap();
        let replace = KnowledgeArtifact::empty("northwind/ledger");
        assert!(write_knowledge_locked(&store, &guard, "northwind", "ledger", replace).is_err());
        drop(guard);
        assert_eq!(std::fs::read(path(&store)).unwrap(), bytes);
    }
}

#[test]
fn the_lenient_load_keeps_the_entries_that_parse() {
    let dir = tempfile::tempdir().unwrap();
    let store = ArtifactStore::new(dir.path());
    let good = serde_json::to_value(doc("posting", "text")).unwrap();
    write_raw(
        &store,
        &envelope(
            1,
            json!({"repo": "northwind/ledger", "docs": [good, {"id": "half"}]}),
        ),
    );
    let loaded = load_knowledge("northwind", "ledger", &store).expect("loads");
    assert_eq!(loaded.docs.len(), 1);
    assert_eq!(loaded.unread.len(), 1);
}

#[test]
fn unknown_fields_from_a_newer_writer_survive_a_write() {
    let dir = tempfile::tempdir().unwrap();
    let store = ArtifactStore::new(dir.path());
    let mut newer = serde_json::to_value(doc("refunds", "Refunds reverse a posting.")).unwrap();
    newer["source"] = json!("crawler");
    newer["confidence"] = json!({"score": 0.5});
    write_raw(
        &store,
        &envelope(
            1,
            json!({
                "repo": "northwind/ledger",
                "docs": [newer.clone()],
                "settings": {"stale_threshold_pct": 30, "aging_pct": 10},
                "layout": "v2"
            }),
        ),
    );
    assert!(add(&store, "posting", "Entries post.").unwrap());
    let raw: serde_json::Value =
        serde_json::from_slice(&std::fs::read(path(&store)).unwrap()).unwrap();
    let payload = &raw["payload"];
    assert_eq!(payload["docs"][0], newer);
    assert_eq!(payload["docs"][1]["id"], "posting");
    assert_eq!(payload["settings"]["aging_pct"], 10);
    assert_eq!(payload["layout"], "v2");
}

#[test]
fn an_unchanged_write_leaves_the_mtime_alone() {
    let dir = tempfile::tempdir().unwrap();
    let store = ArtifactStore::new(dir.path());
    assert!(add(&store, "posting", "Entries post.").unwrap());
    let before = std::fs::metadata(path(&store)).unwrap().modified().unwrap();
    let bytes = std::fs::read(path(&store)).unwrap();
    std::thread::sleep(Duration::from_millis(1100));
    assert!(!add(&store, "posting", "Entries post.").unwrap());
    assert!(!update_knowledge("Northwind", "ledger.git", &store, |_| Ok(())).unwrap());
    assert_eq!(
        std::fs::metadata(path(&store)).unwrap().modified().unwrap(),
        before
    );
    assert_eq!(std::fs::read(path(&store)).unwrap(), bytes);
    assert!(add(&store, "posting", "Entries post twice.").unwrap());
}

#[test]
fn a_value_over_the_rules_is_refused_and_writes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let store = ArtifactStore::new(dir.path());
    let error = add(&store, "posting", &"a".repeat(32 * 1024 + 1)).unwrap_err();
    assert!(matches!(error, KnowledgeStoreError::Invalid(_)), "{error}");
    assert!(!path(&store).exists());
    let error = update_knowledge("northwind", "ledger", &store, |artifact| {
        let mut bad = doc("posting", "text");
        bad.routes = vec!["crates/{ledger".to_string()];
        artifact.docs.push(bad);
        Ok(())
    })
    .unwrap_err();
    assert!(matches!(error, KnowledgeStoreError::Invalid(_)), "{error}");
    assert!(!path(&store).exists());
}

#[test]
fn a_locked_write_needs_the_repo_guard() {
    let dir = tempfile::tempdir().unwrap();
    let store = ArtifactStore::new(dir.path());
    let other = Scope::Repo {
        repo: Slug::new(&repo_storage_slug("contoso", "billing")).unwrap(),
    };
    let wrong = store.lock_scope(&other, DEFAULT_LOCK_TIMEOUT).unwrap();
    let mut artifact = KnowledgeArtifact::empty("northwind/ledger");
    artifact.docs.push(doc("posting", "text"));
    assert!(matches!(
        write_knowledge_locked(&store, &wrong, "northwind", "ledger", artifact.clone()),
        Err(KnowledgeStoreError::Store(_))
    ));
    drop(wrong);
    let key = knowledge_key("northwind", "ledger").unwrap();
    let guard = store.lock_scope(key.scope(), DEFAULT_LOCK_TIMEOUT).unwrap();
    assert!(write_knowledge_locked(&store, &guard, "northwind", "ledger", artifact).unwrap());
}
