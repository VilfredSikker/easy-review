use super::*;
use serde_json::json;

fn entry(subject: &str) -> ActivityEntry {
    ActivityEntry::new(
        ActivityArea::Memory,
        ActivityChange::new("memory_added", vec![subject.to_string()]),
        ActivityTrigger::User {
            action: "add_memory".to_string(),
        },
        ActivityResult::Applied,
    )
}

fn snapshot(bytes: usize) -> UndoSnapshot {
    let mut before = Map::new();
    before.insert("memory".to_string(), json!("x".repeat(bytes)));
    UndoSnapshot {
        before,
        extra: Map::new(),
    }
}

#[test]
fn the_cap_evicts_the_oldest() {
    let mut journal = ActivityJournal::empty("northwind/ledger");
    for n in 0..MAX_ENTRIES + 5 {
        journal.append(entry(&format!("m{n}"))).unwrap();
    }
    assert_eq!(journal.entries.len(), MAX_ENTRIES);
    assert_eq!(journal.entries[0].change.subjects, vec!["m5".to_string()]);
    assert_eq!(
        journal.entries[MAX_ENTRIES - 1].change.subjects,
        vec![format!("m{}", MAX_ENTRIES + 4)]
    );
    journal.check().unwrap();
}

#[test]
fn appended_ids_are_unique_within_one_millisecond() {
    let mut journal = ActivityJournal::empty("northwind/ledger");
    let ids: Vec<String> = (0..20)
        .map(|n| journal.append(entry(&format!("m{n}"))).unwrap())
        .collect();
    let unique: HashSet<&String> = ids.iter().collect();
    assert_eq!(unique.len(), ids.len());
    journal.check().unwrap();
}

#[test]
fn an_oversized_snapshot_is_dropped_and_marked() {
    let mut journal = ActivityJournal::empty("northwind/ledger");
    let mut big = entry("m1");
    big.undo = Some(snapshot(MAX_UNDO_BYTES + 1));
    let mut small = entry("m2");
    small.undo = Some(snapshot(16));
    journal.append(big).unwrap();
    journal.append(small).unwrap();
    assert!(journal.entries[0].undo.is_none());
    assert!(journal.entries[0].undo_dropped);
    assert!(journal.entries[1].undo.is_some());
    assert!(!journal.entries[1].undo_dropped);
}

#[test]
fn the_undo_budget_drops_the_oldest_snapshots_first() {
    let mut journal = ActivityJournal::empty("northwind/ledger");
    let per = MAX_UNDO_BYTES - 64;
    let fits = MAX_UNDO_TOTAL_BYTES / per;
    for n in 0..fits + 2 {
        let mut held = entry(&format!("m{n}"));
        held.undo = Some(snapshot(per));
        journal.append(held).unwrap();
    }
    let dropped: Vec<bool> = journal.entries.iter().map(|e| e.undo_dropped).collect();
    assert!(dropped[0] && dropped[1]);
    assert!(dropped[2..].iter().all(|d| !d));
    let total: usize = journal.entries.iter().map(ActivityEntry::undo_bytes).sum();
    assert!(total <= MAX_UNDO_TOTAL_BYTES);
}

#[test]
fn prose_and_bad_ids_are_refused() {
    let mut journal = ActivityJournal::empty("northwind/ledger");
    let mut prose = entry("m1");
    prose.change.kind = "added a memory entry".to_string();
    assert!(journal.append(prose).is_err());
    let mut subject = entry("m1");
    subject.change.subjects = vec!["two words".to_string()];
    assert!(journal.append(subject).is_err());
    let mut commit = entry("m1");
    commit.trigger = ActivityTrigger::MapExtract {
        commit: "main".to_string(),
    };
    assert!(journal.append(commit).is_err());
    let mut many = entry("m1");
    many.change.subjects = (0..=MAX_SUBJECTS).map(|n| format!("m{n}")).collect();
    assert!(journal.append(many).is_err());
    assert!(journal.entries.is_empty());
}

