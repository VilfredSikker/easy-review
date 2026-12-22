//! The arena use cases, run as actor effects over the actor's live runs.
//!
//! Each effect fetches the diff it needs through the ports and calls the
//! engine's arena functions. The runs' jobs go to the actor's sink, so every
//! reviewer and arbiter a run starts is a job the actor holds.

use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use er_core::arena::model::{ArenaRunKind, ArenaRunSummary, ArenaScope, ReviewerRef, RunStatus};
use er_core::tab_identity::{DiffMode, TabIdentity};
use er_core::workflow::WorkflowHolder;
use er_github::ports::Ports;
use er_store::kinds::workflow_record::ArenaWorkflow;
use er_store::Scope;

use crate::actor::WorkspaceDeps;
use crate::handle::WorkspaceError;
use crate::protocol::{ArenaCommand, ArenaContext, Reply};
use crate::review_flow::arena::{
    self, ArenaBatchStartParams, ArenaDiffPreview, ArenaProgressState, ArenaRunControls,
    ArenaRunInputs, ArenaRunSnapshot, SeededStartParams,
};
use crate::workspace::WorkspaceView;

fn failed(context: &str, error: impl std::fmt::Display) -> WorkspaceError {
    WorkspaceError::Failed(format!("{context}: {error:#}"))
}

struct ArenaDiff {
    raw: String,
    view_hash: String,
}

fn raw_diff(
    ports: &Ports,
    arena: &ArenaContext,
    scope: ArenaScope,
    files: Option<&[String]>,
) -> Result<ArenaDiff, WorkspaceError> {
    let mut tab = arena.tab.clone();
    tab.scope = arena::scope_git_mode(scope).to_string();
    let raw = crate::annotations::fetch_raw_with(ports, &tab)?;
    let view_hash = er_core::hash::compute_diff_hash(&raw);
    let raw = match files {
        Some(paths) if !paths.is_empty() => er_core::diff::filter_raw_diff_by_paths(&raw, paths),
        _ => raw,
    };
    Ok(ArenaDiff { raw, view_hash })
}

/// The bucket lease a standalone arena action holds until its last run
/// drains. Admission is probed first, so a flow that owns the bucket refuses
/// the start instead of making it wait.
fn standalone_workflow(er_dir: &str, raw_diff: &str) -> Result<ArenaWorkflow, WorkspaceError> {
    static SEQUENCE: AtomicU64 = AtomicU64::new(1);
    arena::check_bucket_admission(er_dir).map_err(|error| failed("admit the run", error))?;
    let scope = Scope::dir(er_dir).map_err(|error| failed("open the bucket", error))?;
    let label = format!("arena-{}", SEQUENCE.fetch_add(1, Ordering::Relaxed));
    let guard = er_store::layout::store()
        .lease(&scope, er_store::DEFAULT_LOCK_TIMEOUT, &label)
        .map_err(|error| failed("take the arena lease", error))?;
    let holder = guard.holder();
    Ok(ArenaWorkflow {
        scope,
        diff_hash: er_core::hash::compute_diff_hash(raw_diff),
        started_at: er_core::clock::now_rfc3339(),
        holder: WorkflowHolder {
            pid: holder.pid,
            label: holder.label.clone(),
        },
        guard: Arc::new(guard),
    })
}

// ADR 0046
fn review_md(ports: &Ports, arena: &ArenaContext, raw_diff: &str) -> Option<String> {
    let tab = &arena.tab;
    let id = TabIdentity {
        repo_root: &tab.repo_root,
        current_branch: &arena.branch_ref,
        base_branch: &tab.base_branch,
        mode: DiffMode::Branch,
        tour_is_pr: false,
        remote_repo: tab.remote_repo.as_deref(),
        pr_number: tab.pr_number,
        local_branch_view: tab.local_branch_view.as_deref(),
        pr_head_ref: tab.pr_head_ref.as_deref(),
        checkout_root: tab.checkout_root.as_deref(),
    };
    let source = crate::review_flow::driver::review_md_source(ports, &id);
    er_github::review_md::collect(&*ports.git, &*ports.github, &source, raw_diff)
}

fn inputs(ports: &Ports, arena: &ArenaContext, diff: ArenaDiff) -> ArenaRunInputs {
    ArenaRunInputs {
        repo_root: arena.tab.repo_root.clone(),
        er_dir: arena.tab.er_dir.clone(),
        branch_ref: arena.branch_ref.clone(),
        base_branch: arena.tab.base_branch.clone(),
        review_md: review_md(ports, arena, &diff.raw),
        raw_diff: diff.raw,
        view_diff_hash: diff.view_hash,
        reviewed_ref_note: None,
    }
}

fn bucket_for(
    controls: &ArenaRunControls,
    arena: &ArenaContext,
    run_id: &str,
) -> std::path::PathBuf {
    arena::bucket_for_run(controls, &arena.buckets, &arena.tab.er_dir, run_id)
}

pub struct Estimate<'a> {
    pub scope: ArenaScope,
    pub files: Option<&'a [String]>,
    pub reviewers: &'a [ReviewerRef],
    pub rounds: Option<u8>,
    pub arbiter: Option<&'a ReviewerRef>,
}

