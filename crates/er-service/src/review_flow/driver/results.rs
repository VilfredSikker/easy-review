use super::{ReviewFlowHost, ReviewFlows};
use crate::review_flow::arena::{
    accepted_finding_rows, load_run, mark_accepted, save_run, ArenaPaths, ArenaRun, ArenaRunKind,
    RunStatus, Verdict,
};
use anyhow::{bail, Context, Result};
use er_core::review_flow::{FlowState, ReviewFlow};
use er_core::task_target::BackgroundTaskTarget;
use er_store::arena_runs::reviewed_diff;
use er_store::kinds::accepted_findings::record_accepted;
use er_store::{ArtifactKey, ArtifactSnapshot, ArtifactStore, Loaded, RelPath, Scope};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

static ACCEPT_ARCHIVE_SEQUENCE: AtomicU64 = AtomicU64::new(1);

struct AcceptedOverlay {
    original: ArtifactSnapshot<er_core::arbiter::ArbiterReview>,
    replacement: er_core::arbiter::ArbiterReview,
}

impl AcceptedOverlay {
    fn prepare(
        store: &ArtifactStore,
        er_dir: &Path,
        run: &ArenaRun,
        selected: &[String],
    ) -> Result<Option<Self>> {
        let key = ArtifactKey::<er_core::arbiter::ArbiterReview>::new(Scope::dir(er_dir)?, ())?;
        let snapshot = match store
            .snapshot(&key)
            .context("inspect arbiter overlay before acceptance")?
        {
            Loaded::Absent => return Ok(None),
            Loaded::Found(stored) => stored.value,
            Loaded::Unreadable(reason) => {
                bail!("arbiter.json must be a regular readable file for acceptance: {reason:?}")
            }
        };
        let Loaded::Found(stored) = snapshot.parse() else {
            return Ok(None);
        };
        let mut overlay = stored.value;
        let same_diff = overlay.diff_hash == run.diff_hash;
        let replacements: std::collections::HashMap<_, _> = run
            .findings
            .iter()
            .filter(|finding| selected.contains(&finding.id))
            .map(|finding| {
                (
                    er_core::identity::finding_key(
                        &finding.file,
                        finding.line,
                        finding.hunk_index,
                        &finding.title,
                    ),
                    finding,
                )
            })
            .collect();
        crate::review_flow::arena::backfill_verdict_origins(er_dir, &mut overlay);
        let origin = crate::review_flow::arena::verdict_origin_for_run(run);
        let mut changed = false;
        for verdict in &mut overlay.verdicts {
            let Some(finding) = replacements.get(&verdict.id) else {
                continue;
            };
            let hides = matches!(
                verdict.verdict,
                er_core::arbiter::ArbiterRuling::Dropped | er_core::arbiter::ArbiterRuling::Merged
            );
            if !same_diff && !hides {
                continue;
            }
            *verdict = er_core::arbiter::ArbiterVerdict {
                id: verdict.id.clone(),
                file: finding.file.clone(),
                verdict: if finding.verdict == Verdict::Escalated {
                    er_core::arbiter::ArbiterRuling::Escalated
                } else {
                    er_core::arbiter::ArbiterRuling::Kept
                },
                confidence: Some(er_core::review::Confidence::from_score(finding.confidence)),
                merged_into: None,
                rationale: finding.rationale.clone(),
                raised_by: crate::review_flow::arena::normalized_raisers_for(
                    finding,
                    &run.reviewers,
                    run.config.agent_kind.as_deref(),
                ),
                providers: crate::review_flow::arena::providers_for(finding, &run.reviewers),
                origin: Some(origin.clone()),
            };
            changed = true;
        }
        if !changed {
            return Ok(None);
        }
        overlay.run_id.clear();
        if same_diff {
            overlay.created_at.clear();
        }
        Ok(Some(Self {
            original: snapshot,
            replacement: overlay,
        }))
    }

    fn write_replacement(
        &self,
        store: &ArtifactStore,
    ) -> Result<ArtifactSnapshot<er_core::arbiter::ArbiterReview>> {
        match store.write_typed_if_unchanged(&self.original, &self.replacement)? {
            Some(written) => Ok(written),
            None => bail!(
                "arbiter.json changed during acceptance; refusing to overwrite the newer file"
            ),
        }
    }

