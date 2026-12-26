use super::*;
use crate::kinds::activity::{journal_key, JournalDamage};
use crate::kinds::knowledge::knowledge_key;
use crate::kinds::memory::{load_memory, try_update_memory};
use er_core::activity::{ActivityArea, ActivityChange, ActivityResult, ActivityTrigger};
use er_core::knowledge::{KnowledgeDoc, KnowledgeSource};
use er_core::memory::{MemoryOrigin, MemorySource};

fn memory_entry(id: &str) -> MemoryEntry {
    MemoryEntry {
        id: id.to_string(),
        text: "Ledger postings balance per currency.".to_string(),
        source: MemorySource::User,
        origin: MemoryOrigin::User,
        evidence: Vec::new(),
        enabled: true,
        created_at: "2026-12-01T00:00:00Z".to_string(),
        updated_at: "2026-12-01T00:00:00Z".to_string(),
        edited: false,
        scope: None,
        kind: None,
        proposal: None,
        extra: serde_json::Map::new(),
    }
}

fn journal_entry(area: ActivityArea, subject: &str) -> ActivityEntry {
    ActivityEntry::new(
        area,
        ActivityChange::new("added", vec![subject.to_string()]),
        ActivityTrigger::User {
            action: "add".to_string(),
        },
        ActivityResult::Applied,
    )
}

fn doc(id: &str) -> KnowledgeDoc {
    KnowledgeDoc {
        id: id.to_string(),
        title: "Posting entries".to_string(),
        body: "Entries post through `ledger::post`.".to_string(),
        routes: vec!["crates/ledger/post/**".to_string()],
        part: None,
        commit: None,
        checked_at: "2026-12-01T00:00:00Z".to_string(),
        source: KnowledgeSource::User,
        edited: false,
        follows_part: false,
        extra: serde_json::Map::new(),
    }
}

#[test]
fn a_memory_write_and_its_entry_land_under_one_lock() {
    let dir = tempfile::tempdir().unwrap();
    let store = ArtifactStore::new(dir.path());
    let id = with_repo_lock(&store, "northwind", "ledger", |txn| {
        let scope = txn.guard.scope().clone();
        assert!(matches!(
            store.lock_scope(&scope, DEFAULT_LOCK_TIMEOUT),
            Err(StoreError::AlreadyLocked { .. })
        ));
        assert!(txn.update_memory(|entries| entries.push(memory_entry("m1")))?);
        let id = txn.journal(journal_entry(ActivityArea::Memory, "m1"))?;
        anyhow::Ok(id)
    })
    .unwrap();
    let memory = load_memory("northwind", "ledger", &store).unwrap();
    assert_eq!(memory.entries[0].id, "m1");
    let journal = crate::kinds::activity::read_journal("northwind", "ledger", &store)
        .unwrap()
        .unwrap();
    assert_eq!(journal.entries.len(), 1);
    assert_eq!(journal.entries[0].id, id);
    assert_eq!(journal.entries[0].area, ActivityArea::Memory);
}

#[test]
fn a_damaged_journal_leaves_the_memory_write_applied() {
    let dir = tempfile::tempdir().unwrap();
    let store = ArtifactStore::new(dir.path());
    let journal_path = store.path(&journal_key("northwind", "ledger").unwrap());
    std::fs::create_dir_all(journal_path.parent().unwrap()).unwrap();
    std::fs::write(&journal_path, b"{ not json").unwrap();
    let journaled = with_repo_lock(&store, "northwind", "ledger", |txn| {
        txn.update_memory(|entries| entries.push(memory_entry("m1")))?;
        anyhow::Ok(txn.journal(journal_entry(ActivityArea::Memory, "m1")))
    })
    .unwrap();
    assert!(matches!(
        journaled,
        Err(JournalError::JournalDamaged(JournalDamage::Unreadable(_)))
    ));
    let memory = load_memory("northwind", "ledger", &store).unwrap();
    assert_eq!(memory.entries.len(), 1);
    assert_eq!(std::fs::read(&journal_path).unwrap(), b"{ not json");
}

#[test]
fn knowledge_and_its_entry_land_under_one_lock() {
    let dir = tempfile::tempdir().unwrap();
    let store = ArtifactStore::new(dir.path());
    with_repo_lock(&store, "northwind", "ledger", |txn| {
        assert!(txn
            .update_knowledge(|artifact| {
                artifact.docs.push(doc("posting"));
                Ok(())
            })
            .map_err(anyhow::Error::from)?);
        txn.journal(journal_entry(ActivityArea::Knowledge, "posting"))?;
        anyhow::Ok(())
    })
    .unwrap();
    assert!(store.exists(&knowledge_key("northwind", "ledger").unwrap()));
    let knowledge = crate::kinds::knowledge::read_knowledge("northwind", "ledger", &store)
        .unwrap()
        .unwrap();
    assert_eq!(knowledge.docs[0].id, "posting");
    let journal = crate::kinds::activity::load_journal("northwind", "ledger", &store).unwrap();
    assert_eq!(journal.entries[0].area, ActivityArea::Knowledge);
}

