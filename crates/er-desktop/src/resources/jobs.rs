//! `jobs`: the work in flight the page shows while it runs. Its parts are
//! the ask-AI replies being written, which er-service's `AiReplyJobs` holds
//! and counts;
//! the arena runs, review flows and background tasks, which er-service's
//! job-rows builder reads from the published views and the task host; the
//! sidebar triage requests, which the task host's clock counts; and whether a
//! PR-list refresh runs, which its clock counts. A task's output lines
//! stay out: `task_log` reads them, so a line moves no version.

use er_protocol::{AiReplyJob, ArenaRunJob, Jobs, Resource, ReviewFlowJob};
use er_service::{job_rows, JobRows};
use serde::Serialize;

use crate::state::DesktopState;

/// `jobs` at the count of its writes. The live parts are read once, so the
/// version names what the answer carries; a reply written during the read
/// is pushed again under a newer version.
pub fn jobs(desktop: &DesktopState) -> (u64, Resource) {
    // Before the rows, so a row change during the read moves the version
    // past what this answer carries.
    let tasks_revision = desktop.service.tasks().clock.revision();
    let JobRows {
        tasks,
        arena_runs,
        review_flows,
    } = rows(desktop);
    let review_flows = live_flows(&review_flows);
    let version = counted(desktop, tasks_revision, &arena_runs, &review_flows);
    let mut ai_replies: Vec<AiReplyJob> = desktop
        .pending_ai_replies
        .replies()
        .lock()
        .map(|replies| {
            replies
                .iter()
                .map(|(target, reply)| AiReplyJob {
                    target: target.clone(),
                    ai_action: reply.ai_action.map(str::to_string),
                    started_at_ms: reply.started_at_ms,
                })
                .collect()
        })
        .unwrap_or_default();
    ai_replies.sort_by(|a, b| a.target.cmp(&b.target));
    let mut triage: Vec<String> = desktop
        .auto_triage_in_flight
        .lock()
        .map(|queue| queue.iter().cloned().collect())
        .unwrap_or_default();
    triage.sort();
    let jobs = Jobs {
        ai_replies,
        arena_runs,
        review_flows,
        tasks,
        triage,
        pr_list_refresh: desktop.app_owner.pr_list_running(),
    };
    (version, Resource::Jobs(jobs))
}

/// The version `jobs` answers at now. A live part that moved since the last
/// read moves it, so a progress tick is pushed and a diff publish is not.
pub fn version(desktop: &DesktopState) -> u64 {
    let tasks_revision = desktop.service.tasks().clock.revision();
    let rows = rows(desktop);
    counted(
        desktop,
        tasks_revision,
        &rows.arena_runs,
        &live_flows(&rows.review_flows),
    )
}

fn rows(desktop: &DesktopState) -> JobRows {
    job_rows(&desktop.service.published_views(), desktop.service.tasks())
}

/// The replies' writes plus the times the live runs or flows differed from
/// the last ones seen. Every read of the version counts here, so a fetch and
/// the relay never disagree.
fn counted(
    desktop: &DesktopState,
    tasks_revision: u64,
    arena_runs: &[ArenaRunJob],
    flows: &[ReviewFlowJob],
) -> u64 {
    desktop.live_jobs.observe(arena_runs);
    desktop.pending_ai_replies.revision()
        + desktop.live_jobs.observe_flows(flows)
        + tasks_revision
        + desktop.app_owner.pr_list_revision()
}

pub fn live_flows(flows: &[er_service::LiveReviewFlow]) -> Vec<ReviewFlowJob> {
    flows
        .iter()
        .filter_map(|live| {
            let snapshot = ReviewFlowRecord::from_flow(&live.flow, live.draining);
            let json = serde_json::to_string(&snapshot).ok()?;
            Some(ReviewFlowJob {
                er_dir: live.er_dir.clone(),
                json,
            })
        })
        .collect()
}

#[derive(Debug, Clone, Serialize)]
pub struct ReviewFlowRecord {
    pub state: String,
    pub tasks: Vec<er_service::front_end::ai::review_flow::FlowTaskProgress>,
    pub depth: Option<String>,
    pub diff_hash: String,
    pub lenses: Vec<String>,
    pub pending_finders: Vec<String>,
    pub failed_finders: Vec<FailedFinderRecord>,
    pub arena_run_id: Option<String>,
    pub successful_finder_providers: Vec<String>,
    pub successful_arbiter_provider: Option<String>,
    pub providers_used: Vec<String>,
    pub verdicts_save_error: Option<String>,
    pub estimated_cost: Option<f64>,
    pub estimated_latency_seconds: Option<f64>,
    pub kept: usize,
    pub dropped: usize,
    pub awaiting_accept: usize,
    pub reason: Option<String>,
    pub draining: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct FailedFinderRecord {
    pub lens: String,
    pub reason: String,
}

impl ReviewFlowRecord {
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
                .map(|(lens, reason)| FailedFinderRecord {
                    lens: lens.clone(),
                    reason: reason.clone(),
                })
                .collect(),
            arena_run_id: flow.arena_run_id.clone(),
            successful_finder_providers: flow.successful_finder_providers.clone(),
            successful_arbiter_provider: flow.successful_arbiter_provider.clone(),
            providers_used: flow.providers_used.clone(),
            verdicts_save_error: flow.verdicts_save_error.clone(),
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
    use er_service::test_support::er_core;

    #[test]
    fn review_flow_snapshot_keeps_captured_task_identity_and_wire_status() {
        use er_core::review_flow::{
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
        flow.verdicts_save_error = Some("disk full".into());
        let snapshot = ReviewFlowRecord::from_flow(&flow, false);
        let wire = serde_json::to_value(snapshot).unwrap();
        assert_eq!(wire["tasks"][0]["provider_id"], "captured-provider");
        assert_eq!(wire["tasks"][0]["model_id"], "captured-model");
        assert_eq!(wire["verdicts_save_error"], "disk full");
        assert_eq!(wire["tasks"][0]["stage"], "finding");
        assert_eq!(wire["tasks"][0]["status"], "failed");
        assert_eq!(wire["tasks"][0]["error"], "provider failed");
        assert_eq!(
            wire["tasks"][0]["background_task_id"],
            "exact-background-task"
        );
    }
}
