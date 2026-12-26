use super::*;
use er_core::memory::{MemoryOrigin, MemorySource};
use er_store::kinds::activity::load_journal;

pub(crate) fn entries(store: &ArtifactStore, owner: &str, repo: &str) -> Vec<ActivityEntry> {
    load_journal(owner, repo, store)
        .map(|journal| journal.entries)
        .unwrap_or_default()
}

pub(crate) fn only_entry(store: &ArtifactStore, owner: &str, repo: &str) -> ActivityEntry {
    let mut held = entries(store, owner, repo);
    assert_eq!(held.len(), 1, "{held:#?}");
    held.remove(0)
}

fn memory(id: &str, text: &str, enabled: bool) -> MemoryEntry {
    MemoryEntry {
        id: id.to_string(),
        text: text.to_string(),
        source: MemorySource::User,
        origin: MemoryOrigin::User,
        evidence: Vec::new(),
        enabled,
        created_at: "2026-12-01T00:00:00Z".to_string(),
        updated_at: "2026-12-01T00:00:00Z".to_string(),
        edited: false,
        scope: None,
        kind: None,
        proposal: None,
        extra: serde_json::Map::new(),
    }
}

#[test]
fn a_memory_change_names_its_kind_and_the_ids_it_touched() {
    let before = vec![
        memory("m1", "Sums are bounded", true),
        memory("m2", "x", true),
    ];
    let mut after = before.clone();
    assert_eq!(memory_change(&before, &after), None);
    after[0].enabled = false;
    let change = memory_change(&before, &after).unwrap();
    assert_eq!(change.kind, "memory_disabled");
    assert_eq!(change.subjects, ["m1"]);
    after[0].enabled = true;
    after[0].text = "Ledger sums are bounded".to_string();
    assert_eq!(
        memory_change(&before, &after).unwrap().kind,
        "memory_edited"
    );
    let added = [before.clone(), vec![memory("m3", "y", false)]].concat();
    assert_eq!(memory_change(&before, &added).unwrap().kind, "memory_added");
    let deleted = vec![before[1].clone()];
    let change = memory_change(&before, &deleted).unwrap();
    assert_eq!(
        (change.kind.as_str(), change.subjects),
        ("memory_deleted", vec!["m1".to_string()])
    );
    let mixed = vec![after[0].clone(), memory("m3", "y", false)];
    let change = memory_change(&before, &mixed).unwrap();
    assert_eq!(change.kind, "memory_changed");
    assert_eq!(change.subjects, ["m1", "m2", "m3"]);
}

#[test]
fn a_change_past_the_subject_cap_keeps_the_first_ids() {
    let after: Vec<MemoryEntry> = (0..MAX_SUBJECTS + 7)
        .map(|n| memory(&format!("m{n:03}"), "x", true))
        .collect();
    let change = memory_change(&[], &after).unwrap();
    assert_eq!(change.subjects.len(), MAX_SUBJECTS);
}

#[test]
fn a_journaled_memory_write_records_one_entry_and_a_no_op_none() {
    let dir = tempfile::tempdir().unwrap();
    let store = ArtifactStore::new(dir.path());
    let add = |entries: &mut Vec<MemoryEntry>| {
        if entries.is_empty() {
            entries.push(memory("m1", "Sums are bounded", true));
        }
        Ok(())
    };
    let written = update_memory_journaled(
        &store,
        "northwind",
        "ledger",
        user("add_memory"),
        ActivityResult::Applied,
        add,
    )
    .unwrap();
    assert_eq!(
        written,
        Journaled {
            value: true,
            missed: None
        }
    );
    let again = update_memory_journaled(
        &store,
        "northwind",
        "ledger",
        user("add_memory"),
        ActivityResult::Applied,
        add,
    )
    .unwrap();
    assert!(!again.value);
    let entry = only_entry(&store, "northwind", "ledger");
    assert_eq!(entry.area, ActivityArea::Memory);
    assert_eq!(entry.change.subjects, ["m1"]);
    assert_eq!(entry.trigger, user("add_memory"));
    assert_eq!(entry.result, ActivityResult::Applied);
}

