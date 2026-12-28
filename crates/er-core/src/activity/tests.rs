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

fn maximal(n: usize) -> ActivityEntry {
    let wide: String = std::iter::repeat_n('𝒜', crate::agent_text::MAX_ID_CHARS - 8).collect();
    let subjects = (0..MAX_SUBJECTS)
        .map(|s| format!("{wide}{n:04}-{s:03}"))
        .collect();
    let mut entry = ActivityEntry::new(
        ActivityArea::Memory,
        ActivityChange::new("memory_added", subjects),
        ActivityTrigger::User {
            action: "add_memory".to_string(),
        },
        ActivityResult::Applied,
    );
    entry.id = format!("j{n}");
    entry
}

#[test]
fn a_ring_of_maximal_entries_still_appends_and_stays_under_the_size_bound() {
    let mut journal = ActivityJournal::empty("northwind/ledger");
    journal.entries = (0..MAX_ENTRIES).map(maximal).collect();
    assert!(journal.stored_bytes() > MAX_JOURNAL_BYTES);
    let mut next = maximal(MAX_ENTRIES);
    next.id = String::new();
    let id = journal.append(next).unwrap();
    assert!(journal.stored_bytes() <= MAX_JOURNAL_BYTES);
    assert_eq!(journal.entries.last().unwrap().id, id);
    assert!(journal.entries.len() < MAX_ENTRIES);
    assert_eq!(
        journal.entries[0].id,
        format!("j{}", MAX_ENTRIES + 1 - journal.entries.len())
    );
    journal.check().unwrap();
}

#[test]
fn the_size_trim_tracks_the_stored_size_without_measuring_again() {
    let mut journal = ActivityJournal::empty("northwind/ledger");
    journal.entries = (0..MAX_ENTRIES).map(maximal).collect();
    let before = journal.stored_bytes();
    assert!(before > MAX_JOURNAL_BYTES);
    let tracked = journal.trim_to_size(before);
    assert_eq!(tracked, journal.stored_bytes());
    assert!(tracked <= MAX_JOURNAL_BYTES);
    assert!(journal.entries.len() < MAX_ENTRIES);
}

#[test]
fn the_undo_budget_still_trims_when_the_journal_is_over_it() {
    let mut journal = ActivityJournal::empty("northwind/ledger");
    let per = MAX_UNDO_BYTES - 64;
    let fits = MAX_UNDO_TOTAL_BYTES / per;
    for n in 0..fits {
        let mut held = entry(&format!("m{n}"));
        held.undo = Some(snapshot(per));
        journal.append(held).unwrap();
    }
    assert!(journal.entries.iter().all(|e| !e.undo_dropped));
    let mut last = entry("m-last");
    last.undo = Some(snapshot(per));
    journal.append(last).unwrap();
    assert!(journal.entries[0].undo_dropped);
    let total: usize = journal.entries.iter().map(ActivityEntry::undo_bytes).sum();
    assert!(total <= MAX_UNDO_TOTAL_BYTES);
    assert!(journal.stored_bytes() <= MAX_JOURNAL_BYTES);
}

#[test]
fn an_append_refuses_unknown_variants_and_extra_fields() {
    let mut journal = ActivityJournal::empty("northwind/ledger");
    let mut area = entry("m1");
    area.area = ActivityArea::Unknown(json!("dashboards"));
    let mut trigger = entry("m1");
    trigger.trigger = ActivityTrigger::Unknown(json!({"kind": "schedule"}));
    let mut result = entry("m1");
    result.result = ActivityResult::Unknown(json!("postponed"));
    let mut extra = entry("m1");
    extra.extra.insert("score".to_string(), json!(3));
    let mut change_extra = entry("m1");
    change_extra
        .change
        .extra
        .insert("lines".to_string(), json!(4));
    let mut undo_extra = entry("m1");
    let mut undo = snapshot(4);
    undo.extra.insert("how".to_string(), json!("restore"));
    undo_extra.undo = Some(undo);
    for refused in [area, trigger, result, extra, change_extra, undo_extra] {
        assert!(
            matches!(journal.append(refused), Err(ActivityError::Invalid { .. })),
            "an unknown shape was appended"
        );
    }
    assert!(journal.entries.is_empty());
}

