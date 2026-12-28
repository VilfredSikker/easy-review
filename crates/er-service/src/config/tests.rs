use super::*;
use er_core::config::*;
use er_core::diff::FileKind;
use er_core::risk_rules::{RiskRule, RiskTier};
use std::collections::BTreeMap;

#[test]
fn config_saves_through_the_durable_atomic_write() {
    let source = include_str!("mod.rs");
    let body = source
        .split("pub fn save_config_to")
        .nth(1)
        .expect("save_config_to is in this file")
        .split("\n}\n")
        .next()
        .expect("save_config_to has a body");
    assert!(
        body.contains("config_home::write_durable"),
        "a config save must go through the durable config write"
    );
}

#[test]
fn serde_roundtrip_preserves_all_fields() {
    let config = ErConfig {
        features: FeatureFlags {
            view_branch: false,
            view_unstaged: true,
            view_staged: false,
            view_history: true,
            view_conflicts: false,
            view_hidden: true,
            view_tour: true,
            arena: false,
            model_discovery: true,
        },
        display: DisplayConfig {
            tab_width: 8,
            line_numbers: false,
            wrap_lines: true,
            split_diff: true,
            auto_context_threshold: 100,
            theme: "slate".into(),
        },
        agent: AgentConfig {
            command: "my-agent".into(),
            args: vec!["--flag".into()],
            model: String::new(),
        },
        ..Default::default()
    };
    let toml_str = toml::to_string_pretty(&config).unwrap();
    let restored: ErConfig = toml::from_str(&toml_str).unwrap();

    assert!(!restored.features.view_branch);
    assert!(restored.features.view_history);
    assert_eq!(restored.display.tab_width, 8);
    assert!(restored.display.wrap_lines);
    assert_eq!(restored.agent.command, "my-agent");
    assert_eq!(restored.agent.args, vec!["--flag"]);
}

#[test]
fn a_config_with_the_removed_agent_effort_key_still_loads() {
    let config: ErConfig =
        toml::from_str("[agent]\ncommand = \"claude\"\neffort = \"high\"\n").unwrap();
    assert_eq!(config.agent.command, "claude");
}

#[test]
fn legacy_reviewer_models_are_ignored_when_loading_config() {
    let config: ErConfig = toml::from_str(
        r#"
            [ai_hub.reviewer_models]
            triage = "gpt-5.3-codex-spark"
            "#,
    )
    .unwrap();
    assert!(config.ai_hub.providers.is_empty());
}

#[test]
fn a_legacy_config_is_neither_read_nor_copied() {
    let tmp = tempfile::TempDir::new().unwrap();
    let storage = tmp.path().join("storage");
    let xdg = tmp.path().join("xdg");
    let legacy_dir = xdg.join("er");
    std::fs::create_dir_all(&legacy_dir).unwrap();
    let legacy = legacy_dir.join("config.toml");
    std::fs::write(&legacy, "[display]\ntheme = \"slate\"\n").unwrap();

    er_store::root::with_test_storage_root(&storage, || {
        er_store::root::with_var(
            "XDG_CONFIG_HOME",
            xdg.to_string_lossy().into_owned(),
            || {
                let managed = managed_config_path();
                let _ = std::fs::remove_file(&managed);
                assert!(!managed.exists());
                let cfg = load_global_config();
                assert_eq!(cfg.display.theme, ErConfig::default().display.theme);
                assert!(!managed.exists());
                assert_eq!(
                    std::fs::read_to_string(&legacy).unwrap(),
                    "[display]\ntheme = \"slate\"\n"
                );
            },
        );
    });
}

#[test]
fn er_config_path_overrides_the_managed_path() {
    let tmp = tempfile::TempDir::new().unwrap();
    let storage = tmp.path().join("storage");
    let override_path = tmp.path().join("override.toml");
    std::fs::write(&override_path, "[display]\ntheme = \"paper\"\n").unwrap();

    er_store::root::with_test_storage_root(&storage, || {
        er_store::root::with_var(
            "ER_CONFIG_PATH",
            override_path.to_string_lossy().into_owned(),
            || {
                let cfg = load_global_config();
                assert_eq!(cfg.display.theme, "paper");
            },
        );
    });
}

#[test]
fn save_config_strips_discovered_models() {
    let tmp = tempfile::TempDir::new().unwrap();

    er_store::root::with_test_storage_root(tmp.path(), || {
        er_store::root::with_var(
            "ER_CONFIG_PATH",
            tmp.path()
                .join("config.toml")
                .to_string_lossy()
                .into_owned(),
            || {
                let mut config = ErConfig::default();
                config.ai_hub.providers.insert(
                    "cursor".into(),
                    AiProviderConfig {
                        command: "agent".into(),
                        models: vec![
                            AiModelConfig {
                                id: "preset".into(),
                                discovered: false,
                                ..Default::default()
                            },
                            AiModelConfig {
                                id: "disc".into(),
                                discovered: true,
                                ..Default::default()
                            },
                        ],
                        ..Default::default()
                    },
                );
                save_config(&config).unwrap();
                let loaded = load_global_config();
                let models = &loaded.ai_hub.providers.get("cursor").unwrap().models;
                assert!(models.iter().any(|m| m.id == "preset"));
                assert!(!models.iter().any(|m| m.id == "disc" && !m.discovered));
            },
        );
    });
}

