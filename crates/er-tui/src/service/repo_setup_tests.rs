use er_service::test_support::{er_github, er_store};
use std::sync::Arc;

use crossterm::event::KeyCode;
use er_github::ports::Ports;
use er_protocol::{
    RepoSetup, RepoSetupMemory, RepoSetupPlan, RepoSetupRiskRule, RepoSetupStatus,
    RepoSetupSummary, TaskLogLine,
};

use super::repo_setup::{self, SetupPanel, SetupStep};
use super::shell::Shell;
use super::tests::{git, key, loaded, path_of, plan_on, rows, settle, shell_frame, shell_on};
use super::threads_tests::args;
use super::tui_view::Overlay;
use crate::input::keys::OverlayAction;
use crate::screen::view::SetupPane;
use crate::ui::highlight::Highlighter;

fn github_ports() -> Ports {
    let github = er_github::FakeGitHub::default()
        .with_ensure_installed(Ok(()))
        .with_get_repo_info(Ok(("acme".into(), "widgets".into())));
    Ports {
        git: Ports::cli().git,
        github: Arc::new(github),
    }
}

fn repo() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let root = dir.path();
    git(root, &["init", "-q", "-b", "main"]);
    std::fs::write(root.join("CLAUDE.md"), "Flag new comments.\n")
        .unwrap_or_else(|e| panic!("{e}"));
    std::fs::write(root.join("lib.rs"), "fn a() {}\n").unwrap_or_else(|e| panic!("{e}"));
    git(root, &["add", "."]);
    git(root, &["commit", "-q", "-m", "base"]);
    git(root, &["checkout", "-q", "-b", "feature"]);
    std::fs::write(root.join("lib.rs"), "fn b() {}\n").unwrap_or_else(|e| panic!("{e}"));
    git(root, &["commit", "-q", "-am", "change"]);
    dir
}

fn open_on(repo: &tempfile::TempDir, storage: &std::path::Path) -> Shell {
    let ports = github_ports();
    let start = plan_on(&args(vec![path_of(repo)]), &ports);
    let mut shell = shell_on(ports, &start, storage);
    shell.offers_setup = true;
    settle(&mut shell, loaded);
    shell
}

fn panel(shell: &Shell) -> Option<&SetupPanel> {
    match shell.view().overlay.as_ref() {
        Some(Overlay::Setup(panel)) => Some(panel),
        _ => None,
    }
}

fn offered(shell: &Shell) -> bool {
    panel(shell).is_some_and(|panel| panel.pane() == SetupPane::Offer)
}

fn screen(shell: &mut Shell) -> String {
    rows(&shell_frame(shell, &mut Highlighter::new())).join("\n")
}

#[test]
fn a_repo_never_set_up_offers_setup_once_naming_its_cost_and_starts_nothing() {
    let repo = repo();
    let storage = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    er_store::root::with_process_test_storage_root(storage.path(), || {
        let mut shell = open_on(&repo, storage.path());
        settle(&mut shell, offered);

        let drawn = screen(&mut shell);
        assert!(drawn.contains("REPO SETUP"), "{drawn}");
        assert!(drawn.contains("acme/widgets"), "{drawn}");
        assert!(drawn.contains("1 instruction file at main@"), "{drawn}");
        assert!(drawn.contains("agent call"), "{drawn}");
        assert!(drawn.contains("s run setup"), "{drawn}");
        assert!(!drawn.contains("Enter run setup"), "{drawn}");
        assert!(drawn.contains("not now"), "{drawn}");
        assert!(shell.host().tasks().rows().is_empty());

        shell.handle_key(key(KeyCode::Enter));
        for _ in 0..5 {
            shell.tick(std::time::Instant::now());
        }
        assert!(
            offered(&shell),
            "Enter on an offer that opened by itself left it"
        );
        assert!(
            shell.host().tasks().rows().is_empty(),
            "Enter started setup"
        );

        shell.handle_key(key(KeyCode::Esc));
        assert!(panel(&shell).is_none());
        let root = path_of(&repo);
        assert!(!shell.host().repo_setups().view(&root).offer);
        for _ in 0..20 {
            shell.tick(std::time::Instant::now());
        }
        assert!(panel(&shell).is_none(), "a dismissed offer came back");
        assert!(shell.host().tasks().rows().is_empty());
    });
}

