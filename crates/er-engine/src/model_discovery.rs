//! Discover AI Hub models from provider CLIs (`models_command`).
//!
//! Always-on module: std + serde + storage only — no ui/watch/highlight deps.

use crate::config::{AiModelConfig, AiProviderConfig};
use anyhow::{bail, Context, Result};
use er_agent::decode::OutputProtocol;
use er_agent::provider::{self, ProviderError, ProviderSpec};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::PathBuf;
use std::time::Duration;

/// How long a model-cache entry stays "fresh" before background refresh.
pub const MODEL_CACHE_TTL: Duration = Duration::from_hours(24);

const CACHE_VERSION: u32 = 1;
const COMMAND_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiscoveredModel {
    pub id: String,
    pub label: String,
    /// Effort levels the CLI advertises; empty when its listing carries none.
    #[serde(default)]
    pub effort_levels: Vec<String>,
}

/// Overlay CLI-discovered models onto a provider: presets win on id collision;
/// previous discovered rows are replaced. Safe to call repeatedly.
pub fn overlay_discovered_models(provider: &mut AiProviderConfig, models: &[DiscoveredModel]) {
    provider.models.retain(|m| !m.discovered);
    let preset_ids: HashSet<String> = provider.models.iter().map(|m| m.id.clone()).collect();
    for model in models {
        if preset_ids.contains(&model.id) {
            continue;
        }
        provider.models.push(AiModelConfig {
            id: model.id.clone(),
            label: Some(model.label.clone()),
            description: None,
            args: vec!["--model".into(), model.id.clone()],
            effort_levels: model.effort_levels.clone(),
            cost_per_1k_in: None,
            cost_per_1k_out: None,
            avg_latency_ms: None,
            discovered: true,
            edited: false,
        });
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelCache {
    pub version: u32,
    pub command: Vec<String>,
    /// RFC3339 UTC timestamp (same format as `er_core::clock::now_rfc3339`).
    pub fetched_at: String,
    /// Unix seconds — authoritative for TTL checks (avoids a chrono dependency).
    #[serde(default)]
    pub fetched_at_unix: u64,
    pub models: Vec<DiscoveredModel>,
}

#[derive(Deserialize)]
struct CodexCatalog {
    models: Vec<CodexCatalogModel>,
}

#[derive(Deserialize)]
struct CodexCatalogModel {
    slug: String,
    #[serde(default)]
    display_name: Option<String>,
    #[serde(default)]
    visibility: Option<String>,
    #[serde(default)]
    supported_reasoning_levels: Vec<CodexReasoningLevel>,
}

#[derive(Deserialize)]
struct CodexReasoningLevel {
    effort: String,
}

/// Codex's `debug models` JSON. Hidden rows are internal (auto-review, reserve)
/// and never offered in Codex's own picker, so they stay out of ours too.
/// Efforts outside the shared set (Codex's `ultra` delegates to subtasks) are
/// dropped so a picked level means the same thing on every provider.
fn parse_codex_catalog(stdout: &str) -> Option<Vec<DiscoveredModel>> {
    let catalog: CodexCatalog = serde_json::from_str(stdout).ok()?;
    Some(
        catalog
            .models
            .into_iter()
            .filter(|m| m.visibility.as_deref().is_none_or(|v| v == "list"))
            .filter(|m| !m.slug.trim().is_empty())
            .map(|m| DiscoveredModel {
                label: m.display_name.unwrap_or_else(|| m.slug.clone()),
                effort_levels: m
                    .supported_reasoning_levels
                    .into_iter()
                    .map(|level| level.effort)
                    .filter(|effort| crate::config::EFFORT_LEVELS.contains(&effort.as_str()))
                    .collect(),
                id: m.slug,
            })
            .collect(),
    )
}

/// Tolerant parser: Codex's JSON catalog, else lines of Cursor (`id - Label`)
/// or OpenCode (bare ids).
pub fn parse_models_output(stdout: &str) -> Vec<DiscoveredModel> {
    if stdout.trim_start().starts_with('{') {
        if let Some(models) = parse_codex_catalog(stdout) {
            return models;
        }
    }
    let mut out = Vec::new();
    for raw in stdout.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        if let Some((id, label)) = line.split_once(" - ") {
            let id = id.trim();
            let label = label.trim();
            if id.is_empty() || id.chars().any(char::is_whitespace) {
                continue;
            }
            out.push(DiscoveredModel {
                id: id.to_string(),
                label: if label.is_empty() {
                    id.to_string()
                } else {
                    label.to_string()
                },
                effort_levels: Vec::new(),
            });
        } else if !line.chars().any(char::is_whitespace) {
            out.push(DiscoveredModel {
                id: line.to_string(),
                label: line.to_string(),
                effort_levels: Vec::new(),
            });
        }
    }
    out
}

/// Run `cmd` (first element = program) through the runtime with a 10s timeout.
///
/// No slot: model discovery is not an agent review and must not consume the
/// process-wide cap (ADR 0021). The prompt guards are kept from the old
/// bounded-command helper.
pub fn run_models_command(cmd: &[String]) -> Result<String> {
    if cmd.is_empty() || cmd[0].trim().is_empty() {
        bail!("models_command is empty");
    }
    let spec = ProviderSpec {
        program: cmd[0].clone(),
        args: cmd[1..].to_vec(),
        env: vec![
            ("GH_PROMPT_DISABLED".into(), "1".into()),
            ("GH_NO_UPDATE_NOTIFIER".into(), "1".into()),
            ("GIT_TERMINAL_PROMPT".into(), "0".into()),
        ],
        protocol: OutputProtocol::Plain,
        timeout: COMMAND_TIMEOUT,
    };
    let work_dir = std::env::current_dir().context("resolve the working directory")?;
    let output =
        provider::run(&spec, &work_dir.to_string_lossy()).map_err(|error| match error {
            ProviderError::TimedOut(limit) => {
                anyhow::anyhow!("models_command timed out after {limit:?}")
            }
            ProviderError::Spawn(error) => {
                anyhow::anyhow!("failed to run models_command {}: {error}", spec.program)
            }
        })?;

    if !output.status.success() {
        let snippet: String = output.stderr.chars().take(200).collect();
        bail!(
            "models_command exited with {}: {}",
            output.status,
            snippet.trim()
        );
    }
    Ok(output.stdout)
}

fn cache_dir() -> PathBuf {
    crate::storage::storage_root().join("model-cache")
}

fn cache_path(provider_id: &str) -> PathBuf {
    let safe: String = provider_id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    cache_dir().join(format!("{safe}.json"))
}

pub fn load_cache(provider_id: &str) -> Option<ModelCache> {
    let path = cache_path(provider_id);
    let content = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&content).ok()
}

