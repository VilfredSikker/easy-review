use crate::artifact::Artifact;
use crate::task_target::BackgroundTaskTarget;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(description = "What kind of workflow the record describes.")]
pub enum WorkflowKind {
    Quick,
    Standard,
    Deep,
    #[schemars(description = "A run started from the arena launcher rather than a review flow.")]
    Arena,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(
    description = "One stage's durable status. `Running` covers queued work as well: the\nengine's in-memory task rows distinguish waiting from queued, but a crashed\nbucket only needs to know the stage never finished."
)]
pub enum StageStatus {
    Pending,
    Running,
    Complete,
    Failed,
    Interrupted,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(description = "The stage family, matching the flow's task stages.")]
pub enum StageKind {
    Triage,
    Finding,
    Verifying,
    #[schemars(
        description = "The reviewer half of an arena run: every reviewer's jobs, round by\nround. A Deep flow names the same work as its `reviewer:` rows."
    )]
    Panel,
    #[schemars(description = "The caller that rules on the panel's findings.")]
    Arbiter,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[schemars(description = "One durable stage row.")]
pub struct StageRecord {
    #[schemars(
        description = "The flow's stable task id (`triage`, `finding:<lens>`,\n`reviewer:<id>:round:<n>`, `verifying:arbiter`), so the record and the\nin-memory progress rows cannot drift apart."
    )]
    pub id: String,
    pub stage: StageKind,
    pub label: String,
    pub status: StageStatus,
    #[schemars(
        description = "The artifact the stage wrote, such as `triage`, `review`,\n`expert:<lens>` or `arena:<run_id>`."
    )]
    #[serde(default)]
    pub output: String,
    #[schemars(description = "The diff generation the stage ran against.")]
    pub diff_hash: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[schemars(description = "The process that owns a running record.")]
pub struct WorkflowHolder {
    pub pid: u32,
    #[schemars(
        description = "Unique within the process, so a token from a released flow never\nmatches a later one."
    )]
    pub label: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(
    description = "How the workflow ended. `Cancelled` still leaves unfinished stages\n`Interrupted`; the outcome records that the user asked to stop, which\nsuppresses the load-time re-run offer."
)]
pub enum WorkflowOutcome {
    Complete,
    Failed,
    Cancelled,
    Interrupted,
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde's skip_serializing_if passes the field by reference"
)]
const fn is_false(value: &bool) -> bool {
    !*value
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[schemars(
    description = "The view a Deep run was started for. A run is read and accepted only\nagainst this view, also after a newer review or a restart."
)]
pub struct WorkflowRunTarget {
    pub run_id: String,
    pub repo_root: String,
    pub branch_label: String,
    pub base_branch: String,
    pub scope: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pr_number: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_repo: Option<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub managed_local: bool,
}

impl WorkflowRunTarget {
    pub fn of(run_id: &str, target: &BackgroundTaskTarget) -> Self {
        Self {
            run_id: run_id.to_string(),
            repo_root: target.repo_root.clone(),
            branch_label: target.branch_label.clone(),
            base_branch: target.base_branch.clone(),
            scope: target.scope.clone(),
            pr_number: target.pr_number,
            remote_repo: target.remote_repo.clone(),
            managed_local: target.managed_local,
        }
    }

    pub fn target_in(&self, er_dir: &str) -> BackgroundTaskTarget {
        BackgroundTaskTarget {
            repo_root: self.repo_root.clone(),
            er_dir: er_dir.to_string(),
            branch_label: self.branch_label.clone(),
            base_branch: self.base_branch.clone(),
            scope: self.scope.clone(),
            pr_number: self.pr_number,
            remote_repo: self.remote_repo.clone(),
            managed_local: self.managed_local,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct WorkflowRecord {
    pub version: u32,
    #[schemars(
        description = "None until triage chooses a depth; the arena launcher sets it at once."
    )]
    #[serde(default)]
    pub kind: Option<WorkflowKind>,
    #[schemars(description = "The diff generation the whole workflow is bound to.")]
    pub diff_hash: String,
    #[serde(default)]
    pub started_at: String,
    #[serde(default)]
    pub outcome: Option<WorkflowOutcome>,
    #[serde(default)]
    pub holder: Option<WorkflowHolder>,
    #[serde(default)]
    pub stages: Vec<StageRecord>,
    #[schemars(
        description = "The view of each Deep run this bucket still holds, carried from one\nrecord to the next."
    )]
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub run_targets: Vec<WorkflowRunTarget>,
}

