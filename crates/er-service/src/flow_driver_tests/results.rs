use std::path::Path;
use std::process::Command;

use crate::review_flow::arena::{load_run, save_run, ArenaPaths};
use crate::review_flow::driver::{
    filtered_review_diff, FlowAcceptance, ReviewFlowHost, ReviewFlowResults,
};
use er_core::arena::model::{ArenaRun, ArenaRunKind, RunStatus};
use er_core::config::ErConfig;
use er_core::review_flow::{FlowState, ReviewFlow};
use er_core::tab_identity::{DiffMode, TabIdentity};
use er_core::task_target::BackgroundTaskTarget;
use er_github::ports::Ports;
use serde_json::json;
use tempfile::TempDir;

use super::Harness;
use crate::protocol::AcceptanceDiff;

struct Fixture {
    repo: TempDir,
    harness: Harness,
    target: BackgroundTaskTarget,
    er_dir: String,
    run_id: String,
}

// The lint gate reads this file alone, without the module's `cfg(test)`.
#[cfg(test)]
fn git(root: &Path, args: &[&str]) {
    let output = Command::new("git")
        .args(args)
        .current_dir(root)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

/// The diff the open view of the target shows now, read by the rules the
/// desktop reads it by before it sends an acceptance (`current_review_diff`).
fn fresh_diff(target: &BackgroundTaskTarget) -> String {
    let id = TabIdentity {
        repo_root: &target.repo_root,
        current_branch: &target.branch_label,
        base_branch: &target.base_branch,
        mode: DiffMode::Branch,
        tour_is_pr: false,
        remote_repo: None,
        pr_number: None,
        local_branch_view: Some(&target.branch_label),
        pr_head_ref: None,
        checkout_root: Some(&target.repo_root),
    };
    let raw = er_github::diff_load::fetch_raw(
        &*Ports::cli().git,
        &*Ports::cli().github,
        &id,
        "branch",
        false,
    )
    .unwrap();
    let globs =
        crate::app_records::projects::pins::review_ignore_globs_for_repo(&target.repo_root, None);
    filtered_review_diff(&raw, &globs)
}

fn with_fixture(f: impl FnOnce(&Fixture)) {
    let repo = tempfile::tempdir().unwrap();
    let storage = repo.path().to_path_buf();
    er_store::root::with_test_storage_root(storage, || f(&fixture(repo)));
}

fn fixture(repo: TempDir) -> Fixture {
    let root = repo.path();
    git(root, &["init", "-b", "main"]);
    std::fs::write(root.join(".git/info/exclude"), ".er/\n").unwrap();
    git(root, &["config", "user.email", "test@example.com"]);
    git(root, &["config", "user.name", "Test"]);
    git(root, &["config", "commit.gpgsign", "false"]);
    std::fs::write(root.join("file.txt"), "base\n").unwrap();
    git(root, &["add", "file.txt"]);
    git(root, &["commit", "-m", "base"]);
    git(root, &["checkout", "-b", "feature"]);
    std::fs::write(root.join("file.txt"), "base\nfeature\n").unwrap();
    git(root, &["add", "file.txt"]);
    git(root, &["commit", "-m", "feature"]);

    let root = root.to_string_lossy().into_owned();
    let er_dir = format!("{root}/.er");
    let target = BackgroundTaskTarget {
        repo_root: root.clone(),
        er_dir: er_dir.clone(),
        branch_label: "feature".into(),
        base_branch: "main".into(),
        scope: "branch".into(),
        pr_number: None,
        remote_repo: None,
        managed_local: true,
    };
    let run_id = "flow-run".to_string();
    let hash = er_core::hash::compute_diff_hash(&fresh_diff(&target));
    let run: ArenaRun = serde_json::from_value(json!({
        "id": run_id,
        "branch_ref": "feature",
        "base_branch": "main",
        "scope": "branch",
        "diff_hash": hash,
        "created_at": "2026-10-23T00:00:00Z",
        "completed_at": "2026-10-23T00:01:00Z",
        "status": "complete",
        "config": {
            "reviewers": [], "rounds": 2,
            "arbiter": {"provider_id": "fake", "model_id": "test"},
            "auto_accept_threshold": 0.0, "scope": "branch", "run_kind": "models"
        },
        "reviewers": [],
        "findings": [
            {"id":"kept","file":"file.txt","line":2,"title":"Kept finding","body":"Details","severity_by_round":{"1":"medium"},"raised_by":[],"verdict":"kept","confidence":0.9,"rationale":"","rounds":[]},
            {"id":"dropped","file":"file.txt","line":1,"title":"Dropped finding","body":"Details","severity_by_round":{"1":"low"},"raised_by":[],"verdict":"dropped","confidence":0.4,"rationale":"","rounds":[]}
        ],
        "cost_estimate": {"tokens_in":0,"tokens_out":0,"usd":0.0},
        "accepted_finding_ids": []
    }))
    .unwrap();
    save_run(&ArenaPaths::for_run(Path::new(&er_dir), &run_id), &run).unwrap();

    let mut flow = ReviewFlow::new(hash);
    flow.arena_run_id = Some(run_id.clone());
    flow.state = FlowState::Done {
        kept: 1,
        dropped: 1,
        awaiting_accept: 1,
    };
    let harness = Harness::new(Ports::cli());
    {
        let mut flows = harness.flows();
        flows.flows.insert(er_dir.clone(), flow);
        flows
            .flows
            .remember_review_flow_run_target(&target, &run_id);
    }
    Fixture {
        repo,
        harness,
        target,
        er_dir,
        run_id,
    }
}

impl Fixture {
    /// Accepts `ids` from the flow's run with the fresh diff of its target,
    /// as `FlowCommand::AcceptFindings` does.
    fn accept(&self, ids: &[&str]) -> anyhow::Result<usize> {
        let current = AcceptanceDiff {
            target: self.target.clone(),
            diff: Ok(fresh_diff(&self.target)),
        };
        self.accept_with(Some(current), ids)
    }

    fn accept_with(&self, current: Option<AcceptanceDiff>, ids: &[&str]) -> anyhow::Result<usize> {
        self.take(current, ids).map(|taken| taken.accepted)
    }

    fn take(
        &self,
        current: Option<AcceptanceDiff>,
        ids: &[&str],
    ) -> anyhow::Result<FlowAcceptance> {
        let mut guard = self.harness.flows();
        let flows = &mut *guard;
        flows.host.acceptance = current;
        let ids = ids.iter().map(|id| (*id).to_owned()).collect();
        let accepted = flows.flows.accept_review_flow_findings(
            &mut flows.host,
            &self.er_dir,
            &self.run_id,
            ids,
        );
        flows.host.acceptance = None;
        accepted
    }

    fn open_view(&self) -> Option<AcceptanceDiff> {
        Some(AcceptanceDiff {
            target: self.target.clone(),
            diff: Ok(fresh_diff(&self.target)),
        })
    }

    fn move_head(&self) {
        std::fs::write(
            self.repo.path().join("file.txt"),
            "base\nfeature\nmore after the review\n",
        )
        .unwrap();
    }

    fn store_target(&self) {
        er_store::sidecar_fixtures::write_sidecar_json::<er_core::workflow::WorkflowRecord>(
            Path::new(&self.er_dir),
            json!({"version": 1, "diff_hash": "a newer diff", "started_at": "t0", "stages": []}),
        );
        er_store::kinds::workflow_record::remember_run_target(
            &er_store::layout::store(),
            &er_store::Scope::dir(Path::new(&self.er_dir)).unwrap(),
            er_core::workflow::WorkflowRunTarget::of(&self.run_id, &self.target),
        )
        .unwrap();
    }

    fn replace_flow(&self) {
        let mut guard = self.harness.flows();
        let mut flow = ReviewFlow::new("a newer diff".to_string());
        flow.arena_run_id = Some("new-flow-run".into());
        flow.state = FlowState::Done {
            kept: 7,
            dropped: 0,
            awaiting_accept: 7,
        };
        guard.flows.insert(self.er_dir.clone(), flow);
    }

    fn accepted_rows(&self) -> Vec<er_core::accepted_findings::AcceptedFinding> {
        er_store::sidecar_fixtures::read_sidecar::<er_core::accepted_findings::AcceptedFindings>(
            Path::new(&self.er_dir),
        )
        .findings
    }

    fn results(&self, run_id: &str) -> anyhow::Result<ReviewFlowResults> {
        self.harness
            .flows()
            .flows
            .review_flow_results(&self.er_dir, run_id)
    }

    fn paths(&self) -> ArenaPaths {
        ArenaPaths::for_run(Path::new(&self.er_dir), &self.run_id)
    }

    fn with_lease<R>(&self, f: impl FnOnce() -> R) -> R {
        let lease = self
            .harness
            .flows()
            .host
            .acquire_review_flow_lease(&self.er_dir)
            .unwrap();
        let result = f();
        self.harness
            .flows()
            .host
            .release_review_flow_lease(&lease)
            .unwrap();
        result
    }
}

fn historical_run(fixture: &Fixture, id: &str, status: RunStatus) -> ArenaPaths {
    let paths = ArenaPaths::for_run(Path::new(&fixture.er_dir), id);
    let mut run = load_run(&fixture.paths()).unwrap();
    run.id = id.into();
    run.status = status;
    save_run(&paths, &run).unwrap();
    paths
}

fn already_in_use(error: &anyhow::Error) -> bool {
    error
        .to_string()
        .contains("A review flow is already using this review bucket")
}

#[test]
fn acceptance_recovers_an_interrupted_history_run_in_the_captured_bucket() {
    for status in [RunStatus::Running { round: 1 }, RunStatus::Queued] {
        with_fixture(|fixture| {
            let paths = historical_run(fixture, "interrupted", status.clone());
            let before = std::fs::read(paths.run_json()).unwrap();
            crate::review_flow::arena::list_summaries(Path::new(&fixture.er_dir), None).unwrap();
            assert_eq!(std::fs::read(paths.run_json()).unwrap(), before);

            assert_eq!(fixture.accept(&["kept"]).unwrap(), 1);
            assert!(
                matches!(load_run(&paths).unwrap().status, RunStatus::Failed),
                "{status:?}"
            );
        });
    }
}

#[test]
fn recovery_preserves_registered_running_and_terminal_writers() {
    for status in [RunStatus::Running { round: 1 }, RunStatus::Cancelled] {
        with_fixture(|fixture| {
            let paths = historical_run(fixture, "owned", RunStatus::Running { round: 1 });
            let before = std::fs::read(paths.run_json()).unwrap();
            let arena = fixture.harness.flows().host.arena.clone();
            arena.insert_for_test("owned", &fixture.er_dir, status);
            // The control map is authoritative for live writers.
            fixture
                .harness
                .reconcile(std::slice::from_ref(&fixture.er_dir));
            crate::review_flow::arena::list_summaries(Path::new(&fixture.er_dir), None).unwrap();
            assert_eq!(std::fs::read(paths.run_json()).unwrap(), before);
            let error = fixture.with_lease(|| fixture.accept(&["kept"]).unwrap_err());
            assert!(already_in_use(&error), "{error:#}");
            arena.remove("owned");
        });
    }
}

fn lease_of_another_owner(er_dir: &str) -> er_store::LeaseGuard {
    let store = er_store::layout::store();
    let scope = er_store::Scope::dir(er_dir).unwrap();
    std::thread::spawn(move || {
        store
            .lease(&scope, er_store::DEFAULT_LOCK_TIMEOUT, "arena-1")
            .unwrap()
    })
    .join()
    .unwrap()
}

fn leaves_a_leased_run_alone(recover: impl Fn(&Fixture)) {
    for status in [RunStatus::Running { round: 1 }, RunStatus::Queued] {
        with_fixture(|fixture| {
            let paths = historical_run(fixture, "elsewhere", status.clone());
            let before = std::fs::read(paths.run_json()).unwrap();
            let lease = lease_of_another_owner(&fixture.er_dir);

            recover(fixture);
            assert_eq!(
                load_run(&paths).unwrap().status,
                status,
                "a live owner holds the bucket"
            );
            assert_eq!(std::fs::read(paths.run_json()).unwrap(), before);

            drop(lease);
            recover(fixture);
            assert_eq!(load_run(&paths).unwrap().status, RunStatus::Failed);
            crate::review_flow::arena::check_bucket_admission(&fixture.er_dir).unwrap();
        });
    }
}

#[test]
fn a_load_leaves_a_run_alone_while_another_owner_holds_the_bucket() {
    leaves_a_leased_run_alone(|fixture| {
        fixture
            .harness
            .reconcile(std::slice::from_ref(&fixture.er_dir));
    });
}

#[test]
fn a_flow_start_leaves_a_run_alone_while_another_owner_holds_the_bucket() {
    leaves_a_leased_run_alone(|fixture| {
        fixture
            .harness
            .flows()
            .host
            .recover_arena_bucket(&fixture.er_dir)
            .unwrap();
    });
}

#[test]
fn recovery_keeps_a_run_that_finished_before_it_took_the_lease() {
    with_fixture(|fixture| {
        let running = RunStatus::Running { round: 1 };
        let paths = historical_run(fixture, "a-finishing", running.clone());
        historical_run(fixture, "b-stale", running);
        let checked = std::cell::Cell::new(0);

        crate::review_flow::arena::reconcile_stale_runs_excluding(
            Path::new(&fixture.er_dir),
            |_| {
                checked.set(checked.get() + 1);
                if checked.get() == 3 {
                    historical_run(fixture, "a-finishing", RunStatus::Complete);
                    historical_run(fixture, "b-stale", RunStatus::Complete);
                }
                false
            },
        )
        .unwrap();

        assert_eq!(checked.get(), 3);
        assert_eq!(load_run(&paths).unwrap().status, RunStatus::Complete);
    });
}

#[test]
fn recovery_incomplete_historical_manifests_allow_guarded_acceptance() {
    for malformed in [false, true] {
        with_fixture(|fixture| {
            let paths = ArenaPaths::for_run(Path::new(&fixture.er_dir), "orphan");
            paths.ensure_dirs().unwrap();
            std::fs::write(paths.diff_patch(), "recoverable input").unwrap();
            if malformed {
                std::fs::write(paths.run_json(), "{broken").unwrap();
            }
            assert_eq!(fixture.accept(&["kept"]).unwrap(), 1);
            assert_eq!(
                std::fs::read_to_string(paths.diff_patch()).unwrap(),
                "recoverable input"
            );
        });
    }
}

#[test]
fn recovery_registered_incomplete_manifests_still_block_acceptance() {
    for malformed in [false, true] {
        with_fixture(|fixture| {
            let paths = ArenaPaths::for_run(Path::new(&fixture.er_dir), "owned-orphan");
            paths.ensure_dirs().unwrap();
            if malformed {
                std::fs::write(paths.run_json(), "{broken").unwrap();
            }
            let error = fixture.with_lease(|| fixture.accept(&["kept"]).unwrap_err());
            assert!(already_in_use(&error), "{error:#}");
        });
    }
}

#[cfg(unix)]
#[test]
fn recovery_never_writes_through_manifest_or_temporary_symlinks() {
    use std::os::unix::fs::symlink;
    for temporary in [false, true] {
        with_fixture(|fixture| {
            let paths = historical_run(fixture, "interrupted", RunStatus::Queued);
            let external = fixture.repo.path().join("outside.json");
            let before = std::fs::read(paths.run_json()).unwrap();
            std::fs::write(&external, &before).unwrap();
            let destination = if temporary {
                // The historical fixed name: `run.json` with its extension
                // replaced, as `with_extension("tmp")` produced.
                paths.run_json().with_file_name("run.tmp")
            } else {
                std::fs::remove_file(paths.run_json()).unwrap();
                paths.run_json()
            };
            symlink(&external, &destination).unwrap();
            let error = fixture.accept(&["kept"]).unwrap_err();
            assert!(error.to_string().contains("symlink"), "{error:#}");
            assert_eq!(std::fs::read(&external).unwrap(), before);
            let error = fixture.with_lease(|| fixture.accept(&["kept"]).unwrap_err());
            assert!(already_in_use(&error), "{error:#}");
        });
    }
}

#[test]
fn recovery_manifest_directory_io_error_is_not_silenced() {
    with_fixture(|fixture| {
        let paths = ArenaPaths::for_run(Path::new(&fixture.er_dir), "unreadable");
        paths.ensure_dirs().unwrap();
        std::fs::create_dir(paths.run_json()).unwrap();
        let error = fixture.accept(&["kept"]).unwrap_err();
        assert!(error
            .chain()
            .any(|cause| cause.downcast_ref::<std::io::Error>().is_some()));
    });
}

#[test]
fn review_artifacts_do_not_change_diff_without_global_git_ignores() {
    with_fixture(|fixture| {
        let root = fixture.repo.path();
        let excludes = root.join(".git/empty-global-excludes");
        std::fs::write(&excludes, "").unwrap();
        git(
            root,
            &["config", "core.excludesFile", excludes.to_str().unwrap()],
        );

        let raw = fresh_diff(&fixture.target);
        let run = load_run(&fixture.paths()).unwrap();
        assert_eq!(er_core::hash::compute_diff_hash(&raw), run.diff_hash);
        assert!(!raw.contains(".er/"));
    });
}

#[test]
fn opening_and_closing_results_is_read_only_and_run_identity_is_explicit() {
    with_fixture(|fixture| {
        let paths = fixture.paths();
        let run_before = std::fs::read(paths.run_json()).unwrap();
        let results = fixture.results(&fixture.run_id).unwrap();
        assert_eq!(results.findings.len(), 1);
        assert_eq!(results.findings[0].id, "kept");
        assert!(results.findings[0].selectable);
        assert!(!Path::new(&fixture.er_dir).join("review.json").exists());
        drop(results);
        assert_eq!(std::fs::read(paths.run_json()).unwrap(), run_before);
        assert!(fixture.results("unknown").is_err());

        let mut run = load_run(&paths).unwrap();
        run.id = "wrong-generation".into();
        save_run(&paths, &run).unwrap();
        assert!(fixture.results(&fixture.run_id).is_err());
    });
}

#[test]
fn persisted_flow_run_cannot_use_generic_acceptance_after_restart() {
    with_fixture(|fixture| {
        let paths = fixture.paths();
        let mut run = load_run(&paths).unwrap();
        run.config.run_kind = ArenaRunKind::ReviewFlow;
        save_run(&paths, &run).unwrap();
        let run_before = std::fs::read(paths.run_json()).unwrap();

        let result = crate::review_flow::arena::accept_findings(
            Path::new(&fixture.er_dir),
            &fixture.run_id,
            Some(vec!["kept".into()]),
            crate::arena::is_flow_run,
        );

        assert!(
            result.is_err(),
            "flow ownership must survive loss of in-memory context"
        );
        assert!(!Path::new(&fixture.er_dir).join("review.json").exists());
        assert_eq!(std::fs::read(paths.run_json()).unwrap(), run_before);
    });
}

#[test]
fn a_run_snapshot_keeps_a_seeded_verification_and_writes_nothing() {
    with_fixture(|fixture| {
        let paths = fixture.paths();
        let mut run = load_run(&paths).unwrap();
        run.config.run_kind = ArenaRunKind::Seeded;
        save_run(&paths, &run).unwrap();
        let run_before = std::fs::read(paths.run_json()).unwrap();
        let snapshot = crate::review_flow::arena::run_snapshot_with_status(
            &ErConfig::default(),
            None,
            Path::new(&fixture.er_dir),
            &fixture.run_id,
            crate::arena::is_flow_run,
        )
        .unwrap();
        assert_eq!(snapshot.run.config.run_kind, ArenaRunKind::Seeded);
        assert_eq!(std::fs::read(paths.run_json()).unwrap(), run_before);
    });
}

fn seed_old_overlay(fixture: &Fixture) -> Vec<u8> {
    let paths = fixture.paths();
    let mut run = load_run(&paths).unwrap();
    run.config.agent_kind = Some("general".into());
    run.reviewers.push(serde_json::from_value(json!({
        "id":"deep-finder","name":"Deep finder","kind":"model","provider_id":"deep-provider","model_id":"test",
        "system_prompt":"","color":"","icon":"","tagline":"","cost_per_1k_in":0.0,"cost_per_1k_out":0.0,"avg_latency_ms":0,"status":"ok","agent_kind":"general"
    })).unwrap());
    run.findings[0].raised_by = vec!["deep-finder".into()];
    save_run(&paths, &run).unwrap();
    er_store::sidecar_fixtures::write_sidecar_json::<er_core::arbiter::ArbiterReview>(
        Path::new(&fixture.er_dir),
        json!({
            "version": 1, "diff_hash": run.diff_hash, "run_id": "old-quick",
            "verdicts": [
                {"id": er_core::identity::finding_key("file.txt", Some(2), None, "Kept finding"), "file":"file.txt", "verdict":"dropped", "raised_by":["security"], "providers":["old-provider"]},
                {"id": er_core::identity::finding_key("file.txt", Some(1), None, "Unrelated finding"), "file":"file.txt", "verdict":"dropped"}
            ]
        }),
    );
    let bytes = std::fs::read(Path::new(&fixture.er_dir).join("arbiter.json")).unwrap();
    er_store::sidecar_fixtures::write_sidecar_json::<er_core::review::ErReview>(
        Path::new(&fixture.er_dir),
        json!({
            "version":1,"diff_hash":run.diff_hash,"files":{"file.txt":{"risk":"medium","findings":[
                {"id":"unrelated","severity":"medium","title":"Unrelated finding","line_start":1},
                {"id":"producer","severity":"medium","title":"Kept finding","line_start":2}
            ]}}
        }),
    );
    bytes
}

#[test]
fn acceptance_supersedes_old_overlay_but_allows_later_verification() {
    with_fixture(|fixture| {
        seed_old_overlay(fixture);
        fixture.accept(&["kept"]).unwrap();
        let run = load_run(&fixture.paths()).unwrap();
        let state = er_store::kinds::loader::load_ai_state(&fixture.er_dir, &run.diff_hash, None);
        let review = state.review.unwrap();
        let rows = &review.files["file.txt"].findings;
        assert_eq!(
            er_core::ai_state::project_visible_findings(
                rows.iter()
                    .filter(|f| f.is_active())
                    .map(|f| ("file.txt", f)),
                &state.arbiter_graded_keys
            )
            .len(),
            1
        );
        let accepted = rows.iter().find(|f| f.id == "arena-flow-run-kept").unwrap();
        assert!(
            accepted.is_active(),
            "old Quick verdict must not hide accepted Deep findings"
        );
        assert_eq!(accepted.raised_by, vec!["general"]);
        assert_eq!(accepted.providers, vec!["deep-provider"]);
        assert!(!rows
            .iter()
            .find(|f| f.id == "unrelated")
            .unwrap()
            .is_active());
        let mut later = er_store::kinds::arbiter::load_arbiter_review(&fixture.er_dir).unwrap();
        assert!(
            later.run_id.is_empty(),
            "mixed rulings do not belong to the old Quick run"
        );
        assert!(later.created_at.is_empty());
        later.run_id = "later-verification".into();
        later.verdicts.push(
            serde_json::from_value(json!({
                "id":er_core::identity::finding_key("file.txt", Some(2), None, "Kept finding"),"verdict":"dropped"
            }))
            .unwrap(),
        );
        er_store::kinds::arbiter::write_arbiter_review(&fixture.er_dir, &later).unwrap();
        let state = er_store::kinds::loader::load_ai_state(&fixture.er_dir, &run.diff_hash, None);
        assert!(!state.review.unwrap().files["file.txt"]
            .findings
            .iter()
            .find(|f| f.id == "arena-flow-run-kept")
            .unwrap()
            .is_active());
    });
}

fn overlay_origins(fixture: &Fixture) -> Vec<er_core::arbiter::VerdictOrigin> {
    let overlay = er_store::kinds::arbiter::load_arbiter_review(&fixture.er_dir).unwrap();
    assert!(overlay.run_id.is_empty());
    overlay
        .verdicts
        .into_iter()
        .map(|verdict| verdict.origin.unwrap())
        .collect()
}

#[test]
fn a_mixed_overlay_keeps_each_verdicts_run() {
    with_fixture(|fixture| {
        seed_old_overlay(fixture);
        let mut quick = load_run(&fixture.paths()).unwrap();
        quick.id = "old-quick".into();
        quick.config.arbiter.provider_id = "openai".into();
        quick.config.arbiter.model_id = "gpt".into();
        save_run(
            &ArenaPaths::for_run(Path::new(&fixture.er_dir), "old-quick"),
            &quick,
        )
        .unwrap();
        fixture.accept(&["kept"]).unwrap();
        let origins = overlay_origins(fixture);
        assert_eq!(origins[0].run_id, fixture.run_id);
        assert_eq!(origins[0].provider_id, "fake");
        assert_eq!(origins[0].model_id, "test");
        assert_eq!(origins[0].ruled_at, "2026-10-23T00:01:00Z");
        assert_eq!(origins[1].run_id, "old-quick");
        assert_eq!(origins[1].provider_id, "openai");
        assert_eq!(origins[1].model_id, "gpt");
    });
}

#[test]
fn a_mixed_overlay_names_a_source_run_that_is_gone() {
    with_fixture(|fixture| {
        seed_old_overlay(fixture);
        fixture.accept(&["kept"]).unwrap();
        let origins = overlay_origins(fixture);
        assert_eq!(origins[1].run_id, "old-quick");
        assert!(origins[1].provider_id.is_empty());
        assert!(origins[1].model_id.is_empty());
    });
}

/// Make the run's own save fail: its directory becomes read-only, so
/// `save_run` cannot create its temporary file. The bucket stays writable
/// for the review and arbiter sidecars the rollback restores.
fn fail_run_save(paths: &ArenaPaths) -> RestoreRunDirPermissions {
    let permissions = std::fs::metadata(&paths.root).unwrap().permissions();
    let mut read_only = permissions.clone();
    read_only.set_readonly(true);
    std::fs::set_permissions(&paths.root, read_only).unwrap();
    RestoreRunDirPermissions {
        path: paths.root.clone(),
        permissions,
    }
}

struct RestoreRunDirPermissions {
    path: std::path::PathBuf,
    permissions: std::fs::Permissions,
}

impl Drop for RestoreRunDirPermissions {
    fn drop(&mut self) {
        let _ = std::fs::set_permissions(&self.path, self.permissions.clone());
    }
}

fn save_refused(error: &anyhow::Error) -> bool {
    error
        .to_string()
        .contains("accepted IDs could not be saved to the run")
}

#[test]
fn run_save_failure_restores_superseded_overlay_byte_for_byte() {
    with_fixture(|fixture| {
        let original = seed_old_overlay(fixture);
        let _fail_save = fail_run_save(&fixture.paths());
        assert!(fixture.accept(&["kept"]).is_err());
        assert_eq!(
            std::fs::read(Path::new(&fixture.er_dir).join("arbiter.json")).unwrap(),
            original
        );
        let archived = Path::new(&fixture.er_dir)
            .join("flow-backups")
            .read_dir()
            .unwrap()
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.path().join("arbiter.json"))
            .find(|path| path.is_file())
            .expect("original overlay remains recoverable");
        assert_eq!(std::fs::read(archived).unwrap(), original);
    });
}

