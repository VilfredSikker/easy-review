//! The review flows (P74.3): the AI hub's Review rows send flow requests
//! through the host and say what the holder actor answered, the hub draws
//! as its parity goldens in each flow state, and so does the arbiter's drops
//! list. Every agent is the gated `/bin/sh` fake, which answers a
//! Deep flow by its prompt and ends on its own.

use er_service::test_support::{er_agent, er_core, er_store};
use std::path::Path;
use std::time::{Duration, Instant};

use crossterm::event::KeyCode;
use er_agent::test_support::{STAGING_PREAMBLE, WRITE_TRIAGE_SIDECAR};
use er_core::accepted_findings::AcceptedFindings;
use er_core::ai_state::PanelContent;
use er_core::annotations::ErQuestions;
use er_core::review_flow::FlowState;
use er_service::test_support::{open_gate, Agent};
use er_service::LiveReviewFlow;
use er_store::sidecar_fixtures::{read_sidecar, write_sidecar_json};

use super::ai_runs_tests::{choose, notice, told};
use super::parity::assert_frame;
use super::shell::Shell;
use super::tests::{
    fixture, key, loaded, path_of, service_sources, settle, settle_within, shell, shell_frame,
};
use super::thread_writes_tests::hub_to;
use super::threads_tests::{active_key, args, er_dir, step};
use super::tui_view::Overlay;
use crate::ui::highlight::Highlighter;

/// A Deep flow runs triage, two reviewers over three rounds and an arbiter.
const FLOW_WAIT: Duration = Duration::from_secs(60);

/// Triage (staged, after WAIT) picks the arena; round one raises two
/// findings; the cross-checks keep, and the arbiter keeps, each finding the
/// prompt names.
const SCRIPT: &str = r#"ids=$(printf '%s' "$1" | grep -oE '"id": ?"[0-9a-f]{40}"' | grep -oE '[0-9a-f]{40}' | sort -u)
case "$1" in
*"arena arbiter"*) v=""; for i in $ids; do v="$v${v:+,}{\"finding_id\":\"$i\",\"verdict\":\"kept\",\"confidence\":0.9,\"rationale\":\"Both agree.\"}"; done; printf '{"verdicts":[%s]}' "$v" ;;
*cross-check*) b=""; for i in $ids; do b="$b${b:+,}{\"finding_id\":\"$i\",\"vote\":\"keep\",\"note\":\"Agreed.\"}"; done; printf '{"ballots":[%s]}' "$b" ;;
*triage.json*) WAIT PREAMBLE; TRIAGE ;;
*"code review arena"*) printf '%s' '{"findings":[{"file":"src/f000.rs","line":4,"title":"First flow finding","body":"Line four changed.","severity":"high"},{"file":"src/f000.rs","line":31,"title":"Second flow finding","body":"Line thirty-one changed.","severity":"medium"}]}' ;;
*) true ;;
esac"#;

fn flow_agent(storage: &Path, gated: bool) -> Agent {
    let agent = Agent::in_dir(storage);
    let (gate, settings) = (agent.first.display(), agent.settings.display());
    let wait = if gated {
        format!(
            r#"n=0; while [ ! -e "{gate}" ] && [ -d "{settings}" ] && [ $n -lt 1500 ]; do sleep 0.02; n=$((n+1)); done;"#
        )
    } else {
        String::new()
    };
    let script = SCRIPT
        .replace("WAIT", &wait)
        .replace("PREAMBLE", STAGING_PREAMBLE)
        .replace("TRIAGE", WRITE_TRIAGE_SIDECAR);
    let path = agent.write_script_config(&script);
    let config = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{e}"));
    let config = config.replace(
        "max_concurrent_reviews = 50",
        "max_concurrent_reviews = 50\nmax_concurrent_agents = 16",
    );
    let one = r#"{ provider_id = "gated", model_id = "one" }"#;
    let two = r#"{ provider_id = "gated", model_id = "two" }"#;
    let models = format!(
        "\n[[ai_hub.providers.gated.models]]\nid = \"two\"\n\n[ai_hub.review_models]\nfast = [{one}]\nstandard = [{one}]\nadvanced = [{one}, {two}]\n"
    );
    std::fs::write(storage.join("config.toml"), format!("{config}{models}"))
        .unwrap_or_else(|e| panic!("{e}"));
    agent
}

/// Opens the gate when dropped, so a failed test leaves no agent waiting.
struct Release(std::path::PathBuf);

impl Drop for Release {
    fn drop(&mut self) {
        open_gate(&self.0);
    }
}

