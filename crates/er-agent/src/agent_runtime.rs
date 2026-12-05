use crate::argv::{
    agent_command_is_codex, apply_opencode_readonly_spawn, apply_opencode_spawn,
    extend_provider_model_args, inject_agent_storage_access, inject_claude_startup_trim,
    inject_codex_ignore_user_config, inject_provider_effort, ProviderFamily,
};
use anyhow::{Context, Result};
use er_core::config::{normalize_effort, resolve_effort_for_model, AiHubConfig, ErConfig};

pub use crate::argv::CliFamily;
pub use crate::decode::OutputProtocol;

#[derive(Debug, Clone)]
pub struct ResolvedProvider {
    pub program: String,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    pub protocol: OutputProtocol,
    pub timeout: std::time::Duration,
    pub family: CliFamily,
    pub stream_json: bool,
}

pub fn provider_spec(
    hub: &AiHubConfig,
    provider_id: &str,
    model_id: &str,
    effort: Option<&str>,
    storage_dir: Option<&str>,
) -> Result<ResolvedProvider> {
    let provider = hub
        .providers
        .get(provider_id)
        .with_context(|| format!("unknown provider: {provider_id}"))?;
    let family = provider.cli_family();
    let mut args = provider.args.clone();
    if let Some(model) = provider.models.iter().find(|m| m.id == model_id) {
        extend_provider_model_args(family, &mut args, &model.args);
    }
    let effort = normalize_effort(hub, Some(provider_id), Some(model_id), effort);
    inject_provider_effort(family, &mut args, Some(model_id), effort.as_deref());
    if agent_command_is_codex(&provider.command) {
        inject_codex_ignore_user_config(&mut args);
    }
    inject_claude_startup_trim(family, &mut args);
    inject_agent_storage_access(family, &mut args, storage_dir);
    let mut env = Vec::new();
    if let Some(pair) = apply_opencode_spawn(family, &mut args, storage_dir) {
        env.push(pair);
    }
    Ok(ResolvedProvider {
        program: provider.command.clone(),
        args,
        env,
        protocol: if provider.uses_stream_json_log() {
            OutputProtocol::ClaudeStreamJson
        } else {
            OutputProtocol::Plain
        },
        timeout: hub.effective_agent_timeout(),
        family,
        stream_json: provider.uses_stream_json_log(),
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentTaskKind {
    Review,
    Expert(String),
    Professor,
    Triage,
    Tour { filename: String },
    Questions,
    Summary,
    ValidateReview,
    ValidateComments,
    CardReply,
    ArenaRound,
    Other(String),
}

impl AgentTaskKind {
    pub fn from_command_name(name: &str) -> Self {
        if let Some(id) = name.strip_prefix("expert-") {
            return Self::Expert(id.to_string());
        }
        match name {
            "review" => Self::Review,
            "professor" => Self::Professor,
            "triage" => Self::Triage,
            "questions" => Self::Questions,
            "summary" => Self::Summary,
            "validate" => Self::ValidateReview,
            "validate-comments" => Self::ValidateComments,
            other => Self::Other(other.to_string()),
        }
    }

    pub fn artifact_contract(&self) -> ArtifactContract {
        match self {
            Self::Review => ArtifactContract::Review,
            Self::Expert(id) => ArtifactContract::Expert { id: id.clone() },
            Self::Professor => ArtifactContract::Professor,
            Self::Triage => ArtifactContract::Triage,
            Self::Tour { filename } => ArtifactContract::Tour {
                filename: filename.clone(),
            },
            Self::Questions => ArtifactContract::Questions,
            Self::Summary => ArtifactContract::Summary,
            Self::ValidateReview => ArtifactContract::ValidateReview,
            Self::ValidateComments => ArtifactContract::ValidateComments,
            Self::CardReply | Self::ArenaRound | Self::Other(_) => ArtifactContract::None,
        }
    }

    pub fn job_kind(&self) -> crate::job::JobKind {
        match self {
            Self::Review => crate::job::JobKind::Review,
            Self::Expert(id) => crate::job::JobKind::Expert(id.clone()),
            Self::Professor => crate::job::JobKind::Professor,
            Self::Triage => crate::job::JobKind::Triage,
            Self::Tour { filename } => crate::job::JobKind::Tour {
                filename: filename.clone(),
            },
            Self::Questions => crate::job::JobKind::Questions,
            Self::Summary => crate::job::JobKind::Summary,
            Self::ValidateReview => crate::job::JobKind::ValidateReview,
            Self::ValidateComments => crate::job::JobKind::ValidateComments,
            Self::CardReply => crate::job::JobKind::CardReply,
            Self::ArenaRound => crate::job::JobKind::ArenaRound,
            Self::Other(name) => crate::job::JobKind::Other(name.clone()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentAccessProfile {
    ReadOnly,
    PreparedArtifacts { output_dir: String },
    LocalArtifacts { output_dir: String },
    RemoteArtifacts { output_dir: String },
}

impl AgentAccessProfile {
    fn output_dir(&self) -> Option<&str> {
        match self {
            Self::ReadOnly => None,
            Self::PreparedArtifacts { output_dir }
            | Self::LocalArtifacts { output_dir }
            | Self::RemoteArtifacts { output_dir } => Some(output_dir),
        }
    }

    const fn claude_tools(&self) -> &'static [&'static str] {
        const READ_ONLY: &[&str] = &[
            "Read",
            "Bash(grep *)",
            "Bash(rg *)",
            "Bash(git grep*)",
            "Bash(git show*)",
            "Bash(git log*)",
        ];
        const PREPARED: &[&str] = &[
            "Read",
            "Write",
            "Edit",
            "Bash(grep *)",
            "Bash(rg *)",
            "Bash(git grep*)",
            "Bash(cp *)",
            "Bash(shasum*)",
            "Bash(sha256sum*)",
            "Bash(mkdir*)",
            "Bash(awk*)",
        ];
        const LOCAL: &[&str] = &[
            "Read",
            "Write",
            "Edit",
            "Bash(grep *)",
            "Bash(rg *)",
            "Bash(git grep*)",
            "Bash(git diff*)",
            "Bash(cp *)",
            "Bash(shasum*)",
            "Bash(sha256sum*)",
            "Bash(mkdir*)",
            "Bash(awk*)",
        ];
        const REMOTE: &[&str] = &[
            "Read",
            "Write",
            "Edit",
            "Bash(gh pr *)",
            "Bash(grep *)",
            "Bash(rg *)",
            "Bash(git grep*)",
            "Bash(cp *)",
            "Bash(shasum*)",
            "Bash(sha256sum*)",
            "Bash(mkdir*)",
            "Bash(awk*)",
        ];
        match self {
            Self::ReadOnly => READ_ONLY,
            Self::PreparedArtifacts { .. } => PREPARED,
            Self::LocalArtifacts { .. } => LOCAL,
            Self::RemoteArtifacts { .. } => REMOTE,
        }
    }
}

#[derive(Debug, Clone)]
pub struct AgentInvocation {
    pub command: String,
    pub args: Vec<String>,
    pub work_dir: String,
    pub family: CliFamily,
    pub output_protocol: OutputProtocol,
    pub env: Vec<(String, String)>,
}

impl AgentInvocation {
    pub fn provider_spec(&self, timeout: std::time::Duration) -> crate::provider::ProviderSpec {
        crate::provider::ProviderSpec {
            program: self.command.clone(),
            args: self.args.clone(),
            env: self.env.clone(),
            protocol: self.output_protocol,
            timeout,
        }
    }
}

#[derive(Debug, Clone)]
pub enum AgentSelection<'a> {
    Runtime {
        provider_id: Option<&'a str>,
        model_id: Option<&'a str>,
    },
    Exact {
        provider_id: &'a str,
        model_id: &'a str,
    },
}

#[derive(Debug, Clone)]
pub struct AgentInvocationRequest<'a> {
    pub selection: AgentSelection<'a>,
    pub task: &'a AgentTaskKind,
    pub effort: Option<&'a str>,
    pub effort_override: Option<&'a str>,
    pub work_dir: String,
    pub access: AgentAccessProfile,
    pub live_logs: bool,
}

pub fn resolve_invocation(
    config: &ErConfig,
    request: AgentInvocationRequest<'_>,
) -> Result<AgentInvocation> {
    let (command, mut args, resolved_provider_id, resolved_model_id, family) = match request
        .selection
    {
        AgentSelection::Runtime {
            provider_id,
            model_id,
        } => {
            if let Some(pid) = config.ai_hub.resolve_provider_id(provider_id) {
                let provider = config
                    .ai_hub
                    .providers
                    .get(&pid)
                    .with_context(|| format!("unknown provider: {pid}"))?;
                let family = provider.cli_family();
                let mut args = provider.args.clone();
                let resolved_model = config.ai_hub.resolve_model_id(&pid, model_id);
                if let Some(model_id) = &resolved_model {
                    if let Some(model) = provider.models.iter().find(|m| m.id == *model_id) {
                        extend_provider_model_args(family, &mut args, &model.args);
                    }
                }
                (
                    provider.command.clone(),
                    args,
                    Some(pid),
                    resolved_model,
                    family,
                )
            } else {
                let family = CliFamily::detect(&config.agent.command);
                (
                    config.agent.command.clone(),
                    config.agent.args.clone(),
                    None,
                    (!config.agent.model.is_empty()).then(|| config.agent.model.clone()),
                    family,
                )
            }
        }
        AgentSelection::Exact {
            provider_id,
            model_id,
        } => {
            let provider = config
                .ai_hub
                .providers
                .get(provider_id)
                .with_context(|| format!("unknown provider: {provider_id}"))?;
            let family = provider.cli_family();
            let model = provider
                .models
                .iter()
                .find(|m| m.id == model_id)
                .with_context(|| format!("unknown model {model_id} for provider {provider_id}"))?;
            let mut args = provider.args.clone();
            extend_provider_model_args(family, &mut args, &model.args);
            (
                provider.command.clone(),
                args,
                Some(provider_id.to_string()),
                Some(model_id.to_string()),
                family,
            )
        }
    };

    if family == CliFamily::Claude {
        inject_allowed_tools(&mut args, request.access.claude_tools());
    }
    inject_claude_startup_trim(family, &mut args);
    inject_agent_storage_access(family, &mut args, request.access.output_dir());
    if family == CliFamily::Codex {
        if let Some(output_dir) = request.access.output_dir() {
            inject_codex_writable_dir(&mut args, output_dir);
        }
    }
    if matches!(
        family,
        CliFamily::Claude | CliFamily::Codex | CliFamily::OpenCode
    ) {
        let effort = resolve_effort_for_model(
            &config.ai_hub,
            &config.agent,
            resolved_provider_id.as_deref(),
            resolved_model_id.as_deref(),
            request.effort,
            request.effort_override,
        );
        inject_provider_effort(
            family,
            &mut args,
            resolved_model_id.as_deref(),
            effort.as_deref(),
        );
    }
    if request.live_logs && family.supports_claude_stream_json() {
        inject_stream_json(&mut args, family);
    }

    let output_protocol = if args.iter().any(|arg| arg == "stream-json") {
        OutputProtocol::ClaudeStreamJson
    } else {
        OutputProtocol::Plain
    };

    let mut env = Vec::new();
    if matches!(request.access, AgentAccessProfile::ReadOnly) {
        if let Some(pair) = apply_opencode_readonly_spawn(family, &mut args) {
            env.push(pair);
        }
    } else if let Some(pair) = apply_opencode_spawn(family, &mut args, request.access.output_dir())
    {
        env.push(pair);
    }

    Ok(AgentInvocation {
        command,
        args,
        work_dir: request.work_dir,
        family,
        output_protocol,
        env,
    })
}

fn inject_allowed_tools(args: &mut Vec<String>, tools: &[&str]) {
    for tool in tools.iter().rev() {
        if has_option_value(args, "--allowedTools", tool) {
            continue;
        }
        args.insert(0, (*tool).to_string());
        args.insert(0, "--allowedTools".to_string());
    }
}

fn inject_codex_writable_dir(args: &mut Vec<String>, output_dir: &str) {
    if has_option_value(args, "--add-dir", output_dir)
        || args
            .iter()
            .any(|arg| arg == &format!("--add-dir={output_dir}"))
    {
        return;
    }
    args.push("--add-dir".to_string());
    args.push(output_dir.to_string());
}

fn inject_stream_json(args: &mut Vec<String>, family: CliFamily) {
    if !args.iter().any(|arg| arg == "--output-format") {
        args.push("--output-format".to_string());
        args.push("stream-json".to_string());
    }
    if family == CliFamily::Claude
        && args.iter().any(|arg| arg == "--print")
        && args.iter().any(|arg| arg == "stream-json")
        && !args.iter().any(|arg| arg == "--verbose")
    {
        args.push("--verbose".to_string());
    }
}

fn has_option_value(args: &[String], option: &str, value: &str) -> bool {
    args.windows(2)
        .any(|pair| pair[0] == option && pair[1] == value)
}

#[derive(Debug, Clone, Copy)]
pub struct AgentPrompt<'a> {
    pub system: Option<&'a str>,
    pub user: &'a str,
}

#[expect(
    clippy::literal_string_with_formatting_args,
    reason = "{prompt} is a deliberate template placeholder, substituted via .replace()"
)]
pub fn build_argv(invocation: &AgentInvocation, prompt: AgentPrompt<'_>) -> Vec<String> {
    let mut args = invocation.args.clone();
    let has_placeholder = args.iter().any(|arg| arg.contains("{prompt}"));
    let combined = match (invocation.family, prompt.system) {
        (CliFamily::Claude, _) | (_, None) => prompt.user.to_string(),
        (_, Some(system)) => format!("{system}\n\nUser request:\n{}", prompt.user),
    };

    for arg in &mut args {
        if arg.contains("{prompt}") {
            *arg = arg.replace("{prompt}", &combined);
        }
    }

    if invocation.family == CliFamily::Claude {
        if let Some(system) = prompt.system {
            if let Some(index) = args.iter().position(|arg| arg == "--append-system-prompt") {
                if index + 1 < args.len() {
                    args[index + 1] = system.to_string();
                } else {
                    args.push(system.to_string());
                }
            } else {
                args.push("--append-system-prompt".to_string());
                args.push(system.to_string());
            }
        }
    }

    if !has_placeholder {
        args.push(combined);
    }
    args
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArtifactContract {
    None,
    Review,
    Expert { id: String },
    Professor,
    Triage,
    Tour { filename: String },
    Questions,
    Notes,
    Summary,
    ValidateReview,
    ValidateComments,
}

impl ArtifactContract {
    pub fn required_paths(&self) -> Vec<String> {
        match self {
            Self::None => vec![],
            Self::Review => vec![
                "review.json".into(),
                "order.json".into(),
                "checklist.json".into(),
                "summary.md".into(),
            ],
            Self::Expert { id } => vec![format!("experts/{id}.json")],
            Self::Professor => vec!["professor.json".into()],
            Self::Triage => vec!["triage.json".into()],
            Self::Tour { filename } => vec![filename.clone()],
            Self::Questions => vec!["questions.json".into(), "questions.prev.json".into()],
            Self::Notes => vec!["notes.json".into(), "notes.prev.json".into()],
            Self::Summary => vec!["summary.md".into()],
            Self::ValidateReview => vec!["validation.json".into(), "summary.md".into()],
            Self::ValidateComments => vec!["github-comments.json".into()],
        }
    }

    pub const fn requires_diff_hash(&self) -> bool {
        !matches!(self, Self::None | Self::Summary)
    }
}