#[test]
fn a_managed_save_writes_both_files() {
    let dir = tempfile::TempDir::new().unwrap();
    er_store::root::with_test_storage_root(dir.path(), || {
        let path = dir.path().join("config.toml");
        with_managed_config_path(&path, || {
            let mut config = ErConfig::default();
            config.display.theme = "ember".to_string();
            config.agent.command = "my-agent".to_string();
            config.agent.args = vec!["--flag".to_string()];
            config.ai_hub.default_provider = Some("my-provider".to_string());
            config.ai_hub.providers.insert(
                "my-provider".to_string(),
                AiProviderConfig {
                    command: "my-provider-cli".to_string(),
                    ..Default::default()
                },
            );

            save_config(&config).unwrap();

            let config_toml: toml::Table = std::fs::read_to_string(&path).unwrap().parse().unwrap();
            assert!(
                !config_toml.contains_key("agent"),
                "config.toml kept [agent]: {config_toml:?}"
            );
            assert!(
                !config_toml.contains_key("ai_hub"),
                "config.toml kept [ai_hub]: {config_toml:?}"
            );
            assert_eq!(config_toml["display"]["theme"].as_str(), Some("ember"));

            let agents: toml::Table = std::fs::read_to_string(agents_path(&path))
                .unwrap()
                .parse()
                .unwrap();
            assert_eq!(agents["agent"]["command"].as_str(), Some("my-agent"));
            assert_eq!(agents["agent"]["args"][0].as_str(), Some("--flag"));
            assert_eq!(
                agents["ai_hub"]["default_provider"].as_str(),
                Some("my-provider")
            );
            assert_eq!(
                agents["ai_hub"]["providers"]["my-provider"]["command"].as_str(),
                Some("my-provider-cli")
            );
        });
    });
}

#[test]
fn the_load_banner_names_the_file_that_failed() {
    let dir = tempfile::TempDir::new().unwrap();
    er_store::root::with_test_storage_root(dir.path(), || {
        let path = dir.path().join("config.toml");
        std::fs::write(&path, "[display]\ntheme = \"paper\"\n").unwrap();
        std::fs::write(agents_path(&path), "{").unwrap();
        with_managed_config_path(&path, || {
            let (_, error) = load_global_config_checked();
            let error = error.expect("the agents load failed");
            let banner = error.banner();
            assert!(banner.starts_with("agents.toml "), "{banner}");
            assert!(!banner.contains("config.toml"), "{banner}");
        });
    });
}

#[test]
fn an_unparseable_config_is_never_overwritten_by_a_save() {
    let dir = tempfile::TempDir::new().unwrap();
    let path = dir.path().join("config.toml");
    std::fs::write(&path, "{").unwrap();

    let (config, error) = load_config_from(&path);
    assert!(error.is_some(), "the load reports the parse failure");
    assert_eq!(config.display.theme, ErConfig::default().display.theme);

    let error = save_config_to(&path, &ErConfig::default()).unwrap_err();
    assert!(error.to_string().contains("Refusing to save"), "{error}");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "{");
}

#[test]
fn a_broken_config_toml_stops_the_pair_before_agents_toml_is_written() {
    let dir = tempfile::TempDir::new().unwrap();
    let path = dir.path().join("config.toml");
    std::fs::write(&path, "{").unwrap();

    assert!(save_config_pair_to(&path, &ErConfig::default()).is_err());
    assert!(!agents_path(&path).exists());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "{");
}

#[test]
fn a_config_that_breaks_after_a_successful_load_is_not_overwritten() {
    let dir = tempfile::TempDir::new().unwrap();
    let path = dir.path().join("config.toml");
    std::fs::write(&path, "[display]\ntheme = \"paper\"\n").unwrap();
    let (config, error) = adopt_config_from(&path);
    assert!(error.is_none(), "{error:?}");

    std::fs::write(&path, "{").unwrap();
    let error = save_config_to(&path, &config).unwrap_err();
    assert!(error.to_string().contains("could not be loaded"), "{error}");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "{");
}

#[test]
fn each_parse_failure_keeps_its_own_backup() {
    let dir = tempfile::TempDir::new().unwrap();
    let path = dir.path().join("config.toml");

    std::fs::write(&path, "{").unwrap();
    assert!(load_config_from(&path).1.is_some());
    std::fs::write(&path, "not = [valid").unwrap();
    assert!(load_config_from(&path).1.is_some());

    let mut backups: Vec<String> = std::fs::read_dir(dir.path())
        .unwrap()
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with("config.toml.invalid-"))
        .collect();
    backups.sort();
    assert_eq!(backups.len(), 2, "{backups:?}");
    let mut contents: Vec<String> = backups
        .iter()
        .map(|name| std::fs::read_to_string(dir.path().join(name)).unwrap())
        .collect();
    contents.sort();
    assert_eq!(contents, ["not = [valid", "{"]);
}

#[test]
fn a_valid_config_still_saves() {
    let dir = tempfile::TempDir::new().unwrap();
    let path = dir.path().join("config.toml");
    std::fs::write(&path, "[display]\ntheme = \"paper\"\n").unwrap();

    let (mut config, error) = adopt_config_from(&path);
    assert!(error.is_none(), "{error:?}");
    config.display.theme = "ember".to_string();
    save_config_to(&path, &config).unwrap();

    let (reloaded, error) = load_config_from(&path);
    assert!(error.is_none(), "{error:?}");
    assert_eq!(reloaded.display.theme, "ember");
}

