use er_core::activity::ReadTally;
use er_core::clock::format_rfc3339_utc;
use er_core::memory::{MemoryKind, MemoryOrigin, MemoryProposal};
use er_store::kinds::repo_txn::with_repo_lock;

use super::usage::{reads_by_id, usage_at};
use super::*;

const REMOTE: &str = "northwind/ledger";
const DAY: i64 = 24 * 60 * 60;

fn in_storage(test: impl FnOnce()) {
    let dir = tempfile::tempdir().unwrap();
    er_store::root::with_test_storage_root(dir.path(), test);
}

fn entry(id: &str) -> MemoryEntry {
    MemoryEntry {
        id: id.to_string(),
        text: format!("Entry {id}"),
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

fn hold(entries: Vec<MemoryEntry>) {
    er_store::kinds::memory::update_memory("northwind", "ledger", &store(), |held| {
        *held = entries;
    })
    .unwrap();
}

fn read_at(at: i64, memory: &[&str]) {
    let mut tally = ReadTally::new(
        format!("run-{at}"),
        Some(421),
        "review",
        Vec::new(),
        memory.iter().map(ToString::to_string).collect(),
    );
    tally.at = format_rfc3339_utc(u64::try_from(at).unwrap());
    with_repo_lock(&store(), "northwind", "ledger", |txn| {
        txn.record_reads(tally)
    })
    .unwrap();
}

fn row(id: &str) -> wire::MemoryRow {
    memory_resource(REMOTE)
        .entries
        .into_iter()
        .find(|row| row.id == id)
        .unwrap_or_else(|| panic!("no row {id}"))
}

#[test]
fn a_proposed_entry_shows_who_proposed_it_its_scope_and_its_kind() {
    in_storage(|| {
        let mut proposed = entry("agent-1");
        proposed.enabled = false;
        proposed.scope = Some("crates/ledger-store/**".into());
        proposed.kind = Some(MemoryKind::Check);
        proposed.proposal = Some(MemoryProposal {
            run: "run-7".into(),
            pr: Some(421),
            flow: "deep".into(),
            from_contributor: true,
            finding_keys: vec!["crates/ledger-store/post.rs::update".into()],
            votes_up: None,
            votes_down: None,
            prs: Vec::new(),
            extra: serde_json::Map::new(),
        });
        let mut unknown = entry("user-2");
        unknown.kind = Some(MemoryKind::Unknown(serde_json::json!("guide")));
        hold(vec![proposed, unknown]);

        let proposed = row("agent-1");
        assert_eq!(proposed.status, wire::MemoryStatus::Waiting);
        assert_eq!(
            proposed.proposed_by,
            Some(wire::MemoryProposedBy {
                flow: "deep".into(),
                pr: Some(421),
                votes_up: None,
                votes_down: None,
                prs: Vec::new(),
            })
        );
        assert_eq!(proposed.from_contributor, Some(true));
        assert_eq!(proposed.scope.as_deref(), Some("crates/ledger-store/**"));
        assert_eq!(proposed.kind, Some(wire::MemoryKind::Check));
        assert_eq!(proposed.evidence_detail, None);
        assert_eq!(memory_resource(REMOTE).waiting_from_pr, 1);

        let other = row("user-2");
        assert_eq!(other.kind, None);
        assert_eq!(other.proposed_by, None);
    });
}

#[test]
fn usage_counts_the_reviews_of_the_last_30_days_and_the_latest_read() {
    in_storage(|| {
        hold(vec![entry("user-1"), entry("user-2")]);
        let now = usage::now();
        read_at(now - 40 * DAY, &["user-1"]);
        read_at(now - 2 * DAY, &["user-1", "user-2"]);
        read_at(now - DAY, &["user-1"]);

        let used = row("user-1");
        assert_eq!(used.used_30d, Some(2));
        assert_eq!(
            used.last_used.as_deref(),
            Some(format_rfc3339_utc(u64::try_from(now - DAY).unwrap()).as_str())
        );
        assert_eq!(row("user-2").used_30d, Some(1));

        read_at(now, &["user-2"]);
        assert_eq!(row("user-2").used_30d, Some(2));
    });
}

#[test]
fn with_no_journal_usage_is_zero_and_with_a_damaged_one_it_is_unknown() {
    in_storage(|| {
        hold(vec![entry("user-1")]);
        let fresh = row("user-1");
        assert_eq!(fresh.used_30d, Some(0));
        assert_eq!(fresh.last_used, None);

        let key = er_store::kinds::activity::journal_key("northwind", "ledger").unwrap();
        let path = store().path(&key);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, b"{ not json").unwrap();

        let damaged = row("user-1");
        assert_eq!(damaged.used_30d, None);
        assert_eq!(damaged.last_used, None);
        assert_eq!(damaged.text, "Entry user-1");
    });
}

#[test]
fn a_read_falls_out_of_the_window_after_30_days() {
    let mut journal = er_core::activity::ActivityJournal::empty("northwind/ledger");
    journal
        .record_reads(ReadTally::new(
            "run-1",
            None,
            "review",
            Vec::new(),
            vec!["user-1".into()],
        ))
        .unwrap();
    let reads = reads_by_id(&journal);
    let now = usage::now();
    let usage = usage_at(&reads, "user-1", now);
    assert_eq!(usage.used_30d, 1);
    assert!(usage.last_used.is_some());
    assert_eq!(usage_at(&reads, "user-9", now).used_30d, 0);
    assert_eq!(usage_at(&reads, "user-1", now + 31 * DAY).used_30d, 0);
}

#[test]
fn a_vote_entry_shows_its_counts_and_pull_requests() {
    in_storage(|| {
        let mut voted = entry("learned-1");
        voted.source = MemorySource::Learned;
        voted.enabled = false;
        voted.proposal = Some(MemoryProposal {
            run: "setup-1".into(),
            pr: None,
            flow: er_core::github_feedback::FEEDBACK_FLOW.into(),
            from_contributor: false,
            finding_keys: vec!["src/ledger.rs::total".into()],
            votes_up: Some(1),
            votes_down: Some(3),
            prs: vec![12, 19],
            extra: serde_json::Map::new(),
        });
        hold(vec![voted]);

        assert_eq!(
            row("learned-1").proposed_by,
            Some(wire::MemoryProposedBy {
                flow: "setup_github_feedback".into(),
                pr: None,
                votes_up: Some(1),
                votes_down: Some(3),
                prs: vec![12, 19],
            })
        );
    });
}