#[test]
fn acceptance_uses_the_captured_bucket_and_leaves_review_alone() {
    with_fixture(|fixture| {
        let review_path = Path::new(&fixture.er_dir).join("review.json");
        er_store::sidecar_fixtures::write_sidecar_json::<er_core::review::ErReview>(
            Path::new(&fixture.er_dir),
            json!({"version":1,"diff_hash":"old-generation","files":{"legacy.rs":{"risk":"medium","findings":[{"id":"legacy","severity":"medium","title":"Old generation finding"}]}}}),
        );
        let old_review = std::fs::read(&review_path).unwrap();

        assert_eq!(fixture.accept(&["kept"]).unwrap(), 1);
        assert_eq!(
            std::fs::read(&review_path).unwrap(),
            old_review,
            "acceptance writes the artifact, not review.json"
        );
        let artifact: er_core::accepted_findings::AcceptedFindings =
            er_store::sidecar_fixtures::read_sidecar(Path::new(&fixture.er_dir));
        assert_eq!(artifact.findings.len(), 1);
        let row = &artifact.findings[0];
        assert_eq!(row.finding.id, format!("arena-{}-kept", fixture.run_id));
        assert_eq!(row.run_finding_id, "kept");
        assert_eq!(row.run_id, fixture.run_id);
        assert_eq!(row.file, "file.txt");
        let run = load_run(&fixture.paths()).unwrap();
        assert_eq!(run.accepted_finding_ids, vec!["kept"]);
        assert!(matches!(
            fixture
                .harness
                .flows()
                .flows
                .review_flow_for(&fixture.er_dir)
                .map(|flow| flow.state.clone()),
            Some(FlowState::Done {
                awaiting_accept: 0,
                ..
            })
        ));
    });
}

