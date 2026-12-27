use super::*;
use super::{persisted_config, remove_ai_model, remove_ai_provider, supplement_ai_hub};
use er_agent::argv::{
    effort_display_label, inject_provider_effort, validate_provider_config, CliFamily,
    ProviderFamily,
};
use er_core::config::*;
use std::collections::BTreeMap;

#[test]
fn supplement_ai_hub_populates_empty_hub_from_catalog() {
    let mut hub = AiHubConfig::default();
    assert!(hub.providers.is_empty());
    supplement_ai_hub(&mut hub);
    assert_eq!(hub.providers.len(), 4);
    assert!(hub.providers.contains_key("codex"));
}

#[test]
fn supplement_ai_hub_adds_catalog_models_to_user_provider() {
    let mut hub = AiHubConfig::default();
    hub.providers.insert(
        "codex".into(),
        AiProviderConfig {
            command: "codex".into(),
            models: vec![AiModelConfig {
                id: "my-codex-model".into(),
                ..Default::default()
            }],
            ..Default::default()
        },
    );

    supplement_ai_hub(&mut hub);

    let codex = hub.providers.get("codex").unwrap();
    assert_eq!(codex.models[0].id, "my-codex-model");
    assert!(!codex.models.iter().any(|m| m.id == "gpt-5.3-codex"));
    assert!(codex.models.iter().any(|m| m.id == "gpt-6-astra"));
    assert!(codex.models.iter().any(|m| m.id == "gpt-6-sol"));
    assert!(codex.models.iter().any(|m| m.id == "gpt-6-luna"));
    assert!(codex.models.iter().any(|m| m.id == "gpt-5.6-sol"));
    assert!(codex.models.iter().any(|m| m.id == "gpt-5.6-terra"));
    assert!(codex.models.iter().any(|m| m.id == "gpt-5.6-luna"));
}

#[test]
fn flow_providers_persisted_config_round_trip() {
    let mut config = ErConfig::default();
    config.ai_hub.flow_providers = vec!["alpha".into(), "beta".into()];
    let persisted = persisted_config(&config);
    let encoded = toml::to_string(&persisted).unwrap();
    let decoded: ErConfig = toml::from_str(&encoded).unwrap();
    assert_eq!(decoded.ai_hub.flow_providers, config.ai_hub.flow_providers);
}

#[test]
fn config_hub_dynamic_ai_cycles_follow_catalog_metadata_and_auto() {
    let mut config = ErConfig::default();
    supplement_ai_hub(&mut config.ai_hub);
    let items = config_hub_items_for_scope(&config, SettingsScope::General);
    let (provider_options, provider_get, provider_set) = items
        .iter()
        .find_map(|item| match item {
            ConfigItem::DynamicStringCycle {
                label,
                options,
                get,
                set,
                ..
            } if label == "Provider" => Some((*options, *get, *set)),
            _ => None,
        })
        .expect("provider cycle");
    assert!(provider_options(&config).contains(&"codex".into()));
    provider_set(&mut config, "codex".into());
    assert_eq!(provider_get(&config), "codex");

    let (model_options, _, model_set) = items
        .iter()
        .find_map(|item| match item {
            ConfigItem::DynamicStringCycle {
                label,
                options,
                get,
                set,
                ..
            } if label == "Model" => Some((*options, *get, *set)),
            _ => None,
        })
        .expect("model cycle");
    assert!(model_options(&config).contains(&"gpt-6-luna".into()));
    model_set(&mut config, "gpt-6-luna".into());

    let (effort_options, effort_get, effort_set) = items
        .iter()
        .find_map(|item| match item {
            ConfigItem::DynamicStringCycle {
                label,
                options,
                get,
                set,
                ..
            } if label == "Effort / reasoning" => Some((*options, *get, *set)),
            _ => None,
        })
        .expect("effort cycle");
    assert_eq!(effort_options(&config)[0], AUTO_EFFORT);
    assert!(effort_options(&config).contains(&"xhigh".into()));
    effort_set(&mut config, "xhigh".into());
    assert_eq!(effort_get(&config), "xhigh");
    effort_set(&mut config, AUTO_EFFORT.into());
    assert_eq!(effort_get(&config), AUTO_EFFORT);
}

