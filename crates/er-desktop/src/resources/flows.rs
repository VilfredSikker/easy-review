//! The review flows on `er_send` and `er_fetch`. A control names the tab
//! the page painted and the bucket it painted for it; `flow_service`
//! resolves the tab in the registry and builds the context from its content,
//! with no App. `jobs` carries every started actor's flows, so the page
//! reads a flow from there and a flow's run on each fetch.

use serde::Serialize;

use er_protocol::{
    Ack, ArenaRun, Command, ErError, ErErrorKind, Resource, ResourceChanged, ResourceKey,
    ResourceVersion, ReviewFlowAction, ReviewFlowJob,
};

use super::tabs::Routed;
use crate::flow_service::{self, Control};
use crate::state::DesktopState;

/// The review flows' rows, each as the snapshot the flag-off page reads.
pub fn live_flows(flows: &[er_service::LiveReviewFlow]) -> Vec<ReviewFlowJob> {
    flows
        .iter()
        .filter_map(|live| {
            let snapshot = ReviewFlowSnapshot::from_flow(&live.flow, live.draining);
            let json = serde_json::to_string(&snapshot).ok()?;
            Some(ReviewFlowJob {
                er_dir: live.er_dir.clone(),
                json,
            })
        })
        .collect()
}

/// A flow's run, read from the bucket it captured on the actor that runs
/// the flow, else on `wire`'s.
pub fn run(
    desktop: &DesktopState,
    wire: er_protocol::TabKey,
    er_dir: &str,
    run_id: &str,
) -> Result<(u64, Resource), ErError> {
    let tab = flow_service::entry(desktop, Some(wire))?;
    let snapshot = flow_service::get_run(desktop, &tab, er_dir, run_id)?;
    let json = serde_json::to_string(&snapshot).map_err(|error| ErError {
        kind: ErErrorKind::Internal,
        message: format!("write the run as JSON: {error}"),
    })?;
    Ok((0, Resource::ReviewFlowRun(ArenaRun { json })))
}

/// Applies `command` when it is a review-flow command. The `Ack` names
/// `jobs`, which holds the flows, and the tab's `annotations(tab)`, which
/// an acceptance moves.
pub fn apply(desktop: &DesktopState, command: Command) -> Routed {
    let Command::ReviewFlow {
        tab,
        er_dir,
        action,
    } = command
    else {
        return Routed::Other(command);
    };
    let control = match step(action) {
        Step::Accept {
            run_id,
            finding_ids,
        } => {
            let accepted = flow_service::entry(desktop, Some(tab)).and_then(|entry| {
                flow_service::accept(desktop, &entry, er_dir, run_id, finding_ids)
            });
            return Routed::Applied(
                accepted.map(|accepted| ack(desktop, tab, Some(accepted.to_string()))),
            );
        }
        Step::Control(control) => control,
    };
    let applied = crate::arena_service::tab(desktop, Some(tab))
        .and_then(|named| flow_service::run(desktop, &named, er_dir, control));
    Routed::Applied(applied.map(|()| ack(desktop, tab, None)))
}

/// What an action asks of `flow_service`: a control, or an acceptance,
/// which carries the run and the findings it takes.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Step {
    Control(Control),
    Accept {
        run_id: String,
        finding_ids: Vec<String>,
    },
}

pub(crate) fn step(action: ReviewFlowAction) -> Step {
    let control = match action {
        ReviewFlowAction::AcceptFindings {
            run_id,
            finding_ids,
        } => {
            return Step::Accept {
                run_id,
                finding_ids,
            }
        }
        ReviewFlowAction::Start { scope } => Control::Start(scope),
        ReviewFlowAction::Confirm => Control::Confirm,
        ReviewFlowAction::Decline => Control::Decline,
        ReviewFlowAction::Rerun => Control::Rerun,
        ReviewFlowAction::Cancel => Control::Cancel,
        ReviewFlowAction::RunStandard => Control::RunStandard,
    };
    Step::Control(control)
}

