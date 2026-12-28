use er_core::config::{AiSelection, ErConfig};

const BYTES_PER_TOKEN: f32 = 4.0;

pub(crate) fn estimate_prompt_cost_usd(
    config: &ErConfig,
    selection: &AiSelection,
    prompt_bytes: usize,
) -> Option<f32> {
    let hub = &config.ai_hub;
    let provider_id = hub.resolve_provider_id(selection.provider_id.as_deref())?;
    let model_id = hub.resolve_model_id(&provider_id, selection.model_id.as_deref())?;
    let rate = hub
        .providers
        .get(&provider_id)?
        .models
        .iter()
        .find(|model| model.id == model_id)?
        .cost_per_1k_in?;
    Some(prompt_bytes as f32 / BYTES_PER_TOKEN / 1000.0 * rate)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(rate: Option<f32>) -> ErConfig {
        let mut config = ErConfig::default();
        let provider = serde_json::from_value(serde_json::json!({
            "command": "northwind-agent",
            "models": [{ "id": "ledger-1", "cost_per_1k_in": rate }],
        }))
        .unwrap();
        config
            .ai_hub
            .providers
            .insert("northwind".to_string(), provider);
        config
    }

    fn selection() -> AiSelection {
        AiSelection {
            provider_id: Some("northwind".to_string()),
            model_id: Some("ledger-1".to_string()),
            ..AiSelection::default()
        }
    }

    #[test]
    fn a_prompt_costs_a_token_per_four_bytes_at_the_model_rate() {
        let cost = estimate_prompt_cost_usd(&config(Some(0.5)), &selection(), 8_000).unwrap();
        assert!((cost - 1.0).abs() < f32::EPSILON, "{cost}");
    }

    #[test]
    fn a_model_without_a_rate_has_no_estimate() {
        assert_eq!(
            estimate_prompt_cost_usd(&config(None), &selection(), 8_000),
            None
        );
    }
}