#[test]
fn a_repaired_config_is_not_overwritten_until_it_reloads() {
    let dir = tempfile::TempDir::new().unwrap();
    let path = dir.path().join("config.toml");
    std::fs::write(&path, "{").unwrap();
    let (config, error) = load_config_from(&path);
    assert!(error.is_some());
    assert_eq!(config.display.theme, ErConfig::default().display.theme);

    std::fs::write(&path, "[display]\ntheme = \"paper\"\n").unwrap();
    let error = save_config_to(&path, &ErConfig::default()).unwrap_err();
    assert!(
        error.to_string().contains("failed to load earlier"),
        "{error}"
    );
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        "[display]\ntheme = \"paper\"\n"
    );

    let (reloaded, error) = adopt_config_from(&path);
    assert!(error.is_none(), "{error:?}");
    assert_eq!(reloaded.display.theme, "paper");
    save_config_to(&path, &reloaded).unwrap();
    let (saved, error) = load_config_from(&path);
    assert!(error.is_none(), "{error:?}");
    assert_eq!(saved.display.theme, "paper");
}

#[test]
fn a_non_adopting_load_does_not_clear_the_failed_load_mark() {
    let dir = tempfile::TempDir::new().unwrap();
    let path = dir.path().join("config.toml");
    er_store::root::with_test_storage_root(dir.path(), || {
        std::fs::write(&path, "{").unwrap();
        assert!(load_config_from(&path).1.is_some());

        std::fs::write(&path, "[agent]\nmodel = \"keepme\"\n").unwrap();

        let (loaded, error) = load_config_from(&path);
        assert!(error.is_none(), "{error:?}");
        assert_eq!(loaded.agent.model, "keepme");

        let error = save_config_to(&path, &ErConfig::default()).unwrap_err();
        assert!(
            error.to_string().contains("failed to load earlier"),
            "{error}"
        );
        assert!(std::fs::read_to_string(agents_path(&path))
            .unwrap_or_default()
            .contains("keepme"));

        let (adopted, error) = adopt_config_from(&path);
        assert!(error.is_none(), "{error:?}");
        assert_eq!(adopted.agent.model, "keepme");
        save_config_to(&path, &adopted).unwrap();
        let (reloaded, error) = load_config_from(&path);
        assert!(error.is_none(), "{error:?}");
        assert_eq!(reloaded.agent.model, "keepme");
    });
}

#[test]
fn repeated_identical_failures_keep_one_backup() {
    let dir = tempfile::TempDir::new().unwrap();
    let path = dir.path().join("config.toml");
    std::fs::write(&path, "{").unwrap();
    assert!(load_config_from(&path).1.is_some());
    assert!(load_config_from(&path).1.is_some());

    let backups = || -> Vec<String> {
        std::fs::read_dir(dir.path())
            .unwrap()
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| name.starts_with("config.toml.invalid-"))
            .collect()
    };
    assert_eq!(backups().len(), 1, "{:?}", backups());

    std::fs::write(&path, "not = [valid").unwrap();
    assert!(load_config_from(&path).1.is_some());
    assert_eq!(backups().len(), 2, "{:?}", backups());
}

#[test]
fn the_public_save_refuses_an_unparseable_managed_config() {
    let dir = tempfile::TempDir::new().unwrap();
    let path = dir.path().join("config.toml");
    er_store::root::with_test_storage_root(dir.path(), || {
        std::fs::write(&path, "{").unwrap();

        with_managed_config_path(&path, || {
            let (_config, error) = load_global_config_checked();
            assert!(error.is_some());
            let error = save_config(&ErConfig::default()).unwrap_err();
            assert!(error.to_string().contains("Refusing to save"), "{error}");
            assert_eq!(std::fs::read_to_string(&path).unwrap(), "{");
        });
    });
}

#[test]
fn managed_config_wins_when_both_exist_legacy_untouched() {
    let tmp = tempfile::TempDir::new().unwrap();
    let storage = tmp.path().join("storage");
    let xdg = tmp.path().join("xdg");
    let legacy_dir = xdg.join("er");
    std::fs::create_dir_all(&legacy_dir).unwrap();
    std::fs::create_dir_all(&storage).unwrap();

    let legacy = legacy_dir.join("config.toml");
    std::fs::write(&legacy, "[display]\ntheme = \"slate\"\n").unwrap();
    let managed = storage.join("config.toml");
    std::fs::write(&managed, "[display]\ntheme = \"ember\"\n").unwrap();

    er_store::root::with_test_storage_root(&storage, || {
        er_store::root::with_var(
            "XDG_CONFIG_HOME",
            xdg.to_string_lossy().into_owned(),
            || {
                let cfg = load_global_config();
                assert_eq!(cfg.display.theme, "ember");
                assert_eq!(
                    std::fs::read_to_string(&legacy).unwrap(),
                    "[display]\ntheme = \"slate\"\n"
                );
                assert_eq!(
                    std::fs::read_to_string(&managed).unwrap(),
                    "[display]\ntheme = \"ember\"\n"
                );
            },
        );
    });
}

const FULL_CONFIG_INPUT: &str = r#"
[features]
view_branch = false
view_unstaged = false
view_staged = false
view_history = false
view_conflicts = false
view_hidden = false
view_tour = false
arena = false
model_discovery = false

