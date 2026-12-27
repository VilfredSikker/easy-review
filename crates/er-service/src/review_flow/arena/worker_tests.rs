use std::ffi::OsString;
use std::os::unix::process::ExitStatusExt;
use std::path::Path;
use std::process::ExitStatus;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use er_agent::agent_slots::Workload;
use er_agent::job::{JobError, JobOutput};
use er_agent::jobs::{JobId, JobSink, JobSubmission, JobTicket};
use er_core::config::{AiModelConfig, AiProviderConfig, ErConfig};

use super::orchestrator::{run_round1_parallel, run_round2_parallel};
use super::reviewers::resolve_reviewers;
use super::supervisor_ctx::SupervisorCtx;
use super::{
    load_run, start_arena_run, ArenaPaths, ArenaRunControl, ArenaRunControls, ArenaRunInputs,
    ArenaScope, ArenaStartParams, ReviewerRef, RunStatus,
};

const DIFF: &str = "\
diff --git a/src/lib.rs b/src/lib.rs
--- a/src/lib.rs
+++ b/src/lib.rs
@@ -1,2 +1,3 @@
 fn a() {}
+fn b() {}
 fn c() {}
";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Call {
    Propose(&'static str),
    Cross(&'static str),
    Arbiter,
}

enum Reply {
    Answer,
    Invalid,
    Fail,
    HoldUntil(Arc<AtomicBool>),
}

struct Submitted {
    call: Call,
    workload: Workload,
    slot_cap: usize,
}

type Script = Box<dyn Fn(Call) -> Reply + Send + Sync>;

struct ScriptedSink {
    reviewers: &'static [&'static str],
    script: Script,
    submitted: Mutex<Vec<Submitted>>,
}

impl ScriptedSink {
    fn new(reviewers: &'static [&'static str], script: Script) -> Arc<Self> {
        Arc::new(Self {
            reviewers,
            script,
            submitted: Mutex::new(Vec::new()),
        })
    }

    fn classify(&self, prompt: &str) -> Call {
        if prompt.contains("You are the arena arbiter") {
            return Call::Arbiter;
        }
        for name in self.reviewers {
            if prompt.contains(&format!("reviewer \"{name}\" in a multi-agent")) {
                return Call::Propose(name);
            }
            if prompt.contains(&format!("reviewer \"fake-{name}\" in round")) {
                return Call::Cross(name);
            }
        }
        panic!("a prompt no reviewer in the script sends");
    }

    fn calls(&self) -> Vec<Call> {
        self.submitted
            .lock()
            .unwrap()
            .iter()
            .map(|s| s.call)
            .collect()
    }
}

fn fixture(call: Call) -> String {
    let round = match call {
        Call::Propose(_) => 1,
        Call::Cross(_) => 2,
        Call::Arbiter => 3,
    };
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join(format!("../../tests/fixtures/arena/fake/round{round}.json"));
    std::fs::read_to_string(path).unwrap()
}

fn answer(call: Call) -> er_agent::jobs::JobResult {
    Ok(JobOutput {
        text: fixture(call),
        stdout: String::new(),
        stderr: String::new(),
        status: ExitStatus::from_raw(0),
    })
}

fn invalid(call: Call) -> er_agent::jobs::JobResult {
    let text = fixture(call)
        .replace("\"severity\": \"high\"", "\"severity\": \"bogus\"")
        .replace("\"vote\": \"keep\"", "\"vote\": \"bogus\"");
    assert_ne!(
        text,
        fixture(call),
        "the scripted invalid answer must differ from the valid one"
    );
    Ok(JobOutput {
        text,
        stdout: String::new(),
        stderr: String::new(),
        status: ExitStatus::from_raw(0),
    })
}

