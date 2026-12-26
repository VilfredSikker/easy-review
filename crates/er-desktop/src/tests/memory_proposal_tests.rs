use er_protocol::{
    Command, ErErrorKind, MemoryProposalAction, MemoryStatus, Resource, ResourceKey,
};
use er_service::headless::repo_memory::{managed_store, propose_memory_entries};

use super::diff_command_tests::{send, with_tab};
use crate::state::DesktopState;

const REMOTE: &str = "northwind/ledger";

fn memory_key() -> ResourceKey {
    ResourceKey::Memory {
        remote: REMOTE.into(),
    }
}

fn memory(state: &DesktopState) -> (u64, er_protocol::Memory) {
    let fetched = crate::resources::fetch(state, memory_key()).unwrap_or_else(|e| panic!("{e:?}"));
    match fetched.value {
        Resource::Memory(memory) => (fetched.version.0, memory),
        other => panic!("not memory: {other:?}"),
    }
}

#[test]
fn rejecting_a_proposal_answers_with_the_memory_version_and_a_rejected_row() {
    with_tab(|state, _| {
        let proposed = propose_memory_entries(
            &managed_store(),
            "northwind",
            "ledger",
            &["Never flag the ledger lock.".to_string()],
        )
        .unwrap_or_else(|e| panic!("{e:#}"));
        let id = proposed.value[0].id.clone();
        let (before, held) = memory(state);
        assert_eq!(held.counts.waiting, 1);

        let ack = send(
            state,
            "memory_proposal",
            Command::MemoryProposal {
                remote: REMOTE.into(),
                action: MemoryProposalAction::Reject { id },
            },
        )
        .unwrap_or_else(|e| panic!("{e:?}"));

        let moved = ack
            .changed
            .iter()
            .find(|change| change.key == memory_key())
            .map(|change| change.version.0)
            .unwrap_or_else(|| panic!("{ack:?}"));
        assert!(moved > before);
        let (_, after) = memory(state);
        assert_eq!(after.entries[0].status, MemoryStatus::Rejected);
        assert_eq!((after.counts.waiting, after.counts.rejected), (0, 1));
    });
}

#[test]
fn a_refused_proposal_moves_nothing() {
    with_tab(|state, _| {
        let (before, _) = memory(state);
        let refused = send(
            state,
            "memory_proposal",
            Command::MemoryProposal {
                remote: REMOTE.into(),
                action: MemoryProposalAction::Keep { id: "m-1".into() },
            },
        )
        .unwrap_err();
        assert_eq!(refused.kind, ErErrorKind::Refused);
        assert_eq!(memory(state).0, before);
    });
}

#[test]
fn condensing_a_repository_with_no_open_tab_of_it_is_refused() {
    with_tab(|state, _| {
        let refused = send(
            state,
            "run_memory_condense_for",
            Command::RunMemoryCondenseFor {
                remote: REMOTE.into(),
            },
        )
        .unwrap_err();
        assert_eq!(refused.kind, ErErrorKind::Refused);
        assert!(refused.message.contains(REMOTE), "{}", refused.message);
    });
}
