use super::control::ArenaRunControls;
use super::model::{
    ArenaFinding, ArenaRun, ArenaRunKind, ArenaRunSummary, HumanOverride, RunStatus, Verdict,
};
use super::projections::{build_snapshot_with_panel, ArenaRunSnapshot, PanelSummary};
use anyhow::{bail, Context, Result};
use er_core::arena::accepted_rows::{accepted_finding_rows, mark_accepted};
use er_core::config::ErConfig;
use er_store::arena_runs::{list_run_ids, load_run, reviewed_diff, save_run, ArenaPaths};
use er_store::StoreError;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub fn check_bucket_admission(er_dir: &str) -> Result<()> {
    admission(er_dir, Duration::ZERO, "admission").map(drop)
}

const CLEAR_ADMISSION_WAIT: Duration = Duration::from_millis(200);

pub fn hold_bucket_admission(er_dir: &str) -> Result<er_store::LeaseGuard> {
    admission(er_dir, CLEAR_ADMISSION_WAIT, CLEAR_LABEL)
}

const CLEAR_LABEL: &str = "clear";

fn admission(er_dir: &str, wait: Duration, label: &str) -> Result<er_store::LeaseGuard> {
    let scope = er_store::Scope::dir(er_dir)?;
    match er_store::layout::store().lease(&scope, wait, label) {
        Ok(guard) => Ok(guard),
        Err(StoreError::LeaseHeld {
            holder: Some(holder),
            ..
        }) if holder.label == CLEAR_LABEL => {
            bail!("A clear is already using this review bucket")
        }
        Err(StoreError::LeaseHeld { .. } | StoreError::AlreadyLocked { .. }) => {
            bail!("A review flow is already using this review bucket")
        }
        Err(error) => Err(error.into()),
    }
}

pub fn bucket_for_run(
    controls: &ArenaRunControls,
    buckets: &[String],
    active: &str,
    run_id: &str,
) -> PathBuf {
    let live = controls.get(run_id);
    bucket_for_run_in(
        live.as_ref().map(|control| control.er_dir.as_str()),
        buckets,
        active,
        run_id,
    )
}

pub fn bucket_for_run_in(
    live: Option<&str>,
    buckets: &[String],
    active: &str,
    run_id: &str,
) -> PathBuf {
    if let Some(er_dir) = live {
        return PathBuf::from(er_dir);
    }
    buckets
        .iter()
        .find(|er| ArenaPaths::for_run(Path::new(er), run_id).root.is_dir())
        .map_or_else(|| PathBuf::from(active), PathBuf::from)
}

pub fn accept_findings(
    er_dir: &Path,
    run_id: &str,
    finding_ids: Option<Vec<String>>,
    is_flow_run: impl FnOnce(&ArenaRun) -> bool,
) -> Result<usize> {
    let er_path = er_dir.to_string_lossy().into_owned();
    check_bucket_admission(&er_path)?;
    let paths = ArenaPaths::for_run(er_dir, run_id);
    let mut run = load_run(&paths)?;
    if run.config.run_kind == ArenaRunKind::Seeded {
        bail!(
            "a seeded run's verdicts are applied from arbiter.json on load; \
             there is nothing to accept as a finding"
        );
    }
    if is_flow_run(&run) {
        bail!(
            "Review flow findings require guarded flow acceptance. \
             Open the current flow result or start a new Review."
        );
    }
    let ids: Vec<String> = match finding_ids {
        Some(ids) => ids,
        None => run
            .findings
            .iter()
            .map(|finding| finding.id.clone())
            .collect(),
    };
    let now = er_core::clock::now_rfc3339();
    let rows = accepted_finding_rows(&run, &ids, &now, &reviewed_diff(&paths, &run));
    if rows.is_empty() {
        return Ok(0);
    }
    let store = er_store::layout::store();
    let scope = er_store::Scope::dir(&er_path)?;
    let accepted = er_store::kinds::accepted_findings::record_accepted(&store, &scope, &rows)
        .context("record the accepted findings")?;
    mark_accepted(&mut run, &rows, &now);
    if let Err(error) = save_run(&paths, &run) {
        return match accepted.rollback(&store) {
            Ok(()) => Err(error).context(
                "accepted IDs could not be saved to the run; accepted-findings.json was rolled back",
            ),
            Err(rollback) => Err(error).context(format!(
                "accepted IDs could not be saved to the run; accepted-findings.json rollback failed: {rollback}"
            )),
        };
    }
    Ok(rows.len())
}

pub fn override_finding(
    er_dir: &Path,
    run_id: &str,
    finding_id: &str,
    verdict: Verdict,
    note: String,
) -> Result<ArenaFinding> {
    let paths = ArenaPaths::for_run(er_dir, run_id);
    let mut run = load_run(&paths)?;
    let finding = run
        .findings
        .iter_mut()
        .find(|finding| finding.id == finding_id)
        .ok_or_else(|| anyhow::anyhow!("finding not found"))?;
    finding.override_ = Some(HumanOverride {
        verdict: verdict.clone(),
        note,
        at: er_core::clock::now_rfc3339(),
    });
    finding.verdict = verdict;
    let updated = finding.clone();
    save_run(&paths, &run)?;
    Ok(updated)
}

pub fn list_summaries(er_dir: &Path, branch_ref: Option<&str>) -> Result<Vec<ArenaRunSummary>> {
    let mut out = Vec::new();
    for id in list_run_ids(er_dir)? {
        let paths = ArenaPaths::for_run(er_dir, &id);
        if let Ok(run) = load_run(&paths) {
            if branch_ref.is_some_and(|branch| run.branch_ref != branch) {
                continue;
            }
            out.push(run.summary());
        }
    }
    out.sort_by_key(|run| std::cmp::Reverse(run.created_at.clone()));
    Ok(out)
}

pub fn run_snapshot(
    config: &ErConfig,
    controls: &ArenaRunControls,
    er_dir: &Path,
    run_id: &str,
    is_flow_run: impl FnOnce(&ArenaRun) -> bool,
) -> Result<ArenaRunSnapshot> {
    let live = controls.get(run_id).map(|control| control.status());
    run_snapshot_with_status(config, live, er_dir, run_id, is_flow_run)
}

pub fn run_snapshot_with_status(
    config: &ErConfig,
    live: Option<RunStatus>,
    er_dir: &Path,
    run_id: &str,
    is_flow_run: impl FnOnce(&ArenaRun) -> bool,
) -> Result<ArenaRunSnapshot> {
    let paths = ArenaPaths::for_run(er_dir, run_id);
    let mut run = load_run(&paths)?;
    if is_flow_run(&run) {
        run.config.run_kind = ArenaRunKind::ReviewFlow;
    }
    if let Some(status) = live {
        run.status = status;
    }
    let panel = er_store::kinds::panel_run::load(
        &er_store::ArtifactStore::new(er_dir),
        &er_store::Scope::dir(er_dir)?,
    )
    .and_then(|record| PanelSummary::for_run(&record, &run.id));
    Ok(build_snapshot_with_panel(config, run, panel))
}
