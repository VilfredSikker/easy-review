use super::*;
use crate::setup::tests::{
    claude_config, fixture, git, no_map, ports, two_rules, write, Agent, Fixture, OWNER, REPO,
};
use std::time::{Duration, Instant};

fn root(fixture: &Fixture) -> String {
    fixture.repo.to_string_lossy().into_owned()
}

fn setups() -> (RepoSetups, std::sync::mpsc::Receiver<u64>) {
    let (tx, rx) = std::sync::mpsc::channel();
    let tx = Mutex::new(tx);
    let setups = RepoSetups::new(ports(), move |revision| {
        let _ = tx.lock().unwrap().send(revision);
    })
    .with_arch(no_map());
    (setups, rx)
}

fn until(
    setups: &RepoSetups,
    root: &str,
    done: impl Fn(&wire::RepoSetup) -> bool,
) -> wire::RepoSetup {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let view = setups.view(root);
        if done(&view) {
            return view;
        }
        assert!(Instant::now() < deadline, "never settled: {view:#?}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn shown(setups: &RepoSetups, root: &str) -> String {
    let view = setups.view(root);
    view.plan.map(|plan| plan.commit).unwrap_or_default()
}

fn checked(setups: &RepoSetups, root: &str) -> wire::RepoSetup {
    until(setups, root, |view| {
        view.status != wire::RepoSetupStatus::Checking && !setups.lock().checking.contains_key(root)
    })
}

#[test]
fn a_repo_never_set_up_is_offered_with_what_will_run_and_its_cost() {
    let fixture = fixture();
    er_store::root::with_process_test_storage_root(&fixture.storage, || {
        let (setups, moved) = setups();
        let root = root(&fixture);

        assert_eq!(setups.view(&root).status, wire::RepoSetupStatus::Checking);
        setups.check(&root);
        let view = checked(&setups, &root);

        assert_eq!(view.status, wire::RepoSetupStatus::NeverSetUp, "{view:#?}");
        assert!(view.offer);
        let plan = view.plan.expect("an offer shows its plan");
        assert_eq!(plan.agent_calls, 2);
        assert_eq!(plan.github_calls, 111);
        assert_eq!(plan.default_branch, "main");
        assert_eq!(plan.commit.len(), 12);
        assert_eq!(
            plan.instruction_files,
            ["CLAUDE.md", "docs/adr/0001-why.md"]
        );
        assert!(view.summary.is_none());
        assert!(view.task_id.is_none());
        assert!(moved.try_iter().count() >= 2, "a check moves the revision");
    });
}

#[test]
fn a_dismissed_offer_stays_dismissed_and_a_second_open_does_not_check_again() {
    let fixture = fixture();
    er_store::root::with_process_test_storage_root(&fixture.storage, || {
        let (setups, _moved) = setups();
        let root = root(&fixture);
        setups.check(&root);
        checked(&setups, &root);

        setups.dismiss(&root).unwrap();
        let revision = setups.revision();
        setups.check(&root);

        let view = setups.view(&root);
        assert!(!view.offer);
        assert_eq!(view.status, wire::RepoSetupStatus::NeverSetUp);
        assert_eq!(setups.revision(), revision, "a second open re-checked");
    });
}

#[test]
fn a_dismissed_offer_stays_away_after_a_restart_until_setup_has_run() {
    let fixture = fixture();
    er_store::root::with_process_test_storage_root(&fixture.storage, || {
        let root = root(&fixture);
        let (first, _moved) = setups();
        first.check(&root);
        assert!(checked(&first, &root).offer);
        first.dismiss(&root).unwrap();

        let (restarted, _moved) = setups();
        let host = watched(&restarted);
        restarted.check(&root);
        let view = checked(&restarted, &root);
        assert_eq!(view.status, wire::RepoSetupStatus::NeverSetUp);
        assert!(!view.offer);
        assert!(!restarted.offers(&root));
        let commit = shown(&restarted, &root);
        let agent = Arc::new(Agent::new(two_rules("")));
        restarted
            .start_with(&root, &commit, &host, &hooks(), agent)
            .unwrap();
        until(&restarted, &root, |view| {
            view.status == wire::RepoSetupStatus::Done && view.summary.is_some()
        });
        git(&fixture.repo, &["checkout", "-q", "--", "CLAUDE.md"]);
        write(&fixture.repo, "CLAUDE.md", "new committed rules");
        git(&fixture.repo, &["commit", "-q", "-am", "rules"]);

        let (later, _moved) = setups();
        later.check(&root);
        let view = checked(&later, &root);
        assert_eq!(view.status, wire::RepoSetupStatus::Stale);
        assert!(view.offer, "a finished setup run ends the dismissal");
    });
}

#[test]
fn a_repo_with_no_github_repository_is_unavailable_and_not_offered() {
    let fixture = fixture();
    er_store::root::with_process_test_storage_root(&fixture.storage, || {
        let setups = RepoSetups::new(
            Ports {
                git: Arc::new(er_git::CliGit),
                ..Ports::for_test()
            },
            |_| {},
        );
        let root = root(&fixture);
        setups.check(&root);

        let view = checked(&setups, &root);

        assert_eq!(view.status, wire::RepoSetupStatus::Unavailable);
        assert!(!view.offer);
        assert!(view.reason.is_some());
        let refused = setups
            .start(&root, "", &TaskHost::default(), &hooks())
            .unwrap_err();
        assert!(refused.message.contains("not available"), "{refused:?}");
    });
}

fn hooks() -> TaskHooks {
    let config = Arc::new(claude_config());
    TaskHooks {
        ports: ports(),
        config: Arc::new(move || Arc::clone(&config)),
        notify: Arc::new(|_, _| {}),
        finished: Arc::new(|_| {}),
    }
}

fn watched(setups: &RepoSetups) -> TaskHost {
    let host = TaskHost::default();
    let (watching, rows) = (setups.clone(), host.clone());
    host.watch(move |_| {
        watching.tasks_moved(&rows.rows());
        true
    });
    host
}

#[test]
fn a_started_setup_is_a_setup_task_whose_result_is_shown_then_accepted() {
    let fixture = fixture();
    er_store::root::with_process_test_storage_root(&fixture.storage, || {
        let (setups, _moved) = setups();
        let host = watched(&setups);
        let root = root(&fixture);
        setups.check(&root);
        checked(&setups, &root);
        let agent = Arc::new(Agent::new(two_rules("")));

        let id = setups
            .start_with(
                &root,
                &shown(&setups, &root),
                &host,
                &hooks(),
                agent.clone(),
            )
            .unwrap();

        let row = host.rows().into_iter().find(|row| row.id == id).unwrap();
        assert_eq!(row.kind, SETUP_TASK_KIND);
        let running = setups.view(&root);
        assert!(!running.offer);
        assert_eq!(running.task_id.as_deref(), Some(id.as_str()));
        let commit = running.plan.clone().unwrap().commit;
        let again = setups.start_with(&root, &commit, &host, &hooks(), agent.clone());
        assert!(again.is_err(), "a second start while one runs");
        let done = until(&setups, &root, |view| {
            view.status == wire::RepoSetupStatus::Done && view.summary.is_some()
        });
        assert_eq!(agent.kinds().len(), 2);
        let summary = done.summary.unwrap();
        assert_eq!(summary.memory.len(), 2, "{summary:#?}");
        assert!(summary
            .memory
            .iter()
            .any(|entry| entry.file == "CLAUDE.md" && entry.rule_key == "no-comments"));
        assert_eq!(summary.rules_key, REPO);
        assert!(summary
            .risk_rules
            .iter()
            .any(|rule| rule.pattern == "docs/**" && rule.tier == "low"));
        assert!(summary.instruction_files.contains(&"CLAUDE.md".to_string()));
        let plan = done.plan.unwrap();
        assert_eq!(plan.agent_calls, 0);
        assert_eq!(plan.github_calls, 0);

        setups.accept(&root);

        let accepted = setups.view(&root);
        assert_eq!(accepted.status, wire::RepoSetupStatus::Current);
        assert!(!accepted.offer);
        assert!(accepted.summary.is_some());
    });
}

#[test]
fn a_changed_instruction_file_on_the_default_branch_offers_a_rerun_naming_it() {
    let fixture = fixture();
    er_store::root::with_process_test_storage_root(&fixture.storage, || {
        let (setups, _moved) = setups();
        let host = watched(&setups);
        let root = root(&fixture);
        setups.check(&root);
        checked(&setups, &root);
        let agent = Arc::new(Agent::new(two_rules("")));
        setups
            .start_with(
                &root,
                &shown(&setups, &root),
                &host,
                &hooks(),
                agent.clone(),
            )
            .unwrap();
        until(&setups, &root, |view| {
            view.status == wire::RepoSetupStatus::Done && view.summary.is_some()
        });
        git(&fixture.repo, &["checkout", "-q", "--", "CLAUDE.md"]);
        write(&fixture.repo, "CLAUDE.md", "new committed rules");
        git(&fixture.repo, &["commit", "-q", "-am", "rules"]);

        let (fresh, _) = self::setups();
        fresh.check(&root);
        let view = checked(&fresh, &root);

        assert_eq!(view.status, wire::RepoSetupStatus::Stale, "{view:#?}");
        assert!(view.offer);
        let plan = view.plan.unwrap();
        assert_eq!(plan.changed, ["CLAUDE.md"]);
        assert_eq!(plan.agent_calls, 2);
    });
}

#[test]
fn a_start_for_a_commit_the_plan_no_longer_holds_is_refused_and_starts_no_task() {
    let fixture = fixture();
    er_store::root::with_process_test_storage_root(&fixture.storage, || {
        let (setups, _moved) = setups();
        let host = watched(&setups);
        let root = root(&fixture);
        setups.check(&root);
        checked(&setups, &root);
        let seen = shown(&setups, &root);
        git(&fixture.repo, &["checkout", "-q", "--", "CLAUDE.md"]);
        write(&fixture.repo, "CLAUDE.md", "pushed after the offer");
        git(&fixture.repo, &["commit", "-q", "-am", "pushed"]);
        setups.recheck(&root);
        checked(&setups, &root);
        assert_ne!(shown(&setups, &root), seen);

        let agent = Arc::new(Agent::new(two_rules("")));
        let refused = setups
            .start_with(&root, &seen, &host, &hooks(), agent.clone())
            .unwrap_err();

        assert!(refused.message.contains("the plan changed"), "{refused:?}");
        assert!(host.rows().is_empty());
        assert!(agent.kinds().is_empty());
        let view = checked(&setups, &root);
        assert!(view.plan.is_some());
        assert!(view.task_id.is_none());
    });
}

#[test]
fn a_run_reads_the_commit_the_offer_showed_not_a_later_push() {
    let fixture = fixture();
    er_store::root::with_process_test_storage_root(&fixture.storage, || {
        let (setups, _moved) = setups();
        let host = watched(&setups);
        let root = root(&fixture);
        setups.check(&root);
        checked(&setups, &root);
        let seen = shown(&setups, &root);
        git(&fixture.repo, &["checkout", "-q", "--", "CLAUDE.md"]);
        write(&fixture.repo, "CLAUDE.md", "pushed after the offer");
        git(&fixture.repo, &["commit", "-q", "-am", "pushed"]);

        let agent = Arc::new(Agent::new(two_rules("")));
        let id = setups
            .start_with(&root, &seen, &host, &hooks(), agent.clone())
            .unwrap();

        let log = host.log(&id);
        let deadline = Instant::now() + Duration::from_secs(30);
        let mut lines = log;
        while !lines
            .iter()
            .any(|line| line.text.contains("setup: reading"))
        {
            assert!(Instant::now() < deadline, "{lines:#?}");
            std::thread::sleep(Duration::from_millis(20));
            lines = host.log(&id);
        }
        let reading = lines
            .iter()
            .find(|line| line.text.contains("setup: reading"))
            .unwrap();
        assert!(reading.text.ends_with(&seen), "{}", reading.text);
        until(&setups, &root, |view| {
            view.status != wire::RepoSetupStatus::Running
        });
    });
}

#[test]
fn a_run_that_fails_at_once_does_not_stay_running_and_can_be_started_again() {
    let fixture = fixture();
    er_store::root::with_process_test_storage_root(&fixture.storage, || {
        let (setups, _moved) = setups();
        let host = watched(&setups);
        let root = root(&fixture);
        setups.check(&root);
        checked(&setups, &root);
        let failing = Arc::new(Agent::new(serde_json::json!([{"bogus": 1}])));

        setups
            .start_with(&root, &shown(&setups, &root), &host, &hooks(), failing)
            .unwrap();
        let failed = until(&setups, &root, |view| {
            view.status == wire::RepoSetupStatus::Failed
        });
        assert!(failed.reason.is_some());

        checked(&setups, &root);
        let agent = Arc::new(Agent::new(two_rules("")));
        let again = setups.start_with(&root, &shown(&setups, &root), &host, &hooks(), agent);
        assert!(again.is_ok(), "{again:?}");
        until(&setups, &root, |view| {
            view.status == wire::RepoSetupStatus::Done
        });
    });
}

#[test]
fn a_desktop_run_is_one_journal_entry_with_step_rows_shown_as_the_last_run() {
    let fixture = fixture();
    er_store::root::with_process_test_storage_root(&fixture.storage, || {
        let (setups, _moved) = setups();
        let host = watched(&setups);
        let root = root(&fixture);
        setups.check(&root);
        let before = checked(&setups, &root);
        assert!(before.last_run.is_none());
        let agent = Arc::new(Agent::new(two_rules("")));
        setups
            .start_with(&root, &shown(&setups, &root), &host, &hooks(), agent)
            .unwrap();
        let done = until(&setups, &root, |view| {
            view.status == wire::RepoSetupStatus::Done && view.last_run.is_some()
        });

        let store = er_store::layout::store();
        let held = crate::activity::tests::entries(&store, OWNER, REPO);
        assert_eq!(held.len(), 1, "{held:#?}");
        let last = done.last_run.unwrap();
        assert_eq!(last.entry_id, held[0].id);
        assert!(last.run_id.starts_with("setup-"));
        assert_eq!(last.result, wire::ActivityResult::Applied);
        let steps: Vec<(&str, Option<&str>, wire::SetupStepResult)> = last
            .steps
            .iter()
            .map(|step| (step.step.as_str(), step.agent.as_deref(), step.result))
            .collect();
        assert_eq!(
            steps,
            [
                ("read_repo", None, wire::SetupStepResult::Done),
                ("extract_map", None, wire::SetupStepResult::Skipped),
                (
                    "digest_instructions",
                    Some("claude"),
                    wire::SetupStepResult::Done
                ),
                (
                    "rank_risk_rules",
                    Some("claude"),
                    wire::SetupStepResult::Done
                ),
                ("read_github_feedback", None, wire::SetupStepResult::Skipped),
                ("write_results", None, wire::SetupStepResult::Done),
            ]
        );
        assert_eq!(last.steps[3].wrote, ["risk_rules"]);
        assert_eq!(last.steps[5].wrote, ["memory", "repo_profile"]);
        assert_eq!(last.wrote, ["memory", "repo_profile", "risk_rules"]);
    });
}

#[test]
fn each_instruction_file_carries_its_status_against_the_last_setup() {
    let fixture = fixture();
    er_store::root::with_process_test_storage_root(&fixture.storage, || {
        let (setups, _moved) = setups();
        let host = watched(&setups);
        let root = root(&fixture);
        setups.check(&root);
        let never = checked(&setups, &root);
        let status = |view: &wire::RepoSetup| -> Vec<(String, wire::RepoSetupInstructionStatus)> {
            view.instructions
                .iter()
                .map(|file| (file.path.clone(), file.status))
                .collect()
        };
        use wire::RepoSetupInstructionStatus as S;
        assert_eq!(
            status(&never),
            [
                ("CLAUDE.md".to_string(), S::Added),
                ("docs/adr/0001-why.md".to_string(), S::Added),
            ]
        );
        let agent = Arc::new(Agent::new(two_rules("")));
        setups
            .start_with(&root, &shown(&setups, &root), &host, &hooks(), agent)
            .unwrap();
        until(&setups, &root, |view| {
            view.status == wire::RepoSetupStatus::Done && view.summary.is_some()
        });
        git(&fixture.repo, &["checkout", "-q", "--", "CLAUDE.md"]);
        write(&fixture.repo, "CLAUDE.md", "new committed rules");
        write(&fixture.repo, "AGENTS.md", "agent rules");
        git(&fixture.repo, &["rm", "-q", "docs/adr/0001-why.md"]);
        git(&fixture.repo, &["add", "-A"]);
        git(&fixture.repo, &["commit", "-q", "-m", "rules"]);

        let (fresh, _) = self::setups();
        fresh.check(&root);
        let stale = checked(&fresh, &root);

        assert_eq!(
            status(&stale),
            [
                ("AGENTS.md".to_string(), S::Added),
                ("CLAUDE.md".to_string(), S::Changed),
                ("docs/adr/0001-why.md".to_string(), S::Removed),
            ]
        );
        assert!(
            stale.last_run.is_some(),
            "a later check still shows the run"
        );
    });
}

fn set_up_then_change_rules(fixture: &Fixture, root: &str) {
    let (setups, _moved) = setups();
    let host = watched(&setups);
    setups.check(root);
    checked(&setups, root);
    let agent = Arc::new(Agent::new(two_rules("")));
    setups
        .start_with(root, &shown(&setups, root), &host, &hooks(), agent)
        .unwrap();
    until(&setups, root, |view| {
        view.status == wire::RepoSetupStatus::Done && view.summary.is_some()
    });
    git(&fixture.repo, &["checkout", "-q", "--", "CLAUDE.md"]);
    write(&fixture.repo, "CLAUDE.md", "new committed rules");
    git(&fixture.repo, &["commit", "-q", "-am", "rules"]);
}

fn setup_suggestions() -> Vec<ActivityEntry> {
    crate::activity::tests::entries(&er_store::layout::store(), OWNER, REPO)
        .into_iter()
        .filter(|entry| entry.change.kind == crate::knowledge::suggest::SETUP_OFFERED)
        .collect()
}

#[test]
fn a_changed_instruction_file_is_suggested_once_from_the_watcher() {
    let fixture = fixture();
    er_store::root::with_process_test_storage_root(&fixture.storage, || {
        let root = root(&fixture);
        set_up_then_change_rules(&fixture, &root);

        let (fresh, _) = self::setups();
        fresh.check(&root);
        assert!(checked(&fresh, &root).offer);
        fresh.recheck(&root);
        checked(&fresh, &root);

        let suggested = setup_suggestions();
        assert_eq!(suggested.len(), 1, "{suggested:#?}");
        assert_eq!(suggested[0].area, ActivityArea::Setup);
        assert_eq!(suggested[0].change.subjects, ["CLAUDE.md"]);
        assert!(matches!(
            &suggested[0].trigger,
            ActivityTrigger::Watcher { reason }
                if reason == crate::knowledge::suggest::INSTRUCTION_FILES
        ));
    });
}

#[test]
fn with_the_instruction_file_toggle_off_a_change_is_not_offered_or_suggested() {
    let fixture = fixture();
    er_store::root::with_process_test_storage_root(&fixture.storage, || {
        let root = root(&fixture);
        set_up_then_change_rules(&fixture, &root);

        let (fresh, _) = self::setups();
        let fresh = fresh.with_suggest(|| RepoSetupConfig {
            suggest_on_instruction_files: false,
            ..RepoSetupConfig::default()
        });
        fresh.check(&root);
        let view = checked(&fresh, &root);

        assert_eq!(view.status, wire::RepoSetupStatus::Stale, "{view:#?}");
        assert!(!view.offer);
        assert!(!fresh.offers(&root));
        assert!(setup_suggestions().is_empty());
    });
}

#[test]
fn with_every_toggle_off_a_repo_never_set_up_is_still_offered() {
    let fixture = fixture();
    er_store::root::with_process_test_storage_root(&fixture.storage, || {
        let root = root(&fixture);
        let (setups, _moved) = setups();
        let setups = setups.with_suggest(|| RepoSetupConfig {
            suggest_on_instruction_files: false,
            suggest_on_out_of_date_docs: false,
            suggest_on_flagged_docs: false,
            ..RepoSetupConfig::default()
        });
        setups.check(&root);
        let view = checked(&setups, &root);
        assert_eq!(view.status, wire::RepoSetupStatus::NeverSetUp);
        assert!(view.offer);
    });
}

fn settings(pct: u32, out_of_date_docs: bool) -> Option<wire::RepoSetupSettings> {
    Some(wire::RepoSetupSettings {
        stale_threshold_pct: pct,
        suggest_on_instruction_files: true,
        suggest_on_out_of_date_docs: out_of_date_docs,
        suggest_on_flagged_docs: true,
        github_feedback_agent_pass: false,
    })
}

#[test]
fn a_settings_change_reaches_the_view_without_a_recheck() {
    let fixture = fixture();
    er_store::root::with_process_test_storage_root(&fixture.storage, || {
        let root = root(&fixture);
        let toggles = Arc::new(Mutex::new(RepoSetupConfig::default()));
        let read = Arc::clone(&toggles);
        let (setups, _moved) = setups();
        let setups = setups.with_suggest(move || *read.lock().unwrap());
        setups.check(&root);
        let view = checked(&setups, &root);
        assert_eq!(view.settings, settings(30, true), "{view:#?}");

        let before = setups.revision();
        *toggles.lock().unwrap() = RepoSetupConfig {
            suggest_on_out_of_date_docs: false,
            ..RepoSetupConfig::default()
        };
        let store = er_store::layout::store();
        crate::knowledge::KnowledgeRepo::new(&store, OWNER, REPO)
            .set_threshold(crate::activity::user("setup_settings_test"), 45)
            .unwrap();
        setups.settings_moved();

        let view = setups.view(&root);
        assert_eq!(view.status, wire::RepoSetupStatus::NeverSetUp);
        assert_eq!(view.settings, settings(45, false));
        assert!(setups.revision() > before);
    });
}

#[test]
fn a_burst_of_head_moves_runs_one_more_check_not_one_each() {
    let fixture = fixture();
    er_store::root::with_process_test_storage_root(&fixture.storage, || {
        let root = root(&fixture);
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let (release, gate) = std::sync::mpsc::channel::<()>();
        let gate = Mutex::new(gate);
        let counted = Arc::clone(&calls);
        let (setups, _moved) = setups();
        let setups = setups.with_suggest(move || {
            if counted.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0 {
                let _ = gate.lock().unwrap().recv();
            }
            RepoSetupConfig::default()
        });
        setups.check(&root);
        let deadline = Instant::now() + Duration::from_secs(30);
        while calls.load(std::sync::atomic::Ordering::SeqCst) == 0 {
            assert!(Instant::now() < deadline, "the first check never started");
            std::thread::sleep(Duration::from_millis(5));
        }
        for _ in 0..5 {
            setups.recheck(&root);
        }
        assert_eq!(setups.view(&root).status, wire::RepoSetupStatus::Checking);
        release.send(()).unwrap();

        let view = checked(&setups, &root);
        assert_eq!(view.status, wire::RepoSetupStatus::NeverSetUp, "{view:#?}");
        assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 2);
    });
}