    fn restore_original(
        &self,
        store: &ArtifactStore,
        written: &ArtifactSnapshot<er_core::arbiter::ArbiterReview>,
    ) -> Result<()> {
        if store.restore_if_unchanged(&self.original, written)? {
            Ok(())
        } else {
            bail!("arbiter.json changed during acceptance; refusing to overwrite the newer file")
        }
    }

    fn archive(&self, store: &ArtifactStore, archive_dir: &RelPath) -> Result<()> {
        store
            .write_backup_to_dir(&self.original, archive_dir)
            .context("archive superseded arbiter verdicts")
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReviewFlowResults {
    pub er_dir: String,
    pub run_id: String,
    pub diff_hash: String,
    pub findings: Vec<ReviewFlowResultFinding>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReviewFlowResultFinding {
    pub id: String,
    pub file: String,
    pub line: Option<usize>,
    pub title: String,
    pub body: String,
    pub confidence: f32,
    pub raised_by: Vec<String>,
    pub verdict: Verdict,
    pub accepted: bool,
    pub selectable: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FlowAcceptance {
    pub accepted: usize,
    pub earlier_head: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EarlierDeepRun {
    pub er_dir: String,
    pub run_id: String,
    pub created_at: String,
    pub awaiting_accept: usize,
}

// ADR 0141
pub fn earlier_deep_runs(er_dir: &str) -> Vec<EarlierDeepRun> {
    er_store::kinds::workflow_record::run_targets(er_dir)
        .iter()
        .filter_map(|held| {
            let run = load_run(&ArenaPaths::for_run(Path::new(er_dir), &held.run_id)).ok()?;
            validate_flow_result_run(&run, &held.run_id).ok()?;
            let awaiting_accept = acceptable(&run).count();
            (awaiting_accept > 0).then(|| EarlierDeepRun {
                er_dir: er_dir.to_owned(),
                run_id: held.run_id.clone(),
                created_at: run.created_at,
                awaiting_accept,
            })
        })
        .collect()
}

fn acceptable(run: &ArenaRun) -> impl Iterator<Item = &er_core::arena::model::ArenaFinding> {
    run.findings.iter().filter(|finding| {
        matches!(finding.verdict, Verdict::Kept | Verdict::Escalated)
            && finding.accepted_at.is_none()
            && !run.accepted_finding_ids.contains(&finding.id)
    })
}

impl ReviewFlows {
    pub fn review_flow_results(&self, er_dir: &str, run_id: &str) -> Result<ReviewFlowResults> {
        flow_run_results(
            self.flows.get(er_dir),
            self.review_flow_run_target(er_dir, run_id),
            er_dir,
            run_id,
        )
    }

    pub fn accept_review_flow_findings(
        &mut self,
        host: &mut dyn ReviewFlowHost,
        er_dir: &str,
        run_id: &str,
        finding_ids: Vec<String>,
    ) -> Result<FlowAcceptance> {
        if finding_ids.is_empty() {
            bail!("Select at least one finding to accept");
        }
        let target = run_target(self.review_flow_run_target(er_dir, run_id), er_dir, run_id)?;
        with_bucket_lease(host, er_dir, |host| {
            self.accept_flow_findings_with_lease(host, er_dir, run_id, &target, finding_ids)
        })
    }

    // ADR 0035
    pub fn save_review_flow_verdicts(
        &mut self,
        host: &mut dyn ReviewFlowHost,
        er_dir: &str,
        run_id: &str,
    ) -> Result<()> {
        let saved = with_bucket_lease(host, er_dir, |_| {
            crate::review_flow::arena::save_unsaved_verdicts(er_dir, run_id)
        });
        if let Some(flow) = self
            .flows
            .get_mut(er_dir)
            .filter(|flow| flow.arena_run_id.as_deref() == Some(run_id))
        {
            let run = load_run(&ArenaPaths::for_run(Path::new(er_dir), run_id));
            if let Ok(run) = run {
                flow.verdicts_save_error = run.unsaved_verdicts.map(|unsaved| unsaved.error);
                self.bump_review_flow_revision();
            }
        }
        Self::rerecord_review_round(er_dir, &saved?);
        host.notify("Verdicts saved");
        Ok(())
    }

    fn accept_flow_findings_with_lease(
        &mut self,
        host: &mut dyn ReviewFlowHost,
        er_dir: &str,
        run_id: &str,
        target: &BackgroundTaskTarget,
        finding_ids: Vec<String>,
    ) -> Result<FlowAcceptance> {
        let current_diff = host.current_review_diff(target)?;
        if current_diff.trim().is_empty() {
            bail!("Nothing is left in this view's diff to accept into");
        }

        let paths = ArenaPaths::for_run(Path::new(er_dir), run_id);
        let mut run = load_run(&paths)?;
        validate_flow_result_run(&run, run_id)?;
        validate_run_target(&run, target, self.flows.get(er_dir))?;
        let earlier_head = er_core::hash::compute_diff_hash(&current_diff) != run.diff_hash;
        if run.status != RunStatus::Complete {
            bail!("Only completed review-flow results can be accepted");
        }
        let eligible: std::collections::HashSet<&str> = acceptable(&run)
            .map(|finding| finding.id.as_str())
            .collect();
        let mut unique = std::collections::HashSet::new();
        if finding_ids
            .iter()
            .any(|id| !unique.insert(id.as_str()) || !eligible.contains(id.as_str()))
        {
            bail!("Selection contains a missing, dropped, or already accepted finding");
        }

        let store = er_store::layout::store();
        let scope = Scope::dir(Path::new(er_dir))?;
        let overlay = AcceptedOverlay::prepare(&store, Path::new(er_dir), &run, &finding_ids)?;
        let sequence = ACCEPT_ARCHIVE_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let archive_key = format!("accept-{}-{sequence}", std::process::id());
        let archive_dir = RelPath::new(Path::new("flow-backups").join(&archive_key))?;
        if let Some(overlay) = &overlay {
            overlay.archive(&store, &archive_dir)?;
        }

        let now = er_core::clock::now_rfc3339();
        let rows = accepted_finding_rows(&run, &finding_ids, &now, &reviewed_diff(&paths, &run));
        if rows.is_empty() {
            bail!("Selection contains a missing, dropped, or already accepted finding");
        }
        let accepted =
            record_accepted(&store, &scope, &rows).context("record the accepted findings")?;
        mark_accepted(&mut run, &rows, &now);
        let written_overlay = match &overlay {
            Some(overlay) => match overlay.write_replacement(&store) {
                Ok(written) => Some(written),
                Err(error) => {
                    return match accepted.rollback(&store) {
                        Ok(()) => Err(error).context(
                            "arbiter.json could not be written; accepted-findings.json was rolled back",
                        ),
                        Err(rollback) => Err(error).context(format!(
                            "arbiter.json could not be written and the accepted-findings.json rollback failed: {rollback}"
                        )),
                    };
                }
            },
            None => None,
        };
        if let Err(error) = save_run(&paths, &run) {
            let artifact_rollback = accepted.rollback(&store);
            let overlay_rollback = match (&overlay, &written_overlay) {
                (Some(overlay), Some(written)) => overlay.restore_original(&store, written),
                _ => Ok(()),
            };
            return match (artifact_rollback, overlay_rollback) {
                (Ok(()), Ok(())) => Err(error).context(
                    "accepted IDs could not be saved to the run; acceptance sidecars were rolled back",
                ),
                (artifact, arbiter) => Err(error).context(format!(
                    "accepted IDs could not be saved to the run; rollback failed for accepted-findings.json {:?} or arbiter.json {:?}; recovery archive is {}",
                    artifact.err(), arbiter.err(), archive_dir.as_path().display()
                )),
            };
        }

        if let Some(flow) = self
            .flows
            .get_mut(er_dir)
            .filter(|flow| flow.arena_run_id.as_deref() == Some(run_id))
        {
            if let FlowState::Done {
                awaiting_accept, ..
            } = &mut flow.state
            {
                *awaiting_accept = acceptable(&run).count();
            }
        }
        Self::rerecord_review_round(er_dir, &run);
        self.bump_review_flow_revision();
        host.notify(&format!("Accepted {} finding(s) into Review", rows.len()));
        Ok(FlowAcceptance {
            accepted: rows.len(),
            earlier_head,
        })
    }
}

fn with_bucket_lease<T>(
    host: &mut dyn ReviewFlowHost,
    er_dir: &str,
    write: impl FnOnce(&mut dyn ReviewFlowHost) -> Result<T>,
) -> Result<T> {
    crate::review_flow::arena::check_bucket_admission(er_dir)?;
    host.recover_arena_bucket(er_dir)?;
    let lease = host.acquire_review_flow_lease(er_dir)?;
    let result = write(host);
    match (result, host.release_review_flow_lease(&lease)) {
        (Ok(written), Ok(())) => Ok(written),
        (Err(error), Ok(())) | (Ok(_), Err(error)) => Err(error),
        (Err(error), Err(release_error)) => Err(error.context(format!(
            "also failed to release the short-lived review bucket lease: {release_error}"
        ))),
    }
}

pub fn flow_run_results(
    flow: Option<&ReviewFlow>,
    target: Option<&BackgroundTaskTarget>,
    er_dir: &str,
    run_id: &str,
) -> Result<ReviewFlowResults> {
    let target = run_target(target, er_dir, run_id)?;
    let run = load_run(&ArenaPaths::for_run(Path::new(er_dir), run_id))?;
    validate_flow_result_run(&run, run_id)?;
    validate_run_target(&run, &target, flow)?;

    let findings = run
        .findings
        .iter()
        .filter(|finding| matches!(finding.verdict, Verdict::Kept | Verdict::Escalated))
        .map(|finding| {
            let accepted =
                finding.accepted_at.is_some() || run.accepted_finding_ids.contains(&finding.id);
            ReviewFlowResultFinding {
                id: finding.id.clone(),
                file: finding.file.clone(),
                line: finding.line,
                title: finding.title.clone(),
                body: finding.body.clone(),
                confidence: finding.confidence,
                raised_by: crate::review_flow::arena::normalized_raisers_for(
                    finding,
                    &run.reviewers,
                    run.config.agent_kind.as_deref(),
                ),
                verdict: finding.verdict.clone(),
                accepted,
                selectable: !accepted
                    && matches!(finding.verdict, Verdict::Kept | Verdict::Escalated),
            }
        })
        .collect();

    Ok(ReviewFlowResults {
        er_dir: target.er_dir,
        run_id: run.id,
        diff_hash: run.diff_hash,
        findings,
    })
}

// ADR 0141
pub fn run_target(
    published: Option<&BackgroundTaskTarget>,
    er_dir: &str,
    run_id: &str,
) -> Result<BackgroundTaskTarget> {
    let target = published
        .cloned()
        .or_else(|| {
            er_store::kinds::workflow_record::run_targets(er_dir)
                .iter()
                .find(|held| held.run_id == run_id)
                .map(|held| held.target_in(er_dir))
        })
        .context("Unknown or stale review-flow run")?;
    if target.er_dir != er_dir {
        bail!("Review-flow run bucket does not match");
    }
    Ok(target)
}

fn validate_flow_result_run(run: &ArenaRun, run_id: &str) -> Result<()> {
    if run.id != run_id {
        bail!("Arena run identity does not match the requested flow run");
    }
    if run.config.run_kind == ArenaRunKind::Seeded {
        bail!("Seeded validation results are not review-flow results");
    }
    if run.status != RunStatus::Complete {
        bail!("Review-flow results are available after the run completes");
    }
    Ok(())
}

fn validate_run_target(
    run: &ArenaRun,
    target: &BackgroundTaskTarget,
    flow: Option<&ReviewFlow>,
) -> Result<()> {
    let flow = flow.filter(|flow| flow.arena_run_id.as_deref() == Some(run.id.as_str()));
    if flow.is_some_and(|flow| run.diff_hash != flow.diff_hash)
        || run.scope != arena_scope(&target.scope)?
        || run.branch_ref != target.branch_label
        || run.base_branch != target.base_branch
    {
        bail!("Review-flow run no longer matches its captured target");
    }
    Ok(())
}

fn arena_scope(scope: &str) -> Result<crate::review_flow::arena::ArenaScope> {
    match scope {
        "branch" => Ok(crate::review_flow::arena::ArenaScope::Branch),
        "staged" => Ok(crate::review_flow::arena::ArenaScope::Staged),
        "unstaged" => Ok(crate::review_flow::arena::ArenaScope::Unstaged),
        _ => bail!("Unsupported review-flow result scope"),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn overlay_rollback_preserves_intervening_external_edits() {
        let dir = tempfile::tempdir().unwrap();
        er_store::root::with_test_storage_root(dir.path(), || {
            let store = er_store::layout::store();
            let key = ArtifactKey::<er_core::arbiter::ArbiterReview>::new(
                Scope::dir(dir.path()).unwrap(),
                (),
            )
            .unwrap();
            let path = store.path(&key);
            std::fs::write(&path, b"original overlay").unwrap();
            let original = match store.snapshot(&key).unwrap() {
                Loaded::Found(stored) => stored.value,
                _ => panic!("expected a readable snapshot"),
            };
            std::fs::write(&path, b"our committed overlay").unwrap();
            let committed = match store.snapshot(&key).unwrap() {
                Loaded::Found(stored) => stored.value,
                _ => panic!("expected a readable snapshot"),
            };

            std::fs::write(&path, b"external replacement").unwrap();
            assert!(!store.restore_if_unchanged(&original, &committed).unwrap());
            assert_eq!(std::fs::read(&path).unwrap(), b"external replacement");
        });
    }

    #[test]
    fn an_overlay_replacement_refuses_a_file_changed_behind_it() {
        let dir = tempfile::tempdir().unwrap();
        er_store::root::with_test_storage_root(dir.path(), || {
            let store = er_store::layout::store();
            let key = ArtifactKey::<er_core::arbiter::ArbiterReview>::new(
                Scope::dir(dir.path()).unwrap(),
                (),
            )
            .unwrap();
            let original: er_core::arbiter::ArbiterReview = serde_json::from_value(json!({
                "version": 1, "diff_hash": "hash",
                "verdicts": [{"id": "kept", "verdict": "dropped"}]
            }))
            .unwrap();
            store.write(&key, &original).unwrap();
            let snapshot = match store.snapshot(&key).unwrap() {
                Loaded::Found(stored) => stored.value,
                _ => panic!("expected a readable snapshot"),
            };
            let replacement: er_core::arbiter::ArbiterReview = serde_json::from_value(json!({
                "version": 1, "diff_hash": "hash",
                "verdicts": [{"id": "kept", "verdict": "kept"}]
            }))
            .unwrap();
            let overlay = AcceptedOverlay {
                original: snapshot,
                replacement,
            };

            let external: er_core::arbiter::ArbiterReview = serde_json::from_value(json!({
                "version": 1, "diff_hash": "hash", "verdicts": []
            }))
            .unwrap();
            store.write(&key, &external).unwrap();

            let error = overlay.write_replacement(&store).unwrap_err();
            assert!(
                error.to_string().contains("changed during acceptance"),
                "{error}"
            );
            match store.read(&key).unwrap() {
                Loaded::Found(stored) => assert!(stored.value.verdicts.is_empty()),
                _ => panic!("the external write survives"),
            }
        });
    }

    #[cfg(unix)]
    #[test]
    fn overlay_replacement_refuses_symlinks() {
        let dir = tempfile::tempdir().unwrap();
        er_store::root::with_test_storage_root(dir.path(), || {
            let target = dir.path().join("external.json");
            std::fs::write(&target, b"original").unwrap();
            let path = dir.path().join("arbiter.json");
            std::os::unix::fs::symlink(&target, &path).unwrap();
            let store = er_store::layout::store();
            let key = ArtifactKey::<er_core::arbiter::ArbiterReview>::new(
                Scope::dir(dir.path()).unwrap(),
                (),
            )
            .unwrap();
            assert!(store.snapshot(&key).is_err());
            assert_eq!(std::fs::read(&target).unwrap(), b"original");
        });
    }
}
