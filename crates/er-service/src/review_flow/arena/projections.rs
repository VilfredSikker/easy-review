use super::model::{ArbiterView, ArenaRun};
pub use er_core::arena::projections::{
    arbiter_display_label, build_funnel, build_matrix, build_snapshot, ArenaRunSnapshot,
    PanelSummary,
};
use er_core::config::ErConfig;

pub fn build_arbiter_view(config: &ErConfig, run: &ArenaRun) -> Option<ArbiterView> {
    er_core::arena::projections::build_arbiter_view(&config.ai_hub, run)
}

pub fn build_snapshot_with_config(config: &ErConfig, run: ArenaRun) -> ArenaRunSnapshot {
    build_snapshot_with_panel(config, run, None)
}

pub fn build_snapshot_with_panel(
    config: &ErConfig,
    run: ArenaRun,
    panel: Option<PanelSummary>,
) -> ArenaRunSnapshot {
    er_core::arena::projections::build_snapshot_with_panel(&config.ai_hub, run, panel)
}
