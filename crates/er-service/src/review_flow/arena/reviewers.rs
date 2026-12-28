use super::model::{Reviewer, ReviewerKind, ReviewerRef, ReviewerRunStatus};
use anyhow::{Context, Result};
use er_core::arena::agents::agent_meta;
use er_core::config::ErConfig;

pub(super) fn resolve_reviewers(config: &ErConfig, refs: &[ReviewerRef]) -> Result<Vec<Reviewer>> {
    let mut out = Vec::new();
    for (i, rf) in refs.iter().enumerate() {
        let provider = config
            .ai_hub
            .providers
            .get(&rf.provider_id)
            .with_context(|| format!("unknown provider {}", rf.provider_id))?;
        let model = provider
            .models
            .iter()
            .find(|m| m.id == rf.model_id)
            .with_context(|| format!("unknown model {}", rf.model_id))?;
        let agent_kind = rf.agent_kind.clone();
        let (kind, name, color, icon, tagline) = if let Some(ref ak) = agent_kind {
            let meta = agent_meta(ak).with_context(|| format!("unknown agent_kind {ak}"))?;
            let display = format!(
                "{} · {}",
                meta.label,
                model.label.as_deref().unwrap_or(&model.id)
            );
            (
                ReviewerKind::Agent,
                display,
                meta.color,
                meta.icon,
                meta.description,
            )
        } else {
            (
                ReviewerKind::Model,
                model.label.clone().unwrap_or_else(|| model.id.clone()),
                reviewer_color(i),
                "cube".to_string(),
                provider.display_name(&rf.provider_id),
            )
        };
        let id = if let Some(ref ak) = agent_kind {
            format!("{ak}::{}-{}", rf.provider_id, rf.model_id)
        } else {
            format!("{}-{}", rf.provider_id, rf.model_id)
        };
        out.push(Reviewer {
            id,
            name,
            kind,
            provider_id: rf.provider_id.clone(),
            model_id: rf.model_id.clone(),
            system_prompt: String::new(),
            color,
            icon,
            tagline,
            cost_per_1k_in: model.cost_per_1k_in.unwrap_or(0.015),
            cost_per_1k_out: model.cost_per_1k_out.unwrap_or(0.075),
            avg_latency_ms: model.avg_latency_ms.unwrap_or(12_000),
            status: ReviewerRunStatus::Ok,
            agent_kind,
        });
    }
    Ok(out)
}

fn reviewer_color(i: usize) -> String {
    const COLORS: &[&str] = &[
        "#ff7a2b", "#ff6b6b", "#7f87ff", "#4ec9a4", "#ffc457", "#5fd970",
    ];
    COLORS[i % COLORS.len()].to_string()
}