#[test]
fn every_trigger_and_result_round_trips_in_its_stored_shape() {
    let triggers = [
        json!({"kind": "review_run", "run": "r1", "pr": 7, "flow": "standard"}),
        json!({"kind": "user", "action": "edit_memory"}),
        json!({"kind": "setup_run", "run": "s1"}),
        json!({"kind": "watcher", "reason": "head_moved"}),
        json!({"kind": "map_extract", "commit": "0123456789abcdef0123456789abcdef01234567"}),
        json!({"kind": "mcp", "tool": "memory_add"}),
    ];
    for trigger in triggers {
        let parsed: ActivityTrigger = serde_json::from_value(trigger.clone()).unwrap();
        assert!(!matches!(parsed, ActivityTrigger::Unknown(_)), "{trigger}");
        assert_eq!(serde_json::to_value(&parsed).unwrap(), trigger);
    }
    for result in [
        "applied",
        "waiting",
        "kept",
        "kept_after_edit",
        "rejected",
        "marked_out_of_date",
        "undone",
        "invalid",
    ] {
        let parsed: ActivityResult = serde_json::from_value(json!(result)).unwrap();
        assert!(!matches!(parsed, ActivityResult::Unknown(_)), "{result}");
        assert_eq!(serde_json::to_value(&parsed).unwrap(), json!(result));
    }
}

#[test]
fn what_a_newer_writer_adds_survives_a_round_trip() {
    let raw = json!({
        "repo": "northwind/ledger",
        "reads": [{"run": "r1"}],
        "entries": [{
            "id": "j1",
            "at": "2026-12-01T00:00:00Z",
            "area": "dashboards",
            "change": {"kind": "doc_added", "subjects": ["d1"], "lines": 4},
            "trigger": {"kind": "schedule", "every": "1d"},
            "result": "postponed",
            "score": 3
        }]
    });
    let journal: ActivityJournal = serde_json::from_value(raw.clone()).unwrap();
    journal.check().unwrap();
    assert!(matches!(journal.entries[0].area, ActivityArea::Unknown(_)));
    assert_eq!(serde_json::to_value(&journal).unwrap(), raw);
}

#[test]
fn an_entry_that_does_not_parse_or_is_not_clean_fails_the_check() {
    let unparsable: ActivityJournal = serde_json::from_value(json!({
        "repo": "northwind/ledger",
        "entries": [{"id": "j1"}]
    }))
    .unwrap();
    assert!(matches!(unparsable.check(), Err(ActivityError::Unread(_))));
    let mut held = entry("m1");
    held.id = "j1".to_string();
    let mut duplicate = ActivityJournal::empty("northwind/ledger");
    duplicate.entries = vec![held.clone(), held.clone()];
    assert!(matches!(
        duplicate.check(),
        Err(ActivityError::DuplicateId(_))
    ));
    let mut unclean = ActivityJournal::empty("northwind/ledger");
    held.change.kind = " memory_added".to_string();
    unclean.entries = vec![held];
    assert!(matches!(
        unclean.check(),
        Err(ActivityError::Invalid { .. })
    ));
}

#[test]
fn rewriting_a_full_ring_takes_under_five_milliseconds() {
    let mut journal = ActivityJournal::empty("northwind/ledger");
    for n in 0..MAX_ENTRIES {
        journal.append(entry(&format!("m{n}"))).unwrap();
    }
    let fastest = (0..20)
        .map(|n| {
            let start = std::time::Instant::now();
            journal.append(entry(&format!("x{n}"))).unwrap();
            let bytes = serde_json::to_vec(&journal).unwrap();
            let took = start.elapsed();
            assert!(!bytes.is_empty());
            took
        })
        .min()
        .unwrap();
    let budget = if cfg!(debug_assertions) { 50 } else { 5 };
    assert!(
        fastest < std::time::Duration::from_millis(budget),
        "{fastest:?}"
    );
}