#[test]
fn acceptance_stamps_line_content_and_context_from_the_runs_diff() {
    with_fixture(|fixture| {
        er_store::arena_runs::save_diff_patch(&fixture.paths(), &fresh_diff(&fixture.target))
            .unwrap();

        assert_eq!(fixture.accept(&["kept"]).unwrap(), 1);

        let artifact: er_core::accepted_findings::AcceptedFindings =
            er_store::sidecar_fixtures::read_sidecar(Path::new(&fixture.er_dir));
        let finding = &artifact.findings[0].finding;
        assert_eq!(finding.line_content, "feature");
        assert_eq!(finding.context_before, ["base"]);
        assert_eq!(finding.line_start, Some(2));
    });
}

#[test]
fn acceptance_stamps_nothing_from_a_run_diff_whose_hash_moved() {
    with_fixture(|fixture| {
        let moved = fresh_diff(&fixture.target).replace("+feature", "+other");
        er_store::arena_runs::save_diff_patch(&fixture.paths(), &moved).unwrap();

        assert_eq!(fixture.accept(&["kept"]).unwrap(), 1);

        let artifact: er_core::accepted_findings::AcceptedFindings =
            er_store::sidecar_fixtures::read_sidecar(Path::new(&fixture.er_dir));
        let finding = &artifact.findings[0].finding;
        assert_eq!(finding.line_content, "");
        assert!(finding.context_before.is_empty());
    });
}

