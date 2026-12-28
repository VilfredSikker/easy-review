#![expect(
    clippy::expect_used,
    reason = "integration-test scaffolding: a failed setup step should abort the test"
)]

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use er_core::config::{AiModelConfig, AiProviderConfig, ErConfig};
use er_service::review_flow::arena::{
    load_run, start_arena_run, ArenaPaths, ArenaRunControls, ArenaRunInputs, ArenaScope,
    ArenaStartParams, ReviewerRef, RunStatus,
};

const REVIEWER_SECS: u64 = 2;
const ARBITER_SECS: u64 = 1;
const REVIEWERS: usize = 3;

const SAMPLE_DIFF: &str = "\
diff --git a/src/lib.rs b/src/lib.rs
index 0000000..1111111 100644
--- a/src/lib.rs
+++ b/src/lib.rs
@@ -1,2 +1,3 @@
 fn a() {}
+fn b() {}
 fn c() {}
";

fn write_fake_provider(dir: &Path) -> PathBuf {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/arena/fake")
        .canonicalize()
        .expect("arena fixtures are present");
    let script = dir.join("fake-provider.sh");
    er_agent::test_support::write_executable_script(
        &script,
        &format!(
            r#"#!/bin/sh
# Phase 0 fake provider: sleep, then echo the fixture for this round.
case "$(cat)" in
  *"arena arbiter"*) sleep {arb}; exec cat "{f}/round3.json" ;;
  *"cross-check"*)   sleep {rev}; exec cat "{f}/round2.json" ;;
  *)                 sleep {rev}; exec cat "{f}/round1.json" ;;
esac
"#,
            arb = ARBITER_SECS,
            rev = REVIEWER_SECS,
            f = fixtures.display()
        ),
    )
    .expect("write fake provider");
    script
}

fn config_with_provider(script: &Path) -> ErConfig {
    let mut config = ErConfig::default();
    config.ai_hub.providers.insert(
        "fake".to_string(),
        AiProviderConfig {
            command: script.to_string_lossy().to_string(),
            family: Some("claude".to_string()),
            args: vec!["{prompt}".to_string()],
            models: vec![AiModelConfig {
                id: "fake-1".to_string(),
                label: Some("Fake 1".to_string()),
                cost_per_1k_in: Some(0.0),
                cost_per_1k_out: Some(0.0),
                ..Default::default()
            }],
            ..Default::default()
        },
    );
    config
}

fn fake_ref() -> ReviewerRef {
    ReviewerRef {
        provider_id: "fake".to_string(),
        model_id: "fake-1".to_string(),
        agent_kind: None,
    }
}

fn run_arena(label: &str, reviewers: usize, rounds: Option<u8>, tmp: &Path) -> Duration {
    let repo_root = tmp.join(format!("repo-{label}"));
    let er_dir = tmp.join(format!("er-{label}"));
    fs::create_dir_all(&repo_root).expect("repo dir");
    fs::create_dir_all(&er_dir).expect("er dir");

    let script = write_fake_provider(tmp);
    let config = config_with_provider(&script);
    let controls = ArenaRunControls::default();
    let er_dir_str = er_dir.to_string_lossy().to_string();

    let params = ArenaStartParams {
        title: Some(label.to_string()),
        reviewers: (0..reviewers).map(|_| fake_ref()).collect(),
        scope: ArenaScope::Branch,
        files: None,
        rounds,
        arbiter: Some(fake_ref()),
        confirm: true,
        agent_kind: None,
        effort: None,
    };

    eprintln!("--- arena {label}: {reviewers} reviewers, rounds={rounds:?} ---");
    let started = Instant::now();
    let run_id = start_arena_run(
        &controls,
        config,
        ArenaRunInputs {
            repo_root: repo_root.to_string_lossy().to_string(),
            er_dir: er_dir_str.clone(),
            branch_ref: "feature/x".to_string(),
            base_branch: "main".to_string(),
            raw_diff: SAMPLE_DIFF.to_string(),
            view_diff_hash: er_core::hash::compute_diff_hash(SAMPLE_DIFF),
            reviewed_ref_note: None,
            review_md: None,
        },
        params,
        None,
    )
    .expect("arena starts");

    let paths = ArenaPaths::for_run(Path::new(&er_dir_str), &run_id);
    let deadline = started + Duration::from_secs(180);
    loop {
        let run = load_run(&paths).expect("run is readable");
        if matches!(
            run.status,
            RunStatus::Complete | RunStatus::Failed | RunStatus::Cancelled
        ) {
            eprintln!("--- arena {label}: {:?} ---", run.status);
            break;
        }
        assert!(
            Instant::now() < deadline,
            "{label}: arena did not reach a terminal status within 180s"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
    started.elapsed()
}

// ADR 0078
#[test]
fn arena_wall_clock_tracks_round_count_not_the_cap() {
    er_agent::agent_timing::set_enabled(true);
    let tmp = tempfile::tempdir().expect("tempdir");

    let (one_round, two_rounds, above_cap) =
        er_store::root::with_test_storage_root(tmp.path(), || {
            (
                run_arena("one-round", REVIEWERS, Some(1), tmp.path()),
                run_arena("two-rounds", REVIEWERS, Some(2), tmp.path()),
                run_arena("above-cap", REVIEWERS + 2, Some(1), tmp.path()),
            )
        });

    er_agent::agent_timing::emit_slot_summary("arena_harness");

    let per_round = Duration::from_secs(REVIEWER_SECS);
    println!(
        "one_round={one_round:?} two_rounds={two_rounds:?} above_cap={above_cap:?} \
         (reviewer={}s, arbiter={}s, {REVIEWERS} reviewers)",
        REVIEWER_SECS, ARBITER_SECS
    );

    assert!(
        one_round < per_round * 3,
        "one round with {REVIEWERS} reviewers took {one_round:?}; \
         reviewers in a round should run concurrently, not serialised"
    );
    assert!(
        two_rounds > one_round,
        "adding a round should cost wall-clock: one={one_round:?} two={two_rounds:?}"
    );
    assert!(
        above_cap > per_round + per_round / 2,
        "with {} reviewers over a cap of 3 the round should need a second wave: \
         one_round={one_round:?} above_cap={above_cap:?}",
        REVIEWERS + 2
    );
}
