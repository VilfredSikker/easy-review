use std::collections::BTreeSet;

use er_core::activity::{ActivityResult, ActivityTrigger};
use er_core::dispositions::DispositionKind;
use er_core::memory::{MemoryEntry, MemoryEvidence};
use er_core::memory_condense::{apply_rule, reword, CondenseGroup, CondenseProposal};
use er_protocol::{MemoryProposalAction, MemoryStatus};

use super::proposal::decide;
use super::*;

const REMOTE: &str = "northwind/ledger";

fn in_storage(test: impl FnOnce()) {
    let dir = tempfile::tempdir().unwrap();
    er_store::root::with_test_storage_root(dir.path(), test);
}

fn propose(texts: &[&str]) -> Vec<MemoryEntry> {
    let texts: Vec<String> = texts.iter().map(ToString::to_string).collect();
    crate::headless::repo_memory::propose_memory_entries(&store(), "northwind", "ledger", &texts)
        .unwrap()
        .value
}

fn row(id: &str) -> wire::MemoryRow {
    memory_resource(REMOTE)
        .entries
        .into_iter()
        .find(|row| row.id == id)
        .unwrap_or_else(|| panic!("no row {id}"))
}

fn decide_for(action: MemoryProposalAction) -> Result<Option<String>, String> {
    decide_memory_proposal(REMOTE, action, &BTreeSet::new())
}

fn journal() -> Vec<er_core::activity::ActivityEntry> {
    crate::activity::tests::entries(&store(), "northwind", "ledger")
}

#[test]
fn a_proposal_waits_and_keep_sets_enabled() {
    in_storage(|| {
        let id = propose(&["Ledger totals are rounded in one place."])[0]
            .id
            .clone();
        assert_eq!(row(&id).status, MemoryStatus::Waiting);
        assert_eq!(memory_resource(REMOTE).counts.waiting, 1);

        decide_for(MemoryProposalAction::Keep { id: id.clone() }).unwrap();

        let kept = row(&id);
        assert!(kept.enabled);
        assert!(!kept.edited);
        assert_eq!(kept.status, MemoryStatus::Kept);
        let held = journal();
        let last = held.last().unwrap();
        assert_eq!(last.result, ActivityResult::Kept);
        assert_eq!(
            last.trigger,
            ActivityTrigger::User {
                action: "keep_memory".into()
            }
        );
    });
}

#[test]
fn keep_edited_sets_the_text_and_edited() {
    in_storage(|| {
        let id = propose(&["Ledger totals are rounded."])[0].id.clone();

        decide_for(MemoryProposalAction::KeepEdited {
            id: id.clone(),
            text: "  Ledger totals are rounded in money.rs.  ".into(),
        })
        .unwrap();

        let kept = row(&id);
        assert!(kept.enabled);
        assert!(kept.edited);
        assert_eq!(kept.text, "Ledger totals are rounded in money.rs.");
        assert_eq!(kept.status, MemoryStatus::Kept);
        assert_eq!(
            journal().last().unwrap().result,
            ActivityResult::KeptAfterEdit
        );
        assert!(decide_for(MemoryProposalAction::KeepEdited {
            id,
            text: "   ".into()
        })
        .is_err());
    });
}

#[test]
fn reject_leaves_a_disabled_edited_entry_and_its_text_is_not_proposed_again() {
    in_storage(|| {
        let id = propose(&["Never flag the ledger lock."])[0].id.clone();

        decide_for(MemoryProposalAction::Reject { id: id.clone() }).unwrap();

        let rejected = row(&id);
        assert!(!rejected.enabled);
        assert!(rejected.edited);
        assert_eq!(rejected.status, MemoryStatus::Rejected);
        assert_eq!(memory_resource(REMOTE).counts.rejected, 1);
        assert_eq!(journal().last().unwrap().result, ActivityResult::Rejected);
        let before = journal().len();

        let again = propose(&["Never  flag the ledger lock."]);

        assert!(again.is_empty(), "{again:#?}");
        assert_eq!(memory_resource(REMOTE).entries.len(), 1);
        assert_eq!(journal().len(), before);
        let mixed = propose(&["Never flag the ledger lock.", "Batch posts are idempotent."]);
        assert_eq!(mixed.len(), 1);
        assert_eq!(mixed[0].text, "Batch posts are idempotent.");
    });
}

#[test]
fn a_persons_own_entry_is_not_a_proposal_to_decide() {
    in_storage(|| {
        edit_memory(
            REMOTE,
            wire::MemoryEdit::Add {
                text: "Prefer early returns".into(),
            },
        )
        .unwrap();
        let id = memory_resource(REMOTE).entries[0].id.clone();
        let refused = decide_for(MemoryProposalAction::Reject { id: id.clone() }).unwrap_err();
        assert!(refused.contains("not proposed"), "{refused}");
        assert!(row(&id).enabled);
        assert!(decide_for(MemoryProposalAction::Keep { id: "nope".into() }).is_err());
    });
}

