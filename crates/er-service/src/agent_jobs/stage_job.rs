use std::sync::mpsc::SyncSender;
use std::sync::Arc;

use anyhow::{Context, Result};
use er_agent::agent_run::AgentRunHandle;
use er_agent::job::{JobError, JobProgress, JobSpec, OutputContract};
use er_agent::provider::ProviderSpec;
use er_git::Git;
use er_github::GitHub;
use er_store::kinds::risk_rules::CommitRiskRuleProposal;
use er_store::ArtifactStore;

use super::job_staging::JobStaging;
use er_agent::argv::{CliFamily, ProviderFamily};
use er_agent::jobs::{JobLimits, JobSink, JobSubmission};
use er_core::config::{AiSelection, ErConfig};
use er_core::prepared_diff::ScopedInputs;
use er_core::scoped::ScopedRunStamp;
use er_core::task_target::BackgroundTaskTarget;

pub(crate) const DEBUG_LOG_FILE: &str = "debug-agent.log";

#[derive(Debug, Clone)]
pub struct HostWriteDiagram {
    pub output_path: std::path::PathBuf,
    pub kind: String,
    pub diff_hash: String,
    pub custom_prompt: Option<String>,
}

pub fn staging_for(
    kind: &str,
    prompt: String,
    er_dir: &str,
) -> Result<(Option<Arc<JobStaging>>, String)> {
    let staging = match super::job_commit::job_contract(kind) {
        er_agent::agent_runtime::ArtifactContract::None => None,
        _ => Some(Arc::new(super::job_staging::create()?)),
    };
    let prompt = match &staging {
        Some(staging) => staging.repoint_prompt(&prompt, er_dir),
        None => prompt,
    };
    Ok((staging, prompt))
}

fn log_missed(log: Option<&SyncSender<JobProgress>>, missed: Option<String>) {
    if let (Some(log), Some(missed)) = (log, missed) {
        let _ = log.send(JobProgress::StderrLine(missed));
    }
}

pub struct StageJobRequest<'a> {
    pub kind: &'a str,
    pub command_name: &'a str,
    pub target: &'a BackgroundTaskTarget,
    pub execution_root: Option<String>,
    pub prompt: String,
    pub prepared_diff: bool,
    pub host_write_diagram: Option<HostWriteDiagram>,
    pub scoped_stamp: Option<ScopedRunStamp>,
    pub scoped_inputs: Option<Arc<ScopedInputs>>,
    pub staging: Option<Arc<JobStaging>>,
    pub config: &'a ErConfig,
    pub selection: &'a AiSelection,
}

pub struct StageJob {
    kind: String,
    command_name: Arc<str>,
    er_dir: String,
    repo_root: String,
    execution_root: Option<String>,
    remote_repo: Option<String>,
    managed_local: bool,
    prompt: String,
    fetch_rule: Option<String>,
    host_write_diagram: Option<HostWriteDiagram>,
    scoped_stamp: Option<ScopedRunStamp>,
    scoped_inputs: Option<Arc<ScopedInputs>>,
    staging: Option<Arc<JobStaging>>,
    agent_cmd: String,
    config_args: Vec<String>,
    is_claude_compatible: bool,
    is_stream_json: bool,
    family: CliFamily,
    opencode_env: Option<(String, String)>,
    readonly_run: bool,
    timeout: std::time::Duration,
    rules_key: String,
    journals_rules: bool,
    store: ArtifactStore,
    git: Arc<dyn Git>,
    github: Arc<dyn GitHub>,
    pr_number: Option<u64>,
    proposals: Option<ProposalNotify>,
    captured: Option<ProposalCapture>,
    suggest_flagged: bool,
}

pub type ProposalNotify = Arc<dyn Fn(String, bool) + Send + Sync>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StagedProposals {
    pub raw: Result<String, String>,
    pub evidence: std::collections::BTreeSet<String>,
}

pub type ProposalCapture = Arc<std::sync::Mutex<Option<StagedProposals>>>;

fn capture(slot: &ProposalCapture, staging: &str, evidence: std::collections::BTreeSet<String>) {
    let Some(raw) = super::job_commit::staged_proposals(staging) else {
        return;
    };
    *slot
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) =
        Some(StagedProposals { raw, evidence });
}

fn offers_proposals(kind: &str) -> bool {
    super::job_commit::job_contract(kind)
        .optional_paths()
        .iter()
        .any(|path| path == er_core::proposals::PROPOSALS_FILE)
}

impl StageJob {
    pub fn prepare(
        request: StageJobRequest<'_>,
        git: &Arc<dyn Git>,
        github: &Arc<dyn GitHub>,
    ) -> Result<Self> {
        let StageJobRequest {
            kind,
            command_name,
            target,
            execution_root,
            prompt,
            prepared_diff: _,
            host_write_diagram,
            scoped_stamp,
            scoped_inputs,
            staging,
            config,
            selection,
        } = request;
        if scoped_inputs.is_some() && staging.is_none() {
            anyhow::bail!("{command_name}: a scoped run has no staging for its narrowed diff");
        }
        let rules_key = er_git::slug::rules_key(&**git, &target.repo_root, None);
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
            let family = CliFamily::detect(&cmd);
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

        let effort_override = if kind == "triage" { Some("low") } else { None };
        let effort = er_core::config::resolve_effort_for_model(
            &config.ai_hub,
            &config.agent,
            resolved_provider_id.as_deref(),
            resolved_model_id.as_deref(),
            selection.effort.as_deref(),
            effort_override,
        );
        let read_only_label = read_only_run_label(kind, host_write_diagram.is_some());
        if let Some(label) = strict_read_only_label(kind) {
            validate_strict_read_only_user_config(label, family, &config_args)?;
        } else if let Some(label) = read_only_label {
            match family {
                CliFamily::Claude => validate_claude_read_only_user_config(label, &config_args)?,
                CliFamily::Other => return Err(unknown_read_only_policy(label)),
                CliFamily::Codex | CliFamily::Cursor | CliFamily::OpenCode => {}
            }
        }
        er_agent::argv::inject_provider_effort(
            family,
            &mut config_args,
            resolved_model_id.as_deref(),
            effort.as_deref(),
        );
        if family == er_agent::argv::CliFamily::Codex {
            er_agent::argv::inject_codex_ignore_user_config(&mut config_args);
        }
        let readonly_run = background_run_is_read_only(kind, host_write_diagram.is_some());
        if readonly_run {
            er_agent::argv::inject_claude_isolation(family, &mut config_args);
        } else {
            er_agent::argv::inject_claude_startup_trim(family, &mut config_args);
        }
        let storage_dir = staging
            .as_ref()
            .map_or_else(|| target.er_dir.clone(), |staging| staging.path());
        let storage_access = match family {
            CliFamily::Codex | CliFamily::Cursor if readonly_run => None,
            _ => Some(storage_dir.as_str()),
        };
        er_agent::argv::inject_agent_storage_access(family, &mut config_args, storage_access);
        if readonly_run {
            er_agent::argv::apply_readonly_spawn(family, &mut config_args);
        }
        let opencode_env = if readonly_run {
            er_agent::argv::apply_opencode_readonly_storage_spawn(
                family,
                &mut config_args,
                Some(storage_dir.as_str()),
            )
        } else {
            er_agent::argv::apply_opencode_spawn(
                family,
                &mut config_args,
                Some(storage_dir.as_str()),
            )
        };
        if readonly_run && family == CliFamily::Claude {
            inject_claude_read_only_ceiling(&mut config_args);
        }
        if let Some(label) = strict_read_only_label(kind) {
            validate_strict_read_only_launch(
                label,
                family,
                &config_args,
                opencode_env.as_ref(),
                (family == CliFamily::Codex && resolved_model_id.is_some())
                    .then_some(effort.as_deref())
                    .flatten(),
            )?;
        } else if let Some(label) = read_only_label {
            if family == CliFamily::Claude {
                validate_claude_read_only_launch(label, &config_args)?;
            }
        }

        std::fs::create_dir_all(&target.er_dir)?;

        Ok(Self {
            kind: kind.to_string(),
            command_name: Arc::from(command_name),
            er_dir: target.er_dir.clone(),
            repo_root: target.repo_root.clone(),
            execution_root,
            remote_repo: target.remote_repo.clone(),
            managed_local: target.managed_local,
            prompt,
            fetch_rule: pr_fetch_rule(target.pr_number),
            host_write_diagram,
            scoped_stamp,
            scoped_inputs,
            staging,
            agent_cmd,
            config_args,
            is_claude_compatible,
            is_stream_json,
            family,
            opencode_env,
            readonly_run,
            timeout: config.ai_hub.effective_agent_timeout(),
            rules_key,
            journals_rules: target.scope != er_agent::prompts::SETUP_TASK_KIND,
            store: er_store::layout::store(),
            git: Arc::clone(git),
            github: Arc::clone(github),
            pr_number: target.pr_number,
            proposals: None,
            captured: None,
            suggest_flagged: config.repo_setup.suggest_on_flagged_docs,
        })
    }

    #[must_use]
    pub fn capturing_proposals(mut self, slot: ProposalCapture) -> Self {
        self.captured = Some(slot);
        self
    }

    #[must_use]
    pub fn committing_proposals(mut self, notify: ProposalNotify) -> Self {
        self.proposals = Some(notify);
        self
    }

    pub fn is_stream_json(&self) -> bool {
        self.is_stream_json
    }

    pub fn run(
        self,
        sink: &dyn JobSink,
        limits: JobLimits,
        handle: Arc<AgentRunHandle>,
        progress: Option<SyncSender<JobProgress>>,
    ) -> Result<()> {
        self.run_for_reply(sink, limits, handle, progress).map(drop)
    }

