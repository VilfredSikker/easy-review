use std::os::unix::process::ExitStatusExt;
use std::path::Path;
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use er_agent::job::{JobOutput, JobSpec};
use er_agent::jobs::{JobId, JobSink, JobSubmission, JobTicket};
use er_core::arena::model::RunStatus;
use er_core::config::{AiModelConfig, AiProviderConfig, ErConfig};
use er_git::FakeGit;
use er_github::ports::Ports;
use er_github::FakeGitHub;

use crate::actor::WorkspaceDeps;
use crate::protocol::{ArenaCommand, ArenaContext, Command, Reply, TabContext};
use crate::review_flow::arena::{load_run, ArenaPaths};
use crate::spawn;

const DEADLINE: Duration = Duration::from_secs(10);

const REVIEWED: &str = "\
diff --git a/src/a.rs b/src/a.rs
--- a/src/a.rs
+++ b/src/a.rs
@@ -1,2 +1,3 @@
 fn a() {}
+fn reviewed() {}
 fn c() {}
";

const MOVED: &str = "\
diff --git a/src/a.rs b/src/a.rs
--- a/src/a.rs
+++ b/src/a.rs
@@ -1,2 +1,3 @@
 fn a() {}
+fn moved_since() {}
 fn c() {}
";

#[derive(Default)]
struct QuietSink {
    specs: Mutex<Vec<JobSpec>>,
}

impl JobSink for QuietSink {
    fn submit(&self, job: JobSubmission) -> JobTicket {
        job.handle.mark_finished();
        self.specs.lock().unwrap().push(job.spec);
        let (answer, ticket) = mpsc::channel();
        let _ = answer.send(Ok(JobOutput {
            text: r#"{"verdicts":[]}"#.to_string(),
            stdout: String::new(),
            stderr: String::new(),
            status: std::process::ExitStatus::from_raw(0),
        }));
        JobTicket::new(JobId::next(), ticket)
    }
}

fn context(bucket: &str) -> ArenaContext {
    let mut config = ErConfig::default();
    config.ai_hub.providers.insert(
        "fake".to_string(),
        AiProviderConfig {
            command: "fake-provider".to_string(),
            args: vec!["{prompt}".to_string()],
            models: vec![AiModelConfig {
                id: "fake-1".to_string(),
                ..Default::default()
            }],
            ..Default::default()
        },
    );
    ArenaContext {
        tab: TabContext {
            er_dir: bucket.to_string(),
            comments_dir: bucket.to_string(),
            is_remote: false,
            repo_root: bucket.to_string(),
            base_branch: "main".to_string(),
            scope: "branch".to_string(),
            remote_repo: None,
            pr_number: None,
            pr_head_ref: None,
            local_branch_view: Some("feature".to_string()),
            checkout_root: None,
            branch_diff_hash: String::new(),
            diff_hash: String::new(),
        },
        branch_ref: "feature".to_string(),
        config: Arc::new(config),
        buckets: vec![bucket.to_string()],
        review_hash: String::new(),
    }
}

fn handle_over(tree_diff: &str) -> crate::WorkspaceHandle {
    let git: Arc<dyn er_git::Git> =
        Arc::new(FakeGit::default().with_diff_against_branch(Ok(tree_diff.to_string())));
    let github: Arc<dyn er_github::GitHub> = Arc::new(FakeGitHub::default());
    spawn(WorkspaceDeps::new(Ports { git, github }).with_jobs(Arc::new(QuietSink::default())))
}

fn write_expert(bucket: &Path, hash: &str) {
    let review: er_core::experts::ExpertReview = serde_json::from_value(serde_json::json!({
        "version": 1,
        "expert_id": "security",
        "diff_hash": hash,
        "files": { "src/a.rs": { "findings": [{
            "id": "security-1",
            "severity": "high",
            "title": "unchecked input",
            "description": "body",
            "line_start": 2,
            "confidence": "confirmed",
        }] } }
    }))
    .unwrap();
    let store = er_store::ArtifactStore::new(bucket);
    let scope = er_store::Scope::dir(bucket).unwrap();
    let key = er_store::ArtifactKey::<er_core::experts::ExpertReview>::new(
        scope,
        er_store::ExpertId::new("security").unwrap(),
    )
    .unwrap();
    store.write(&key, &review).unwrap();
}

fn validate(handle: &crate::WorkspaceHandle, arena: ArenaContext) -> Result<Reply, String> {
    handle
        .send_and_wait_with(
            Command::Arena(ArenaCommand::ValidateFindings { arena }),
            DEADLINE,
        )
        .map_err(|error| format!("{error:?}"))
}

fn no_run_started(bucket: &Path) {
    assert!(
        !bucket.join("arena").exists(),
        "a refused validate seeded nothing"
    );
}

