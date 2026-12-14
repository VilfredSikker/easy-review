use er_service::test_support::{er_core, er_github, er_store};
use std::path::Path;
use std::sync::Arc;

use er_core::tab_identity::DiffMode;
use er_protocol::{Command, ErError, ErErrorKind};
use er_service::front_end::TabKey;
use er_service::review_flow::driver::RoundRefused;
use er_service::{AppCommand, WorkspaceDeps, WorkspaceError};

use super::arena_resource_tests::{bucket, local_ports, open, wait_until, HoldingSink};
use super::diff_command_tests::send;
use super::diff_resource_tests::{listed, with_storage};
use super::{review_flow_test_state, ReviewFlowTestDir};
use crate::flow_service::{self, Control};
use crate::resources::content_routes;
use crate::service::actor_key;
use crate::state::DesktopState;
use er_service::ServiceHost;

const FLOW_CONFIG: &str = r#"
[ai_hub]
default_provider = "fake"

[ai_hub.providers.fake]
command = "/bin/sh"
args = ["-c", "exit 1", "fake", "{prompt}"]

[[ai_hub.providers.fake.models]]
id = "fake-1"
effort_levels = ["low", "high"]

[ai_hub.review_models]
fast = [{ provider_id = "fake", model_id = "fake-1" }]
standard = [{ provider_id = "fake", model_id = "fake-1" }]
advanced = [{ provider_id = "fake", model_id = "fake-1" }]
"#;

pub(super) fn flow_state(
    dir: &ReviewFlowTestDir,
    ports: er_github::Ports,
    sink: Arc<HoldingSink>,
) -> DesktopState {
    let deps = WorkspaceDeps::new(ports.clone()).with_jobs(sink);
    state_with(dir, ports, deps, FLOW_CONFIG)
}

pub(super) fn state_with(
    dir: &ReviewFlowTestDir,
    ports: er_github::Ports,
    deps: WorkspaceDeps,
    config: &str,
) -> DesktopState {
    let path = dir.path().join("settings").join("config.toml");
    std::fs::create_dir_all(path.parent().unwrap_or_else(|| Path::new("/")))
        .unwrap_or_else(|e| panic!("settings dir: {e}"));
    std::fs::write(&path, config).unwrap_or_else(|e| panic!("config: {e}"));
    let mut state = review_flow_test_state(dir);
    state.ports = ports;
    state.service = Arc::new(ServiceHost::with_app_records(deps, path, &state.app_owner));
    state
}

fn write_interrupted_deep(bucket: &str) {
    let bucket = Path::new(bucket);
    std::fs::create_dir_all(bucket).unwrap_or_else(|e| panic!("bucket: {e}"));
    let record = serde_json::json!({
        "version": 1, "diff_hash": "hash", "started_at": "t0",
        "holder": { "pid": 1, "label": "flow-1" },
        "kind": "deep",
        "stages": [
            { "id": "triage", "stage": "triage", "label": "Triage",
              "status": "complete", "diff_hash": "hash" },
            { "id": "finding:security", "stage": "finding", "label": "Security",
              "status": "running", "diff_hash": "hash" }
        ]
    });
    er_store::sidecar_fixtures::write_sidecar_json::<er_core::workflow::WorkflowRecord>(
        bucket, record,
    );
    std::fs::write(bucket.join(".diff-tmp.sha256"), "hash")
        .unwrap_or_else(|e| panic!("prepared diff hash: {e}"));
}

fn descriptor_bucket(
    state: &DesktopState,
    tab: &er_service::front_end::tabs_record::TabDescriptor,
) -> String {
    er_service::descriptor_bucket(&*state.ports.git, tab).unwrap_or_else(|e| panic!("{e}"))
}

fn recovered(
    state: &DesktopState,
    tab: &er_service::front_end::tabs_record::TabDescriptor,
    bucket: &str,
) -> bool {
    state
        .service
        .published_view(&actor_key(tab))
        .is_some_and(|view| view.review_flow(bucket).is_some())
}

fn start(state: &DesktopState, tab: TabKey, er_dir: String) -> Result<(), ErError> {
    super::on_a_thread(state, "flow start", move |state| {
        let wire = er_service::wire_tab_key(tab);
        let tab = crate::arena_service::tab(state, Some(wire))?;
        flow_service::run(
            state,
            &tab,
            er_dir,
            Control::Start {
                scope: "branch".into(),
                full: false,
            },
        )
    })
}

