use crate::config::{AiModelConfig, AiProviderConfig};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::time::Duration;

pub const MODEL_CACHE_TTL: Duration = Duration::from_hours(24);

pub const CACHE_VERSION: u32 = 1;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiscoveredModel {
    pub id: String,
    pub label: String,
    #[serde(default)]
    pub effort_levels: Vec<String>,
}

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
    pub fetched_at: String,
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

pub fn cache_command_matches(cache: &ModelCache, command: &[String]) -> bool {
    cache.command == command
}

pub fn cache_is_fresh(cache: &ModelCache) -> bool {
    let fetched = if cache.fetched_at_unix > 0 {
        cache.fetched_at_unix
    } else {
        return false;
    };
    crate::clock::now_epoch_secs().saturating_sub(fetched) < MODEL_CACHE_TTL.as_secs()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{AgentConfig, AiHubConfig};

    #[test]
    fn parse_codex_catalog_fixture() {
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

    fn cache(fetched_at_unix: u64) -> ModelCache {
        ModelCache {
            version: CACHE_VERSION,
            command: vec!["agent".into(), "--list-models".into()],
            fetched_at: "2020-01-01T00:00:00Z".into(),
            fetched_at_unix,
            models: Vec::new(),
        }
    }

    #[test]
    fn a_cache_matches_only_the_command_it_was_fetched_with() {
        let cached = cache(1);
        assert!(cache_command_matches(
            &cached,
            &["agent".to_string(), "--list-models".to_string()]
        ));
        assert!(!cache_command_matches(
            &cached,
            &["agent".to_string(), "--other".to_string()]
        ));
    }

    #[test]
    fn ttl_expired_cache_is_not_fresh_and_one_without_a_unix_stamp_never_is() {
        let now = crate::clock::now_epoch_secs();
        assert!(cache_is_fresh(&cache(now)));
        let expired = now.saturating_sub(MODEL_CACHE_TTL.as_secs() + 60);
        assert!(!cache_is_fresh(&cache(expired)));
        assert!(!cache_is_fresh(&cache(0)));
    }
}
