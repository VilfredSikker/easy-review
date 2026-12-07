use crate::review_flow::driver::ReviewFlowHost;
use er_core::review_flow::{FlowState, FlowTaskProgress, FlowTaskStage, FlowTaskStatus};
use er_core::workflow::{
    StageStatus, WorkflowHolder, WorkflowKind, WorkflowOutcome, WorkflowRecord,
};
use er_github::ports::Ports;
use er_store::kinds::workflow_record;
use er_store::Scope;

use super::Harness;
use crate::protocol::Reply;

fn harness() -> Harness {
    Harness::new(Ports::cli())
}

fn task(id: &str, stage: FlowTaskStage, status: FlowTaskStatus) -> FlowTaskProgress {
    FlowTaskProgress {
        id: id.to_string(),
        stage,
        lens: None,
        label: id.to_string(),
        purpose: String::new(),
        provider_id: "p".to_string(),
        provider_label: "P".to_string(),
        model_id: "m".to_string(),
        model_label: "M".to_string(),
        status,
        error: None,
        background_task_id: None,
        round: None,
        total_rounds: None,
    }
}

fn running_finder() -> Vec<FlowTaskProgress> {
    vec![
        task("triage", FlowTaskStage::Triage, FlowTaskStatus::Done),
        task(
            "finding:security",
            FlowTaskStage::Finding,
            FlowTaskStatus::Running,
        ),
    ]
}

/// Writes the record the driver writes at start, under the holder named, and
/// closes it with `outcome` when one is given, as the terminal poll does.
fn write_record(
    er_dir: &str,
    kind: Option<WorkflowKind>,
    tasks: &[FlowTaskProgress],
    holder: WorkflowHolder,
    outcome: Option<WorkflowOutcome>,
) {
    let store = er_store::layout::store();
    let scope = Scope::dir(er_dir).unwrap();
    let mut record =
        workflow_record::new_record(kind, "hash", "t0".to_string(), holder, tasks, None);
    if outcome.is_some() {
        record.outcome = outcome;
        record.holder = None;
    }
    workflow_record::save(&store, &scope, &record).unwrap();
}

fn stored(er_dir: &str) -> WorkflowRecord {
    let scope = Scope::dir(er_dir).unwrap();
    workflow_record::load(&er_store::layout::store(), &scope)
        .unwrap()
        .unwrap()
}

fn record_of_a_dead_owner(
    harness: &Harness,
    er_dir: &str,
    kind: Option<WorkflowKind>,
    outcome: Option<WorkflowOutcome>,
) {
    let mut flows = harness.flows();
    let host = &mut flows.host;
    let lease = host.acquire_review_flow_lease(er_dir).unwrap();
    let holder = host.workflow_holder(er_dir).unwrap();
    write_record(er_dir, kind, &running_finder(), holder, outcome);
    host.release_review_flow_lease(&lease).unwrap();
}

#[test]
fn load_marks_a_dead_owners_running_stage_interrupted_and_spawns_nothing() {
    let root = tempfile::tempdir().unwrap();
    let er_dir = root.path().join("bucket").to_string_lossy().into_owned();
    er_store::root::with_test_storage_root(root.path(), || {
        let harness = harness();
        record_of_a_dead_owner(&harness, &er_dir, None, None);

        let reply = harness.reconcile(std::slice::from_ref(&er_dir));

        assert_eq!(
            reply,
            Reply::Reconciled {
                resumable: vec![er_dir.clone()]
            }
        );
        let record = stored(&er_dir);
        assert_eq!(
            record.stage("finding:security").unwrap().status,
            StageStatus::Interrupted
        );
        assert_eq!(record.outcome, Some(WorkflowOutcome::Interrupted));
        let flows = harness.flows();
        assert!(flows.host.tasks.is_empty(), "a load launches no stage");
        // The record projects into the flow view so the user can re-run it.
        assert!(matches!(
            flows.flows.review_flow_for(&er_dir).map(|flow| &flow.state),
            Some(FlowState::Interrupted { .. })
        ));
    });
}

