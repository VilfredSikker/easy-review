use super::*;
use er_core::activity::{ActivityArea, ActivityChange, ActivityResult, ActivityTrigger};
use serde_json::json;

fn entry(subject: &str) -> ActivityEntry {
    ActivityEntry::new(
        ActivityArea::Knowledge,
        ActivityChange::new("doc_added", vec![subject.to_string()]),
        ActivityTrigger::User {
            action: "create_doc".to_string(),
        },
        ActivityResult::Applied,
    )
}

fn append(store: &ArtifactStore, subject: &str) -> Result<String> {
    let key = journal_key("northwind", "ledger")?;
    let guard = store.lock_scope(key.scope(), DEFAULT_LOCK_TIMEOUT)?;
    append_journal_locked(store, &guard, "northwind", "ledger", entry(subject))
}

fn path(store: &ArtifactStore) -> std::path::PathBuf {
    store.path(&journal_key("northwind", "ledger").unwrap())
}

fn write_raw(store: &ArtifactStore, bytes: &[u8]) {
    let path = path(store);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, bytes).unwrap();
}

#[test]
fn an_append_writes_the_enveloped_kind_under_the_repo_slug() {
    let dir = tempfile::tempdir().unwrap();
    let store = ArtifactStore::new(dir.path());
    let id = append(&store, "posting").unwrap();
    let path = path(&store);
    assert_eq!(path.file_name().unwrap(), "activity.json");
    assert_eq!(
        path.parent().unwrap().file_name().unwrap(),
        repo_storage_slug("northwind", "ledger").as_str()
    );
    let raw: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(raw["kind"], "activity");
    assert_eq!(raw["version"], 1);
    assert_eq!(raw["payload"]["repo"], "northwind/ledger");
    let journal = read_journal("northwind", "ledger", &store)
        .unwrap()
        .unwrap();
    assert_eq!(journal.entries.len(), 1);
    assert_eq!(journal.entries[0].id, id);
    assert_eq!(journal.entries[0].change.subjects, vec!["posting"]);
}

#[test]
fn a_damaged_journal_refuses_appends_and_keeps_its_bytes() {
    let dir = tempfile::tempdir().unwrap();
    let store = ArtifactStore::new(dir.path());
    write_raw(&store, b"{ not json");
    let error = append(&store, "posting").unwrap_err();
    assert!(matches!(
        error,
        JournalError::JournalDamaged(JournalDamage::Unreadable(Unreadable::Malformed(_)))
    ));
    assert!(error.to_string().contains("until a new journal is started"));
    assert_eq!(std::fs::read(path(&store)).unwrap(), b"{ not json");
    assert!(read_journal("northwind", "ledger", &store).is_err());
    assert!(load_journal("northwind", "ledger", &store).is_none());
}

#[test]
fn an_entry_that_does_not_parse_blocks_appends_but_shows_the_rest() {
    let dir = tempfile::tempdir().unwrap();
    let store = ArtifactStore::new(dir.path());
    append(&store, "posting").unwrap();
    let mut raw: serde_json::Value =
        serde_json::from_slice(&std::fs::read(path(&store)).unwrap()).unwrap();
    raw["payload"]["entries"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id": "broken"}));
    let bytes = serde_json::to_vec(&raw).unwrap();
    write_raw(&store, &bytes);
    assert!(matches!(
        append(&store, "accounts"),
        Err(JournalError::JournalDamaged(_))
    ));
    assert_eq!(std::fs::read(path(&store)).unwrap(), bytes);
    let shown = load_journal("northwind", "ledger", &store).unwrap();
    assert_eq!(shown.entries.len(), 1);
}

#[test]
fn a_journal_that_names_another_repo_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let store = ArtifactStore::new(dir.path());
    let key = journal_key("northwind", "ledger").unwrap();
    let guard = store.lock_scope(key.scope(), DEFAULT_LOCK_TIMEOUT).unwrap();
    store
        .write_durable_locked(&guard, &key, &ActivityJournal::empty("acme/ledger"))
        .unwrap();
    drop(guard);
    assert!(matches!(
        append(&store, "posting"),
        Err(JournalError::JournalDamaged(
            JournalDamage::ForeignRepo { .. }
        ))
    ));
    assert!(load_journal("northwind", "ledger", &store).is_none());
}