/// What one run would cost on the tab's diff. The diff is read through the
/// ports on the caller's thread, so a reader prices a run without waiting on
/// an actor's queue (ADR 0067).
pub fn estimate(
    ports: &Ports,
    arena: &ArenaContext,
    plan: &Estimate<'_>,
) -> Result<ArenaDiffPreview, WorkspaceError> {
    let raw = raw_diff(ports, arena, plan.scope, plan.files)?.raw;
    arena::build_arena_diff_preview(
        &arena.config,
        &raw,
        plan.reviewers,
        plan.rounds,
        plan.arbiter,
    )
    .map_err(|error| failed("estimate the run", error))
}

pub fn estimate_batch(
    ports: &Ports,
    arena: &ArenaContext,
    params: &ArenaBatchStartParams,
) -> Result<ArenaDiffPreview, WorkspaceError> {
    let raw = raw_diff(ports, arena, params.scope, params.files.as_deref())?.raw;
    let hub = &arena.config.ai_hub;
    let models: Vec<_> = params
        .groups
        .iter()
        .flat_map(|group| group.models.iter())
        .cloned()
        .collect();
    Ok(ArenaDiffPreview {
        diff_bytes: raw.len(),
        cost_usd: arena::estimate_batch_cost_usd(raw.len(), params, hub),
        latency_sec: arena::estimate_latency_sec(&models, params.rounds, hub),
        cost_limit_usd: arena::DEFAULT_COST_LIMIT_USD,
        max_rounds: arena::ARENA_ROUNDS_V1,
    })
}

pub(crate) fn is_flow_run(run: &er_core::arena::model::ArenaRun) -> bool {
    run.config.run_kind == ArenaRunKind::ReviewFlow
}

/// One run's snapshot for a reader: the record on disk with the live status
/// the view published. Reads the store and the published view only, so the
/// caller never waits on the actor (ADR 0067).
pub fn read_run(
    view: &WorkspaceView,
    arena: &ArenaContext,
    run_id: &str,
) -> Result<ArenaRunSnapshot, WorkspaceError> {
    let live = view.arena_run(run_id);
    let er_dir = arena::bucket_for_run_in(
        live.map(|run| run.er_dir.as_str()),
        &arena.buckets,
        &arena.tab.er_dir,
        run_id,
    );
    let status = live.map(|run| run.status.clone());
    arena::run_snapshot_with_status(&arena.config, status, &er_dir, run_id, is_flow_run)
        .map_err(|error| failed("read the run", error))
}

/// The active bucket's run summaries on the tab's branch, newest first.
pub fn read_runs(arena: &ArenaContext) -> Result<Vec<ArenaRunSummary>, WorkspaceError> {
    arena::list_summaries(Path::new(&arena.tab.er_dir), Some(&arena.branch_ref))
        .map_err(|error| failed("list the runs", error))
}

pub fn read_progress(view: &WorkspaceView, run_id: &str) -> ArenaProgressState {
    view.arena_run(run_id)
        .map(|run| run.progress.clone())
        .unwrap_or_default()
}