[agent]
command = "/usr/local/bin/codex"
args = ["exec", "{prompt}"]
model = "gpt-x"

[summary]
command = "summarize"
args = ["--diff", "{diff}"]
push_to_pr = true

[display]
tab_width = 2
line_numbers = false
wrap_lines = true
split_diff = true
auto_context_threshold = 0
theme = "slate"

[watched]
paths = [".env.local", "gen/**"]
diff_mode = "snapshot"

[hints]
navigation = false
comments = false
staging = false
verbose = true

[commands]
test = "cargo test"
lint = "cargo clippy"
typecheck = "cargo check"
security = "cargo audit"

[ai_hub]
flow_providers = ["custom"]
default_provider = "custom"
default_model = "m1"
default_effort = "high"
removed_catalog_providers = ["cursor"]
max_concurrent_reviews = 5
agent_timeout_secs = 120
max_concurrent_arena_reviews = 2
max_concurrent_agents = 9

[ai_hub.review_models]
fast = [{ provider_id = "custom", model_id = "m1" }]
standard = [{ provider_id = "custom", model_id = "m1" }]
advanced = [{ provider_id = "custom", model_id = "m2" }]

[ai_hub.providers.custom]
label = "Custom"
command = "mytool"
args = ["run", "{prompt}"]
family = "opencode"
models_command = ["mytool", "models"]
removed_catalog_models = ["gone"]

[[ai_hub.providers.custom.models]]
id = "m1"
label = "Model one"
description = "The first"
args = ["--model", "m1"]
cost_per_1k_in = 0.5
cost_per_1k_out = 1.25
avg_latency_ms = 900
effort_levels = ["low", "high"]
edited = true

[[ai_hub.providers.custom.models]]
id = "m2"

[packages.web]
label = "Web"
test = "npm test"
lint = "npm run lint"

[packages.api]
typecheck = "tsc"
security = "npm audit"

[risk.er]
default = "low"
"db/**" = { tier = "high", label = "Migrations" }
"src/main.rs" = "med"

[user_risk]
"**/*.lock" = "low"

[file_kinds.er]
"e2e/**" = "test"
"gen/**" = "generated"

[inbox.show]
ci_failed = false

[inbox.notify]
pr_merged = false
"#;

#[test]
fn a_full_config_saves_to_the_same_bytes_and_round_trips() {
    let mut config: ErConfig = toml::from_str(FULL_CONFIG_INPUT).unwrap();
    config
        .ai_hub
        .providers
        .get_mut("custom")
        .unwrap()
        .models
        .push(AiModelConfig {
            id: "found".into(),
            discovered: true,
            ..Default::default()
        });
    let dir = tempfile::tempdir().unwrap();
    let config_path = dir.path().join("config.toml");
    save_config_pair_to(&config_path, &config).unwrap();
    let config_text = std::fs::read_to_string(&config_path).unwrap();
    let agents_text = std::fs::read_to_string(agents_path(&config_path)).unwrap();
    assert_eq!(config_text, FULL_CONFIG_GOLDEN);
    assert_eq!(agents_text, FULL_AGENTS_GOLDEN);

    let reread: ErConfig = toml::from_str(FULL_CONFIG_GOLDEN).unwrap();
    assert_eq!(config_toml_string(&reread).unwrap(), FULL_CONFIG_GOLDEN);
    let agents: AgentsConfig = toml::from_str(FULL_AGENTS_GOLDEN).unwrap();
    assert_eq!(toml::to_string_pretty(&agents).unwrap(), FULL_AGENTS_GOLDEN);
}

const FULL_CONFIG_GOLDEN: &str = "[commands]\nlint = \"cargo clippy\"\nsecurity = \"cargo audit\"\ntest = \"cargo test\"\ntypecheck = \"cargo check\"\n\n[display]\nauto_context_threshold = 0\nline_numbers = false\nsplit_diff = true\ntab_width = 2\ntheme = \"slate\"\nwrap_lines = true\n\n[features]\narena = false\nmodel_discovery = false\nview_branch = false\nview_conflicts = false\nview_hidden = false\nview_history = false\nview_staged = false\nview_tour = false\nview_unstaged = false\n\n[file_kinds.er]\n\"e2e/**\" = \"test\"\n\"gen/**\" = \"generated\"\n\n[hints]\ncomments = false\nnavigation = false\nstaging = false\nverbose = true\n\n[inbox.notify]\nai_review_done = true\nai_review_failed = true\nai_triage_done = true\nai_triage_failed = true\nci_failed = true\ngithub_refresh_failed = true\nmention = true\npr_closed = true\npr_comment = true\npr_comment_reply = true\npr_merged = false\npr_review_approved = true\npr_review_changes_requested = true\npr_review_received = true\nreview_requested = true\n\n[inbox.show]\nai_review_done = true\nai_review_failed = true\nai_triage_done = true\nai_triage_failed = true\nci_failed = false\ngithub_refresh_failed = true\nmention = true\npr_closed = true\npr_comment = true\npr_comment_reply = true\npr_merged = true\npr_review_approved = true\npr_review_changes_requested = true\npr_review_received = true\nreview_requested = true\n\n[packages.api]\nsecurity = \"npm audit\"\ntypecheck = \"tsc\"\n\n[packages.web]\nlabel = \"Web\"\nlint = \"npm run lint\"\ntest = \"npm test\"\n\n[risk.er]\ndefault = \"low\"\n\"src/main.rs\" = \"med\"\n\n[risk.er.\"db/**\"]\nlabel = \"Migrations\"\ntier = \"high\"\n\n[summary]\nargs = [\n    \"--diff\",\n    \"{diff}\",\n]\ncommand = \"summarize\"\npush_to_pr = true\n\n[user_risk]\n\"**/*.lock\" = \"low\"\n\n[watched]\ndiff_mode = \"snapshot\"\npaths = [\n    \".env.local\",\n    \"gen/**\",\n]\n";
const FULL_AGENTS_GOLDEN: &str = r#"[agent]
command = "/usr/local/bin/codex"
args = [
    "exec",
    "{prompt}",
]
model = "gpt-x"

