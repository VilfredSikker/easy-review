mod dir_browse;
#[cfg(test)]
mod golden;
mod help;
mod input;
mod os_launch;
mod panics;
mod quit;
mod release_install;
mod review_cli;
mod screen;
mod service;
mod setup_cli;
mod ui;
mod update;

use anyhow::Result;
use clap::{Parser, Subcommand};
use crossterm::{
    cursor::Show,
    execute,
    terminal::{disable_raw_mode, LeaveAlternateScreen},
};
use er_service::front_end::{github, uninstall};
use std::io::{self, Write};

#[derive(Parser)]
#[command(name = "er", version, about)]
struct Cli {
    #[command(subcommand)]
    command: Option<Commands>,

    #[arg(help = "Repository paths to open (defaults to current directory)")]
    paths: Vec<String>,

    #[arg(long, help = "Open a specific PR by number (from the current repo)")]
    pr: Option<u64>,

    #[arg(
        long,
        help = "Pre-apply a file filter expression (e.g. '+*.rs,-*.lock')"
    )]
    filter: Option<String>,

    #[arg(long, help = "Review a PR from any directory without a local clone")]
    remote: bool,

    #[arg(
        long,
        help = "Override the base branch to diff against (useful for stacked branches)"
    )]
    target: Option<String>,
}

#[derive(Subcommand)]
enum Commands {
    #[command(
        about = "Remove Easy Review config, review data, and installed apps from this machine"
    )]
    Uninstall {
        #[arg(short = 'y', long, help = "Skip the confirmation prompt")]
        yes: bool,
        #[arg(long, help = "Print what would be removed without deleting anything")]
        dry_run: bool,
        #[arg(long, help = "Keep managed review storage (`…/easy-review`)")]
        keep_data: bool,
        #[arg(
            long,
            help = "Keep `config.toml` and `agents.toml` (backups included), and `~/.config/er`"
        )]
        keep_config: bool,
        #[arg(long, help = "Keep the `er` binary and desktop app bundle")]
        keep_apps: bool,
    },
    #[command(about = "Download and install the latest release in place of this binary")]
    Update,
    #[command(
        about = "Read this repository's instruction files into its profile, risk rules and memory (exit 0 done or unchanged, 1 not run, 2 failed)",
        after_help = setup_cli::EXIT_HELP
    )]
    Setup(setup_cli::SetupArgs),
    #[command(
        about = "Review a pull request headlessly, or post its stored review (exit 0 clean, 1 Important findings, 2 error)"
    )]
    Review(review_cli::ReviewArgs),
}

// ADR 0188
fn install_panic_hook() {
    let default_hook = std::panic::take_hook();
    let ui = std::thread::current().id();
    std::panic::set_hook(Box::new(move |info| {
        match panics::verdict(ui, panics::is_screen_up()) {
            panics::Verdict::Caught => {}
            panics::Verdict::LeaveScreen => {
                leave_the_screen();
                default_hook(info);
                panics::print_recorded();
            }
            panics::Verdict::Record => panics::record(info.to_string()),
            panics::Verdict::Print => default_hook(info),
        }
    }));
}

fn leave_the_screen() {
    let _ = disable_raw_mode();
    let _ = execute!(io::stdout(), LeaveAlternateScreen, Show);
}

fn run_uninstall(yes: bool, dry_run: bool, opts: uninstall::UninstallOptions) -> Result<()> {
    let plan = uninstall::plan(&opts);
    let existing = uninstall::existing_targets(&opts);

    println!("Easy Review uninstall");
    println!();
    if plan.is_empty() {
        println!("Nothing selected to remove.");
        return Ok(());
    }

    for t in &plan {
        let mark = if t.exists { "•" } else { "·" };
        let status = if t.exists { "" } else { " (not present)" };
        println!("  {mark} {}{status}", t.description());
    }
    println!();

    if existing.is_empty() {
        println!("Nothing installed to remove.");
        return Ok(());
    }

    if dry_run {
        println!("Dry run — no changes made.");
        return Ok(());
    }

    if !yes {
        print!("Type uninstall to confirm: ");
        io::stdout().flush()?;
        let mut line = String::new();
        io::stdin().read_line(&mut line)?;
        if line.trim() != "uninstall" {
            println!("Cancelled.");
            return Ok(());
        }
    }

    let report = uninstall::execute(&existing);
    if !report.deferred.is_empty() {
        uninstall::schedule_deferred_removal(&report.deferred)
            .map_err(|e| anyhow::anyhow!("Could not schedule removal of in-use paths: {e}"))?;
    }
    for line in report.summary_lines() {
        println!("{line}");
    }

    if !report.deferred.is_empty() {
        println!();
        println!("Some paths are in use by this process and will be removed after it exits.");
    }

    if !report.is_success() {
        anyhow::bail!("Uninstall completed with errors");
    }

    println!();
    println!("Done. Easy Review data and apps have been removed.");
    Ok(())
}