#[test]
fn hub_model_effort_levels() {
    let mut hub = AiHubConfig::default();
    hub.providers.insert(
        "claude".into(),
        AiProviderConfig {
            models: vec![
                AiModelConfig {
                    id: "sonnet-5".into(),
                    effort_levels: EFFORT_LEVELS.iter().map(|s| s.to_string()).collect(),
                    ..Default::default()
                },
                AiModelConfig {
                    id: "haiku-4.5".into(),
                    ..Default::default()
                },
            ],
            ..Default::default()
        },
    );
    assert!(
        effort_levels_for_hub_model(&hub, Some("claude"), Some("sonnet-5"))
            .iter()
            .any(|level| level == "xhigh")
    );
    assert!(effort_levels_for_hub_model(&hub, Some("claude"), Some("haiku-4.5")).is_empty());
    assert!(normalize_effort(&hub, Some("claude"), Some("sonnet-5"), Some("Auto")).is_none());
    assert!(normalize_effort(&hub, Some("claude"), Some("haiku-4.5"), Some("high")).is_none());
    assert_eq!(effort_display_label("high"), "High");
    assert_eq!(effort_display_label("xhigh"), "XHigh");
}

#[test]
fn supplement_ai_hub_adds_missing_catalog_models() {
    let mut hub = AiHubConfig {
        providers: BTreeMap::from([(
            "claude".into(),
            AiProviderConfig {
                models: vec![AiModelConfig {
                    id: "custom-model".into(),
                    label: Some("Custom model".into()),
                    ..Default::default()
                }],
                ..Default::default()
            },
        )]),
        ..Default::default()
    };

    supplement_ai_hub(&mut hub);

    let claude = hub.providers.get("claude").expect("claude provider");
    let ids: Vec<&str> = claude.models.iter().map(|m| m.id.as_str()).collect();
    assert!(ids.contains(&"sonnet-5.5"), "missing sonnet-5.5: {ids:?}");
    assert!(ids.contains(&"opus-5.5"), "missing opus-5.5: {ids:?}");
    assert!(ids.contains(&"haiku-5.5"), "missing haiku-5.5: {ids:?}");

    let opus_5 = claude
        .models
        .iter()
        .find(|m| m.id == "opus-5.5")
        .expect("opus-5.5 entry");
    assert_eq!(opus_5.label.as_deref(), Some("Opus 5.5"));
    assert_eq!(
        opus_5.args,
        vec!["--model".to_string(), "claude-opus-5-5".to_string()]
    );

    assert_eq!(claude.models[0].id, "custom-model");
}

fn claude_hub(models: Vec<AiModelConfig>) -> AiHubConfig {
    AiHubConfig {
        default_provider: Some("claude".into()),
        providers: BTreeMap::from([(
            "claude".into(),
            AiProviderConfig {
                models,
                ..Default::default()
            },
        )]),
        ..Default::default()
    }
}

fn claude_ids(hub: &AiHubConfig) -> Vec<&str> {
    hub.providers["claude"]
        .models
        .iter()
        .map(|m| m.id.as_str())
        .collect()
}

#[test]
fn supplement_ai_hub_rebuilds_saved_preset_copies_from_the_catalog() {
    let preset = |id: &str| AiModelConfig {
        id: id.into(),
        ..Default::default()
    };
    let mut hub = claude_hub(vec![
        preset("fable-5.1"),
        AiModelConfig {
            cost_per_1k_in: Some(0.5),
            label: Some("Opus (old)".into()),
            ..preset("opus-5.5")
        },
        preset("sonnet-5.5"),
    ]);

    supplement_ai_hub(&mut hub);

    let catalog = ai_hub_catalog();
    let catalog_ids: Vec<&str> = catalog.providers["claude"]
        .models
        .iter()
        .map(|m| m.id.as_str())
        .collect();
    assert_eq!(claude_ids(&hub), catalog_ids);
    let opus = hub.providers["claude"]
        .models
        .iter()
        .find(|m| m.id == "opus-5.5")
        .unwrap();
    assert_eq!(opus.label.as_deref(), Some("Opus 5.5"));
    assert_eq!(opus.cost_per_1k_in, Some(0.004));
}