/// Acceptance used to re-stamp the general review's diff hash with the
/// run's, marking a review from another generation as matching this diff
/// (ADR 0035). The accepted row is visible and the review stays stale.
#[test]
fn acceptance_does_not_restamp_the_general_review() {
    with_fixture(|fixture| {
        let review_path = Path::new(&fixture.er_dir).join("review.json");
        er_store::sidecar_fixtures::write_sidecar_json::<er_core::review::ErReview>(
            Path::new(&fixture.er_dir),
            json!({
                "version": 1,
                "diff_hash": "older-generation",
                "files": {"file.txt": {"risk":"low","findings":[{"id":"older","severity":"low","title":"Older generation finding"}]}}
            }),
        );
        let before = std::fs::read(&review_path).unwrap();
        fixture.accept(&["kept"]).unwrap();
        assert_eq!(
            std::fs::read(&review_path).unwrap(),
            before,
            "acceptance leaves review.json byte-identical"
        );
        let run = load_run(&fixture.paths()).unwrap();
        let state = er_store::kinds::loader::load_ai_state(&fixture.er_dir, &run.diff_hash, None);
        let review = state.review.expect("the general review still loads");
        assert_eq!(
            review.diff_hash, "older-generation",
            "the general review keeps its generation"
        );
        assert!(state.is_stale, "another generation's review stays stale");
        assert!(
            review.files["file.txt"]
                .findings
                .iter()
                .any(|finding| finding.id == format!("arena-{}-kept", fixture.run_id)),
            "the accepted row is projected alongside the older review"
        );
    });
}