#[test]
fn a_user_cancel_is_not_offered_on_load() {
    let root = tempfile::tempdir().unwrap();
    let er_dir = root.path().join("bucket").to_string_lossy().into_owned();
    er_store::root::with_test_storage_root(root.path(), || {
        let harness = harness();
        record_of_a_dead_owner(
            &harness,
            &er_dir,
            Some(WorkflowKind::Standard),
            Some(WorkflowOutcome::Cancelled),
        );

        harness.reconcile(std::slice::from_ref(&er_dir));

        let record = stored(&er_dir);
        assert_eq!(record.outcome, Some(WorkflowOutcome::Cancelled));
        assert_eq!(
            record.stage("finding:security").unwrap().status,
            StageStatus::Interrupted
        );
        let flows = harness.flows();
        assert!(
            flows.flows.review_flow_for(&er_dir).is_none(),
            "a cancelled run must not be offered for a re-run"
        );
        assert!(flows.host.tasks.is_empty());
    });
}

#[test]
fn a_triage_only_record_is_not_offered_on_load() {
    let root = tempfile::tempdir().unwrap();
    let er_dir = root.path().join("bucket").to_string_lossy().into_owned();
    er_store::root::with_test_storage_root(root.path(), || {
        let harness = harness();
        let holder = WorkflowHolder {
            pid: 1,
            label: "flow-1".to_string(),
        };
        let tasks = [task(
            "triage",
            FlowTaskStage::Triage,
            FlowTaskStatus::Running,
        )];
        write_record(&er_dir, Some(WorkflowKind::Standard), &tasks, holder, None);

        harness.reconcile(std::slice::from_ref(&er_dir));

        let record = stored(&er_dir);
        assert_eq!(
            record.stage("triage").unwrap().status,
            StageStatus::Interrupted
        );
        assert!(!record.resumable(), "a triage-only plan cannot resume");
        assert!(
            harness.flows().flows.review_flow_for(&er_dir).is_none(),
            "an unresumable record must not be offered"
        );
    });
}

/// A user cancel writes `cancelled` while its finders are still draining,
/// and a failed run wrote `failed` before it stopped. Either outcome is
/// the truth about what happened; reconcile may interrupt the stage but
/// must not turn the run into an interrupted one the load offers to finish.
#[test]
fn reconcile_preserves_a_user_cancel_and_a_failure() {
    let root = tempfile::tempdir().unwrap();
    er_store::root::with_test_storage_root(root.path(), || {
        for (outcome, offered) in [
            (WorkflowOutcome::Cancelled, false),
            (WorkflowOutcome::Failed, true),
        ] {
            let er_dir = root
                .path()
                .join(format!("bucket-{outcome:?}"))
                .to_string_lossy()
                .into_owned();
            let harness = harness();
            record_of_a_dead_owner(
                &harness,
                &er_dir,
                Some(WorkflowKind::Standard),
                Some(outcome),
            );

            harness.reconcile(std::slice::from_ref(&er_dir));

            let record = stored(&er_dir);
            assert_eq!(
                record.stage("finding:security").unwrap().status,
                StageStatus::Interrupted,
                "{outcome:?}"
            );
            assert_eq!(record.outcome, Some(outcome), "the outcome is kept");
            assert_eq!(
                record.offers_rerun(),
                offered,
                "{outcome:?}: only a run worth finishing is offered"
            );
        }
    });
}

#[test]
fn load_leaves_a_record_whose_lease_is_held_alone() {
    let root = tempfile::tempdir().unwrap();
    let er_dir = root.path().join("bucket").to_string_lossy().into_owned();
    er_store::root::with_process_test_storage_root(root.path(), || {
        let harness = harness();
        let scope = Scope::dir(&er_dir).unwrap();
        let holder = er_store::layout::store()
            .lease(&scope, std::time::Duration::from_secs(5), "other")
            .unwrap();
        let tasks = [task(
            "finding:security",
            FlowTaskStage::Finding,
            FlowTaskStatus::Running,
        )];
        let owner = WorkflowHolder {
            pid: 1,
            label: "flow-1".to_string(),
        };
        write_record(&er_dir, Some(WorkflowKind::Standard), &tasks, owner, None);

        harness.reconcile(std::slice::from_ref(&er_dir));

        let record = stored(&er_dir);
        assert_eq!(
            record.stage("finding:security").unwrap().status,
            StageStatus::Running
        );
        assert_eq!(record.outcome, None);
        // A live owner's record is not offered for re-run.
        assert!(harness.flows().flows.review_flow_for(&er_dir).is_none());
        drop(holder);
    });
}

mod rounds {
    use super::super::driver::{dirs, fake_config, flow_in, interrupted_record, view, with_script};
    use er_core::review_flow::FlowState;
    use er_core::review_rounds::{PendingRound, ReviewRound, ReviewRounds, RoundKind, StepBack};
    use er_core::workflow::StageStatus;
    use er_store::kinds::review_rounds::{load_review_rounds, update_review_rounds};

