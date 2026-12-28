mod control;
pub(crate) mod jobs;
mod model;
mod orchestrator;
mod panel;
mod projections;
mod reviewers;
mod runs;
mod seeded;
mod supervisor_ctx;
#[cfg(test)]
mod worker_tests;

#[cfg(test)]
pub(crate) use jobs::ARENA_TEST_ENV_LOCK;

pub use control::{ArenaRunControl, ArenaRunControls, LiveElsewhere};
pub use er_core::arena::accepted_rows::{accepted_finding_rows, mark_accepted};
pub use er_core::arena::agents::{agent_meta, list_arena_agent_kinds, AgentMeta};
pub use er_core::arena::identity::finding_id;
pub use er_core::arena::progress::{ArenaNotify, ArenaProgress, ArenaProgressState, ProgressEvent};
pub use er_core::arena::provenance::{normalized_raisers_for, providers_for};
pub use er_core::arena::schema::{
    validate_round1_output, validate_round2_output, validate_round3_output, Round1Output,
    Round2Output, Round3Output,
};
pub use er_store::arena_runs::{delete_run_dir, list_run_ids, load_run, save_run, ArenaPaths};
pub use jobs::fake_arena_call_count;
pub use model::{ARENA_ARBITER_ROUND, *};
pub(crate) use orchestrator::{
    backfill_verdict_origins, save_unsaved_verdicts, verdict_origin_for_run,
};
pub use orchestrator::{
    build_arena_diff_preview, carry_arbiter_forward, cross_model_arbiter, cross_provider_arbiter,
    default_arbiter_from_hub, effective_arena_rounds, estimate_batch_cost_usd, estimate_cost_usd,
    estimate_latency_sec, min_survivors_required, reconcile_stale_runs,
    reconcile_stale_runs_excluding, resolve_arbiter, scope_git_mode, start_arena_batch,
    start_arena_run, start_review_flow_run, start_seeded_run, AgentGroupStart,
    ArenaBatchStartParams, ArenaDiffPreview, ArenaRunInputs, ArenaStartParams, CostLimitExceeded,
    SeededStartParams, ARENA_ROUNDS_V1, DEFAULT_COST_LIMIT_USD, MIN_QUORUM,
};
pub use projections::{
    arbiter_display_label, build_arbiter_view, build_funnel, build_matrix, build_snapshot,
    build_snapshot_with_config, build_snapshot_with_panel, ArenaRunSnapshot, PanelSummary,
};
pub use runs::{
    accept_findings, bucket_for_run, bucket_for_run_in, check_bucket_admission,
    hold_bucket_admission, list_summaries, override_finding, run_snapshot,
    run_snapshot_with_status,
};