fn wait_terminal(bucket: &Path, run_id: &str) {
    let paths = ArenaPaths::for_run(bucket, run_id);
    let deadline = Instant::now() + DEADLINE;
    while !load_run(&paths).is_ok_and(|run| {
        matches!(
            run.status,
            RunStatus::Complete | RunStatus::Failed | RunStatus::Cancelled
        )
    }) {
        assert!(Instant::now() < deadline, "the run did not finish");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn validate_after_the_tree_moved_hands_the_arbiter_the_review_time_diff() {
    let _serial = er_agent::agent_slots::test_serial();
    let dir = tempfile::tempdir().unwrap();
    let bucket = dir.path().join("bucket");
    std::fs::create_dir_all(&bucket).unwrap();
    er_store::root::with_process_test_storage_root(dir.path(), || {
        let bucket_str = bucket.to_string_lossy().into_owned();
        let hash =
            er_store::kinds::prepared_inputs::ensure_diff_artifacts(&bucket_str, REVIEWED).unwrap();
        write_expert(&bucket, &hash);

        let handle = handle_over(MOVED);
        let reply = handle
            .send_and_wait_with(
                Command::Arena(ArenaCommand::ValidateFindings {
                    arena: context(&bucket_str),
                }),
                DEADLINE,
            )
            .unwrap();
        let Reply::ArenaValidating {
            run_id: Some(run_id),
        } = reply
        else {
            panic!("unexpected reply {reply:?}");
        };
        wait_terminal(&bucket, &run_id);

        let patch = ArenaPaths::for_run(&bucket, &run_id).diff_patch();
        assert_eq!(std::fs::read_to_string(patch).unwrap(), REVIEWED);
    });
}

#[test]
fn validate_without_the_review_time_diff_says_so() {
    let _serial = er_agent::agent_slots::test_serial();
    let dir = tempfile::tempdir().unwrap();
    let bucket = dir.path().join("bucket");
    std::fs::create_dir_all(&bucket).unwrap();
    er_store::root::with_process_test_storage_root(dir.path(), || {
        let bucket_str = bucket.to_string_lossy().into_owned();
        write_expert(&bucket, "some-hash");

        let handle = handle_over(MOVED);
        let message =
            validate(&handle, context(&bucket_str)).expect_err("no diff-tmp, so no validation");
        assert!(message.contains("hash marker is missing"), "{message}");
        no_run_started(&bucket);
    });
}

#[test]
fn validate_refuses_when_the_diff_was_replaced_since_the_review() {
    let _serial = er_agent::agent_slots::test_serial();
    let dir = tempfile::tempdir().unwrap();
    let bucket = dir.path().join("bucket");
    std::fs::create_dir_all(&bucket).unwrap();
    er_store::root::with_process_test_storage_root(dir.path(), || {
        let bucket_str = bucket.to_string_lossy().into_owned();
        let reviewed = er_core::hash::compute_diff_hash(REVIEWED);
        write_expert(&bucket, &reviewed);
        er_store::kinds::prepared_inputs::ensure_diff_artifacts(&bucket_str, MOVED).unwrap();

        let mut arena = context(&bucket_str);
        arena.review_hash = reviewed;
        let message = validate(&handle_over(MOVED), arena).expect_err("the diff was replaced");
        assert!(
            message.contains("was replaced since this review"),
            "{message}"
        );
        no_run_started(&bucket);
    });
}

fn find_file(root: &Path, name: &str) -> Option<std::path::PathBuf> {
    for entry in std::fs::read_dir(root).ok()?.flatten() {
        let path = entry.path();
        if path.file_name().is_some_and(|n| n == name) {
            return Some(path);
        }
        if path.is_dir() {
            if let Some(found) = find_file(&path, name) {
                return Some(found);
            }
        }
    }
    None
}

#[test]
fn validate_refuses_when_diff_tmp_does_not_match_its_marker() {
    let _serial = er_agent::agent_slots::test_serial();
    let dir = tempfile::tempdir().unwrap();
    let bucket = dir.path().join("bucket");
    std::fs::create_dir_all(&bucket).unwrap();
    er_store::root::with_process_test_storage_root(dir.path(), || {
        let bucket_str = bucket.to_string_lossy().into_owned();
        let hash =
            er_store::kinds::prepared_inputs::ensure_diff_artifacts(&bucket_str, REVIEWED).unwrap();
        write_expert(&bucket, &hash);
        let marker = find_file(dir.path(), ".diff-tmp.sha256").expect("the marker was written");
        std::fs::write(marker, "not-the-hash").unwrap();

        let message = validate(&handle_over(MOVED), context(&bucket_str))
            .expect_err("the marker disagrees with diff-tmp");
        assert!(
            message.contains("does not match its hash marker"),
            "{message}"
        );
        no_run_started(&bucket);
    });
}
