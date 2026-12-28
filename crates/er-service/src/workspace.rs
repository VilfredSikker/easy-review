use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::fmt;
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;

use crate::protocol::WorkspaceTarget;
use crate::review_flow::arena::ArenaProgressState;
use crate::review_flow::driver::EarlierDeepRun;
use crate::tab_key::TabKey;
use er_core::arena::model::RunStatus;
use er_core::review_flow::ReviewFlow;
use er_core::task_target::BackgroundTaskTarget;

use crate::content::{self, ContentPatch, PatchRefused, TabContent};

#[derive(Clone, Default)]
pub struct WorkspaceView {
    pub revision: u64,
    pub targets: Vec<WorkspaceTarget>,
    pub active: Option<usize>,
    pub last_error: Option<String>,
    pub arena_runs: Vec<LiveArenaRun>,
    pub review_flows: Vec<LiveReviewFlow>,
    // ADR 0141
    pub earlier_deep_runs: Vec<EarlierDeepRun>,
    pub tabs: BTreeMap<TabKey, Arc<TabContent>>,
    pub load_errors: BTreeMap<TabKey, LoadError>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoadError {
    pub revision: u64,
    pub message: String,
}

impl PartialEq for WorkspaceView {
    fn eq(&self, other: &Self) -> bool {
        let revisions = |view: &Self| {
            view.tabs
                .iter()
                .map(|(key, content)| {
                    (
                        *key,
                        content.diff.revision,
                        content.reviewed.revision,
                        content.ai.revision,
                        content.pr.revision,
                        content.mode_revision,
                    )
                })
                .collect::<Vec<_>>()
        };
        self.revision == other.revision
            && self.targets == other.targets
            && self.active == other.active
            && self.last_error == other.last_error
            && self.arena_runs == other.arena_runs
            && self.review_flows == other.review_flows
            && self.earlier_deep_runs == other.earlier_deep_runs
            && self.load_errors == other.load_errors
            && revisions(self) == revisions(other)
    }
}

impl fmt::Debug for WorkspaceView {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WorkspaceView")
            .field("revision", &self.revision)
            .field("targets", &self.targets)
            .field("active", &self.active)
            .field("last_error", &self.last_error)
            .field("arena_runs", &self.arena_runs)
            .field("review_flows", &self.review_flows)
            .field("earlier_deep_runs", &self.earlier_deep_runs)
            .field("tabs", &self.tabs.values().collect::<Vec<_>>())
            .field("load_errors", &self.load_errors)
            .finish()
    }
}

impl WorkspaceView {
    pub fn tab(&self, key: TabKey) -> Option<&Arc<TabContent>> {
        self.tabs.get(&key)
    }

    pub fn arena_run(&self, run_id: &str) -> Option<&LiveArenaRun> {
        self.arena_runs.iter().find(|run| run.run_id == run_id)
    }

    pub fn review_flow(&self, er_dir: &str) -> Option<&LiveReviewFlow> {
        self.review_flows.iter().find(|flow| flow.er_dir == er_dir)
    }