    fn held(bucket: &str) -> ReviewRounds {
        load_review_rounds(bucket).unwrap_or_default()
    }

    fn failing_round(n: u32) -> ReviewRound {
        ReviewRound {
            n,
            diff_hash: format!("earlier-{n}"),
            started_at: format!("2026-12-0{n}T00:00:00Z"),
            finished_at: format!("2026-12-0{n}T01:00:00Z"),
            patterns: vec!["unchecked index".to_string()],
            blocking_open: 1,
            ..ReviewRound::default()
        }
    }

    fn three_failing_rounds(bucket: &str) {
        update_review_rounds(bucket, |rounds| {
            rounds.rounds = (1..=3).map(failing_round).collect();
        })
        .unwrap();
    }

    #[test]
    fn done_records_a_round() {
        let _serial = er_agent::agent_slots::test_serial();
        let dir = tempfile::tempdir().unwrap();
        let config = fake_config(&dirs(dir.path()).bucket, "general", &[]);
        flow_in(dir.path(), &config, |harness, dirs| {
            harness.start("branch").unwrap();
            let pending = held(&dirs.bucket).pending.expect("a pending round");
            assert!(!pending.started_at.is_empty());
            assert_eq!(pending.kind, RoundKind::Full);
            assert_eq!(pending.diff_hash, harness.flow(&dirs.bucket).diff_hash);
            assert!(!pending.file_hashes.is_empty());

            harness.run_until_terminal(&dirs.bucket);

            let flow = harness.flow(&dirs.bucket);
            assert!(
                matches!(flow.state, FlowState::Done { .. }),
                "{:?}",
                flow.state
            );
            let rounds = held(&dirs.bucket);
            assert_eq!(rounds.pending, None);
            assert_eq!(rounds.rounds.len(), 1);
            let round = &rounds.rounds[0];
            assert_eq!(round.n, 1);
            assert_eq!(round.kind, RoundKind::Full);
            assert_eq!(Some(round.depth), flow.depth);
            assert_eq!(round.diff_hash, flow.diff_hash);
            assert_eq!(round.started_at, pending.started_at);
            assert!(!round.started_at.is_empty());
            assert!(!round.finished_at.is_empty());
            assert!(round.passed);
            assert_eq!(rounds.rounds_to_pass, Some(1));

            let again = harness.start("branch").unwrap_err().to_string();
            assert!(
                again.contains("Nothing changed since review round 1"),
                "{again}"
            );
            assert_eq!(held(&dirs.bucket).rounds.len(), 1);
        });
    }

    #[test]
    fn step_back_starts_no_stage() {
        let _serial = er_agent::agent_slots::test_serial();
        let dir = tempfile::tempdir().unwrap();
        let config = fake_config(&dirs(dir.path()).bucket, "general", &[]);
        flow_in(dir.path(), &config, |harness, dirs| {
            three_failing_rounds(&dirs.bucket);

            let refused = harness.start("branch").unwrap_err().to_string();

            assert!(refused.contains("Review stopped"), "{refused}");
            assert!(harness.flows().host.tasks.is_empty(), "no stage started");
            assert!(harness
                .flows()
                .flows
                .review_flow_for(&dirs.bucket)
                .is_none());
            let rounds = held(&dirs.bucket);
            assert_eq!(rounds.pending, None);
            let StepBack {
                after_round,
                patterns,
                created_at,
            } = rounds.step_back.expect("the step-back item");
            assert_eq!(after_round, 3);
            assert_eq!(patterns, ["unchecked index"]);
            assert!(!created_at.is_empty());
            assert!(crate::review_flow::arena::check_bucket_admission(&dirs.bucket).is_ok());
        });
    }

    #[test]
    fn full_by_hand_ignores_cap() {
        let _serial = er_agent::agent_slots::test_serial();
        let dir = tempfile::tempdir().unwrap();
        let config = fake_config(&dirs(dir.path()).bucket, "general", &[]);
        flow_in(dir.path(), &config, |harness, dirs| {
            three_failing_rounds(&dirs.bucket);
            assert!(harness.start("branch").is_err());

            harness.start_full("branch").unwrap();
            let rounds = held(&dirs.bucket);
            assert_eq!(rounds.step_back, None);
            assert_eq!(
                rounds.pending.as_ref().map(|pending| pending.kind),
                Some(RoundKind::FullByHand)
            );
            harness.run_until_terminal(&dirs.bucket);

            let rounds = held(&dirs.bucket);
            assert_eq!(rounds.rounds.len(), 4);
            assert_eq!(rounds.rounds[3].kind, RoundKind::FullByHand);
            assert_eq!(rounds.rounds[3].n, 4);
        });
    }

