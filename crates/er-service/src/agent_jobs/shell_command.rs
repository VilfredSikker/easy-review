use super::agent_prompt::{record_submitted_tab_job, AgentPromptRun, BACKGROUND_PROGRESS_CAPACITY};
use anyhow::{Context, Result};
use er_agent::agent_log::{log_job_progress, AgentLogEntry, AgentLogSource};
use er_agent::job::{JobError, JobProgress, JobRun, JobRunner, JobSpec, OutputContract};
use er_agent::prompts::sanitize_for_shell;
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

#[expect(
    clippy::literal_string_with_formatting_args,
    reason = "{base}/{branch}/{repo}/{output} are template placeholders, not format args"
)]
pub fn substitute(shell_cmd: &str, base: &str, branch: &str, repo: &str, er_dir: &str) -> String {
    shell_cmd
        .replace("{base}", &sanitize_for_shell(base))
        .replace("{branch}", &sanitize_for_shell(branch))
        .replace("{repo}", &sanitize_for_shell(repo))
        .replace(
            "{output}",
            &sanitize_for_shell(&format!("{er_dir}/summary.md")),
        )
}

fn shell_provider(cmd: String, timeout: std::time::Duration) -> ProviderSpec {
    ProviderSpec::new(
        "sh",
        vec!["-c".to_string(), cmd],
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
    let cmd = substitute(shell_cmd, base_branch, branch, &repo_root, &er_dir);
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
                provider: shell_provider(cmd, agent_timeout),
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

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn a_user_shell_command_keeps_the_github_token() {
        let dir = tempfile::tempdir().unwrap();
        let spec = shell_provider(
            "printf '%s' \"${GH_TOKEN-unset}\"".into(),
            std::time::Duration::from_secs(10),
        )
        .with_env(vec![("GH_TOKEN".into(), "gh-token".into())]);
        assert!(!spec.strips_github_token());
        let output = er_agent::provider::run(&spec, &dir.path().to_string_lossy()).unwrap();
        assert_eq!(output.stdout, "gh-token");
    }
}
