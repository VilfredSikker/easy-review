use anyhow::{bail, Result};
use clap::Args;
use er_service::headless::Ports;
use er_service::pr_bot::{self, PostInputs, PrTarget, DEFAULT_BOT_LOGIN, EXIT_ERROR};

#[derive(Args, Debug)]
pub struct ReviewArgs {
    #[arg(long, help = "The pull request to review, in the current repository")]
    pr: u64,
    #[arg(
        long,
        help = "Post the stored review to the pull request; starts no agent"
    )]
    post: bool,
    #[arg(long, help = "Print the result as JSON")]
    json: bool,
    #[arg(
        long,
        help = "The ref the pull request merges into (default: origin/$GITHUB_BASE_REF)"
    )]
    base: Option<String>,
    #[arg(
        long,
        help = "The GitHub repository as owner/name (default: $GITHUB_REPOSITORY, then origin)"
    )]
    repo: Option<String>,
    #[arg(
        long,
        help = "The login whose comments are the bot's own (default: $ER_BOT_LOGIN, then github-actions[bot])"
    )]
    bot_login: Option<String>,
}

fn env(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .filter(|value| !value.trim().is_empty())
}

pub fn run(args: &ReviewArgs) -> u8 {
    match review(args) {
        Ok(code) => code,
        Err(error) => {
            eprintln!("er review: {error:#}");
            EXIT_ERROR
        }
    }
}

fn review(args: &ReviewArgs) -> Result<u8> {
    let ports = Ports::cli();
    let repo = args.repo.clone().or_else(|| env("GITHUB_REPOSITORY"));
    let target = pr_bot::resolve_target(&ports, ".", repo.as_deref(), args.pr)?;
    let listed = if args.post {
        None
    } else {
        Some(start_review(&ports, args, &target)?)
    };
    let stored = pr_bot::read_review(&target, args.post)?;
    let mut report = pr_bot::report(&target, &stored);
    if let Some(listed) = listed {
        report = report.with_proposals(listed);
    }
    if args.post {
        let bot_login = args
            .bot_login
            .clone()
            .or_else(|| env("ER_BOT_LOGIN"))
            .unwrap_or_else(|| DEFAULT_BOT_LOGIN.to_string());
        let posted = pr_bot::post_findings(
            &ports,
            &target,
            PostInputs {
                complete: stored.outcome.complete,
                findings: &stored.findings,
                notes: stored.notes.clone(),
                diff: &stored.diff,
                bot_login: &bot_login,
            },
        )?;
        report.posted = Some(posted);
    }
    if args.json {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        println!("{}", report.text());
    }
    Ok(report.exit_code())
}

fn start_review(ports: &Ports, args: &ReviewArgs, target: &PrTarget) -> Result<pr_bot::Proposals> {
    let base = match args.base.clone() {
        Some(base) => base,
        None => match env("GITHUB_BASE_REF") {
            Some(base) => format!("origin/{base}"),
            None => bail!("pass --base <ref> (the ref the pull request merges into)"),
        },
    };
    let vars = pr_bot::EnvVars::from_process();
    pr_bot::refuse_token_in_ci(&vars)?;
    pr_bot::refuse_stored_credential(ports, &target.repo_root, vars.in_ci())?;
    let (config, load_error) = er_service::config::load_global_config_checked();
    if let Some(error) = load_error {
        bail!("{}", error.banner());
    }
    pr_bot::preflight_agents(&config, &vars)?;
    pr_bot::run_review(ports, &config, target, &base)
}