#[test]
fn the_ai_hub_has_a_repo_setup_row_that_opens_the_panel() {
    let repo = repo();
    let storage = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    er_store::root::with_process_test_storage_root(storage.path(), || {
        let mut shell = open_on(&repo, storage.path());
        settle(&mut shell, offered);
        shell.handle_key(key(KeyCode::Esc));

        shell.handle_key(key(KeyCode::Char('a')));
        let Some(Overlay::Picker(picker)) = shell.view_mut().overlay.as_mut() else {
            panic!("no AI hub");
        };
        let at = picker.rows.iter().position(|row| row.label == "Repo setup");
        let at = at.unwrap_or_else(|| panic!("no Repo setup row"));
        let row = &picker.rows[at];
        assert!(row.enabled);
        assert!(
            row.description.starts_with("Not set up · ") && row.description.contains("agent call"),
            "{}",
            row.description
        );
        picker.selected = at;
        shell.handle_key(key(KeyCode::Enter));

        settle(&mut shell, offered);
        let opened = panel(&shell).unwrap_or_else(|| panic!("the row opened no panel"));
        assert!(!opened.auto);
        assert!(!opened.setup.offer);
        let drawn = screen(&mut shell);
        assert!(drawn.contains("Enter run setup"), "{drawn}");
        shell.handle_key(key(KeyCode::Char('q')));
        assert!(panel(&shell).is_none());
        assert!(shell.host().tasks().rows().is_empty());
    });
}

#[test]
fn a_repo_with_no_github_repository_shows_a_plain_reason_and_offers_nothing() {
    let repo = repo();
    let storage = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    er_store::root::with_process_test_storage_root(storage.path(), || {
        let mut shell = super::tests::shell(&args(vec![path_of(&repo)]), storage.path());
        settle(&mut shell, loaded);
        let root = path_of(&repo);
        settle(&mut shell, |shell| {
            shell.host().repo_setups().view(&root).status == RepoSetupStatus::Unavailable
        });
        assert!(panel(&shell).is_none());

        shell.handle_key(key(KeyCode::Char('a')));
        let Some(Overlay::Picker(picker)) = shell.view().overlay.as_ref() else {
            panic!("no AI hub");
        };
        let row = picker.rows.iter().find(|row| row.label == "Repo setup");
        let row = row.unwrap_or_else(|| panic!("no Repo setup row"));
        assert!(row.enabled);
        assert!(
            row.description.starts_with("Not available: "),
            "{}",
            row.description
        );
        let view = shell.host().repo_setups().view(&root);
        let (reason, detail) = (
            view.reason.unwrap_or_default(),
            view.detail.unwrap_or_default(),
        );
        assert!(row.description.ends_with(&reason), "{}", row.description);
        assert!(
            detail.len() > reason.len(),
            "{detail:?} adds nothing to {reason:?}"
        );
    });
}

fn plan(unchanged: bool) -> RepoSetupPlan {
    RepoSetupPlan {
        repo: "acme/widgets".into(),
        default_branch: "main".into(),
        commit: "0123456789ab".into(),
        agent_calls: if unchanged { 0 } else { 2 },
        instruction_files: vec!["CLAUDE.md".into()],
        unchanged,
        ..RepoSetupPlan::default()
    }
}

fn summary() -> RepoSetupSummary {
    RepoSetupSummary {
        languages: vec!["Rust".into()],
        build_commands: vec!["cargo build".into()],
        test_commands: vec!["cargo test".into()],
        instruction_files: vec!["CLAUDE.md".into()],
        memory: vec![RepoSetupMemory {
            file: "CLAUDE.md".into(),
            rule_key: "no-comments".into(),
            text: "Flag new comments.".into(),
            enabled: true,
        }],
        rules_key: "widgets".into(),
        risk_default: Some("ai".into()),
        risk_rules: vec![RepoSetupRiskRule {
            pattern: "docs/**".into(),
            tier: "low".into(),
            label: Some("Docs".into()),
        }],
        ..RepoSetupSummary::default()
    }
}

