use std::collections::HashSet;

use super::{AiHubConfig, AiModelConfig, ErConfig};

fn merge_catalog_models(
    saved: Vec<AiModelConfig>,
    presets: Vec<AiModelConfig>,
    removed: &[String],
) -> Vec<AiModelConfig> {
    let (copies, mut models): (Vec<_>, Vec<_>) = saved
        .into_iter()
        .partition(|m| presets.iter().any(|p| p.id == m.id));
    for preset in presets {
        if removed.contains(&preset.id) {
            continue;
        }
        let edited = copies.iter().find(|m| m.id == preset.id && m.edited);
        models.push(edited.cloned().unwrap_or(preset));
    }
    models
}

pub fn supplement_ai_hub(hub: &mut AiHubConfig, catalog: &AiHubConfig) {
    let catalog = catalog.clone();
    if hub.providers.is_empty() {
        let removed_providers = std::mem::take(&mut hub.removed_catalog_providers);
        let saved_default_provider = hub.default_provider.clone();
        let saved_default_model = hub.default_model.clone();
        let catalog_default_provider = catalog.default_provider.clone();
        let catalog_default_model = catalog.default_model.clone();
        hub.providers = catalog.providers;
        hub.removed_catalog_providers = removed_providers;
        for id in hub.removed_catalog_providers.clone() {
            hub.providers.remove(&id);
        }
        let saved_provider_is_available = saved_default_provider
            .as_deref()
            .is_some_and(|id| hub.providers.contains_key(id));
        let selected_provider = if saved_provider_is_available {
            saved_default_provider.as_deref()
        } else {
            catalog_default_provider.as_deref()
        };
        let saved_model_is_available = saved_default_model.as_deref().is_some_and(|model_id| {
            selected_provider.is_some_and(|provider_id| {
                hub.providers
                    .get(provider_id)
                    .is_some_and(|provider| provider.models.iter().any(|m| m.id == model_id))
            })
        });
        if saved_provider_is_available
            && (saved_default_model.is_none() || saved_model_is_available)
        {
            hub.default_provider = saved_default_provider;
            hub.default_model = saved_default_model;
        } else if !saved_provider_is_available && saved_model_is_available {
            hub.default_provider = catalog_default_provider;
            hub.default_model = saved_default_model;
        } else {
            hub.default_provider = catalog_default_provider;
            hub.default_model = catalog_default_model;
        }
        return;
    }

    let removed_providers: HashSet<&str> = hub
        .removed_catalog_providers
        .iter()
        .map(String::as_str)
        .collect();

    for (id, catalog_provider) in catalog.providers {
        if removed_providers.contains(id.as_str()) {
            continue;
        }
        match hub.providers.get_mut(&id) {
            Some(existing) => {
                if existing.family.is_none() {
                    existing.family = catalog_provider.family.clone();
                }
                if existing.models_command.is_empty() && !catalog_provider.models_command.is_empty()
                {
                    existing.models_command = catalog_provider.models_command.clone();
                }
                existing.models = merge_catalog_models(
                    std::mem::take(&mut existing.models),
                    catalog_provider.models,
                    &existing.removed_catalog_models,
                );
            }
            None => {
                hub.providers.insert(id, catalog_provider);
            }
        }
    }

    for provider in hub.providers.values_mut() {
        for model in &mut provider.models {
            if model.id == "grok-4.5"
                && model.args.len() == 2
                && model.args[0] == "--model"
                && model.args[1] == "grok-4.5"
            {
                model.args = vec!["--model".into(), "cursor-grok-4.5-high".into()];
            }
        }
    }
}

pub fn remove_ai_provider(hub: &mut AiHubConfig, id: &str, catalog: &AiHubConfig) {
    hub.providers.remove(id);
    if catalog.providers.contains_key(id) && !hub.removed_catalog_providers.iter().any(|p| p == id)
    {
        hub.removed_catalog_providers.push(id.to_string());
    }
}

pub fn remove_ai_model(
    hub: &mut AiHubConfig,
    provider_id: &str,
    model_id: &str,
    catalog: &AiHubConfig,
) -> Result<(), String> {
    let provider = hub
        .providers
        .get_mut(provider_id)
        .ok_or_else(|| format!("unknown provider: {provider_id}"))?;
    provider.models.retain(|m| m.id != model_id);
    let catalog_has = catalog
        .providers
        .get(provider_id)
        .map(|p| p.models.iter().any(|m| m.id == model_id))
        .unwrap_or(false);
    if catalog_has
        && !provider
            .removed_catalog_models
            .iter()
            .any(|m| m == model_id)
    {
        provider.removed_catalog_models.push(model_id.to_string());
    }
    Ok(())
}

pub fn persisted_config(config: &ErConfig, catalog: &AiHubConfig) -> ErConfig {
    let mut to_save = config.clone();
    for (id, provider) in &mut to_save.ai_hub.providers {
        let presets = catalog.providers.get(id);
        let is_preset =
            |model_id: &str| presets.is_some_and(|p| p.models.iter().any(|m| m.id == model_id));
        provider
            .models
            .retain(|m| !m.discovered && (m.edited || !is_preset(&m.id)));
    }
    to_save
}
