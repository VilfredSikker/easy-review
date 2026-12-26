use anyhow::Result;
use clap::Args;
use er_service::front_end::Ports;
use er_service::setup::{self, SetupOutcome, SetupPlan, SetupWrites};
use std::io::{BufRead, IsTerminal, Write};

pub const EXIT_OK: u8 = 0;
pub const EXIT_FAILED: u8 = 2;
pub const EXIT_NOT_RUN: u8 = 1;

pub const EXIT_HELP: &str = "Exit codes:\n  0  setup wrote its results, or found nothing changed and wrote nothing\n  1  setup was not run: it was declined, or there is no terminal to ask on and --yes was not given\n  2  setup failed";

#[derive(Args, Debug, PartialEq, Eq)]
pub struct SetupArgs {
    #[arg(
        short = 'y',
        long,
        help = "Run without asking; required where there is no terminal"
    )]
    pub yes: bool,
}

pub struct Io<'a> {
    pub tty: bool,
    pub input: &'a mut dyn BufRead,
    pub out: &'a mut dyn Write,
    pub err: &'a mut dyn Write,
}

pub fn run(args: &SetupArgs) -> u8 {
    let ports = Ports::cli();
    let plan = match setup::plan(&ports, ".") {
        Ok(plan) => plan,
        Err(error) => {
            eprintln!("er setup: {error:#}");
            return EXIT_FAILED;
        }
    };
    let stdin = std::io::stdin();
    let tty = stdin.is_terminal();
    execute(
        args,
        &plan,
        Io {
            tty,
            input: &mut stdin.lock(),
            out: &mut std::io::stdout(),
            err: &mut std::io::stderr(),
        },
        || {
            setup::run_headless(&ports, &plan, &|line| {
                let _ = writeln!(std::io::stderr(), "{line}");
            })
        },
    )
}

pub fn execute(
    args: &SetupArgs,
    plan: &SetupPlan,
    io: Io<'_>,
    run: impl FnOnce() -> Result<SetupOutcome>,
) -> u8 {
    let Io {
        tty,
        input,
        out,
        err,
    } = io;
    let _ = out.write_all(describe(plan).as_bytes());
    if plan.unchanged {
        let _ = writeln!(out, "{}", report(&SetupOutcome::Unchanged));
        return EXIT_OK;
    }
    if !args.yes {
        if !tty {
            let _ = writeln!(
                err,
                "er setup: refusing to run without a terminal to confirm on; pass --yes to run it"
            );
            return EXIT_NOT_RUN;
        }
        let _ = write!(err, "Run setup? [y/N] ");
        let _ = err.flush();
        let mut answer = String::new();
        if input.read_line(&mut answer).is_err() || !confirmed(&answer) {
            let _ = writeln!(err, "Cancelled; nothing was run.");
            return EXIT_NOT_RUN;
        }
    }
    match run() {
        Ok(outcome) => {
            let _ = writeln!(out, "{}", report(&outcome));
            EXIT_OK
        }
        Err(error) => {
            let _ = writeln!(err, "er setup: {error:#}");
            EXIT_FAILED
        }
    }
}

fn confirmed(answer: &str) -> bool {
    matches!(answer.trim().to_ascii_lowercase().as_str(), "y" | "yes")
}

fn describe(plan: &SetupPlan) -> String {
    let request = &plan.request;
    let commit = plan.commit.get(..12).unwrap_or(&plan.commit);
    let mut text = format!(
        "Repo setup for {}/{} at {} ({commit})\n",
        request.owner, request.repo, request.default_branch
    );
    if plan.instruction_files.is_empty() {
        text.push_str("No instruction files are read.\n");
    } else {
        text.push_str(&format!(
            "Reads {} instruction file(s) at the default branch, not the working tree:\n",
            plan.instruction_files.len()
        ));
        for path in &plan.instruction_files {
            text.push_str(&format!("  {path}\n"));
        }
    }
    if !plan.left_out.is_empty() {
        text.push_str("Left out, over the size cap for the digest:\n");
        for path in &plan.left_out {
            text.push_str(&format!("  {path}\n"));
        }
    }
    if plan.unchanged {
        text.push_str(
            "Nothing changed since the last setup: no agent runs and nothing is written.\n",
        );
    } else {
        text.push_str(&format!(
            "Spends {} agent call(s) and writes the repo profile, risk rules and memory entries.\n",
            plan.agent_calls()
        ));
    }
    text
}

fn report(outcome: &SetupOutcome) -> String {
    match outcome {
        SetupOutcome::Unchanged => {
            "Unchanged: nothing changed since the last setup, so nothing was written.".to_string()
        }
        SetupOutcome::Written(SetupWrites {
            entries,
            dropped,
            docs,
            memory,
            profile,
            ..
        }) => format!(
            "Written: {entries} memory entries ({dropped} dropped), {docs} knowledge docs; memory {}, profile {}.",
            if *memory { "written" } else { "unchanged" },
            if *profile { "written" } else { "unchanged" },
        ),
    }
}

#[cfg(test)]
mod tests;
