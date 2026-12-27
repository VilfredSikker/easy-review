use crate::argv::{
    apply_opencode_readonly_spawn, apply_opencode_readonly_storage_spawn, apply_readonly_spawn,
    enforce_read_only_launch, extend_provider_model_args, inject_agent_storage_access,
    inject_claude_startup_trim, inject_codex_ignore_user_config, inject_provider_effort,
    ProviderFamily,
};
use anyhow::{Context, Result};
use er_core::accepted_validation::AcceptedValidationDraft;
use er_core::annotations::{ErGithubComments, ErNotes, ErQuestions};
use er_core::checklist::{ErChecklist, ErOrder};
use er_core::config::{normalize_effort, resolve_effort_for_model, AiHubConfig, ErConfig};
use er_core::experts::ExpertReview;
use er_core::professor::ProfessorReview;
use er_core::review::ErReview;
use er_core::tour::ErTour;
use er_core::triage::TriageReview;
use er_core::validation::ValidationReview;
use serde::de::DeserializeOwned;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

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
    revision: Option<&str>,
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
    if family == CliFamily::Codex {
        inject_codex_ignore_user_config(&mut args);
    }
    inject_claude_startup_trim(family, &mut args);
    let storage_access = match family {
        CliFamily::Codex | CliFamily::Cursor => None,
        _ => storage_dir,
    };
    inject_agent_storage_access(family, &mut args, storage_access);
    apply_readonly_spawn(family, &mut args);
    let mut env = Vec::new();
    if let Some(pair) = apply_opencode_readonly_storage_spawn(family, &mut args, storage_dir) {
        env.push(pair);
    }
    enforce_read_only_launch(family, &mut args, revision)
        .with_context(|| format!("provider {provider_id} cannot run an arena round"))?;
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
    ValidateAccepted,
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
            "validate-accepted" => Self::ValidateAccepted,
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
            Self::ValidateAccepted => ArtifactContract::ValidateAccepted,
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
            Self::ValidateAccepted => crate::job::JobKind::ValidateAccepted,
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
        crate::provider::ProviderSpec::new(
            self.command.clone(),
            self.args.clone(),
            self.output_protocol,
            timeout,
        )
        .with_env(self.env.clone())
        .for_family(self.family)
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
    pub revision: Option<&'a str>,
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

    let AgentAccessProfile::ReadOnly = request.access;
    inject_claude_startup_trim(family, &mut args);
    if family == CliFamily::Codex {
        inject_codex_ignore_user_config(&mut args);
    }
    apply_readonly_spawn(family, &mut args);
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

    let env: Vec<_> = apply_opencode_readonly_spawn(family, &mut args)
        .into_iter()
        .collect();
    enforce_read_only_launch(family, &mut args, request.revision)?;

    Ok(AgentInvocation {
        command,
        args,
        work_dir: request.work_dir,
        family,
        output_protocol,
        env,
    })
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

