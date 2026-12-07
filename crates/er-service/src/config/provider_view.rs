use er_agent::argv::{ProviderFamily, KNOWN_FAMILY_IDS};
use er_core::config::{
    settings_fields_grouped, AiHubConfig, ErConfig, ReviewModelGroups, SettingsFieldsGrouped,
};

#[derive(Debug, Clone, serde::Serialize)]
pub struct AiProviderInfo {
    pub id: String,
    pub label: String,
    pub models: Vec<AiModelInfo>,
    pub is_selected: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub family: Option<String>,
    pub has_models_command: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub args: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub models_command: Option<String>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct AiModelInfo {
    pub id: String,
    pub label: String,
    pub is_selected: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cost_per_1k_in: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cost_per_1k_out: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub avg_latency_ms: Option<u32>,
    pub effort_levels: Vec<String>,
    pub discovered: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub args: Option<String>,
}

pub fn map_ai_providers(
    hub: &AiHubConfig,
    selected_provider_id: Option<&str>,
    selected_model_id: Option<&str>,
) -> Vec<AiProviderInfo> {
    hub.providers
        .iter()
        .map(|(id, cfg)| {
            let is_selected = selected_provider_id == Some(id.as_str());
            AiProviderInfo {
                id: id.clone(),
                label: cfg.display_name(id),
                is_selected,
                family: cfg
                    .family
                    .clone()
                    .or_else(|| cfg.cli_family().id().map(|s| s.to_string())),
                has_models_command: !cfg.models_command.is_empty(),
                command: Some(cfg.command.clone()),
                args: Some(cfg.args.join(" ")),
                models_command: (!cfg.models_command.is_empty())
                    .then(|| cfg.models_command.join(" ")),
                models: cfg
                    .models
                    .iter()
                    .map(|m| AiModelInfo {
                        id: m.id.clone(),
                        label: m.display_name(),
                        is_selected: is_selected && selected_model_id == Some(m.id.as_str()),
                        description: m.description.clone(),
                        cost_per_1k_in: m.cost_per_1k_in,
                        cost_per_1k_out: m.cost_per_1k_out,
                        avg_latency_ms: m.avg_latency_ms,
                        effort_levels: m.effort_levels.clone(),
                        discovered: m.discovered,
                        args: Some(m.args.join(" ")),
                    })
                    .collect(),
            }
        })
        .collect()
}

#[derive(Debug, Clone)]
pub struct ConfigHubView {
    pub fields: SettingsFieldsGrouped,
    pub providers: Vec<AiProviderInfo>,
    pub review_models: ReviewModelGroups,
    pub active_effort: Option<String>,
    pub family_options: Vec<String>,
}

pub fn config_hub_view(config: &ErConfig) -> ConfigHubView {
    let hub = &config.ai_hub;
    let selection = hub.resolve_default_selection(&config.agent);
    ConfigHubView {
        fields: settings_fields_grouped(config),
        providers: map_ai_providers(
            hub,
            selection.provider_id.as_deref(),
            selection.model_id.as_deref(),
        ),
        review_models: hub.review_models.clone(),
        active_effort: selection.effort,
        family_options: KNOWN_FAMILY_IDS.iter().map(|s| (*s).to_string()).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use er_core::config::{AiModelConfig, AiProviderConfig};

    fn provider(command: &str, models: &[&str]) -> AiProviderConfig {
        AiProviderConfig {
            command: command.into(),
            models: models
                .iter()
                .map(|id| AiModelConfig {
                    id: (*id).into(),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        }
    }

    #[test]
    fn settings_highlights_the_persisted_default_pair() {
        let mut config = ErConfig::default();
        config
            .ai_hub
            .providers
            .insert("first".into(), provider("first-cli", &["a", "b"]));
        config
            .ai_hub
            .providers
            .insert("second".into(), provider("second-cli", &["a"]));
        config.ai_hub.default_provider = Some("first".into());
        config.ai_hub.default_model = Some("b".into());

        let view = config_hub_view(&config);
        let selected: Vec<(&str, Vec<&str>)> = view
            .providers
            .iter()
            .filter(|p| p.is_selected)
            .map(|p| {
                let models = p
                    .models
                    .iter()
                    .filter(|m| m.is_selected)
                    .map(|m| m.id.as_str())
                    .collect();
                (p.id.as_str(), models)
            })
            .collect();
        assert_eq!(selected, [("first", vec!["b"])]);
    }

    #[test]
    fn a_provider_without_a_family_shows_the_one_its_command_implies() {
        let mut config = ErConfig::default();
        config
            .ai_hub
            .providers
            .insert("mine".into(), provider("/usr/local/bin/codex", &[]));
        let view = config_hub_view(&config);
        assert_eq!(view.providers[0].family.as_deref(), Some("codex"));
        assert_eq!(
            view.family_options,
            KNOWN_FAMILY_IDS
                .iter()
                .map(|id| (*id).to_string())
                .collect::<Vec<_>>()
        );
    }
}
