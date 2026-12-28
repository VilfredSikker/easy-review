use super::*;
use clap::Parser;
use er_service::setup::SetupRequest;
use std::cell::Cell;

#[derive(Parser)]
struct Wrapper {
    #[command(flatten)]
    args: SetupArgs,
}

fn parse(args: &[&str]) -> Result<SetupArgs, clap::Error> {
    Wrapper::try_parse_from(std::iter::once("setup").chain(args.iter().copied())).map(|w| w.args)
}

fn plan(unchanged: bool) -> SetupPlan {
    SetupPlan {
        request: SetupRequest {
            repo_root: "/repo".into(),
            default_branch: "main".into(),
            owner: "acme".into(),
            repo: "widgets".into(),
            er_dir: "/bucket".into(),
        },
        commit: "0123456789abcdef".into(),
        left_out: Vec::new(),
        instruction_files: vec!["CLAUDE.md".into(), "docs/adr/0001-why.md".into()],
        unchanged,
        first_setup: !unchanged,
    }
}

struct Ran {
    out: String,
    err: String,
    code: u8,
    started: bool,
}

fn args(yes: bool) -> SetupArgs {
    SetupArgs {
        yes,
        github_feedback: false,
        no_github_feedback: false,
        github_feedback_only: false,
    }
}

fn drive(
    yes: bool,
    tty: bool,
    answer: &str,
    plan: &SetupPlan,
    outcome: Result<SetupOutcome>,
) -> Ran {
    drive_with(&args(yes), tty, answer, plan, outcome).0
}

fn drive_with(
    args: &SetupArgs,
    tty: bool,
    answer: &str,
    plan: &SetupPlan,
    outcome: Result<SetupOutcome>,
) -> (Ran, Option<FeedbackChoice>) {
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let ran = Cell::new(None);
    let code = execute(
        args,
        plan,
        &RepoSetupConfig::default(),
        Io {
            tty,
            input: &mut answer.as_bytes(),
            out: &mut out,
            err: &mut err,
        },
        |feedback| {
            ran.set(Some(feedback));
            outcome
        },
    );
    (
        Ran {
            out: String::from_utf8(out).unwrap(),
            err: String::from_utf8(err).unwrap(),
            code,
            started: ran.get().is_some(),
        },
        ran.get(),
    )
}

fn written() -> SetupOutcome {
    SetupOutcome::Written(SetupWrites {
        entries: 2,
        dropped: 1,
        docs: 3,
        memory: true,
        profile: true,
        feedback: 4,
        before: Box::default(),
    })
}

#[test]
fn yes_is_off_unless_given() {
    assert_eq!(parse(&[]).unwrap(), args(false));
    assert_eq!(parse(&["--yes"]).unwrap(), args(true));
    assert_eq!(parse(&["-y"]).unwrap(), args(true));
    assert!(parse(&["--nope"]).is_err());
}

#[test]
fn the_github_feedback_flags_choose_the_step_and_refuse_each_other() {
    let choice = |flags: &[&str], unchanged: bool| parse(flags).unwrap().feedback(unchanged);
    assert_eq!(choice(&[], false), FeedbackChoice::Config);
    assert_eq!(choice(&["--github-feedback"], false), FeedbackChoice::On);
    assert_eq!(choice(&["--github-feedback"], true), FeedbackChoice::Only);
    assert_eq!(
        choice(&["--no-github-feedback"], false),
        FeedbackChoice::Off
    );
    assert_eq!(
        choice(&["--github-feedback-only"], false),
        FeedbackChoice::Only
    );
    for clash in [
        ["--github-feedback", "--no-github-feedback"],
        ["--github-feedback", "--github-feedback-only"],
        ["--no-github-feedback", "--github-feedback-only"],
    ] {
        assert!(parse(&clash).is_err(), "{clash:?}");
    }
}