#[test]
fn acceptance_rejects_dropped_unknown_changed_and_stale_selection() {
    with_fixture(|fixture| {
        assert!(fixture.accept(&["dropped"]).is_err());
        assert!(fixture.accept(&["missing"]).is_err());
        assert!(!Path::new(&fixture.er_dir).join("review.json").exists());
    });
}

#[test]
fn acceptance_takes_a_run_whose_head_moved() {
    with_fixture(|fixture| {
        er_store::arena_runs::save_diff_patch(&fixture.paths(), &fresh_diff(&fixture.target))
            .unwrap();
        let same = fixture.take(fixture.open_view(), &["missing"]);
        assert!(same.is_err());
        fixture.move_head();

        let taken = fixture.take(fixture.open_view(), &["kept"]).unwrap();

        assert_eq!(
            taken,
            FlowAcceptance {
                accepted: 1,
                earlier_head: true
            }
        );
        let run = load_run(&fixture.paths()).unwrap();
        let rows = fixture.accepted_rows();
        assert_eq!(rows[0].run_diff_hash, run.diff_hash);
        assert_eq!(
            rows[0].finding.line_content, "feature",
            "the row is stamped from the diff the run reviewed"
        );
    });
}

#[test]
fn acceptance_on_the_runs_own_head_is_not_from_an_earlier_one() {
    with_fixture(|fixture| {
        let taken = fixture.take(fixture.open_view(), &["kept"]).unwrap();
        assert!(!taken.earlier_head);
    });
}

