use super::notices::{flow_notice_level, flow_notification_message};
use crate::review_flow::arena::{
    ArenaRunControl, ArenaRunInputs, ArenaScope, ArenaStartParams, SeededStartParams,
};
use anyhow::Result;
use er_core::change_facts::OwnedRepoRules;
use er_core::config::{AiSelection, ErConfig};
use er_core::review_flow::{FlowEvent, FlowTaskStatus, ReviewFlow};
use er_core::review_md::ReviewMdSource;
use er_core::task_target::BackgroundTaskTarget;
use er_core::workflow::WorkflowHolder;
use er_github::ports::Ports;
use er_protocol::NoticeLevel;
use std::sync::Arc;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReviewFlowLease {
    bucket: String,
    sequence: u64,
    holder: er_store::HolderInfo,
}

impl ReviewFlowLease {
    pub fn new(bucket: String, sequence: u64, holder: er_store::HolderInfo) -> Self {
        Self {
            bucket,
            sequence,
            holder,
        }
    }

    pub fn bucket(&self) -> &str {
        &self.bucket
    }

    pub fn sequence(&self) -> u64 {
        self.sequence
    }

    pub fn holder(&self) -> &er_store::HolderInfo {
        &self.holder
    }
}

#[derive(Debug, Clone)]
pub struct ReviewFlowInputs {
    pub target: BackgroundTaskTarget,
    pub arena_scope: ArenaScope,
    pub repo_root: String,
    pub reviewed_ref_note: Option<er_agent::prompts::ReviewedRef>,
    pub branch_ref: String,
    pub base_branch: String,
    pub raw_diff: String,
    pub view_diff_hash: String,
    pub owned_rules: OwnedRepoRules,
    pub review_md_source: ReviewMdSource,
    pub proposals: ProposalHandling,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ProposalHandling {
    #[default]
    Commit,
    ListOnly,
}

pub struct StageCompletion {
    pub target: BackgroundTaskTarget,
    pub kind: String,
    pub done: bool,
    pub error: Option<String>,
    pub proposals: Option<crate::agent_jobs::stage_job::StagedProposals>,
}

pub trait ReviewFlowHost {
    fn config(&self) -> &ErConfig;
    fn current_ai_effort(&self) -> Option<&str>;
    fn ports(&self) -> &Ports;
    fn notify(&mut self, message: &str);
    fn notify_long(&mut self, message: &str);
    fn notify_failed(&mut self, message: &str);

    fn review_flow_inputs(&self, scope: &str) -> Result<ReviewFlowInputs>;
    fn current_review_diff(&self, target: &BackgroundTaskTarget) -> Result<String>;

    fn recover_arena_bucket(&self, er_dir: &str) -> Result<()>;
    fn acquire_review_flow_lease(&mut self, er_dir: &str) -> Result<ReviewFlowLease>;
    fn release_review_flow_lease(&mut self, lease: &ReviewFlowLease) -> Result<()>;
    fn workflow_holder(&self, er_dir: &str) -> Option<WorkflowHolder>;

    #[expect(
        clippy::too_many_arguments,
        reason = "captured execution checkout is separate from stable target identity"
    )]
    fn enqueue_with_selection(
        &mut self,
        kind: String,
        command_name: &str,
        target: BackgroundTaskTarget,
        execution_root: String,
        prompt: String,
        config: ErConfig,
        selection: AiSelection,
        scoped_stamp: Option<er_core::scoped::ScopedRunStamp>,
        scoped_inputs: Option<std::sync::Arc<er_core::prepared_diff::ScopedInputs>>,
    ) -> Result<String>;
    fn register_review_flow_task(&mut self, id: String);
    fn take_review_flow_task_completion(&mut self, id: &str) -> Option<StageCompletion>;
    fn stage_status(&self, id: &str) -> Option<FlowTaskStatus>;
    fn cancel_queued_background_task(&mut self, id: &str) -> bool;

    fn arena_start_seeded_for(
        &mut self,
        repo_root: String,
        config: ErConfig,
        params: SeededStartParams,
        lease: &ReviewFlowLease,
    ) -> Result<Option<String>>;
    fn arena_start_for(
        &mut self,
        inputs: ArenaRunInputs,
        config: ErConfig,
        params: ArenaStartParams,
        lease: &ReviewFlowLease,
    ) -> Result<String>;
    fn arena_cancel(&mut self, run_id: &str) -> Result<()>;
    fn arena_control(&self, run_id: &str) -> Option<Arc<ArenaRunControl>>;
    fn arena_is_active(&self, run_id: &str) -> bool;
}

impl dyn ReviewFlowHost + '_ {
    pub(crate) fn apply_flow_event_notifying(
        &mut self,
        flow: &mut ReviewFlow,
        target: &BackgroundTaskTarget,
        _bucket: &str,
        draining: bool,
        event: FlowEvent,
    ) {
        let previous = flow.state.clone();
        flow.apply(event);
        if flow.state != previous {
            let message = flow_notification_message(flow, target, draining);
            self.notify_flow(flow, &message);
        }
    }

    pub(super) fn notify_flow(&mut self, flow: &ReviewFlow, message: &str) {
        match flow_notice_level(flow) {
            NoticeLevel::Error => self.notify_failed(message),
            NoticeLevel::Info | NoticeLevel::Success => self.notify(message),
        }
    }
}