#[test]
fn two_threads_appending_five_hundred_each_lose_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let store = ArtifactStore::new(dir.path());
    let handles: Vec<_> = ["a", "b"]
        .into_iter()
        .map(|side| {
            let store = store.clone();
            std::thread::spawn(move || {
                for n in 0..500 {
                    loop {
                        let appended = with_repo_lock(&store, "northwind", "ledger", |txn| {
                            txn.journal(journal_entry(ActivityArea::Memory, &format!("{side}{n}")))
                        });
                        match appended {
                            Ok(_) => break,
                            Err(JournalError::Store(StoreError::Locked { .. })) => {}
                            Err(error) => panic!("{error}"),
                        }
                    }
                    std::thread::yield_now();
                }
            })
        })
        .collect();
    for handle in handles {
        handle.join().unwrap();
    }
    let journal = crate::kinds::activity::read_journal("northwind", "ledger", &store)
        .unwrap()
        .unwrap();
    assert_eq!(journal.entries.len(), 1000);
    for side in ["a", "b"] {
        let held: Vec<&str> = journal
            .entries
            .iter()
            .filter_map(|e| e.change.subjects[0].strip_prefix(side))
            .collect();
        assert_eq!(held.len(), 500, "{side}");
        let expected: Vec<String> = (0..500).map(|n| n.to_string()).collect();
        assert_eq!(held, expected, "{side} keeps its order");
    }
}

#[test]
fn a_failed_change_writes_nothing_and_releases_the_lock() {
    let dir = tempfile::tempdir().unwrap();
    let store = ArtifactStore::new(dir.path());
    let result = try_update_memory("northwind", "ledger", &store, |entries| {
        entries.push(memory_entry("m1"));
        anyhow::bail!("refused")
    });
    assert!(result.is_err());
    assert!(load_memory("northwind", "ledger", &store).is_none());
    with_repo_lock(&store, "northwind", "ledger", |txn| {
        txn.update_memory(|entries| entries.push(memory_entry("m1")))
    })
    .unwrap();
    assert!(load_memory("northwind", "ledger", &store).is_some());
}

#[test]
fn a_repo_transaction_is_refused_under_a_bucket_lock() {
    let dir = tempfile::tempdir().unwrap();
    let store = ArtifactStore::new(dir.path().join("store"));
    let bucket = dir.path().join("northwind-ledger-bucket");
    std::fs::create_dir_all(&bucket).unwrap();
    let scope = Scope::dir(&bucket).unwrap();
    let held = store.lock_scope(&scope, DEFAULT_LOCK_TIMEOUT).unwrap();
    let result = with_repo_lock(&store, "northwind", "ledger", |txn| {
        anyhow::Ok(txn.journal(journal_entry(ActivityArea::Memory, "m1"))?)
    });
    let error = result.unwrap_err();
    assert!(matches!(
        error.downcast_ref::<StoreError>(),
        Some(StoreError::AlreadyLocked { .. })
    ));
    assert!(!store
        .path(&journal_key("northwind", "ledger").unwrap())
        .exists());
    drop(held);
    with_repo_lock(&store, "northwind", "ledger", |txn| {
        anyhow::Ok(txn.journal(journal_entry(ActivityArea::Memory, "m1"))?)
    })
    .unwrap();
}

#[test]
fn a_read_tally_lands_in_the_journal_and_keeps_its_entries() {
    let dir = tempfile::tempdir().unwrap();
    let store = ArtifactStore::new(dir.path());
    with_repo_lock(&store, "northwind", "ledger", |txn| {
        txn.journal(journal_entry(ActivityArea::Memory, "m1"))?;
        txn.record_reads(er_core::activity::ReadTally::new(
            "run-1",
            Some(7),
            "review",
            vec![er_core::activity::DocRead::new("doc-posting", false)],
            vec!["m1".to_string()],
        ))?;
        anyhow::Ok(())
    })
    .unwrap();
    let journal = crate::kinds::activity::read_journal("northwind", "ledger", &store)
        .unwrap()
        .unwrap();
    assert_eq!(journal.entries.len(), 1);
    let tallies: Vec<_> = journal.tallies().collect();
    assert_eq!(tallies.len(), 1);
    assert_eq!(tallies[0].memory, ["m1"]);
    assert_eq!(tallies[0].pr, Some(7));
}
