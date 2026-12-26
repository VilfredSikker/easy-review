use super::*;
use crate::github_posts::sync::parse_iso8601_secs;
use er_core::activity::{ActivityChange, DocRead, ReadRow, ReadTally};

fn entry(
    area: ActivityArea,
    subjects: &[&str],
    action: &str,
    result: ActivityResult,
    at: &str,
) -> ActivityEntry {
    let mut entry = ActivityEntry::new(
        area,
        ActivityChange::new(
            "memory_edited",
            subjects.iter().map(ToString::to_string).collect(),
        ),
        ActivityTrigger::User {
            action: action.to_string(),
        },
        result,
    );
    entry.at = at.to_string();
    entry
}

fn read(run: &str, memory: &[&str], docs: &[(&str, bool)], at: &str) -> ReadRow {
    let mut tally = ReadTally::new(
        run,
        Some(12),
        "default",
        docs.iter()
            .map(|(id, out_of_date)| DocRead::new(*id, *out_of_date))
            .collect(),
        memory.iter().map(ToString::to_string).collect(),
    );
    tally.at = at.to_string();
    ReadRow::Tally(tally)
}

fn journal(entries: Vec<ActivityEntry>, reads: Vec<ReadRow>) -> ActivityJournal {
    ActivityJournal {
        repo: "northwind/ledger".to_string(),
        entries,
        reads,
        extra: serde_json::Map::new(),
        unread: Vec::new(),
    }
}

const IN: &str = "2026-03-30T00:00:00Z";
const OUT: &str = "2026-01-02T00:00:00Z";

fn since() -> Option<u64> {
    parse_iso8601_secs("2026-03-24T00:00:00Z")
}

#[test]
fn kept_and_rejected_proposals_count_each_memory_entry_and_each_knowledge_change() {
    let journal = journal(
        vec![
            entry(
                ActivityArea::Memory,
                &["m1"],
                "keep_memory",
                ActivityResult::Kept,
                IN,
            ),
            entry(
                ActivityArea::Memory,
                &["m2", "m3"],
                "keep_all_own_memory",
                ActivityResult::Kept,
                IN,
            ),
            entry(
                ActivityArea::Memory,
                &["m4"],
                "keep_edited_memory",
                ActivityResult::KeptAfterEdit,
                IN,
            ),
            entry(
                ActivityArea::Memory,
                &["m5"],
                "reject_memory",
                ActivityResult::Rejected,
                IN,
            ),
            entry(
                ActivityArea::Knowledge,
                &["p1", "doc-payments"],
                "knowledge",
                ActivityResult::Kept,
                IN,
            ),
            entry(
                ActivityArea::Knowledge,
                &["p2", "doc-ledger"],
                "knowledge",
                ActivityResult::Rejected,
                IN,
            ),
            entry(
                ActivityArea::Memory,
                &["m6"],
                "dismiss_finding",
                ActivityResult::Kept,
                IN,
            ),
            entry(
                ActivityArea::Memory,
                &["m7"],
                "add_memory",
                ActivityResult::Applied,
                IN,
            ),
            entry(
                ActivityArea::Memory,
                &["m8"],
                "keep_memory",
                ActivityResult::Waiting,
                IN,
            ),
            entry(
                ActivityArea::Memory,
                &["m9"],
                "keep_memory",
                ActivityResult::Kept,
                OUT,
            ),
        ],
        Vec::new(),
    );

    let helping = memory_helping(&journal, since());

    assert_eq!(helping.proposals_kept, 5);
    assert_eq!(helping.proposals_rejected, 2);
    assert_eq!(memory_helping(&journal, None).proposals_kept, 6);
}

#[test]
fn reviews_are_counted_once_per_run_from_the_read_tallies() {
    let journal = journal(
        Vec::new(),
        vec![
            read("run-1", &["m1"], &[("doc-payments", false)], IN),
            read("run-1", &["m2"], &[("doc-ledger", true)], IN),
            read("run-2", &[], &[("doc-ledger", true)], IN),
            read("run-3", &["m1"], &[], IN),
            read("run-4", &[], &[("doc-payments", false)], IN),
            read("run-5", &["m1"], &[("doc-ledger", true)], OUT),
            ReadRow::Unread(serde_json::json!({ "run": "run-6" })),
        ],
    );

    let helping = memory_helping(&journal, since());

    assert_eq!(helping.reviews_recorded, 4);
    assert_eq!(helping.reviews_with_memory, 2);
    assert_eq!(helping.reviews_with_out_of_date_doc, 2);
    let ever = memory_helping(&journal, None);
    assert_eq!(
        (
            ever.reviews_recorded,
            ever.reviews_with_memory,
            ever.reviews_with_out_of_date_doc
        ),
        (5, 3, 3)
    );
}

#[test]
fn an_empty_journal_counts_nothing() {
    assert_eq!(
        memory_helping(&journal(Vec::new(), Vec::new()), None),
        MemoryHelping::default()
    );
}