#[test]
fn a_flow_start_runs_on_the_tab_it_names() {
    with_storage(|dir| {
        let sink = Arc::new(HoldingSink::default());
        let state = flow_state(dir, local_ports(), Arc::clone(&sink));
        let painted = open(&state, dir.path(), "a");
        let active = open(&state, dir.path(), "b");
        let (painted_bucket, active_bucket) = (bucket(&state, &painted), bucket(&state, &active));
        assert_ne!(
            actor_key(&painted.1),
            actor_key(&active.1),
            "the fixture's two tabs share an actor"
        );

        let stale = start(&state, painted.0, active_bucket);
        assert!(stale.is_err(), "a start on a stale bucket ran: {stale:?}");
        let started = start(&state, painted.0, painted_bucket.clone());
        assert!(started.is_ok(), "{started:?}");

        assert!(
            recovered(&state, &painted.1, &painted_bucket),
            "no flow on the named tab's actor"
        );
        let other = state.service.published_view(&actor_key(&active.1));
        assert!(
            other.is_none_or(|view| view.review_flows.is_empty()),
            "the flow went to the active tab's actor"
        );
        sink.release();
    });
}

#[test]
fn a_refused_round_answers_as_the_outcome_it_is() {
    let refused = |refusal| flow_service::answered(Err(WorkspaceError::RoundRefused(refusal)));

    let unchanged = refused(RoundRefused::NothingChanged { round: 2 });
    let note = unchanged.unwrap_or_else(|e| panic!("an unchanged diff answered an error: {e:?}"));
    assert!(
        note.as_deref()
            .is_some_and(|note| note.starts_with("Up to date") && note.contains("round 2")),
        "{note:?}"
    );
    let at_cap = refused(RoundRefused::StepBack { after_round: 3 });
    let note = at_cap.unwrap_or_else(|e| panic!("a start at the cap answered an error: {e:?}"));
    assert!(
        note.as_deref()
            .is_some_and(|note| note.starts_with("Step back") && note.contains("round 3")),
        "{note:?}"
    );
    let failed = flow_service::answered(Err(WorkspaceError::Failed("no".into())));
    assert!(
        matches!(&failed, Err(error) if error.kind == ErErrorKind::Refused),
        "{failed:?}"
    );
}

#[test]
fn a_start_at_the_cap_shows_the_step_back_and_tells_it() {
    with_storage(|dir| {
        let sink = Arc::new(HoldingSink::default());
        let state = flow_state(dir, local_ports(), Arc::clone(&sink));
        let tab = open(&state, dir.path(), "a");
        let er_dir = bucket(&state, &tab);
        er_store::kinds::review_rounds::update_review_rounds(&er_dir, |rounds| {
            rounds.rounds = (1..=3)
                .map(|n| er_core::review_rounds::ReviewRound {
                    n,
                    diff_hash: format!("earlier-{n}"),
                    patterns: vec!["unchecked index".to_string()],
                    blocking_open: 1,
                    ..Default::default()
                })
                .collect();
        })
        .unwrap_or_else(|e| panic!("seed rounds: {e}"));

        let started = start(&state, tab.0, er_dir.clone());

        assert!(started.is_ok(), "{started:?}");
        let rounds = er_store::kinds::review_rounds::load_review_rounds(&er_dir)
            .unwrap_or_else(|| panic!("no rounds record"));
        assert_eq!(rounds.step_back.map(|card| card.after_round), Some(3));
        assert!(rounds.pending.is_none(), "a refused start counted a round");
        assert!(
            !recovered(&state, &tab.1, &er_dir),
            "a refused start ran a flow"
        );
        let told = crate::resources::notice::told(&state);
        assert!(
            matches!(told.as_slice(), [note] if note.starts_with("Step back")),
            "{told:?}"
        );
        sink.release();
    });
}

#[test]
fn a_flow_context_takes_the_saved_effort() {
    with_storage(|dir| {
        let sink = Arc::new(HoldingSink::default());
        let state = flow_state(dir, local_ports(), Arc::clone(&sink));
        let tab = open(&state, dir.path(), "a");
        let er_dir = bucket(&state, &tab);
        let pick = Command::SetAiEffort {
            effort: Some("high".into()),
        };
        let saved = send(&state, "set_ai_effort", pick);
        assert!(saved.is_ok(), "{saved:?}");

        let wire = er_service::wire_tab_key(tab.0);
        let context = super::on_a_thread(&state, "flow context", move |state| {
            let tab = crate::arena_service::tab(state, Some(wire))?;
            Ok::<_, ErError>(flow_service::context(state, &tab, Some("branch")))
        })
        .unwrap_or_else(|e| panic!("{e:?}"));

        assert_eq!(context.effort.as_deref(), Some("high"));
        let view = context.view.unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(view.target.er_dir, er_dir);
        sink.release();
    });
}

