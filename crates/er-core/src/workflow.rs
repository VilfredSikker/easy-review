use crate::artifact::Artifact;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum WorkflowKind {
    Quick,
    Standard,
    Deep,
    Arena,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum StageStatus {
    Pending,
    Running,
    Complete,
    Failed,
    Interrupted,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum StageKind {
    Triage,
    Finding,
    Verifying,
    Panel,
    Arbiter,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct StageRecord {
    pub id: String,
    pub stage: StageKind,
    pub label: String,
    pub status: StageStatus,
    #[serde(default)]
    pub output: String,
    pub diff_hash: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct WorkflowHolder {
    pub pid: u32,
    pub label: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum WorkflowOutcome {
    Complete,
    Failed,
    Cancelled,
    Interrupted,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct WorkflowRecord {
    pub version: u32,
    #[serde(default)]
    pub kind: Option<WorkflowKind>,
    pub diff_hash: String,
    #[serde(default)]
    pub started_at: String,
    #[serde(default)]
    pub outcome: Option<WorkflowOutcome>,
    #[serde(default)]
    pub holder: Option<WorkflowHolder>,
    #[serde(default)]
    pub stages: Vec<StageRecord>,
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
        }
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