fn ack(desktop: &DesktopState, wire: er_protocol::TabKey, created: Option<String>) -> Ack {
    let annotations = flow_service::entry(desktop, Some(wire))
        .ok()
        .and_then(|entry| desktop.service.tab_content(entry.key, &entry.descriptor))
        .map_or(0, |content| er_service::annotations_version(&content));
    Ack {
        changed: vec![
            ResourceChanged {
                key: ResourceKey::Jobs,
                version: ResourceVersion(super::jobs::version(desktop)),
            },
            ResourceChanged {
                key: ResourceKey::Annotations { tab: wire },
                version: ResourceVersion(annotations),
            },
        ],
        created,
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct ReviewFlowSnapshot {
    pub state: String,
    pub tasks: Vec<er_service::front_end::ai::review_flow::FlowTaskProgress>,
    pub depth: Option<String>,
    pub diff_hash: String,
    pub lenses: Vec<String>,
    pub pending_finders: Vec<String>,
    pub failed_finders: Vec<FailedReviewFlowFinderSnapshot>,
    pub arena_run_id: Option<String>,
    /// Providers with successful finder output for this flow.
    pub successful_finder_providers: Vec<String>,
    /// Provider that successfully completed arbitration, if any.
    pub successful_arbiter_provider: Option<String>,
    /// Sorted unique providers that actually completed finder or arbiter work.
    pub providers_used: Vec<String>,
    pub estimated_cost: Option<f64>,
    pub estimated_latency_seconds: Option<f64>,
    pub kept: usize,
    pub dropped: usize,
    pub awaiting_accept: usize,
    pub reason: Option<String>,
    pub draining: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct FailedReviewFlowFinderSnapshot {
    pub lens: String,
    pub reason: String,
}

impl ReviewFlowSnapshot {
    pub(crate) fn from_flow(
        flow: &er_service::front_end::ai::review_flow::ReviewFlow,
        draining: bool,
    ) -> Self {
        use er_service::front_end::ai::review_flow::{FlowDepth, FlowState};

        let (state, kept, dropped, awaiting_accept, reason) = match &flow.state {
            FlowState::Triaging => ("triaging", 0, 0, 0, None),
            FlowState::Skipped => ("skipped", 0, 0, 0, None),
            FlowState::AwaitingConfirmation => ("awaiting_confirmation", 0, 0, 0, None),
            FlowState::Finding => ("finding", 0, 0, 0, None),
            FlowState::Verifying => ("verifying", 0, 0, 0, None),
            FlowState::Done {
                kept,
                dropped,
                awaiting_accept,
            } => ("done", *kept, *dropped, *awaiting_accept, None),
            FlowState::Failed { reason } => ("failed", 0, 0, 0, Some(reason.clone())),
            FlowState::Cancelled => ("cancelled", 0, 0, 0, None),
            FlowState::Interrupted { unfinished } => (
                "interrupted",
                0,
                0,
                0,
                Some(format!("{unfinished} unfinished stage(s) can be re-run")),
            ),
        };

        Self {
            state: state.to_string(),
            tasks: flow.tasks.clone(),
            depth: flow.depth.map(|depth| {
                match depth {
                    FlowDepth::Quick => "quick",
                    FlowDepth::Standard => "standard",
                    FlowDepth::Deep => "deep",
                }
                .to_string()
            }),
            diff_hash: flow.diff_hash.clone(),
            lenses: flow.lenses.clone(),
            pending_finders: flow.pending_finders.clone(),
            failed_finders: flow
                .failed_finders
                .iter()
                .map(|(lens, reason)| FailedReviewFlowFinderSnapshot {
                    lens: lens.clone(),
                    reason: reason.clone(),
                })
                .collect(),
            arena_run_id: flow.arena_run_id.clone(),
            successful_finder_providers: flow.successful_finder_providers.clone(),
            successful_arbiter_provider: flow.successful_arbiter_provider.clone(),
            providers_used: flow.providers_used.clone(),
            estimated_cost: flow.estimated_cost,
            estimated_latency_seconds: flow.estimated_latency_seconds,
            kept,
            dropped,
            awaiting_accept,
            reason,
            draining,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn review_flow_snapshot_keeps_captured_task_identity_and_wire_status() {
        use er_engine::ai::review_flow::{
            FlowState, FlowTaskProgress, FlowTaskStage, FlowTaskStatus, ReviewFlow,
        };

        let mut flow = ReviewFlow::new("captured-hash");
        flow.state = FlowState::Failed {
            reason: "provider failed".into(),
        };
        flow.tasks.push(FlowTaskProgress {
            id: "finder:security".into(),
            stage: FlowTaskStage::Finding,
            lens: Some("security".into()),
            label: "Security review".into(),
            purpose: "Check permissions and sensitive data".into(),
            provider_id: "captured-provider".into(),
            provider_label: "Captured provider".into(),
            model_id: "captured-model".into(),
            model_label: "Captured model".into(),
            status: FlowTaskStatus::Failed,
            error: Some("provider failed".into()),
            background_task_id: Some("exact-background-task".into()),
            round: None,
            total_rounds: None,
        });
        let snapshot = ReviewFlowSnapshot::from_flow(&flow, false);
        let wire = serde_json::to_value(snapshot).unwrap();
        assert_eq!(wire["tasks"][0]["provider_id"], "captured-provider");
        assert_eq!(wire["tasks"][0]["model_id"], "captured-model");
        assert_eq!(wire["tasks"][0]["stage"], "finding");
        assert_eq!(wire["tasks"][0]["status"], "failed");
        assert_eq!(wire["tasks"][0]["error"], "provider failed");
        assert_eq!(
            wire["tasks"][0]["background_task_id"],
            "exact-background-task"
        );
    }
}