fn main() -> Result<()> {
    er_service::front_end::init_cli_path();
    install_panic_hook();
    if cfg!(debug_assertions) {
        er_service::front_end::store_audit(er_service::front_end::FrontEnd::Tui);
    }
    let cli = Cli::parse();

    if let Some(Commands::Uninstall {
        yes,
        dry_run,
        keep_data,
        keep_config,
        keep_apps,
    }) = cli.command
    {
        let opts = uninstall::UninstallOptions {
            remove_config: !keep_config,
            remove_data: !keep_data,
            remove_cache: true,
            remove_binaries: !keep_apps,
            remove_desktop_app: !keep_apps,
        };
        return run_uninstall(yes, dry_run, opts);
    }
    if let Some(Commands::Setup(args)) = &cli.command {
        quit::headless(|| setup_cli::run(args));
    }
    if matches!(cli.command, Some(Commands::Update)) {
        return update::run();
    }
    if let Some(Commands::Review(args)) = &cli.command {
        quit::headless(|| review_cli::run(args));
    }

    if cli.pr.is_some() && cli.paths.iter().any(|p| github::is_github_pr_url(p)) {
        anyhow::bail!("Cannot use --pr together with a PR URL argument");
    }

    if cli.remote {
        if cli.pr.is_some() {
            anyhow::bail!("Cannot use --remote together with --pr");
        }
        if !cli.paths.iter().any(|p| github::is_github_pr_url(p)) {
            anyhow::bail!("--remote requires a GitHub PR URL argument");
        }
    }

    if cli.target.is_some() {
        if cli.pr.is_some() {
            anyhow::bail!("Cannot use --target together with --pr");
        }
        if cli.remote {
            anyhow::bail!("Cannot use --target together with --remote");
        }
        if cli.paths.iter().any(|p| github::is_github_pr_url(p)) {
            anyhow::bail!("Cannot use --target together with a PR URL argument");
        }
    }

    let args = service::Args {
        paths: cli.paths,
        pr: cli.pr,
        filter: cli.filter,
        remote: cli.remote,
        target: cli.target,
    };
    let _stop = quit::with_the_screen();
    service::run(&args, update::spawn_background_check())
}

#[cfg(test)]
mod tests {
    use super::*;
    use panics::{verdict, Verdict};

    #[test]
    fn a_caught_planning_panic_leaves_the_screen_alone() {
        let ui = std::thread::current().id();
        assert_eq!(verdict(ui, true), Verdict::LeaveScreen);
        let on_worker = er_service::test_support::on_planning_worker(move || verdict(ui, true));
        assert_eq!(
            on_worker,
            Ok(Verdict::Caught),
            "the hook would leave the screen"
        );
        let here = er_service::test_support::while_planning(|| verdict(ui, true));
        assert_eq!(here, Verdict::LeaveScreen, "a panic here while a plan runs");
    }

    #[test]
    fn a_panic_on_another_thread_leaves_the_screen_alone() {
        let ui = std::thread::current().id();
        let elsewhere = std::thread::spawn(move || (verdict(ui, true), verdict(ui, false)));
        let (drawing, headless) = elsewhere.join().expect("the thread answers");
        assert_eq!(drawing, Verdict::Record);
        assert_eq!(headless, Verdict::Print);
    }
}