/// Cache is invalid when the stored command differs from the provider's current command.
pub fn cache_command_matches(cache: &ModelCache, command: &[String]) -> bool {
    cache.command == command
}

pub fn cache_is_fresh(cache: &ModelCache) -> bool {
    let fetched = if cache.fetched_at_unix > 0 {
        cache.fetched_at_unix
    } else {
        return false;
    };
    er_core::clock::now_epoch_secs().saturating_sub(fetched) < MODEL_CACHE_TTL.as_secs()
}

pub fn save_cache(provider_id: &str, cache: &ModelCache) -> Result<()> {
    let path = cache_path(provider_id);
    let json = serde_json::to_string_pretty(cache)?;
    er_store::atomic::write_atomic(&path, json.as_bytes())?;
    Ok(())
}

/// Fetch models for a provider command, update the cache, and return them.
pub fn discover_and_cache(provider_id: &str, command: &[String]) -> Result<Vec<DiscoveredModel>> {
    let stdout = run_models_command(command)?;
    let models = parse_models_output(&stdout);
    let now = er_core::clock::now_epoch_secs();
    let cache = ModelCache {
        version: CACHE_VERSION,
        command: command.to_vec(),
        fetched_at: er_core::clock::now_rfc3339(),
        fetched_at_unix: now,
        models: models.clone(),
    };
    save_cache(provider_id, &cache)?;
    Ok(models)
}