/// Runs one arena command. Called on an effect thread.
pub(crate) fn run(
    deps: &WorkspaceDeps,
    controls: &ArenaRunControls,
    command: ArenaCommand,
) -> Result<Reply, WorkspaceError> {
    match command {
        ArenaCommand::Estimate {
            arena,
            scope,
            files,
            reviewers,
            rounds,
            arbiter,
        } => estimate(
            deps.ports(),
            &arena,
            &Estimate {
                scope,
                files: files.as_deref(),
                reviewers: &reviewers,
                rounds,
                arbiter: arbiter.as_ref(),
            },
        )
        .map(Reply::ArenaEstimate),
        ArenaCommand::EstimateBatch { arena, params } => {
            estimate_batch(deps.ports(), &arena, &params).map(Reply::ArenaEstimate)
        }
        ArenaCommand::StartRun { arena, params } => {
            arena::check_bucket_admission(&arena.tab.er_dir)
                .map_err(|error| failed("admit the run", error))?;
            let diff = raw_diff(deps.ports(), &arena, params.scope, params.files.as_deref())?;
            let workflow = standalone_workflow(&arena.tab.er_dir, &diff.raw)?;
            let config = (*arena.config).clone();
            let run_id = arena::start_arena_run(
                controls,
                config,
                inputs(deps.ports(), &arena, diff),
                params,
                Some(workflow),
            )
            .map_err(|error| failed("start the arena run", error))?;
            Ok(Reply::ArenaStarted {
                run_ids: vec![run_id],
            })
        }
        ArenaCommand::StartBatch { arena, params } => {
            arena::check_bucket_admission(&arena.tab.er_dir)
                .map_err(|error| failed("admit the runs", error))?;
            let diff = raw_diff(deps.ports(), &arena, params.scope, params.files.as_deref())?;
            let workflow = standalone_workflow(&arena.tab.er_dir, &diff.raw)?;
            let config = (*arena.config).clone();
            let run_ids = arena::start_arena_batch(
                controls,
                config,
                inputs(deps.ports(), &arena, diff),
                params,
                Some(workflow),
            )
            .map_err(|error| failed("start the arena runs", error))?;
            Ok(Reply::ArenaStarted { run_ids })
        }
        ArenaCommand::ValidateFindings { arena } => {
            validate_findings(deps.ports(), controls, &arena)
        }
        ArenaCommand::AcceptFindings {
            arena,
            run_id,
            finding_ids,
        } => {
            let er_dir = bucket_for(controls, &arena, &run_id);
            let accepted = arena::accept_findings(&er_dir, &run_id, finding_ids, is_flow_run)
                .map_err(|error| failed("accept the findings", error))?;
            Ok(Reply::ArenaAccepted { accepted })
        }
        ArenaCommand::Delete { arena, run_id } => {
            if let Some(control) = controls.get(&run_id) {
                if !control.is_finished() {
                    return Err(WorkspaceError::Failed(format!(
                        "cannot delete active arena run {run_id}; cancel it first"
                    )));
                }
                controls.remove(&run_id);
            }
            let er_dir = bucket_for(controls, &arena, &run_id);
            arena::check_bucket_admission(&er_dir.to_string_lossy())
                .map_err(|error| failed("admit the delete", error))?;
            arena::delete_run_dir(&er_dir, &run_id)
                .map_err(|error| failed("delete the run", error))?;
            Ok(Reply::ArenaChanged { run_id })
        }
        ArenaCommand::Cancel { run_id } => {
            let Some(control) = controls.get(&run_id) else {
                return Err(WorkspaceError::Failed(format!(
                    "no active arena run {run_id}"
                )));
            };
            control.cancel();
            let paths = arena::ArenaPaths::for_run(Path::new(&control.er_dir), &run_id);
            if let Ok(mut run) = arena::load_run(&paths) {
                run.status = RunStatus::Cancelled;
                run.completed_at = Some(er_core::clock::now_rfc3339());
                let _ = arena::save_run(&paths, &run);
            }
            Ok(Reply::ArenaChanged { run_id })
        }
        ArenaCommand::Override {
            arena,
            run_id,
            finding_id,
            verdict,
            note,
        } => {
            let er_dir = bucket_for(controls, &arena, &run_id);
            arena::override_finding(&er_dir, &run_id, &finding_id, verdict, note)
                .map_err(|error| failed("override the finding", error))?;
            controls.notify_progress();
            Ok(Reply::ArenaChanged { run_id })
        }
    }
}

pub(crate) fn review_time_diff(
    er_dir: &str,
    review_hash: &str,
) -> Result<(String, String), WorkspaceError> {
    let stamped = er_store::kinds::prepared_inputs::diff_tmp_hash(er_dir)
        .ok_or_else(|| unavailable_review_diff("its hash marker is missing"))?;
    let raw = er_store::kinds::prepared_inputs::read_diff_tmp(er_dir)
        .map_err(|_| unavailable_review_diff("diff-tmp is missing"))?;
    if er_core::hash::compute_diff_hash(&raw) != stamped {
        return Err(unavailable_review_diff(
            "diff-tmp does not match its hash marker",
        ));
    }
    if !review_hash.is_empty() && review_hash != stamped {
        return Err(WorkspaceError::Failed(
            "cannot validate the findings: the diff they were made against was replaced since this review; run the review again"
                .to_string(),
        ));
    }
    Ok((raw, stamped))
}

fn unavailable_review_diff(why: &str) -> WorkspaceError {
    WorkspaceError::Failed(format!(
        "cannot validate the findings: the diff they were made against is unavailable ({why}); run the review again"
    ))
}

fn validate_findings(
    ports: &Ports,
    controls: &ArenaRunControls,
    arena: &ArenaContext,
) -> Result<Reply, WorkspaceError> {
    let er_dir = arena.tab.er_dir.clone();
    arena::check_bucket_admission(&er_dir).map_err(|error| failed("admit the run", error))?;
    let (raw, diff_hash) = review_time_diff(&er_dir, &arena.review_hash)?;
    let workflow = standalone_workflow(&er_dir, &raw)?;
    let review_md = review_md(ports, arena, &raw);
    let params = SeededStartParams {
        er_dir,
        branch_ref: arena.branch_ref.clone(),
        base_branch: arena.tab.base_branch.clone(),
        scope: ArenaScope::Branch,
        review_hash: diff_hash.clone(),
        view_diff_hash: None,
        diff_hash,
        raw_diff: raw,
        arbiter: None,
        include_general: false,
        source_lenses: None,
        lens_providers: std::collections::BTreeMap::new(),
        reviewed_ref_note: None,
        review_md,
        changes_only: None,
    };
    let run_id = arena::start_seeded_run(
        controls,
        (*arena.config).clone(),
        arena.tab.repo_root.clone(),
        params,
        Some(workflow),
    )
    .map_err(|error| failed("start the validation", error))?;
    Ok(Reply::ArenaValidating { run_id })
}

#[cfg(test)]
#[path = "arena_validate_tests.rs"]
mod validate_tests;
