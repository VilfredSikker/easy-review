pub use er_agent::flow_providers::{
    eligible_flow_providers, eligible_review_models, installed_providers, resolve_review_models,
};
pub use er_core::flow_providers::{
    assign_lenses, assign_lenses_to_models, FlowLensAssignment, FlowProvider, ResolvedReviewModels,
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{
        AiHubConfig, AiModelConfig, AiProviderConfig, ReviewModelRef, ReviewModelTier,
    };
    use er_core::flow_providers::{eligible_review_models_with, resolve_review_models_with};

    fn catalog_hub() -> AiHubConfig {
        let mut hub = AiHubConfig {
            default_provider: Some("claude".into()),
            providers: [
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
            ]
            .into(),
            ..Default::default()
        };
        crate::config::supplement_ai_hub(&mut hub);
        hub
    }

    #[test]
    fn review_flow_model_eligibility_uses_exact_group_and_allowlist_pairs() {
        let mut hub = catalog_hub();
        hub.review_models.fast = vec![
            ReviewModelRef {
                provider_id: "codex".into(),
                model_id: "gpt-6-luna".into(),
            },
            ReviewModelRef {
                provider_id: "claude".into(),
                model_id: "haiku-5.5".into(),
            },
        ];
        hub.flow_providers = vec!["codex".into(), "claude".into()];

        let selected = eligible_review_models_with(&hub, ReviewModelTier::Fast, |command| {
            command == "claude" || command == "codex"
        })
        .unwrap();
        assert_eq!(
            selected,
            vec![
                FlowProvider {
                    provider_id: "claude".into(),
                    model_id: "haiku-5.5".into(),
                },
                FlowProvider {
                    provider_id: "codex".into(),
                    model_id: "gpt-6-luna".into(),
                },
            ]
        );

        hub.flow_providers = vec!["codex".into()];
        let selected = eligible_review_models_with(&hub, ReviewModelTier::Fast, |command| {
            command == "claude" || command == "codex"
        })
        .unwrap();
        assert_eq!(selected.len(), 1);
        assert_eq!(selected[0].provider_id, "codex");
        assert_eq!(selected[0].model_id, "gpt-6-luna");

        assert!(eligible_review_models_with(&hub, ReviewModelTier::Fast, |_| false).is_err());
    }

    #[test]
    fn review_flow_model_eligibility_preserves_exact_custom_selection() {
        let mut hub = catalog_hub();
        hub.providers
            .get_mut("codex")
            .unwrap()
            .models
            .push(AiModelConfig {
                id: "my-codex-model".into(),
                ..Default::default()
            });
        hub.review_models.fast = vec![ReviewModelRef {
            provider_id: "codex".into(),
            model_id: "my-codex-model".into(),
        }];
        hub.flow_providers = vec!["codex".into()];

        let selected =
            eligible_review_models_with(&hub, ReviewModelTier::Fast, |cmd| cmd == "codex").unwrap();
        assert_eq!(selected[0].model_id, "my-codex-model");

        hub.review_models.fast[0].model_id = "unconfigured-model".into();
        assert!(
            eligible_review_models_with(&hub, ReviewModelTier::Fast, |cmd| cmd == "codex").is_err()
        );
    }

    #[test]
    fn review_flow_model_eligibility_survives_provider_deletion() {
        let mut hub = catalog_hub();
        hub.flow_providers = vec!["codex".into()];
        crate::config::remove_ai_provider(&mut hub, "claude");
        crate::config::supplement_ai_hub(&mut hub);

        let pools = resolve_review_models_with(&hub, |command| command == "codex").unwrap();
        for (models, expected) in [
            (&pools.fast, "gpt-6-luna"),
            (&pools.standard, "gpt-6-sol"),
            (&pools.advanced, "gpt-6-astra"),
        ] {
            assert_eq!(models.len(), 1);
            assert_eq!(models[0].provider_id, "codex");
            assert_eq!(models[0].model_id, expected);
        }
    }

    #[test]
    fn review_flow_model_eligibility_survives_legacy_provider_tombstone() {
        let mut hub = catalog_hub();
        crate::config::remove_ai_provider(&mut hub, "claude");
        hub.flow_providers = vec!["codex".into()];
        let mut saved = serde_json::to_value(&hub).unwrap();
        saved.as_object_mut().unwrap().remove("review_models");
        let mut loaded: AiHubConfig = serde_json::from_value(saved).unwrap();
        crate::config::supplement_ai_hub(&mut loaded);

        let pools = resolve_review_models_with(&loaded, |command| command == "codex").unwrap();
        assert_eq!(pools.fast[0].model_id, "gpt-6-luna");
        assert_eq!(pools.standard[0].model_id, "gpt-6-sol");
        assert_eq!(pools.advanced[0].model_id, "gpt-6-astra");
        assert!(pools
            .fast
            .iter()
            .chain(&pools.standard)
            .chain(&pools.advanced)
            .all(|model| model.provider_id == "codex"));
    }

    #[test]
    fn review_flow_resolves_all_pools_before_triage() {
        let mut hub = catalog_hub();
        hub.flow_providers = vec!["codex".into()];
        hub.review_models.advanced = vec![ReviewModelRef {
            provider_id: "claude".into(),
            model_id: "opus-5.5".into(),
        }];

        assert!(resolve_review_models_with(&hub, |command| command == "codex").is_err());
    }
}
