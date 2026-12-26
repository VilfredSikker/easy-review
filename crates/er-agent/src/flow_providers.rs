use crate::env_path::command_on_path;
use er_core::config::{AiHubConfig, ReviewModelTier};
use er_core::flow_providers::{
    eligible_flow_providers_with, eligible_review_models_with, installed_providers_with,
    resolve_review_models_with, FlowProvider, ResolvedReviewModels,
};

pub fn installed_providers(hub: &AiHubConfig) -> Vec<String> {
    installed_providers_with(hub, command_on_path)
}

pub fn eligible_review_models(
    hub: &AiHubConfig,
    tier: ReviewModelTier,
) -> anyhow::Result<Vec<FlowProvider>> {
    eligible_review_models_with(hub, tier, command_on_path)
}

pub fn resolve_review_models(hub: &AiHubConfig) -> anyhow::Result<ResolvedReviewModels> {
    resolve_review_models_with(hub, command_on_path)
}

pub fn eligible_flow_providers(hub: &AiHubConfig) -> anyhow::Result<Vec<FlowProvider>> {
    eligible_flow_providers_with(hub, command_on_path)
}
