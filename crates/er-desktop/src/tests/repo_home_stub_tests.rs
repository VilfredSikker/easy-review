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

fn setup_settings(settings: RepoSetupSettingsPatch) -> Command {
    Command::SetRepoSetupSettings {
        remote: REMOTE.into(),
        settings,
    }
}

#[test]
fn setup_settings_save_the_threshold_per_repo_and_the_toggles_globally() {
    let dir = ReviewFlowTestDir::new();
    let storage = dir.path().join("storage");
    er_store::root::with_process_test_storage_root(storage, || {
        let state = review_flow_test_state(&dir);
        let command = setup_settings(RepoSetupSettingsPatch {
            stale_threshold_pct: Some(45),
            suggest_on_out_of_date_docs: Some(false),
            ..RepoSetupSettingsPatch::default()
        });
        assert!(er_service::settings_command(command.clone()).is_err());
        resources::send(&state, command).unwrap();

        let store = er_store::layout::store();
        let knowledge =
            er_store::kinds::knowledge::load_knowledge("northwind", "ledger", &store).unwrap();
        assert_eq!(knowledge.settings.stale_threshold_pct, 45);
        let config = state.service.settings().view().config.repo_setup;
        assert!(!config.suggest_on_out_of_date_docs);
        assert!(config.suggest_on_instruction_files);
        assert!(config.suggest_on_flagged_docs);
        let written =
            std::fs::read_to_string(dir.path().join("settings").join("config.toml")).unwrap();
        assert!(
            written.contains("suggest_on_out_of_date_docs = false"),
            "{written}"
        );
    });
}

#[test]
fn a_setup_threshold_out_of_range_changes_nothing() {
    let dir = ReviewFlowTestDir::new();
    let storage = dir.path().join("storage");
    er_store::root::with_process_test_storage_root(storage, || {
        let state = review_flow_test_state(&dir);
        for pct in [0, 101, 300] {
            let command = setup_settings(RepoSetupSettingsPatch {
                stale_threshold_pct: Some(pct),
                suggest_on_flagged_docs: Some(false),
                ..RepoSetupSettingsPatch::default()
            });
            let error = resources::send(&state, command).unwrap_err();
            assert_eq!(error.kind, ErErrorKind::Invalid, "{pct}: {error:?}");
        }
        let store = er_store::layout::store();
        assert!(
            er_store::kinds::knowledge::load_knowledge("northwind", "ledger", &store).is_none()
        );
        assert!(
            state
                .service
                .settings()
                .view()
                .config
                .repo_setup
                .suggest_on_flagged_docs
        );
        assert!(!dir.path().join("settings").join("config.toml").exists());
    });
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