#[test]
fn starting_a_new_journal_replaces_a_damaged_one_and_appends_resume() {
    let dir = tempfile::tempdir().unwrap();
    let store = ArtifactStore::new(dir.path());
    write_raw(&store, b"{ not json");
    start_new_journal("northwind", "ledger", &store).unwrap();
    let journal = read_journal("northwind", "ledger", &store)
        .unwrap()
        .unwrap();
    assert!(journal.entries.is_empty());
    assert_eq!(journal.repo, "northwind/ledger");
    append(&store, "posting").unwrap();
    let journal = read_journal("northwind", "ledger", &store)
        .unwrap()
        .unwrap();
    assert_eq!(journal.entries.len(), 1);
}

#[test]
fn an_invalid_entry_is_refused_and_nothing_is_written() {
    let dir = tempfile::tempdir().unwrap();
    let store = ArtifactStore::new(dir.path());
    let key = journal_key("northwind", "ledger").unwrap();
    let guard = store.lock_scope(key.scope(), DEFAULT_LOCK_TIMEOUT).unwrap();
    let mut prose = entry("posting");
    prose.change.kind = "a doc was added".to_string();
    let result = append_journal_locked(&store, &guard, "northwind", "ledger", prose);
    assert!(matches!(result, Err(JournalError::Invalid(_))));
    assert!(!path(&store).exists());
}

#[test]
fn the_stored_ring_keeps_the_newest_entries() {
    let dir = tempfile::tempdir().unwrap();
    let store = ArtifactStore::new(dir.path());
    let key = journal_key("northwind", "ledger").unwrap();
    let mut full = ActivityJournal::empty("northwind/ledger");
    for n in 0..er_core::activity::MAX_ENTRIES {
        full.append(entry(&format!("d{n}"))).unwrap();
    }
    let guard = store.lock_scope(key.scope(), DEFAULT_LOCK_TIMEOUT).unwrap();
    store.write_durable_locked(&guard, &key, &full).unwrap();
    drop(guard);
    append(&store, "newest").unwrap();
    let journal = read_journal("northwind", "ledger", &store)
        .unwrap()
        .unwrap();
    assert_eq!(journal.entries.len(), er_core::activity::MAX_ENTRIES);
    assert_eq!(journal.entries[0].change.subjects, vec!["d1"]);
    assert_eq!(
        journal.entries.last().unwrap().change.subjects,
        vec!["newest"]
    );
}

#[test]
fn a_new_journal_is_refused_over_a_readable_or_absent_one() {
    let dir = tempfile::tempdir().unwrap();
    let store = ArtifactStore::new(dir.path());
    assert!(matches!(
        start_new_journal("northwind", "ledger", &store),
        Err(JournalError::NotDamaged)
    ));
    append(&store, "posting").unwrap();
    let before = std::fs::read(path(&store)).unwrap();
    assert!(matches!(
        start_new_journal("northwind", "ledger", &store),
        Err(JournalError::NotDamaged)
    ));
    assert_eq!(std::fs::read(path(&store)).unwrap(), before);
}

#[test]
fn a_ring_of_maximal_entries_fits_the_store_and_keeps_appending() {
    let dir = tempfile::tempdir().unwrap();
    let store = ArtifactStore::new(dir.path());
    let wide: String = std::iter::repeat_n('𝒜', er_core::agent_text::MAX_ID_CHARS - 8).collect();
    let maximal = |n: usize| {
        let subjects = (0..er_core::activity::MAX_SUBJECTS)
            .map(|s| format!("{wide}{n:04}-{s:03}"))
            .collect();
        let mut entry = entry("posting");
        entry.change = ActivityChange::new("doc_added", subjects);
        entry.id = format!("j{n}");
        entry
    };
    let mut full = ActivityJournal::empty("northwind/ledger");
    full.entries = (0..er_core::activity::MAX_ENTRIES).map(maximal).collect();
    full.append(maximal(0)).unwrap();
    let key = journal_key("northwind", "ledger").unwrap();
    let guard = store.lock_scope(key.scope(), DEFAULT_LOCK_TIMEOUT).unwrap();
    store.write_durable_locked(&guard, &key, &full).unwrap();
    let id = append_journal_locked(&store, &guard, "northwind", "ledger", maximal(1)).unwrap();
    drop(guard);
    let bytes = std::fs::metadata(path(&store)).unwrap().len();
    assert!(bytes <= crate::MAX_ARTIFACT_BYTES, "{bytes}");
    let journal = read_journal("northwind", "ledger", &store)
        .unwrap()
        .unwrap();
    assert_eq!(journal.entries.last().unwrap().id, id);
}