#[test]
fn a_first_setup_names_the_github_reads_and_no_github_feedback_drops_them() {
    let ran = drive(true, false, "", &plan(false), Ok(written()));
    assert!(
        ran.out.contains(
            "Reads GitHub feedback from up to 100 closed pull requests: about 111 GraphQL points"
        ),
        "{}",
        ran.out
    );
    assert!(ran.out.contains("4 from GitHub feedback"), "{}", ran.out);
    let mut off = args(true);
    off.no_github_feedback = true;
    let (ran, choice) = drive_with(&off, false, "", &plan(false), Ok(written()));
    assert!(!ran.out.contains("GraphQL"), "{}", ran.out);
    assert_eq!(choice, Some(FeedbackChoice::Off));
}

#[test]
fn github_feedback_only_runs_on_an_unchanged_plan_with_no_agent() {
    let mut only = args(true);
    only.github_feedback_only = true;
    let (ran, choice) = drive_with(&only, false, "", &plan(true), Ok(SetupOutcome::Unchanged));
    assert_eq!(choice, Some(FeedbackChoice::Only));
    assert_eq!(ran.code, EXIT_OK);
    assert!(
        ran.out.contains("Runs only the GitHub feedback step"),
        "{}",
        ran.out
    );
    assert!(ran.out.contains("about 111 GraphQL points"), "{}", ran.out);
    assert!(!ran.out.contains("agent call"), "{}", ran.out);
}

#[test]
fn no_terminal_and_no_yes_refuses_without_running() {
    let ran = drive(false, false, "y\n", &plan(false), Ok(written()));
    assert_eq!(ran.code, EXIT_NOT_RUN);
    assert!(!ran.started);
    assert!(ran.err.contains("pass --yes"), "{}", ran.err);
}

#[test]
fn yes_runs_without_asking_and_without_a_terminal() {
    let ran = drive(true, false, "", &plan(false), Ok(written()));
    assert_eq!(ran.code, EXIT_OK);
    assert!(ran.started);
    assert!(!ran.out.contains("[y/N]"));
    assert!(ran.out.contains("CLAUDE.md"), "{}", ran.out);
    assert!(ran.out.contains("Spends 2 agent call(s)"), "{}", ran.out);
    assert!(ran.out.contains("Written: 2 memory entries"), "{}", ran.out);
    assert!(ran.out.contains("3 knowledge docs"), "{}", ran.out);
}

#[test]
fn a_terminal_asks_and_runs_on_yes() {
    let ran = drive(false, true, "y\n", &plan(false), Ok(written()));
    assert!(ran.err.contains("[y/N]"));
    assert!(!ran.out.contains("[y/N]"));
    assert!(ran.started);
    assert_eq!(ran.code, EXIT_OK);
}

#[test]
fn a_terminal_that_declines_runs_nothing() {
    for answer in ["n\n", "\n", ""] {
        let ran = drive(false, true, answer, &plan(false), Ok(written()));
        assert!(!ran.started, "{answer:?}");
        assert_eq!(ran.code, EXIT_NOT_RUN);
    }
}

#[test]
fn unchanged_says_nothing_was_written_asks_nothing_and_runs_no_agent() {
    let ran = drive(false, false, "", &plan(true), Ok(SetupOutcome::Unchanged));
    assert_eq!(ran.code, EXIT_OK);
    assert!(!ran.started);
    assert!(ran.out.contains("no agent runs"), "{}", ran.out);
    assert!(
        ran.out
            .contains("Unchanged: nothing changed since the last setup, so nothing was written."),
        "{}",
        ran.out
    );
}

#[test]
fn files_over_the_cap_are_named_instead_of_reported_as_none() {
    let mut plan = plan(false);
    plan.instruction_files.clear();
    plan.left_out = vec!["docs/adr/0009-huge.md".into()];
    let ran = drive(true, false, "", &plan, Ok(written()));
    assert!(ran.out.contains("docs/adr/0009-huge.md"), "{}", ran.out);
    assert!(!ran.out.contains("none found"), "{}", ran.out);
}

#[test]
fn a_failed_run_exits_nonzero_and_names_the_error() {
    let ran = drive(
        true,
        false,
        "",
        &plan(false),
        Err(anyhow::anyhow!("setup: boom")),
    );
    assert_eq!(ran.code, EXIT_FAILED);
    assert!(ran.err.contains("setup: boom"), "{}", ran.err);
}
