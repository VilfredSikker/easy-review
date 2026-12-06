use std::os::unix::process::ExitStatusExt;
use std::path::Path;
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use er_agent::job::{JobOutput, JobSpec};
use er_agent::jobs::{JobId, JobSink, JobSubmission, JobTicket};
use er_core::arena::model::RunStatus;
use er_core::config::{AiModelConfig, AiProviderConfig, ErConfig};
use er_engine::ports::Ports;
use er_git::FakeGit;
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
    er_engine::test_support::write_sidecar_json_slot::<er_engine::ai::experts::ExpertReview>(
        bucket,
        er_store::ExpertId::new("security").unwrap(),
        serde_json::json!({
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
        }),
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
    er_engine::storage::with_process_test_storage_root(dir.path(), || {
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
    er_engine::storage::with_process_test_storage_root(dir.path(), || {
        let bucket_str = bucket.to_string_lossy().into_owned();
        write_expert(&bucket, "some-hash");

        let handle = handle_over(MOVED);
        let reply = handle.send_and_wait_with(
            Command::Arena(ArenaCommand::ValidateFindings {
                arena: context(&bucket_str),
            }),
            DEADLINE,
        );
        let message = format!("{:?}", reply.expect_err("no diff-tmp, so no validation"));
        assert!(
            message.contains("the diff they were made against is unavailable"),
            "{message}"
        );
    });
}