    #[expect(
        clippy::literal_string_with_formatting_args,
        reason = "{prompt} is a template placeholder substituted via .replace()"
    )]
    pub(crate) fn run_for_reply(
        self,
        sink: &dyn JobSink,
        limits: JobLimits,
        handle: Arc<AgentRunHandle>,
        progress: Option<SyncSender<JobProgress>>,
    ) -> Result<String> {
        let Self {
            kind,
            command_name,
            er_dir,
            repo_root,
            execution_root,
            remote_repo,
            managed_local,
            prompt,
            fetch_rule,
            host_write_diagram,
            scoped_stamp,
            scoped_inputs,
            staging,
            agent_cmd,
            config_args,
            is_claude_compatible,
            is_stream_json,
            family,
            opencode_env,
            readonly_run,
            timeout,
            rules_key,
            journals_rules,
            store,
            git,
            github,
            pr_number,
            proposals,
            captured,
            suggest_flagged,
        } = self;
        let is_remote = remote_repo.is_some();
        let is_cache_er_dir = !er_dir.starts_with(&repo_root);
        let debug_path = std::path::Path::new(&er_dir).join(DEBUG_LOG_FILE);

        let mut agent_args: Vec<String> = config_args;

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

        if is_claude_compatible {
            let allowed = claude_allowed_tools(readonly_run);
            if let Some(rule) = fetch_rule.filter(|_| !readonly_run) {
                agent_args.insert(0, rule);
                agent_args.insert(0, "--allowedTools".to_string());
            }
            for rule in allowed.iter().rev() {
                agent_args.insert(0, rule.to_string());
                agent_args.insert(0, "--allowedTools".to_string());
            }
            agent_args.insert(0, CLONE_DENY_RULE.to_string());
            agent_args.insert(0, "--disallowedTools".to_string());
        }

        if family == CliFamily::Claude {
            if let Some(label) = read_only_run_label(&kind, host_write_diagram.is_some()) {
                validate_claude_read_only_launch(label, &agent_args)?;
            }
        }

        let debug_args = debug_agent_log_enabled().then(|| {
            let mut args: Vec<String> = agent_args
                .iter()
                .map(|arg| arg.replace("{prompt}", &prompt))
                .collect();
            if !agent_args.iter().any(|arg| arg.contains("{prompt}")) && !prompt.is_empty() {
                args.push(prompt.clone());
            }
            args
        });

        let remote_checkout = if execution_root.is_none() && is_remote {
            remote_repo
                .as_deref()
                .and_then(|slug| github.local_checkout_for_repo(&*git, &repo_root, slug))
        } else {
            None
        };
        let work_dir = if let Some(checkout) = &execution_root {
            checkout
        } else if let Some(checkout) = &remote_checkout {
            checkout
        } else if managed_local || (!is_remote && !is_cache_er_dir) {
            &repo_root
        } else {
            &er_dir
        };
        let spec = JobSpec {
            kind: background_job_kind(&kind),
            provider: ProviderSpec::new(
                agent_cmd.clone(),
                agent_args,
                if is_stream_json {
                    er_agent::agent_runtime::OutputProtocol::ClaudeStreamJson
                } else {
                    er_agent::agent_runtime::OutputProtocol::Plain
                },
                timeout,
            )
            .with_env(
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
            prompt,
            work_dir: work_dir.clone(),
            workload: er_agent::agent_slots::Workload::Background,
            output: OutputContract::Stdout,
        };

        let baseline = match staging.as_deref() {
            Some(staging) => {
                staging
                    .stage_inputs(&er_dir)
                    .with_context(|| format!("{command_name}: failed to stage its inputs"))?;
                if let Some(inputs) = scoped_inputs.as_deref() {
                    staging
                        .stage_scoped_inputs(inputs)
                        .with_context(|| format!("{command_name}: failed to stage its scope"))?;
                }
                super::job_commit::capture_baseline(&kind, scoped_stamp.is_some(), &staging.path())?
            }
            None => None,
        };

        let job_log = progress.clone();
        let outcome = sink
            .submit(JobSubmission {
                spec,
                limits,
                handle,
                progress,
                label: "background".to_string(),
            })
            .wait();
        let output = match outcome {
            Ok(output) => output,
            Err(JobError::TimedOut(limit)) => {
                return Err(er_agent::agent_run::timed_out(limit));
            }
            Err(JobError::Cancelled) => {
                return Err(er_agent::agent_run::cancelled());
            }
            Err(JobError::Spawn(error)) => {
                return Err(error).with_context(|| format!("Failed to run review ({agent_cmd})"));
            }
        };
        let stdout_lines: Vec<String> = output.stdout.lines().map(str::to_string).collect();
        let stderr_lines: Vec<String> = output.stderr.lines().map(str::to_string).collect();
        let status = output.status;

        if let Some(debug_args) = &debug_args {
            let debug_content = format!(
                "=== review agent command ===\ncommand: {} {}\nexit code: {}\n\n--- stdout ---\n{}\n\n--- stderr ---\n{}\n",
                agent_cmd,
                debug_args.join(" "),
                status
                    .code()
                    .map_or_else(|| "signal".to_string(), |c| c.to_string()),
                stdout_lines.join("\n"),
                stderr_lines.join("\n"),
            );
            let _ = std::fs::write(&debug_path, &debug_content);
        }

        if !status.success() {
            let stderr_snip = agent_stderr_snippet(&stderr_lines);
            if stderr_snip.to_lowercase().contains("not logged in")
                || stderr_snip.to_lowercase().contains("authentication")
                || stderr_snip.to_lowercase().contains("unauthorized")
                || stderr_snip.to_lowercase().contains("not authenticated")
            {
                anyhow::bail!(
                    "{command_name}: `{agent_cmd}` needs authentication. \
                     Run `{agent_cmd}` in a terminal to sign in, then retry. {stderr_snip}"
                );
            }
            if stderr_snip.is_empty() {
                anyhow::bail!(
                    "{command_name} failed (exit {:?}). See Settings → AI Hub if the \
                     provider CLI is missing or not signed in.",
                    status.code()
                );
            }
            anyhow::bail!("{command_name} failed: {stderr_snip}");
        }
        if kind == er_agent::prompts::IMPORTANCE_TASK_KIND {
            let proposal =
                er_core::config::RiskRuleProposal::from_reply(&output.text).ok_or_else(|| {
                    anyhow::anyhow!("{command_name}: the agent printed no importance table")
                })?;
            let before = crate::activity::risk_rules_snapshot(&store, &rules_key);
            proposal
                .commit_to_store(&rules_key, &store)
                .with_context(|| {
                    format!("{command_name}: failed to commit the importance table")
                })?;
            let changed = before != crate::activity::risk_rules_snapshot(&store, &rules_key);
            if let Some((owner, repo)) = (journals_rules && changed)
                .then(|| {
                    super::memory_condense::condense_repo(&*git, &repo_root, remote_repo.as_deref())
                })
                .flatten()
            {
                log_missed(
                    job_log.as_ref(),
                    crate::activity::journal_risk_rules(
                        &store,
                        &owner,
                        &repo,
                        crate::activity::user("rank_importance"),
                        Vec::new(),
                    ),
                );
            }
        }
        if kind == er_agent::memory_condense_prompt::MEMORY_CONDENSE_TASK_KIND {
            let commit = super::memory_condense::commit_from_reply(
                &output.text,
                &*git,
                &repo_root,
                remote_repo.as_deref(),
                &store,
                &super::memory_condense::feedback_authors(),
            )
            .with_context(|| format!("{command_name}: failed to commit its memory proposals"))?;
            log_missed(job_log.as_ref(), commit.missed);
        }
        if let Some(hw) = &host_write_diagram {
            let diagram = super::diagrams::validated_diagram_from_stdout(
                &output.stdout,
                is_stream_json,
                &hw.kind,
                &hw.diff_hash,
                hw.custom_prompt.as_deref(),
            )
            .with_context(|| format!("{command_name}: failed to validate its diagram sidecar"))?;
            let id = hw
                .output_path
                .file_stem()
                .and_then(|name| name.to_str())
                .context("diagram output file has no id")?;
            super::job_commit::commit_diagram(&diagram, id, &er_dir, &store)
                .with_context(|| format!("{command_name}: failed to commit its diagram sidecar"))?;
        }
        if let Some(staging) = staging.as_deref() {
            if scoped_stamp.is_some() {
                super::job_commit::commit_staged_scoped(
                    command_name.as_ref(),
                    &staging.path(),
                    &er_dir,
                    &store,
                )?;
                if let Some(slot) = &captured {
                    capture(
                        slot,
                        &staging.path(),
                        super::job_commit::scoped_evidence(command_name.as_ref(), &staging.path()),
                    );
                }
            } else {
                let report = super::job_commit::commit_staged(
                    &kind,
                    &staging.path(),
                    &er_dir,
                    baseline.as_ref(),
                    &store,
                )?;
                if let Some(slot) = captured.as_ref().filter(|_| offers_proposals(&kind)) {
                    capture(slot, &staging.path(), report.evidence.clone());
                }
                if let Some(notify) = proposals.filter(|_| offers_proposals(&kind)) {
                    let diff = std::fs::read_to_string(
                        std::path::Path::new(&staging.path())
                            .join(super::job_commit::job_contract(&kind).prepared_diff()),
                    )
                    .ok();
                    let committed = super::proposals_commit::commit_proposals(
                        &super::proposals_commit::ProposalRun {
                            store: &store,
                            git: &*git,
                            github: &*github,
                            repo_root: &repo_root,
                            work_dir,
                            remote_repo: remote_repo.as_deref(),
                            pr: pr_number,
                            flow: &kind,
                            label: &command_name,
                            diff: diff.as_deref(),
                            evidence: &report.evidence,
                            suggest_flagged,
                        },
                        &staging.path(),
                    );
                    for notice in committed.notices {
                        log_missed(job_log.as_ref(), Some(notice.clone()));
                        notify(notice, true);
                    }
                }
            }
        }
        let scope = er_store::Scope::dir(&er_dir)
            .with_context(|| format!("{command_name}: invalid bucket {er_dir}"))?;
        if let Some(stamp) = &scoped_stamp {
            er_store::kinds::scoped_stamp::stamp_scoped_overlay(
                &store,
                &scope,
                &command_name,
                stamp,
            )
            .with_context(|| format!("{command_name} failed to stamp its scoped overlay"))?;
        } else if command_name.as_ref() == "review"
            || command_name.as_ref() == "professor"
            || command_name.starts_with("expert-")
        {
            er_store::kinds::scoped_stamp::clear_full_run_artifacts(&store, &scope, &command_name)
                .with_context(|| format!("{command_name} failed to clear its old artifacts"))?;
        }
        Ok(output.text)
    }
}