#[test]
fn acceptance_refuses_an_empty_diff() {
    with_fixture(|fixture| {
        let empty = AcceptanceDiff {
            target: fixture.target.clone(),
            diff: Ok(String::new()),
        };
        let error = fixture.accept_with(Some(empty), &["kept"]).unwrap_err();
        assert!(error.to_string().contains("Nothing is left"), "{error:#}");
        assert!(load_run(&fixture.paths())
            .unwrap()
            .accepted_finding_ids
            .is_empty());
    });
}

#[test]
fn a_run_whose_flow_was_replaced_is_accepted_without_touching_the_new_flow() {
    with_fixture(|fixture| {
        fixture.replace_flow();
        fixture.move_head();
        assert_eq!(fixture.results(&fixture.run_id).unwrap().findings.len(), 1);

        assert_eq!(fixture.accept(&["kept"]).unwrap(), 1);

        let guard = fixture.harness.flows();
        let flow = guard.flows.review_flow_for(&fixture.er_dir).unwrap();
        assert!(
            matches!(
                flow.state,
                FlowState::Done {
                    awaiting_accept: 7,
                    ..
                }
            ),
            "{:?}",
            flow.state
        );
    });
}

#[test]
fn a_run_is_accepted_from_its_stored_target_after_a_restart() {
    with_fixture(|fixture| {
        let restarted = Fixture {
            repo: tempfile::tempdir().unwrap(),
            harness: Harness::new(Ports::cli()),
            target: fixture.target.clone(),
            er_dir: fixture.er_dir.clone(),
            run_id: fixture.run_id.clone(),
        };
        let unknown = restarted.accept(&["kept"]).unwrap_err();
        assert!(
            unknown.to_string().contains("Unknown or stale"),
            "{unknown:#}"
        );

        fixture.store_target();
        assert_eq!(
            restarted.results(&fixture.run_id).unwrap().findings.len(),
            1
        );
        assert_eq!(restarted.accept(&["kept"]).unwrap(), 1);
        assert!(crate::review_flow::driver::earlier_deep_runs(&fixture.er_dir).is_empty());
    });
}

#[test]
fn acceptance_refuses_when_captured_target_is_closed() {
    with_fixture(|fixture| {
        let error = fixture.accept_with(None, &["kept"]).unwrap_err();
        assert!(error.to_string().contains("no longer open"), "{error:#}");
        assert!(!Path::new(&fixture.er_dir).join("review.json").exists());
    });
}

#[test]
fn run_save_failure_rolls_back_a_new_accepted_findings_artifact() {
    with_fixture(|fixture| {
        let paths = fixture.paths();
        let _fail_save = fail_run_save(&paths);

        let error = fixture.accept(&["kept"]).unwrap_err();
        assert!(save_refused(&error), "{error:#}");
        assert!(
            !Path::new(&fixture.er_dir)
                .join("accepted-findings.json")
                .exists(),
            "a failed run save removes the artifact it wrote"
        );
        assert!(!Path::new(&fixture.er_dir).join("review.json").exists());
        assert!(load_run(&paths).unwrap().accepted_finding_ids.is_empty());
    });
}

#[test]
fn run_save_failure_restores_a_previous_accepted_findings_artifact_byte_for_byte() {
    with_fixture(|fixture| {
        let paths = fixture.paths();
        er_store::sidecar_fixtures::write_sidecar_json::<
            er_core::accepted_findings::AcceptedFindings,
        >(
            Path::new(&fixture.er_dir),
            json!({
                "version": 1,
                "findings": [{
                    "file": "legacy.rs",
                    "run_finding_id": "legacy",
                    "run_id": "older-run",
                    "run_diff_hash": "older",
                    "accepted_at": "t0",
                    "providers": [],
                    "finding": {"id": "arena-older-run-legacy", "severity": "medium", "title": "Older finding"}
                }]
            }),
        );
        let artifact_path = Path::new(&fixture.er_dir).join("accepted-findings.json");
        let original = std::fs::read(&artifact_path).unwrap();
        let _fail_save = fail_run_save(&paths);

        let error = fixture.accept(&["kept"]).unwrap_err();
        assert!(save_refused(&error), "{error:#}");
        assert_eq!(std::fs::read(artifact_path).unwrap(), original);
        assert!(load_run(&paths).unwrap().accepted_finding_ids.is_empty());
    });
}

#[test]
fn acceptance_replaces_the_deep_round() {
    use er_core::review_rounds::{ReviewRound, RoundKind};
    use er_store::kinds::review_rounds::{load_review_rounds, update_review_rounds};
    with_fixture(|fixture| {
        let hash = load_run(&fixture.paths()).unwrap().diff_hash;
        let recorded = ReviewRound {
            n: 1,
            kind: RoundKind::Full,
            depth: er_core::review_flow::FlowDepth::Deep,
            diff_hash: hash.clone(),
            started_at: "2026-10-23T00:00:00Z".to_string(),
            finished_at: "2026-10-23T00:01:00Z".to_string(),
            passed: true,
            ..ReviewRound::default()
        };
        update_review_rounds(&fixture.er_dir, |rounds| {
            rounds.rounds.push(recorded.clone());
            rounds.rounds_to_pass = Some(1);
        })
        .unwrap();

        assert_eq!(fixture.accept(&["kept"]).unwrap(), 1);

        let rounds = load_review_rounds(&fixture.er_dir).unwrap();
        assert_eq!(rounds.rounds.len(), 1, "acceptance replaces the round");
        let round = &rounds.rounds[0];
        assert_eq!(round.n, 1);
        assert_eq!(round.depth, er_core::review_flow::FlowDepth::Deep);
        assert_eq!(round.started_at, recorded.started_at);
        assert_ne!(round.finished_at, recorded.finished_at);
        assert_eq!(round.blocking_open, 1);
        assert!(!round.passed);
        assert_eq!(round.patterns, ["Kept finding"]);
        assert_eq!(rounds.rounds_to_pass, None, "the round no longer passes");
    });
}

