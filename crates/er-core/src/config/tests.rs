use super::*;

#[test]
fn an_unset_agent_timeout_takes_the_default_rather_than_no_limit() {
    let hub = AiHubConfig::default();
    assert_eq!(hub.agent_timeout_secs, 0);
    assert_eq!(
        hub.effective_agent_timeout(),
        std::time::Duration::from_secs(DEFAULT_AGENT_TIMEOUT_SECS)
    );
}

#[test]
fn a_configured_agent_timeout_wins() {
    let hub = AiHubConfig {
        agent_timeout_secs: 120,
        ..Default::default()
    };
    assert_eq!(
        hub.effective_agent_timeout(),
        std::time::Duration::from_secs(120)
    );
}

#[test]
fn feature_flags_all_default_to_true() {
    let flags = FeatureFlags::default();
    assert!(flags.view_branch);
    assert!(flags.view_unstaged);
    assert!(flags.view_staged);
    assert!(flags.view_history);
    assert!(flags.view_conflicts);
    assert!(flags.view_hidden);
    assert!(flags.view_tour);
}

#[test]
fn tab_width_defaults_to_4() {
    let display = DisplayConfig::default();
    assert_eq!(display.tab_width, 4);
}

#[test]
fn agent_command_defaults_to_claude() {
    let agent = AgentConfig::default();
    assert_eq!(agent.command, "claude");
}

#[test]
fn ai_hub_resolve_provider_and_model_defaults() {
    let mut config = ErConfig::default();
    config.ai_hub.default_provider = Some("codex".into());
    config.ai_hub.default_model = Some("gpt-5.4".into());
    config.ai_hub.providers.insert(
        "codex".into(),
        AiProviderConfig {
            label: Some("Codex".into()),
            command: "codex".into(),
            args: vec!["exec".into(), "{prompt}".into()],
            models: vec![
                AiModelConfig {
                    id: "gpt-5.4".into(),
                    label: Some("GPT-5.4".into()),
                    description: None,
                    args: vec!["--model".into(), "gpt-5.4".into()],
                    cost_per_1k_in: None,
                    cost_per_1k_out: None,
                    avg_latency_ms: None,
                    effort_levels: vec![],
                    discovered: false,
                    edited: false,
                },
                AiModelConfig {
                    id: "gpt-5.3-codex".into(),
                    label: None,
                    description: None,
                    args: vec!["--model".into(), "gpt-5.3-codex".into()],
                    cost_per_1k_in: None,
                    cost_per_1k_out: None,
                    avg_latency_ms: None,
                    effort_levels: vec![],
                    discovered: false,
                    edited: false,
                },
            ],
            ..Default::default()
        },
    );

    let provider_id = config.ai_hub.resolve_provider_id(None).unwrap();
    let model_id = config.ai_hub.resolve_model_id(&provider_id, None).unwrap();
    assert_eq!(provider_id, "codex");
    assert_eq!(model_id, "gpt-5.4");
}

#[test]
fn agent_display_name_capitalizes_basename() {
    let agent = AgentConfig {
        command: "claude".into(),
        args: vec![],
        model: String::new(),
    };
    assert_eq!(agent.display_name(), "Claude");
}

#[test]
fn agent_display_name_extracts_basename_from_path() {
    let agent = AgentConfig {
        command: "/usr/local/bin/claude".into(),
        args: vec![],
        model: String::new(),
    };
    assert_eq!(agent.display_name(), "Claude");
}

#[test]
fn agent_display_name_empty_command_returns_ai() {
    let agent = AgentConfig {
        command: "".into(),
        args: vec![],
        model: String::new(),
    };
    assert_eq!(agent.display_name(), "AI");
}

#[test]
fn review_model_groups_default_to_catalogued_claude_and_codex_pairs() {
    let groups = ReviewModelGroups::default();
    fn pairs(models: &[ReviewModelRef]) -> Vec<(&str, &str)> {
        models
            .iter()
            .map(|model| (model.provider_id.as_str(), model.model_id.as_str()))
            .collect::<Vec<_>>()
    }
    assert_eq!(
        pairs(&groups.fast),
        [("claude", "haiku-5.5"), ("codex", "gpt-6-luna")]
    );
    assert_eq!(
        pairs(&groups.standard),
        [("claude", "sonnet-5.5"), ("codex", "gpt-6-sol")]
    );
    assert_eq!(
        pairs(&groups.advanced),
        [("claude", "opus-5.5"), ("codex", "gpt-6-astra")]
    );
}

#[test]
fn resolve_effort_precedence() {
    let hub = AiHubConfig {
        default_effort: Some("medium".into()),
        ..Default::default()
    };
    let agent = AgentConfig::default();
    assert_eq!(
        resolve_effort(&hub, &agent, Some("high"), None).as_deref(),
        Some("high")
    );
    assert_eq!(
        resolve_effort(&hub, &agent, Some("high"), Some("max")).as_deref(),
        Some("max")
    );
    assert_eq!(
        resolve_effort(&hub, &agent, None, None).as_deref(),
        Some("medium")
    );
    let hub_empty = AiHubConfig::default();
    assert_eq!(
        resolve_effort(&hub_empty, &agent, None, None).as_deref(),
        None
    );
}