#[test]
fn a_recheck_keeps_the_last_offer_on_screen_and_refuses_a_start_until_it_settles() {
    let fixture = fixture();
    er_store::root::with_process_test_storage_root(&fixture.storage, || {
        let root = root(&fixture);
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let (release, gate) = std::sync::mpsc::channel::<()>();
        let gate = Mutex::new(gate);
        let counted = Arc::clone(&calls);
        let (setups, _moved) = setups();
        let setups = setups.with_suggest(move || {
            if counted.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 1 {
                let _ = gate.lock().unwrap().recv();
            }
            RepoSetupConfig::default()
        });
        let host = watched(&setups);
        setups.check(&root);
        let offered = checked(&setups, &root);
        assert!(offered.offer, "{offered:#?}");
        let commit = shown(&setups, &root);

        setups.recheck(&root);
        let deadline = Instant::now() + Duration::from_secs(30);
        while calls.load(std::sync::atomic::Ordering::SeqCst) < 2 {
            assert!(Instant::now() < deadline, "the recheck never started");
            std::thread::sleep(Duration::from_millis(5));
        }
        let during = setups.view(&root);
        assert_eq!(
            during.status,
            wire::RepoSetupStatus::NeverSetUp,
            "{during:#?}"
        );
        assert!(during.offer);
        assert_eq!(during.plan, offered.plan);
        let agent = Arc::new(Agent::new(two_rules("")));
        let refused = setups
            .start_with(&root, &commit, &host, &hooks(), agent.clone())
            .unwrap_err();
        assert!(refused.message.contains("still checking"), "{refused:?}");
        assert!(host.rows().is_empty());
        release.send(()).unwrap();

        let after = checked(&setups, &root);
        assert_eq!(
            after.status,
            wire::RepoSetupStatus::NeverSetUp,
            "{after:#?}"
        );
        assert!(setups
            .start_with(&root, &commit, &host, &hooks(), agent)
            .is_ok());
    });
}