#[test]
fn a_narrowed_run_on_the_same_head_keeps_its_findings_in_the_round() {
    use er_core::review_rounds::{ReviewRound, RoundKind};
    use er_store::kinds::review_rounds::{load_review_rounds, update_review_rounds};
    with_fixture(|fixture| {
        let mut run = load_run(&fixture.paths()).unwrap();
        run.view_diff_hash = Some("whole view".into());
        er_store::arena_runs::save_run(&fixture.paths(), &run).unwrap();
        er_store::sidecar_fixtures::write_sidecar_json::<
            er_core::accepted_findings::AcceptedFindings,
        >(
            Path::new(&fixture.er_dir),
            json!({"version": 1, "findings": [{
                "file": "file.txt", "run_finding_id": "other", "run_id": "manual",
                "run_diff_hash": "whole view", "accepted_at": "2026-10-23T00:02:00Z",
                "finding": {"id": "arena-manual-other", "severity": "high", "title": "Manual finding",
                    "confidence": "confirmed"}
            }]}),
        );
        update_review_rounds(&fixture.er_dir, |rounds| {
            rounds.rounds.push(ReviewRound {
                n: 1,
                kind: RoundKind::Full,
                depth: er_core::review_flow::FlowDepth::Deep,
                diff_hash: run.diff_hash.clone(),
                started_at: "2026-10-23T00:00:00Z".to_string(),
                ..ReviewRound::default()
            });
        })
        .unwrap();

        fixture.accept(&["kept"]).unwrap();

        let rounds = load_review_rounds(&fixture.er_dir).unwrap();
        assert_eq!(rounds.rounds[0].blocking_open, 2);
    });
}

#[test]
fn a_check_on_a_later_head_does_not_pass_the_older_round() {
    use er_core::review_rounds::{ReviewRound, RoundKind};
    use er_store::kinds::review_rounds::{load_review_rounds, update_review_rounds};
    with_fixture(|fixture| {
        let mut run = load_run(&fixture.paths()).unwrap();
        run.view_diff_hash = Some("whole view".into());
        er_store::arena_runs::save_run(&fixture.paths(), &run).unwrap();
        er_store::sidecar_fixtures::write_sidecar_json::<
            er_core::accepted_findings::AcceptedFindings,
        >(
            Path::new(&fixture.er_dir),
            json!({"version": 1, "findings": [{
                "file": "file.txt", "run_finding_id": "other", "run_id": "manual",
                "run_diff_hash": "whole view", "accepted_at": "2026-10-23T00:02:00Z",
                "finding": {"id": "arena-manual-other", "severity": "high", "title": "Manual finding",
                    "confidence": "confirmed"}
            }]}),
        );
        er_store::sidecar_fixtures::write_sidecar_json::<
            er_core::accepted_validation::AcceptedValidation,
        >(
            Path::new(&fixture.er_dir),
            json!({"version": 1, "outcomes": [{
                "id": "arena-manual-other", "accepted_at": "2026-10-23T00:02:00Z",
                "file": "file.txt", "diff_hash": "a later head",
                "checked_at": "2099-01-01T00:00:00Z", "result": "resolved"
            }]}),
        );
        update_review_rounds(&fixture.er_dir, |rounds| {
            rounds.rounds.push(ReviewRound {
                n: 1,
                kind: RoundKind::Full,
                depth: er_core::review_flow::FlowDepth::Deep,
                diff_hash: run.diff_hash.clone(),
                started_at: "2026-10-23T00:00:00Z".to_string(),
                ..ReviewRound::default()
            });
        })
        .unwrap();

        fixture.accept(&["kept"]).unwrap();

        let rounds = load_review_rounds(&fixture.er_dir).unwrap();
        assert_eq!(rounds.rounds[0].blocking_open, 2);
    });
}

#[test]
fn a_late_acceptance_updates_the_round_the_run_started_in() {
    use er_core::review_rounds::{ReviewRound, RoundKind};
    use er_store::kinds::review_rounds::{load_review_rounds, update_review_rounds};

    with_fixture(|fixture| {
        let hash = load_run(&fixture.paths()).unwrap().diff_hash;
        let round = |n: u32, diff_hash: &str| ReviewRound {
            n,
            kind: RoundKind::Full,
            depth: er_core::review_flow::FlowDepth::Deep,
            diff_hash: diff_hash.to_string(),
            started_at: format!("2026-10-2{n}T00:00:00Z"),
            finished_at: format!("2026-10-2{n}T00:01:00Z"),
            passed: true,
            ..ReviewRound::default()
        };
        let newer = round(2, "newer");
        update_review_rounds(&fixture.er_dir, |rounds| {
            rounds.rounds = vec![round(1, &hash), newer.clone()];
            rounds.rounds_to_pass = Some(1);
        })
        .unwrap();
        fixture.move_head();

        assert_eq!(fixture.accept(&["kept"]).unwrap(), 1);

        let rounds = load_review_rounds(&fixture.er_dir).unwrap();
        assert_eq!(rounds.rounds.len(), 2);
        assert_eq!(rounds.rounds[0].blocking_open, 1);
        assert_eq!(rounds.rounds[0].patterns, ["Kept finding"]);
        assert_eq!(rounds.rounds[1], newer);
        assert_eq!(rounds.rounds_to_pass, Some(2));
        assert!(rounds.ledger.is_empty());
    });
}

#[test]
fn accepting_shows_a_finding_a_newer_ruling_dropped() {
    with_fixture(|fixture| {
        seed_old_overlay(fixture);
        let mut newer = er_store::kinds::arbiter::load_arbiter_review(&fixture.er_dir).unwrap();
        newer.created_at = "2099-01-01T00:00:00Z".into();
        er_store::kinds::arbiter::write_arbiter_review(&fixture.er_dir, &newer).unwrap();
        fixture.accept(&["kept"]).unwrap();
        let run = load_run(&fixture.paths()).unwrap();
        let state = er_store::kinds::loader::load_ai_state(&fixture.er_dir, &run.diff_hash, None);
        assert!(state.review.unwrap().files["file.txt"]
            .findings
            .iter()
            .any(|row| row.id == "arena-flow-run-kept" && row.is_active()));
    });
}