[ai_hub]
flow_providers = ["custom"]
default_provider = "custom"
default_model = "m1"
default_effort = "high"
removed_catalog_providers = ["cursor"]
max_concurrent_reviews = 5
agent_timeout_secs = 120
max_concurrent_arena_reviews = 2
max_concurrent_agents = 9

[[ai_hub.review_models.fast]]
provider_id = "custom"
model_id = "m1"

[[ai_hub.review_models.standard]]
provider_id = "custom"
model_id = "m1"

[[ai_hub.review_models.advanced]]
provider_id = "custom"
model_id = "m2"

[ai_hub.providers.custom]
label = "Custom"
command = "mytool"
args = [
    "run",
    "{prompt}",
]
family = "opencode"
models_command = [
    "mytool",
    "models",
]
removed_catalog_models = ["gone"]

[[ai_hub.providers.custom.models]]
id = "m1"
label = "Model one"
description = "The first"
args = [
    "--model",
    "m1",
]
cost_per_1k_in = 0.5
cost_per_1k_out = 1.25
avg_latency_ms = 900
effort_levels = [
    "low",
    "high",
]
edited = true

[[ai_hub.providers.custom.models]]
id = "m2"
args = []
effort_levels = []
"#;

#[test]
fn partial_toml_keeps_other_kinds_on() {
    let parsed: InboxConfig = toml::from_str(
        r#"
            [show]
            ci_failed = false
            [notify]
            github_refresh_failed = false
            "#,
    )
    .unwrap();
    assert!(!parsed.show.ci_failed);
    assert!(parsed.show.review_requested);
    assert!(!parsed.notify.github_refresh_failed);
    assert!(parsed.notify.ci_failed);
}

#[test]
fn a_table_reads_bare_tiers_labelled_rules_and_a_default() {
    let config: ErConfig = toml::from_str(
        r#"
            [risk.easy-review]
            default = "low"
            "db/migrations/**" = { tier = "high", label = "Migrations" }
            "*.md" = "low"

            [user_risk]
            "*.lock" = { tier = "low" }
            "#,
    )
    .unwrap();
    let rules = config.risk_rules("easy-review");
    assert_eq!(rules.project.rules.len(), 2, "`default` is not a rule");
    let resolved = rules.resolve("db/migrations/0001.sql");
    assert_eq!(resolved.tier, RiskTier::High);
    assert_eq!(resolved.rule.unwrap().label.as_deref(), Some("Migrations"));
    assert_eq!(rules.tier_of("src/lib.rs"), RiskTier::Low);
    assert_eq!(rules.tier_of("Cargo.lock"), RiskTier::Low);

    let other = config.risk_rules("other");
    assert!(other.project.is_empty());
    assert_eq!(other.tier_of("Cargo.lock"), RiskTier::Low);
    assert_eq!(other.tier_of("README.md"), RiskTier::Ai);
}