#[test]
fn supplement_ai_hub_keeps_an_edited_preset() {
    let mut hub = claude_hub(vec![AiModelConfig {
        id: "opus-5.5".into(),
        args: vec![
            "--model".into(),
            "claude-opus-5-5".into(),
            "--verbose".into(),
        ],
        edited: true,
        ..Default::default()
    }]);

    supplement_ai_hub(&mut hub);

    let opus = hub.providers["claude"]
        .models
        .iter()
        .find(|m| m.id == "opus-5.5")
        .unwrap();
    assert!(opus.args.iter().any(|a| a == "--verbose"));
    assert_eq!(opus.label, None, "the edit is kept whole, not merged");
}

#[test]
fn persisted_config_writes_only_what_the_catalog_cannot_rebuild() {
    let mut config = ErConfig {
        ai_hub: claude_hub(vec![
            AiModelConfig {
                id: "my-model".into(),
                ..Default::default()
            },
            AiModelConfig {
                id: "opus-5.5".into(),
                edited: true,
                ..Default::default()
            },
        ]),
        ..Default::default()
    };
    supplement_ai_hub(&mut config.ai_hub);
    config
        .ai_hub
        .providers
        .get_mut("claude")
        .unwrap()
        .models
        .push(AiModelConfig {
            id: "found-by-cli".into(),
            discovered: true,
            ..Default::default()
        });
    let loaded = claude_ids(&config.ai_hub)
        .into_iter()
        .filter(|id| *id != "found-by-cli")
        .map(str::to_string)
        .collect::<Vec<_>>();

    let saved = persisted_config(&config);

    assert_eq!(claude_ids(&saved.ai_hub), ["my-model", "opus-5.5"]);
    let toml = toml::to_string_pretty(&saved).unwrap();
    assert_eq!(toml.matches("edited = true").count(), 1);
    assert!(!toml.contains("edited = false"));

    let mut reloaded: ErConfig = toml::from_str(&toml).unwrap();
    supplement_ai_hub(&mut reloaded.ai_hub);
    assert_eq!(claude_ids(&reloaded.ai_hub), loaded);
}

#[test]
fn supplement_ai_hub_is_idempotent_and_keeps_custom_providers() {
    let mut hub = AiHubConfig {
        default_provider: Some("claude".into()),
        default_model: Some("sonnet-5.5".into()),
        providers: BTreeMap::from([
            (
                "claude".into(),
                AiProviderConfig {
                    command: "claude".into(),
                    ..Default::default()
                },
            ),
            (
                "codex".into(),
                AiProviderConfig {
                    command: "codex".into(),
                    ..Default::default()
                },
            ),
            (
                "custom-provider".into(),
                AiProviderConfig {
                    command: "custom-cli".into(),
                    models: vec![AiModelConfig {
                        id: "custom-model".into(),
                        ..Default::default()
                    }],
                    ..Default::default()
                },
            ),
        ]),
        ..Default::default()
    };

    supplement_ai_hub(&mut hub);

    assert_eq!(hub.default_provider.as_deref(), Some("claude"));
    assert_eq!(hub.default_model.as_deref(), Some("sonnet-5.5"));
    let codex = &hub.providers["codex"];
    let catalog_first = &ai_hub_catalog().providers["codex"].models[0].id;
    assert_eq!(
        codex.models.first().map(|model| &model.id),
        Some(catalog_first)
    );
    assert_eq!(
        hub.providers["custom-provider"].models[0].id,
        "custom-model"
    );

    let models_before_repeat = codex
        .models
        .iter()
        .map(|model| (model.id.clone(), model.args.clone()))
        .collect::<Vec<_>>();
    supplement_ai_hub(&mut hub);
    assert_eq!(
        hub.providers["codex"]
            .models
            .iter()
            .map(|model| (model.id.clone(), model.args.clone()))
            .collect::<Vec<_>>(),
        models_before_repeat
    );
    assert_eq!(hub.default_provider.as_deref(), Some("claude"));
    assert_eq!(hub.default_model.as_deref(), Some("sonnet-5.5"));
}