/// Load cached models when the command still matches (stale-while-revalidate OK).
pub fn load_valid_cache(provider_id: &str, command: &[String]) -> Option<ModelCache> {
    let cache = load_cache(provider_id)?;
    if !cache_command_matches(&cache, command) {
        return None;
    }
    Some(cache)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{AgentConfig, AiHubConfig};
    use tempfile::TempDir;

    #[test]
    fn parse_codex_catalog_fixture() {
        // Trimmed `codex debug models`: one line of JSON, so the line parser
        // skips it whole for containing whitespace.
        let stdout = r#"{"models":[{"slug":"gpt-6-sol","display_name":"GPT-6-Sol","visibility":"list","supported_reasoning_levels":[{"effort":"low"},{"effort":"xhigh"},{"effort":"ultra"}]},{"slug":"codex-auto-review","display_name":"Codex Auto Review","visibility":"hide","supported_reasoning_levels":[{"effort":"low"}]},{"slug":"gpt-5.5","display_name":"GPT-5.5","visibility":"list","supported_reasoning_levels":[]}]}"#;
        let models = parse_models_output(stdout);
        assert_eq!(
            models,
            vec![
                DiscoveredModel {
                    id: "gpt-6-sol".into(),
                    label: "GPT-6-Sol".into(),
                    effort_levels: vec!["low".into(), "xhigh".into()],
                },
                DiscoveredModel {
                    id: "gpt-5.5".into(),
                    label: "GPT-5.5".into(),
                    effort_levels: vec![],
                },
            ]
        );
    }

    #[test]
    fn old_cache_without_effort_levels_still_loads() {
        let json = r#"{"id":"m1","label":"M1"}"#;
        let model: DiscoveredModel = serde_json::from_str(json).unwrap();
        assert!(model.effort_levels.is_empty());
    }

    #[test]
    fn parse_cursor_fixture() {
        let stdout = "Available models\n\ngpt-5.2 - GPT-5.2\ncomposer-2.5 - Composer 2.5\n";
        let models = parse_models_output(stdout);
        assert_eq!(
            models,
            vec![
                DiscoveredModel {
                    id: "gpt-5.2".into(),
                    label: "GPT-5.2".into(),
                    ..Default::default()
                },
                DiscoveredModel {
                    id: "composer-2.5".into(),
                    label: "Composer 2.5".into(),
                    ..Default::default()
                },
            ]
        );
    }

    #[test]
    fn parse_opencode_fixture() {
        let stdout = "anthropic/claude-sonnet-4-5\nopenai/gpt-5.2\n";
        let models = parse_models_output(stdout);
        assert_eq!(models.len(), 2);
        assert_eq!(models[0].id, "anthropic/claude-sonnet-4-5");
        assert_eq!(models[0].label, "anthropic/claude-sonnet-4-5");
    }

    #[test]
    fn parse_skips_garbage_and_empty() {
        assert!(parse_models_output("").is_empty());
        assert!(parse_models_output("hello world no dash\n  \n").is_empty());
        assert!(parse_models_output("bad id - Label\n").is_empty());
    }

    #[test]
    fn overlay_discovered_preset_wins_reapply_and_select() {
        let mut provider = AiProviderConfig {
            command: "agent".into(),
            models: vec![AiModelConfig {
                id: "composer-2.5".into(),
                label: Some("Preset Composer".into()),
                discovered: false,
                ..Default::default()
            }],
            ..Default::default()
        };
        let discovered = vec![
            DiscoveredModel {
                id: "composer-2.5".into(),
                label: "Discovered Composer".into(),
                ..Default::default()
            },
            DiscoveredModel {
                id: "gpt-5.2".into(),
                label: "GPT-5.2".into(),
                ..Default::default()
            },
        ];
        overlay_discovered_models(&mut provider, &discovered);
        assert_eq!(provider.models.len(), 2);
        let preset = provider
            .models
            .iter()
            .find(|m| m.id == "composer-2.5")
            .unwrap();
        assert!(!preset.discovered);
        assert_eq!(preset.label.as_deref(), Some("Preset Composer"));
        let disc = provider.models.iter().find(|m| m.id == "gpt-5.2").unwrap();
        assert!(disc.discovered);

        // Re-apply replaces prior discovered rows, does not duplicate.
        overlay_discovered_models(
            &mut provider,
            &[DiscoveredModel {
                id: "gpt-5.2".into(),
                label: "GPT-5.2 refreshed".into(),
                ..Default::default()
            }],
        );
        assert_eq!(provider.models.iter().filter(|m| m.discovered).count(), 1);
        assert_eq!(
            provider
                .models
                .iter()
                .find(|m| m.id == "gpt-5.2")
                .unwrap()
                .label
                .as_deref(),
            Some("GPT-5.2 refreshed")
        );

        let mut hub = AiHubConfig {
            providers: std::iter::once(("cursor".into(), provider)).collect(),
            ..Default::default()
        };
        let agent = AgentConfig::default();
        let selection = hub
            .set_default_selection("cursor", Some("gpt-5.2"), &agent)
            .unwrap();
        assert_eq!(selection.model_id.as_deref(), Some("gpt-5.2"));
    }

    #[test]
    fn cache_roundtrip_and_command_mismatch() {
        let tmp = TempDir::new().unwrap();
        crate::storage::with_test_storage_root(tmp.path(), || {
            let cmd = vec!["agent".into(), "--list-models".into()];
            let cache = ModelCache {
                version: 1,
                command: cmd.clone(),
                fetched_at: er_core::clock::now_rfc3339(),
                fetched_at_unix: er_core::clock::now_epoch_secs(),
                models: vec![DiscoveredModel {
                    id: "m1".into(),
                    label: "M1".into(),
                    ..Default::default()
                }],
            };
            save_cache("cursor", &cache).unwrap();
            let loaded = load_valid_cache("cursor", &cmd).unwrap();
            assert!(cache_is_fresh(&loaded));
            assert_eq!(loaded.models.len(), 1);

            let other = vec!["agent".into(), "--other".into()];
            assert!(load_valid_cache("cursor", &other).is_none());
        });
    }

    /// Model discovery is not an agent review: a held agent pool must not park
    /// it. The hold goes through another `agent_slots` call site.
    #[test]
    fn discovery_takes_no_slot() {
        let _serial = er_agent::agent_slots::test_serial();
        let held = er_agent::agent_slots::acquire_blocking_for_test(
            er_agent::agent_slots::Workload::Background,
            1,
            1,
        );
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let result = run_models_command(&["sh".into(), "-c".into(), "printf model-1".into()]);
            let _ = tx.send(result);
        });

        let result = rx
            .recv_timeout(Duration::from_secs(2))
            .expect("discovery must not wait on the agent slot");
        assert_eq!(result.unwrap(), "model-1");
        drop(held);
    }

    #[test]
    fn returns_output_larger_than_the_pipe_buffer() {
        // A model list that big is unusual, but a CLI that prints a long
        // banner on stderr is not, and either one overruns the pipe buffer.
        // This path drains both pipes only after the child exits, so it used
        // to report a 10s timeout for a command that had already succeeded.
        let cmd = vec![
            "sh".to_string(),
            "-c".to_string(),
            "head -c 200000 /dev/zero".to_string(),
        ];
        let stdout = run_models_command(&cmd).expect("a 200 KB listing is not a hung command");
        assert_eq!(stdout.len(), 200_000);
    }

    #[test]
    fn ttl_expired_cache_still_served_but_not_fresh() {
        let tmp = TempDir::new().unwrap();
        crate::storage::with_test_storage_root(tmp.path(), || {
            let cmd = vec!["agent".into(), "--list-models".into()];
            let expired =
                er_core::clock::now_epoch_secs().saturating_sub(MODEL_CACHE_TTL.as_secs() + 60);
            let cache = ModelCache {
                version: 1,
                command: cmd.clone(),
                fetched_at: "2020-01-01T00:00:00Z".into(),
                fetched_at_unix: expired,
                models: vec![DiscoveredModel {
                    id: "stale-m".into(),
                    label: "Stale".into(),
                    ..Default::default()
                }],
            };
            save_cache("cursor", &cache).unwrap();

            // Command still matches → stale-while-revalidate serves the entry.
            let loaded = load_valid_cache("cursor", &cmd).expect("stale cache still loadable");
            assert!(!cache_is_fresh(&loaded));
            assert_eq!(loaded.models[0].id, "stale-m");

            // Zero unix timestamp is never fresh.
            let no_unix = ModelCache {
                fetched_at_unix: 0,
                ..cache
            };
            assert!(!cache_is_fresh(&no_unix));
        });
    }
}