#[test]
fn acceptance_fetches_the_diff_of_the_tab_that_shows_the_run_target() {
    with_storage(|dir| {
        let sink = Arc::new(HoldingSink::default());
        let state = flow_state(dir, local_ports(), Arc::clone(&sink));
        let shown = open(&state, dir.path(), "a");
        let er_dir = bucket(&state, &shown);
        let wire = er_service::wire_tab_key(shown.0);
        let target = super::on_a_thread(&state, "flow context", move |state| {
            let tab = crate::arena_service::tab(state, Some(wire))?;
            Ok::<_, ErError>(flow_service::context(state, &tab, Some("branch")))
        })
        .unwrap_or_else(|e| panic!("{e:?}"))
        .view
        .unwrap_or_else(|e| panic!("{e}"))
        .target;
        assert_eq!(target.er_dir, er_dir);
        let content = state
            .service
            .tab_content(shown.0, &shown.1)
            .unwrap_or_else(|| panic!("no content"));
        assert!(
            er_service::review_flow::driver::shows_target(
                &content.tab.identity(),
                &content.context.er_dir,
                &target
            ),
            "the fixture's tab does not show its own target"
        );
        let accept = |target: er_core::task_target::BackgroundTaskTarget| {
            super::on_a_thread(&state, "acceptance diff", move |state| {
                flow_service::acceptance_diff(state, &target)
            })
        };

        let fetched = accept(target.clone()).unwrap_or_else(|e| panic!("{e}"));
        assert!(
            !fetched.trim().is_empty() && fetched.contains("src/f0.rs"),
            "{fetched:?}"
        );

        let staged =
            content_routes::set_tab_mode(&state, shown.0, "staged", DiffMode::Staged, None);
        assert!(staged.is_ok(), "{staged:?}");
        wait_until("the staged view to load", || {
            state
                .service
                .tab_content(shown.0, &shown.1)
                .is_some_and(|c| c.tab.mode == DiffMode::Staged)
        });
        let refused = accept(target).unwrap_err();
        assert!(refused.contains("no longer open"), "{refused}");
        sink.release();
    });
}

#[test]
fn a_review_flow_on_a_remote_pr_tab_keys_through_tabs() {
    with_storage(|dir| {
        let state = super::tab_key_tests::state(dir);
        let ports = super::tab_key_tests::ports();
        let (_, remote) = super::tab_key_tests::kinds(dir)
            .into_iter()
            .find(|(kind, _)| *kind == "remote PR")
            .unwrap_or_else(|| panic!("no remote PR kind"));
        let added = state.service.registry().send(AppCommand::NewTab {
            tab: remote.clone(),
        });
        assert!(added.is_ok(), "{added:?}");
        let resolved =
            er_service::front_end::tab_identity::resolve_descriptor(&*ports.git, &remote)
                .unwrap_or_else(|e| panic!("{e}"));
        assert_ne!(
            actor_key(&remote),
            resolved.repo_root,
            "the fixture keys one actor"
        );
        let er_dir =
            er_service::descriptor_bucket(&*ports.git, &remote).unwrap_or_else(|e| panic!("{e}"));
        write_interrupted_deep(&er_dir);

        let tabs = state.service.registry().tabs_view();
        flow_service::reconcile_on_load(&tabs, &ports, &state.service);

        wait_until("the remote PR's actor recovers its flow", || {
            recovered(&state, &remote, &er_dir)
        });
    });
}

#[test]
fn startup_recovery_recovers_each_listed_unloaded_tab() {
    with_storage(|dir| {
        let sink = Arc::new(HoldingSink::default());
        let state = flow_state(dir, local_ports(), Arc::clone(&sink));
        let tabs = [listed(&state, dir, "a"), listed(&state, dir, "b")];
        let buckets = tabs.clone().map(|(_, tab)| descriptor_bucket(&state, &tab));
        assert_ne!(buckets[0], buckets[1], "the fixture's two buckets are one");
        for bucket in &buckets {
            write_interrupted_deep(bucket);
        }
        for (key, tab) in &tabs {
            assert!(
                state.service.tab_content(*key, tab).is_none(),
                "a tab has loaded"
            );
        }

        super::on_a_thread(&state, "startup recovery", |state| {
            let tabs = state.service.registry().tabs_view();
            flow_service::reconcile_on_load(&tabs, &state.ports, &state.service);
        });

        for ((_, tab), bucket) in tabs.iter().zip(&buckets) {
            wait_until("each listed tab's flow is recovered", || {
                recovered(&state, tab, bucket)
            });
        }
        sink.release();
    });
}

