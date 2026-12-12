use super::progress;
use super::{ReviewFlowHost, ReviewFlows};
use anyhow::{bail, Context, Result};
use er_agent::flow_providers::resolve_review_models;
use er_core::review_flow::{FlowDepth, FlowEvent, FlowState, FlowTaskStage};

impl ReviewFlows {
    pub fn run_review_flow_standard(
        &mut self,
        host: &mut dyn ReviewFlowHost,
        er_dir: &str,
    ) -> Result<()> {
        let Some(flow) = self.flows.get(er_dir) else {
            bail!("no review flow exists for this bucket");
        };
        if flow.state != FlowState::AwaitingConfirmation || flow.depth != Some(FlowDepth::Deep) {
            bail!("Deep review is not awaiting confirmation");
        }
        let mut context = self
            .contexts
            .remove(er_dir)
            .context("Deep review execution context is missing")?;
        let Some(mut flow) = self.flows.remove(er_dir) else {
            self.contexts.insert(er_dir.to_owned(), context);
            bail!("no review flow exists for this bucket");
        };

        let lenses = flow.lenses.clone();
        let planned = (|| -> Result<()> {
            if context.target.er_dir != er_dir {
                bail!("review bucket no longer matches its captured target");
            }
            let current_model_pools = resolve_review_models(&host.config().ai_hub)
                .context("could not recheck review model groups")?;
            if current_model_pools != context.model_pools {
                bail!("review model groups changed; start a new review flow");
            }
            let persisted_hash = er_store::kinds::prepared_inputs::diff_tmp_hash(er_dir)
                .context("prepared review diff is missing")?;
            if persisted_hash != flow.diff_hash
                || er_core::hash::compute_diff_hash(&context.raw_diff) != flow.diff_hash
            {
                bail!("prepared review diff changed; start a new review flow");
            }
            Self::plan_finders(&mut context, FlowDepth::Standard, &lenses)
        })();

        let result = match planned {
            Ok(()) => {
                flow.tasks
                    .retain(|task| task.stage == FlowTaskStage::Triage);
                progress::append_planned_tasks(&context, &mut flow, FlowDepth::Standard);
                host.apply_flow_event_notifying(
                    &mut flow,
                    &context.target,
                    er_dir,
                    context.draining,
                    FlowEvent::StandardChosen,
                );
                if flow.state == FlowState::Finding {
                    Self::enqueue_finders(host, &mut context, &mut flow)
                } else {
                    Err(anyhow::anyhow!("review flow could not start its finders"))
                }
            }
            Err(error) => Err(error),
        };
        if let Err(error) = &result {
            host.apply_flow_event_notifying(
                &mut flow,
                &context.target,
                er_dir,
                context.draining,
                FlowEvent::DriverFailed {
                    reason: error.to_string(),
                },
            );
            progress::fail_waiting_tasks(&mut flow, &error.to_string());
        }
        self.flows.insert(er_dir.to_owned(), flow);
        self.contexts.insert(er_dir.to_owned(), context);
        if let Some(flow) = self.flows.get(er_dir) {
            Self::sync_workflow_record(er_dir, flow);
        }
        self.bump_review_flow_revision();
        result
    }
}
