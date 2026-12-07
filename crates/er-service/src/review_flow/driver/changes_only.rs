use std::collections::BTreeSet;
use std::path::Path;

use anyhow::{anyhow, Result};
use er_agent::prompts::{ChangesOnlyPrior, PriorFinding};
use er_core::change_facts::OwnedRepoRules;
use er_core::dispositions::{DispositionKind, FindingDispositions};
use er_core::review_flow::{FlowEvent, FlowState, ReviewFlow};
use er_core::workflow::WorkflowHolder;

use super::rounds::ChangesOnlyPlan;
use super::{flow_notification_message, progress, ReviewFlowContext, ReviewFlowHost, ReviewFlows};

#[derive(Debug, Clone)]
pub(super) struct ChangesOnlyRun {
    pub(super) paths: Vec<String>,
    pub(super) finder_hash: String,
    pub(super) prior_hash: String,
    open: Vec<(String, PriorFinding)>,
    dismissed: Vec<PriorFinding>,
}

impl ChangesOnlyRun {
    pub(super) fn prior_for(&self, lens: &str) -> ChangesOnlyPrior {
        ChangesOnlyPrior {
            open: self
                .open
                .iter()
                .filter(|(raised_by, _)| raised_by == lens)
                .map(|(_, row)| row.clone())
                .collect(),
            dismissed: self.dismissed.clone(),
        }
    }

    pub(super) fn verdicts(&self) -> crate::review_flow::arena::ChangesOnlyVerdicts {
        crate::review_flow::arena::ChangesOnlyVerdicts {
            scope_paths: self.paths.clone(),
            prior_hash: self.prior_hash.clone(),
        }
    }
}

fn prior_findings(
    er_dir: &str,
    prior_hash: &str,
    paths: &[String],
) -> (Vec<(String, PriorFinding)>, Vec<PriorFinding>) {
    let in_scope = |file: &str| paths.iter().any(|path| path == file);
    let state = er_store::kinds::loader::load_ai_state(er_dir, prior_hash, None);
    let mut open = Vec::new();
    for (file, review) in state.review.iter().flat_map(|review| &review.files) {
        if !in_scope(file) {
            continue;
        }
        for row in review.findings.iter().filter(|row| row.is_active()) {
            let lens = if row.lens.is_empty() {
                "general"
            } else {
                row.lens.as_str()
            };
            open.push((
                lens.to_string(),
                PriorFinding {
                    file: file.clone(),
                    title: row.title.clone(),
                },
            ));
        }
    }
    open.sort_by(|a, b| (&a.1.file, &a.1.title).cmp(&(&b.1.file, &b.1.title)));
    open.dedup();
    let dismissed: BTreeSet<(String, String)> =
        er_store::layout::read_found::<FindingDispositions>(er_dir, ())
            .map(|held| held.dispositions)
            .unwrap_or_default()
            .into_iter()
            .filter(|record| record.kind != DispositionKind::Fixed && in_scope(&record.file))
            .map(|record| (record.file, record.title))
            .collect();
    let dismissed = dismissed
        .into_iter()
        .map(|(file, title)| PriorFinding { file, title })
        .collect();
    (open, dismissed)
}

impl ReviewFlows {
    // ADR 0107
    #[expect(
        clippy::too_many_arguments,
        reason = "the start's captured inputs are handed over whole"
    )]
    pub(super) fn start_changes_only(
        &mut self,
        host: &mut dyn ReviewFlowHost,
        mut context: ReviewFlowContext,
        plan: ChangesOnlyPlan,
        diff_hash: &str,
        holder: WorkflowHolder,
        rules: &OwnedRepoRules,
        review_md: Option<&str>,
    ) -> Result<()> {
        let er_dir = context.target.er_dir.clone();
        let prepared = (|| -> Result<ChangesOnlyRun> {
            let filtered = er_core::diff::filter_raw_diff_by_paths(&context.raw_diff, &plan.paths);
            let finder_hash = er_store::kinds::prepared_inputs::ensure_review_inputs(
                &er_dir,
                &filtered,
                rules.as_rules(),
                review_md,
            )
            .map_err(|error| anyhow!("failed to prepare review inputs: {error}"))?;
            crate::runs::write_bucket_scratch(
                &er_dir,
                "review-files.txt",
                &format!("{}\n", plan.paths.join("\n")),
            )?;
            crate::runs::bucket_dir(&er_dir, Some(Path::new("scoped/experts")))?;
            let (open, dismissed) = prior_findings(&er_dir, &plan.prior_hash, &plan.paths);
            Self::create_workflow_record(&er_dir, None, diff_hash, &[], None, holder)?;
            Ok(ChangesOnlyRun {
                paths: plan.paths.clone(),
                finder_hash,
                prior_hash: plan.prior_hash.clone(),
                open,
                dismissed,
            })
        })()
        .and_then(|run| {
            Self::plan_finders(&mut context, plan.depth, &plan.lenses)?;
            Ok(run)
        });
        let run = match prepared {
            Ok(run) => run,
            Err(error) => {
                Self::abandon_review_round(&er_dir, context.round.as_ref());
                let _ = host.release_review_flow_lease(&context.lease);
                return Err(error);
            }
        };
        context.changes_only = Some(run);

        let mut flow = ReviewFlow::new(diff_hash.to_owned());
        flow.state = FlowState::Triaging;
        flow.apply(FlowEvent::TriageSucceeded {
            plan: Some((plan.depth, plan.lenses.clone())),
        });
        progress::append_planned_tasks(&context, &mut flow, plan.depth);
        if let Err(error) = Self::enqueue_finders(host, &mut context, &mut flow) {
            flow.apply(FlowEvent::DriverFailed {
                reason: error.to_string(),
            });
        }
        let notice = flow_notification_message(&flow, &context.target, false);
        let running = flow.is_running();
        self.flows.insert(er_dir.clone(), flow);
        self.contexts.insert(er_dir.clone(), context);
        if let Some(flow) = self.flows.get(&er_dir) {
            Self::sync_workflow_record(&er_dir, flow);
        }
        host.notify(&format!(
            "{notice} Changes only: {} file(s) moved since the last review round.",
            plan.paths.len()
        ));
        self.bump_review_flow_revision();
        if !running {
            self.advance_review_flow(host, &er_dir);
        }
        Ok(())
    }
}