#[test]
fn a_known_trigger_missing_a_field_is_refused_on_append_but_still_read() {
    let trigger: ActivityTrigger =
        serde_json::from_value(json!({"kind": "review_run", "run": "r1"})).unwrap();
    assert!(matches!(trigger, ActivityTrigger::Unknown(_)));
    let mut journal = ActivityJournal::empty("northwind/ledger");
    let mut short = entry("m1");
    short.trigger = trigger;
    assert!(journal.append(short).is_err());
    let held: ActivityJournal = serde_json::from_value(json!({
        "repo": "northwind/ledger",
        "entries": [{
            "id": "j1",
            "at": "2026-12-01T00:00:00Z",
            "area": "memory",
            "change": {"kind": "memory_added", "subjects": ["m1"]},
            "trigger": {"kind": "review_run", "run": "r1"},
            "result": "applied"
        }]
    }))
    .unwrap();
    held.check().unwrap();
    assert_eq!(held.entries.len(), 1);
}

fn step(name: &str, agent: Option<&str>, result: StepResult) -> ActivityStep {
    ActivityStep {
        wrote: vec!["memory".to_string()],
        took_ms: 12,
        ..ActivityStep::new(name, agent.map(str::to_string), result)
    }
}

#[test]
fn a_setup_entry_keeps_its_steps_through_a_round_trip() {
    let mut journal = ActivityJournal::empty("northwind/ledger");
    let mut held = entry("memory");
    held.steps = vec![
        step("read_repo", None, StepResult::Done),
        step("digest_instructions", Some("claude"), StepResult::Done),
    ];
    journal.append(held).unwrap();
    let text = serde_json::to_string(&journal).unwrap();
    let back: ActivityJournal = serde_json::from_str(&text).unwrap();
    back.check().unwrap();
    assert_eq!(back.entries[0].steps.len(), 2);
    assert_eq!(back.entries[0].steps[1].agent.as_deref(), Some("claude"));
    assert_eq!(back.entries[0].steps[1].took_ms, 12);
}

#[test]
fn a_step_note_round_trips_and_a_note_that_is_not_an_id_is_refused() {
    let mut journal = ActivityJournal::empty("northwind/ledger");
    let mut held = entry("memory");
    let mut noted = step("read_github_feedback", None, StepResult::Skipped);
    noted.note = Some("budget_low".to_string());
    held.steps = vec![noted, step("write_results", None, StepResult::Done)];
    journal.append(held).unwrap();
    let value = serde_json::to_value(&journal).unwrap();
    assert_eq!(value["entries"][0]["steps"][0]["note"], "budget_low");
    assert!(value["entries"][0]["steps"][1].get("note").is_none());
    let back: ActivityJournal = serde_json::from_value(value).unwrap();
    assert_eq!(back.entries[0].steps[0].note.as_deref(), Some("budget_low"));

    let mut bad = entry("m2");
    let mut odd = step("read_github_feedback", None, StepResult::Skipped);
    odd.note = Some("not an id\u{202e}".to_string());
    bad.steps = vec![odd];
    assert!(journal.append(bad).is_err());
}

#[test]
fn an_entry_without_steps_stores_no_steps_field() {
    let mut journal = ActivityJournal::empty("northwind/ledger");
    journal.append(entry("m1")).unwrap();
    let value = serde_json::to_value(&journal).unwrap();
    assert!(value["entries"][0].get("steps").is_none());
}

