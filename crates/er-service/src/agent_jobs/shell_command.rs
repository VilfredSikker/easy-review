use super::agent_prompt::{record_submitted_tab_job, AgentPromptRun, BACKGROUND_PROGRESS_CAPACITY};
use anyhow::{Context, Result};
use er_agent::agent_log::{log_job_progress, AgentLogEntry, AgentLogSource};
use er_agent::job::{JobError, JobProgress, JobRun, JobRunner, JobSpec, OutputContract};
use er_agent::provider::ProviderSpec;

pub struct ShellCommandRequest<'a> {
    pub name: &'a str,
    pub shell_cmd: &'a str,
    pub repo_root: String,
    pub base_branch: &'a str,
    pub branch: &'a str,
    pub er_dir: String,
    pub config: &'a er_core::config::ErConfig,
    pub log_tx: std::sync::mpsc::Sender<AgentLogEntry>,
}

// ADR 0092
const PLACEHOLDERS: [(&str, u8); 4] = [
    ("{base}", 1),
    ("{branch}", 2),
    ("{repo}", 3),
    ("{output}", 4),
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Quoting {
    Bare,
    Single,
    Double,
}

fn parameter_in(quoting: Quoting, position: u8) -> String {
    match quoting {
        Quoting::Bare => format!("\"${position}\""),
        Quoting::Double => format!("${{{position}}}"),
        Quoting::Single => format!("'\"${position}\"'"),
    }
}

pub fn substitute(shell_cmd: &str) -> String {
    let mut script = String::with_capacity(shell_cmd.len());
    let mut quoting = Quoting::Bare;
    let mut rest = shell_cmd;
    while !rest.is_empty() {
        let placeholder = PLACEHOLDERS
            .iter()
            .find_map(|(name, position)| rest.strip_prefix(name).map(|tail| (tail, *position)));
        if let Some((tail, position)) = placeholder {
            script.push_str(&parameter_in(quoting, position));
            rest = tail;
            continue;
        }
        let mut chars = rest.chars();
        let Some(next) = chars.next() else {
            break;
        };
        script.push(next);
        match (quoting, next) {
            (Quoting::Bare, '\'') => quoting = Quoting::Single,
            (Quoting::Single, '\'') | (Quoting::Double, '"') => quoting = Quoting::Bare,
            (Quoting::Bare, '"') => quoting = Quoting::Double,
            (Quoting::Bare | Quoting::Double, '\\') => script.extend(chars.next()),
            _ => {}
        }
        rest = chars.as_str();
    }
    script
}

fn placeholder_values(base: &str, branch: &str, repo: &str, er_dir: &str) -> [String; 4] {
    [
        base.to_string(),
        branch.to_string(),
        repo.to_string(),
        format!("{er_dir}/summary.md"),
    ]
}

fn shell_provider(
    script: String,
    values: [String; 4],
    timeout: std::time::Duration,
) -> ProviderSpec {
    let mut args = vec!["-c".to_string(), script, "er".to_string()];
    args.extend(values);
    ProviderSpec::new(
        "sh",
        args,
        er_agent::agent_runtime::OutputProtocol::Plain,
        timeout,
    )
    .inheriting_github_token()
}

pub fn launch_shell_command(request: ShellCommandRequest<'_>) -> Result<AgentPromptRun> {
    let ShellCommandRequest {
        name,
        shell_cmd,
        repo_root,
        base_branch,
        branch,
        er_dir,
        config,
        log_tx,
    } = request;
    let cmd = substitute(shell_cmd);
    let values = placeholder_values(base_branch, branch, &repo_root, &er_dir);
    std::fs::create_dir_all(&er_dir).with_context(|| format!("create {er_dir}"))?;

    let name_owned: std::sync::Arc<str> = std::sync::Arc::from(name);
    let _ = log_tx.send(AgentLogEntry {
        timestamp: std::time::Instant::now(),
        command_name: std::sync::Arc::clone(&name_owned),
        source: AgentLogSource::Status,
        text: format!("{name} started"),
    });

    let agent_timeout = config.ai_hub.effective_agent_timeout();
    let slot_cap = config.ai_hub.effective_max_concurrent_reviews();
    let ceiling = config.ai_hub.effective_max_concurrent_agents();
    let run = er_agent::agent_run::AgentRunHandle::new();
    let run_for_caller = std::sync::Arc::clone(&run);
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut timer = er_agent::agent_timing::AgentRunTimer::start();
        let result = (|| -> Result<()> {
            let spec = JobSpec {
                kind: er_agent::job::JobKind::Shell(name_owned.to_string()),
                provider: shell_provider(cmd, values, agent_timeout),
                prompt: String::new(),
                work_dir: repo_root,
                workload: er_agent::agent_slots::Workload::Background,
                output: OutputContract::Stdout,
            };
            record_submitted_tab_job(&spec.kind);

            let (progress_tx, progress_rx) =
                std::sync::mpsc::sync_channel::<JobProgress>(BACKGROUND_PROGRESS_CAPACITY);
            let name_out = name_owned.clone();
            let name_err = name_owned.clone();
            let drain = std::thread::spawn(move || {
                while let Ok(event) = progress_rx.recv() {
                    log_job_progress(event, false, &name_out, &name_err, &log_tx);
                }
            });

            let runner = JobRunner::new(slot_cap, ceiling);
            let outcome = runner.run_controlled(
                &spec,
                JobRun {
                    handle: std::sync::Arc::clone(&run),
                    progress: Some(progress_tx),
                    timer: Some(&mut timer),
                },
            );
            let _ = drain.join();
            let output = match outcome {
                Ok(output) => output,
                Err(JobError::TimedOut(limit)) => {
                    return Err(er_agent::agent_run::timed_out(limit));
                }
                Err(JobError::Cancelled) => {
                    return Err(er_agent::agent_run::cancelled());
                }
                Err(JobError::Spawn(error)) => {
                    return Err(error).with_context(|| format!("Failed to run {name_owned}"));
                }
            };

            if !output.status.success() {
                anyhow::bail!("{} failed: {}", name_owned, output.stderr.trim());
            }

            Ok(())
        })();
        let ok = result.is_ok();
        let _ = tx.send(result);
        timer.emit("shell_command", &name_owned, ok);
    });
    Ok(AgentPromptRun {
        run: run_for_caller,
        result: rx,
        cost_usd_est: None,
    })
}