pub(crate) fn background_job_kind(kind: &str) -> er_agent::job::JobKind {
    match kind {
        "" | "review" | "general" => er_agent::job::JobKind::Review,
        "triage" => er_agent::job::JobKind::Triage,
        "professor" => er_agent::job::JobKind::Professor,
        "tour" => er_agent::job::JobKind::Tour {
            filename: "tour.json".into(),
        },
        "questions" => er_agent::job::JobKind::Questions,
        "summary" => er_agent::job::JobKind::Summary,
        "validate" => er_agent::job::JobKind::ValidateReview,
        "validate-accepted" => er_agent::job::JobKind::ValidateAccepted,
        "validate-comments" => er_agent::job::JobKind::ValidateComments,
        other => match other.strip_prefix("expert:") {
            Some(id) => er_agent::job::JobKind::Expert(id.to_string()),
            None => er_agent::job::JobKind::Other(other.to_string()),
        },
    }
}

pub(crate) const CLONE_DENY_RULE: &str = "Bash(git clone*)";
pub(crate) const READ_ONLY_TOOL_CEILING: &[&str] = &["Read", "Glob", "Grep"];
pub(crate) const MCP_DENY_RULE: &str = "mcp__*";

// ADR 0143
pub(crate) const WRITABLE_TOOLS: &[&str] = &[
    "Read",
    "Write",
    "Edit",
    "Grep",
    "Glob",
    "Bash(cp .er/*)",
    "Bash(shasum*)",
    "Bash(sha256sum*)",
    "Bash(mkdir*)",
];

pub(crate) fn pr_fetch_rule(number: Option<u64>) -> Option<String> {
    let number = number?;
    Some(format!(
        "Bash(git fetch origin pull/{number}/head:refs/er/pr-{number})"
    ))
}

pub(crate) fn background_run_is_read_only(task_kind: &str, host_write_diagram: bool) -> bool {
    host_write_diagram || strict_read_only_label(task_kind).is_some()
}

pub(crate) fn strict_read_only_label(task_kind: &str) -> Option<&'static str> {
    match task_kind {
        er_agent::prompts::IMPORTANCE_TASK_KIND => Some("Importance"),
        er_agent::memory_condense_prompt::MEMORY_CONDENSE_TASK_KIND => Some("Memory condense"),
        er_agent::feedback_condense_prompt::FEEDBACK_CONDENSE_TASK_KIND => {
            Some("GitHub feedback replies")
        }
        er_agent::prompts::SETUP_DIGEST_TASK_KIND => Some("Setup digest"),
        er_agent::knowledge_refresh_prompt::KNOWLEDGE_REFRESH_TASK_KIND => {
            Some("Knowledge refresh")
        }
        _ => None,
    }
}

fn unknown_read_only_policy(label: &str) -> anyhow::Error {
    anyhow::anyhow!(
        "{label} is unavailable for custom CLI families because their read-only policy is unknown"
    )
}

pub(crate) fn read_only_run_label(
    task_kind: &str,
    host_write_diagram: bool,
) -> Option<&'static str> {
    if let Some(label) = strict_read_only_label(task_kind) {
        Some(label)
    } else if host_write_diagram {
        Some("Diagram")
    } else {
        None
    }
}

pub(crate) fn inject_claude_read_only_ceiling(args: &mut Vec<String>) {
    args.splice(
        0..0,
        [
            "--tools".to_string(),
            READ_ONLY_TOOL_CEILING.join(","),
            "--disallowedTools".to_string(),
            MCP_DENY_RULE.to_string(),
        ],
    );
}

pub(crate) const fn claude_allowed_tools(read_only: bool) -> &'static [&'static str] {
    if read_only {
        READ_ONLY_TOOL_CEILING
    } else {
        WRITABLE_TOOLS
    }
}

pub(crate) fn validate_strict_read_only_launch(
    label: &str,
    family: er_agent::argv::CliFamily,
    args: &[String],
    opencode_env: Option<&(String, String)>,
    trusted_codex_effort: Option<&str>,
) -> Result<()> {
    use er_agent::argv::CliFamily;
    let has = |flag: &str| {
        args.iter()
            .any(|arg| arg == flag || arg.starts_with(&format!("{flag}=")))
    };
    match family {
        CliFamily::Other => return Err(unknown_read_only_policy(label)),
        CliFamily::Codex => {
            let sandbox: Vec<_> = args
                .iter()
                .enumerate()
                .filter_map(|(i, arg)| {
                    if arg == "--sandbox" {
                        args.get(i + 1).map(String::as_str)
                    } else {
                        arg.strip_prefix("--sandbox=")
                    }
                })
                .collect();
            if sandbox.as_slice() != ["read-only"]
                || args.iter().any(|arg| arg.starts_with("-s"))
                || has("--full-auto")
                || has("--yolo")
                || has("--dangerously-bypass-approvals-and-sandbox")
            {
                anyhow::bail!(
                    "{label} requires one Codex --sandbox read-only option and no write grants or bypass flags"
                );
            }
            if args
                .iter()
                .filter(|a| a.as_str() == "--ignore-user-config")
                .count()
                != 1
            {
                anyhow::bail!("{label} requires the engine's Codex --ignore-user-config option");
            }
            let codex_config: Vec<_> = args
                .iter()
                .enumerate()
                .filter(|(_, arg)| arg.as_str() == "-c")
                .collect();
            if let Some(level) = trusted_codex_effort {
                if codex_config.len() != 1
                    || args.get(codex_config[0].0 + 1).map(String::as_str)
                        != Some(format!("model_reasoning_effort={level}").as_str())
                {
                    anyhow::bail!("{label} requires the engine's configured Codex effort override");
                }
            } else if !codex_config.is_empty() {
                anyhow::bail!("{label} rejects Codex config overrides");
            }
            if has("--config") {
                anyhow::bail!("{label} rejects Codex config overrides");
            }
        }
        CliFamily::Cursor => {
            if ["--force", "--yolo", "--config", "--settings"]
                .iter()
                .any(|flag| has(flag))
            {
                anyhow::bail!("{label} rejects Cursor force, yolo and config options");
            }
        }
        CliFamily::Claude => validate_claude_read_only_launch(label, args)?,
        CliFamily::OpenCode => {
            let Some((key, value)) = opencode_env else {
                anyhow::bail!(
                    "{label} requires the engine-generated OpenCode read-only permission"
                );
            };
            let parsed: serde_json::Value = serde_json::from_str(value).with_context(|| {
                format!("{label} received an invalid OpenCode permission policy")
            })?;
            if key != "OPENCODE_PERMISSION"
                || parsed.get("edit").and_then(serde_json::Value::as_str) != Some("deny")
                || parsed
                    .pointer("/bash/*")
                    .and_then(serde_json::Value::as_str)
                    != Some("deny")
            {
                anyhow::bail!(
                    "{label} requires the engine-generated OpenCode read-only permission"
                );
            }
        }
    }
    match er_agent::argv::read_only_launch_refusal(family, args) {
        Some(reason) => anyhow::bail!("{label} {reason}"),
        None => Ok(()),
    }
}

pub(crate) fn validate_strict_read_only_user_config(
    label: &str,
    family: er_agent::argv::CliFamily,
    args: &[String],
) -> Result<()> {
    use er_agent::argv::CliFamily;
    let has = |flag: &str| {
        args.iter()
            .any(|arg| arg == flag || arg.starts_with(&format!("{flag}=")))
    };
    match family {
        CliFamily::Other => return Err(unknown_read_only_policy(label)),
        CliFamily::Codex
            if args
                .iter()
                .any(|arg| arg.starts_with("-c") || arg.starts_with("-s"))
                || has("--config") =>
        {
            anyhow::bail!("{label} rejects configured Codex -c/-s and config overrides");
        }
        CliFamily::Codex => {
            let sandboxes: Vec<_> = args
                .iter()
                .enumerate()
                .filter_map(|(i, arg)| {
                    if arg == "--sandbox" {
                        args.get(i + 1).map(String::as_str)
                    } else {
                        arg.strip_prefix("--sandbox=")
                    }
                })
                .collect();
            if sandboxes.len() > 1 || sandboxes.iter().any(|value| *value != "read-only") {
                anyhow::bail!("{label} rejects writable or duplicate Codex sandbox options");
            }
        }
        CliFamily::Cursor
            if ["--force", "--yolo", "--add-dir", "--config", "--settings"]
                .iter()
                .any(|flag| has(flag)) =>
        {
            anyhow::bail!("{label} rejects Cursor write and config overrides");
        }
        CliFamily::Claude => validate_claude_read_only_user_config(label, args)?,
        CliFamily::OpenCode
            if ["--permission", "--config", "-c", "--agent"]
                .iter()
                .any(|flag| has(flag)) =>
        {
            anyhow::bail!("{label} rejects OpenCode permission/config overrides");
        }
        _ => {}
    }
    Ok(())
}