    #[test]
    fn resume_records_no_round() {
        let _serial = er_agent::agent_slots::test_serial();
        let dir = tempfile::tempdir().unwrap();
        let config = fake_config(&dirs(dir.path()).bucket, "general", &[]);
        flow_in(dir.path(), &config, |harness, dirs| {
            interrupted_record(&dirs.bucket, StageStatus::Interrupted, StageStatus::Pending);
            let pending = PendingRound {
                started_at: "2026-12-01T00:00:00Z".to_string(),
                ..PendingRound::default()
            };
            update_review_rounds(&dirs.bucket, |rounds| {
                rounds.pending = Some(pending.clone());
            })
            .unwrap();

            harness.rerun(&dirs.bucket).unwrap();
            harness.run_until_terminal(&dirs.bucket);

            assert!(matches!(
                harness.flow(&dirs.bucket).state,
                FlowState::Done { .. }
            ));
            let rounds = held(&dirs.bucket);
            assert!(rounds.rounds.is_empty(), "{rounds:?}");
            assert_eq!(rounds.pending, Some(pending));
        });
    }

    #[test]
    fn a_cancelled_flow_leaves_no_pending_round() {
        let _serial = er_agent::agent_slots::test_serial();
        let dir = tempfile::tempdir().unwrap();
        let config = fake_config(&dirs(dir.path()).bucket, "general", &[]);
        flow_in(dir.path(), &config, |harness, dirs| {
            harness.start("branch").unwrap();
            assert!(held(&dirs.bucket).pending.is_some());

            assert!(harness.cancel(&dirs.bucket));
            harness.run_until_terminal(&dirs.bucket);
            harness.drain(&dirs.bucket);

            let rounds = held(&dirs.bucket);
            assert_eq!(rounds.pending, None);
            assert!(rounds.rounds.is_empty());
        });
    }

    #[test]
    fn a_start_that_fails_after_planning_clears_pending_and_keeps_the_step_back() {
        let _serial = er_agent::agent_slots::test_serial();
        let dir = tempfile::tempdir().unwrap();
        let config = fake_config(&dirs(dir.path()).bucket, "general", &[]);
        flow_in(dir.path(), &config, |harness, dirs| {
            three_failing_rounds(&dirs.bucket);
            assert!(harness.start("branch").is_err());
            let shown = held(&dirs.bucket).step_back.expect("the step-back item");
            std::fs::write(
                std::path::Path::new(&dirs.bucket).join("flow-backups"),
                "not a directory",
            )
            .unwrap();

            let failed = harness.start_full("branch").unwrap_err();

            assert!(format!("{failed:#}").contains("archive"), "{failed:#}");
            let rounds = held(&dirs.bucket);
            assert_eq!(rounds.pending, None);
            assert_eq!(rounds.step_back, Some(shown));
            assert_eq!(rounds.rounds.len(), 3);
        });
    }

    const TWO_FILES: &str = "diff --git a/src/a.rs b/src/a.rs\n--- a/src/a.rs\n+++ b/src/a.rs\n@@ -1 +1 @@\n-a\n+a1\ndiff --git a/src/b.rs b/src/b.rs\n--- a/src/b.rs\n+++ b/src/b.rs\n@@ -1 +1 @@\n-b\n+b1\n";

    fn changes_only_config(bucket: &str) -> er_core::config::ErConfig {
        let script = er_agent::test_support::staged_script(
            &"case \"$1\" in\n\
             *scoped/general.json*) __PREAMBLE__; grep -q 'src/b.rs' \"$out/diff-tmp\" && exit 3; mkdir -p \"$out/scoped\"; printf '{\"version\":1,\"diff_hash\":\"%s\",\"files\":{}}' \"$h\" > \"$out/scoped/general.json\" ;;\n\
             *triage.json*) __PREAMBLE__; printf '{\"version\":1,\"diff_hash\":\"%s\",\"verdict\":{\"primary\":\"general\",\"experts\":[]}}' \"$h\" > \"$out/triage.json\" ;;\n\
             *review.json*) __PREAMBLE__; __REVIEW__ ;;\n\
             *) echo \"unexpected review-flow prompt\" >&2; exit 2 ;;\n\
             esac"
                .replace("__PREAMBLE__", er_agent::test_support::STAGING_PREAMBLE)
                .replace("__REVIEW__", er_agent::test_support::WRITE_REVIEW_SIDECARS),
            bucket,
        );
        with_script(script)
    }

