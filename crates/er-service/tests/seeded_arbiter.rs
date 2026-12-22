#![expect(
    clippy::unwrap_used,
    reason = "integration-test scaffolding: a failed setup step should abort the test"
)]

use er_agent::agent_slots::Workload;
use er_agent::job::JobOutput;
use er_agent::jobs::{JobId, JobSink, JobSubmission, JobTicket};
use er_core::identity::finding_key;
use er_service::review_flow::arena::{
    load_run, start_seeded_run, ArenaPaths, ArenaRunControls, ArenaRunKind, RunStatus,
    SeededStartParams, Verdict,
};
use serde_json::json;
use std::os::unix::process::ExitStatusExt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

const HASH: &str = "diff-hash";

fn write_expert(er_dir: &std::path::Path, expert_id: &str, path: &str, title: &str, line: usize) {
    let sidecar = json!({
        "version": 1,
        "expert_id": expert_id,
        "diff_hash": HASH,
        "files": {
            path: {
                "findings": [{
                    "id": format!("{expert_id}-1"),
                    "severity": "high",
                    "title": title,
                    "description": format!("{title} — body"),
                    "line_start": line,
                    "confidence": "confirmed",
                }]
            }
        }
    });
    er_store::sidecar_fixtures::write_sidecar_json_slot::<er_core::experts::ExpertReview>(
        er_dir,
        er_store::ExpertId::new(expert_id).unwrap(),
        sidecar,
    );
}

struct ArbiterSink {
    reply: String,
    submitted: Mutex<Vec<(Workload, usize)>>,
}

impl JobSink for ArbiterSink {
    fn submit(&self, job: JobSubmission) -> JobTicket {
        self.submitted
            .lock()
            .unwrap()
            .push((job.spec.workload, job.limits.slot_cap));
        job.handle.mark_finished();
        let (answer, ticket) = std::sync::mpsc::channel();
        let _ = answer.send(Ok(JobOutput {
            text: self.reply.clone(),
            stdout: String::new(),
            stderr: String::new(),
            status: std::process::ExitStatus::from_raw(0),
        }));
        JobTicket::new(JobId::next(), ticket)
    }
}