    pub fn earlier_deep_runs_in(&self, er_dir: &str) -> Vec<&EarlierDeepRun> {
        self.earlier_deep_runs
            .iter()
            .rev()
            .filter(|run| run.er_dir == er_dir)
            .collect()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct LiveReviewFlow {
    pub er_dir: String,
    pub flow: ReviewFlow,
    pub draining: bool,
    pub run_targets: Vec<(String, BackgroundTaskTarget)>,
    pub rerun_stages: Vec<String>,
}

impl LiveReviewFlow {
    pub fn run_target(&self, run_id: &str) -> Option<&BackgroundTaskTarget> {
        self.run_targets
            .iter()
            .find(|(id, _)| id == run_id)
            .map(|(_, target)| target)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LiveArenaRun {
    pub run_id: String,
    pub er_dir: String,
    pub status: RunStatus,
    pub progress: ArenaProgressState,
}

pub(crate) struct WorkspaceState {
    view: WorkspaceView,
    revision: u64,
    closed: HashSet<TabKey>,
    closed_order: VecDeque<TabKey>,
    marks_seq: HashMap<String, u64>,
    watched_write: Mutex<Option<JoinHandle<()>>>,
}

pub(crate) const CLOSED_KEPT: usize = 256;

impl WorkspaceState {
    pub(crate) fn new() -> Self {
        Self {
            view: WorkspaceView::default(),
            revision: 0,
            closed: HashSet::new(),
            closed_order: VecDeque::new(),
            marks_seq: HashMap::new(),
            watched_write: Mutex::new(None),
        }
    }

    pub(crate) fn chain_watched_write(
        &self,
        next: Option<JoinHandle<()>>,
    ) -> Option<JoinHandle<()>> {
        let mut last = self
            .watched_write
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        std::mem::replace(&mut *last, next)
    }

    pub(crate) fn view(&self) -> &WorkspaceView {
        &self.view
    }

    pub(crate) fn apply_opened(&mut self, target: WorkspaceTarget) -> u64 {
        if let Some(index) = self
            .view
            .targets
            .iter()
            .position(|existing| same_target(existing, &target))
        {
            self.view.targets[index] = target;
            self.view.active = Some(index);
        } else {
            self.view.targets.push(target);
            self.view.active = Some(self.view.targets.len() - 1);
        }
        self.view.last_error = None;
        self.bump()
    }

    pub(crate) fn apply_failure(&mut self, message: String) -> u64 {
        self.view.last_error = Some(message);
        self.bump()
    }

    pub(crate) fn bump_revision(&mut self) -> u64 {
        self.bump()
    }

    pub(crate) fn set_arena_runs(&mut self, runs: Vec<LiveArenaRun>) {
        self.view.arena_runs = runs;
    }

    pub(crate) fn set_review_flows(&mut self, flows: Vec<LiveReviewFlow>) -> Vec<String> {
        let mut changed: Vec<String> = flows
            .iter()
            .filter(|flow| self.view.review_flow(&flow.er_dir) != Some(*flow))
            .map(|flow| flow.er_dir.clone())
            .collect();
        changed.extend(
            self.view
                .review_flows
                .iter()
                .filter(|old| !flows.iter().any(|flow| flow.er_dir == old.er_dir))
                .map(|old| old.er_dir.clone()),
        );
        self.view.review_flows = flows;
        changed
    }

    pub(crate) fn set_earlier_deep_runs(&mut self, runs: Vec<EarlierDeepRun>) -> bool {
        let changed = self.view.earlier_deep_runs != runs;
        self.view.earlier_deep_runs = runs;
        changed
    }

    // ADR 0195
    pub(crate) fn apply_patch(
        &mut self,
        mut patch: ContentPatch,
    ) -> Result<(u64, usize), PatchRefused> {
        let (mut loads, mut drops) = (Vec::new(), Vec::new());
        content::lifecycle_keys(&patch, &mut loads, &mut drops);
        let refused = if loads.iter().any(|key| self.closed.contains(key)) {
            Err(PatchRefused::Moved)
        } else {
            content::check(&self.view.tabs, &patch)
        };
        if let Err(refused) = refused {
            let mut saved = ContentPatch::Several(content::saved_marks(patch));
            if !matches!(&saved, ContentPatch::Several(parts) if parts.is_empty()) {
                content::drop_stale_marks(&mut saved, &mut self.marks_seq);
                let revision = self.bump();
                content::apply(&mut self.view.tabs, saved, revision);
            }
            return Err(refused);
        }
        content::drop_stale_marks(&mut patch, &mut self.marks_seq);
        for key in loads.iter().chain(&drops) {
            self.view.load_errors.remove(key);
        }
        for key in drops {
            self.remember_closed(key);
        }
        let revision = self.bump();
        let cleared = content::apply(&mut self.view.tabs, patch, revision);
        Ok((revision, cleared))
    }

    pub(crate) fn record_load_error(&mut self, key: TabKey, message: String) {
        if self.closed.contains(&key) || self.view.tabs.contains_key(&key) {
            return;
        }
        let revision = self.bump();
        self.view
            .load_errors
            .insert(key, LoadError { revision, message });
    }

    pub(crate) fn drop_unloaded(&mut self, key: TabKey) -> bool {
        if self.view.tabs.contains_key(&key) {
            return false;
        }
        self.view.load_errors.remove(&key);
        self.remember_closed(key);
        true
    }

    fn remember_closed(&mut self, key: TabKey) {
        if !self.closed.insert(key) {
            return;
        }
        self.closed_order.push_back(key);
        while self.closed_order.len() > CLOSED_KEPT {
            if let Some(oldest) = self.closed_order.pop_front() {
                self.closed.remove(&oldest);
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn closed_len(&self) -> usize {
        self.closed.len()
    }

    fn bump(&mut self) -> u64 {
        self.revision += 1;
        self.view.revision = self.revision;
        self.revision
    }
}

fn same_target(left: &WorkspaceTarget, right: &WorkspaceTarget) -> bool {
    left.repo_root == right.repo_root
        && left.remote == right.remote
        && left.pr_number == right.pr_number
        && (left.pr_number.is_some() || left.label == right.label)
}