    #[test]
    fn changes_only_flow_stamps_scoped_overlays() {
        let _serial = er_agent::agent_slots::test_serial();
        let dir = tempfile::tempdir().unwrap();
        let config = changes_only_config(&dirs(dir.path()).bucket);
        flow_in(dir.path(), &config, |harness, dirs| {
            let mut first = view(dirs);
            first.raw_diff = TWO_FILES.to_string();
            harness.set_context(&config, first.clone());
            harness.start("branch").unwrap();
            harness.run_until_terminal(&dirs.bucket);
            assert_eq!(held(&dirs.bucket).rounds.len(), 1);
            let review_json = std::path::Path::new(&dirs.bucket).join("review.json");
            let reviewed = std::fs::read(&review_json).unwrap();

            let first_hash = er_core::hash::compute_diff_hash(TWO_FILES);
            let verdict = |file: &str, title: &str| er_core::arbiter::ArbiterVerdict {
                id: er_core::identity::finding_key(file, Some(1), title),
                file: file.to_string(),
                verdict: er_core::arbiter::ArbiterRuling::Dropped,
                confidence: None,
                merged_into: None,
                rationale: String::new(),
                raised_by: Vec::new(),
                providers: Vec::new(),
            };
            er_store::kinds::arbiter::write_arbiter_review(
                &dirs.bucket,
                &er_core::arbiter::ArbiterReview {
                    version: 1,
                    diff_hash: first_hash,
                    created_at: String::new(),
                    run_id: "run-1".to_string(),
                    verdicts: vec![
                        verdict("src/a.rs", "In scope"),
                        verdict("src/b.rs", "Outside"),
                    ],
                },
            )
            .unwrap();

            let mut second = first;
            second.raw_diff = TWO_FILES.replace("+a1", "+a2");
            let new_hash = er_core::hash::compute_diff_hash(&second.raw_diff);
            harness.set_context(&config, second);
            harness.start("branch").unwrap();
            let pending = held(&dirs.bucket).pending.expect("a pending round");
            assert_eq!(pending.kind, RoundKind::ChangesOnly);
            harness.run_until_terminal(&dirs.bucket);

            let flow = harness.flow(&dirs.bucket);
            assert!(
                matches!(flow.state, FlowState::Done { .. }),
                "{:?} {:?}",
                flow.state,
                flow.failed_finders
            );
            assert!(flow.tasks.iter().all(|task| task.id != "triage"));
            assert_eq!(flow.lenses, ["general"]);
            let rounds = held(&dirs.bucket);
            assert_eq!(rounds.rounds.len(), 2);
            assert_eq!(rounds.rounds[1].kind, RoundKind::ChangesOnly);
            assert_eq!(rounds.rounds[1].diff_hash, new_hash);

            assert_eq!(std::fs::read(&review_json).unwrap(), reviewed);
            let overlay =
                er_store::layout::read_found::<er_core::scoped::ScopedReview>(&dirs.bucket, ())
                    .expect("the stamped overlay");
            assert!(overlay.host_stamped);
            assert_eq!(overlay.scope_paths, ["src/a.rs"]);
            assert_eq!(overlay.diff_hash, new_hash);
            assert_eq!(
                overlay.file_hashes.get("src/a.rs"),
                er_core::hash::compute_per_file_hashes(&TWO_FILES.replace("+a1", "+a2"))
                    .get("src/a.rs")
            );

            let arbiter = er_store::kinds::arbiter::load_arbiter_review(&dirs.bucket)
                .expect("the carried arbiter");
            assert_eq!(arbiter.diff_hash, new_hash);
            let files: Vec<&str> = arbiter.verdicts.iter().map(|v| v.file.as_str()).collect();
            assert_eq!(files, ["src/b.rs"]);

            let state = er_store::kinds::loader::load_ai_state(&dirs.bucket, &new_hash, None);
            assert!(!state.is_stale);
            assert_eq!(
                state.review.expect("the composed review").diff_hash,
                new_hash
            );
        });
    }
}