#[test]
fn a_check_that_panics_does_not_block_the_next_recheck() {
    let fixture = fixture();
    er_store::root::with_process_test_storage_root(&fixture.storage, || {
        let root = root(&fixture);
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counted = Arc::clone(&calls);
        let (setups, _moved) = setups();
        let setups = setups.with_suggest(move || {
            assert_ne!(
                counted.fetch_add(1, std::sync::atomic::Ordering::SeqCst),
                0,
                "the first check panics"
            );
            RepoSetupConfig::default()
        });
        setups.check(&root);
        let deadline = Instant::now() + Duration::from_secs(30);
        while setups.lock().checking.contains_key(&root) {
            assert!(
                Instant::now() < deadline,
                "the panicked check never released"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 1);
        let failed = setups.view(&root);
        assert_eq!(
            failed.status,
            wire::RepoSetupStatus::Unavailable,
            "{failed:#?}"
        );
        assert!(!failed.offer);

        setups.recheck(&root);
        let view = checked(&setups, &root);
        assert_eq!(view.status, wire::RepoSetupStatus::NeverSetUp, "{view:#?}");
    });
}

#[test]
fn a_recheck_that_panics_drops_the_kept_offer_and_refuses_a_start() {
    let fixture = fixture();
    er_store::root::with_process_test_storage_root(&fixture.storage, || {
        let root = root(&fixture);
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counted = Arc::clone(&calls);
        let (setups, _moved) = setups();
        let setups = setups.with_suggest(move || {
            assert_ne!(
                counted.fetch_add(1, std::sync::atomic::Ordering::SeqCst),
                1,
                "the recheck panics"
            );
            RepoSetupConfig::default()
        });
        let host = watched(&setups);
        setups.check(&root);
        let offered = checked(&setups, &root);
        assert!(offered.offer, "{offered:#?}");
        let commit = shown(&setups, &root);

        setups.recheck(&root);
        let view = checked(&setups, &root);

        assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 2);
        assert_eq!(view.status, wire::RepoSetupStatus::Unavailable, "{view:#?}");
        assert!(!view.offer);
        let agent = Arc::new(Agent::new(two_rules("")));
        assert!(setups
            .start_with(&root, &commit, &host, &hooks(), agent.clone())
            .is_err());
        assert!(host.rows().is_empty());
        assert!(agent.kinds().is_empty());
    });
}

#[test]
fn read_again_runs_as_a_setup_task_and_a_github_failure_shows_its_note() {
    let fixture = fixture();
    er_store::root::with_process_test_storage_root(&fixture.storage, || {
        let (setups, _moved) = setups();
        let host = watched(&setups);
        let root = root(&fixture);
        assert!(setups
            .read_again_with(&root, &host, &hooks(), || None)
            .is_err());
        setups.check(&root);
        checked(&setups, &root);

        let id = setups
            .read_again_with(&root, &host, &hooks(), || None)
            .unwrap();

        let row = host.rows().into_iter().find(|row| row.id == id).unwrap();
        assert_eq!(row.kind, SETUP_TASK_KIND);
        let failed = until(&setups, &root, |view| {
            view.status == wire::RepoSetupStatus::Failed
        });
        assert_eq!(failed.task_id.as_deref(), Some(id.as_str()));
        let reason = failed.reason.unwrap_or_default();
        assert!(reason.contains("GitHub could not be read"), "{reason}");
        assert!(
            crate::activity::tests::entries(&er_store::layout::store(), OWNER, REPO).is_empty()
        );
    });
}