#[test]
fn default_selection_uses_the_configured_model_for_every_action() {
    let mut hub = AiHubConfig {
        default_provider: Some("codex".into()),
        default_model: Some("gpt-5.6-luna".into()),
        default_effort: Some("high".into()),
        ..Default::default()
    };
    hub.providers.insert(
        "codex".into(),
        AiProviderConfig {
            models: vec![
                AiModelConfig {
                    id: "gpt-5.6-luna".into(),
                    effort_levels: vec!["high".into()],
                    ..Default::default()
                },
                AiModelConfig {
                    id: "gpt-5.3-codex-spark".into(),
                    avg_latency_ms: Some(1),
                    ..Default::default()
                },
            ],
            ..Default::default()
        },
    );

    let selection = hub.resolve_default_selection(&AgentConfig::default());
    assert_eq!(selection.provider_id.as_deref(), Some("codex"));
    assert_eq!(selection.model_id.as_deref(), Some("gpt-5.6-luna"));
    assert_eq!(selection.effort.as_deref(), Some("high"));
    assert_eq!(
        hub.resolve_model_id("codex", None).as_deref(),
        Some("gpt-5.6-luna")
    );
}

#[test]
fn set_default_selection_validates_and_normalizes_the_shared_choice() {
    let mut config = ErConfig::default();
    config.ai_hub.providers.insert(
        "codex".into(),
        AiProviderConfig {
            models: vec![AiModelConfig {
                id: "gpt-5.6-luna".into(),
                effort_levels: vec!["high".into()],
                ..Default::default()
            }],
            ..Default::default()
        },
    );
    config.ai_hub.default_effort = Some("high".into());

    let selected = config
        .ai_hub
        .set_default_selection("codex", Some("gpt-5.6-luna"), &config.agent)
        .unwrap();
    assert_eq!(config.ai_hub.default_provider.as_deref(), Some("codex"));
    assert_eq!(config.ai_hub.default_model.as_deref(), Some("gpt-5.6-luna"));
    assert_eq!(selected.model_id.as_deref(), Some("gpt-5.6-luna"));
    assert_eq!(
        config
            .ai_hub
            .set_default_selection("codex", Some("missing"), &config.agent)
            .unwrap_err()
            .to_string(),
        "Unknown model 'missing' for provider 'codex'"
    );
}

#[test]
fn resolve_selection_keeps_runtime_effort_without_mutating_defaults() {
    let config = ErConfig {
        ai_hub: AiHubConfig {
            default_provider: Some("codex".into()),
            default_model: Some("gpt-5.6-luna".into()),
            default_effort: Some("medium".into()),
            providers: std::iter::once((
                "codex".into(),
                AiProviderConfig {
                    models: vec![
                        AiModelConfig {
                            id: "gpt-5.6-luna".into(),
                            effort_levels: vec!["low".into(), "medium".into(), "high".into()],
                            ..Default::default()
                        },
                        AiModelConfig {
                            id: "gpt-5.5".into(),
                            effort_levels: vec!["low".into(), "medium".into(), "high".into()],
                            ..Default::default()
                        },
                    ],
                    ..Default::default()
                },
            ))
            .collect(),
            ..Default::default()
        },
        ..Default::default()
    };

    let selected = config
        .ai_hub
        .resolve_selection("codex", Some("gpt-5.5"), &config.agent, Some("high"))
        .unwrap();
    assert_eq!(selected.model_id.as_deref(), Some("gpt-5.5"));
    assert_eq!(selected.effort.as_deref(), Some("high"));
    assert_eq!(config.ai_hub.default_model.as_deref(), Some("gpt-5.6-luna"));
    assert_eq!(config.ai_hub.default_effort.as_deref(), Some("medium"));
}

#[test]
fn set_default_selection_with_effort_pins_the_chosen_level() {
    let mut config = ErConfig::default();
    config.ai_hub.providers.insert(
        "codex".into(),
        AiProviderConfig {
            models: vec![AiModelConfig {
                id: "gpt-5.6-luna".into(),
                effort_levels: vec!["low".into(), "high".into()],
                ..Default::default()
            }],
            ..Default::default()
        },
    );
    config.ai_hub.default_effort = Some("low".into());
    let selected = config
        .ai_hub
        .set_default_selection_with_effort(
            "codex",
            Some("gpt-5.6-luna"),
            Some("high"),
            &config.agent,
        )
        .unwrap();
    assert_eq!(selected.effort.as_deref(), Some("high"));
    assert_eq!(config.ai_hub.default_effort.as_deref(), Some("high"));
    assert_eq!(
        config
            .ai_hub
            .set_default_selection_with_effort(
                "codex",
                Some("gpt-5.6-luna"),
                Some("nope"),
                &config.agent,
            )
            .unwrap_err()
            .to_string(),
        "Effort is unsupported for the selected model"
    );
    assert_eq!(config.ai_hub.default_effort.as_deref(), Some("high"));
}
