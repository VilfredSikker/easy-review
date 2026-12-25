use er_protocol::{
    Activity, ArchMap, ArchOverlay, Command, ErErrorKind, Knowledge, KnowledgeEdit,
    MemoryProposalAction, RepoFindings, RepoHead, RepoSetupSettingsPatch, Resource, ResourceKey,
    ResourceVersion,
};
use er_service::test_support::er_store;

use super::{review_flow_test_state, ReviewFlowTestDir};
use crate::resources;

const REMOTE: &str = "northwind/ledger";
const ROOT: &str = "/work/ledger";

fn keys() -> Vec<ResourceKey> {
    vec![
        ResourceKey::Knowledge {
            remote: REMOTE.into(),
            root: ROOT.into(),
        },
        ResourceKey::Activity {
            remote: REMOTE.into(),
        },
        ResourceKey::ArchMap {
            remote: REMOTE.into(),
            root: ROOT.into(),
        },
        ResourceKey::ArchOverlay {
            remote: REMOTE.into(),
            root: ROOT.into(),
            pr: 7,
        },
        ResourceKey::RepoFindings {
            remote: REMOTE.into(),
        },
        ResourceKey::RepoHead { root: ROOT.into() },
    ]
}

fn empty(key: &ResourceKey) -> Resource {
    match key {
        ResourceKey::Knowledge { .. } => Resource::Knowledge(Box::new(Knowledge {
            repo: REMOTE.into(),
            ..Knowledge::default()
        })),
        ResourceKey::Activity { .. } => Resource::Activity(Box::new(Activity {
            repo: REMOTE.into(),
            ..Activity::default()
        })),
        ResourceKey::ArchMap { .. } => Resource::ArchMap(Box::new(ArchMap {
            repo: REMOTE.into(),
            root: ROOT.into(),
            ..ArchMap::default()
        })),
        ResourceKey::ArchOverlay { .. } => Resource::ArchOverlay(Box::new(ArchOverlay {
            repo: REMOTE.into(),
            root: ROOT.into(),
            pr: 7,
            ..ArchOverlay::default()
        })),
        ResourceKey::RepoFindings { .. } => Resource::RepoFindings(RepoFindings {
            repo: REMOTE.into(),
            ..RepoFindings::default()
        }),
        ResourceKey::RepoHead { .. } => Resource::RepoHead(RepoHead {
            root: ROOT.into(),
            ..RepoHead::default()
        }),
        other => panic!("not a repo home key: {other:?}"),
    }
}

#[test]
fn each_repo_home_key_resolves_to_an_empty_value() {
    let dir = ReviewFlowTestDir::new();
    let state = review_flow_test_state(&dir);
    for key in keys() {
        let fetched = resources::fetch(&state, key.clone()).unwrap();
        assert_eq!(fetched.key, key);
        assert_eq!(fetched.version, ResourceVersion(0));
        assert_eq!(fetched.value, empty(&key));
        assert_eq!(resources::version(&state, key).unwrap(), ResourceVersion(0));
    }
}

#[test]
fn an_analytics_key_with_a_window_reads_the_repo_analytics() {
    let dir = ReviewFlowTestDir::new();
    let storage = dir.path().join("storage");
    er_store::root::with_process_test_storage_root(storage, || {
        let state = review_flow_test_state(&dir);
        let key = ResourceKey::Analytics {
            remote: REMOTE.into(),
            window_days: Some(30),
        };
        let fetched = resources::fetch(&state, key.clone()).unwrap();
        assert!(matches!(fetched.value, Resource::Analytics(_)));
        assert!(resources::version(&state, key).is_ok());
    });
}

#[test]
fn each_repo_home_command_answers_not_available_yet() {
    let dir = ReviewFlowTestDir::new();
    let state = review_flow_test_state(&dir);
    let commands = vec![
        Command::KnowledgeEdit {
            remote: REMOTE.into(),
            edit: KnowledgeEdit::Delete { id: "d-1".into() },
        },
        Command::ActivityPage {
            remote: REMOTE.into(),
            before_id: "a-1".into(),
        },
        Command::MemoryProposal {
            remote: REMOTE.into(),
            action: MemoryProposalAction::Reject { id: "m-1".into() },
        },
        Command::RunMemoryCondenseFor {
            remote: REMOTE.into(),
        },
        Command::ExtractArch { root: ROOT.into() },
        Command::ImportArch {
            root: ROOT.into(),
            json: "{}".into(),
        },
        Command::CompareArch {
            root: ROOT.into(),
            other_ref: "origin/release/v1.0.0".into(),
        },
        Command::RefreshKnowledge {
            remote: REMOTE.into(),
            root: ROOT.into(),
            doc_ids: vec!["d-1".into()],
        },
        Command::UndoSetupRun {
            remote: REMOTE.into(),
            run_id: "s-1".into(),
        },
        Command::SetRepoSetupSettings {
            remote: REMOTE.into(),
            settings: RepoSetupSettingsPatch::default(),
        },
        Command::ResetJournal {
            remote: REMOTE.into(),
        },
    ];
    for command in commands {
        assert!(er_service::settings_command(command.clone()).is_err());
        let error = resources::send(&state, command.clone()).unwrap_err();
        assert_eq!(error.kind, ErErrorKind::Unsupported, "{command:?}");
        assert!(error.message.ends_with("not available yet"), "{command:?}");
    }
}
