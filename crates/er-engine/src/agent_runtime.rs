pub use er_agent::agent_runtime::*;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::ErConfig;

    fn has_option_value(args: &[String], option: &str, value: &str) -> bool {
        args.windows(2)
            .any(|pair| pair[0] == option && pair[1] == value)
    }

    /// Is this module actually equivalent to the live paths that duplicate it?
    ///
    /// Phase 4 of `docs/plans/plan-agent-runner-and-cpu-audit.md` asks whether
    /// to wire this module into the spawn paths or delete it, and says 1339
    /// lines of dead code are the cost of not deciding. The decision needs one
    /// fact nobody has: whether it resolves the *same* invocation the live path
    /// does. This is that check, against card AI — the closest analogue, since
    /// both end up at a read-only provider CLI.
    ///
    /// A failing assertion here is a finding, not a broken test: it means the
    /// two have drifted, and deleting this module would delete behaviour.
    /// Both paths with no hub provider configured — the legacy `[agent]`
    /// fallback. The happy path agreeing says nothing about this one, and this
    /// is the branch where a delegation would silently change behaviour.
    #[test]
    fn what_the_runtime_resolves_versus_card_ai_with_no_hub_provider() {
        let mut config = ErConfig::default();
        config.ai_hub.providers.clear();
        config.ai_hub.default_provider = None;
        config.ai_hub.default_model = None;
        config.agent.command = "claude".to_string();
        config.agent.args = vec![
            "--print".to_string(),
            "-p".to_string(),
            "{prompt}".to_string(),
        ];

        let (via_runtime, via_card) = card_ai_equivalent(&config, "", "");
        assert!(
            !via_runtime.is_empty() && !via_card.is_empty(),
            "the fallback must still resolve something on both sides"
        );
        assert_eq!(
            via_runtime, via_card,
            "the legacy fallback is the branch a delegation could quietly change"
        );
    }

    fn card_ai_equivalent(
        config: &ErConfig,
        provider: &str,
        model: &str,
    ) -> (Vec<String>, Vec<String>) {
        let work_dir = "/repo".to_string();
        let via_runtime = resolve_invocation(
            config,
            AgentInvocationRequest {
                selection: AgentSelection::Runtime {
                    provider_id: Some(provider),
                    model_id: Some(model),
                },
                task: &AgentTaskKind::CardReply,
                effort: None,
                effort_override: None,
                work_dir: work_dir.clone(),
                access: AgentAccessProfile::ReadOnly,
                live_logs: false,
            },
        )
        .map(|inv| {
            let mut argv = vec![inv.command];
            argv.extend(inv.args);
            argv
        })
        .unwrap_or_default();

        let card = er_agent::card_job::plan_card_ai_invocation(
            config,
            Some(provider),
            Some(model),
            None,
            work_dir,
        );
        let mut argv = vec![card.command];
        argv.extend(card.args);
        (via_runtime, argv)
    }

    #[test]
    fn what_the_runtime_resolves_versus_what_card_ai_resolves() {
        let mut config = ErConfig::default();
        crate::config::supplement_ai_hub(&mut config.ai_hub);

        // Every catalog provider with every model it ships, not a hand-picked
        // pair: a divergence that only shows on one family is exactly the kind
        // that would survive a spot check and bite after a deletion.
        let combos: Vec<(String, String)> = config
            .ai_hub
            .providers
            .iter()
            .flat_map(|(pid, p)| {
                p.models
                    .iter()
                    .map(move |m| (pid.clone(), m.id.clone()))
                    .collect::<Vec<_>>()
            })
            .collect();
        assert!(combos.len() >= 4, "catalog should offer several models");

        let mut divergent = Vec::new();
        for (provider, model) in &combos {
            let (via_runtime, via_card) = card_ai_equivalent(&config, provider, model);
            assert!(
                !via_runtime.is_empty() && !via_card.is_empty(),
                "{provider}/{model}: both paths must resolve something to compare"
            );
            if via_runtime != via_card {
                divergent.push(format!(
                    "{provider}/{model}\n  runtime: {via_runtime:?}\n  card:    {via_card:?}"
                ));
            }
        }

        // A failure here is the Phase 4 finding, not a broken test: it means
        // the two have drifted and deleting this module would delete behaviour
        // the live path does not reproduce.
        assert!(
            divergent.is_empty(),
            "the runtime and card AI disagree on {} of {} provider/model pairs:\n{}",
            divergent.len(),
            combos.len(),
            divergent.join("\n")
        );
    }

    fn codex_config() -> ErConfig {
        let mut config = ErConfig::default();
        crate::config::supplement_ai_hub(&mut config.ai_hub);
        config.ai_hub.default_provider = Some("codex".into());
        config.ai_hub.default_model = Some("gpt-5.6-terra".into());
        config
    }

    #[test]
    fn codex_artifact_invocation_adds_managed_dir_once() {
        let config = codex_config();
        let task = AgentTaskKind::Review;
        let request = AgentInvocationRequest {
            selection: AgentSelection::Runtime {
                provider_id: Some("codex"),
                model_id: Some("gpt-5.6-terra"),
            },
            task: &task,
            effort: None,
            effort_override: None,
            work_dir: "/repo".into(),
            access: AgentAccessProfile::PreparedArtifacts {
                output_dir: "/managed/review".into(),
            },
            live_logs: true,
        };
        let invocation = resolve_invocation(&config, request).unwrap();
        assert_eq!(invocation.family, CliFamily::Codex);
        assert_eq!(
            invocation
                .args
                .windows(2)
                .filter(|pair| pair[0] == "--add-dir" && pair[1] == "/managed/review")
                .count(),
            1
        );
    }

    #[test]
    fn codex_invocation_injects_reasoning_effort() {
        let config = codex_config();
        let task = AgentTaskKind::Review;
        let invocation = resolve_invocation(
            &config,
            AgentInvocationRequest {
                selection: AgentSelection::Runtime {
                    provider_id: Some("codex"),
                    model_id: Some("gpt-5.6-sol"),
                },
                task: &task,
                effort: Some("high"),
                effort_override: None,
                work_dir: "/repo".into(),
                access: AgentAccessProfile::ReadOnly,
                live_logs: false,
            },
        )
        .unwrap();
        assert_eq!(invocation.family, CliFamily::Codex);
        assert!(has_option_value(
            &invocation.args,
            "-c",
            "model_reasoning_effort=high"
        ));
    }

    #[test]
    fn codex_invocation_skips_effort_for_unsupported_model() {
        let mut config = codex_config();
        if let Some(provider) = config.ai_hub.providers.get_mut("codex") {
            if let Some(model) = provider.models.iter_mut().find(|m| m.id == "gpt-5.6-terra") {
                model.effort_levels.clear();
            }
        }
        let task = AgentTaskKind::Review;
        let invocation = resolve_invocation(
            &config,
            AgentInvocationRequest {
                selection: AgentSelection::Runtime {
                    provider_id: Some("codex"),
                    model_id: Some("gpt-5.6-terra"),
                },
                task: &task,
                effort: Some("high"),
                effort_override: None,
                work_dir: "/repo".into(),
                access: AgentAccessProfile::ReadOnly,
                live_logs: false,
            },
        )
        .unwrap();
        assert!(!invocation
            .args
            .iter()
            .any(|arg| arg.starts_with("model_reasoning_effort=")
                || arg.contains("model_reasoning_effort=")));
    }

    #[test]
    fn ordinary_tour_and_triage_use_the_configured_default_model() {
        let mut config = codex_config();
        config.ai_hub.default_model = Some("gpt-5.6-luna".into());

        for task in [
            AgentTaskKind::Tour {
                filename: "tour.json".into(),
            },
            AgentTaskKind::Triage,
        ] {
            let invocation = resolve_invocation(
                &config,
                AgentInvocationRequest {
                    selection: AgentSelection::Runtime {
                        provider_id: Some("codex"),
                        model_id: None,
                    },
                    task: &task,
                    effort: None,
                    effort_override: None,
                    work_dir: "/repo".into(),
                    access: AgentAccessProfile::ReadOnly,
                    live_logs: false,
                },
            )
            .unwrap();
            assert!(has_option_value(
                &invocation.args,
                "--model",
                "gpt-5.6-luna"
            ));
            assert!(!has_option_value(
                &invocation.args,
                "--model",
                "gpt-5.3-codex-spark"
            ));
        }
    }

    #[test]
    fn explicit_runtime_model_overrides_the_default_for_one_invocation() {
        let mut config = codex_config();
        config.ai_hub.default_model = Some("gpt-5.6-luna".into());
        let task = AgentTaskKind::Review;
        let invocation = resolve_invocation(
            &config,
            AgentInvocationRequest {
                selection: AgentSelection::Runtime {
                    provider_id: Some("codex"),
                    model_id: Some("gpt-5.5"),
                },
                task: &task,
                effort: None,
                effort_override: None,
                work_dir: "/repo".into(),
                access: AgentAccessProfile::ReadOnly,
                live_logs: false,
            },
        )
        .unwrap();
        assert!(has_option_value(&invocation.args, "--model", "gpt-5.5"));
        assert!(!has_option_value(
            &invocation.args,
            "--model",
            "gpt-5.6-luna"
        ));
    }

    #[test]
    fn codex_card_prompt_combines_system_without_claude_flag() {
        let config = codex_config();
        let task = AgentTaskKind::CardReply;
        let invocation = resolve_invocation(
            &config,
            AgentInvocationRequest {
                selection: AgentSelection::Runtime {
                    provider_id: Some("codex"),
                    model_id: Some("gpt-5.6-terra"),
                },
                task: &task,
                effort: None,
                effort_override: None,
                work_dir: "/repo".into(),
                access: AgentAccessProfile::ReadOnly,
                live_logs: false,
            },
        )
        .unwrap();
        let args = build_argv(
            &invocation,
            AgentPrompt {
                system: Some("system context"),
                user: "question",
            },
        );
        assert!(!args.iter().any(|arg| arg == "--append-system-prompt"));
        assert!(args.iter().any(|arg| {
            arg.contains("system context") && arg.contains("User request:\nquestion")
        }));
    }

    #[test]
    fn claude_invocation_injects_tools_effort_and_live_protocol() {
        let mut config = ErConfig::default();
        crate::config::supplement_ai_hub(&mut config.ai_hub);
        let task = AgentTaskKind::Review;
        let invocation = resolve_invocation(
            &config,
            AgentInvocationRequest {
                selection: AgentSelection::Runtime {
                    provider_id: Some("claude"),
                    model_id: Some("sonnet-5.5"),
                },
                task: &task,
                effort: Some("high"),
                effort_override: None,
                work_dir: "/repo".into(),
                access: AgentAccessProfile::PreparedArtifacts {
                    output_dir: "/managed/review".into(),
                },
                live_logs: true,
            },
        )
        .unwrap();
        assert_eq!(invocation.family, CliFamily::Claude);
        assert_eq!(invocation.output_protocol, OutputProtocol::ClaudeStreamJson);
        assert!(has_option_value(
            &invocation.args,
            "--allowedTools",
            "Write"
        ));
        assert!(has_option_value(&invocation.args, "--effort", "high"));
        assert!(has_option_value(
            &invocation.args,
            "--output-format",
            "stream-json"
        ));
        assert!(invocation.args.iter().any(|arg| arg == "--verbose"));
    }

    #[test]
    fn claude_invocation_trims_startup_once_and_other_families_do_not() {
        fn flag_counts(config: &ErConfig, provider: &str, model: &str) -> (usize, usize) {
            let task = AgentTaskKind::CardReply;
            let invocation = resolve_invocation(
                config,
                AgentInvocationRequest {
                    selection: AgentSelection::Runtime {
                        provider_id: Some(provider),
                        model_id: Some(model),
                    },
                    task: &task,
                    effort: None,
                    effort_override: None,
                    work_dir: "/repo".into(),
                    access: AgentAccessProfile::ReadOnly,
                    live_logs: false,
                },
            )
            .unwrap();
            let count = |flag: &str| invocation.args.iter().filter(|a| *a == flag).count();
            (
                count("--strict-mcp-config"),
                count("--disable-slash-commands"),
            )
        }

        let mut config = ErConfig::default();
        crate::config::supplement_ai_hub(&mut config.ai_hub);
        assert_eq!(flag_counts(&config, "claude", "sonnet-5.5"), (1, 1));

        config
            .ai_hub
            .providers
            .get_mut("claude")
            .unwrap()
            .args
            .insert(0, "--strict-mcp-config".into());
        assert_eq!(flag_counts(&config, "claude", "sonnet-5.5"), (1, 1));

        assert_eq!(
            flag_counts(&codex_config(), "codex", "gpt-5.6-terra"),
            (0, 0)
        );
        assert_eq!(
            flag_counts(&opencode_config(), "opencode", "claude-sonnet-4-5"),
            (0, 0)
        );
    }

    #[test]
    fn exact_selection_uses_requested_arena_model() {
        let config = codex_config();
        let task = AgentTaskKind::ArenaRound;
        let invocation = resolve_invocation(
            &config,
            AgentInvocationRequest {
                selection: AgentSelection::Exact {
                    provider_id: "codex",
                    model_id: "gpt-5.6-terra",
                },
                task: &task,
                effort: None,
                effort_override: None,
                work_dir: "/repo".into(),
                access: AgentAccessProfile::ReadOnly,
                live_logs: false,
            },
        )
        .unwrap();
        assert!(has_option_value(
            &invocation.args,
            "--model",
            "gpt-5.6-terra"
        ));
        assert!(!invocation.args.iter().any(|arg| arg == "--add-dir"));
    }

    #[test]
    fn cli_family_detection_uses_command_basename() {
        assert_eq!(CliFamily::detect("codex"), CliFamily::Codex);
        assert_eq!(
            CliFamily::detect("/opt/homebrew/bin/codex"),
            CliFamily::Codex
        );
        assert_eq!(CliFamily::detect("opencode"), CliFamily::OpenCode);
        assert_eq!(
            CliFamily::detect("/opt/homebrew/bin/opencode"),
            CliFamily::OpenCode
        );
        assert_eq!(
            CliFamily::detect(r"C:\tools\opencode.exe"),
            CliFamily::OpenCode
        );
        assert_eq!(CliFamily::detect("/custom/provider"), CliFamily::Other);
    }

    fn opencode_config() -> ErConfig {
        let mut config = ErConfig::default();
        crate::config::supplement_ai_hub(&mut config.ai_hub);
        config.ai_hub.default_provider = Some("opencode".into());
        config.ai_hub.default_model = Some("claude-sonnet-4-5".into());
        config
    }

    #[test]
    fn opencode_invocation_orders_model_and_variant_before_prompt() {
        let config = opencode_config();
        let task = AgentTaskKind::Review;
        let invocation = resolve_invocation(
            &config,
            AgentInvocationRequest {
                selection: AgentSelection::Exact {
                    provider_id: "opencode",
                    model_id: "claude-sonnet-4-5",
                },
                task: &task,
                effort: Some("high"),
                effort_override: None,
                work_dir: "/repo".into(),
                access: AgentAccessProfile::LocalArtifacts {
                    output_dir: "/managed/review".into(),
                },
                live_logs: false,
            },
        )
        .unwrap();
        assert_eq!(invocation.family, CliFamily::OpenCode);
        assert_eq!(invocation.output_protocol, OutputProtocol::Plain);
        let prompt_idx = invocation
            .args
            .iter()
            .position(|a| a.contains("{prompt}"))
            .unwrap();
        let model_idx = invocation
            .args
            .windows(2)
            .position(|pair| pair[0] == "--model" && pair[1] == "anthropic/claude-sonnet-4-5")
            .unwrap();
        let variant_idx = invocation
            .args
            .windows(2)
            .position(|pair| pair[0] == "--variant" && pair[1] == "high")
            .unwrap();
        assert!(model_idx < prompt_idx);
        assert!(variant_idx < prompt_idx);
        assert!(invocation.args.iter().any(|a| a == "--auto"));
        assert_eq!(invocation.env.len(), 1);
        assert_eq!(invocation.env[0].0, "OPENCODE_PERMISSION");
        assert!(invocation.env[0].1.contains("/managed/review/**"));
        assert!(
            !invocation.env[0].1.contains("\"permission\""),
            "OPENCODE_PERMISSION must be the bare permission object"
        );
        assert!(invocation.env[0].1.contains("\"external_directory\""));
        let parsed: serde_json::Value = serde_json::from_str(&invocation.env[0].1).unwrap();
        assert_eq!(parsed["external_directory"]["*"], "deny");
        assert_eq!(parsed["external_directory"]["/managed/review/**"], "allow");
    }

    #[test]
    fn opencode_readonly_uses_readonly_permission_env() {
        let config = opencode_config();
        let task = AgentTaskKind::CardReply;
        let invocation = resolve_invocation(
            &config,
            AgentInvocationRequest {
                selection: AgentSelection::Runtime {
                    provider_id: Some("opencode"),
                    model_id: Some("default"),
                },
                task: &task,
                effort: None,
                effort_override: None,
                work_dir: "/repo".into(),
                access: AgentAccessProfile::ReadOnly,
                live_logs: true,
            },
        )
        .unwrap();
        assert_eq!(invocation.env.len(), 1);
        assert_eq!(invocation.env[0].0, "OPENCODE_PERMISSION");
        let parsed: serde_json::Value = serde_json::from_str(&invocation.env[0].1).unwrap();
        assert_eq!(parsed["edit"], "deny");
        assert_eq!(parsed["external_directory"]["*"], "deny");
        assert!(!invocation.args.iter().any(|a| a == "stream-json"));
    }

    #[test]
    fn family_override_drives_opencode_and_claude_injection() {
        let mut config = ErConfig::default();
        config.ai_hub.providers.insert(
            "mytool".into(),
            crate::config::AiProviderConfig {
                command: "mytool".into(),
                args: vec!["run".into(), "{prompt}".into()],
                family: Some("opencode".into()),
                models: vec![crate::config::AiModelConfig {
                    id: "m1".into(),
                    args: vec!["--model".into(), "m1".into()],
                    ..Default::default()
                }],
                ..Default::default()
            },
        );
        let task = AgentTaskKind::Review;
        let opencode = resolve_invocation(
            &config,
            AgentInvocationRequest {
                selection: AgentSelection::Exact {
                    provider_id: "mytool",
                    model_id: "m1",
                },
                task: &task,
                effort: None,
                effort_override: None,
                work_dir: "/repo".into(),
                access: AgentAccessProfile::LocalArtifacts {
                    output_dir: "/managed/review".into(),
                },
                live_logs: false,
            },
        )
        .unwrap();
        assert_eq!(opencode.family, CliFamily::OpenCode);
        assert!(opencode.args.iter().any(|a| a == "--auto"));
        assert_eq!(opencode.env[0].0, "OPENCODE_PERMISSION");

        config.ai_hub.providers.get_mut("mytool").unwrap().family = Some("claude".into());
        let claude = resolve_invocation(
            &config,
            AgentInvocationRequest {
                selection: AgentSelection::Exact {
                    provider_id: "mytool",
                    model_id: "m1",
                },
                task: &task,
                effort: None,
                effort_override: None,
                work_dir: "/repo".into(),
                access: AgentAccessProfile::ReadOnly,
                live_logs: false,
            },
        )
        .unwrap();
        assert_eq!(claude.family, CliFamily::Claude);
        assert!(claude.args.iter().any(|a| a == "--allowedTools"));
        assert!(!claude.args.iter().any(|a| a == "--auto"));
    }

    #[test]
    fn provider_spec_carries_program_args_env_protocol_and_timeout() {
        let config = opencode_config();
        let task = AgentTaskKind::Review;
        let invocation = resolve_invocation(
            &config,
            AgentInvocationRequest {
                selection: AgentSelection::Exact {
                    provider_id: "opencode",
                    model_id: "claude-sonnet-4-5",
                },
                task: &task,
                effort: None,
                effort_override: None,
                work_dir: "/repo".into(),
                access: AgentAccessProfile::LocalArtifacts {
                    output_dir: "/managed/review".into(),
                },
                live_logs: false,
            },
        )
        .unwrap();
        let timeout = std::time::Duration::from_secs(42);
        let spec = invocation.provider_spec(timeout);
        assert_eq!(spec.program, invocation.command);
        assert_eq!(spec.args, invocation.args);
        assert_eq!(spec.env, invocation.env);
        assert_eq!(spec.protocol, invocation.output_protocol);
        assert_eq!(spec.timeout, timeout);
        assert!(
            !spec.env.is_empty(),
            "the OpenCode permission env must be carried"
        );
    }

    #[test]
    fn every_task_kind_maps_to_a_job_kind() {
        use er_agent::job::JobKind;
        let cases = [
            (AgentTaskKind::Review, JobKind::Review),
            (
                AgentTaskKind::Expert("security".into()),
                JobKind::Expert("security".into()),
            ),
            (AgentTaskKind::Professor, JobKind::Professor),
            (AgentTaskKind::Triage, JobKind::Triage),
            (
                AgentTaskKind::Tour {
                    filename: "tour.json".into(),
                },
                JobKind::Tour {
                    filename: "tour.json".into(),
                },
            ),
            (AgentTaskKind::Questions, JobKind::Questions),
            (AgentTaskKind::Summary, JobKind::Summary),
            (AgentTaskKind::ValidateReview, JobKind::ValidateReview),
            (AgentTaskKind::ValidateComments, JobKind::ValidateComments),
            (AgentTaskKind::CardReply, JobKind::CardReply),
            (AgentTaskKind::ArenaRound, JobKind::ArenaRound),
            (
                AgentTaskKind::Other("custom".into()),
                JobKind::Other("custom".into()),
            ),
        ];
        for (task, expected) in cases {
            assert_eq!(task.job_kind(), expected, "{task:?}");
        }
    }

    #[test]
    fn plan_ensures_opencode_auto_for_hub_provider() {
        let mut config = ErConfig::default();
        crate::config::supplement_ai_hub(&mut config.ai_hub);
        let inv = er_agent::card_job::plan_card_ai_invocation(
            &config,
            Some("opencode"),
            Some("default"),
            None,
            "/repo".into(),
        );
        assert!(inv.args.iter().any(|a| a == "--auto"));
        assert!(!inv.args.iter().any(|a| a.contains("--add-dir")));
        assert_eq!(inv.env.len(), 1);
        let parsed: serde_json::Value = serde_json::from_str(&inv.env[0].1).unwrap();
        assert_eq!(parsed["bash"]["*"], "deny");
        assert_eq!(parsed["bash"]["grep *"], "allow");
    }
}