fn setup(status: RepoSetupStatus) -> RepoSetup {
    RepoSetup {
        root: "/r".into(),
        status,
        plan: Some(plan(status != RepoSetupStatus::NeverSetUp)),
        offer: status == RepoSetupStatus::NeverSetUp,
        ..RepoSetup::default()
    }
}

#[test]
fn the_panel_shows_progress_then_the_result_to_accept() {
    let mut running = SetupPanel::new(
        RepoSetup {
            task_id: Some("setup:1".into()),
            ..setup(RepoSetupStatus::Running)
        },
        false,
    );
    let log: Vec<TaskLogLine> = ["setup: reading main", "raw", "setup: setup-digest started"]
        .into_iter()
        .enumerate()
        .map(|(at, text)| TaskLogLine {
            command_name: "setup".into(),
            source: if at == 1 { "stdout" } else { "status" }.into(),
            text: text.into(),
        })
        .collect();
    running.refresh(running.setup.clone(), &log);
    assert_eq!(running.pane(), SetupPane::Progress);
    assert_eq!(
        running.progress,
        ["setup: reading main", "setup: setup-digest started"]
    );
    assert_eq!(
        repo_setup::key(&mut running, OverlayAction::SelectRow),
        SetupStep::Close
    );

    let done = RepoSetup {
        task_id: Some("setup:1".into()),
        summary: Some(summary()),
        ..setup(RepoSetupStatus::Done)
    };
    running.refresh(done, &[]);
    assert_eq!(running.pane(), SetupPane::Summary);
    assert_eq!(
        repo_setup::key(&mut running, OverlayAction::SelectRow),
        SetupStep::Accept
    );
    assert_eq!(
        repo_setup::key(&mut running, OverlayAction::SecondaryRow),
        SetupStep::Stay
    );
    assert_eq!(
        repo_setup::key(&mut running, OverlayAction::Close),
        SetupStep::Close
    );

    let mut asked = SetupPanel::new(setup(RepoSetupStatus::NeverSetUp), true);
    assert_eq!(
        repo_setup::key(&mut asked, OverlayAction::SelectRow),
        SetupStep::Stay
    );
    assert_eq!(
        repo_setup::key(&mut asked, OverlayAction::StartSetup),
        SetupStep::Start
    );

    let mut offer = SetupPanel::new(setup(RepoSetupStatus::NeverSetUp), false);
    assert_eq!(
        repo_setup::key(&mut offer, OverlayAction::SelectRow),
        SetupStep::Start
    );
    assert_eq!(
        repo_setup::key(&mut offer, OverlayAction::Close),
        SetupStep::Later
    );

    let mut checking = SetupPanel::new(
        RepoSetup {
            plan: None,
            ..setup(RepoSetupStatus::Checking)
        },
        false,
    );
    assert_eq!(
        repo_setup::key(&mut checking, OverlayAction::StartSetup),
        SetupStep::Stay
    );
    assert_eq!(
        repo_setup::key(&mut checking, OverlayAction::SelectRow),
        SetupStep::Stay
    );
}

#[test]
fn the_result_draws_the_profile_memory_and_risk_rules_read_only() {
    let done = RepoSetup {
        summary: Some(summary()),
        ..setup(RepoSetupStatus::Done)
    };
    let drawn = crate::ui::setup_lines(&done, SetupPane::Summary, &[], false);
    for wanted in [
        "REPO SETUP · RESULT",
        "Languages  Rust",
        "cargo build",
        "Memory 1 from 1 files · read-only",
        "Flag new comments.  CLAUDE.md",
        "Risk rules 1 for widgets · default ai · read-only",
        "low  docs/**  Docs",
        "Enter accept",
    ] {
        assert!(drawn.contains(wanted), "{wanted:?} not in\n{drawn}");
    }
    assert!(!drawn.contains("run again"), "{drawn}");
}