#[test]
fn a_damaged_journal_keeps_the_memory_write_and_reports_the_miss() {
    let dir = tempfile::tempdir().unwrap();
    let store = ArtifactStore::new(dir.path());
    let path = store.path(&er_store::kinds::activity::journal_key("northwind", "ledger").unwrap());
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, b"{ not json").unwrap();
    let written = update_memory_journaled(
        &store,
        "northwind",
        "ledger",
        user("add_memory"),
        ActivityResult::Applied,
        |entries| {
            entries.push(memory("m1", "Sums are bounded", true));
            Ok(())
        },
    )
    .unwrap();
    assert!(written.value);
    assert!(written.missed.unwrap().contains("journal"));
    assert!(er_store::kinds::memory::load_memory("northwind", "ledger", &store).is_some());
    assert_eq!(std::fs::read(&path).unwrap(), b"{ not json");
}

#[test]
fn a_journaled_write_is_refused_under_a_bucket_lock_and_writes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let store = ArtifactStore::new(dir.path().join("store"));
    let bucket = dir.path().join("bucket");
    std::fs::create_dir_all(&bucket).unwrap();
    let guard = store
        .lock_scope(
            &er_store::Scope::dir(&bucket).unwrap(),
            er_store::DEFAULT_LOCK_TIMEOUT,
        )
        .unwrap();
    let result = update_memory_journaled(
        &store,
        "northwind",
        "ledger",
        user("add_memory"),
        ActivityResult::Applied,
        |entries| {
            entries.push(memory("m1", "Sums are bounded", true));
            Ok(())
        },
    );
    assert!(result.is_err());
    let missed = journal_risk_rules(
        &store,
        "northwind",
        "ledger",
        user("rank_importance"),
        Vec::new(),
    )
    .unwrap();
    assert!(!missed.contains(&*dir.path().to_string_lossy()), "{missed}");
    drop(guard);
    assert!(er_store::kinds::memory::load_memory("northwind", "ledger", &store).is_none());
    assert!(entries(&store, "northwind", "ledger").is_empty());
}

#[test]
fn a_risk_rule_write_is_journaled_as_setup() {
    let dir = tempfile::tempdir().unwrap();
    let store = ArtifactStore::new(dir.path());
    assert!(journal_risk_rules(
        &store,
        "northwind",
        "ledger",
        user("rank_importance"),
        Vec::new()
    )
    .is_none());
    let entry = only_entry(&store, "northwind", "ledger");
    assert_eq!(entry.area, ActivityArea::Setup);
    assert_eq!(entry.change.kind, "risk_rules_written");
    assert_eq!(entry.change.subjects, [RISK_RULES_SUBJECT]);
    assert_eq!(entry.trigger, user("rank_importance"));
    assert_eq!(entry.result, ActivityResult::Applied);
}

#[test]
fn a_new_journal_is_started_only_over_a_damaged_one() {
    let dir = tempfile::tempdir().unwrap();
    er_store::root::with_test_storage_root(dir.path(), || {
        let store = er_store::layout::store();
        assert!(start_new_journal("northwind/ledger").is_err());
        journal_risk_rules(
            &store,
            "northwind",
            "ledger",
            user("rank_importance"),
            Vec::new(),
        );
        let error = start_new_journal("northwind/ledger").unwrap_err();
        assert!(error.contains("only over a damaged one"), "{error}");
        assert_eq!(entries(&store, "northwind", "ledger").len(), 1);
        let path =
            store.path(&er_store::kinds::activity::journal_key("northwind", "ledger").unwrap());
        std::fs::write(&path, b"{ not json").unwrap();
        start_new_journal("northwind/ledger").unwrap();
        assert!(entries(&store, "northwind", "ledger").is_empty());
        assert!(start_new_journal("not a repo").is_err());
    });
}