#[test]
fn review_model_groups_validate_nonempty_unique_known_pairs() {
    let mut hub = AiHubConfig::default();
    supplement_ai_hub(&mut hub);
    hub.validate_review_models(&hub.review_models).unwrap();

    let mut invalid = hub.review_models.clone();
    invalid.fast.clear();
    assert!(hub.validate_review_models(&invalid).is_err());

    let mut invalid = hub.review_models.clone();
    invalid.fast.push(invalid.fast[0].clone());
    assert!(hub.validate_review_models(&invalid).is_err());

    let mut invalid = hub.review_models.clone();
    invalid.fast[0].provider_id = "unknown-provider".into();
    assert!(hub.validate_review_models(&invalid).is_err());

    let mut invalid = hub.review_models.clone();
    invalid.fast[0].model_id = "unknown-model".into();
    assert!(hub.validate_review_models(&invalid).is_err());
}

#[test]
fn review_model_groups_survive_config_save_and_load() {
    let mut config = ErConfig::default();
    config.ai_hub.default_provider = Some("claude".into());
    config.ai_hub.default_model = Some("sonnet-5.5".into());
    config.ai_hub.flow_providers = vec!["codex".into()];
    config.ai_hub.review_models.fast = vec![ReviewModelRef {
        provider_id: "codex".into(),
        model_id: "gpt-6-sol".into(),
    }];
    let saved_groups = config.ai_hub.review_models.clone();
    supplement_ai_hub(&mut config.ai_hub);
    assert!(config.ai_hub.providers.contains_key("claude"));
    assert!(config.ai_hub.providers.contains_key("codex"));
    assert_eq!(config.ai_hub.review_models, saved_groups);
    assert_eq!(config.ai_hub.flow_providers, ["codex"]);
    assert_eq!(config.ai_hub.default_provider.as_deref(), Some("claude"));
    assert_eq!(config.ai_hub.default_model.as_deref(), Some("sonnet-5.5"));

    let saved = persisted_config(&config);
    let serialized = toml::to_string_pretty(&saved).unwrap();
    let loaded: ErConfig = toml::from_str(&serialized).unwrap();

    assert_eq!(loaded.ai_hub.review_models, config.ai_hub.review_models);
}

#[test]
fn supplement_ai_hub_does_not_remap_custom_model_with_retired_preset_id() {
    let mut hub = AiHubConfig {
        default_provider: Some("custom".into()),
        default_model: Some("fable-5".into()),
        providers: BTreeMap::from([
            (
                "claude".into(),
                AiProviderConfig {
                    models: vec![AiModelConfig {
                        id: "fable-5".into(),
                        ..Default::default()
                    }],
                    ..Default::default()
                },
            ),
            (
                "custom".into(),
                AiProviderConfig {
                    models: vec![
                        AiModelConfig {
                            id: "fable-5".into(),
                            ..Default::default()
                        },
                        AiModelConfig {
                            id: "custom-model".into(),
                            ..Default::default()
                        },
                    ],
                    ..Default::default()
                },
            ),
        ]),
        ..Default::default()
    };

    supplement_ai_hub(&mut hub);

    assert_eq!(hub.default_model.as_deref(), Some("fable-5"));
    assert_eq!(
        hub.resolve_default_selection(&AgentConfig::default())
            .model_id
            .as_deref(),
        Some("fable-5")
    );
}

#[test]
fn supplement_ai_hub_backfills_codex_models_command() {
    let mut hub = AiHubConfig {
        providers: BTreeMap::from([(
            "codex".into(),
            AiProviderConfig {
                command: "codex".into(),
                ..Default::default()
            },
        )]),
        ..Default::default()
    };
    supplement_ai_hub(&mut hub);
    assert_eq!(
        hub.providers["codex"].models_command,
        vec!["codex".to_string(), "debug".into(), "models".into()]
    );
}

