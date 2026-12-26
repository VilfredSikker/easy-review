use er_protocol::{Activity, ActivityResult, Command, ErErrorKind, Resource, ResourceKey};
use er_service::setup::undo::{diff, SetupBefore};
use er_service::test_support::er_core::activity::{
    ActivityArea, ActivityChange, ActivityEntry, ActivityResult as StoredResult, ActivityTrigger,
};
use er_service::test_support::er_core::memory::{MemoryEntry, MemoryOrigin, MemorySource};
use er_service::test_support::er_store;
use er_store::kinds::memory::{load_memory, update_memory};
use er_store::kinds::repo_txn::with_repo_lock;

use super::{review_flow_test_state, ReviewFlowTestDir};
use crate::resources;
use crate::state::DesktopState;

const REMOTE: &str = "northwind/ledger";

fn in_storage(test: impl FnOnce(&DesktopState)) {
    let dir = ReviewFlowTestDir::new();
    let storage = dir.path().join("storage");
    er_store::root::with_process_test_storage_root(storage, || {
        test(&review_flow_test_state(&dir));
    });
}

fn store() -> er_store::ArtifactStore {
    er_store::ArtifactStore::new(er_store::root::storage_root())
}

fn setup_entry() -> MemoryEntry {
    MemoryEntry {
        id: "setup-claude-md-no-comments".to_string(),
        text: "Flag new code comments in ledger code.".to_string(),
        source: MemorySource::Setup,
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

fn a_setup_run_wrote_one_entry() {
    let store = store();
    update_memory("northwind", "ledger", &store, |entries| {
        entries.push(setup_entry());
    })
    .unwrap();
    let written = load_memory("northwind", "ledger", &store).unwrap().entries;
    let before = SetupBefore {
        rules_key: "ledger".to_string(),
        memory: diff(&[], &written, |entry| &entry.id),
        ..SetupBefore::default()
    };
    with_repo_lock(&store, "northwind", "ledger", |txn| {
        txn.journal(ActivityEntry {
            undo: before.snapshot(),
            ..ActivityEntry::new(
                ActivityArea::Setup,
                ActivityChange::new("setup_written", vec!["memory".to_string()]),
                ActivityTrigger::SetupRun {
                    run: "setup-1".to_string(),
                },
                StoredResult::Applied,
            )
        })
    })
    .unwrap();
}

fn activity(state: &DesktopState) -> Activity {
    let fetched = resources::fetch(
        state,
        ResourceKey::Activity {
            remote: REMOTE.into(),
        },
    )
    .unwrap();
    let Resource::Activity(activity) = fetched.value else {
        panic!("not the journal: {:?}", fetched.value);
    };
    *activity
}

#[test]
fn undoing_a_setup_run_restores_memory_journals_it_and_refuses_a_second_undo() {
    in_storage(|state| {
        a_setup_run_wrote_one_entry();
        assert!(activity(state).entries[0].can_undo);
        let undo = Command::UndoSetupRun {
            remote: REMOTE.into(),
            run_id: "setup-1".into(),
        };

        let ack = resources::send(state, undo.clone()).unwrap();

        assert!(ack.changed.iter().any(|change| change.key
            == ResourceKey::Activity {
                remote: REMOTE.into()
            }));
        let held = load_memory("northwind", "ledger", &store()).unwrap();
        assert!(held.entries.is_empty(), "{:#?}", held.entries);
        let rows = activity(state).entries;
        assert_eq!(rows.len(), 2);
        assert!(rows.iter().any(|row| row.result == ActivityResult::Undone));
        assert!(rows.iter().all(|row| !row.can_undo));
        let again = resources::send(state, undo).unwrap_err();
        assert_eq!(again.kind, ErErrorKind::Refused);
        assert!(
            again.message.contains("already undone"),
            "{}",
            again.message
        );
    });
}

#[test]
fn undoing_a_run_the_journal_does_not_hold_is_refused() {
    in_storage(|state| {
        let error = resources::send(
            state,
            Command::UndoSetupRun {
                remote: REMOTE.into(),
                run_id: "setup-404".into(),
            },
        )
        .unwrap_err();
        assert_eq!(error.kind, ErErrorKind::Refused);
        let error = resources::send(
            state,
            Command::UndoSetupRun {
                remote: "not a remote".into(),
                run_id: "setup-1".into(),
            },
        )
        .unwrap_err();
        assert_eq!(error.kind, ErErrorKind::Refused);
    });
}

#[test]
fn an_undo_whose_knowledge_fails_tells_the_person_and_stays_undoable() {
    in_storage(|state| {
        let store = store();
        let path =
            store.path(&er_store::kinds::knowledge::knowledge_key("northwind", "ledger").unwrap());
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, b"{ \"kind\": \"knowledge\", \"payload\": [").unwrap();
        let before = SetupBefore {
            rules_key: "ledger".to_string(),
            docs: vec![er_service::setup::undo::Restore {
                id: "posting".to_string(),
                before: None,
                written: "absent".to_string(),
            }],
            ..SetupBefore::default()
        };
        with_repo_lock(&store, "northwind", "ledger", |txn| {
            txn.journal(ActivityEntry {
                undo: before.snapshot(),
                ..ActivityEntry::new(
                    ActivityArea::Setup,
                    ActivityChange::new("setup_written", vec!["knowledge".to_string()]),
                    ActivityTrigger::SetupRun {
                        run: "setup-2".to_string(),
                    },
                    StoredResult::Applied,
                )
            })
        })
        .unwrap();
        let _ = crate::resources::notice::told(state);

        resources::send(
            state,
            Command::UndoSetupRun {
                remote: REMOTE.into(),
                run_id: "setup-2".into(),
            },
        )
        .unwrap();

        let told = crate::resources::notice::told(state);
        assert!(
            told.iter()
                .any(|message| message.contains("could not put back knowledge")),
            "{told:?}"
        );
        assert!(activity(state).entries.iter().any(|row| row.can_undo));
    });
}