#[cfg(test)]
fn has_option_value(args: &[String], option: &str, value: &str) -> bool {
    args.windows(2)
        .any(|pair| pair[0] == option && pair[1] == value)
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
    ValidateAccepted,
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
            Self::ValidateAccepted => vec!["accepted-validation.json".into()],
            Self::ValidateComments => vec!["github-comments.json".into()],
        }
    }

    pub fn optional_paths(&self) -> Vec<String> {
        match self {
            Self::Review | Self::Expert { .. } | Self::Professor => {
                vec![er_core::proposals::PROPOSALS_FILE.into()]
            }
            Self::None
            | Self::Triage
            | Self::Tour { .. }
            | Self::Questions
            | Self::Notes
            | Self::Summary
            | Self::ValidateReview
            | Self::ValidateAccepted
            | Self::ValidateComments => vec![],
        }
    }

    pub const fn requires_diff_hash(&self) -> bool {
        !matches!(self, Self::None | Self::Summary)
    }

    pub const fn prepared_diff(&self) -> &'static str {
        match self {
            // ADR 0051
            Self::Tour { .. } => "tour-input/diff-tmp",
            _ => "diff-tmp",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct FileFingerprint {
    len: u64,
    modified: Option<SystemTime>,
    digest: String,
}

#[derive(Debug, Clone)]
pub struct ArtifactBaseline {
    contract: ArtifactContract,
    files: BTreeMap<String, Option<FileFingerprint>>,
}

impl ArtifactBaseline {
    pub fn capture(contract: ArtifactContract, output_dir: &str) -> Result<Self> {
        let mut files = BTreeMap::new();
        for relative in contract.required_paths() {
            files.insert(
                relative.clone(),
                fingerprint(Path::new(output_dir).join(relative))?,
            );
        }
        if contract == ArtifactContract::ValidateComments {
            let summary = "summary.md".to_string();
            files.insert(
                summary.clone(),
                fingerprint(Path::new(output_dir).join(summary))?,
            );
        }
        Ok(Self { contract, files })
    }

    pub fn validate(&self, output_dir: &str) -> Result<()> {
        if self.contract == ArtifactContract::None {
            return Ok(());
        }
        let output_dir = Path::new(output_dir);
        for relative in self.contract.required_paths() {
            self.require_changed(output_dir, &relative)?;
        }
        if self.contract == ArtifactContract::ValidateComments
            && self
                .files
                .get("summary.md")
                .and_then(Option::as_ref)
                .is_some()
        {
            self.require_changed(output_dir, "summary.md")?;
        }

        let expected_hash = if self.contract.requires_diff_hash() {
            let diff_path = output_dir.join(self.contract.prepared_diff());
            let diff = std::fs::read_to_string(&diff_path).with_context(|| {
                format!("could not read prepared diff at {}", diff_path.display())
            })?;
            Some(er_core::hash::compute_diff_hash(&diff))
        } else {
            None
        };

        match &self.contract {
            ArtifactContract::None => {}
            ArtifactContract::Review => {
                validate_json_hash::<ErReview>(
                    output_dir,
                    "review.json",
                    expected_hash.as_deref(),
                    |v| &v.diff_hash,
                )?;
                validate_json_hash::<ErOrder>(
                    output_dir,
                    "order.json",
                    expected_hash.as_deref(),
                    |v| &v.diff_hash,
                )?;
                validate_json_hash::<ErChecklist>(
                    output_dir,
                    "checklist.json",
                    expected_hash.as_deref(),
                    |v| &v.diff_hash,
                )?;
                validate_non_empty(output_dir.join("summary.md"))?;
            }
            ArtifactContract::Expert { id } => validate_json_hash::<ExpertReview>(
                output_dir,
                &format!("experts/{id}.json"),
                expected_hash.as_deref(),
                |v| &v.diff_hash,
            )?,
            ArtifactContract::Professor => validate_json_hash::<ProfessorReview>(
                output_dir,
                "professor.json",
                expected_hash.as_deref(),
                |v| &v.diff_hash,
            )?,
            ArtifactContract::Triage => validate_json_hash::<TriageReview>(
                output_dir,
                "triage.json",
                expected_hash.as_deref(),
                |v| &v.diff_hash,
            )?,
            ArtifactContract::Tour { filename } => {
                validate_json_hash::<ErTour>(
                    output_dir,
                    filename,
                    expected_hash.as_deref(),
                    |v| &v.diff_hash,
                )?;
            }
            ArtifactContract::Questions => {
                validate_json_hash::<ErQuestions>(
                    output_dir,
                    "questions.json",
                    expected_hash.as_deref(),
                    |v| &v.diff_hash,
                )?;
                validate_json_hash::<ErQuestions>(
                    output_dir,
                    "questions.prev.json",
                    expected_hash.as_deref(),
                    |v| &v.diff_hash,
                )?;
            }
            ArtifactContract::Notes => {
                validate_json_hash::<ErNotes>(
                    output_dir,
                    "notes.json",
                    expected_hash.as_deref(),
                    |v| &v.diff_hash,
                )?;
                validate_json_hash::<ErNotes>(
                    output_dir,
                    "notes.prev.json",
                    expected_hash.as_deref(),
                    |v| &v.diff_hash,
                )?;
            }
            ArtifactContract::Summary => validate_non_empty(output_dir.join("summary.md"))?,
            ArtifactContract::ValidateReview => {
                validate_json_hash::<ValidationReview>(
                    output_dir,
                    "validation.json",
                    expected_hash.as_deref(),
                    |v| &v.diff_hash,
                )?;
                validate_non_empty(output_dir.join("summary.md"))?;
            }
            ArtifactContract::ValidateAccepted => validate_json_hash::<AcceptedValidationDraft>(
                output_dir,
                "accepted-validation.json",
                expected_hash.as_deref(),
                |v| &v.diff_hash,
            )?,
            ArtifactContract::ValidateComments => validate_json_hash::<ErGithubComments>(
                output_dir,
                "github-comments.json",
                expected_hash.as_deref(),
                |v| &v.diff_hash,
            )?,
        }
        Ok(())
    }

    fn require_changed(&self, output_dir: &Path, relative: &str) -> Result<()> {
        let path = output_dir.join(relative);
        let after = fingerprint(&path)?.with_context(|| {
            format!(
                "agent exited successfully but did not write {}",
                path.display()
            )
        })?;
        if self.files.get(relative).and_then(Option::as_ref) == Some(&after) {
            anyhow::bail!(
                "agent exited successfully but did not update {}",
                path.display()
            );
        }
        Ok(())
    }
}

fn fingerprint(path: impl AsRef<Path>) -> Result<Option<FileFingerprint>> {
    let path = path.as_ref();
    let Ok(metadata) = std::fs::metadata(path) else {
        return Ok(None);
    };
    let bytes = std::fs::read(path)
        .with_context(|| format!("read artifact fingerprint {}", path.display()))?;
    Ok(Some(FileFingerprint {
        len: metadata.len(),
        modified: metadata.modified().ok(),
        digest: format!("{:x}", Sha256::digest(&bytes)),
    }))
}

fn validate_json_hash<T: DeserializeOwned>(
    output_dir: &Path,
    relative: &str,
    expected_hash: Option<&str>,
    hash: impl FnOnce(&T) -> &str,
) -> Result<()> {
    let path = output_dir.join(relative);
    let text = std::fs::read_to_string(&path)
        .with_context(|| format!("read required artifact {}", path.display()))?;
    let parsed: T = serde_json::from_str(&text)
        .with_context(|| format!("agent wrote invalid JSON to {}", path.display()))?;
    if let Some(expected) = expected_hash {
        let actual = hash(&parsed);
        if actual != expected {
            anyhow::bail!(
                "agent wrote stale {} (expected diff hash {}, got {})",
                relative,
                expected,
                actual
            );
        }
    }
    Ok(())
}

fn validate_non_empty(path: PathBuf) -> Result<()> {
    let text = std::fs::read_to_string(&path)
        .with_context(|| format!("read required artifact {}", path.display()))?;
    if text.trim().is_empty() {
        anyhow::bail!("agent wrote an empty artifact to {}", path.display());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let path =
            std::env::temp_dir().join(format!("er-agent-runtime-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        path
    }

    fn hub_with(family: &str, command: &str, args: &[&str]) -> ErConfig {
        let mut config = ErConfig::default();
        config.ai_hub.providers.insert(
            "probe".into(),
            er_core::config::AiProviderConfig {
                command: command.into(),
                family: Some(family.into()),
                args: args.iter().map(|arg| (*arg).to_string()).collect(),
                models: vec![er_core::config::AiModelConfig {
                    id: "m".into(),
                    ..Default::default()
                }],
                ..Default::default()
            },
        );
        config
    }

    fn resolved(config: &ErConfig, access: AgentAccessProfile) -> AgentInvocation {
        resolve_invocation(
            config,
            AgentInvocationRequest {
                selection: AgentSelection::Exact {
                    provider_id: "probe",
                    model_id: "m",
                },
                task: &AgentTaskKind::CardReply,
                effort: None,
                effort_override: None,
                work_dir: "/repo".into(),
                access,
                live_logs: false,
                revision: None,
            },
        )
        .unwrap()
    }

    fn every_access() -> [AgentAccessProfile; 1] {
        [AgentAccessProfile::ReadOnly]
    }

    fn refusal(config: &ErConfig) -> String {
        resolve_invocation(
            config,
            AgentInvocationRequest {
                selection: AgentSelection::Exact {
                    provider_id: "probe",
                    model_id: "m",
                },
                task: &AgentTaskKind::CardReply,
                effort: None,
                effort_override: None,
                work_dir: "/repo".into(),
                access: AgentAccessProfile::ReadOnly,
                live_logs: false,
                revision: None,
            },
        )
        .unwrap_err()
        .to_string()
    }

    #[test]
    fn a_read_only_run_refuses_a_provider_configured_to_approve_writes() {
        for (family, command, args) in [
            (
                "claude",
                "claude",
                &["--dangerously-skip-permissions", "--print", "{prompt}"][..],
            ),
            (
                "claude",
                "claude",
                &[
                    "--permission-mode",
                    "bypassPermissions",
                    "--print",
                    "{prompt}",
                ],
            ),
            (
                "claude",
                "claude",
                &["--allowedTools", "Bash", "--print", "{prompt}"],
            ),
            (
                "claude",
                "claude",
                &["--allowedTools", "Read", "Bash", "--print", "{prompt}"],
            ),
            ("claude", "claude", &["--allowed-tools", "Grep", "Edit"]),
            (
                "claude",
                "claude",
                &["--allowedTools=Read,Write", "--print", "{prompt}"],
            ),
            (
                "codex",
                "codex",
                &["exec", "--add-dir", "/home", "{prompt}"],
            ),
            (
                "cursor",
                "agent",
                &["--print", "--add-dir=/home", "{prompt}"],
            ),
            (
                "opencode",
                "opencode",
                &["run", "--agent", "build", "{prompt}"],
            ),
        ] {
            let config = hub_with(family, command, args);
            assert!(!refusal(&config).is_empty(), "{family} {args:?}");
            assert!(
                provider_spec(&config.ai_hub, "probe", "m", None, Some("/run"), None).is_err(),
                "an arena round launched {family} {args:?}"
            );
        }
    }

    #[test]
    fn a_read_only_run_accepts_several_read_only_claude_tool_approvals() {
        let config = hub_with(
            "claude",
            "claude",
            &["--allowedTools", "Read", "Grep", "--print", "{prompt}"],
        );
        assert!(provider_spec(&config.ai_hub, "probe", "m", None, Some("/run"), None).is_ok());
    }

    #[test]
    fn a_read_only_claude_run_denies_the_write_tools_and_pins_the_permission_mode() {
        let config = hub_with("claude", "claude", &["--print", "-p", "{prompt}"]);
        let card = resolved(&config, AgentAccessProfile::ReadOnly).args;
        let arena = provider_spec(&config.ai_hub, "probe", "m", None, Some("/run"), None)
            .unwrap()
            .args;
        for args in [&card, &arena] {
            assert!(
                args.iter()
                    .any(|arg| arg
                        .starts_with("--disallowedTools=Write,Edit,MultiEdit,NotebookEdit,")),
                "{args:?}"
            );
            assert!(
                has_option_value(args, "--permission-mode", "default"),
                "{args:?}"
            );
        }

        let chosen = hub_with(
            "claude",
            "claude",
            &["--permission-mode", "plan", "--print", "{prompt}"],
        );
        let args = resolved(&chosen, AgentAccessProfile::ReadOnly).args;
        assert_eq!(
            args.iter()
                .filter(|arg| *arg == "--permission-mode")
                .count(),
            1,
            "{args:?}"
        );
    }

    fn resolved_reading(config: &ErConfig, revision: &str) -> Vec<String> {
        resolve_invocation(
            config,
            AgentInvocationRequest {
                selection: AgentSelection::Exact {
                    provider_id: "probe",
                    model_id: "m",
                },
                task: &AgentTaskKind::CardReply,
                effort: None,
                effort_override: None,
                work_dir: "/repo".into(),
                access: AgentAccessProfile::ReadOnly,
                live_logs: false,
                revision: Some(revision),
            },
        )
        .unwrap()
        .args
    }

    const OID: &str = "4f2a9c1e7b3d5a6f8e0c2b4d6a8f0e1c3b5d7a9f";

    fn rules(args: &[String], flag: &str) -> Vec<String> {
        args.iter()
            .filter_map(|arg| arg.strip_prefix(flag))
            .flat_map(|list| list.split(','))
            .map(str::to_string)
            .collect()
    }

    fn wildcard_matches(pattern: &[u8], text: &[u8]) -> bool {
        match pattern.split_first() {
            None => text.is_empty(),
            Some((b'*', rest)) => {
                (0..=text.len()).any(|skip| wildcard_matches(rest, &text[skip..]))
            }
            Some((byte, rest)) => text
                .split_first()
                .is_some_and(|(head, tail)| head == byte && wildcard_matches(rest, tail)),
        }
    }

    fn any_matches(rules: &[String], command: &str) -> bool {
        rules.iter().any(|rule| {
            rule.strip_prefix("Bash(")
                .and_then(|rule| rule.strip_suffix(')'))
                .is_some_and(|pattern| {
                    let pattern = pattern
                        .strip_suffix(":*")
                        .map_or_else(|| pattern.to_string(), |prefix| format!("{prefix} *"));
                    wildcard_matches(pattern.as_bytes(), command.as_bytes())
                })
        })
    }

    #[test]
    fn a_read_only_claude_run_has_a_tool_ceiling_and_reads_only_the_named_revision() {
        let config = hub_with("claude", "claude", &["--print", "-p", "{prompt}"]);
        let card = resolved_reading(&config, OID);
        let arena = provider_spec(&config.ai_hub, "probe", "m", None, Some("/run"), Some(OID))
            .unwrap()
            .args;
        let approved =
            format!("--allowedTools=Read,Grep,Glob,Bash(git show {OID}:*),Bash(git grep * {OID})");
        for args in [&card, &arena] {
            assert!(
                args.iter().any(|arg| arg == "--tools=Read,Glob,Grep,Bash"),
                "{args:?}"
            );
            assert_eq!(
                args.iter()
                    .filter(|arg| arg.starts_with("--allowedTools"))
                    .collect::<Vec<_>>(),
                [&approved],
                "{args:?}"
            );
            let allowed = rules(args, "--allowedTools=");
            let denied = rules(args, "--disallowedTools=");
            for command in [
                format!("git grep --open='touch pwned #' -e hello -e {OID}"),
                format!("git grep --open-files-in-pager=vim -e hello -e {OID}"),
                format!("git grep -iO'touch pwned #' -e hello -e {OID}"),
                format!("git grep -O'touch pwned #' hello -- {OID}"),
                format!("git grep '-inOtouch pwned #' -e hello {OID}"),
            ] {
                assert!(any_matches(&allowed, &command), "{command}: {allowed:?}");
                assert!(any_matches(&denied, &command), "{command}: {denied:?}");
            }
            assert!(any_matches(
                &denied,
                &format!("git show {OID} --output=/tmp/x")
            ));
            let search = format!("git grep -n hello {OID}");
            assert!(any_matches(&allowed, &search), "{allowed:?}");
            assert!(!any_matches(&denied, &search), "{denied:?}");
            assert!(!any_matches(&denied, "git grep -n TODO"), "{denied:?}");
        }
        let unnamed = resolved(&config, AgentAccessProfile::ReadOnly).args;
        assert!(
            unnamed
                .iter()
                .any(|arg| arg == "--tools=Read,Glob,Grep,Bash"),
            "{unnamed:?}"
        );
        assert!(
            unnamed
                .iter()
                .any(|arg| arg == "--allowedTools=Read,Grep,Glob"),
            "{unnamed:?}"
        );
    }

    #[test]
    fn a_revision_that_could_widen_a_rule_pre_approves_no_command() {
        let config = hub_with("claude", "claude", &["--print", "-p", "{prompt}"]);
        for revision in ["", "-O/bin/sh", "main *", "a)b", "x:y", "a,Bash"] {
            let args = resolved_reading(&config, revision);
            assert!(
                args.iter()
                    .any(|arg| arg == "--allowedTools=Read,Grep,Glob"),
                "{revision}: {args:?}"
            );
            assert!(
                !args
                    .iter()
                    .any(|arg| arg.starts_with("--allowedTools") && arg.contains("Bash")),
                "{revision}: {args:?}"
            );
        }
        let pr_ref = resolved_reading(&config, "refs/er/pr-7");
        assert!(
            pr_ref
                .iter()
                .any(|arg| arg.contains("Bash(git show refs/er/pr-7:*)")),
            "{pr_ref:?}"
        );
    }

    #[test]
    fn a_read_only_run_refuses_claude_tools_beyond_the_ceiling() {
        for args in [
            &["--tools", "Read,Write", "--print", "{prompt}"][..],
            &["--tools=WebFetch", "--print", "{prompt}"],
            &["--tools", "Read", "Task", "--print", "{prompt}"],
        ] {
            let config = hub_with("claude", "claude", args);
            assert!(
                refusal(&config).contains("Read, Glob, Grep and Bash"),
                "{args:?}"
            );
            assert!(
                provider_spec(&config.ai_hub, "probe", "m", None, Some("/run"), None).is_err(),
                "{args:?}"
            );
        }
        let narrower = hub_with(
            "claude",
            "claude",
            &["--tools=Read,Grep", "--print", "{prompt}"],
        );
        let args = provider_spec(&narrower.ai_hub, "probe", "m", None, Some("/run"), None)
            .unwrap()
            .args;
        assert_eq!(
            args.iter()
                .filter(|arg| arg.starts_with("--tools"))
                .collect::<Vec<_>>(),
            ["--tools=Read,Grep"],
            "{args:?}"
        );
    }

    #[test]
    fn a_custom_cli_provider_cannot_run_a_card_ask_or_an_arena_round() {
        let mut config = ErConfig::default();
        config.ai_hub.providers.insert(
            "probe".into(),
            er_core::config::AiProviderConfig {
                command: "/opt/ledger/bin/my-agent".into(),
                args: vec!["{prompt}".into()],
                models: vec![er_core::config::AiModelConfig {
                    id: "m".into(),
                    ..Default::default()
                }],
                ..Default::default()
            },
        );
        assert!(
            refusal(&config).contains(crate::argv::CUSTOM_CLI_READ_ONLY_REFUSAL),
            "{}",
            refusal(&config)
        );
        let arena =
            provider_spec(&config.ai_hub, "probe", "m", None, Some("/run"), None).unwrap_err();
        assert!(
            format!("{arena:#}").contains(crate::argv::CUSTOM_CLI_READ_ONLY_REFUSAL),
            "{arena:#}"
        );
        let card = crate::card_job::plan_card_ai_invocation(
            &config,
            Some("probe"),
            Some("m"),
            None,
            "/repo".into(),
            None,
        );
        assert!(card.args.is_empty(), "{:?}", card.args);
        assert!(card
            .refused
            .as_deref()
            .is_some_and(|reason| reason.contains(crate::argv::CUSTOM_CLI_READ_ONLY_REFUSAL)));
    }

    #[test]
    fn a_cursor_provider_configured_for_agent_mode_runs_in_plan_mode() {
        let config = hub_with(
            "cursor",
            "agent",
            &["--print", "--mode", "agent", "{prompt}"],
        );
        let card = resolved(&config, AgentAccessProfile::ReadOnly).args;
        let arena = provider_spec(&config.ai_hub, "probe", "m", None, Some("/run"), None)
            .unwrap()
            .args;
        for args in [&card, &arena] {
            assert!(has_option_value(args, "--mode", "plan"), "{args:?}");
            assert!(!args.iter().any(|arg| arg == "agent"), "{args:?}");
        }
    }

    #[test]
    fn no_claude_launch_reads_the_checkouts_settings() {
        let config = hub_with("claude", "claude", &["--print", "-p", "{prompt}"]);
        for access in every_access() {
            let args = resolved(&config, access.clone()).args;
            assert!(
                has_option_value(&args, "--setting-sources", "user"),
                "{access:?}: {args:?}"
            );
        }
        let arena = provider_spec(&config.ai_hub, "probe", "m", None, Some("/run"), None).unwrap();
        assert!(
            has_option_value(&arena.args, "--setting-sources", "user"),
            "{:?}",
            arena.args
        );
    }

    fn conventions_in(args: &[String]) -> usize {
        args.windows(2)
            .filter(|pair| pair[0] == "--append-system-prompt" && pair[1].contains("CLAUDE.md"))
            .count()
    }

    #[test]
    fn every_claude_launch_is_told_to_read_the_conventions_its_flags_leave_out() {
        let config = hub_with("claude", "claude", &["--print", "-p", "{prompt}"]);
        for access in every_access() {
            let args = resolved(&config, access.clone()).args;
            assert_eq!(conventions_in(&args), 1, "{access:?}: {args:?}");
        }
        let arena = provider_spec(&config.ai_hub, "probe", "m", None, Some("/run"), None).unwrap();
        assert_eq!(conventions_in(&arena.args), 1, "{:?}", arena.args);

        let codex = hub_with("codex", "codex", &["exec", "{prompt}"]);
        let args = resolved(&codex, AgentAccessProfile::ReadOnly).args;
        assert_eq!(conventions_in(&args), 0, "{args:?}");
    }

    #[test]
    fn a_claude_ask_carries_the_conventions_its_context_and_the_question() {
        for template in [&["--print", "-p", "{prompt}"][..], &["--print"]] {
            let config = hub_with("claude", "claude", template);
            let plan = crate::card_job::plan_card_ai_invocation(
                &config,
                Some("probe"),
                Some("m"),
                None,
                "/repo".into(),
                None,
            );
            let spec = crate::card_job::card_job_spec(
                &plan,
                plan.args.clone(),
                OutputProtocol::Plain,
                crate::card_job::card_prompt("system context", "question"),
            );
            let launched = spec.provider.with_prompt(&spec.prompt);
            let system: Vec<_> = launched
                .args
                .windows(2)
                .filter(|pair| pair[0] == "--append-system-prompt")
                .collect();
            assert_eq!(system.len(), 1, "{:?}", launched.args);
            assert!(system[0][1].contains("CLAUDE.md"), "{:?}", launched.args);
            assert_eq!(
                launched.input(),
                Some("system context\n\nUser request:\nquestion")
            );
        }
    }

    #[test]
    fn no_claude_profile_pre_approves_a_command_that_runs_another() {
        let config = hub_with("claude", "claude", &["--print", "-p", "{prompt}"]);
        for access in every_access() {
            let args = resolved(&config, access.clone()).args;
            for rule in args.iter().filter(|arg| arg.starts_with("Bash(")) {
                assert!(
                    !["awk", "gh", "rg", "grep", "git"]
                        .iter()
                        .any(|tool| rule.starts_with(&format!("Bash({tool}"))),
                    "{access:?} pre-approves {rule}"
                );
            }
            assert!(
                args.iter()
                    .any(|arg| arg == "--allowedTools=Read,Grep,Glob"),
                "{access:?} lost the read-only tool approvals: {args:?}"
            );
        }
    }

    #[test]
    fn a_codex_launch_never_takes_the_saved_trust_of_the_checkout() {
        let config = hub_with("codex", "codex", &["exec", "{prompt}"]);
        for access in every_access() {
            let args = resolved(&config, access.clone()).args;
            assert!(
                args.iter().any(|arg| arg == "--ignore-user-config"),
                "{access:?}: {args:?}"
            );
        }
    }

    #[test]
    fn an_arena_round_cannot_write() {
        let args_of = |config: &ErConfig| {
            provider_spec(&config.ai_hub, "probe", "m", None, Some("/run"), None).unwrap()
        };
        let cursor = args_of(&hub_with(
            "cursor",
            "agent",
            &["--print", "--trust", "--force", "-p", "{prompt}"],
        ));
        assert!(has_option_value(&cursor.args, "--mode", "plan"));
        assert!(!cursor.args.iter().any(|arg| arg == "--force"));
        let codex = args_of(&hub_with(
            "codex",
            "codex",
            &["exec", "--sandbox", "workspace-write", "{prompt}"],
        ));
        assert!(has_option_value(&codex.args, "--sandbox", "read-only"));
        for args in [&cursor.args, &codex.args] {
            assert!(
                !args.iter().any(|arg| arg.starts_with("--add-dir")),
                "a writable directory was granted: {args:?}"
            );
        }
        let opencode = args_of(&hub_with("opencode", "opencode", &["run", "{prompt}"]));
        let policy: serde_json::Value = serde_json::from_str(&opencode.env[0].1).unwrap();
        assert_eq!(policy["edit"], "deny");
        assert_eq!(policy["external_directory"]["/run/**"], "allow");
    }

    fn write_payload<T: er_core::artifact::Artifact<Slot = ()>>(
        dir: &Path,
        payload: serde_json::Value,
    ) {
        let value: T = serde_json::from_value(payload).unwrap();
        std::fs::write(dir.join(T::FILE), serde_json::to_vec(&value).unwrap()).unwrap();
    }

    fn write_review_contract(dir: &Path, diff_hash: &str) {
        write_payload::<ErReview>(
            dir,
            serde_json::json!({"version":1,"diff_hash":diff_hash,"files":{}}),
        );
        write_payload::<ErOrder>(
            dir,
            serde_json::json!({"version":1,"diff_hash":diff_hash,"order":[],"groups":{}}),
        );
        write_payload::<ErChecklist>(
            dir,
            serde_json::json!({"version":1,"diff_hash":diff_hash,"items":[]}),
        );
        std::fs::write(dir.join("summary.md"), "Review summary").unwrap();
    }

    #[test]
    fn review_contract_requires_all_fresh_artifacts() {
        let dir = temp_dir("review-success");
        let diff = "diff --git a/a b/a\n--- a/a\n+++ b/a\n@@ -1 +1 @@\n-old\n+new\n";
        std::fs::write(dir.join("diff-tmp"), diff).unwrap();
        let baseline =
            ArtifactBaseline::capture(ArtifactContract::Review, dir.to_str().unwrap()).unwrap();
        write_review_contract(&dir, &er_core::hash::compute_diff_hash(diff));
        baseline.validate(dir.to_str().unwrap()).unwrap();
        let _ = std::fs::remove_dir_all(dir);
    }

    fn every_contract() -> Vec<ArtifactContract> {
        vec![
            ArtifactContract::None,
            ArtifactContract::Review,
            ArtifactContract::Expert {
                id: "security".into(),
            },
            ArtifactContract::Professor,
            ArtifactContract::Triage,
            ArtifactContract::Tour {
                filename: "tour.json".into(),
            },
            ArtifactContract::Questions,
            ArtifactContract::Notes,
            ArtifactContract::Summary,
            ArtifactContract::ValidateReview,
            ArtifactContract::ValidateAccepted,
            ArtifactContract::ValidateComments,
        ]
    }

    #[test]
    fn proposals_are_optional_for_review_expert_and_professor_and_never_required() {
        let proposals = er_core::proposals::PROPOSALS_FILE.to_string();
        for contract in every_contract() {
            assert!(
                !contract.required_paths().contains(&proposals),
                "{contract:?} requires {proposals}"
            );
            let offers = matches!(
                contract,
                ArtifactContract::Review
                    | ArtifactContract::Expert { .. }
                    | ArtifactContract::Professor
            );
            let expected = if offers {
                vec![proposals.clone()]
            } else {
                vec![]
            };
            assert_eq!(contract.optional_paths(), expected, "{contract:?}");
        }
    }

    #[test]
    fn a_review_validates_with_proposals_missing_and_with_a_broken_one() {
        let diff = "diff --git a/src/ledger.rs b/src/ledger.rs\n--- a/src/ledger.rs\n+++ b/src/ledger.rs\n@@ -1 +1 @@\n-old\n+new\n";
        for (name, proposals) in [
            ("proposals-missing", None),
            ("proposals-broken", Some("{ not json")),
        ] {
            let dir = temp_dir(name);
            std::fs::write(dir.join("diff-tmp"), diff).unwrap();
            let baseline =
                ArtifactBaseline::capture(ArtifactContract::Review, dir.to_str().unwrap()).unwrap();
            write_review_contract(&dir, &er_core::hash::compute_diff_hash(diff));
            if let Some(content) = proposals {
                std::fs::write(dir.join(er_core::proposals::PROPOSALS_FILE), content).unwrap();
            }
            baseline.validate(dir.to_str().unwrap()).unwrap();
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    #[test]
    fn an_expert_and_a_professor_validate_with_proposals_missing() {
        let diff = "diff --git a/src/ledger.rs b/src/ledger.rs\n";
        let hash = er_core::hash::compute_diff_hash(diff);
        for (contract, relative, content) in [
            (
                ArtifactContract::Expert {
                    id: "security".into(),
                },
                "experts/security.json",
                format!(
                    r#"{{"version":1,"expert_id":"security","diff_hash":"{hash}","files":{{}}}}"#
                ),
            ),
            (
                ArtifactContract::Professor,
                "professor.json",
                format!(r#"{{"version":1,"diff_hash":"{hash}","files":{{}}}}"#),
            ),
        ] {
            let dir = temp_dir(&format!("proposals-missing-{relative}").replace('/', "-"));
            std::fs::write(dir.join("diff-tmp"), diff).unwrap();
            let baseline = ArtifactBaseline::capture(contract, dir.to_str().unwrap()).unwrap();
            let path = dir.join(relative);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, content).unwrap();
            assert!(!dir.join(er_core::proposals::PROPOSALS_FILE).exists());
            baseline.validate(dir.to_str().unwrap()).unwrap();
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    #[test]
    fn review_contract_rejects_missing_unchanged_and_stale_artifacts() {
        let missing_dir = temp_dir("review-missing");
        std::fs::write(missing_dir.join("diff-tmp"), "diff").unwrap();
        let missing =
            ArtifactBaseline::capture(ArtifactContract::Review, missing_dir.to_str().unwrap())
                .unwrap()
                .validate(missing_dir.to_str().unwrap())
                .unwrap_err()
                .to_string();
        assert!(missing.contains("did not write"), "{missing}");

        let unchanged_dir = temp_dir("review-unchanged");
        let diff = "same diff";
        std::fs::write(unchanged_dir.join("diff-tmp"), diff).unwrap();
        write_review_contract(&unchanged_dir, &er_core::hash::compute_diff_hash(diff));
        let unchanged =
            ArtifactBaseline::capture(ArtifactContract::Review, unchanged_dir.to_str().unwrap())
                .unwrap()
                .validate(unchanged_dir.to_str().unwrap())
                .unwrap_err()
                .to_string();
        assert!(unchanged.contains("did not update"), "{unchanged}");

        let stale_dir = temp_dir("review-stale");
        std::fs::write(stale_dir.join("diff-tmp"), "new diff").unwrap();
        let stale =
            ArtifactBaseline::capture(ArtifactContract::Review, stale_dir.to_str().unwrap())
                .unwrap();
        write_review_contract(&stale_dir, "old-hash");
        let stale_error = stale
            .validate(stale_dir.to_str().unwrap())
            .unwrap_err()
            .to_string();
        assert!(stale_error.contains("stale review.json"), "{stale_error}");

        let _ = std::fs::remove_dir_all(missing_dir);
        let _ = std::fs::remove_dir_all(unchanged_dir);
        let _ = std::fs::remove_dir_all(stale_dir);
    }

    #[test]
    fn validate_comments_requires_existing_summary_to_change() {
        let dir = temp_dir("validate-comments");
        let diff = "comment diff";
        let hash = er_core::hash::compute_diff_hash(diff);
        std::fs::write(dir.join("diff-tmp"), diff).unwrap();
        std::fs::write(dir.join("summary.md"), "before").unwrap();
        write_payload::<ErGithubComments>(
            &dir,
            serde_json::json!({"version":1,"diff_hash":hash,"comments":[]}),
        );
        let baseline =
            ArtifactBaseline::capture(ArtifactContract::ValidateComments, dir.to_str().unwrap())
                .unwrap();
        write_payload::<ErGithubComments>(
            &dir,
            serde_json::json!({"version":1,"diff_hash":hash,"comments":[],"github":null}),
        );
        let error = baseline
            .validate(dir.to_str().unwrap())
            .unwrap_err()
            .to_string();
        assert!(error.contains("summary.md"), "{error}");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn validate_contract_rejects_missing_validation_json() {
        let dir = temp_dir("validate-missing-validation");
        let diff = "validate diff";
        let hash = er_core::hash::compute_diff_hash(diff);
        std::fs::write(dir.join("diff-tmp"), diff).unwrap();
        let baseline =
            ArtifactBaseline::capture(ArtifactContract::ValidateReview, dir.to_str().unwrap())
                .unwrap();
        write_payload::<ErReview>(
            &dir,
            serde_json::json!({"version":1,"diff_hash":hash,"files":{}}),
        );
        std::fs::write(dir.join("summary.md"), "validated").unwrap();
        let error = baseline
            .validate(dir.to_str().unwrap())
            .unwrap_err()
            .to_string();
        assert!(error.contains("validation.json"), "{error}");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn specialized_artifact_contracts_parse_and_match_diff() {
        let diff = "specialized diff";
        let hash = er_core::hash::compute_diff_hash(diff);
        let cases = vec![
            (
                "expert",
                ArtifactContract::Expert {
                    id: "security".into(),
                },
                vec![(
                    "experts/security.json",
                    format!(
                        r#"{{"version":1,"expert_id":"security","diff_hash":"{hash}","files":{{}}}}"#
                    ),
                )],
            ),
            (
                "professor",
                ArtifactContract::Professor,
                vec![(
                    "professor.json",
                    format!(r#"{{"version":1,"diff_hash":"{hash}","files":{{}}}}"#),
                )],
            ),
            (
                "triage",
                ArtifactContract::Triage,
                vec![(
                    "triage.json",
                    format!(r#"{{"version":1,"diff_hash":"{hash}"}}"#),
                )],
            ),
            (
                "tour",
                ArtifactContract::Tour {
                    filename: "tour.pr.json".into(),
                },
                vec![(
                    "tour.pr.json",
                    format!(r#"{{"version":1,"diff_hash":"{hash}","pillars":[]}}"#),
                )],
            ),
            (
                "questions",
                ArtifactContract::Questions,
                vec![
                    (
                        "questions.json",
                        format!(r#"{{"version":1,"diff_hash":"{hash}","questions":[]}}"#),
                    ),
                    (
                        "questions.prev.json",
                        format!(r#"{{"version":1,"diff_hash":"{hash}","questions":[]}}"#),
                    ),
                ],
            ),
            (
                "validate-review",
                ArtifactContract::ValidateReview,
                vec![
                    (
                        "validation.json",
                        format!(
                            r#"{{"version":1,"diff_hash":"{hash}","review_created_at":"t0","outcomes":[]}}"#
                        ),
                    ),
                    ("summary.md", "validated".into()),
                ],
            ),
        ];

        for (name, contract, files) in cases {
            let dir = temp_dir(name);
            let diff_path = dir.join(contract.prepared_diff());
            std::fs::create_dir_all(diff_path.parent().unwrap()).unwrap();
            std::fs::write(diff_path, diff).unwrap();
            let baseline = ArtifactBaseline::capture(contract, dir.to_str().unwrap()).unwrap();
            for (relative, content) in files {
                let path = dir.join(relative);
                if let Some(parent) = path.parent() {
                    std::fs::create_dir_all(parent).unwrap();
                }
                std::fs::write(path, content).unwrap();
            }
            baseline.validate(dir.to_str().unwrap()).unwrap();
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}