#[test]
fn accepting_after_the_head_moved_beats_only_a_ruling_that_hides_the_finding() {
    for (ruling, confidence, run_after) in [
        ("dropped", "tentative", None),
        ("kept", "confirmed", Some("newer-quick")),
    ] {
        with_fixture(|fixture| {
            seed_old_overlay(fixture);
            let key = er_core::identity::finding_key("file.txt", Some(2), None, "Kept finding");
            er_store::sidecar_fixtures::write_sidecar_json::<er_core::arbiter::ArbiterReview>(
                Path::new(&fixture.er_dir),
                json!({
                    "version": 1, "diff_hash": "a later head", "run_id": "newer-quick",
                    "created_at": "2099-01-01T00:00:00Z",
                    "verdicts": [{"id": key, "file": "file.txt", "verdict": ruling,
                        "confidence": confidence}]
                }),
            );
            fixture.accept(&["kept"]).unwrap();
            let overlay = er_store::kinds::arbiter::load_arbiter_review(&fixture.er_dir).unwrap();
            let verdict = &overlay.verdicts[0];
            assert_eq!(overlay.diff_hash, "a later head");
            assert_eq!(overlay.created_at, "2099-01-01T00:00:00Z");
            assert_eq!(verdict.verdict, er_core::arbiter::ArbiterRuling::Kept);
            match run_after {
                Some(run_id) => assert_eq!(overlay.run_id, run_id),
                None => assert_eq!(verdict.origin.as_ref().unwrap().run_id, fixture.run_id),
            }
        });
    }
}

#[test]
fn a_late_acceptance_finds_its_round_after_the_diff_came_back() {
    use er_core::review_rounds::ReviewRound;
    use er_store::kinds::review_rounds::{load_review_rounds, update_review_rounds};

    with_fixture(|fixture| {
        let run = load_run(&fixture.paths()).unwrap();
        let round = |n: u32, diff_hash: &str, at: &str| ReviewRound {
            n,
            diff_hash: diff_hash.to_string(),
            started_at: at.to_string(),
            finished_at: at.to_string(),
            passed: true,
            ..ReviewRound::default()
        };
        let back = round(3, &run.diff_hash, "2026-11-03T00:00:00Z");
        update_review_rounds(&fixture.er_dir, |rounds| {
            rounds.rounds = vec![
                round(1, &run.diff_hash, "2026-10-01T00:00:00Z"),
                round(2, "between", "2026-11-02T00:00:00Z"),
                back.clone(),
            ];
        })
        .unwrap();
        fixture.accept(&["kept"]).unwrap();
        let rounds = load_review_rounds(&fixture.er_dir).unwrap();
        assert_eq!(rounds.rounds[0].blocking_open, 1);
        assert_eq!(rounds.rounds[2], back);
        assert!(rounds.ledger.is_empty());
    });
}

#[test]
fn a_round_keeps_counting_a_finding_accepted_before_it_started() {
    use er_core::review_rounds::ReviewRound;
    use er_store::kinds::review_rounds::{load_review_rounds, update_review_rounds};

    for (accepted_at, blocking) in [("2026-10-22T00:00:00Z", 2), ("2026-10-23T00:02:00Z", 1)] {
        with_fixture(|fixture| {
            let hash = load_run(&fixture.paths()).unwrap().diff_hash;
            er_store::sidecar_fixtures::write_sidecar_json::<
                er_core::accepted_findings::AcceptedFindings,
            >(
                Path::new(&fixture.er_dir),
                json!({"version": 1, "findings": [{
                    "file": "file.txt", "run_finding_id": "other", "run_id": "first",
                    "run_diff_hash": "first", "accepted_at": accepted_at,
                    "finding": {"id": "arena-first-other", "severity": "high",
                        "title": "Still open", "confidence": "confirmed"}
                }]}),
            );
            update_review_rounds(&fixture.er_dir, |rounds| {
                rounds.rounds = vec![
                    ReviewRound {
                        n: 1,
                        diff_hash: "first".to_string(),
                        started_at: "2026-10-20T00:00:00Z".to_string(),
                        late_accepted: ["arena-first-other".to_string()].into(),
                        ..ReviewRound::default()
                    },
                    ReviewRound {
                        n: 2,
                        diff_hash: hash.clone(),
                        started_at: "2026-10-23T00:00:00Z".to_string(),
                        ..ReviewRound::default()
                    },
                ];
            })
            .unwrap();
            fixture.accept(&["kept"]).unwrap();
            let rounds = load_review_rounds(&fixture.er_dir).unwrap();
            assert_eq!(rounds.rounds[1].blocking_open, blocking, "{accepted_at}");
        });
    }
}

#[test]
fn a_narrowed_round_counts_whole_view_rows_beside_an_old_review() {
    use er_core::review_rounds::{ReviewRound, RoundKind};
    use er_store::kinds::review_rounds::{load_review_rounds, update_review_rounds};
    with_fixture(|fixture| {
        let mut run = load_run(&fixture.paths()).unwrap();
        run.view_diff_hash = Some("whole view".into());
        er_store::arena_runs::save_run(&fixture.paths(), &run).unwrap();
        er_store::sidecar_fixtures::write_sidecar_json::<
            er_core::accepted_findings::AcceptedFindings,
        >(
            Path::new(&fixture.er_dir),
            json!({"version": 1, "findings": [{
                "file": "file.txt", "run_finding_id": "other", "run_id": "manual",
                "run_diff_hash": "whole view", "accepted_at": "2026-10-23T00:02:00Z",
                "finding": {"id": "arena-manual-other", "severity": "high", "title": "Manual finding",
                    "confidence": "confirmed"}
            }]}),
        );
        er_store::sidecar_fixtures::write_sidecar_json::<er_core::review::ErReview>(
            Path::new(&fixture.er_dir),
            json!({"version": 1, "diff_hash": "an older head", "files": {}}),
        );
        update_review_rounds(&fixture.er_dir, |rounds| {
            rounds.rounds.push(ReviewRound {
                n: 1,
                kind: RoundKind::Full,
                depth: er_core::review_flow::FlowDepth::Deep,
                diff_hash: run.diff_hash.clone(),
                started_at: "2026-10-23T00:00:00Z".to_string(),
                ..ReviewRound::default()
            });
        })
        .unwrap();

        fixture.accept(&["kept"]).unwrap();

        let rounds = load_review_rounds(&fixture.er_dir).unwrap();
        assert_eq!(rounds.rounds[0].blocking_open, 2);
    });
}
