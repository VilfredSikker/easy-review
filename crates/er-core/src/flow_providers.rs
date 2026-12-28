use crate::config::{AiHubConfig, ReviewModelTier};
use crate::review_flow::FlowDepth;

pub fn installed_providers_with(
    hub: &AiHubConfig,
    mut is_installed: impl FnMut(&str) -> bool,
) -> Vec<String> {
    let allowed =
        |id: &str| hub.flow_providers.is_empty() || hub.flow_providers.iter().any(|x| x == id);
    let mut ids: Vec<_> = hub
        .providers
        .iter()
        .filter(|(id, provider)| allowed(id) && is_installed(&provider.command))
        .map(|(id, _)| id.clone())
        .collect();
    if let Some(default) = hub.default_provider.as_ref() {
        if let Some(index) = ids.iter().position(|id| id == default) {
            ids.remove(index);
            ids.insert(0, default.clone());
        }
    }
    ids
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlowProvider {
    pub provider_id: String,
    pub model_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlowLensAssignment {
    pub lens: String,
    pub providers: Vec<FlowProvider>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedReviewModels {
    pub fast: Vec<FlowProvider>,
    pub standard: Vec<FlowProvider>,
    pub advanced: Vec<FlowProvider>,
}

pub fn eligible_review_models_with(
    hub: &AiHubConfig,
    tier: ReviewModelTier,
    mut is_installed: impl FnMut(&str) -> bool,
) -> anyhow::Result<Vec<FlowProvider>> {
    let mut available_groups = hub.review_models.clone();
    for models in [
        &mut available_groups.fast,
        &mut available_groups.standard,
        &mut available_groups.advanced,
    ] {
        models.retain(|selection| hub.providers.contains_key(&selection.provider_id));
    }
    hub.validate_review_models(&available_groups)?;
    let installed = installed_providers_with(hub, &mut is_installed)
        .into_iter()
        .collect::<std::collections::HashSet<_>>();
    let mut default = Vec::new();
    let mut rest = Vec::new();
    for selection in available_groups.models(tier) {
        if !installed.contains(&selection.provider_id) {
            continue;
        }
        let resolved = FlowProvider {
            provider_id: selection.provider_id.clone(),
            model_id: selection.model_id.clone(),
        };
        if hub.default_provider.as_deref() == Some(selection.provider_id.as_str()) {
            default.push(resolved);
        } else {
            rest.push(resolved);
        }
    }
    default.extend(rest);
    if default.is_empty() {
        anyhow::bail!(
            "no installed allowed models are available for the {tier:?} review-flow group"
        );
    }
    Ok(default)
}

pub fn resolve_review_models_with(
    hub: &AiHubConfig,
    mut is_installed: impl FnMut(&str) -> bool,
) -> anyhow::Result<ResolvedReviewModels> {
    Ok(ResolvedReviewModels {
        fast: eligible_review_models_with(hub, ReviewModelTier::Fast, &mut is_installed)?,
        standard: eligible_review_models_with(hub, ReviewModelTier::Standard, &mut is_installed)?,
        advanced: eligible_review_models_with(hub, ReviewModelTier::Advanced, &mut is_installed)?,
    })
}

pub fn assign_lenses_to_models(
    depth: FlowDepth,
    lenses: &[String],
    models: &[FlowProvider],
) -> anyhow::Result<Vec<FlowLensAssignment>> {
    if models.is_empty() {
        anyhow::bail!("no eligible models are available for lens assignment");
    }
    if models
        .iter()
        .any(|model| model.provider_id.trim().is_empty() || model.model_id.trim().is_empty())
    {
        anyhow::bail!("review-flow model selections must not be empty");
    }
    if lenses.iter().any(|lens| lens.trim().is_empty()) {
        anyhow::bail!("review-flow lens IDs must not be empty");
    }
    let count = models.len();
    Ok(lenses
        .iter()
        .enumerate()
        .map(|(index, lens)| {
            let start = index % count;
            let first = models[start].clone();
            let mut providers = vec![first.clone()];
            if depth == FlowDepth::Deep && count > 1 {
                let next = (1..count)
                    .map(|offset| (start + offset) % count)
                    .find(|candidate| models[*candidate] != first);
                if let Some(candidate) = next {
                    providers.push(models[candidate].clone());
                }
            }
            FlowLensAssignment {
                lens: lens.clone(),
                providers,
            }
        })
        .collect())
}

pub fn assign_lenses(
    depth: FlowDepth,
    lenses: &[String],
    provider_ids: &[String],
    hub: &AiHubConfig,
) -> anyhow::Result<Vec<FlowLensAssignment>> {
    if provider_ids.is_empty() {
        anyhow::bail!("no eligible providers are available for lens assignment");
    }
    if provider_ids.iter().any(|id| id.trim().is_empty()) {
        anyhow::bail!("eligible provider IDs must not be empty");
    }
    if lenses.iter().any(|lens| lens.trim().is_empty()) {
        anyhow::bail!("review-flow lens IDs must not be empty");
    }

    let provider_models = provider_ids
        .iter()
        .map(|provider_id| {
            let model_id = hub.resolve_model_id(provider_id, None).ok_or_else(|| {
                anyhow::anyhow!("eligible provider `{provider_id}` has no resolvable model")
            })?;
            Ok(FlowProvider {
                provider_id: provider_id.clone(),
                model_id,
            })
        })
        .collect::<anyhow::Result<Vec<_>>>()?;

    let count = provider_models.len();
    Ok(lenses
        .iter()
        .enumerate()
        .map(|(index, lens)| {
            let start = index % count;
            let mut assigned = vec![provider_models[start].clone()];
            if depth == FlowDepth::Deep && count > 1 {
                assigned.push(provider_models[(start + 1) % count].clone());
            }
            FlowLensAssignment {
                lens: lens.clone(),
                providers: assigned,
            }
        })
        .collect())
}

pub fn eligible_flow_providers_with(
    hub: &AiHubConfig,
    is_installed: impl FnMut(&str) -> bool,
) -> anyhow::Result<Vec<FlowProvider>> {
    let ids = installed_providers_with(hub, is_installed);
    if ids.is_empty() {
        anyhow::bail!("no installed configured provider is allowed for review flows");
    }
    ids.into_iter()
        .map(|provider_id| {
            let model_id = hub.resolve_model_id(&provider_id, None).ok_or_else(|| {
                anyhow::anyhow!("review-flow provider `{provider_id}` has no resolvable model")
            })?;
            Ok(FlowProvider {
                provider_id,
                model_id,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{AiModelConfig, AiProviderConfig};
    fn hub() -> AiHubConfig {
        let provider = |command: &str, model: bool| AiProviderConfig {
            command: command.into(),
            models: if model {
                vec![AiModelConfig {
                    id: "m1".into(),
                    ..Default::default()
                }]
            } else {
                vec![]
            },
            ..Default::default()
        };
        AiHubConfig {
            default_provider: Some("beta".into()),
            providers: [
                ("alpha".into(), provider("shared", true)),
                ("beta".into(), provider("shared", true)),
                ("gamma".into(), provider("missing", true)),
            ]
            .into(),
            ..Default::default()
        }
    }

    #[test]
    fn flow_providers_respect_allowlist_installation_and_default_order() {
        let mut config = hub();
        config.flow_providers = vec!["alpha".into(), "beta".into(), "unknown".into()];
        assert_eq!(
            installed_providers_with(&config, |cmd| cmd == "shared"),
            vec!["beta", "alpha"]
        );
        config.flow_providers = vec!["alpha".into()];
        assert_eq!(
            installed_providers_with(&config, |cmd| cmd == "shared"),
            vec!["alpha"]
        );
        config.flow_providers = vec!["unknown".into()];
        assert!(installed_providers_with(&config, |_| true).is_empty());
        config.flow_providers.clear();
        assert_eq!(
            installed_providers_with(&config, |_| false),
            Vec::<String>::new()
        );
    }

    #[test]
    fn flow_providers_report_empty_admission_and_missing_models() {
        let mut config = hub();
        assert!(eligible_flow_providers_with(&config, |_| false).is_err());
        config.providers.get_mut("beta").unwrap().models.clear();
        let error = eligible_flow_providers_with(&config, |cmd| cmd == "shared").unwrap_err();
        assert!(error.to_string().contains("beta"));
    }

    fn provider_ids(ids: &[&str]) -> Vec<String> {
        ids.iter().map(|id| (*id).into()).collect()
    }

    fn assigned_ids(assignments: &[FlowLensAssignment]) -> Vec<Vec<&str>> {
        assignments
            .iter()
            .map(|assignment| {
                assignment
                    .providers
                    .iter()
                    .map(|provider| provider.provider_id.as_str())
                    .collect()
            })
            .collect()
    }

    #[test]
    fn flow_providers_assign_quick_and_standard_lenses_round_robin() {
        let config = hub();
        let lenses = provider_ids(&["general", "security", "api", "performance"]);
        let two = provider_ids(&["alpha", "beta"]);
        let three = provider_ids(&["alpha", "beta", "gamma"]);
        assert_eq!(
            assigned_ids(&assign_lenses(FlowDepth::Quick, &lenses, &two, &config).unwrap()),
            vec![vec!["alpha"], vec!["beta"], vec!["alpha"], vec!["beta"]]
        );
        assert_eq!(
            assigned_ids(&assign_lenses(FlowDepth::Standard, &lenses, &three, &config).unwrap()),
            vec![vec!["alpha"], vec!["beta"], vec!["gamma"], vec!["alpha"]]
        );
    }

    #[test]
    fn flow_providers_assign_deep_adjacent_pairs_and_rotate() {
        let config = hub();
        let lenses = provider_ids(&["general", "security", "api", "performance"]);
        assert_eq!(
            assigned_ids(
                &assign_lenses(
                    FlowDepth::Deep,
                    &lenses,
                    &provider_ids(&["alpha", "beta", "gamma"]),
                    &config,
                )
                .unwrap()
            ),
            vec![
                vec!["alpha", "beta"],
                vec!["beta", "gamma"],
                vec!["gamma", "alpha"],
                vec!["alpha", "beta"],
            ]
        );
        assert_eq!(
            assigned_ids(
                &assign_lenses(FlowDepth::Deep, &lenses, &provider_ids(&["alpha"]), &config,)
                    .unwrap()
            ),
            vec![vec!["alpha"], vec!["alpha"], vec!["alpha"], vec!["alpha"]]
        );
    }

    #[test]
    fn flow_providers_reject_empty_or_unresolvable_assignments() {
        let config = hub();
        let lenses = provider_ids(&["general"]);
        assert!(assign_lenses(FlowDepth::Quick, &lenses, &[], &config).is_err());
        assert!(assign_lenses(FlowDepth::Quick, &lenses, &provider_ids(&[""]), &config,).is_err());
        assert!(assign_lenses(
            FlowDepth::Quick,
            &lenses,
            &provider_ids(&["unknown"]),
            &config,
        )
        .is_err());
        assert!(assign_lenses(
            FlowDepth::Quick,
            &lenses,
            &provider_ids(&["gamma"]),
            &config,
        )
        .is_ok());
        let mut missing_model = config.clone();
        missing_model
            .providers
            .get_mut("gamma")
            .unwrap()
            .models
            .clear();
        assert!(assign_lenses(
            FlowDepth::Quick,
            &lenses,
            &provider_ids(&["gamma"]),
            &missing_model,
        )
        .is_err());
        assert!(assign_lenses(
            FlowDepth::Quick,
            &provider_ids(&[""]),
            &provider_ids(&["alpha"]),
            &config,
        )
        .is_err());
    }

    #[test]
    fn review_flow_assigns_exact_pairs_and_deep_uses_distinct_adjacent_choices() {
        let models = vec![
            FlowProvider {
                provider_id: "claude".into(),
                model_id: "sonnet-5.5".into(),
            },
            FlowProvider {
                provider_id: "codex".into(),
                model_id: "gpt-6-sol".into(),
            },
        ];
        let lenses = provider_ids(&["general", "security", "api"]);
        let assignments = assign_lenses_to_models(FlowDepth::Deep, &lenses, &models).unwrap();
        assert_eq!(
            assignments
                .iter()
                .map(|assignment| assignment
                    .providers
                    .iter()
                    .map(|provider| (provider.provider_id.as_str(), provider.model_id.as_str()))
                    .collect::<Vec<_>>())
                .collect::<Vec<_>>(),
            vec![
                vec![("claude", "sonnet-5.5"), ("codex", "gpt-6-sol")],
                vec![("codex", "gpt-6-sol"), ("claude", "sonnet-5.5")],
                vec![("claude", "sonnet-5.5"), ("codex", "gpt-6-sol")],
            ]
        );
    }
}