fn flow_shell(repo: &tempfile::TempDir, storage: &Path) -> Shell {
    let mut shell = shell(&args(vec![path_of(repo)]), storage);
    settle(&mut shell, loaded);
    shell
}

fn live(shell: &Shell) -> Option<LiveReviewFlow> {
    let key = active_key(shell);
    let tabs = shell.host().registry().tabs_view();
    let entry = tabs.tabs.iter().find(|entry| entry.key == key)?;
    let view = shell
        .host()
        .published_view(&entry.descriptor.workspace_key())?;
    view.review_flow(&er_dir(shell)).cloned()
}

fn flow_until(shell: &mut Shell, what: &str, done: impl Fn(&LiveReviewFlow) -> bool) {
    let reached = settle_within(shell, FLOW_WAIT, |shell| {
        live(shell).is_some_and(|l| done(&l))
    });
    assert!(reached, "{what}: {:?}", live(shell).map(|l| l.flow.state));
}

fn done(live: &LiveReviewFlow) -> bool {
    matches!(live.flow.state, FlowState::Done { .. }) && !live.draining
}

fn hub_parity(shell: &mut Shell, hl: &mut Highlighter, at: &str) {
    shell.view_mut().notification = None;
    shell.handle_key(key(KeyCode::Char('a')));
    assert_frame(at, &shell_frame(shell, hl));
}

fn enter_both(shell: &mut Shell) {
    shell.handle_key(key(KeyCode::Enter));
}

fn write_outside_question(shell: &Shell) {
    let content = shell
        .active_content()
        .unwrap_or_else(|| panic!("no content"));
    write_sidecar_json::<ErQuestions>(
        Path::new(&content.context.er_dir),
        serde_json::json!({
            "version": 1,
            "diff_hash": content.context.branch_diff_hash,
            "questions": [{
                "id": "q1", "file": "src/f000.rs", "hunk_index": 0, "line_start": 1,
                "line_content": "c", "text": "outside", "resolved": false
            }]
        }),
    );
}

/// No TUI module drives a flow on the engine's driver or reads a run on the
/// loop: the host builds each request and reads the results.
#[test]
fn flag_on_flows_go_through_the_host() {
    let banned = [
        "with_review_flows",
        "start_review_flow",
        "review_flow_inputs(",
        "current_review_diff(",
        "flow_run_results",
        "toggle_show_dropped",
    ];
    for (name, text) in &service_sources() {
        let flat: String = text.split_whitespace().collect();
        for word in banned {
            assert!(!flat.contains(word), "{name} names {word}");
        }
    }
}

/// A Deep flow end to end: Review starts it, the row then
/// confirms Deep, the arena runs, the row opens its results, and accepting
/// both findings is answered by the actor holding the flow: its
/// `FlowAccepted { accepted: 2 }` is the only reply that says "Accepted 2",
/// and the bucket's accepted findings then hold both.
#[test]
fn an_accepted_flow_lands_both_findings_in_the_review() {
    let repo = fixture(1);
    let storage = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    er_store::root::with_process_test_storage_root(storage.path(), || {
        let _agent = flow_agent(storage.path(), false);
        let mut shell = flow_shell(&repo, storage.path());
        shell.told.clear();
        choose(&mut shell, 'a', "Review");
        flow_until(&mut shell, "Deep asks to confirm", |live| {
            live.flow.state == FlowState::AwaitingConfirmation
        });
        assert!(told(&shell, "Review started"), "{:?}", shell.told);
        shell.told.clear();
        choose(&mut shell, 'a', "Review");
        flow_until(&mut shell, "the flow is done", done);
        write_outside_question(&shell);
        settle(&mut shell, |shell| notice(shell) == "✓ AI data refreshed");
        assert!(told(&shell, "Deep review started"), "{:?}", shell.told);

        choose(&mut shell, 'a', "Review");
        let open = |shell: &Shell| matches!(shell.view().overlay, Some(Overlay::FlowResults(_)));
        settle(&mut shell, open);
        for code in [KeyCode::Char(' '), KeyCode::Char('j'), KeyCode::Char(' ')] {
            shell.handle_key(key(code));
        }
        shell.told.clear();
        shell.handle_key(key(KeyCode::Char('a')));
        let accepted = settle_within(&mut shell, FLOW_WAIT, |shell| {
            told(shell, "Accepted") || told(shell, "Could not")
        });
        assert!(accepted, "no answer: {:?}", shell.told);
        assert!(told(&shell, "Accepted 2 finding(s)"), "{:?}", shell.told);
        let dir = er_dir(&shell);
        let stored = read_sidecar::<AcceptedFindings>(Path::new(&dir));
        let accepted = serde_json::to_string(&stored).unwrap_or_else(|e| panic!("{e}"));
        for title in ["First flow finding", "Second flow finding"] {
            assert!(accepted.contains(title), "{title} is not in {accepted}");
        }
    });
}

