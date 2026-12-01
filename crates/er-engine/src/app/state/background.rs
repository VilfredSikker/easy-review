use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use super::{AgentLogEntry, AgentLogSource, CommandStatus, TabState};

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct BackgroundTaskTarget {
    pub repo_root: String,
    pub er_dir: String,
    pub branch_label: String,
    pub base_branch: String,
    pub scope: String,
    pub pr_number: Option<u64>,
    pub remote_repo: Option<String>,
    pub managed_local: bool,
}

impl BackgroundTaskTarget {
    pub fn key(&self) -> String {
        format!(
            "{}|{}|{}|{}|{}|{}",
            self.repo_root,
            self.branch_label,
            self.base_branch,
            self.scope,
            self.pr_number.map(|n| n.to_string()).unwrap_or_default(),
            self.remote_repo.clone().unwrap_or_default(),
        )
    }

    pub fn display_label(&self) -> String {
        if let (Some(slug), Some(n)) = (&self.remote_repo, self.pr_number) {
            return format!("{}#{}", slug, n);
        }
        if self.branch_label.is_empty() {
            self.repo_root.clone()
        } else {
            self.branch_label.clone()
        }
    }
}

pub fn kind_label(kind: &str) -> String {
    match kind {
        "" | "review" | "general" => "Review".to_string(),
        "tour" => "Guide".to_string(),
        other if other.starts_with("diagram:") => {
            let sub = other.trim_start_matches("diagram:");
            format!("Diagram ({})", crate::ai::diagram_kind_label(sub))
        }
        other => {
            let id = other.strip_prefix("expert:").unwrap_or(other);
            crate::ai::agent_label_for_id(id).to_string()
        }
    }
}

#[derive(Debug, Clone)]
pub struct BackgroundTask {
    pub id: String,
    pub kind: String,
    pub target: BackgroundTaskTarget,
    pub status: CommandStatus,
    pub started_at_ms: u128,
    pub finished_at_ms: Option<u128>,
    pub error: Option<String>,
    pub(super) execution_root: Option<String>,
}

impl BackgroundTask {
    pub fn new(kind: String, target: BackgroundTaskTarget) -> Self {
        let now = unix_now_ms();
        static NEXT_TASK_ID: AtomicU64 = AtomicU64::new(1);
        let sequence = NEXT_TASK_ID.fetch_add(1, Ordering::Relaxed);
        let id = format!(
            "{}:{}:{}:{}",
            kind,
            target.key(),
            std::process::id(),
            sequence
        );
        Self {
            id,
            kind,
            target,
            status: CommandStatus::Running,
            started_at_ms: now,
            finished_at_ms: None,
            error: None,
            execution_root: None,
        }
    }
}

pub fn debug_bg_enabled() -> bool {
    std::env::var("ER_DESKTOP_DEBUG_BG").as_deref() == Ok("1")
}

pub fn unix_now_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

#[derive(Debug, Clone)]
pub struct PendingBackgroundTask {
    pub task: BackgroundTask,
    pub command_name: String,
    pub prompt: String,
    pub prepared_diff: bool,
    pub host_write_diagram: Option<HostWriteDiagram>,
    pub ai_selection: Option<crate::config::AiSelection>,
    pub launch_config: Option<crate::config::ErConfig>,
}

#[derive(Debug, Clone)]
pub struct HostWriteDiagram {
    pub output_path: std::path::PathBuf,
    pub kind: String,
    pub diff_hash: String,
    pub custom_prompt: Option<String>,
}

pub struct BackgroundTaskHandle {
    pub task: BackgroundTask,
    pub run: std::sync::Arc<crate::agent_run::AgentRunHandle>,
    pub result_rx: std::sync::mpsc::Receiver<anyhow::Result<()>>,
    pub log_rx: std::sync::mpsc::Receiver<AgentLogEntry>,
    pub recent_log: VecDeque<AgentLogEntry>,
}

#[derive(Debug, Clone)]
pub struct BackgroundTaskSnapshot {
    pub id: String,
    pub kind: String,
    pub label: String,
    pub target_label: String,
    pub scope: String,
    pub repo_root: String,
    pub branch_label: String,
    pub pr_number: Option<u64>,
    pub remote_repo: Option<String>,
    pub status: String,
    pub error: Option<String>,
    pub started_at_ms: u128,
    pub finished_at_ms: Option<u128>,
    pub recent_log: Vec<AgentLogEntry>,
}

impl BackgroundTaskSnapshot {
    pub fn from_task(task: &BackgroundTask) -> Self {
        let status = match &task.status {
            CommandStatus::Running => "running",
            CommandStatus::Done => "done",
            CommandStatus::Failed(_) => "failed",
        };
        Self {
            id: task.id.clone(),
            kind: task.kind.clone(),
            label: kind_label(&task.kind),
            target_label: task.target.display_label(),
            scope: task.target.scope.clone(),
            repo_root: task.target.repo_root.clone(),
            branch_label: task.target.branch_label.clone(),
            pr_number: task.target.pr_number,
            remote_repo: task.target.remote_repo.clone(),
            status: status.to_string(),
            error: task.error.clone(),
            started_at_ms: task.started_at_ms,
            finished_at_ms: task.finished_at_ms,
            recent_log: Vec::new(),
        }
    }
}