impl Artifact for WorkflowRecord {
    const KIND: &'static str = "workflow";
    const VERSION: u32 = 1;
    const FILE: &'static str = "workflow.json";
    type Slot = ();

    fn diff_hash(&self) -> Option<&str> {
        Some(&self.diff_hash)
    }
}

impl WorkflowRecord {
    pub fn with_stages(
        kind: Option<WorkflowKind>,
        diff_hash: &str,
        started_at: String,
        holder: WorkflowHolder,
        stages: Vec<StageRecord>,
    ) -> Self {
        Self {
            version: Self::VERSION,
            kind,
            diff_hash: diff_hash.to_string(),
            started_at,
            outcome: None,
            holder: Some(holder),
            stages,
            run_targets: Vec::new(),
        }
    }

    pub fn run_target(&self, run_id: &str) -> Option<&WorkflowRunTarget> {
        self.run_targets.iter().find(|held| held.run_id == run_id)
    }

    pub fn stage(&self, id: &str) -> Option<&StageRecord> {
        self.stages.iter().find(|stage| stage.id == id)
    }

    pub fn has_running_stage(&self) -> bool {
        self.stages
            .iter()
            .any(|stage| stage.status == StageStatus::Running)
    }

    pub fn offers_rerun(&self) -> bool {
        self.outcome != Some(WorkflowOutcome::Cancelled)
            && self
                .stages
                .iter()
                .any(|stage| matches!(stage.status, StageStatus::Interrupted | StageStatus::Failed))
    }

    pub fn resumable(&self) -> bool {
        if !self.offers_rerun() {
            return false;
        }
        match self.kind {
            Some(WorkflowKind::Quick | WorkflowKind::Standard) => self.stages.iter().any(|stage| {
                stage.status != StageStatus::Complete
                    && matches!(stage.stage, StageKind::Finding | StageKind::Verifying)
            }),
            _ => true,
        }
    }

    pub fn plan_resume(&self, current_diff_hash: &str) -> ResumePlan {
        if self.diff_hash != current_diff_hash {
            return ResumePlan {
                restart: true,
                rerun: self.stages.clone(),
                kept: Vec::new(),
            };
        }
        let finding_reruns = self.stages.iter().any(|stage| {
            stage.stage == StageKind::Finding && stage.status != StageStatus::Complete
        });
        let cross_reruns = self.stages.iter().any(|stage| {
            stage.stage == StageKind::Verifying
                && !stage.id.ends_with(":arbiter")
                && stage.status != StageStatus::Complete
        });
        let rerun = |stage: &StageRecord| {
            if stage.status != StageStatus::Complete {
                return true;
            }
            if stage.stage == StageKind::Verifying && finding_reruns {
                return true;
            }
            cross_reruns && stage.id.starts_with("reviewer:")
        };
        ResumePlan {
            restart: false,
            rerun: self
                .stages
                .iter()
                .filter(|stage| rerun(stage))
                .cloned()
                .collect(),
            kept: self
                .stages
                .iter()
                .filter(|stage| !rerun(stage))
                .cloned()
                .collect(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResumePlan {
    pub restart: bool,
    pub rerun: Vec<StageRecord>,
    pub kept: Vec<StageRecord>,
}

impl ResumePlan {
    pub fn stage_ids(&self) -> Vec<&str> {
        self.rerun.iter().map(|stage| stage.id.as_str()).collect()
    }

    pub fn lenses(&self) -> Vec<String> {
        self.rerun
            .iter()
            .filter(|stage| stage.stage == StageKind::Finding && !stage.id.starts_with("reviewer:"))
            .filter_map(|stage| stage.id.strip_prefix("finding:").map(str::to_string))
            .collect()
    }
}
