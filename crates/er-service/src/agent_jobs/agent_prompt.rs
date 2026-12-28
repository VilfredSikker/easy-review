use super::job_commit::commit_error;
use super::stage_job::{debug_agent_log_enabled, pr_fetch_rule, CLONE_DENY_RULE, DEBUG_LOG_FILE};
use crate::github_posts::post::{resolve_post_target_with, CommentPostContext, PrPostTarget};
use anyhow::{Context, Result};
use er_agent::agent_log::{log_job_progress, AgentLogEntry, AgentLogSource};
use er_agent::argv::ProviderFamily;
use er_agent::job::{JobError, JobProgress, JobRun, JobRunner, JobSpec, OutputContract};
use er_agent::provider::ProviderSpec;

pub(crate) const BACKGROUND_PROGRESS_CAPACITY: usize = 256;

// ADR 0143
const TAB_TOOLS: &[&str] = &[
    "Write",
    "Edit",
    "Grep",
    "Glob",
    "Bash(cp *)",
    "Bash(shasum*)",
    "Bash(sha256sum*)",
    "Bash(mkdir*)",
];

// ADR 0204
fn scoped_read_rule(dir: &str) -> Option<String> {
    let dir = dir.replace('\\', "/");
    let dir = dir.trim_end_matches('/');
    let posix = match dir.as_bytes() {
        [drive, b':', b'/', ..] if drive.is_ascii_alphabetic() => format!(
            "/{}{}",
            char::from(drive.to_ascii_lowercase()),
            dir.get(2..).unwrap_or_default()
        ),
        [b'/', ..] => dir.to_string(),
        _ => return None,
    };
    let plain = !posix
        .chars()
        .any(|c| matches!(c, '*' | '?' | '[' | ']' | '{' | '}' | '(' | ')' | ','));
    (plain && posix.len() > 1).then(|| format!("Read(/{posix}/**)"))
}

fn tab_tools(name: &str, pr_number: Option<u64>, readable: &[&str]) -> Vec<String> {
    let fetch = match name {
        "validate-accepted" => pr_fetch_rule(pr_number),
        _ => None,
    };
    let read: Vec<String> = match name {
        "summary" => readable
            .iter()
            .filter_map(|dir| scoped_read_rule(dir))
            .collect(),
        _ => vec!["Read".to_string()],
    };
    read.into_iter()
        .chain(TAB_TOOLS.iter().map(|rule| (*rule).to_string()))
        .chain(fetch)
        .collect()
}

fn log_dropped_edits(
    log_tx: &std::sync::mpsc::Sender<AgentLogEntry>,
    name: &str,
    dropped: &[String],
) {
    if dropped.is_empty() {
        return;
    }
    let _ = log_tx.send(AgentLogEntry {
        timestamp: std::time::Instant::now(),
        command_name: std::sync::Arc::from(name),
        source: AgentLogSource::Status,
        text: format!(
            "{name}: kept your edits; the agent's changes to {} were dropped",
            dropped.join(", ")
        ),
    });
}

pub fn stored_text(er_dir: &str, file: &str) -> Result<er_store::Loaded<String>> {
    let store = er_store::layout::store();
    let scope = er_store::Scope::dir(er_dir)?;
    let file = er_store::RelPath::new(file)?;
    Ok(store.read_text(&scope, &file)?)
}

const SECRET_PREFIXES: &[(&str, &str)] = &[
    ("sk-", "an API key"),
    ("xoxb-", "a Slack token"),
    ("xoxp-", "a Slack token"),
];

fn is_aws_access_key(word: &str) -> bool {
    word.len() == 20
        && (word.starts_with("AKIA") || word.starts_with("ASIA"))
        && word
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
}

fn private_text_in(text: &str, home: Option<&str>) -> Option<&'static str> {
    if text.contains("PRIVATE KEY-----") {
        return Some("a private key");
    }
    let words = text.split(|c: char| !c.is_ascii_alphanumeric() && c != '_' && c != '-');
    for word in words.filter(|word| word.len() >= 20) {
        if er_core::pr_bot::GITHUB_TOKEN_PREFIXES
            .iter()
            .any(|prefix| word.starts_with(prefix))
        {
            return Some("a GitHub token");
        }
        if let Some((_, what)) = SECRET_PREFIXES
            .iter()
            .find(|(prefix, _)| word.starts_with(prefix))
        {
            return Some(what);
        }
        if is_aws_access_key(word) {
            return Some("an AWS access key");
        }
    }
    let home = home
        .map(|home| home.trim_end_matches('/'))
        .filter(|home| home.len() > 1);
    if home.is_some_and(|home| text.contains(&format!("{home}/"))) {
        return Some("a path in your home directory");
    }
    None
}

