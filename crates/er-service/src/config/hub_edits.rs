use super::{remove_ai_model, remove_ai_provider};
use er_agent::argv::validate_provider_config;
use er_core::config::{split_shell_args, AiModelConfig, AiProviderConfig, ErConfig};

#[derive(Debug, Clone, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderUpsert {
    pub id: String,
    pub original_id: Option<String>,
    pub label: Option<String>,
    pub command: String,
    pub args: String,
    pub family: Option<String>,
    pub models_command: Option<String>,
}

#[derive(Debug, Clone, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelUpsert {
    pub id: String,
    pub original_id: Option<String>,
    pub label: Option<String>,
    pub description: Option<String>,
    pub args: String,
    pub effort_levels: Vec<String>,
    pub cost_per_1k_in: Option<f32>,
    pub cost_per_1k_out: Option<f32>,
    pub avg_latency_ms: Option<u32>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HubEdit {
    pub warnings: Vec<String>,
    pub defaults_changed: bool,
}

pub fn upsert_provider(config: &mut ErConfig, provider: ProviderUpsert) -> Result<HubEdit, String> {
    let id = provider.id.trim().to_string();
    let original_id = provider
        .original_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != id.as_str())
        .map(|s| s.to_string());

    let mut existing_models = Vec::new();
    let mut existing_tombstones = Vec::new();
    let source_key = original_id.as_deref().unwrap_or(id.as_str());
    if let Some(prev) = config.ai_hub.providers.get(source_key) {
        existing_models = prev.models.clone();
        existing_tombstones = prev.removed_catalog_models.clone();
    }

    let cfg = AiProviderConfig {
        label: provider.label.filter(|s| !s.trim().is_empty()),
        command: provider.command,
        args: split_shell_args(&provider.args),
        family: provider.family.filter(|s| !s.trim().is_empty()),
        models_command: provider
            .models_command
            .map(|s| split_shell_args(&s))
            .unwrap_or_default(),
        models: existing_models,
        removed_catalog_models: existing_tombstones,
    };
    let warnings = validate_provider_config(&id, &cfg)?;

    let renamed = original_id.is_some();
    if let Some(old) = original_id {
        config.ai_hub.providers.remove(&old);
        if config.ai_hub.default_provider.as_deref() == Some(old.as_str()) {
            config.ai_hub.default_provider = Some(id.clone());
        }
    }
    config.ai_hub.providers.insert(id.clone(), cfg);
    let defaults_changed =
        renamed || config.ai_hub.default_provider.as_deref() == Some(id.as_str());
    Ok(HubEdit {
        warnings,
        defaults_changed,
    })
}

pub fn delete_provider(config: &mut ErConfig, provider_id: &str) -> Result<(), String> {
    let id = provider_id.trim();
    if id.is_empty() {
        return Err("provider_id must not be empty".into());
    }
    remove_ai_provider(&mut config.ai_hub, id);
    if config.ai_hub.default_provider.as_deref() == Some(id) {
        let selection = config.ai_hub.resolve_default_selection(&config.agent);
        config.ai_hub.default_provider = selection.provider_id;
        config.ai_hub.default_model = selection.model_id;
    }
    Ok(())
}

