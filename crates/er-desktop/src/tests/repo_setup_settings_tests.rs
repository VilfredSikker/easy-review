use er_protocol::{Command, ErErrorKind, RepoSetupSettingsPatch};
use er_service::test_support::er_store;

use super::{review_flow_test_state, ReviewFlowTestDir};
use crate::resources;

const REMOTE: &str = "northwind/ledger";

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
fn toggles_a_broken_config_refuses_leave_the_threshold_unsaved() {
    let dir = ReviewFlowTestDir::new();
    let storage = dir.path().join("storage");
    let config = dir.path().join("settings").join("config.toml");
    std::fs::create_dir_all(config.parent().unwrap()).unwrap();
    std::fs::write(&config, "[repo_setup\nnot toml").unwrap();
    er_store::root::with_process_test_storage_root(storage, || {
        let state = review_flow_test_state(&dir);
        let command = setup_settings(RepoSetupSettingsPatch {
            stale_threshold_pct: Some(45),
            suggest_on_flagged_docs: Some(false),
            ..RepoSetupSettingsPatch::default()
        });
        let error = resources::send(&state, command).unwrap_err();
        assert_eq!(error.kind, ErErrorKind::Refused, "{error:?}");
        let store = er_store::layout::store();
        assert!(
            er_store::kinds::knowledge::load_knowledge("northwind", "ledger", &store).is_none()
        );
    });
}
