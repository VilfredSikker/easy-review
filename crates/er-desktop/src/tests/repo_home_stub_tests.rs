use er_protocol::{
    Command, ErErrorKind, RepoHead, RepoSetupSettingsPatch, Resource, ResourceKey, ResourceVersion,
};
use er_service::test_support::er_store;

use super::{review_flow_test_state, ReviewFlowTestDir};
use crate::resources;

const REMOTE: &str = "northwind/ledger";
const ROOT: &str = "/work/ledger";

fn keys() -> Vec<ResourceKey> {
    vec![ResourceKey::RepoHead { root: ROOT.into() }]
}

fn empty(key: &ResourceKey) -> Resource {
    match key {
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
    let commands = vec![Command::SetRepoSetupSettings {
        remote: REMOTE.into(),
        settings: RepoSetupSettingsPatch::default(),
    }];
    for command in commands {
        assert!(er_service::settings_command(command.clone()).is_err());
        let error = resources::send(&state, command.clone()).unwrap_err();
        assert_eq!(error.kind, ErErrorKind::Unsupported, "{command:?}");
        assert!(error.message.ends_with("not available yet"), "{command:?}");
    }
}

#[test]
fn a_knowledge_refresh_without_a_checkout_is_refused_and_starts_no_task() {
    let dir = ReviewFlowTestDir::new();
    let storage = dir.path().join("storage");
    er_store::root::with_process_test_storage_root(storage, || {
        let state = review_flow_test_state(&dir);
        let command = Command::RefreshKnowledge {
            remote: REMOTE.into(),
            root: dir
                .path()
                .join("no-checkout")
                .to_string_lossy()
                .into_owned(),
            doc_ids: vec!["d-1".into()],
        };
        let error = resources::send(&state, command).unwrap_err();
        assert_eq!(error.kind, ErErrorKind::Refused, "{error:?}");
        assert!(error.message.starts_with("Knowledge refresh"), "{error:?}");
        assert!(state.service.tasks().rows().is_empty());
    });
}