#[test]
fn a_table_round_trips_through_toml_with_bare_tiers_kept_bare() {
    let mut config = ErConfig::default();
    config.risk.items.insert(
        "er".into(),
        RiskRuleTable {
            default: None,
            rules: BTreeMap::from([
                ("*.md".to_string(), RiskRule::from("low")),
                (
                    "db/**".to_string(),
                    RiskRule {
                        tier: "high".into(),
                        label: Some("Migrations".into()),
                    },
                ),
            ]),
        },
    );
    let text = toml::to_string_pretty(&config).unwrap();
    assert!(text.contains(r#""*.md" = "low""#), "{text}");
    let back: ErConfig = toml::from_str(&text).unwrap();
    assert_eq!(back.risk.items["er"], config.risk.items["er"]);
}

#[test]
fn empty_rule_sections_are_not_written() {
    let text = toml::to_string_pretty(&ErConfig::default()).unwrap();
    assert!(!text.contains("user_risk"), "{text}");
}

#[test]
fn an_importance_table_is_ignored() {
    let config: ErConfig = toml::from_str(
        r#"
            [importance.easy-review]
            "src/**" = "foundational"
            "#,
    )
    .expect("an old table does not fail the load");
    assert!(!config.risk_rules("easy-review").is_declared());
    assert_eq!(
        config.risk_rules("easy-review").tier_of("src/lib.rs"),
        RiskTier::Ai
    );
}

#[test]
fn a_malformed_rule_is_unreadable_and_the_rest_of_the_config_loads() {
    let config: ErConfig = toml::from_str(
        r#"
            [features]
            view_branch = false
            [risk.er]
            "db/**" = { teir = "high" }
            "src/**" = { tier = "high", label = 7 }
            "lib/**" = 3
            "docs/**" = "low"
            "#,
    )
    .expect("a malformed rule does not fail the load");
    assert!(!config.features.view_branch, "other sections survive");

    let rules = config.risk_rules("er");
    assert_eq!(rules.project.rules["db/**"].tier(), None);
    assert_eq!(rules.project.rules["lib/**"].tier(), None);
    assert_eq!(rules.tier_of("db/0001.sql"), RiskTier::Ai);
    assert_eq!(rules.resolve("db/0001.sql").rule, None, "claims nothing");
    assert_eq!(rules.tier_of("lib/x.rs"), RiskTier::Ai);
    let src = &rules.project.rules["src/**"];
    assert_eq!(
        (src.tier(), src.label.as_deref()),
        (Some(RiskTier::High), None)
    );
    assert_eq!(rules.tier_of("docs/a.md"), RiskTier::Low);
}

#[test]
fn parses_from_toml_under_repo_key() {
    let config: FileKindsConfig = toml::from_str("[my-service]\n\"e2e/**\" = \"test\"\n").unwrap();
    let table = config.repo("my-service").unwrap();
    assert_eq!(table.classify("e2e/a.ts"), FileKind::Test);
}

#[test]
fn overrides_survive_a_config_save_round_trip() {
    let text = "[file_kinds.my-service]\n\"src/api/schema/**\" = \"generated\"\n\"*.gen.ts\" = \"generated\"\n\n[display]\ntheme = \"slate\"\n";
    let config: ErConfig = toml::from_str(text).unwrap();
    let saved = toml::to_string_pretty(&config).unwrap();
    let reloaded: ErConfig = toml::from_str(&saved).unwrap();
    let table = reloaded.file_kinds.repo("my-service").unwrap();
    assert_eq!(table, config.file_kinds.repo("my-service").unwrap());
    assert_eq!(table.classify("src/api/schema/a.ts"), FileKind::Generated);
    assert_eq!(table.classify("lib/x.gen.ts"), FileKind::Generated);
}

#[test]
fn a_config_without_people_needed_loads_and_saves_without_the_section() {
    let config: ErConfig = toml::from_str("[display]\ntheme = \"slate\"\n").unwrap();
    assert!(config.people_needed.is_empty());
    let saved = config_toml_string(&config).unwrap();
    assert!(!saved.contains("people_needed"), "{saved}");
}

#[test]
fn people_needed_rules_survive_a_save_and_a_wrong_type_costs_one_entry() {
    let text = "[people_needed.er]\ntrusted_authors = [\"alice\", 7]\n\n[people_needed.er.always_human]\n\"db/**\" = \"two\"\n\"ci/**\" = 3\n\n[people_needed.broken]\ntrusted_authors = \"alice\"\n\n[people_needed.flat]\n\n[display]\ntheme = \"slate\"\n";
    let config: ErConfig = toml::from_str(text).unwrap();
    assert_eq!(config.display.theme, "slate");
    let er = config.people_needed.repo("er").unwrap();
    assert_eq!(er.trusted_authors, ["alice"]);
    assert_eq!(er.always_human.len(), 1);
    assert_eq!(er.always_human["db/**"], "two");
    assert!(config
        .people_needed
        .repo("broken")
        .unwrap()
        .trusted_authors
        .is_empty());

    let saved = config_toml_string(&config).unwrap();
    let reloaded: ErConfig = toml::from_str(&saved).unwrap();
    assert_eq!(reloaded.people_needed, config.people_needed);
    assert_eq!(config_toml_string(&reloaded).unwrap(), saved);
}

#[test]
fn a_malformed_people_needed_value_survives_a_load_and_a_save() {
    let fixtures = [
        "[people_needed.er]\ntrusted_authors = [\"alice\", 7]\n\n[people_needed.er.always_human]\n\"db/**\" = \"two\"\n\"ci/**\" = 3\n\n[people_needed.broken]\ntrusted_authors = \"alice\"\n\n[display]\ntheme = \"paper\"\n",
        "people_needed = \"everyone\"\n\n[display]\ntheme = \"paper\"\n",
    ];
    for text in fixtures {
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(&path, text).unwrap();
        let original: toml::Table = text.parse().unwrap();

        let (mut config, error) = adopt_config_from(&path);
        assert!(error.is_none(), "{error:?}");
        config.display.theme = "ember".to_string();
        save_config_to(&path, &config).unwrap();

        let saved_text = std::fs::read_to_string(&path).unwrap();
        let saved: toml::Table = saved_text.parse().unwrap();
        assert_eq!(
            saved.get("people_needed"),
            original.get("people_needed"),
            "{saved_text}"
        );
        assert_eq!(saved["display"]["theme"].as_str(), Some("ember"));
        let (reloaded, error) = load_config_from(&path);
        assert!(error.is_none(), "{error:?}");
        assert_eq!(reloaded.people_needed, config.people_needed);
    }
}

#[test]
fn a_people_needed_change_in_the_app_is_saved_over_the_file() {
    let dir = tempfile::TempDir::new().unwrap();
    let path = dir.path().join("config.toml");
    std::fs::write(
        &path,
        "[people_needed.er]\ntrusted_authors = [\"alice\", 7]\n",
    )
    .unwrap();

    let (mut config, error) = adopt_config_from(&path);
    assert!(error.is_none(), "{error:?}");
    config
        .people_needed
        .repos
        .get_mut("er")
        .unwrap()
        .trusted_authors
        .push("bob".to_string());
    save_config_to(&path, &config).unwrap();

    let (reloaded, error) = load_config_from(&path);
    assert!(error.is_none(), "{error:?}");
    assert_eq!(
        reloaded.people_needed.repo("er").unwrap().trusted_authors,
        ["alice", "bob"]
    );
}

#[test]
fn a_save_keeps_the_keys_this_build_does_not_know() {
    let dir = tempfile::tempdir().unwrap();
    er_store::root::with_test_storage_root(dir.path(), || {
        let path = dir.path().join("config.toml");
        std::fs::write(
            &path,
            "[display]\ntab_width = 2\nfrom_a_newer_build = 7\n\n[newer_section]\nkey = \"v\"\n",
        )
        .unwrap();
        let (mut config, error) = load_config_from(&path);
        assert!(error.is_none(), "{error:?}");
        config.display.tab_width = 8;

        save_config_to(&path, &config).unwrap();

        let saved = read_config_table(&path).ok().unwrap();
        assert_eq!(saved["display"]["from_a_newer_build"].as_integer(), Some(7));
        assert_eq!(saved["display"]["tab_width"].as_integer(), Some(8));
        assert_eq!(saved["newer_section"]["key"].as_str(), Some("v"));
    });
}

#[test]
fn a_malformed_risk_rule_survives_a_load_and_a_save() {
    let fixtures = [
        "[risk.er]\ndefault = \"low\"\n\"db/**\" = 3\n\"ci/**\" = { tier = 7, label = \"CI\" }\n\"src/**\" = \"high\"\n\n[display]\ntheme = \"paper\"\n",
        "[user_risk]\n\"**/*.lock\" = [\"low\"]\n\"a/**\" = { tier = \"med\", label = 9 }\n\n[display]\ntheme = \"paper\"\n",
    ];
    for text in fixtures {
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(&path, text).unwrap();
        let original: toml::Table = text.parse().unwrap();

        let (mut config, error) = adopt_config_from(&path);
        assert!(error.is_none(), "{error:?}");
        config.display.theme = "ember".to_string();
        save_config_to(&path, &config).unwrap();

        let saved_text = std::fs::read_to_string(&path).unwrap();
        let saved: toml::Table = saved_text.parse().unwrap();
        for key in ["risk", "user_risk"]
            .into_iter()
            .filter(|k| original.contains_key(*k))
        {
            assert_eq!(saved.get(key), original.get(key), "{key}: {saved_text}");
        }
        assert_eq!(saved["display"]["theme"].as_str(), Some("ember"));
    }
}

#[test]
fn a_risk_change_in_the_app_is_saved_over_the_file() {
    let dir = tempfile::TempDir::new().unwrap();
    let path = dir.path().join("config.toml");
    std::fs::write(&path, "[risk.er]\n\"db/**\" = 3\n\"src/**\" = \"high\"\n").unwrap();

    let (mut config, error) = adopt_config_from(&path);
    assert!(error.is_none(), "{error:?}");
    config
        .risk
        .items
        .get_mut("er")
        .unwrap()
        .rules
        .insert("lib/**".to_string(), RiskRule::from("low"));
    save_config_to(&path, &config).unwrap();

    let (reloaded, error) = load_config_from(&path);
    assert!(error.is_none(), "{error:?}");
    assert_eq!(
        reloaded.risk.items["er"].rules["lib/**"],
        RiskRule::from("low")
    );
}

#[test]
fn a_file_kinds_value_that_does_not_parse_is_never_overwritten() {
    let dir = tempfile::TempDir::new().unwrap();
    let path = dir.path().join("config.toml");
    let text = "[file_kinds.er]\n\"gen/**\" = 3\n\n[display]\ntheme = \"paper\"\n";
    std::fs::write(&path, text).unwrap();

    let (config, error) = adopt_config_from(&path);
    assert!(error.is_some());
    assert!(save_config_to(&path, &config).is_err());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
}

fn unread(text: &str) -> Vec<String> {
    let table: toml::Table = text.parse().unwrap();
    let mut unread = unread::unread_entries(&table);
    unread.sort();
    unread
}

#[test]
fn each_value_the_lenient_parse_drops_is_named() {
    let text = r#"
[people_needed.er]
trusted_authors = ["alice", 7]
reviewer = "bob"

[people_needed.er.always_human]
"db/**" = "two"
"ci/**" = 3

[people_needed.broken]
trusted_authors = "alice"

[people_needed.typo]
always_human = ["db/**"]

[risk.er]
default = "lowish"
"src/**" = "high"
"db/**" = 3
"api/**" = { tier = "high", label = 4 }
"lib/**" = { label = "Library" }
"docs/**" = "hgih"

[user_risk]
"*.sql" = ["high"]
"ok/**" = { tier = "low", label = "Fine" }
"#;
    let config: ErConfig = toml::from_str(text).unwrap();
    assert_eq!(
        config.people_needed.repo("er").unwrap().trusted_authors,
        ["alice"]
    );
    let mut expected = vec![
        "people_needed.er.trusted_authors",
        "people_needed.er.reviewer",
        "people_needed.er.always_human.\"ci/**\"",
        "people_needed.broken.trusted_authors",
        "people_needed.typo.always_human",
        "risk.er.default",
        "risk.er.\"db/**\"",
        "risk.er.\"api/**\"",
        "risk.er.\"lib/**\"",
        "risk.er.\"docs/**\"",
        "user_risk.\"*.sql\"",
    ];
    expected.sort_unstable();
    assert_eq!(unread(text), expected);
    assert_eq!(unread("people_needed = \"everyone\"\n"), ["people_needed"]);
    assert_eq!(unread("[people_needed]\ner = 3\n"), ["people_needed.er"]);
}

#[test]
fn values_the_app_reads_are_not_named() {
    let text = r#"
[people_needed.flat]

[people_needed.er]
trusted_authors = ["alice"]

[people_needed.er.always_human]
"db/**" = "tow"

[risk.er]
default = "Low"
"src/**" = { tier = "high" }
"db/**" = { tier = "medium", label = "Migrations" }
"api/**" = "ai"

[user_risk]
default = "low"
"src/**" = { tier = "high", label = "Source" }

[display]
theme = "paper"
"#;
    let config: ErConfig = toml::from_str(text).unwrap();
    assert!(config.people_needed.repo("flat").is_some());
    assert!(unread(text).is_empty(), "{:?}", unread(text));
    assert!(unread("").is_empty());
    assert!(unread("[display]\ntheme = \"paper\"\n").is_empty());
}

#[test]
fn the_config_the_app_writes_has_nothing_unread() {
    let saved = config_toml_string(&settings_coverage::full_config()).unwrap();
    let table: toml::Table = saved.parse().unwrap();
    assert!(
        table.contains_key("people_needed") && table.contains_key("user_risk"),
        "{saved}"
    );
    assert_eq!(
        unread::unread_entries(&table),
        Vec::<String>::new(),
        "{saved}"
    );
}

#[test]
fn a_load_with_an_unread_value_carries_a_notice_naming_the_file_and_value() {
    let dir = tempfile::TempDir::new().unwrap();
    let path = dir.path().join("config.toml");
    std::fs::write(
        &path,
        "[people_needed.broken]\ntrusted_authors = \"alice\"\n",
    )
    .unwrap();
    let (_, error, notice) = adopt_config_noting(&path);
    assert!(error.is_none(), "{error:?}");
    assert_eq!(
        notice.as_deref(),
        Some("config.toml has values that could not be read and are ignored: people_needed.broken.trusted_authors. Quit, fix the file, then start again.")
    );

    std::fs::write(
        &path,
        "[people_needed.a]\nx = 1\n[people_needed.b]\nx = 1\n[people_needed.c]\nx = 1\n[people_needed.d]\nx = 1\n[people_needed.e]\nx = 1\n",
    )
    .unwrap();
    let (_, _, notice) = adopt_config_noting(&path);
    assert!(notice
        .unwrap()
        .contains(": people_needed.a.x, people_needed.b.x, people_needed.c.x and 2 more."));

    std::fs::write(&path, "[display]\ntheme = \"paper\"\n").unwrap();
    assert_eq!(adopt_config_noting(&path).2, None);
    assert_eq!(adopt_config_noting(&dir.path().join("absent.toml")).2, None);
}

#[test]
fn pr_bot_logins_default_to_the_actions_bot_and_read_from_config() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("config.toml");
    let logins = |text: &str| -> anyhow::Result<Vec<String>> {
        std::fs::write(&path, text)?;
        let (config, error) = load_config_from(&path);
        assert!(error.is_none(), "{text}");
        Ok(config.pr_bot.logins)
    };
    assert_eq!(logins("")?, ["github-actions[bot]"]);
    assert_eq!(logins("[pr_bot]\n")?, ["github-actions[bot]"]);
    assert_eq!(
        logins("[pr_bot]\nlogins = [\"northwind-review[bot]\"]\n")?,
        ["northwind-review[bot]"]
    );
    let written = toml::to_string(&er_core::config::ErConfig::default())?;
    assert!(!written.contains("pr_bot"), "{written}");
    Ok(())
}

#[test]
fn github_feedback_settings_default_on_with_the_agent_pass_off_and_read_from_config(
) -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("config.toml");
    let read = |text: &str| -> anyhow::Result<er_core::config::RepoSetupConfig> {
        std::fs::write(&path, text)?;
        let (config, error) = load_config_from(&path);
        assert!(error.is_none(), "{text}");
        Ok(config.repo_setup)
    };
    let held = read("")?;
    assert!(held.github_feedback);
    assert_eq!(held.github_feedback_prs, 100);
    assert!(!held.github_feedback_agent_pass);
    let held = read(
        "[repo_setup]\ngithub_feedback = false\ngithub_feedback_prs = 20\ngithub_feedback_agent_pass = true\n",
    )?;
    assert!(!held.github_feedback);
    assert_eq!(held.feedback_prs(), 20);
    assert!(held.github_feedback_agent_pass);
    assert_eq!(
        read("[repo_setup]\ngithub_feedback_prs = 0\n")?.feedback_prs(),
        1
    );
    assert_eq!(
        read("[repo_setup]\ngithub_feedback_prs = 9000\n")?.feedback_prs(),
        500
    );
    let written = toml::to_string(&er_core::config::ErConfig::default())?;
    assert!(!written.contains("repo_setup"), "{written}");
    Ok(())
}