#[test]
fn supplement_ai_hub_seeds_empty_providers() {
    let mut hub = AiHubConfig::default();
    supplement_ai_hub(&mut hub);
    assert!(hub.providers.contains_key("claude"));
    assert!(hub.providers.contains_key("codex"));
    assert!(hub.providers.contains_key("cursor"));
    assert!(hub.providers.contains_key("opencode"));
    let claude = hub.providers.get("claude").unwrap();
    assert!(
        claude.models.iter().any(|m| m.id == "opus-5.5"),
        "catalog should include opus-5.5"
    );
    let cursor = hub.providers.get("cursor").unwrap();
    let grok = cursor
        .models
        .iter()
        .find(|m| m.id == "grok-4.5")
        .expect("catalog should include grok-4.5");
    assert_eq!(
        grok.args,
        vec!["--model".to_string(), "cursor-grok-4.5-high".to_string()]
    );
    assert!(
        cursor.models.iter().any(|m| m.id == "composer-2.5"),
        "catalog should include composer-2.5"
    );
    let opencode = hub.providers.get("opencode").unwrap();
    assert_eq!(opencode.command, "opencode");
    assert!(opencode.args.iter().any(|a| a == "--auto"));
    assert!(opencode.args.last().is_some_and(|a| a.contains("{prompt}")));
    assert!(
        opencode.models.iter().any(|m| m.id == "default"),
        "catalog should include opencode default model"
    );
    assert!(
        opencode.models.iter().any(|m| m.id == "claude-sonnet-4-5"),
        "catalog should include opencode claude-sonnet-4-5"
    );
}

#[test]
fn supplement_ai_hub_repairs_stale_cursor_grok_slug() {
    let mut hub = AiHubConfig::default();
    hub.providers.insert(
        "cursor".into(),
        AiProviderConfig {
            command: "agent".into(),
            models: vec![AiModelConfig {
                id: "grok-4.5".into(),
                args: vec!["--model".into(), "grok-4.5".into()],
                ..Default::default()
            }],
            ..Default::default()
        },
    );

    supplement_ai_hub(&mut hub);

    let grok = hub
        .providers
        .get("cursor")
        .unwrap()
        .models
        .iter()
        .find(|m| m.id == "grok-4.5")
        .unwrap();
    assert_eq!(grok.args, vec!["--model", "cursor-grok-4.5-high"]);
}

#[test]
fn provider_effort_only_injects_for_effort_capable_codex_models() {
    let mut hub = AiHubConfig::default();
    supplement_ai_hub(&mut hub);
    let unsupported_effort =
        normalize_effort(&hub, Some("codex"), Some("legacy-model"), Some("high"));
    let mut unsupported_args = vec!["exec".into()];
    inject_provider_effort(
        CliFamily::Codex,
        &mut unsupported_args,
        Some("legacy-model"),
        unsupported_effort.as_deref(),
    );
    assert!(!unsupported_args
        .iter()
        .any(|arg| arg.starts_with("model_reasoning_effort=")));

    let mut supported_args = vec!["exec".into()];
    inject_provider_effort(
        CliFamily::Codex,
        &mut supported_args,
        Some("gpt-5.6-sol"),
        normalize_effort(&hub, Some("codex"), Some("gpt-5.6-sol"), Some("high")).as_deref(),
    );
    assert!(supported_args
        .iter()
        .any(|arg| arg == "model_reasoning_effort=high"));
}