pub fn upsert_model(
    config: &mut ErConfig,
    provider_id: &str,
    model: ModelUpsert,
) -> Result<HubEdit, String> {
    let pid = provider_id.trim().to_string();
    let provider = config
        .ai_hub
        .providers
        .get_mut(&pid)
        .ok_or_else(|| format!("unknown provider: {pid}"))?;

    let new_id = model.id.trim().to_string();
    if new_id.is_empty() {
        return Err("model id must not be empty".into());
    }
    let original_id = model
        .original_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != new_id.as_str())
        .map(|s| s.to_string());

    if let Some(old) = &original_id {
        provider.models.retain(|m| m.id != *old);
    } else {
        provider.models.retain(|m| m.id != new_id);
    }

    provider.models.push(AiModelConfig {
        id: new_id.clone(),
        label: model.label.filter(|s| !s.trim().is_empty()),
        description: model.description.filter(|s| !s.trim().is_empty()),
        args: split_shell_args(&model.args),
        cost_per_1k_in: model.cost_per_1k_in,
        cost_per_1k_out: model.cost_per_1k_out,
        avg_latency_ms: model.avg_latency_ms,
        effort_levels: model.effort_levels,
        discovered: false,
        edited: true,
    });

    let warnings = validate_provider_config(&pid, provider)?;

    if let Some(old) = original_id {
        if config.ai_hub.default_model.as_deref() == Some(old.as_str())
            && config.ai_hub.default_provider.as_deref() == Some(pid.as_str())
        {
            config.ai_hub.default_model = Some(new_id);
        }
    }
    Ok(HubEdit {
        warnings,
        defaults_changed: false,
    })
}

pub fn delete_model(
    config: &mut ErConfig,
    provider_id: &str,
    model_id: &str,
) -> Result<(), String> {
    let pid = provider_id.trim();
    let mid = model_id.trim();
    remove_ai_model(&mut config.ai_hub, pid, mid)?;
    if config.ai_hub.default_provider.as_deref() == Some(pid)
        && config.ai_hub.default_model.as_deref() == Some(mid)
    {
        let selection = config.ai_hub.resolve_default_selection(&config.agent);
        config.ai_hub.default_model = selection.model_id;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn provider(id: &str, original_id: Option<&str>, command: &str) -> ProviderUpsert {
        ProviderUpsert {
            id: id.into(),
            original_id: original_id.map(str::to_string),
            label: None,
            command: command.into(),
            args: "{prompt}".into(),
            family: None,
            models_command: None,
        }
    }

    fn with_custom_default() -> ErConfig {
        let mut config = ErConfig::default();
        config.ai_hub.providers.insert(
            "custom".into(),
            AiProviderConfig {
                command: "mytool".into(),
                models: vec![AiModelConfig {
                    id: "m1".into(),
                    ..Default::default()
                }],
                removed_catalog_models: vec!["gone".into()],
                ..Default::default()
            },
        );
        config.ai_hub.default_provider = Some("custom".into());
        config
    }

    #[test]
    fn a_renamed_provider_keeps_its_models_and_tombstones_and_carries_the_default() {
        let mut config = with_custom_default();
        let edit = upsert_provider(&mut config, provider("renamed", Some("custom"), "mytool"))
            .expect("a valid rename");
        assert!(edit.defaults_changed);
        assert!(!config.ai_hub.providers.contains_key("custom"));
        let renamed = &config.ai_hub.providers["renamed"];
        let models: Vec<&str> = renamed.models.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(models, ["m1"]);
        assert_eq!(renamed.removed_catalog_models, ["gone"]);
        assert_eq!(config.ai_hub.default_provider.as_deref(), Some("renamed"));
    }

    #[test]
    fn an_invalid_provider_is_refused_without_changing_the_config() {
        let mut config = with_custom_default();
        let before = serde_json::to_value(&config).expect("serialize");
        assert!(upsert_provider(&mut config, provider("renamed", Some("custom"), " ")).is_err());
        assert_eq!(serde_json::to_value(&config).expect("serialize"), before);
    }

    #[test]
    fn only_an_edit_to_the_default_provider_reports_a_default_change() {
        let mut config = with_custom_default();
        let other = upsert_provider(&mut config, provider("other", None, "other"))
            .expect("a valid provider");
        assert!(!other.defaults_changed);
        let default = upsert_provider(&mut config, provider("custom", None, "mytool2"))
            .expect("a valid provider");
        assert!(default.defaults_changed);
    }

    #[test]
    fn a_model_edit_names_a_provider_that_exists() {
        let mut config = with_custom_default();
        assert_eq!(
            delete_model(&mut config, "missing", "m1"),
            Err("unknown provider: missing".to_string())
        );
    }
}