#[test]
fn an_append_refuses_an_unknown_step_result_a_step_field_and_too_many_steps() {
    let mut journal = ActivityJournal::empty("northwind/ledger");
    let mut unknown = entry("m1");
    unknown.steps = vec![step(
        "read_repo",
        None,
        StepResult::Unknown(json!("paused")),
    )];
    let mut extra = entry("m1");
    let mut odd = step("read_repo", None, StepResult::Done);
    odd.extra.insert("score".to_string(), json!(1));
    extra.steps = vec![odd];
    let mut many = entry("m1");
    many.steps = (0..=MAX_STEPS)
        .map(|n| step(&format!("s{n}"), None, StepResult::Done))
        .collect();
    let mut prose = entry("m1");
    prose.steps = vec![step("read the repo", None, StepResult::Done)];
    for refused in [unknown, extra, many, prose] {
        assert!(
            matches!(journal.append(refused), Err(ActivityError::Invalid { .. })),
            "a bad step was appended"
        );
    }
    assert!(journal.entries.is_empty());
}

#[test]
fn a_step_result_a_newer_build_writes_is_still_read() {
    let held: ActivityJournal = serde_json::from_value(json!({
        "repo": "northwind/ledger",
        "entries": [{
            "id": "j1",
            "at": "2026-12-25T10:00:00Z",
            "area": "setup",
            "change": {"kind": "setup_written", "subjects": ["memory"]},
            "trigger": {"kind": "setup_run", "run": "setup-1"},
            "result": "applied",
            "steps": [{"step": "read_repo", "took_ms": 3, "result": "paused"}],
        }],
    }))
    .unwrap();
    assert!(held.unread.is_empty());
    assert!(matches!(
        held.entries[0].steps[0].result,
        StepResult::Unknown(_)
    ));
}

fn tally(run: &str) -> ReadTally {
    ReadTally::new(
        run,
        Some(42),
        "review",
        vec![
            DocRead::new("doc-posting", true),
            DocRead::new("doc-posting", true),
        ],
        vec!["mem-a".to_string()],
    )
}

#[test]
fn a_read_tally_round_trips_beside_the_entries() {
    let mut journal = ActivityJournal::empty("northwind/ledger");
    journal.append(entry("m1")).unwrap();
    journal.record_reads(tally("run-1")).unwrap();
    let tallies: Vec<&ReadTally> = journal.tallies().collect();
    assert_eq!(tallies[0].docs, [DocRead::new("doc-posting", true)]);
    let text = serde_json::to_string(&journal).unwrap();
    let back: ActivityJournal = serde_json::from_str(&text).unwrap();
    assert_eq!(back, journal);
    back.check().unwrap();
}

#[test]
fn a_journal_with_no_reads_stores_no_reads_field() {
    let journal = ActivityJournal::empty("northwind/ledger");
    let value = serde_json::to_value(&journal).unwrap();
    assert!(value.get("reads").is_none());
}

#[test]
fn the_reads_ring_keeps_the_newest() {
    let mut journal = ActivityJournal::empty("northwind/ledger");
    for n in 0..MAX_READS + 3 {
        journal.record_reads(tally(&format!("run-{n}"))).unwrap();
    }
    assert_eq!(journal.reads.len(), MAX_READS);
    assert_eq!(journal.tallies().next().unwrap().run, "run-3");
}

#[test]
fn a_bad_read_tally_is_refused_on_write_and_kept_unread_on_read() {
    let mut journal = ActivityJournal::empty("northwind/ledger");
    assert!(journal.record_reads(tally("two words")).is_err());
    let read: ActivityJournal = serde_json::from_value(json!({
        "repo": "northwind/ledger",
        "entries": [],
        "reads": [
            { "at": "2026-12-01T00:00:00Z", "run": "bad run", "flow": "review" },
            { "at": "2026-12-01T00:00:00Z", "run": "good", "flow": "review", "memory": ["m"] },
            "not a tally"
        ]
    }))
    .unwrap();
    assert_eq!(read.reads.len(), 3);
    let tallies: Vec<&ReadTally> = read.tallies().collect();
    assert_eq!(tallies.len(), 1);
    assert_eq!(tallies[0].memory, ["m"]);
    read.check().unwrap();
    let written = serde_json::to_value(&read).unwrap();
    assert_eq!(written["reads"][0]["run"], "bad run");
    assert_eq!(written["reads"][2], "not a tally");
}
