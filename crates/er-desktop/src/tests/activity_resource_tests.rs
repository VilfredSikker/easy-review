use er_protocol::{Activity, Command, ErErrorKind, Resource, ResourceKey};
use er_service::test_support::er_core::activity::{
    ActivityArea, ActivityChange, ActivityEntry, ActivityResult, ActivityTrigger,
};
use er_service::test_support::er_store;
use er_store::kinds::activity::journal_key;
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

fn key() -> ResourceKey {
    ResourceKey::Activity {
        remote: REMOTE.into(),
    }
}

fn fetch(state: &DesktopState) -> (u64, Activity) {
    let fetched = resources::fetch(state, key()).unwrap();
    let Resource::Activity(activity) = fetched.value else {
        panic!("not the journal: {:?}", fetched.value);
    };
    (fetched.version.0, *activity)
}

fn mcp_writes(entries: usize) {
    let store = er_store::ArtifactStore::new(er_store::root::storage_root());
    with_repo_lock(&store, "northwind", "ledger", |txn| {
        for n in 0..entries {
            txn.journal(ActivityEntry::new(
                ActivityArea::Memory,
                ActivityChange::new("memory_added", vec![format!("m{n}")]),
                ActivityTrigger::Mcp {
                    tool: "memory_add".to_string(),
                },
                ActivityResult::Applied,
            ))?;
        }
        Ok::<_, er_store::kinds::activity::JournalError>(())
    })
    .unwrap();
}

#[test]
fn a_write_from_another_process_shows_at_the_next_publish() {
    in_storage(|state| {
        let (before, empty) = fetch(state);
        assert!(empty.entries.is_empty());

        mcp_writes(1);
        let changed = state.app_owner.publish();

        assert!(changed.iter().any(|change| change.key == key()));
        let (after, activity) = fetch(state);
        assert!(after > before);
        assert_eq!(resources::version(state, key()).unwrap().0, after);
        assert_eq!(activity.entries.len(), 1);
    });
}

#[test]
fn asking_for_an_older_page_grows_the_resource_and_moves_its_version() {
    in_storage(|state| {
        mcp_writes(150);
        let (before, first) = fetch(state);
        assert_eq!(first.entries.len(), 100);
        assert!(first.has_older);

        let ack = resources::send(
            state,
            Command::ActivityPage {
                remote: REMOTE.into(),
                before_id: first.entries.last().unwrap().id.clone(),
            },
        )
        .unwrap();

        assert!(ack.changed.iter().any(|change| change.key == key()));
        let (after, all) = fetch(state);
        assert!(after > before);
        assert_eq!(all.entries.len(), 150);
        assert!(!all.has_older);
    });
}

#[test]
fn a_reset_replaces_a_damaged_journal_and_keeps_a_readable_one() {
    in_storage(|state| {
        let store = er_store::ArtifactStore::new(er_store::root::storage_root());
        let path = store.path(&journal_key("northwind", "ledger").unwrap());
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, b"{ not json").unwrap();
        let (before, damaged) = fetch(state);
        assert!(damaged.damaged);
        let reset = Command::ResetJournal {
            remote: REMOTE.into(),
        };

        let ack = resources::send(state, reset.clone()).unwrap();

        assert!(ack.changed.iter().any(|change| change.key == key()));
        let (after, fresh) = fetch(state);
        assert!(after > before);
        assert!(!fresh.damaged);
        assert!(fresh.entries.is_empty());
        let refused = resources::send(state, reset).unwrap_err();
        assert_eq!(refused.kind, ErErrorKind::Refused);
    });
}