#[test]
fn the_flow_rows_cancel_and_decline() {
    let repo = fixture(1);
    let storage = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    er_store::root::with_process_test_storage_root(storage.path(), || {
        let agent = flow_agent(storage.path(), true);
        let _release = Release(agent.first.clone());
        let mut shell = flow_shell(&repo, storage.path());
        choose(&mut shell, 'a', "Review");
        flow_until(&mut shell, "triage runs", |live| {
            live.flow.state == FlowState::Triaging
        });
        choose(&mut shell, 'a', "Cancel review");
        settle(&mut shell, |shell| notice(shell) != "Review started");
        assert_eq!(notice(&shell), "Review stopping");
        open_gate(&agent.first);
        let over = |shell: &Shell| live(shell).is_none_or(|live| !live.draining);
        assert!(
            settle_within(&mut shell, FLOW_WAIT, over),
            "the cancel never drained"
        );

        choose(&mut shell, 'a', "Review");
        flow_until(&mut shell, "Deep asks to confirm", |live| {
            live.flow.state == FlowState::AwaitingConfirmation
        });
        shell.told.clear();
        choose(&mut shell, 'a', "Cancel Deep review");
        settle(&mut shell, |shell| told(shell, "Deep review declined"));
        assert!(told(&shell, "Deep review declined"), "{:?}", shell.told);
        let declined = live(&shell).is_none_or(|live| {
            live.flow.arena_run_id.is_none() && live.flow.state != FlowState::AwaitingConfirmation
        });
        assert!(declined, "{:?}", live(&shell).map(|live| live.flow.state));
    });
}

#[test]
fn the_ai_hub_draws_like_the_app_in_each_flow_state() {
    let _golden = super::parity::guard();
    let flag_repo = fixture(1);
    let storage = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    er_store::root::with_process_test_storage_root(storage.path(), || {
        let agent = flow_agent(storage.path(), true);
        let _release = Release(agent.first.clone());
        let mut shell = flow_shell(&flag_repo, storage.path());
        let mut hl = Highlighter::new();
        hub_parity(&mut shell, &mut hl, "no flow");
        enter_both(&mut shell);
        flow_until(&mut shell, "triage", |live| {
            live.flow.state == FlowState::Triaging
        });
        hub_parity(&mut shell, &mut hl, "triage running");
        shell.handle_key(key(KeyCode::Esc));

        open_gate(&agent.first);
        let awaiting = |state: &FlowState| *state == FlowState::AwaitingConfirmation;
        flow_until(&mut shell, "Deep to confirm", |live| {
            awaiting(&live.flow.state)
        });
        hub_parity(&mut shell, &mut hl, "awaiting Deep");
        enter_both(&mut shell);
        flow_until(&mut shell, "done", done);
        hub_parity(&mut shell, &mut hl, "done with findings");
        enter_both(&mut shell);
        let open = |shell: &Shell| matches!(shell.view().overlay, Some(Overlay::FlowResults(_)));
        settle(&mut shell, open);
        shell.view_mut().notification = None;
        // The run is named by its start time, which the golden masks.
        let published = live(&shell).and_then(|live| live.flow.arena_run_id);
        if let Some(Overlay::FlowResults(results)) = shell.view().overlay.as_ref() {
            assert_eq!(Some(&results.found.run_id), published.as_ref());
        }
        assert_frame("results", &shell_frame(&mut shell, &mut hl));
    });
}

#[test]
fn an_interrupted_flow_shows_and_reruns_like_the_app() {
    let _golden = super::parity::guard();
    let flag_repo = fixture(1);
    let storage = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    er_store::root::with_process_test_storage_root(storage.path(), || {
        let _agent = flow_agent(storage.path(), false);
        // The record goes in the bucket before the start that loads it.
        let first = flow_shell(&flag_repo, storage.path());
        interrupted_record(Path::new(&er_dir(&first)));
        drop(first);
        let mut shell = flow_shell(&flag_repo, storage.path());
        let interrupted =
            |live: &LiveReviewFlow| matches!(live.flow.state, FlowState::Interrupted { .. });
        flow_until(&mut shell, "the record shows", interrupted);
        let mut hl = Highlighter::new();
        hub_parity(&mut shell, &mut hl, "interrupted");
        hub_to(&mut shell, "Review task progress");
        enter_both(&mut shell);
        let bucket = er_dir(&shell);
        let Some(Overlay::FlowProgress(progress)) = shell.view_mut().overlay.as_mut() else {
            panic!("the progress is not open");
        };
        assert_eq!(progress.er_dir, bucket);
        let shown = super::parity::tmp_rooted(&bucket);
        let own = std::mem::replace(&mut progress.er_dir, shown);
        assert_frame("progress", &shell_frame(&mut shell, &mut hl));
        if let Some(Overlay::FlowProgress(progress)) = shell.view_mut().overlay.as_mut() {
            progress.er_dir = own;
        }
        shell.handle_key(key(KeyCode::Char('r')));
        flow_until(&mut shell, "the re-run starts", |live| !interrupted(live));
        assert!(shell.view().overlay.is_none(), "the progress stayed open");
        flow_until(&mut shell, "the re-run settles", |live| {
            live.flow.state == FlowState::AwaitingConfirmation
        });
    });
}