// ADR 0201
fn push_summary_to_pr(
    github: &dyn er_github::GitHub,
    er_dir: &str,
    pr: &PrPostTarget,
) -> Result<()> {
    let summary = match stored_text(er_dir, "summary.md") {
        Ok(er_store::Loaded::Found(stored)) => stored.value,
        _ => String::new(),
    };
    if summary.trim().is_empty() {
        return Ok(());
    }
    let home = dirs::home_dir().map(|home| home.to_string_lossy().into_owned());
    if let Some(found) = private_text_in(&summary, home.as_deref()) {
        anyhow::bail!(
            "Did not update the PR body: the summary holds {found}. It is kept in summary.md"
        );
    }
    github
        .edit_body(&pr.owner, &pr.repo, pr.pr, &summary)
        .map_err(|error| anyhow::anyhow!("Failed to update PR body: {error}"))
}

#[cfg(any(test, feature = "test-support"))]
static SUBMITTED_TAB_JOB_KINDS: std::sync::Mutex<Vec<er_agent::job::JobKind>> =
    std::sync::Mutex::new(Vec::new());

#[cfg(any(test, feature = "test-support"))]
pub fn take_submitted_tab_job_kinds() -> Vec<er_agent::job::JobKind> {
    SUBMITTED_TAB_JOB_KINDS
        .lock()
        .map(|mut kinds| std::mem::take(&mut *kinds))
        .unwrap_or_default()
}

pub(crate) fn record_submitted_tab_job(kind: &er_agent::job::JobKind) {
    #[cfg(any(test, feature = "test-support"))]
    {
        if let Ok(mut kinds) = SUBMITTED_TAB_JOB_KINDS.lock() {
            kinds.push(kind.clone());
        }
    }
    #[cfg(not(any(test, feature = "test-support")))]
    {
        let _ = kind;
    }
}

pub struct AgentPromptRequest<'a> {
    pub name: &'a str,
    pub prompt: &'a str,
    pub inputs: Option<er_core::prepared_diff::ScopedInputs>,
    pub repo_root: String,
    pub er_dir: String,
    pub is_remote: bool,
    pub remote_repo: Option<String>,
    pub post_context: CommentPostContext,
    pub config: &'a er_core::config::ErConfig,
    pub selection: er_core::config::AiSelection,
    pub git: std::sync::Arc<dyn er_git::Git>,
    pub github: std::sync::Arc<dyn er_github::GitHub>,
    pub log_tx: std::sync::mpsc::Sender<AgentLogEntry>,
}

pub struct AgentPromptRun {
    pub run: std::sync::Arc<er_agent::agent_run::AgentRunHandle>,
    pub result: std::sync::mpsc::Receiver<Result<()>>,
    pub cost_usd_est: Option<f32>,
}

fn tab_job_provider(
    program: String,
    args: Vec<String>,
    stream_json: bool,
    timeout: std::time::Duration,
    env: Vec<(String, String)>,
) -> ProviderSpec {
    let protocol = if stream_json {
        er_agent::agent_runtime::OutputProtocol::ClaudeStreamJson
    } else {
        er_agent::agent_runtime::OutputProtocol::Plain
    };
    ProviderSpec::new(program, args, protocol, timeout).with_env(env)
}