pub(crate) fn validate_claude_read_only_launch(label: &str, args: &[String]) -> Result<()> {
    let has = |flag: &str| {
        args.iter()
            .any(|arg| arg == flag || arg.starts_with(&format!("{flag}=")))
    };
    let has_split = |flag: &str| {
        args.iter()
            .enumerate()
            .any(|(i, arg)| arg == flag && args.get(i + 1).is_some())
    };
    let values = |flag: &str| -> Vec<&str> {
        args.iter()
            .enumerate()
            .filter_map(|(i, arg)| {
                if arg == flag {
                    args.get(i + 1).map(String::as_str)
                } else {
                    arg.strip_prefix(&format!("{flag}="))
                }
            })
            .collect()
    };
    let tools = values("--tools");
    if tools.len() != 1
        || tools[0] != READ_ONLY_TOOL_CEILING.join(",")
        || args
            .iter()
            .filter(|arg| *arg == "--tools" || arg.starts_with("--tools="))
            .count()
            != 1
        || !values("--disallowedTools").contains(&MCP_DENY_RULE)
    {
        anyhow::bail!("{label} requires the engine's Claude read-only tool ceiling and MCP denial");
    }
    for flag in ["--allowedTools", "--allowed-tools"] {
        if values(flag)
            .iter()
            .any(|tool| !READ_ONLY_TOOL_CEILING.contains(tool))
        {
            anyhow::bail!("{label} rejects Claude tool autoapproval outside its read-only ceiling");
        }
    }
    for flag in ["--disallowedTools", "--disallowed-tools"] {
        if values(flag)
            .iter()
            .any(|rule| ![MCP_DENY_RULE, CLONE_DENY_RULE].contains(rule))
        {
            anyhow::bail!("{label} rejects unexpected Claude tool-denial overrides");
        }
    }
    let overrides = [
        "--permission-mode",
        "--dangerously-skip-permissions",
        "--allow-dangerously-skip-permissions",
        "--settings",
        "--plugin-dir",
    ];
    // ADR 0143
    let sources = args
        .iter()
        .filter(|arg| *arg == "--setting-sources" || arg.starts_with("--setting-sources="))
        .count();
    if sources > 1 || (sources == 1 && values("--setting-sources") != ["user"]) {
        anyhow::bail!("{label} rejects Claude permission and tool-list overrides");
    }
    if overrides.iter().any(|flag| has(flag) || has_split(flag)) {
        anyhow::bail!("{label} rejects Claude permission and tool-list overrides");
    }
    Ok(())
}

pub(crate) fn validate_claude_read_only_user_config(label: &str, args: &[String]) -> Result<()> {
    let has = |flag: &str| {
        args.iter()
            .any(|arg| arg == flag || arg.starts_with(&format!("{flag}=")))
    };
    if [
        "--permission-mode",
        "--dangerously-skip-permissions",
        "--allow-dangerously-skip-permissions",
        "--allowedTools",
        "--allowed-tools",
        "--tools",
        "--disallowedTools",
        "--disallowed-tools",
        "--settings",
        "--setting-sources",
        "--plugin-dir",
    ]
    .iter()
    .any(|flag| has(flag))
    {
        anyhow::bail!("{label} rejects Claude permission and tool-list overrides");
    }
    Ok(())
}

pub(crate) fn debug_agent_log_enabled() -> bool {
    debug_flag_on(std::env::var("ER_DEBUG").ok().as_deref())
}

fn debug_flag_on(value: Option<&str>) -> bool {
    matches!(value, Some("1" | "true"))
}

pub(crate) fn agent_stderr_snippet(stderr_lines: &[String]) -> String {
    const MAX_CHARS: usize = 280;
    let lines: Vec<_> = stderr_lines
        .iter()
        .map(|line| line.trim())
        .filter(|line| !line.is_empty())
        .collect();
    let is_error = |line: &&str| {
        line.trim_start()
            .get(..6)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("error:"))
    };
    let is_auth_error = |line: &&str| {
        let lower = line.to_ascii_lowercase();
        [
            "authentication",
            "not logged in",
            "not authenticated",
            "unauthorized",
        ]
        .iter()
        .any(|marker| lower.contains(marker))
    };
    let start = lines
        .iter()
        .rposition(is_error)
        .or_else(|| lines.iter().rposition(is_auth_error));
    let (snippet, keep_start) = if let Some(start) = start {
        (lines[start..].join("\n"), true)
    } else {
        (lines.join("\n"), false)
    };
    let chars: Vec<_> = snippet.chars().collect();
    if chars.len() <= MAX_CHARS {
        return snippet;
    }
    if keep_start {
        chars.iter().take(MAX_CHARS - 1).collect::<String>() + "…"
    } else {
        "…".to_string()
            + &chars
                .iter()
                .skip(chars.len() - (MAX_CHARS - 1))
                .collect::<String>()
    }
}

#[cfg(test)]
#[cfg(unix)]
mod tests {
    use super::*;
    use er_agent::jobs::{JobResult, JobTicket};
    use std::os::unix::process::ExitStatusExt;
    use std::sync::Mutex;

    const DIFF: &str = "diff --git a/a.rs b/a.rs\n--- a/a.rs\n+++ b/a.rs\n@@ -1 +1 @@\n-a\n+b\n";

    struct RecordingSink {
        specs: Mutex<Vec<JobSpec>>,
        outputs: Vec<(&'static str, String)>,
        stdout: String,
    }

    impl JobSink for RecordingSink {
        fn submit(&self, job: JobSubmission) -> JobTicket {
            let staging = job
                .spec
                .provider
                .env
                .iter()
                .find(|(key, _)| key == "ER_JOB_STAGING")
                .map(|(_, dir)| std::path::PathBuf::from(dir));
            if let Some(dir) = staging {
                for (name, body) in &self.outputs {
                    std::fs::write(dir.join(name), body).unwrap();
                }
            }
            let text =
                er_agent::decode::decode_final_text(&self.stdout, job.spec.provider.protocol);
            self.specs.lock().unwrap().push(job.spec);
            let (tx, rx) = std::sync::mpsc::channel::<JobResult>();
            let _ = tx.send(Ok(er_agent::job::JobOutput {
                text,
                stdout: self.stdout.clone(),
                stderr: String::new(),
                status: std::process::ExitStatus::from_raw(0),
            }));
            JobTicket::new(er_agent::jobs::JobId::next(), rx)
        }
    }

    fn bucket(tmp: &std::path::Path) -> (std::path::PathBuf, BackgroundTaskTarget) {
        let bucket = tmp.join("bucket");
        std::fs::create_dir_all(&bucket).unwrap();
        std::fs::write(bucket.join("diff-tmp"), DIFF).unwrap();
        std::fs::write(
            bucket.join(".diff-tmp.sha256"),
            er_core::hash::compute_diff_hash(DIFF),
        )
        .unwrap();
        let target = BackgroundTaskTarget {
            repo_root: tmp.to_string_lossy().to_string(),
            er_dir: bucket.to_string_lossy().to_string(),
            branch_label: "feat".into(),
            base_branch: "main".into(),
            scope: "branch".into(),
            pr_number: None,
            remote_repo: None,
            managed_local: false,
        };
        (bucket, target)
    }

    fn claude_config() -> ErConfig {
        let mut config = ErConfig::default();
        config.ai_hub.providers.clear();
        config.agent.command = "claude".into();
        config.agent.args = vec!["--print".into(), "{prompt}".into()];
        config
    }

    fn limits() -> JobLimits {
        JobLimits {
            slot_cap: 1,
            ceiling: 1,
            retry: er_agent::job::RetryPolicy::none(),
        }
    }

