use er_core::activity::{ActivityChange, UndoSnapshot, MAX_ENTRIES};
use er_store::kinds::activity::journal_key;
use er_store::kinds::repo_txn::with_repo_lock;
use tempfile::TempDir;

use super::*;

const REMOTE: &str = "northwind/ledger";

fn temp_store() -> (TempDir, ArtifactStore) {
    let dir = tempfile::tempdir().unwrap();
    let store = ArtifactStore::new(dir.path());
    (dir, store)
}

fn entry(n: usize) -> ActivityEntry {
    ActivityEntry::new(
        ActivityArea::Memory,
        ActivityChange::new("memory_added", vec![format!("m{n}")]),
        ActivityTrigger::User {
            action: "add_memory".to_string(),
        },
        ActivityResult::Applied,
    )
}

fn append(store: &ArtifactStore, numbers: std::ops::Range<usize>) {
    let key = journal_key("northwind", "ledger").unwrap();
    let mut journal = read_journal("northwind", "ledger", store)
        .unwrap()
        .unwrap_or_else(|| ActivityJournal::empty(REMOTE));
    for n in numbers {
        journal.append(entry(n)).unwrap();
    }
    store.write(&key, &journal).unwrap();
}

fn subjects(activity: &wire::Activity) -> Vec<String> {
    activity
        .entries
        .iter()
        .map(|row| row.change.subjects[0].clone())
        .collect()
}

fn page(store: &ArtifactStore, shown: &wire::Activity, floor: Option<&str>) -> Option<String> {
    let oldest = &shown.entries.last().unwrap().id;
    older_floor_in(store, REMOTE, oldest, floor)
}

#[test]
fn the_newest_page_comes_first_and_counts_the_whole_journal() {
    let (_dir, store) = temp_store();
    append(&store, 0..250);
    with_repo_lock(&store, "northwind", "ledger", |txn| {
        txn.journal(ActivityEntry::new(
            ActivityArea::Setup,
            ActivityChange::new("profile_written", vec!["repo_profile".to_string()]),
            ActivityTrigger::Mcp {
                tool: "memory_add".to_string(),
            },
            ActivityResult::Waiting,
        ))
    })
    .unwrap();

    let activity = activity_in(&store, REMOTE, None);

    assert_eq!(activity.entries.len(), PAGE);
    assert!(activity.has_older);
    assert!(!activity.damaged);
    assert_eq!(activity.entries[0].area, wire::ActivityArea::Setup);
    assert_eq!(activity.entries[1].change.subjects, ["m249"]);
    let areas: Vec<u64> = activity.by_area.iter().map(|c| c.entries).collect();
    assert_eq!(areas, [0, 250, 0, 1]);
    let triggers: Vec<u64> = activity.by_trigger.iter().map(|c| c.entries).collect();
    assert_eq!(triggers, [0, 250, 0, 0, 0, 1]);
}

#[test]
fn paging_reaches_the_oldest_entry_of_a_full_ring_and_stops() {
    let (_dir, store) = temp_store();
    append(&store, 0..MAX_ENTRIES + 30);
    let mut floor = None;
    let mut shown = activity_in(&store, REMOTE, None);
    while shown.has_older {
        floor = page(&store, &shown, floor.as_deref());
        assert!(floor.is_some());
        shown = activity_in(&store, REMOTE, floor.as_deref());
    }

    assert_eq!(shown.entries.len(), MAX_ENTRIES);
    assert_eq!(subjects(&shown).last().unwrap(), "m30");
    assert_eq!(page(&store, &shown, floor.as_deref()), None);
}

#[test]
fn a_floor_the_ring_evicted_shows_everything_still_held() {
    let (_dir, store) = temp_store();
    append(&store, 0..MAX_ENTRIES);
    let mut floor = None;
    for _ in 0..MAX_ENTRIES / PAGE - 1 {
        let shown = activity_in(&store, REMOTE, floor.as_deref());
        floor = page(&store, &shown, floor.as_deref());
    }
    let before = activity_in(&store, REMOTE, floor.as_deref());
    assert_eq!(subjects(&before).last().unwrap(), "m0");

    append(&store, MAX_ENTRIES..MAX_ENTRIES + 5);
    let after = activity_in(&store, REMOTE, floor.as_deref());

    assert_eq!(after.entries.len(), MAX_ENTRIES);
    assert_eq!(subjects(&after).last().unwrap(), "m5");
    assert!(!after.has_older);
    assert_eq!(page(&store, &before, floor.as_deref()), None);
}

#[test]
fn a_repeated_page_request_does_not_move_the_floor_again() {
    let (_dir, store) = temp_store();
    append(&store, 0..300);
    let first = activity_in(&store, REMOTE, None);
    let floor = page(&store, &first, None);

    assert_eq!(page(&store, &first, floor.as_deref()), None);
    let grown = activity_in(&store, REMOTE, floor.as_deref());
    assert_eq!(grown.entries.len(), 2 * PAGE);
    assert_eq!(subjects(&grown).last().unwrap(), "m100");
}

#[test]
fn only_an_entry_that_holds_a_snapshot_can_be_undone() {
    let (_dir, store) = temp_store();
    with_repo_lock(&store, "northwind", "ledger", |txn| {
        txn.journal(entry(1))?;
        txn.journal(ActivityEntry {
            undo: Some(UndoSnapshot::default()),
            ..entry(2)
        })
    })
    .unwrap();

    let activity = activity_in(&store, REMOTE, None);

    let undo: Vec<bool> = activity.entries.iter().map(|row| row.can_undo).collect();
    assert_eq!(undo, [true, false]);
}

#[test]
fn a_damaged_journal_reads_as_damaged_until_a_new_one_is_started() {
    let (_dir, store) = temp_store();
    let path = store.path(&journal_key("northwind", "ledger").unwrap());
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, b"{ not json").unwrap();

    let damaged = activity_in(&store, REMOTE, None);
    assert!(damaged.damaged);
    assert!(damaged.entries.is_empty());

    er_store::kinds::activity::start_new_journal("northwind", "ledger", &store).unwrap();
    let fresh = activity_in(&store, REMOTE, None);
    assert!(!fresh.damaged);
    assert!(fresh.entries.is_empty());
}

#[test]
fn a_remote_that_is_not_a_repo_answers_empty() {
    let (_dir, store) = temp_store();

    let activity = activity_in(&store, "not a remote", None);

    assert!(!activity.damaged);
    assert!(activity.entries.is_empty());
}