#[test]
fn a_seeded_run_rules_on_expert_findings_without_touching_review_json() {
    let tmp = tempfile::tempdir().unwrap();
    er_store::root::with_process_test_storage_root(tmp.path(), || {
        let er_dir = tmp.path().join("er");
        std::fs::create_dir_all(&er_dir).unwrap();

        write_expert(&er_dir, "security", "src/a.rs", "unchecked user input", 10);
        write_expert(
            &er_dir,
            "reliability",
            "src/a.rs",
            "unchecked user input",
            10,
        );

        let review_path = er_dir.join("review.json");
        let review = json!({
            "version": 1,
            "diff_hash": HASH,
            "files": {
                "src/a.rs": {
                    "risk": "high",
                    "findings": [{
                        "id": "sec-1",
                        "severity": "high",
                        "title": "unchecked user input",
                        "line_start": 10,
                        "lens": "security",
                        "raised_by": ["security"],
                        "confidence": "confirmed"
                    }]
                }
            }
        });
        er_store::sidecar_fixtures::write_sidecar_json::<er_core::review::ErReview>(
            &er_dir, review,
        );
        let before = std::fs::read_to_string(&review_path).unwrap();

        let id = finding_key("src/a.rs", Some(10), None, "unchecked user input");
        let arbiter_output = json!({
            "verdicts": [{
                "finding_id": id,
                "verdict": "kept",
                "confidence": 0.92,
                "rationale": "Reproduced against the annotated diff."
            }]
        });
        let sink = Arc::new(ArbiterSink {
            reply: serde_json::to_string(&arbiter_output).unwrap(),
            submitted: Mutex::new(Vec::new()),
        });

        let mut config = er_core::config::ErConfig::default();
        er_service::config::supplement_ai_hub(&mut config.ai_hub);
        config.ai_hub.max_concurrent_arena_reviews = 2;
        assert_ne!(
            config.ai_hub.effective_max_concurrent_reviews(),
            2,
            "the review cap must differ from the arena cap for the slot-cap assertion to tell them apart"
        );
        let controls = ArenaRunControls::with_jobs(Arc::clone(&sink) as Arc<dyn JobSink>);
        let complete_before_verdicts = Arc::new(AtomicBool::new(false));
        {
            let watched = controls.clone();
            let arbiter_path = er_dir.join("arbiter.json");
            let flag = Arc::clone(&complete_before_verdicts);
            controls.set_notify(Arc::new(move || {
                let complete = watched
                    .all()
                    .iter()
                    .any(|control| control.status() == RunStatus::Complete);
                if complete && !arbiter_path.is_file() {
                    flag.store(true, Ordering::SeqCst);
                }
            }));
        }

        let started = start_seeded_run(
            &controls,
            config,
            tmp.path().to_string_lossy().to_string(),
            SeededStartParams {
                er_dir: er_dir.to_string_lossy().to_string(),
                branch_ref: "feature".to_string(),
                base_branch: "main".to_string(),
                scope: er_service::review_flow::arena::ArenaScope::Branch,
                diff_hash: HASH.to_string(),
                view_diff_hash: Some("the whole view".into()),
                review_hash: String::new(),
                raw_diff: concat!(
                    "diff --git a/src/a.rs b/src/a.rs\n",
                    "--- a/src/a.rs\n",
                    "+++ b/src/a.rs\n",
                    "@@ -1,3 +1,4 @@\n",
                    " fn handle(input: &str) {\n",
                    "+    let key = format!(\"cache:{input}\");\n",
                    "     store.get(&key)\n",
                    " }\n",
                )
                .to_string(),
                arbiter: None,
                include_general: false,
                source_lenses: None,
                lens_providers: std::collections::BTreeMap::new(),
                reviewed_ref_note: None,
                review_md: None,
                changes_only: None,
            },
            None,
        );

        let run_id = match started {
            Ok(Some(run_id)) => run_id,
            Ok(None) => {
                panic!("two expert findings were written, so there is something to validate");
            }
            Err(e) => {
                panic!("start_seeded_run failed: {e:#}");
            }
        };

        let control = controls
            .get(&run_id)
            .expect("a started seeded run has a control");
        assert!(
            control.wait_finished(std::time::Duration::from_secs(30)),
            "the seeded run never finished"
        );
        if let Some(message) = control.panic_message() {
            panic!("the arena supervisor panicked: {message}");
        }

        let paths = ArenaPaths::for_run(&er_dir, &run_id);

        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        let run = loop {
            let run = load_run(&paths).expect("the seeded run was saved");
            if run.status == RunStatus::Complete || matches!(run.status, RunStatus::Failed) {
                break run;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "the seeded run never finished"
            );
            std::thread::sleep(std::time::Duration::from_millis(20));
        };

        assert_eq!(run.config.run_kind, ArenaRunKind::Seeded);
        assert_eq!(run.view_diff_hash.as_deref(), Some("the whole view"));
        assert_eq!(run.status, RunStatus::Complete, "the arbiter was reached");
        assert_eq!(
            run.findings.len(),
            1,
            "the two experts raised one issue, so one finding"
        );
        assert_eq!(run.findings[0].raised_by, vec!["reliability", "security"]);
        assert_eq!(
            *sink.submitted.lock().unwrap(),
            vec![(Workload::Arena, 2)],
            "exactly one arbiter call, not one per expert, charged to the arena slot cap"
        );
        assert!(
            !complete_before_verdicts.load(Ordering::SeqCst),
            "the run read Complete before arbiter.json was written"
        );
        assert_eq!(
            run.findings[0].verdict,
            Verdict::Kept,
            "the arbiter's ruling landed on the finding"
        );
        assert!(
            run.findings[0].confidence > 0.9,
            "the grade is the arbiter's, not the expert's self-report"
        );

        assert_eq!(
            std::fs::read_to_string(&review_path).unwrap(),
            before,
            "review.json is byte-identical: the seeded pass writes its own sidecar only"
        );

        let arbiter_path = er_dir.join("arbiter.json");
        assert!(arbiter_path.is_file(), "arbiter.json was written");

        let state = er_store::kinds::loader::load_ai_state(&er_dir.to_string_lossy(), HASH, None);
        let graded = &state.review.expect("review loads").files["src/a.rs"].findings[0];
        assert_eq!(
            graded.confidence,
            er_core::review::Confidence::Confirmed,
            "0.92 grades back to confirmed"
        );
        assert_eq!(
            state.arbiter_effect.regraded, 0,
            "the expert already said confirmed, so there is nothing to regrade"
        );
        assert!(
            graded.responses.is_empty(),
            "an agreeing verdict leaves no trail"
        );
        assert_eq!(graded.raised_by, vec!["reliability", "security"]);
        assert_eq!(
            graded.raisers(),
            vec!["reliability", "security"],
            "the reader sees both"
        );
    });
}
