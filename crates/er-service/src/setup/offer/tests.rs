use super::*;
use crate::setup::tests::{
    claude_config, fixture, git, ports, two_rules, write, Agent, Fixture, REPO,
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
    });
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

fn checked(setups: &RepoSetups, root: &str) -> wire::RepoSetup {
    until(setups, root, |view| {
        view.status != wire::RepoSetupStatus::Checking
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

        setups.dismiss(&root);
        let revision = setups.revision();
        setups.check(&root);

        let view = setups.view(&root);
        assert!(!view.offer);
        assert_eq!(view.status, wire::RepoSetupStatus::NeverSetUp);
        assert_eq!(setups.revision(), revision, "a second open re-checked");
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
            .start(&root, &TaskHost::default(), &hooks())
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
            .start_with(&root, &host, &hooks(), agent.clone())
            .unwrap();

        let row = host.rows().into_iter().find(|row| row.id == id).unwrap();
        assert_eq!(row.kind, SETUP_TASK_KIND);
        let running = setups.view(&root);
        assert!(!running.offer);
        assert_eq!(running.task_id.as_deref(), Some(id.as_str()));
        let again = setups.start_with(&root, &host, &hooks(), agent.clone());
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
        assert_eq!(done.plan.unwrap().agent_calls, 0);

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
            .start_with(&root, &host, &hooks(), agent.clone())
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