#[test]
fn a_disabled_setup_or_user_entry_reads_as_disabled() {
    in_storage(|| {
        edit_memory(
            REMOTE,
            wire::MemoryEdit::Add {
                text: "Prefer early returns".into(),
            },
        )
        .unwrap();
        let id = memory_resource(REMOTE).entries[0].id.clone();
        edit_memory(
            REMOTE,
            wire::MemoryEdit::SetEnabled {
                id: id.clone(),
                enabled: false,
            },
        )
        .unwrap();
        assert_eq!(row(&id).status, MemoryStatus::Disabled);
        let counts = memory_resource(REMOTE).counts;
        assert_eq!((counts.disabled, counts.rejected), (1, 0));
    });
}

fn group(dismissed: usize) -> CondenseGroup {
    let evidence = (0..dismissed)
        .map(|n| MemoryEvidence {
            pr: Some(7),
            repeat_key: "src/ledger.rs::missing lock".into(),
            kind: DispositionKind::Wrong,
            recorded_at: format!("2026-12-2{n}T10:00:00Z"),
        })
        .collect();
    CondenseGroup {
        repeat_key: "src/ledger.rs::missing lock".into(),
        file: "src/ledger.rs".into(),
        title: "Missing lock".into(),
        lens: "general".into(),
        category: "correctness".into(),
        dismissed,
        fixed: 0,
        accepted: 0,
        reasons: vec!["The caller holds it".into()],
        newest: 0,
        evidence,
    }
}

#[test]
fn condense_does_not_revive_a_rejected_learned_entry() {
    let mut entries = Vec::new();
    apply_rule(&mut entries, &[group(3)], "2026-12-23T10:00:00Z");
    let id = entries[0].id.clone();
    assert_eq!(status(&entries[0]), MemoryStatus::Waiting);
    decide(
        &mut entries,
        MemoryProposalAction::Reject { id: id.clone() },
        &BTreeSet::new(),
    )
    .unwrap();
    let rejected = entries.clone();

    apply_rule(&mut entries, &[group(5)], "2026-12-24T10:00:00Z");
    reword(
        &mut entries,
        &[CondenseProposal {
            repeat_key: "src/ledger.rs::missing lock".into(),
            text: "Do not report the ledger lock".into(),
        }],
    );

    assert_eq!(entries, rejected);
    assert_eq!(status(&entries[0]), MemoryStatus::Rejected);
}

fn from_pr(entry: &mut MemoryEntry, pr: u64) {
    entry.proposal = Some(er_core::memory::MemoryProposal {
        run: format!("run-{pr}"),
        pr: Some(pr),
        flow: "review".into(),
        from_contributor: false,
        finding_keys: Vec::new(),
        votes_up: None,
        votes_down: None,
        prs: Vec::new(),
        extra: serde_json::Map::new(),
    });
}

#[test]
fn keep_all_own_keeps_only_waiting_entries_from_own_prs() {
    let mut entries = Vec::new();
    apply_rule(&mut entries, &[group(3)], "2026-12-23T10:00:00Z");
    let mut other = group(3);
    other.repeat_key = "src/post.rs::retry".into();
    apply_rule(&mut entries, &[other], "2026-12-23T10:00:00Z");
    let mut unsourced = group(3);
    unsourced.repeat_key = "src/batch.rs::order".into();
    apply_rule(&mut entries, &[unsourced], "2026-12-23T10:00:00Z");
    from_pr(&mut entries[0], 12);
    from_pr(&mut entries[1], 13);
    let own = BTreeSet::from([12]);

    decide(&mut entries, MemoryProposalAction::KeepAllOwn, &own).unwrap();

    let statuses: Vec<MemoryStatus> = entries.iter().map(status).collect();
    assert_eq!(
        statuses,
        [
            MemoryStatus::Kept,
            MemoryStatus::Waiting,
            MemoryStatus::Waiting
        ]
    );
    assert!(!entries[0].edited);
}

#[test]
fn keep_all_own_with_no_provenance_writes_nothing() {
    in_storage(|| {
        propose(&["Ledger totals are rounded."]);
        let memory = memory_resource(REMOTE);
        assert_eq!(memory.waiting_from_pr, 0);
        let before = journal().len();

        decide_memory_proposal(
            REMOTE,
            MemoryProposalAction::KeepAllOwn,
            &BTreeSet::from([1]),
        )
        .unwrap();

        assert_eq!(memory_resource(REMOTE), memory);
        assert_eq!(journal().len(), before);
    });
}

#[test]
fn keep_all_own_skips_entries_from_a_contributor() {
    let mut entries = Vec::new();
    apply_rule(&mut entries, &[group(3)], "2026-12-23T10:00:00Z");
    from_pr(&mut entries[0], 12);
    entries[0].proposal.as_mut().unwrap().from_contributor = true;

    decide(
        &mut entries,
        MemoryProposalAction::KeepAllOwn,
        &BTreeSet::from([12]),
    )
    .unwrap();

    assert_eq!(status(&entries[0]), MemoryStatus::Waiting);
}