impl JobSink for ScriptedSink {
    fn submit(&self, job: JobSubmission) -> JobTicket {
        let call = self.classify(&job.spec.prompt);
        self.submitted.lock().unwrap().push(Submitted {
            call,
            workload: job.spec.workload,
            slot_cap: job.limits.slot_cap,
        });
        job.handle.mark_finished();
        let (tx, rx) = mpsc::channel();
        match (self.script)(call) {
            Reply::Answer => {
                let _ = tx.send(answer(call));
            }
            Reply::Invalid => {
                let _ = tx.send(invalid(call));
            }
            Reply::Fail => {
                let _ = tx.send(Err(JobError::Spawn(anyhow::anyhow!("scripted failure"))));
            }
            Reply::HoldUntil(released) => {
                std::thread::spawn(move || {
                    while !released.load(Ordering::SeqCst) {
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    let _ = tx.send(answer(call));
                });
            }
        }
        JobTicket::new(JobId::next(), rx)
    }
}

struct ArenaEnv {
    _serial: er_agent::agent_slots::TestSerialGuard,
    _lock: MutexGuard<'static, ()>,
    previous: Option<OsString>,
}

impl ArenaEnv {
    fn take() -> Self {
        let serial = er_agent::agent_slots::test_serial();
        let lock = super::ARENA_TEST_ENV_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let previous = std::env::var_os("ER_FAKE_ARENA_DIR");
        std::env::remove_var("ER_FAKE_ARENA_DIR");
        Self {
            _serial: serial,
            _lock: lock,
            previous,
        }
    }
}

impl Drop for ArenaEnv {
    fn drop(&mut self) {
        if let Some(value) = self.previous.take() {
            std::env::set_var("ER_FAKE_ARENA_DIR", value);
        }
    }
}

fn config(reviewers: &[&str], cap: usize) -> ErConfig {
    let mut config = ErConfig::default();
    config.ai_hub.max_concurrent_arena_reviews = cap;
    config.ai_hub.providers.insert(
        "fake".to_string(),
        AiProviderConfig {
            command: "fake-provider".to_string(),
            family: Some("claude".to_string()),
            args: vec!["{prompt}".to_string()],
            models: reviewers
                .iter()
                .map(|name| AiModelConfig {
                    id: (*name).to_string(),
                    label: Some((*name).to_string()),
                    cost_per_1k_in: Some(0.0),
                    cost_per_1k_out: Some(0.0),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        },
    );
    config
}

fn reviewer(name: &str) -> ReviewerRef {
    ReviewerRef {
        provider_id: "fake".to_string(),
        model_id: name.to_string(),
        agent_kind: None,
    }
}

fn start(
    dir: &Path,
    sink: &Arc<ScriptedSink>,
    reviewers: &[&str],
    cap: usize,
    rounds: u8,
) -> (Arc<ArenaRunControl>, ArenaPaths) {
    let er_dir = dir.join("er");
    std::fs::create_dir_all(&er_dir).unwrap();
    let er_dir = er_dir.to_string_lossy().into_owned();
    let controls = ArenaRunControls::with_jobs(Arc::clone(sink) as Arc<dyn JobSink>);
    let run_id = start_arena_run(
        &controls,
        config(reviewers, cap),
        ArenaRunInputs {
            repo_root: dir.to_string_lossy().into_owned(),
            er_dir: er_dir.clone(),
            branch_ref: "feature".to_string(),
            base_branch: "main".to_string(),
            raw_diff: DIFF.to_string(),
            view_diff_hash: er_core::hash::compute_diff_hash(DIFF),
            reviewed_ref_note: None,
            review_md: None,
        },
        ArenaStartParams {
            title: None,
            reviewers: reviewers.iter().map(|name| reviewer(name)).collect(),
            scope: ArenaScope::Branch,
            files: None,
            rounds: Some(rounds),
            arbiter: Some(reviewer(reviewers[0])),
            confirm: true,
            agent_kind: None,
            effort: None,
        },
        None,
    )
    .unwrap();
    let control = controls.get(&run_id).unwrap();
    (control, ArenaPaths::for_run(Path::new(&er_dir), &run_id))
}

fn finish(control: &ArenaRunControl, paths: &ArenaPaths) -> RunStatus {
    assert!(control.wait_finished(Duration::from_secs(30)));
    assert_eq!(control.panic_message(), None);
    load_run(paths).unwrap().status
}

#[test]
fn a_failed_reviewer_leaves_its_worker_to_run_the_rest_of_the_queue() {
    const REVIEWERS: &[&str] = &["alder", "birch", "cedar"];
    let _env = ArenaEnv::take();
    let dir = tempfile::tempdir().unwrap();
    let sink = ScriptedSink::new(
        REVIEWERS,
        Box::new(|call| match call {
            Call::Propose("alder") | Call::Cross("birch") => Reply::Fail,
            _ => Reply::Answer,
        }),
    );
    let status = er_store::root::with_process_test_storage_root(dir.path(), || {
        let (control, paths) = start(dir.path(), &sink, REVIEWERS, 1, 2);
        finish(&control, &paths)
    });

    assert_eq!(status, RunStatus::Complete);
    assert_eq!(
        sink.calls(),
        vec![
            Call::Propose("alder"),
            Call::Propose("birch"),
            Call::Propose("cedar"),
            Call::Cross("birch"),
            Call::Cross("cedar"),
            Call::Arbiter,
        ],
        "with one worker, a failure in either round must not drop the reviewers queued behind it"
    );
}

#[test]
fn an_invalid_reviewer_answer_leaves_its_worker_to_run_the_rest_of_the_queue() {
    const REVIEWERS: &[&str] = &["alder", "birch", "cedar"];
    let _env = ArenaEnv::take();
    let dir = tempfile::tempdir().unwrap();
    let sink = ScriptedSink::new(
        REVIEWERS,
        Box::new(|call| match call {
            Call::Propose("alder") | Call::Cross("birch") => Reply::Invalid,
            _ => Reply::Answer,
        }),
    );
    let status = er_store::root::with_process_test_storage_root(dir.path(), || {
        let (control, paths) = start(dir.path(), &sink, REVIEWERS, 1, 2);
        finish(&control, &paths)
    });

    assert_eq!(status, RunStatus::Complete);
    assert_eq!(
        sink.calls(),
        vec![
            Call::Propose("alder"),
            Call::Propose("birch"),
            Call::Propose("cedar"),
            Call::Cross("birch"),
            Call::Cross("cedar"),
            Call::Arbiter,
        ],
        "with one worker, an answer that fails validation in either round must not drop the reviewers queued behind it"
    );
}

#[test]
fn the_arbiter_is_charged_to_the_arena_slot_cap() {
    const REVIEWERS: &[&str] = &["alder", "birch"];
    let _env = ArenaEnv::take();
    let dir = tempfile::tempdir().unwrap();
    let sink = ScriptedSink::new(REVIEWERS, Box::new(|_| Reply::Answer));
    let status = er_store::root::with_process_test_storage_root(dir.path(), || {
        let (control, paths) = start(dir.path(), &sink, REVIEWERS, 2, 2);
        finish(&control, &paths)
    });

    assert_eq!(status, RunStatus::Complete);
    let submitted = sink.submitted.lock().unwrap();
    let arbiter: Vec<_> = submitted
        .iter()
        .filter(|s| s.call == Call::Arbiter)
        .collect();
    assert_eq!(arbiter.len(), 1);
    assert_eq!(arbiter[0].workload, Workload::Arena);
    assert_eq!(arbiter[0].slot_cap, 2);
}

#[test]
fn each_reviewer_is_announced_done_as_it_finishes() {
    const REVIEWERS: &[&str] = &["alder", "birch"];
    let _env = ArenaEnv::take();
    let dir = tempfile::tempdir().unwrap();
    let released = Arc::new(AtomicBool::new(false));
    let hold = Arc::clone(&released);
    let sink = ScriptedSink::new(
        REVIEWERS,
        Box::new(move |call| match call {
            Call::Propose("alder") => Reply::HoldUntil(Arc::clone(&hold)),
            _ => Reply::Answer,
        }),
    );
    let status = er_store::root::with_process_test_storage_root(dir.path(), || {
        let (control, paths) = start(dir.path(), &sink, REVIEWERS, 2, 1);
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            let done = control.progress().done_by_round.remove(&1);
            if done.is_some_and(|done| done.contains("fake-birch")) {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "birch finished first but was never announced while alder was still running"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(!control
            .progress()
            .done_by_round
            .get(&1)
            .is_some_and(|done| done.contains("fake-alder")));
        released.store(true, Ordering::SeqCst);
        finish(&control, &paths)
    });

    assert_eq!(status, RunStatus::Complete);
}

#[test]
fn a_reviewer_whose_job_cannot_be_built_leaves_its_worker_to_run_the_rest() {
    const REVIEWERS: &[&str] = &["alder"];
    let _env = ArenaEnv::take();
    let dir = tempfile::tempdir().unwrap();
    let sink = ScriptedSink::new(REVIEWERS, Box::new(|_| Reply::Answer));
    let mut both = config(&["ghost", "alder"], 1);
    let ghost = both.ai_hub.providers["fake"].clone();
    both.ai_hub.providers.insert("gone".to_string(), ghost);
    let reviewers = resolve_reviewers(
        &both,
        &[
            ReviewerRef {
                provider_id: "gone".to_string(),
                model_id: "ghost".to_string(),
                agent_kind: None,
            },
            reviewer("alder"),
        ],
    )
    .unwrap();
    let config = config(REVIEWERS, 1);
    let control = ArenaRunControl::new(
        "arena-test",
        &dir.path().to_string_lossy(),
        Arc::new(Mutex::new(Arc::new(|| {}))),
        Arc::clone(&sink) as Arc<dyn JobSink>,
    );
    let paths = ArenaPaths::for_run(dir.path(), "arena-test");
    let repo_root = dir.path().to_string_lossy().into_owned();
    let er_dir = repo_root.clone();
    let ctx = SupervisorCtx {
        control: &control,
        config: &config,
        repo_root: &repo_root,
        er_dir: &er_dir,
        reviewed_ref_note: None,
        paths: &paths,
    };

    let round1 = run_round1_parallel(&ctx, &reviewers, None).unwrap();
    let round2 = run_round2_parallel(&ctx, "diff.patch", 2, "[]", &reviewers, None).unwrap();

    let failed = |failed: &[(String, String)]| -> Vec<String> {
        failed.iter().map(|(id, _)| id.clone()).collect()
    };
    assert_eq!(failed(&round1.failed), vec!["gone-ghost".to_string()]);
    assert_eq!(failed(&round2.failed), vec!["gone-ghost".to_string()]);
    assert_eq!(
        sink.calls(),
        vec![Call::Propose("alder"), Call::Cross("alder")],
        "with one worker, a reviewer with no job must not drop the reviewer queued behind it"
    );
}

#[test]
fn a_start_over_the_cost_limit_is_refused_as_a_typed_cost_limit() {
    const REVIEWERS: &[&str] = &["alder", "birch"];
    let _env = ArenaEnv::take();
    let dir = tempfile::tempdir().unwrap();
    let er_dir = dir.path().join("er");
    std::fs::create_dir_all(&er_dir).unwrap();
    let mut costly = config(REVIEWERS, 1);
    for provider in costly.ai_hub.providers.values_mut() {
        for model in &mut provider.models {
            model.cost_per_1k_in = Some(1_000_000.0);
        }
    }
    let sink = ScriptedSink::new(REVIEWERS, Box::new(|_| Reply::Answer));
    let controls = ArenaRunControls::with_jobs(Arc::clone(&sink) as Arc<dyn JobSink>);
    let refused = er_store::root::with_process_test_storage_root(dir.path(), || {
        start_arena_run(
            &controls,
            costly,
            ArenaRunInputs {
                repo_root: dir.path().to_string_lossy().into_owned(),
                er_dir: er_dir.to_string_lossy().into_owned(),
                branch_ref: "feature".to_string(),
                base_branch: "main".to_string(),
                raw_diff: DIFF.to_string(),
                view_diff_hash: er_core::hash::compute_diff_hash(DIFF),
                reviewed_ref_note: None,
                review_md: None,
            },
            ArenaStartParams {
                title: None,
                reviewers: REVIEWERS.iter().map(|name| reviewer(name)).collect(),
                scope: ArenaScope::Branch,
                files: None,
                rounds: Some(2),
                arbiter: Some(reviewer(REVIEWERS[0])),
                confirm: false,
                agent_kind: None,
                effort: None,
            },
            None,
        )
    });
    let error = refused.expect_err("the start ran over the limit");
    let limit = error
        .downcast_ref::<super::CostLimitExceeded>()
        .unwrap_or_else(|| panic!("not a typed cost refusal: {error:#}"));
    assert!(!limit.batch);
    assert!(limit.estimate_usd > limit.limit_usd);
    assert!(sink.calls().is_empty());
}