/// A Deep record whose owner died mid-triage, so its re-run starts over.
fn interrupted_record(bucket: &Path) {
    std::fs::create_dir_all(bucket).unwrap_or_else(|e| panic!("{e}"));
    let record = serde_json::json!({
        "version": 1, "diff_hash": "hash", "started_at": "t0", "kind": "deep",
        "holder": { "pid": 1, "label": "flow-1" },
        "stages": [{ "id": "triage", "stage": "triage", "label": "Triage",
                     "status": "running", "diff_hash": "hash" }]
    });
    er_store::sidecar_fixtures::write_sidecar_json::<er_core::workflow::WorkflowRecord>(
        bucket, record,
    );
}

#[test]
fn the_drops_row_lists_like_the_app() {
    let _golden = super::parity::guard();
    let flag_repo = fixture(1);
    let storage = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    er_store::root::with_process_test_storage_root(storage.path(), || {
        let mut shell = flow_shell(&flag_repo, storage.path());
        let content = shell
            .active_content()
            .unwrap_or_else(|| panic!("no content"));
        let revision = content.ai.revision;
        dropped_review(&content.context.er_dir, &content.context.branch_diff_hash);
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut ahead = 3600;
        let reloaded = |shell: &Shell| {
            let content = shell.active_content();
            content.is_some_and(|content| content.ai.revision > revision)
        };
        while !reloaded(&shell) && Instant::now() < deadline {
            ahead += 1;
            shell.tick(Instant::now() + Duration::from_secs(ahead));
        }
        let tab = active_key(&shell);
        if let Some(state) = shell.view_mut().tab_mut_if_open(tab) {
            state.panel = Some(PanelContent::AiSummary);
        }
        let mut hl = Highlighter::new();
        for _ in 0..2 {
            shell.handle_key(key(KeyCode::Char('a')));
            hub_to(&mut shell, "Show arbiter's drops");
            step(&mut shell, &mut hl, key(KeyCode::Enter));
        }
    });
}

fn dropped_review(dir: &str, hash: &str) {
    let dir = Path::new(dir);
    std::fs::create_dir_all(dir).unwrap_or_else(|e| panic!("{e}"));
    let finding = |id: &str, line: usize| {
        serde_json::json!({"id": id, "severity": "medium", "title": format!("Finding {id}"),
            "hunk_index": 0, "line_start": line, "confidence": "tentative"})
    };
    er_store::sidecar_fixtures::write_sidecar_json::<er_core::review::ErReview>(
        dir,
        serde_json::json!({"version": 1, "diff_hash": hash, "files": {
            "src/f000.rs": {"risk": "medium", "findings": [finding("f1", 4), finding("f2", 5)]}
        }}),
    );
    let verdict = |id: &str, line: usize, verdict: &str| {
        let key = er_core::identity::finding_key(
            "src/f000.rs",
            Some(line),
            None,
            &format!("Finding {id}"),
        );
        serde_json::json!({"id": key, "file": "src/f000.rs", "verdict": verdict,
            "confidence": "tentative"})
    };
    er_store::sidecar_fixtures::write_sidecar_json::<er_core::arbiter::ArbiterReview>(
        dir,
        serde_json::json!({"version": 1, "diff_hash": hash,
            "verdicts": [verdict("f1", 4, "kept"), verdict("f2", 5, "dropped")]}),
    );
}