pub fn launch_agent_prompt(request: AgentPromptRequest<'_>) -> Result<AgentPromptRun> {
    let AgentPromptRequest {
        name,
        prompt,
        inputs,
        repo_root,
        er_dir: er_dir_path,
        is_remote,
        remote_repo,
        post_context,
        config,
        selection,
        git,
        github,
        log_tx,
    } = request;

    let (
        agent_cmd,
        mut config_args,
        is_claude_compatible,
        is_stream_json,
        resolved_provider_id,
        resolved_model_id,
        family,
    ) = if let Some(provider_id) = config
        .ai_hub
        .resolve_provider_id(selection.provider_id.as_deref())
    {
        let provider = config
            .ai_hub
            .providers
            .get(&provider_id)
            .ok_or_else(|| anyhow::anyhow!("Unknown AI provider: {}", provider_id))?;
        let mut args = provider.args.clone();
        let resolved_model_id = config
            .ai_hub
            .resolve_model_id(&provider_id, selection.model_id.as_deref());
        let family = provider.cli_family();
        if let Some(model_id) = &resolved_model_id {
            if let Some(model) = provider.models.iter().find(|m| m.id == *model_id) {
                er_agent::argv::extend_provider_model_args(family, &mut args, &model.args);
            }
        }
        let is_claude = er_agent::argv::agent_command_is_claude(&provider.command);
        (
            provider.command.clone(),
            args,
            is_claude,
            provider.uses_stream_json_log(),
            Some(provider_id),
            resolved_model_id,
            family,
        )
    } else {
        let cmd = config.agent.command.clone();
        let is_claude = er_agent::argv::agent_command_is_claude(&cmd);
        let family = er_agent::argv::CliFamily::detect(&cmd);
        (
            cmd.clone(),
            config.agent.args.clone(),
            is_claude,
            er_agent::argv::agent_command_uses_stream_json(&cmd),
            None,
            (!config.agent.model.is_empty()).then(|| config.agent.model.clone()),
            family,
        )
    };
    let effort_override = if name == "triage" { Some("low") } else { None };
    let effort = er_core::config::resolve_effort_for_model(
        &config.ai_hub,
        &config.agent,
        resolved_provider_id.as_deref(),
        resolved_model_id.as_deref(),
        selection.effort.as_deref(),
        effort_override,
    );
    er_agent::argv::inject_provider_effort(
        family,
        &mut config_args,
        resolved_model_id.as_deref(),
        effort.as_deref(),
    );
    if family == er_agent::argv::CliFamily::Codex {
        er_agent::argv::inject_codex_ignore_user_config(&mut config_args);
    }
    er_agent::argv::inject_claude_startup_trim(family, &mut config_args);
    let contract = super::job_commit::tab_job_contract(name)?;
    let staging = match contract {
        er_agent::agent_runtime::ArtifactContract::None => None,
        _ => Some(std::sync::Arc::new(super::job_staging::create()?)),
    };
    let storage_dir = staging
        .as_ref()
        .map_or_else(|| er_dir_path.clone(), |staging| staging.path());
    er_agent::argv::inject_agent_storage_access(
        family,
        &mut config_args,
        Some(storage_dir.as_str()),
    );
    let opencode_env =
        er_agent::argv::apply_opencode_spawn(family, &mut config_args, Some(storage_dir.as_str()));

    std::fs::create_dir_all(std::path::Path::new(&er_dir_path))?;

    let name_owned: std::sync::Arc<str> = std::sync::Arc::from(name);
    let prompt_owned = match &staging {
        Some(staging) => staging.repoint_prompt(prompt, &er_dir_path),
        None => prompt.to_string(),
    };
    let push_to_pr = name == "summary" && config.summary.push_to_pr;
    let cost_usd_est =
        super::cost::estimate_prompt_cost_usd(config, &selection, prompt_owned.len());

    let _ = log_tx.send(AgentLogEntry {
        timestamp: std::time::Instant::now(),
        command_name: std::sync::Arc::from(name),
        source: AgentLogSource::Status,
        text: format!("{} started", name),
    });

    let artifact_store = er_store::layout::store();
    let agent_timeout = config.ai_hub.effective_agent_timeout();
    let slot_cap = config.ai_hub.effective_max_concurrent_reviews();
    let ceiling = config.ai_hub.effective_max_concurrent_agents();
    let run = er_agent::agent_run::AgentRunHandle::new();
    let run_for_tab = std::sync::Arc::clone(&run);
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let push_to = push_to_pr.then(|| resolve_post_target_with(&*github, &*git, &post_context));
        let mut timer = er_agent::agent_timing::AgentRunTimer::start();
        let result = (|| -> Result<()> {
            let debug_path = std::path::Path::new(&er_dir_path).join(DEBUG_LOG_FILE);

            let mut agent_args: Vec<String> = config_args.clone();

            if is_stream_json {
                if !agent_args.iter().any(|a| a == "--output-format") {
                    agent_args.push("--output-format".to_string());
                    agent_args.push("stream-json".to_string());
                }
                let has_print = agent_args.iter().any(|a| a == "--print");
                let has_stream = agent_args.iter().any(|a| a == "stream-json");
                let has_verbose = agent_args.iter().any(|a| a == "--verbose");
                if is_claude_compatible && has_print && has_stream && !has_verbose {
                    agent_args.push("--verbose".to_string());
                }
            }

            let remote_checkout = if is_remote {
                remote_repo
                    .as_deref()
                    .and_then(|slug| github.local_checkout_for_repo(&*git, &repo_root, slug))
            } else {
                None
            };
            let work_dir = if let Some(checkout) = &remote_checkout {
                checkout
            } else if is_remote {
                &er_dir_path
            } else {
                &repo_root
            };

            if is_claude_compatible {
                let readable = [work_dir.as_str(), storage_dir.as_str()];
                for rule in tab_tools(&name_owned, post_context.pr_number, &readable)
                    .into_iter()
                    .rev()
                {
                    agent_args.insert(0, rule);
                    agent_args.insert(0, "--allowedTools".to_string());
                }
                agent_args.insert(0, CLONE_DENY_RULE.to_string());
                agent_args.insert(0, "--disallowedTools".to_string());
            }

            let debug_args = debug_agent_log_enabled().then(|| {
                let mut args: Vec<String> = agent_args
                    .iter()
                    .map(|arg| arg.replace("{prompt}", &prompt_owned))
                    .collect();
                if !agent_args.iter().any(|arg| arg.contains("{prompt}"))
                    && !prompt_owned.is_empty()
                {
                    args.push(prompt_owned.clone());
                }
                args
            });

            let spec = JobSpec {
                kind: er_agent::agent_runtime::AgentTaskKind::from_command_name(
                    name_owned.as_ref(),
                )
                .job_kind(),
                provider: tab_job_provider(
                    agent_cmd.clone(),
                    agent_args,
                    is_stream_json,
                    agent_timeout,
                    opencode_env
                        .iter()
                        .cloned()
                        .chain(
                            staging
                                .as_ref()
                                .map(|staging| ("ER_JOB_STAGING".to_string(), staging.path())),
                        )
                        .collect(),
                )
                .for_family(family),
                prompt: prompt_owned,
                work_dir: work_dir.clone(),
                workload: er_agent::agent_slots::Workload::Background,
                output: OutputContract::Stdout,
            };
            record_submitted_tab_job(&spec.kind);

            let baseline = match staging.as_deref() {
                Some(staging) => {
                    staging
                        .stage_inputs(&er_dir_path)
                        .with_context(|| format!("{name_owned}: failed to stage its inputs"))?;
                    if let Some(inputs) = &inputs {
                        staging
                            .stage_scoped_inputs(inputs)
                            .with_context(|| format!("{name_owned}: failed to stage its diff"))?;
                    }
                    staging
                        .stage_update_inputs(
                            &er_dir_path,
                            super::job_commit::update_inputs(contract.clone()),
                        )
                        .with_context(|| {
                            format!("{name_owned}: failed to stage its update inputs")
                        })?;
                    super::job_commit::capture_contract(contract.clone(), &staging.path())?
                }
                None => None,
            };

            let (progress_tx, progress_rx) =
                std::sync::mpsc::sync_channel::<JobProgress>(BACKGROUND_PROGRESS_CAPACITY);
            let log_tx_drain = log_tx.clone();
            let name_out = name_owned.clone();
            let name_err = name_owned.clone();
            let drain = std::thread::spawn(move || {
                while let Ok(event) = progress_rx.recv() {
                    log_job_progress(event, is_stream_json, &name_out, &name_err, &log_tx_drain);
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
                    return Err(error)
                        .with_context(|| format!("Failed to run {} ({})", name_owned, agent_cmd));
                }
            };
            let stdout_lines: Vec<String> = output.stdout.lines().map(str::to_string).collect();
            let stderr_lines: Vec<String> = output.stderr.lines().map(str::to_string).collect();
            let status = output.status;

            if let Some(debug_args) = &debug_args {
                let debug_content = format!(
                    "=== {} agent command ===\ncommand: {} {}\nexit code: {}\n\n--- stdout ---\n{}\n\n--- stderr ---\n{}\n",
                    name_owned,
                    agent_cmd,
                    debug_args.join(" "),
                    status.code().map_or_else(|| "signal".to_string(), |c| c.to_string()),
                    stdout_lines.join("\n"),
                    stderr_lines.join("\n"),
                );
                let _ = std::fs::write(&debug_path, &debug_content);
            }

            if !status.success() {
                let detail = if debug_agent_log_enabled() {
                    format!(" (full transcript in {er_dir_path}/{})", DEBUG_LOG_FILE)
                } else {
                    " (set ER_DEBUG=1 for the full transcript)".to_string()
                };
                anyhow::bail!("{} failed{detail}", name_owned);
            }

            if let Some(staging) = staging.as_deref() {
                if contract != er_agent::agent_runtime::ArtifactContract::None {
                    let report = super::job_commit::commit_contract(
                        contract,
                        &staging.path(),
                        &er_dir_path,
                        baseline.as_ref(),
                        &artifact_store,
                    )
                    .map_err(|error| commit_error(&name_owned, error))?;
                    log_dropped_edits(&log_tx, &name_owned, &report.dropped);
                }
            }

            match &push_to {
                Some(Ok(pr)) => push_summary_to_pr(&*github, &er_dir_path, pr)?,
                Some(Err(error)) => {
                    let _ = log_tx.send(AgentLogEntry {
                        timestamp: std::time::Instant::now(),
                        command_name: std::sync::Arc::clone(&name_owned),
                        source: AgentLogSource::Status,
                        text: format!("{name_owned}: not pushed to a pull request: {error}"),
                    });
                }
                None => {}
            }

            Ok(())
        })();
        let ok = result.is_ok();
        drop(staging);
        let _ = tx.send(result);
        timer.emit("tab_command", &name_owned, ok);
    });

    Ok(AgentPromptRun {
        run: run_for_tab,
        result: rx,
        cost_usd_est,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_summary_holding_a_secret_or_a_home_path_is_not_pushed() {
        let home = Some("/home/ana");
        let token = format!("ghp_{}", "a".repeat(36));
        let cases = [
            (format!("Token: {token}"), "a GitHub token"),
            (
                "key sk-ant-0123456789abcdefghijkl".to_string(),
                "an API key",
            ),
            ("id AKIAIOSFODNN7EXAMPLE".to_string(), "an AWS access key"),
            (
                "-----BEGIN OPENSSH PRIVATE KEY-----\nabc".to_string(),
                "a private key",
            ),
            (
                "see /home/ana/.aws/credentials".to_string(),
                "a path in your home directory",
            ),
        ];
        for (text, found) in cases {
            assert_eq!(private_text_in(&text, home), Some(found), "{text}");
        }
    }

    #[test]
    fn an_ordinary_summary_is_pushed() {
        let text = "## Summary\nRenames `ledger::post` and moves /home/anabel-other aside. \
                    Task-ledger-posting-refactor-2026 lands in ASIA-PACIFIC-LEDGER-REGION.";
        assert_eq!(private_text_in(text, Some("/home/ana")), None);
        assert_eq!(private_text_in("/ is root", Some("/")), None);
    }

    #[test]
    fn a_tab_job_strips_the_github_token() {
        let spec = tab_job_provider(
            "claude".into(),
            Vec::new(),
            true,
            std::time::Duration::from_secs(10),
            vec![("ER_JOB_STAGING".into(), "/staging".into())],
        );
        assert!(spec.strips_github_token());
    }

    #[test]
    fn only_a_recheck_of_accepted_findings_may_fetch_its_own_pr() {
        let fetch = "Bash(git fetch origin pull/7/head:refs/er/pr-7)";
        let recheck = tab_tools("validate-accepted", Some(7), &[]);
        assert_eq!(recheck.last().map(String::as_str), Some(fetch));
        assert_eq!(recheck.len(), TAB_TOOLS.len() + 2);
        let unscoped: Vec<&str> = std::iter::once("Read")
            .chain(TAB_TOOLS.iter().copied())
            .collect();
        assert_eq!(tab_tools("validate-accepted", None, &[]), unscoped);
        assert_eq!(tab_tools("validate", Some(7), &[]), unscoped);
    }

    #[test]
    fn only_the_summary_job_reads_no_further_than_its_checkout_and_staging() {
        let summary = tab_tools("summary", None, &["/work/ledger", "/tmp/er-stage-1/"]);
        assert!(!summary.iter().any(|rule| rule == "Read"), "{summary:?}");
        let reads: Vec<&str> = summary
            .iter()
            .map(String::as_str)
            .filter(|rule| rule.starts_with("Read"))
            .collect();
        assert_eq!(
            reads,
            ["Read(//work/ledger/**)", "Read(//tmp/er-stage-1/**)"]
        );
        assert!(tab_tools("questions", None, &["/work/ledger"]).contains(&"Read".to_string()));
    }

    #[test]
    fn a_scoped_read_rule_names_an_absolute_folder_and_nothing_broader() {
        assert_eq!(
            scoped_read_rule(r"C:\Users\dev\ledger\").as_deref(),
            Some("Read(//c/Users/dev/ledger/**)")
        );
        for unsafe_dir in [
            "",
            "/",
            "relative/ledger",
            "/work/le*ger",
            "/work/a(b)",
            "/w/a,b",
        ] {
            assert_eq!(scoped_read_rule(unsafe_dir), None, "{unsafe_dir}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_tab_command_on_claude_loads_no_checkout_settings_and_pre_approves_no_shell_escape() {
        let tmp = tempfile::tempdir().unwrap();
        let seen = tmp.path().join("args");
        let claude = tmp.path().join("claude");
        er_agent::test_support::write_executable_script(
            &claude,
            &format!(
                "#!/bin/sh\nprintf '%s\\n' \"$@\" > '{}'\necho done > \"$ER_JOB_STAGING/summary.md\"\n",
                seen.display()
            ),
        )
        .unwrap();
        let mut config = er_core::config::ErConfig::default();
        config.ai_hub.providers.clear();
        config.summary.push_to_pr = false;
        config.agent.command = claude.to_string_lossy().into_owned();
        config.agent.args = vec!["--print".into(), "{prompt}".into()];
        let ports = er_github::ports::Ports::for_test();
        let (log_tx, _log) = std::sync::mpsc::channel();
        let run = er_store::root::with_test_storage_root(tmp.path(), || {
            launch_agent_prompt(AgentPromptRequest {
                name: "summary",
                prompt: "summarize",
                inputs: None,
                repo_root: tmp.path().to_string_lossy().into_owned(),
                er_dir: tmp.path().join("bucket").to_string_lossy().into_owned(),
                is_remote: false,
                remote_repo: None,
                post_context: CommentPostContext {
                    repo_root: tmp.path().to_string_lossy().into_owned(),
                    is_remote: false,
                    remote_repo: None,
                    pr_number: None,
                    local_branch_view: None,
                },
                config: &config,
                selection: er_core::config::AiSelection::default(),
                git: ports.git.clone(),
                github: ports.github.clone(),
                log_tx,
            })
        })
        .unwrap();
        run.result
            .recv_timeout(std::time::Duration::from_secs(20))
            .expect("the command never ended")
            .expect("the command failed");
        let args: Vec<String> = std::fs::read_to_string(&seen)
            .unwrap()
            .lines()
            .map(str::to_string)
            .collect();
        assert!(
            args.windows(2)
                .any(|pair| pair[0] == "--setting-sources" && pair[1] == "user"),
            "{args:?}"
        );
        assert!(
            args.windows(2)
                .any(|pair| pair[0] == "--append-system-prompt" && pair[1].contains("CLAUDE.md")),
            "{args:?}"
        );
        for rule in args.iter().filter(|arg| arg.starts_with("Bash(")) {
            assert!(
                rule == CLONE_DENY_RULE
                    || !["awk", "gh", "rg", "grep", "git"]
                        .iter()
                        .any(|tool| rule.starts_with(&format!("Bash({tool}"))),
                "pre-approved {rule}"
            );
        }
        for tool in ["Write", "Edit", "Grep", "Glob", "Bash(cp *)"] {
            assert!(args.iter().any(|arg| arg == tool), "{tool} is missing");
        }
        assert!(!args.iter().any(|arg| arg == "Read"), "{args:?}");
        let checkout = format!("Read(/{}/**)", tmp.path().display());
        assert!(args.contains(&checkout), "{checkout} is missing: {args:?}");
        assert!(
            args.iter()
                .any(|arg| arg.starts_with("Read(/") && *arg != checkout),
            "the staging folder's read is missing: {args:?}"
        );
    }
}