impl TabState {
    pub fn matches_target(&self, target: &BackgroundTaskTarget) -> bool {
        if self.repo_root != target.repo_root {
            return false;
        }
        if self.pr_number != target.pr_number {
            return false;
        }
        if self.remote_repo != target.remote_repo {
            return false;
        }
        let label = self
            .local_branch_view
            .clone()
            .unwrap_or_else(|| self.current_branch.clone());
        label == target.branch_label
    }

    pub(crate) fn push_synthetic_log(&mut self, name: &str, text: String, source: AgentLogSource) {
        self.agent_log.push_back(AgentLogEntry {
            timestamp: std::time::Instant::now(),
            command_name: std::sync::Arc::from(name),
            source,
            text,
        });
        if self.agent_log.len() > 5000 {
            self.agent_log.pop_front();
        }
    }
}

pub type BackgroundTaskMap = HashMap<String, BackgroundTaskHandle>;

#[cfg(test)]
mod tests {
    use super::*;

    fn target(branch: &str, scope: &str) -> BackgroundTaskTarget {
        BackgroundTaskTarget {
            repo_root: "/repo".to_string(),
            er_dir: "/repo/.er".to_string(),
            branch_label: branch.to_string(),
            base_branch: "main".to_string(),
            scope: scope.to_string(),
            pr_number: None,
            remote_repo: None,
            managed_local: false,
        }
    }

    #[test]
    fn target_equality_uses_all_fields() {
        let a = target("feat-a", "branch");
        let b = target("feat-a", "branch");
        assert_eq!(a, b);
        assert_eq!(a.key(), b.key());

        let c = target("feat-b", "branch");
        assert_ne!(a, c);

        let d = target("feat-a", "unstaged");
        assert_ne!(a, d);
    }

    #[test]
    fn kind_label_shows_agent_intent() {
        assert_eq!(kind_label("review"), "Review");
        assert_eq!(kind_label("general"), "Review");
        assert_eq!(kind_label(""), "Review");
        assert_eq!(kind_label("tour"), "Guide");
        assert_eq!(kind_label("professor"), "Professor");
        assert_eq!(kind_label("triage"), "Triage");
        assert_eq!(kind_label("expert:security"), "Security");
        assert_eq!(kind_label("expert:performance"), "Performance");
        assert_eq!(kind_label("diagram:mental-model"), "Diagram (Mental model)");
        assert_eq!(kind_label("diagram:custom"), "Diagram (Custom)");
    }

    #[test]
    fn snapshot_label_is_intent_not_target() {
        let t = target("feat-a", "branch");
        let sec = BackgroundTask::new("expert:security".to_string(), t.clone());
        let prof = BackgroundTask::new("professor".to_string(), t);

        let sec_snap = BackgroundTaskSnapshot::from_task(&sec);
        let prof_snap = BackgroundTaskSnapshot::from_task(&prof);

        assert_eq!(sec_snap.label, "Security");
        assert_eq!(prof_snap.label, "Professor");
        assert_ne!(sec_snap.label, prof_snap.label);
        assert_eq!(sec_snap.target_label, "feat-a");
        assert_eq!(prof_snap.target_label, "feat-a");
    }

    #[test]
    fn task_id_includes_target_and_timestamp() {
        let t = target("feat-a", "branch");
        let task = BackgroundTask::new("review".to_string(), t.clone());
        assert!(task.id.starts_with("review:"));
        assert!(task.id.contains(&t.key()));
        assert!(matches!(task.status, crate::app::CommandStatus::Running));
    }

    #[test]
    fn tab_matches_target_on_branch_label() {
        use crate::app::TabState;
        let tmp = std::env::temp_dir().join("er-bg-tab-match-test");
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        let ok = std::process::Command::new("git")
            .arg("init")
            .current_dir(&tmp)
            .output()
            .is_ok();
        if !ok {
            return;
        }
        let mut tab = match TabState::new(tmp.to_string_lossy().to_string()) {
            Ok(t) => t,
            Err(_) => return,
        };
        tab.current_branch = "feat-a".to_string();
        let t_match = BackgroundTaskTarget {
            repo_root: tab.repo_root.clone(),
            er_dir: tab.er_dir(),
            branch_label: "feat-a".to_string(),
            base_branch: "main".to_string(),
            scope: "branch".to_string(),
            pr_number: None,
            remote_repo: None,
            managed_local: false,
        };
        let t_nomatch = BackgroundTaskTarget {
            branch_label: "feat-b".to_string(),
            ..t_match.clone()
        };
        assert!(tab.matches_target(&t_match));
        assert!(!tab.matches_target(&t_nomatch));
    }
}