    fn review_outputs(hash: &str) -> Vec<(&'static str, String)> {
        vec![
            (
                "review.json",
                format!(r#"{{"version":1,"diff_hash":"{hash}","files":{{}}}}"#),
            ),
            (
                "order.json",
                format!(r#"{{"version":1,"diff_hash":"{hash}","order":[],"groups":{{}}}}"#),
            ),
            (
                "checklist.json",
                format!(r#"{{"version":1,"diff_hash":"{hash}","items":[]}}"#),
            ),
            ("summary.md", "summary\n".to_string()),
        ]
    }

    #[test]
    fn a_scoped_job_without_staging_is_refused() {
        let tmp = tempfile::tempdir().unwrap();
        let (_bucket, target) = bucket(tmp.path());
        er_store::root::with_test_storage_root(tmp.path(), || {
            let config = claude_config();
            let inputs = er_core::prepared_diff::ScopedInputs::new(DIFF, &["a.rs".to_string()]);
            let refused = StageJob::prepare(
                StageJobRequest {
                    kind: "review",
                    command_name: "review",
                    target: &target,
                    execution_root: None,
                    prompt: String::new(),
                    prepared_diff: true,
                    host_write_diagram: None,
                    scoped_stamp: None,
                    scoped_inputs: Some(Arc::new(inputs)),
                    staging: None,
                    config: &config,
                    selection: &AiSelection::default(),
                },
                &er_github::ports::Ports::for_test().git,
                &er_github::ports::Ports::for_test().github,
            );
            assert!(refused.is_err(), "a scoped job ran on the full diff");
        });
    }

    #[test]
    fn a_stage_job_runs_through_the_sink_and_commits_without_the_app() {
        let tmp = tempfile::tempdir().unwrap();
        let (bucket, target) = bucket(tmp.path());
        let bucket_path = target.er_dir.clone();
        er_store::root::with_test_storage_root(tmp.path(), || {
            let config = claude_config();
            let (staging, prompt) = staging_for(
                "review",
                format!("Write the review into '{bucket_path}'"),
                &bucket_path,
            )
            .unwrap();
            let job = StageJob::prepare(
                StageJobRequest {
                    kind: "review",
                    command_name: "review",
                    target: &target,
                    execution_root: None,
                    prompt,
                    prepared_diff: true,
                    host_write_diagram: None,
                    scoped_stamp: None,
                    scoped_inputs: None,
                    staging,
                    config: &config,
                    selection: &AiSelection::default(),
                },
                &er_github::ports::Ports::for_test().git,
                &er_github::ports::Ports::for_test().github,
            )
            .unwrap();
            let sink = RecordingSink {
                specs: Mutex::new(Vec::new()),
                outputs: review_outputs(&er_core::hash::compute_diff_hash(DIFF)),
                stdout: String::new(),
            };

            job.run(&sink, limits(), AgentRunHandle::new(), None)
                .unwrap();

            let specs = sink.specs.lock().unwrap();
            assert_eq!(specs.len(), 1, "the job bypassed the sink");
            let spec = &specs[0];
            assert_eq!(spec.kind, er_agent::job::JobKind::Review);
            assert!(spec.provider.strips_github_token());
            assert_eq!(spec.work_dir, target.repo_root);
            let staging = spec
                .provider
                .env
                .iter()
                .find_map(|(key, dir)| (key == "ER_JOB_STAGING").then_some(dir.clone()))
                .expect("the spec names no staging");
            assert!(
                spec.provider.args.contains(&format!("--add-dir={staging}")),
                "{:?}",
                spec.provider.args
            );
            assert!(spec.prompt.contains(&staging), "{}", spec.prompt);
            assert!(!spec.prompt.contains(&bucket_path), "{}", spec.prompt);
            for name in ["review.json", "order.json", "checklist.json", "summary.md"] {
                assert!(bucket.join(name).is_file(), "{name} was not committed");
            }
            assert!(
                !std::path::Path::new(&staging).exists(),
                "staging outlived the job"
            );
        });
    }

    fn run_review_with_proposals(
        tmp: &std::path::Path,
        proposals: &str,
    ) -> (Result<()>, Vec<String>) {
        let (_bucket, target) = bucket(tmp);
        let bucket_path = target.er_dir.clone();
        er_store::root::with_test_storage_root(tmp, || {
            let config = claude_config();
            let (staging, prompt) =
                staging_for("review", "review it".to_string(), &bucket_path).unwrap();
            let git: Arc<dyn Git> = Arc::new(
                er_git::FakeGit::default()
                    .with_remote_url(Ok("git@github.com:northwind/ledger.git".to_string())),
            );
            let github: Arc<dyn GitHub> = Arc::new(er_github::FakeGitHub::default());
            let told = Arc::new(Mutex::new(Vec::new()));
            let heard = Arc::clone(&told);
            let job = StageJob::prepare(
                StageJobRequest {
                    kind: "review",
                    command_name: "review",
                    target: &target,
                    execution_root: None,
                    prompt,
                    prepared_diff: true,
                    host_write_diagram: None,
                    scoped_stamp: None,
                    scoped_inputs: None,
                    staging,
                    config: &config,
                    selection: &AiSelection::default(),
                },
                &git,
                &github,
            )
            .unwrap()
            .committing_proposals(Arc::new(move |message, _| {
                heard.lock().unwrap().push(message);
            }));
            let mut outputs = review_outputs(&er_core::hash::compute_diff_hash(DIFF));
            outputs.push((er_core::proposals::PROPOSALS_FILE, proposals.to_string()));
            let sink = RecordingSink {
                specs: Mutex::new(Vec::new()),
                outputs,
                stdout: String::new(),
            };
            let result = job.run(&sink, limits(), AgentRunHandle::new(), None);
            let told = told.lock().unwrap().clone();
            (result, told)
        })
    }

    #[test]
    fn a_review_whose_proposals_file_is_broken_still_succeeds_and_tells_a_notice() {
        let tmp = tempfile::tempdir().unwrap();

        let (result, told) = run_review_with_proposals(tmp.path(), "{ not json");

        result.unwrap();
        assert!(tmp.path().join("bucket/review.json").is_file());
        assert_eq!(told.len(), 1, "{told:?}");
        assert!(
            told[0].contains(er_core::proposals::PROPOSALS_FILE),
            "{told:?}"
        );
        let journal = er_store::root::with_test_storage_root(tmp.path(), || {
            er_store::kinds::activity::load_journal(
                "northwind",
                "ledger",
                &er_store::layout::store(),
            )
        })
        .unwrap();
        assert_eq!(journal.entries.len(), 1);
        assert_eq!(
            journal.entries[0].result,
            er_core::activity::ActivityResult::Invalid
        );
    }

    #[test]
    fn a_review_commits_its_proposals_after_its_sidecars() {
        let tmp = tempfile::tempdir().unwrap();
        let proposals = serde_json::json!({
            "knowledge": [{
                "body": "# Refunds\nRefunds reverse a posted transfer.",
                "reason": "No doc covers refunds"
            }]
        })
        .to_string();

        let (result, told) = run_review_with_proposals(tmp.path(), &proposals);

        result.unwrap();
        assert!(told.is_empty(), "{told:?}");
        let knowledge = er_store::root::with_test_storage_root(tmp.path(), || {
            er_store::kinds::knowledge::read_knowledge(
                "northwind",
                "ledger",
                &er_store::layout::store(),
            )
        })
        .unwrap()
        .unwrap();
        assert_eq!(knowledge.pending.len(), 1);
        assert_eq!(
            knowledge.pending[0].from.trigger,
            er_core::knowledge::ProposalTrigger::ReviewRun
        );
    }

    #[test]
    fn a_job_not_told_to_commit_proposals_leaves_them_alone() {
        let tmp = tempfile::tempdir().unwrap();
        let (_bucket, target) = bucket(tmp.path());
        let bucket_path = target.er_dir.clone();
        er_store::root::with_test_storage_root(tmp.path(), || {
            let config = claude_config();
            let (staging, prompt) =
                staging_for("review", "review it".to_string(), &bucket_path).unwrap();
            let git: Arc<dyn Git> = Arc::new(
                er_git::FakeGit::default()
                    .with_remote_url(Ok("git@github.com:northwind/ledger.git".to_string())),
            );
            let github: Arc<dyn GitHub> = Arc::new(er_github::FakeGitHub::default());
            let job = StageJob::prepare(
                StageJobRequest {
                    kind: "review",
                    command_name: "review",
                    target: &target,
                    execution_root: None,
                    prompt,
                    prepared_diff: true,
                    host_write_diagram: None,
                    scoped_stamp: None,
                    scoped_inputs: None,
                    staging,
                    config: &config,
                    selection: &AiSelection::default(),
                },
                &git,
                &github,
            )
            .unwrap();
            let mut outputs = review_outputs(&er_core::hash::compute_diff_hash(DIFF));
            outputs.push((er_core::proposals::PROPOSALS_FILE, "{ not json".to_string()));
            let sink = RecordingSink {
                specs: Mutex::new(Vec::new()),
                outputs,
                stdout: String::new(),
            };
            job.run(&sink, limits(), AgentRunHandle::new(), None)
                .unwrap();
            assert!(er_store::kinds::activity::load_journal(
                "northwind",
                "ledger",
                &er_store::layout::store()
            )
            .is_none());
        });
    }

    fn spawned_review_args(
        tmp: &std::path::Path,
        edit: fn(&mut BackgroundTaskTarget),
    ) -> Vec<String> {
        let (_bucket, mut target) = bucket(tmp);
        edit(&mut target);
        let bucket_path = target.er_dir.clone();
        er_store::root::with_test_storage_root(tmp, || {
            let config = claude_config();
            let (staging, prompt) =
                staging_for("review", "review it".to_string(), &bucket_path).unwrap();
            let ports = er_github::ports::Ports::for_test();
            let job = StageJob::prepare(
                StageJobRequest {
                    kind: "review",
                    command_name: "review",
                    target: &target,
                    execution_root: Some(target.repo_root.clone()),
                    prompt,
                    prepared_diff: true,
                    host_write_diagram: None,
                    scoped_stamp: None,
                    scoped_inputs: None,
                    staging,
                    config: &config,
                    selection: &AiSelection::default(),
                },
                &ports.git,
                &ports.github,
            )
            .unwrap();
            let sink = RecordingSink {
                specs: Mutex::new(Vec::new()),
                outputs: review_outputs(&er_core::hash::compute_diff_hash(DIFF)),
                stdout: String::new(),
            };
            job.run(&sink, limits(), AgentRunHandle::new(), None)
                .unwrap();
            let specs = sink.specs.lock().unwrap();
            specs[0].provider.args.clone()
        })
    }

    fn allowed_rules(args: &[String]) -> Vec<&str> {
        args.windows(2)
            .filter(|pair| pair[0] == "--allowedTools")
            .map(|pair| pair[1].as_str())
            .collect()
    }

    #[test]
    fn a_review_job_pre_approves_no_command_that_runs_another() {
        let tmp = tempfile::tempdir().unwrap();
        let args = spawned_review_args(tmp.path(), |_| {});
        let rules = allowed_rules(&args);
        for rule in &rules {
            assert!(
                !["awk", "gh", "rg", "grep", "git"]
                    .iter()
                    .any(|tool| rule.starts_with(&format!("Bash({tool}"))),
                "pre-approved {rule}"
            );
        }
        for tool in ["Read", "Write", "Edit", "Grep", "Glob"] {
            assert!(rules.contains(&tool), "{tool} is missing from {rules:?}");
        }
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
    }

    #[test]
    fn a_review_job_may_fetch_only_its_own_pr_and_with_no_other_option() {
        let tmp = tempfile::tempdir().unwrap();
        let fetches = |edit: fn(&mut BackgroundTaskTarget)| {
            let args = spawned_review_args(tmp.path(), edit);
            allowed_rules(&args)
                .into_iter()
                .filter(|rule| rule.contains("fetch"))
                .map(str::to_string)
                .collect::<Vec<_>>()
        };
        let allowed = fetches(|target| {
            target.pr_number = Some(7);
            target.branch_label = "pr-7".into();
        });
        let note = er_agent::prompts::reviewed_ref_section("some-head", Some(7));
        let asked: Vec<String> = note
            .split('`')
            .filter(|part| part.starts_with("git fetch"))
            .map(|command| format!("Bash({command})"))
            .collect();
        assert_eq!(asked, allowed);
        assert_eq!(allowed, ["Bash(git fetch origin pull/7/head:refs/er/pr-7)"]);
        assert!(fetches(|_| {}).is_empty());
    }

    #[test]
    fn a_read_only_launch_accepts_user_settings_and_nothing_wider() {
        let launch = |extra: &[&str]| {
            let mut args = strings(&["--print", "{prompt}"]);
            inject_claude_read_only_ceiling(&mut args);
            args.extend(strings(extra));
            validate_claude_read_only_launch("Diagram", &args)
        };
        launch(&["--setting-sources", "user"]).expect("the engine's own source list");
        for refused in [
            &["--setting-sources", "user,project"][..],
            &["--setting-sources=project"],
            &["--setting-sources", "user", "--setting-sources", "local"],
            &["--setting-sources"],
        ] {
            assert!(launch(refused).is_err(), "{refused:?} was accepted");
        }
    }

    #[test]
    fn a_host_written_diagram_reaches_the_sink_read_only() {
        let tmp = tempfile::tempdir().unwrap();
        let (_bucket, target) = bucket(tmp.path());
        er_store::root::with_test_storage_root(tmp.path(), || {
            let config = claude_config();
            let job = StageJob::prepare(
                StageJobRequest {
                    kind: "diagram:flow",
                    command_name: "diagram",
                    target: &target,
                    execution_root: None,
                    prompt: "draw".into(),
                    prepared_diff: true,
                    host_write_diagram: Some(HostWriteDiagram {
                        output_path: tmp.path().join("diagrams/d1.json"),
                        kind: "flow".into(),
                        diff_hash: er_core::hash::compute_diff_hash(DIFF),
                        custom_prompt: None,
                    }),
                    scoped_stamp: None,
                    scoped_inputs: None,
                    staging: None,
                    config: &config,
                    selection: &AiSelection::default(),
                },
                &er_github::ports::Ports::for_test().git,
                &er_github::ports::Ports::for_test().github,
            )
            .unwrap();
            let sink = RecordingSink {
                specs: Mutex::new(Vec::new()),
                outputs: Vec::new(),
                stdout: String::new(),
            };

            let _ = job.run(&sink, limits(), AgentRunHandle::new(), None);

            let specs = sink.specs.lock().unwrap();
            let args = &specs.first().expect("nothing was submitted").provider.args;
            let values = |flag: &str| -> Vec<&str> {
                args.iter()
                    .enumerate()
                    .filter(|(_, arg)| *arg == flag)
                    .filter_map(|(i, _)| args.get(i + 1).map(String::as_str))
                    .collect()
            };
            assert_eq!(values("--allowedTools"), READ_ONLY_TOOL_CEILING, "{args:?}");
            assert_eq!(values("--tools"), ["Read,Glob,Grep"], "{args:?}");
            assert_eq!(values("--setting-sources"), ["user"], "{args:?}");
            assert!(
                !args.iter().any(|arg| arg.starts_with("--tools=")),
                "{args:?}"
            );
            assert!(
                values("--disallowedTools").contains(&MCP_DENY_RULE),
                "{args:?}"
            );
            assert!(
                !args
                    .iter()
                    .any(|arg| arg.starts_with("--append-system-prompt")),
                "{args:?}"
            );
            validate_claude_read_only_launch("Diagram", args).expect("the spawned diagram argv");
        });
    }

    #[test]
    fn the_debug_transcript_is_not_a_registered_kind() {
        assert!(crate::store_registry::registry()
            .kind_for(std::path::Path::new(DEBUG_LOG_FILE))
            .is_none());
    }

    #[test]
    fn importance_commits_the_table_from_the_decoded_stream_json_result_not_raw_stdout() {
        let tmp = tempfile::tempdir().unwrap();
        let (_bucket, target) = bucket(tmp.path());
        let ports = er_github::ports::Ports::for_test();
        let repo = er_git::slug::rules_key(&*ports.git, &target.repo_root, None);
        er_store::root::with_test_storage_root(tmp.path(), || {
            let config = claude_config();
            let job = StageJob::prepare(
                StageJobRequest {
                    kind: er_agent::prompts::IMPORTANCE_TASK_KIND,
                    command_name: "importance",
                    target: &target,
                    execution_root: None,
                    prompt: "rank".into(),
                    prepared_diff: true,
                    host_write_diagram: None,
                    scoped_stamp: None,
                    scoped_inputs: None,
                    staging: None,
                    config: &config,
                    selection: &AiSelection::default(),
                },
                &ports.git,
                &ports.github,
            )
            .unwrap();
            assert!(job.is_stream_json());
            let reply = format!(
                "{}\n{}\n{}",
                er_core::risk_rules::IMPORTANCE_JSON_BEGIN,
                serde_json::json!({
                    "repo": repo,
                    "default": "low",
                    "rules": {},
                    "report": "ranked",
                }),
                er_core::risk_rules::IMPORTANCE_JSON_END,
            );
            let stdout = format!(
                "{}\n{}\n",
                serde_json::json!({"type": "system", "subtype": "init"}),
                serde_json::json!({"type": "result", "result": reply}),
            );
            assert!(
                er_core::config::RiskRuleProposal::from_reply(&stdout).is_none(),
                "the raw stream-json stdout must not parse as a table"
            );
            let sink = RecordingSink {
                specs: Mutex::new(Vec::new()),
                outputs: Vec::new(),
                stdout,
            };

            job.run(&sink, limits(), AgentRunHandle::new(), None)
                .unwrap();

            let stored = er_store::kinds::risk_rules::load_risk_rules_artifact(
                &repo,
                &er_store::layout::store(),
            )
            .expect("the importance table was not committed under the repo's rules key");
            assert_eq!(stored.table.default.as_deref(), Some("low"));
        });
    }

    fn importance_job(target: &BackgroundTaskTarget, repo: &str, default: &str) -> Result<()> {
        let ports = er_github::ports::Ports::for_test();
        let config = claude_config();
        let job = StageJob::prepare(
            StageJobRequest {
                kind: er_agent::prompts::IMPORTANCE_TASK_KIND,
                command_name: "importance",
                target,
                execution_root: None,
                prompt: "rank".into(),
                prepared_diff: true,
                host_write_diagram: None,
                scoped_stamp: None,
                scoped_inputs: None,
                staging: None,
                config: &config,
                selection: &AiSelection::default(),
            },
            &ports.git,
            &ports.github,
        )?;
        let reply = format!(
            "{}\n{}\n{}",
            er_core::risk_rules::IMPORTANCE_JSON_BEGIN,
            serde_json::json!({"repo": repo, "default": default, "rules": {}}),
            er_core::risk_rules::IMPORTANCE_JSON_END,
        );
        let sink = RecordingSink {
            specs: Mutex::new(Vec::new()),
            outputs: Vec::new(),
            stdout: format!(
                "{}\n",
                serde_json::json!({"type": "result", "result": reply})
            ),
        };
        job.run(&sink, limits(), AgentRunHandle::new(), None)
    }

    #[test]
    fn a_ranked_importance_table_is_journaled_once_and_a_setup_one_is_left_to_setup() {
        use er_core::activity::{ActivityArea, ActivityResult, ActivityTrigger};
        let tmp = tempfile::tempdir().unwrap();
        let (_bucket, mut target) = bucket(tmp.path());
        target.remote_repo = Some("northwind/ledger".into());
        let ports = er_github::ports::Ports::for_test();
        let repo = er_git::slug::rules_key(&*ports.git, &target.repo_root, None);
        er_store::root::with_test_storage_root(tmp.path(), || {
            let store = er_store::layout::store();
            importance_job(&target, &repo, "low").unwrap();
            importance_job(&target, &repo, "low").unwrap();
            let entry = crate::activity::tests::only_entry(&store, "northwind", "ledger");
            assert_eq!(entry.area, ActivityArea::Setup);
            assert_eq!(entry.change.kind, "risk_rules_written");
            assert_eq!(
                entry.trigger,
                ActivityTrigger::User {
                    action: "rank_importance".into()
                }
            );
            assert_eq!(entry.result, ActivityResult::Applied);
            target.scope = er_agent::prompts::SETUP_TASK_KIND.into();
            importance_job(&target, &repo, "high").unwrap();
            assert_eq!(
                crate::activity::tests::entries(&store, "northwind", "ledger").len(),
                1
            );
        });
    }

    fn memory_condense_job(
        tmp: &std::path::Path,
        stdout: String,
        ports: &er_github::ports::Ports,
    ) -> Result<()> {
        let (_bucket, mut target) = bucket(tmp);
        target.remote_repo = Some("northwind/ledger".into());
        let config = claude_config();
        let job = StageJob::prepare(
            StageJobRequest {
                kind: er_agent::memory_condense_prompt::MEMORY_CONDENSE_TASK_KIND,
                command_name: "memory-condense",
                target: &target,
                execution_root: None,
                prompt: "condense".into(),
                prepared_diff: false,
                host_write_diagram: None,
                scoped_stamp: None,
                scoped_inputs: None,
                staging: None,
                config: &config,
                selection: &AiSelection::default(),
            },
            &ports.git,
            &ports.github,
        )?;
        let sink = RecordingSink {
            specs: Mutex::new(Vec::new()),
            outputs: Vec::new(),
            stdout,
        };
        job.run(&sink, limits(), AgentRunHandle::new(), None)
    }

    fn stream_result(text: &str) -> String {
        format!(
            "{}\n{}\n",
            serde_json::json!({"type": "system", "subtype": "init"}),
            serde_json::json!({"type": "result", "result": text}),
        )
    }

    #[test]
    fn a_memory_condense_reply_lands_a_disabled_entry_and_one_without_a_block_fails() {
        let tmp = tempfile::tempdir().unwrap();
        let ports = er_github::ports::Ports::for_test();
        er_store::root::with_test_storage_root(tmp.path(), || {
            let store = er_store::layout::store();
            crate::agent_jobs::memory_condense::tests::seed_prs(&store, &[3, 5, 8]);
            let failed = memory_condense_job(tmp.path(), stream_result("no block here"), &ports);
            let message = format!("{:#}", failed.unwrap_err());
            assert!(message.contains("memory proposal block"), "{message}");
            assert!(er_store::kinds::memory::load_memory("northwind", "ledger", &store).is_none());

            let reply = format!(
                "{}\n{}\n{}",
                er_core::memory_condense::MEMORY_CONDENSE_JSON_BEGIN,
                serde_json::json!({"proposals": [
                    {"repeat_key": "rk-overflow", "text": "Ledger sums are bounded."}
                ]}),
                er_core::memory_condense::MEMORY_CONDENSE_JSON_END,
            );
            memory_condense_job(tmp.path(), stream_result(&reply), &ports).unwrap();
            let memory = er_store::kinds::memory::load_memory("northwind", "ledger", &store)
                .expect("the condense job committed no memory");
            assert_eq!(memory.entries.len(), 1);
            assert_eq!(memory.entries[0].text, "Ledger sums are bounded.");
            assert!(!memory.entries[0].enabled);
        });
    }

    fn assert_importance_refuses(
        family: CliFamily,
        valid_launch: &[&str],
        opencode_env: Option<(String, String)>,
        overrides: &[&[&str]],
    ) {
        let owned = |args: &[&str]| {
            args.iter()
                .map(|arg| (*arg).to_string())
                .collect::<Vec<_>>()
        };
        validate_strict_read_only_launch(
            "Importance",
            family,
            &owned(valid_launch),
            opencode_env.as_ref(),
            None,
        )
        .expect("the engine's own launch must pass");
        for flags in overrides {
            assert!(
                validate_strict_read_only_user_config("Importance", family, &owned(flags)).is_err(),
                "{family:?} config accepted {flags:?}"
            );
            let mut launch = owned(valid_launch);
            launch.extend(owned(flags));
            assert!(
                validate_strict_read_only_launch(
                    "Importance",
                    family,
                    &launch,
                    opencode_env.as_ref(),
                    None
                )
                .is_err(),
                "{family:?} launch accepted {flags:?}"
            );
        }
    }

    #[test]
    fn importance_refuses_claude_permission_and_tool_overrides() {
        let tools = READ_ONLY_TOOL_CEILING.join(",");
        assert_importance_refuses(
            CliFamily::Claude,
            &["--tools", &tools, "--disallowedTools", MCP_DENY_RULE],
            None,
            &[
                &["--dangerously-skip-permissions"],
                &["--permission-mode", "bypassPermissions"],
                &["--allowedTools", "Write"],
                &["--settings", "/tmp/settings.json"],
            ],
        );
    }

    fn strings(args: &[&str]) -> Vec<String> {
        args.iter().map(|arg| (*arg).to_string()).collect()
    }

    fn diagram_request<'a>(
        tmp: &std::path::Path,
        target: &'a BackgroundTaskTarget,
        config: &'a ErConfig,
        selection: &'a AiSelection,
    ) -> StageJobRequest<'a> {
        StageJobRequest {
            kind: "diagram:flow",
            command_name: "diagram",
            target,
            execution_root: None,
            prompt: "draw".into(),
            prepared_diff: true,
            host_write_diagram: Some(HostWriteDiagram {
                output_path: tmp.join("diagrams/d1.json"),
                kind: "flow".into(),
                diff_hash: er_core::hash::compute_diff_hash(DIFF),
                custom_prompt: None,
            }),
            scoped_stamp: None,
            scoped_inputs: None,
            staging: None,
            config,
            selection,
        }
    }

    #[test]
    fn a_host_written_diagram_on_claude_refuses_a_configured_tool_override() {
        let tmp = tempfile::tempdir().unwrap();
        let (_bucket, target) = bucket(tmp.path());
        er_store::root::with_test_storage_root(tmp.path(), || {
            let mut config = claude_config();
            config.agent.args = strings(&["--tools", "Read,Write", "--print", "{prompt}"]);
            let selection = AiSelection::default();
            let ports = er_github::ports::Ports::for_test();
            let Err(err) = StageJob::prepare(
                diagram_request(tmp.path(), &target, &config, &selection),
                &ports.git,
                &ports.github,
            ) else {
                panic!("a configured --tools widened the diagram ceiling");
            };
            assert_eq!(
                err.to_string(),
                "Diagram rejects Claude permission and tool-list overrides"
            );
        });
    }

    #[test]
    fn readonly_branches_share_the_ceiling() {
        assert_eq!(claude_allowed_tools(true), READ_ONLY_TOOL_CEILING);
        for tool in READ_ONLY_TOOL_CEILING {
            assert!(
                !["Write", "Edit", "NotebookEdit"].contains(tool) && !tool.starts_with("Bash"),
                "{tool} widens the read-only ceiling"
            );
        }
    }

    #[test]
    fn read_only_label_matches_read_only_switch() {
        for (kind, host_write, label) in [
            (
                er_agent::prompts::IMPORTANCE_TASK_KIND,
                false,
                Some("Importance"),
            ),
            ("diagram:flow", true, Some("Diagram")),
            (
                er_agent::memory_condense_prompt::MEMORY_CONDENSE_TASK_KIND,
                false,
                Some("Memory condense"),
            ),
            (
                er_agent::feedback_condense_prompt::FEEDBACK_CONDENSE_TASK_KIND,
                false,
                Some("GitHub feedback replies"),
            ),
            ("review", false, None),
            ("expert:security", false, None),
        ] {
            assert_eq!(read_only_run_label(kind, host_write), label, "{kind}");
            assert_eq!(
                read_only_run_label(kind, host_write).is_some(),
                background_run_is_read_only(kind, host_write),
                "{kind}"
            );
        }
    }

    #[test]
    fn memory_condense_takes_the_strict_read_only_policy() {
        let label =
            strict_read_only_label(er_agent::memory_condense_prompt::MEMORY_CONDENSE_TASK_KIND)
                .unwrap();
        let refused =
            validate_strict_read_only_launch(label, CliFamily::Other, &[], None, None).unwrap_err();
        assert!(
            refused.to_string().starts_with("Memory condense "),
            "{refused}"
        );
        let writable = strings(&["--sandbox", "workspace-write", "--ignore-user-config"]);
        assert!(
            validate_strict_read_only_launch(label, CliFamily::Codex, &writable, None, None)
                .is_err()
        );
    }

    #[test]
    fn the_github_feedback_pass_spawns_under_the_read_only_ceiling_and_refuses_a_wider_config() {
        let tmp = tempfile::tempdir().unwrap();
        let (_bucket, target) = bucket(tmp.path());
        let ports = er_github::ports::Ports::for_test();
        er_store::root::with_test_storage_root(tmp.path(), || {
            let prepare = |config: &ErConfig| {
                StageJob::prepare(
                    StageJobRequest {
                        kind: er_agent::feedback_condense_prompt::FEEDBACK_CONDENSE_TASK_KIND,
                        command_name: "github-replies",
                        target: &target,
                        execution_root: None,
                        prompt: "replies".into(),
                        prepared_diff: false,
                        host_write_diagram: None,
                        scoped_stamp: None,
                        scoped_inputs: None,
                        staging: None,
                        config,
                        selection: &AiSelection::default(),
                    },
                    &ports.git,
                    &ports.github,
                )
            };
            let job = prepare(&claude_config()).unwrap();
            let ceiling = READ_ONLY_TOOL_CEILING.join(",");
            assert!(
                job.config_args
                    .windows(2)
                    .any(|pair| pair[0] == "--tools" && pair[1] == ceiling),
                "{:?}",
                job.config_args
            );
            assert!(
                job.config_args
                    .windows(2)
                    .any(|pair| pair[0] == "--disallowedTools" && pair[1] == MCP_DENY_RULE),
                "{:?}",
                job.config_args
            );

            let mut wider = claude_config();
            wider.agent.args = strings(&["--allowedTools", "Bash", "--print", "{prompt}"]);
            let refused = format!("{:#}", prepare(&wider).err().unwrap());
            assert!(refused.starts_with("GitHub feedback replies "), "{refused}");

            let mut custom = claude_config();
            custom.agent.command = "/custom/provider".into();
            assert!(prepare(&custom).is_err());
        });
    }

    #[test]
    fn a_diagram_on_a_custom_cli_family_is_refused_before_it_spawns() {
        let tmp = tempfile::tempdir().unwrap();
        let (_bucket, target) = bucket(tmp.path());
        er_store::root::with_test_storage_root(tmp.path(), || {
            let mut config = ErConfig::default();
            config.agent.command = "/custom/provider".into();
            let run = |host_write_diagram: Option<HostWriteDiagram>| {
                StageJob::prepare(
                    StageJobRequest {
                        kind: "diagram:flow",
                        command_name: "diagram",
                        target: &target,
                        execution_root: None,
                        prompt: "draw".into(),
                        prepared_diff: true,
                        host_write_diagram,
                        scoped_stamp: None,
                        scoped_inputs: None,
                        staging: None,
                        config: &config,
                        selection: &AiSelection::default(),
                    },
                    &er_github::ports::Ports::for_test().git,
                    &er_github::ports::Ports::for_test().github,
                )
                .map(|_| ())
                .map_err(|error| error.to_string())
            };
            let refused = run(Some(HostWriteDiagram {
                output_path: tmp.path().join("diagrams/d1.json"),
                kind: "flow".into(),
                diff_hash: er_core::hash::compute_diff_hash(DIFF),
                custom_prompt: None,
            }));
            assert_eq!(
                refused.unwrap_err(),
                "Diagram is unavailable for custom CLI families because their read-only policy is unknown"
            );
            assert_eq!(run(None), Ok(()));
        });
    }

    #[test]
    fn diagram_claude_ceiling_passes_after_injection() {
        let mut args = strings(&["--print", "{prompt}"]);
        inject_claude_read_only_ceiling(&mut args);
        for rule in claude_allowed_tools(true).iter().rev() {
            args.insert(0, rule.to_string());
            args.insert(0, "--allowedTools".to_string());
        }
        args.insert(0, CLONE_DENY_RULE.to_string());
        args.insert(0, "--disallowedTools".to_string());
        assert_eq!(
            args.iter().filter(|arg| *arg == "--tools").count(),
            1,
            "{args:?}"
        );
        validate_claude_read_only_launch("Diagram", &args)
            .expect("the engine's own diagram launch");
    }

    #[test]
    fn diagram_claude_rejects_widening() {
        let ceiling = READ_ONLY_TOOL_CEILING.join(",");
        let rejected: [Vec<&str>; 9] = [
            vec![
                "--tools",
                "Read,Glob,Grep,Bash",
                "--disallowedTools",
                MCP_DENY_RULE,
            ],
            vec![
                "--tools",
                &ceiling,
                "--tools",
                &ceiling,
                "--disallowedTools",
                MCP_DENY_RULE,
            ],
            vec![
                "--tools",
                &ceiling,
                "--tools=Write",
                "--disallowedTools",
                MCP_DENY_RULE,
            ],
            vec!["--tools", &ceiling],
            vec![
                "--tools",
                &ceiling,
                "--disallowedTools",
                MCP_DENY_RULE,
                "--permission-mode",
                "acceptEdits",
            ],
            vec![
                "--tools",
                &ceiling,
                "--disallowedTools",
                MCP_DENY_RULE,
                "--allowedTools",
                "Write",
            ],
            vec![
                "--tools",
                &ceiling,
                "--disallowedTools",
                MCP_DENY_RULE,
                "--disallowedTools",
                "Read",
            ],
            vec![
                "--tools",
                &ceiling,
                "--disallowedTools",
                MCP_DENY_RULE,
                "--dangerously-skip-permissions",
            ],
            vec![
                "--tools",
                &ceiling,
                "--disallowedTools",
                MCP_DENY_RULE,
                "--settings=/tmp/s.json",
            ],
        ];
        for args in &rejected {
            let err = validate_claude_read_only_launch("Diagram", &strings(args))
                .expect_err(&format!("{args:?} was accepted"));
            assert!(err.to_string().starts_with("Diagram "), "{err}");
        }
        let importance = validate_strict_read_only_launch(
            "Importance",
            CliFamily::Claude,
            &strings(&rejected[4]),
            None,
            None,
        )
        .expect_err("Importance accepted a permission override");
        assert_eq!(
            importance.to_string(),
            "Importance rejects Claude permission and tool-list overrides"
        );
    }

    #[test]
    fn diagram_claude_rejects_configured_overrides() {
        for flag in [
            "--permission-mode",
            "--dangerously-skip-permissions",
            "--allow-dangerously-skip-permissions",
            "--allowedTools",
            "--allowed-tools",
            "--tools",
            "--disallowedTools",
            "--disallowed-tools",
            "--settings",
            "--setting-sources",
            "--plugin-dir",
        ] {
            for args in [strings(&[flag, "x"]), vec![format!("{flag}=x")]] {
                let err = validate_claude_read_only_user_config("Diagram", &args)
                    .expect_err(&format!("{args:?} was accepted"));
                assert_eq!(
                    err.to_string(),
                    "Diagram rejects Claude permission and tool-list overrides"
                );
            }
        }
        validate_claude_read_only_user_config("Diagram", &strings(&["--print", "{prompt}"]))
            .expect("plain provider args");
    }

    #[test]
    fn importance_refuses_codex_sandbox_and_config_overrides() {
        assert_importance_refuses(
            CliFamily::Codex,
            &["--sandbox", "read-only", "--ignore-user-config"],
            None,
            &[
                &["--sandbox", "workspace-write"],
                &["-c", "sandbox_mode=danger-full-access"],
                &["--config", "sandbox_mode=danger-full-access"],
            ],
        );
        assert!(validate_strict_read_only_launch(
            "Importance",
            CliFamily::Codex,
            &["--sandbox", "read-only", "--ignore-user-config", "--yolo"].map(String::from),
            None,
            None,
        )
        .is_err());
    }

    #[test]
    fn importance_refuses_cursor_force_and_config_overrides() {
        assert_importance_refuses(
            CliFamily::Cursor,
            &["--mode", "plan"],
            None,
            &[
                &["--force"],
                &["--yolo"],
                &["--add-dir", "/"],
                &["--config", "x"],
            ],
        );
    }

    #[test]
    fn importance_refuses_opencode_permission_and_config_overrides() {
        assert_importance_refuses(
            CliFamily::OpenCode,
            &[],
            Some((
                "OPENCODE_PERMISSION".to_string(),
                serde_json::json!({"edit": "deny", "bash": {"*": "deny"}}).to_string(),
            )),
            &[
                &["--permission", "allow"],
                &["--config", "x"],
                &["--agent", "build"],
            ],
        );
    }

    #[test]
    fn the_strict_launch_check_refuses_what_the_shared_read_only_policy_refuses() {
        let opencode = (
            "OPENCODE_PERMISSION".to_string(),
            serde_json::json!({"edit": "deny", "bash": {"*": "deny"}}).to_string(),
        );
        let cases: [(CliFamily, &[&str]); 4] = [
            (
                CliFamily::Codex,
                &[
                    "--sandbox",
                    "read-only",
                    "--ignore-user-config",
                    "--add-dir=/",
                ],
            ),
            (CliFamily::Cursor, &["--mode", "ask"]),
            (CliFamily::Cursor, &["--mode", "plan", "--add-dir"]),
            (CliFamily::OpenCode, &["-c", "x"]),
        ];
        for (family, args) in cases {
            let env = (family == CliFamily::OpenCode).then_some(&opencode);
            let args = strings(args);
            let reason = er_agent::argv::read_only_launch_refusal(family, &args)
                .unwrap_or_else(|| panic!("{family:?} {args:?} passed the shared policy"));
            let refused = validate_strict_read_only_launch("Importance", family, &args, env, None)
                .expect_err(&format!("{family:?} {args:?} was accepted"));
            assert_eq!(refused.to_string(), format!("Importance {reason}"));
        }
    }

    #[test]
    fn importance_refuses_a_custom_cli_family_whose_policy_is_unknown() {
        assert!(
            validate_strict_read_only_user_config("Importance", CliFamily::Other, &[]).is_err()
        );
        assert!(
            validate_strict_read_only_launch("Importance", CliFamily::Other, &[], None, None)
                .is_err()
        );
    }

    #[test]
    fn the_stderr_snippet_caps_at_280_chars_without_splitting_a_multi_byte_char() {
        let error_line = format!("error: {}", "é".repeat(400));
        let kept_start = agent_stderr_snippet(&[error_line]);
        assert_eq!(kept_start.chars().count(), 280);
        assert!(kept_start.starts_with("error: é"));
        assert!(kept_start.ends_with('…'));

        let plain = "日本語".repeat(200);
        let kept_end = agent_stderr_snippet(&[plain]);
        assert_eq!(kept_end.chars().count(), 280);
        assert!(kept_end.starts_with('…'));
        assert!(kept_end.ends_with('語'));

        let exact = "ü".repeat(280);
        assert_eq!(agent_stderr_snippet(std::slice::from_ref(&exact)), exact);
    }

    fn work_dir_for(tmp: &std::path::Path, managed_local: bool) -> (String, BackgroundTaskTarget) {
        let repo = tmp.join("repo");
        let cache_bucket = tmp.join("cache").join("bucket");
        std::fs::create_dir_all(&repo).unwrap();
        std::fs::create_dir_all(&cache_bucket).unwrap();
        let target = BackgroundTaskTarget {
            repo_root: repo.to_string_lossy().to_string(),
            er_dir: cache_bucket.to_string_lossy().to_string(),
            branch_label: "feat".into(),
            base_branch: "main".into(),
            scope: "branch".into(),
            pr_number: None,
            remote_repo: None,
            managed_local,
        };
        let work_dir = er_store::root::with_test_storage_root(tmp, || {
            let config = claude_config();
            let job = StageJob::prepare(
                StageJobRequest {
                    kind: "general",
                    command_name: "general",
                    target: &target,
                    execution_root: None,
                    prompt: "look".into(),
                    prepared_diff: false,
                    host_write_diagram: None,
                    scoped_stamp: None,
                    scoped_inputs: None,
                    staging: None,
                    config: &config,
                    selection: &AiSelection::default(),
                },
                &er_github::ports::Ports::for_test().git,
                &er_github::ports::Ports::for_test().github,
            )
            .unwrap();
            let sink = RecordingSink {
                specs: Mutex::new(Vec::new()),
                outputs: Vec::new(),
                stdout: String::new(),
            };
            job.run(&sink, limits(), AgentRunHandle::new(), None)
                .unwrap();
            let specs = sink.specs.lock().unwrap();
            specs[0].work_dir.clone()
        });
        (work_dir, target)
    }

    #[test]
    fn a_cache_dir_bucket_runs_from_the_bucket_like_a_remote_tab() {
        let tmp = tempfile::tempdir().unwrap();
        let (work_dir, target) = work_dir_for(tmp.path(), false);
        assert_eq!(work_dir, target.er_dir);
    }

    #[test]
    fn a_managed_local_tab_runs_from_the_repo_root_because_git_runs_there() {
        let tmp = tempfile::tempdir().unwrap();
        let (work_dir, target) = work_dir_for(tmp.path(), true);
        assert_eq!(work_dir, target.repo_root);
    }

    #[test]
    fn er_debug_turns_on_only_for_one_or_true() {
        for on in ["1", "true"] {
            assert!(debug_flag_on(Some(on)), "{on}");
        }
        for off in [None, Some(""), Some("0"), Some("false"), Some("TRUE")] {
            assert!(!debug_flag_on(off), "{off:?}");
        }
    }
}