#[cfg(test)]
#[cfg(unix)]
mod tests {
    use super::*;

    #[test]
    fn a_user_shell_command_keeps_the_github_token() {
        let dir = tempfile::tempdir().unwrap();
        let spec = shell_provider(
            "printf '%s' \"${GH_TOKEN-unset}\"".into(),
            placeholder_values("main", "topic", "/tmp/ledger", "/tmp/er"),
            std::time::Duration::from_secs(10),
        )
        .with_env(vec![("GH_TOKEN".into(), "gh-token".into())]);
        assert!(!spec.strips_github_token());
        let output = er_agent::provider::run(&spec, &dir.path().to_string_lossy()).unwrap();
        assert_eq!(output.stdout, "gh-token");
    }

    fn run_template(template: &str, branch: &str) -> String {
        let dir = tempfile::tempdir().unwrap();
        let spec = shell_provider(
            substitute(template),
            placeholder_values("main", branch, "/tmp/northwind-ledger", "/tmp/er"),
            std::time::Duration::from_secs(10),
        );
        er_agent::provider::run(&spec, &dir.path().to_string_lossy())
            .unwrap()
            .stdout
    }

    #[test]
    fn a_hostile_branch_name_stays_one_literal_argument_however_the_template_quotes_it() {
        let branch = "x$(printf pwned)`printf pwned`;printf  pwned *";
        for (template, expected) in [
            ("printf '%s|' {branch}", format!("{branch}|")),
            ("printf '%s|' \"{branch}\"", format!("{branch}|")),
            ("printf '%s|' \"on {branch}\"", format!("on {branch}|")),
            ("printf '%s|' '{branch}'", format!("{branch}|")),
            (
                "printf '%s|' 'on {branch} now'",
                format!("on {branch} now|"),
            ),
            (
                "printf '%s|' \"\\\"{branch}\\\"\"",
                format!("\"{branch}\"|"),
            ),
        ] {
            assert_eq!(run_template(template, branch), expected, "{template}");
        }
    }

    #[test]
    fn a_placeholder_becomes_a_parameter_quoted_for_where_it_sits() {
        assert_eq!(
            substitute("a {branch} \"b {branch}\" 'c {branch}' \\'{branch}"),
            "a \"$2\" \"b ${2}\" 'c '\"$2\"'' \\'\"$2\""
        );
    }

    #[test]
    fn every_placeholder_reaches_the_command() {
        assert_eq!(
            run_template(
                "printf '%s|%s|%s|%s' {base} {branch} {repo} {output}",
                "topic"
            ),
            "main|topic|/tmp/northwind-ledger|/tmp/er/summary.md"
        );
    }
}