#[test]
fn a_flow_on_a_tab_moved_off_its_restore_mode_keys_by_its_content_bucket() {
    with_storage(|dir| {
        let sink = Arc::new(HoldingSink::default());
        let state = flow_state(dir, local_ports(), Arc::clone(&sink));
        let moved = open(&state, dir.path(), "a");
        let staged =
            content_routes::set_tab_mode(&state, moved.0, "staged", DiffMode::Staged, None);
        assert!(staged.is_ok(), "{staged:?}");
        wait_until("the staged view to load", || {
            state
                .service
                .tab_content(moved.0, &moved.1)
                .is_some_and(|c| c.tab.mode == DiffMode::Staged)
        });
        let content_bucket = bucket(&state, &moved);
        assert_ne!(
            content_bucket,
            descriptor_bucket(&state, &moved.1),
            "the fixture's two buckets are one"
        );
        let other = open(&state, dir.path(), "b");
        let active = flow_service::entry(&state, None).unwrap_or_else(|e| panic!("{e:?}"));
        assert_eq!(active.key, other.0);

        let key = flow_service::flow_key(&state, &content_bucket, &active);

        assert_eq!(key, actor_key(&moved.1));
        sink.release();
    });
}

#[test]
fn a_flow_command_finds_the_flow_actor_after_a_tab_switch() {
    with_storage(|dir| {
        let sink = Arc::new(HoldingSink::default());
        let state = flow_state(dir, local_ports(), Arc::clone(&sink));
        let flow_tab = listed(&state, dir, "a");
        let other = listed(&state, dir, "b");
        let flow_bucket = descriptor_bucket(&state, &flow_tab.1);
        let active = || flow_service::entry(&state, None).unwrap_or_else(|e| panic!("{e:?}"));
        assert_eq!(active().key, other.0);

        let key = flow_service::flow_key(&state, &flow_bucket, &active());
        assert_eq!(key, actor_key(&flow_tab.1));

        write_interrupted_deep(&flow_bucket);
        let tabs = state.service.registry().tabs_view();
        flow_service::reconcile_on_load(&tabs, &state.ports, &state.service);
        wait_until("the recovered flow is published", || {
            recovered(&state, &flow_tab.1, &flow_bucket)
        });
        assert!(state
            .service
            .handle_for(&actor_key(&other.1))
            .view()
            .review_flow(&flow_bucket)
            .is_none());

        let closed = state
            .service
            .registry()
            .send(AppCommand::CloseTab { key: flow_tab.0 });
        assert!(closed.is_ok(), "{closed:?}");
        let key = flow_service::flow_key(&state, &flow_bucket, &active());
        assert_eq!(key, actor_key(&flow_tab.1));
        sink.release();
    });
}

#[test]
fn the_flow_module_names_no_app() {
    for (name, source) in [("flow_service.rs", include_str!("../flow_service.rs"))] {
        let body = source.split("#[cfg(test)]").next().unwrap_or(source);
        for app in ["AppState", ".app.lock(", "state.app"] {
            assert!(!body.contains(app), "{name} names {app}");
        }
    }
}

#[test]
fn a_rerun_on_a_staged_tab_reviews_the_staged_view() {
    with_storage(|dir| {
        let sink = Arc::new(HoldingSink::default());
        let state = flow_state(dir, local_ports(), Arc::clone(&sink));
        let tab = open(&state, dir.path(), "a");
        let staged = content_routes::set_tab_mode(&state, tab.0, "staged", DiffMode::Staged, None);
        assert!(staged.is_ok(), "{staged:?}");
        wait_until("the staged view to load", || {
            state
                .service
                .tab_content(tab.0, &tab.1)
                .is_some_and(|c| c.tab.mode == DiffMode::Staged)
        });
        let er_dir = bucket(&state, &tab);
        let record = serde_json::json!({
            "version": 1, "diff_hash": "hash", "started_at": "t0",
            "kind": "deep",
            "stages": [
                { "id": "triage", "stage": "triage", "label": "Triage",
                  "status": "complete", "diff_hash": "hash" },
                { "id": "finding:security", "stage": "finding", "label": "Security",
                  "status": "interrupted", "diff_hash": "hash" }
            ]
        });
        er_store::sidecar_fixtures::write_sidecar_json::<er_core::workflow::WorkflowRecord>(
            Path::new(&er_dir),
            record,
        );

        let wire = er_service::wire_tab_key(tab.0);
        let bucket_named = er_dir.clone();
        let rerun = super::on_a_thread(&state, "flow rerun", move |state| {
            let tab = crate::arena_service::tab(state, Some(wire))?;
            flow_service::run(state, &tab, bucket_named, Control::Rerun)
        });

        assert!(rerun.is_ok(), "{rerun:?}");
        assert!(
            recovered(&state, &tab.1, &er_dir),
            "no flow on the staged bucket"
        );
        sink.release();
    });
}
