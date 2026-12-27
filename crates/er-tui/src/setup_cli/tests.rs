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
    }
}

struct Ran {
    out: String,
    err: String,
    code: u8,
    started: bool,
}

fn drive(
    yes: bool,
    tty: bool,
    answer: &str,
    plan: &SetupPlan,
    outcome: Result<SetupOutcome>,
) -> Ran {
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let ran = Cell::new(false);
    let code = execute(
        &SetupArgs { yes },
        plan,
        Io {
            tty,
            input: &mut answer.as_bytes(),
            out: &mut out,
            err: &mut err,
        },
        || {
            ran.set(true);
            outcome
        },
    );
    Ran {
        out: String::from_utf8(out).unwrap(),
        err: String::from_utf8(err).unwrap(),
        code,
        started: ran.get(),
    }
}

fn written() -> SetupOutcome {
    SetupOutcome::Written(SetupWrites {
        entries: 2,
        dropped: 1,
        docs: 3,
        memory: true,
        profile: true,
        before: Box::default(),
    })
}

#[test]
fn yes_is_off_unless_given() {
    assert_eq!(parse(&[]).unwrap(), SetupArgs { yes: false });
    assert_eq!(parse(&["--yes"]).unwrap(), SetupArgs { yes: true });
    assert_eq!(parse(&["-y"]).unwrap(), SetupArgs { yes: true });
    assert!(parse(&["--nope"]).is_err());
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
