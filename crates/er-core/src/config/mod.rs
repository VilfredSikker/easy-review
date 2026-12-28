mod catalog;
pub mod desktop_settings;
mod file_kinds;
mod flow_models;
mod hub_items;
mod inbox;
mod risk_rules;
pub mod risk_settings;
pub mod settings;
mod shell_args;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::github_feedback::DEFAULT_BOT_LOGINS;
pub use crate::people_needed::{PeopleNeededConfig, PeopleNeededRepoConfig};
pub use crate::risk_rules::{RiskConfig, RiskRuleTable, RiskRules};
pub use catalog::{persisted_config, remove_ai_model, remove_ai_provider, supplement_ai_hub};
pub use desktop_settings::{
    apply_config_field, apply_config_patch, validate_config_text_field, ConfigFieldValue,
    ConfigHubFieldDto, RISK_RULE_PATCH_KEY,
};
pub use file_kinds::FileKindsConfig;
pub use flow_models::{ReviewModelGroups, ReviewModelRef, ReviewModelTier};
pub use hub_items::{config_hub_items, config_hub_items_for_scope, AiSelectionPart, ConfigItem};
pub use inbox::{
    inbox_settings_fields, InboxConfig, InboxKindMeta, InboxKindToggles, INBOX_KIND_CATALOG,
};
pub use risk_rules::{
    apply_risk_rule_edit, merged_table, RiskRuleEdit, RiskRuleProposal, RiskRulesArtifact,
};
pub use risk_settings::{risk_rules_view, RiskFileDto, RiskFilesView, RiskRuleDto, RiskRulesView};
pub use settings::{
    desktop_settings_fields_flat, desktop_settings_fields_for_scope, settings_fields_grouped,
    SettingsFieldsGrouped, SettingsScope, THEME_OPTIONS,
};
pub use shell_args::split_shell_args;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ErConfig {
    #[serde(default)]
    pub features: FeatureFlags,
    #[serde(default)]
    pub agent: AgentConfig,
    #[serde(default)]
    pub summary: SummaryConfig,
    #[serde(default)]
    pub display: DisplayConfig,
    #[serde(default)]
    pub watched: WatchedConfig,
    #[serde(default)]
    pub hints: HintConfig,
    #[serde(default)]
    pub commands: CommandsConfig,
    #[serde(default)]
    pub ai_hub: AiHubConfig,
    #[serde(default)]
    pub packages: PackagesConfig,
    #[serde(default)]
    pub risk: RiskConfig,
    #[serde(default, skip_serializing_if = "RiskRuleTable::is_empty")]
    pub user_risk: RiskRuleTable,
    #[serde(default)]
    pub file_kinds: FileKindsConfig,
    #[serde(default)]
    pub inbox: InboxConfig,
    #[serde(default, skip_serializing_if = "PeopleNeededConfig::is_empty")]
    pub people_needed: PeopleNeededConfig,
    #[serde(default, skip_serializing_if = "RepoSetupConfig::is_default")]
    pub repo_setup: RepoSetupConfig,
    #[serde(default, skip_serializing_if = "PrBotConfig::is_default")]
    pub pr_bot: PrBotConfig,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PrBotConfig {
    pub logins: Vec<String>,
}

impl Default for PrBotConfig {
    fn default() -> Self {
        Self {
            logins: DEFAULT_BOT_LOGINS.iter().map(ToString::to_string).collect(),
        }
    }
}

impl PrBotConfig {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

pub const DEFAULT_GITHUB_FEEDBACK_PRS: u32 = 100;
pub const MAX_GITHUB_FEEDBACK_PRS: u32 = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RepoSetupConfig {
    pub suggest_on_instruction_files: bool,
    pub suggest_on_out_of_date_docs: bool,
    pub suggest_on_flagged_docs: bool,
    pub github_feedback: bool,
    pub github_feedback_prs: u32,
    pub github_feedback_agent_pass: bool,
}

impl Default for RepoSetupConfig {
    fn default() -> Self {
        Self {
            suggest_on_instruction_files: true,
            suggest_on_out_of_date_docs: true,
            suggest_on_flagged_docs: true,
            github_feedback: true,
            github_feedback_prs: DEFAULT_GITHUB_FEEDBACK_PRS,
            github_feedback_agent_pass: false,
        }
    }
}

impl RepoSetupConfig {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    pub fn feedback_prs(&self) -> usize {
        self.github_feedback_prs.clamp(1, MAX_GITHUB_FEEDBACK_PRS) as usize
    }

    #[must_use]
    pub fn patched(self, patch: RepoSetupPatch) -> Self {
        Self {
            suggest_on_instruction_files: patch
                .suggest_on_instruction_files
                .unwrap_or(self.suggest_on_instruction_files),
            suggest_on_out_of_date_docs: patch
                .suggest_on_out_of_date_docs
                .unwrap_or(self.suggest_on_out_of_date_docs),
            suggest_on_flagged_docs: patch
                .suggest_on_flagged_docs
                .unwrap_or(self.suggest_on_flagged_docs),
            github_feedback_agent_pass: patch
                .github_feedback_agent_pass
                .unwrap_or(self.github_feedback_agent_pass),
            ..self
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RepoSetupPatch {
    pub suggest_on_instruction_files: Option<bool>,
    pub suggest_on_out_of_date_docs: Option<bool>,
    pub suggest_on_flagged_docs: Option<bool>,
    pub github_feedback_agent_pass: Option<bool>,
}

impl RepoSetupPatch {
    pub const fn is_empty(&self) -> bool {
        self.suggest_on_instruction_files.is_none()
            && self.suggest_on_out_of_date_docs.is_none()
            && self.suggest_on_flagged_docs.is_none()
            && self.github_feedback_agent_pass.is_none()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct CommandsConfig {
    #[serde(default)]
    pub test: Option<String>,
    #[serde(default)]
    pub lint: Option<String>,
    #[serde(default)]
    pub typecheck: Option<String>,
    #[serde(default)]
    pub security: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct PackageConfig {
    pub label: Option<String>,
    pub test: Option<String>,
    pub lint: Option<String>,
    pub typecheck: Option<String>,
    pub security: Option<String>,
}

impl PackageConfig {
    pub fn command_count(&self) -> usize {
        [&self.test, &self.lint, &self.typecheck, &self.security]
            .iter()
            .filter(|c| c.is_some())
            .count()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct PackagesConfig {
    #[serde(flatten)]
    pub items: BTreeMap<String, PackageConfig>,
}

impl ErConfig {
    pub fn risk_rules(&self, repo: &str) -> RiskRules {
        RiskRules {
            project: self.risk.items.get(repo).cloned().unwrap_or_default(),
            user: self.user_risk.clone(),
        }
    }

    pub fn risk_rules_merged(&self, repo: &str, artifact: Option<RiskRuleTable>) -> RiskRules {
        RiskRules {
            project: merged_table(artifact, self.risk.items.get(repo).cloned()),
            user: self.user_risk.clone(),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct WatchedConfig {
    #[serde(default)]
    pub paths: Vec<String>,
    #[serde(default = "default_diff_mode")]
    pub diff_mode: String,
}

fn default_diff_mode() -> String {
    "content".to_string()
}

fn default_theme() -> String {
    "graphite".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FeatureFlags {
    #[serde(default = "default_true")]
    pub view_branch: bool,
    #[serde(default = "default_true")]
    pub view_unstaged: bool,
    #[serde(default = "default_true")]
    pub view_staged: bool,
    #[serde(default = "default_true")]
    pub view_history: bool,
    #[serde(default = "default_true")]
    pub view_conflicts: bool,
    #[serde(default = "default_true")]
    pub view_hidden: bool,
    #[serde(default = "default_true")]
    pub view_tour: bool,
    #[serde(default = "default_true")]
    pub arena: bool,
    #[serde(default = "default_true")]
    pub model_discovery: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentConfig {
    #[serde(default = "default_agent_cmd")]
    pub command: String,
    #[serde(default = "default_agent_args")]
    pub args: Vec<String>,
    #[serde(default)]
    pub model: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct AiHubConfig {
    #[serde(default)]
    pub flow_providers: Vec<String>,
    #[serde(default)]
    pub review_models: ReviewModelGroups,
    #[serde(default)]
    pub default_provider: Option<String>,
    #[serde(default)]
    pub default_model: Option<String>,
    #[serde(default)]
    pub default_effort: Option<String>,
    #[serde(default)]
    pub providers: BTreeMap<String, AiProviderConfig>,
    #[serde(default)]
    pub removed_catalog_providers: Vec<String>,
    #[serde(default)]
    pub max_concurrent_reviews: usize,
    #[serde(default)]
    pub agent_timeout_secs: u64,
    #[serde(default)]
    pub max_concurrent_arena_reviews: usize,
    #[serde(default)]
    pub max_concurrent_agents: usize,
}

pub const DEFAULT_MAX_CONCURRENT_REVIEWS: usize = 3;

pub const MAX_CONCURRENT_REVIEWS_RANGE: std::ops::RangeInclusive<usize> = 1..=16;

pub const DEFAULT_MAX_CONCURRENT_ARENA_REVIEWS: usize = 3;

pub const DEFAULT_MAX_CONCURRENT_AGENTS: usize =
    DEFAULT_MAX_CONCURRENT_REVIEWS + DEFAULT_MAX_CONCURRENT_ARENA_REVIEWS;

pub const DEFAULT_AGENT_TIMEOUT_SECS: u64 = 900;

pub const EFFORT_LEVELS: &[&str] = &["low", "medium", "high", "xhigh", "max"];

pub const AUTO_EFFORT: &str = "Auto";

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AiSelection {
    pub provider_id: Option<String>,
    pub model_id: Option<String>,
    pub effort: Option<String>,
}

impl AiHubConfig {
    pub const fn effective_max_concurrent_reviews(&self) -> usize {
        if self.max_concurrent_reviews == 0 {
            DEFAULT_MAX_CONCURRENT_REVIEWS
        } else {
            self.max_concurrent_reviews
        }
    }

    pub const fn effective_max_concurrent_arena_reviews(&self) -> usize {
        if self.max_concurrent_arena_reviews == 0 {
            DEFAULT_MAX_CONCURRENT_ARENA_REVIEWS
        } else {
            self.max_concurrent_arena_reviews
        }
    }

    pub fn effective_max_concurrent_agents(&self) -> usize {
        let configured = if self.max_concurrent_agents == 0 {
            DEFAULT_MAX_CONCURRENT_AGENTS
        } else {
            self.max_concurrent_agents
        };
        configured
            .max(self.effective_max_concurrent_reviews())
            .max(self.effective_max_concurrent_arena_reviews())
    }

    pub const fn effective_agent_timeout(&self) -> std::time::Duration {
        let secs = if self.agent_timeout_secs == 0 {
            DEFAULT_AGENT_TIMEOUT_SECS
        } else {
            self.agent_timeout_secs
        };
        std::time::Duration::from_secs(secs)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct AiProviderConfig {
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default = "default_agent_cmd")]
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub family: Option<String>,
    #[serde(default)]
    pub models_command: Vec<String>,
    #[serde(default)]
    pub models: Vec<AiModelConfig>,
    #[serde(default)]
    pub removed_catalog_models: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct AiModelConfig {
    pub id: String,
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub cost_per_1k_in: Option<f32>,
    #[serde(default)]
    pub cost_per_1k_out: Option<f32>,
    #[serde(default)]
    pub avg_latency_ms: Option<u32>,
    #[serde(default)]
    pub effort_levels: Vec<String>,
    #[serde(skip)]
    pub discovered: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub edited: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SummaryConfig {
    #[serde(default)]
    pub command: Option<String>,
    #[serde(default)]
    pub args: Option<Vec<String>>,
    #[serde(default)]
    pub push_to_pr: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DisplayConfig {
    #[serde(default = "default_tab_width")]
    pub tab_width: u8,
    #[serde(default = "default_true")]
    pub line_numbers: bool,
    #[serde(default)]
    pub wrap_lines: bool,
    #[serde(default)]
    pub split_diff: bool,
    #[serde(default = "default_auto_context_threshold")]
    pub auto_context_threshold: usize,
    #[serde(default = "default_theme")]
    pub theme: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HintConfig {
    #[serde(default = "default_true")]
    pub navigation: bool,
    #[serde(default = "default_true")]
    pub comments: bool,
    #[serde(default = "default_true")]
    pub staging: bool,
    #[serde(default)]
    pub verbose: bool,
}

impl Default for HintConfig {
    fn default() -> Self {
        Self {
            navigation: true,
            comments: true,
            staging: true,
            verbose: false,
        }
    }
}

const fn default_true() -> bool {
    true
}

const fn default_tab_width() -> u8 {
    4
}

const fn default_auto_context_threshold() -> usize {
    100
}

fn default_agent_cmd() -> String {
    "claude".into()
}

fn default_agent_args() -> Vec<String> {
    vec![
        "--print".into(),
        "--output-format".into(),
        "stream-json".into(),
        "-p".into(),
        "{prompt}".into(),
    ]
}

impl Default for FeatureFlags {
    fn default() -> Self {
        Self {
            view_branch: true,
            view_unstaged: true,
            view_staged: true,
            view_history: true,
            view_conflicts: true,
            view_hidden: true,
            view_tour: true,
            arena: true,
            model_discovery: true,
        }
    }
}

impl Default for AgentConfig {
    fn default() -> Self {
        Self {
            command: default_agent_cmd(),
            args: default_agent_args(),
            model: String::new(),
        }
    }
}

impl AgentConfig {
    pub fn display_name(&self) -> String {
        let basename = self.command.rsplit('/').next().unwrap_or(&self.command);
        let mut chars = basename.chars();
        match chars.next() {
            Some(c) => c.to_uppercase().to_string() + chars.as_str(),
            None => "AI".to_string(),
        }
    }
}

impl AiHubConfig {
    pub fn validate_review_models(&self, groups: &ReviewModelGroups) -> anyhow::Result<()> {
        for (tier, models) in [
            ("fast", groups.fast.as_slice()),
            ("standard", groups.standard.as_slice()),
            ("advanced", groups.advanced.as_slice()),
        ] {
            if models.is_empty() {
                anyhow::bail!("review-flow {tier} model group must not be empty");
            }
            let mut seen = HashSet::new();
            for model in models {
                if !seen.insert((model.provider_id.as_str(), model.model_id.as_str())) {
                    anyhow::bail!(
                        "review-flow {tier} model group contains duplicate {}/{}",
                        model.provider_id,
                        model.model_id
                    );
                }
                let provider = self.providers.get(&model.provider_id).ok_or_else(|| {
                    anyhow::anyhow!(
                        "review-flow {tier} model references unknown provider `{}`",
                        model.provider_id
                    )
                })?;
                if !provider
                    .models
                    .iter()
                    .any(|entry| entry.id == model.model_id)
                {
                    anyhow::bail!(
                        "review-flow {tier} model `{}` is not configured for provider `{}`",
                        model.model_id,
                        model.provider_id
                    );
                }
            }
        }
        Ok(())
    }

    pub fn has_presets(&self) -> bool {
        !self.providers.is_empty()
    }

    pub fn provider_ids(&self) -> Vec<String> {
        self.providers.keys().cloned().collect()
    }

    pub fn resolve_provider_id(&self, preferred: Option<&str>) -> Option<String> {
        if self.providers.is_empty() {
            return None;
        }

        preferred
            .and_then(|id| self.providers.contains_key(id).then(|| id.to_string()))
            .or_else(|| {
                self.default_provider
                    .as_deref()
                    .and_then(|id| self.providers.contains_key(id).then(|| id.to_string()))
            })
            .or_else(|| self.providers.keys().next().cloned())
    }

    pub fn resolve_model_id(&self, provider_id: &str, preferred: Option<&str>) -> Option<String> {
        let provider = self.providers.get(provider_id)?;
        if provider.models.is_empty() {
            return None;
        }

        preferred
            .and_then(|id| {
                provider
                    .models
                    .iter()
                    .any(|m| m.id == id)
                    .then(|| id.to_string())
            })
            .or_else(|| {
                self.default_model.as_deref().and_then(|id| {
                    provider
                        .models
                        .iter()
                        .any(|m| m.id == id)
                        .then(|| id.to_string())
                })
            })
            .or_else(|| provider.models.first().map(|m| m.id.clone()))
    }

    pub fn resolve_default_selection(&self, agent: &AgentConfig) -> AiSelection {
        let provider_id = self.resolve_provider_id(self.default_provider.as_deref());
        let model_id = provider_id
            .as_deref()
            .and_then(|id| self.resolve_model_id(id, self.default_model.as_deref()));
        let effort = resolve_effort_for_model(
            self,
            agent,
            provider_id.as_deref(),
            model_id.as_deref(),
            self.default_effort.as_deref(),
            None,
        );
        AiSelection {
            provider_id,
            model_id,
            effort,
        }
    }

    pub fn resolve_selection(
        &self,
        provider_id: &str,
        model_id: Option<&str>,
        agent: &AgentConfig,
        runtime_effort: Option<&str>,
    ) -> anyhow::Result<AiSelection> {
        let provider = self
            .providers
            .get(provider_id)
            .ok_or_else(|| anyhow::anyhow!("Unknown AI provider: {provider_id}"))?;
        if let Some(model_id) = model_id {
            if !provider.models.iter().any(|model| model.id == model_id) {
                return Err(anyhow::anyhow!(
                    "Unknown model '{model_id}' for provider '{provider_id}'"
                ));
            }
        }

        let resolved_model = self.resolve_model_id(provider_id, model_id);
        let effort = resolve_effort_for_model(
            self,
            agent,
            Some(provider_id),
            resolved_model.as_deref(),
            runtime_effort,
            None,
        );
        Ok(AiSelection {
            provider_id: Some(provider_id.to_string()),
            model_id: resolved_model,
            effort,
        })
    }

    pub fn set_default_selection(
        &mut self,
        provider_id: &str,
        model_id: Option<&str>,
        agent: &AgentConfig,
    ) -> anyhow::Result<AiSelection> {
        self.set_default_selection_with_effort(provider_id, model_id, None, agent)
    }

    pub fn set_default_selection_with_effort(
        &mut self,
        provider_id: &str,
        model_id: Option<&str>,
        effort: Option<&str>,
        agent: &AgentConfig,
    ) -> anyhow::Result<AiSelection> {
        let provider = self
            .providers
            .get(provider_id)
            .ok_or_else(|| anyhow::anyhow!("Unknown AI provider: {provider_id}"))?;
        if let Some(model_id) = model_id {
            if !provider.models.iter().any(|model| model.id == model_id) {
                return Err(anyhow::anyhow!(
                    "Unknown model '{model_id}' for provider '{provider_id}'"
                ));
            }
        }

        let resolved_model = self.resolve_model_id(provider_id, model_id);
        if let Some(requested) = effort {
            let normalized = normalize_effort(
                self,
                Some(provider_id),
                resolved_model.as_deref(),
                Some(requested),
            );
            let raw = requested.trim();
            if normalized.is_none() && !raw.is_empty() && !raw.eq_ignore_ascii_case("auto") {
                anyhow::bail!("Effort is unsupported for the selected model");
            }
        }

        self.default_provider = Some(provider_id.to_string());
        self.default_model = resolved_model;
        let effort_to_keep = if effort.is_some() {
            effort.map(str::to_string)
        } else {
            self.default_effort.clone()
        };
        self.default_effort = normalize_effort(
            self,
            Some(provider_id),
            self.default_model.as_deref(),
            effort_to_keep.as_deref(),
        );

        Ok(self.resolve_default_selection(agent))
    }

    pub fn hub_model_exists(&self, model_id: &str) -> bool {
        self.providers
            .values()
            .any(|provider| provider.models.iter().any(|model| model.id == model_id))
    }
}

impl AiProviderConfig {
    pub fn display_name(&self, provider_id: &str) -> String {
        self.label
            .clone()
            .unwrap_or_else(|| title_case(provider_id))
    }
}

pub fn effort_levels_for_hub_model<'a>(
    hub: &'a AiHubConfig,
    provider_id: Option<&str>,
    model_id: Option<&str>,
) -> &'a [String] {
    provider_id
        .and_then(|provider| hub.providers.get(provider))
        .and_then(|provider| {
            model_id.and_then(|model| provider.models.iter().find(|m| m.id == model))
        })
        .map(|model| model.effort_levels.as_slice())
        .unwrap_or(&[])
}

pub fn normalize_effort(
    hub: &AiHubConfig,
    provider_id: Option<&str>,
    model_id: Option<&str>,
    effort: Option<&str>,
) -> Option<String> {
    let value = effort?.trim();
    if value.is_empty() || value.eq_ignore_ascii_case("auto") {
        return None;
    }
    effort_levels_for_hub_model(hub, provider_id, model_id)
        .iter()
        .any(|level| level == value)
        .then(|| value.to_string())
}

pub fn resolve_effort(
    hub: &AiHubConfig,
    _agent: &AgentConfig,
    runtime: Option<&str>,
    run_override: Option<&str>,
) -> Option<String> {
    let pick = |s: Option<&str>| {
        s.filter(|v| !v.trim().is_empty())
            .map(|v| v.trim().to_string())
    };
    pick(run_override)
        .or_else(|| pick(runtime))
        .or_else(|| pick(hub.default_effort.as_deref()))
}

pub fn resolve_effort_for_model(
    hub: &AiHubConfig,
    agent: &AgentConfig,
    provider_id: Option<&str>,
    model_id: Option<&str>,
    runtime: Option<&str>,
    run_override: Option<&str>,
) -> Option<String> {
    let candidate = resolve_effort(hub, agent, runtime, run_override);
    normalize_effort(hub, provider_id, model_id, candidate.as_deref())
}

impl AiModelConfig {
    pub fn display_name(&self) -> String {
        self.label.clone().unwrap_or_else(|| self.id.clone())
    }
}

fn title_case(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(c) => c.to_uppercase().to_string() + chars.as_str(),
        None => "AI".to_string(),
    }
}

impl Default for DisplayConfig {
    fn default() -> Self {
        Self {
            tab_width: default_tab_width(),
            line_numbers: true,
            wrap_lines: false,
            split_diff: false,
            auto_context_threshold: default_auto_context_threshold(),
            theme: default_theme(),
        }
    }
}

impl ErConfig {
    pub fn resolve_command(&self, name: &str) -> Option<String> {
        match name {
            "test" => self.commands.test.clone(),
            "lint" => self.commands.lint.clone(),
            "typecheck" => self.commands.typecheck.clone(),
            "security" => self.commands.security.clone(),
            _ => None,
        }
    }

    pub fn has_packages(&self) -> bool {
        !self.packages.items.is_empty()
    }

    pub fn resolve_package_command(&self, package_id: &str, command: &str) -> Option<String> {
        let pkg = self.packages.items.get(package_id)?;
        match command {
            "test" => pkg.test.clone(),
            "lint" => pkg.lint.clone(),
            "typecheck" => pkg.typecheck.clone(),
            "security" => pkg.security.clone(),
            _ => None,
        }
    }
}

#[cfg(test)]
pub(crate) mod test_support {
    use super::{RiskRuleTable, RiskRules};
    use crate::risk_rules::RiskRule;

    pub(crate) fn risk_rules(entries: &[(&str, &str)], default: Option<&str>) -> RiskRules {
        RiskRules {
            project: RiskRuleTable {
                default: default.map(str::to_string),
                rules: entries
                    .iter()
                    .map(|(key, tier)| ((*key).to_string(), RiskRule::from(*tier)))
                    .collect(),
            },
            user: RiskRuleTable::default(),
        }
    }
}