#[test]
fn tombstones_block_catalog_resurrection() {
    let catalog = ai_hub_catalog();
    assert!(catalog.providers.contains_key("cursor"));
    let cursor_model = catalog
        .providers
        .get("cursor")
        .unwrap()
        .models
        .first()
        .map(|m| m.id.clone())
        .expect("cursor has models");

    let mut hub = AiHubConfig {
        removed_catalog_providers: vec!["opencode".into()],
        ..Default::default()
    };
    supplement_ai_hub(&mut hub);
    assert!(!hub.providers.contains_key("opencode"));
    assert!(hub.providers.contains_key("cursor"));

    let cursor = hub.providers.get_mut("cursor").unwrap();
    cursor.removed_catalog_models = vec![cursor_model.clone()];
    cursor.models.retain(|m| m.id != cursor_model);
    supplement_ai_hub(&mut hub);
    assert!(!hub
        .providers
        .get("cursor")
        .unwrap()
        .models
        .iter()
        .any(|m| m.id == cursor_model));
}

#[test]
fn supplement_backfills_models_command_and_family() {
    let mut hub = AiHubConfig {
        providers: std::iter::once((
            "cursor".into(),
            AiProviderConfig {
                command: "agent".into(),
                args: vec!["-p".into(), "{prompt}".into()],
                models: vec![AiModelConfig {
                    id: "custom".into(),
                    ..Default::default()
                }],
                ..Default::default()
            },
        ))
        .collect(),
        ..Default::default()
    };
    supplement_ai_hub(&mut hub);
    let cursor = hub.providers.get("cursor").unwrap();
    assert_eq!(
        cursor.models_command,
        vec!["agent".to_string(), "--list-models".to_string()]
    );
    assert!(cursor.family.as_deref() == Some("cursor") || cursor.cli_family() == CliFamily::Cursor);

    hub.providers.get_mut("cursor").unwrap().models_command =
        vec!["custom".into(), "models".into()];
    hub.providers.get_mut("cursor").unwrap().family = Some("claude".into());
    supplement_ai_hub(&mut hub);
    let cursor = hub.providers.get("cursor").unwrap();
    assert_eq!(cursor.models_command, vec!["custom", "models"]);
    assert_eq!(cursor.family.as_deref(), Some("claude"));
}

#[test]
fn validate_provider_config_errors_and_prompt_warning() {
    let mut p = AiProviderConfig {
        command: "tool".into(),
        args: vec!["run".into()],
        models: vec![
            AiModelConfig {
                id: "a".into(),
                ..Default::default()
            },
            AiModelConfig {
                id: "a".into(),
                ..Default::default()
            },
        ],
        ..Default::default()
    };
    let err = validate_provider_config("my tool", &p).unwrap_err();
    assert!(err.contains("whitespace") || err.to_lowercase().contains("id"));

    let err = validate_provider_config("ok", &p).unwrap_err();
    assert!(err.contains("Duplicate"));

    p.models.truncate(1);
    p.family = Some("nope".into());
    let err = validate_provider_config("ok", &p).unwrap_err();
    assert!(err.to_lowercase().contains("family"));

    p.family = None;
    let warnings = validate_provider_config("ok", &p).unwrap();
    assert!(warnings.iter().any(|w| w.contains("{prompt}")));
}

#[test]
fn user_created_provider_and_model_delete_without_tombstone() {
    let mut hub = AiHubConfig::default();
    hub.providers.insert(
        "mytool".into(),
        AiProviderConfig {
            command: "mytool".into(),
            models: vec![AiModelConfig {
                id: "custom-m".into(),
                ..Default::default()
            }],
            ..Default::default()
        },
    );
    remove_ai_model(&mut hub, "mytool", "custom-m").unwrap();
    assert!(hub
        .providers
        .get("mytool")
        .unwrap()
        .removed_catalog_models
        .is_empty());
    remove_ai_provider(&mut hub, "mytool");
    assert!(!hub.providers.contains_key("mytool"));
    assert!(!hub.removed_catalog_providers.iter().any(|p| p == "mytool"));

    supplement_ai_hub(&mut hub);
    assert!(hub.providers.contains_key("cursor"));
    remove_ai_provider(&mut hub, "cursor");
    assert!(hub.removed_catalog_providers.iter().any(|p| p == "cursor"));
    supplement_ai_hub(&mut hub);
    assert!(!hub.providers.contains_key("cursor"));
}