fn results_of(findings: &[(&str, bool)]) -> super::flows::Results {
    use er_service::review_flow::driver::{ReviewFlowResultFinding, ReviewFlowResults};
    let finding = |(id, selectable): &(&str, bool)| ReviewFlowResultFinding {
        id: (*id).into(),
        file: "src/f000.rs".into(),
        line: Some(1),
        title: (*id).into(),
        body: String::new(),
        confidence: 0.5,
        raised_by: vec!["general".into()],
        verdict: er_service::review_flow::arena::Verdict::Kept,
        accepted: !selectable,
        selectable: *selectable,
    };
    super::flows::Results::new(ReviewFlowResults {
        er_dir: "/captured/bucket".into(),
        run_id: "run-7".into(),
        diff_hash: "hash".into(),
        findings: findings.iter().map(finding).collect(),
    })
}

#[test]
fn the_progress_keys_only_move_and_scroll() {
    use super::flows::{progress_key, Progress, Then};
    use crate::input::keys::OverlayAction as O;
    let mut flow = er_core::review_flow::ReviewFlow::new("hash");
    for id in ["a", "b"] {
        flow.tasks.push(er_core::review_flow::FlowTaskProgress {
            id: id.into(),
            stage: er_core::review_flow::FlowTaskStage::Finding,
            lens: None,
            label: id.into(),
            purpose: String::new(),
            provider_id: String::new(),
            provider_label: String::new(),
            model_id: String::new(),
            model_label: String::new(),
            status: er_core::review_flow::FlowTaskStatus::Running,
            error: None,
            background_task_id: None,
            round: None,
            total_rounds: None,
        });
    }
    let mut progress = Progress::new("/captured/bucket".into(), flow);
    for action in [
        O::ScrollDetail(3),
        O::ToggleFlowFinding,
        O::AcceptFlowFindings,
    ] {
        assert!(matches!(progress_key(&mut progress, action), Then::Stay));
    }
    assert_eq!(progress.detail_scroll, 3);
    assert!(matches!(progress_key(&mut progress, O::Next), Then::Stay));
    assert_eq!((progress.selected, progress.detail_scroll), (1, 0));
}

#[test]
fn only_a_selectable_result_row_toggles() {
    use super::flows::{results_key, Then};
    use crate::input::keys::OverlayAction as O;
    let mut results = results_of(&[("dropped", false), ("kept", true)]);
    assert!(matches!(
        results_key(&mut results, O::ToggleFlowFinding),
        Then::Notify("This finding cannot be accepted")
    ));
    assert!(results.selected_ids.is_empty());
    results.selected = 1;
    results_key(&mut results, O::ToggleFlowFinding);
    assert!(results.selected_ids.contains("kept"));
    results_key(&mut results, O::ToggleFlowFinding);
    assert!(results.selected_ids.is_empty());
}

/// Accept sends the run's own bucket and run, with the picked ids in a
/// stable order, and nothing when none is picked.
#[test]
fn accept_sends_the_captured_bucket_and_sorted_ids() {
    use super::flows::{results_key, Then};
    use crate::input::keys::OverlayAction as O;
    let mut results = results_of(&[("b", true), ("a", true)]);
    assert!(matches!(
        results_key(&mut results, O::AcceptFlowFindings),
        Then::Notify(_)
    ));
    results.selected_ids = ["b".to_string(), "a".to_string()].into();
    let Then::Send {
        request:
            er_service::FlowRequest::Accept {
                er_dir,
                run_id,
                finding_ids,
            },
        ..
    } = results_key(&mut results, O::AcceptFlowFindings)
    else {
        panic!("accept sent nothing");
    };
    assert_eq!(
        (er_dir.as_str(), run_id.as_str()),
        ("/captured/bucket", "run-7")
    );
    assert_eq!(finding_ids, ["a", "b"]);
}

#[test]
fn a_refused_round_lands_as_the_outcome_it_is() {
    use super::flows::Ask;
    use er_service::review_flow::driver::RoundRefused;
    use er_service::WorkspaceError;

    let landed = |ask: Ask, refusal| ask.landed(Err(WorkspaceError::RoundRefused(refusal))).0;

    for ask in [Ask::Start, Ask::Rerun] {
        let unchanged = landed(ask.clone(), RoundRefused::NothingChanged { round: 2 });
        assert!(
            unchanged
                .as_deref()
                .is_some_and(|said| said.starts_with("Up to date") && said.contains("round 2")),
            "{ask:?}: {unchanged:?}"
        );
        let at_cap = landed(ask.clone(), RoundRefused::StepBack { after_round: 3 });
        assert!(
            at_cap
                .as_deref()
                .is_some_and(|said| said.starts_with("Step back") && said.contains("round 3")),
            "{ask:?}: {at_cap:?}"
        );
    }
    let failed = Ask::Start
        .landed(Err(WorkspaceError::Failed("no".into())))
        .0;
    assert_eq!(failed.as_deref(), Some("Review: no"));
}
