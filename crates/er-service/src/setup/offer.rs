use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use er_agent::jobs::{JobSink, LocalJobSink};
use er_agent::prompts::SETUP_TASK_KIND;
use er_core::activity::{ActivityArea, ActivityEntry, ActivityTrigger, StepResult};
use er_core::config::RepoSetupConfig;
use er_core::memory::{MemoryOrigin, MemorySource};
use er_core::repo_profile::{RepoProfile, SetupStaleness, StaleFiles};
use er_github::ports::Ports;
use er_protocol::{self as wire, ErError, TaskJob};
use er_store::kinds::memory::load_memory;
use er_store::kinds::repo_profile::load_repo_profile;
use er_store::kinds::risk_rules::load_risk_rules_artifact;
use er_store::kinds::setup_dismissal::{load_setup_dismissal, record_setup_dismissal};
use er_store::ArtifactStore;

use super::{plan, short, SetupPlan, SetupRequest};
use crate::repo_profile::{repo_setup_staleness, ProfileSource};
use crate::tasks::{refused, TaskHooks, TaskHost};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SetupCheck {
    Checking,
    Unavailable { reason: String, detail: String },
    Ready(Box<SetupFacts>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetupFacts {
    pub plan: SetupPlan,
    pub staleness: SetupStaleness,
    pub dismissed: bool,
    pub summary: Option<wire::RepoSetupSummary>,
    pub last_run: Option<wire::SetupRunSummary>,
    pub suggest: RepoSetupConfig,
    pub stale_threshold_pct: u8,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SetupRunState {
    Running(String),
    Done(String),
    Failed { id: String, error: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepoSetupState {
    pub check: SetupCheck,
    pub dismissed: bool,
    pub run: Option<SetupRunState>,
}

type Changed = Arc<dyn Fn(u64) + Send + Sync>;
type Suggest = Arc<dyn Fn() -> RepoSetupConfig + Send + Sync>;

#[derive(Clone)]
pub struct RepoSetups {
    held: Arc<Mutex<Held>>,
    ports: Ports,
    changed: Changed,
    arch: Option<crate::arch::ArchRunner>,
    suggest: Suggest,
}

struct CheckingRelease<'a> {
    setups: &'a RepoSetups,
    root: &'a str,
}

impl Drop for CheckingRelease<'_> {
    fn drop(&mut self) {
        if std::thread::panicking() {
            let mut held = self.setups.lock();
            held.checking.remove(self.root);
            if let Some(state) = held.repos.get_mut(self.root) {
                state.check = SetupCheck::Unavailable {
                    reason: "the setup check failed".into(),
                    detail: String::new(),
                };
            }
            self.setups.moved(held);
        }
    }
}

#[derive(Default)]
struct Held {
    revision: u64,
    repos: HashMap<String, RepoSetupState>,
    checks: HashMap<String, u64>,
    checking: HashMap<String, bool>,
}

impl RepoSetups {
    pub fn new(ports: Ports, changed: impl Fn(u64) + Send + Sync + 'static) -> Self {
        Self {
            held: Arc::default(),
            ports,
            changed: Arc::new(changed),
            arch: None,
            suggest: Arc::new(|| crate::config::load_global_config().repo_setup),
        }
    }

    #[must_use]
    pub fn with_suggest(
        mut self,
        suggest: impl Fn() -> RepoSetupConfig + Send + Sync + 'static,
    ) -> Self {
        self.suggest = Arc::new(suggest);
        self
    }

    pub fn suggest_again(&self) -> RepoSetupConfig {
        (self.suggest)()
    }

    #[must_use]
    pub fn with_arch(mut self, arch: crate::arch::ArchRunner) -> Self {
        self.arch = Some(arch);
        self
    }

    fn lock(&self) -> MutexGuard<'_, Held> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn moved(&self, mut held: MutexGuard<'_, Held>) {
        held.revision += 1;
        let revision = held.revision;
        drop(held);
        (self.changed)(revision);
    }

    pub fn revision(&self) -> u64 {
        self.lock().revision
    }

    pub fn roots(&self) -> Vec<String> {
        self.lock().repos.keys().cloned().collect()
    }

    pub fn state(&self, root: &str) -> Option<RepoSetupState> {
        self.lock().repos.get(root).cloned()
    }

    pub fn view(&self, root: &str) -> wire::RepoSetup {
        view(root, self.state(root).as_ref())
    }

    pub fn check(&self, root: &str) {
        if root.trim().is_empty() || self.lock().repos.contains_key(root) {
            return;
        }
        self.recheck(root);
    }

    pub fn recheck(&self, root: &str) {
        let mut held = self.lock();
        *held.checks.entry(root.to_string()).or_default() += 1;
        held.repos
            .entry(root.to_string())
            .and_modify(|state| {
                if !matches!(state.check, SetupCheck::Ready(_)) {
                    state.check = SetupCheck::Checking;
                }
            })
            .or_insert(RepoSetupState {
                check: SetupCheck::Checking,
                dismissed: false,
                run: None,
            });
        let already_checking = match held.checking.get_mut(root) {
            Some(again) => {
                *again = true;
                true
            }
            None => {
                held.checking.insert(root.to_string(), false);
                false
            }
        };
        self.moved(held);
        if already_checking {
            return;
        }
        let (setups, owned) = (self.clone(), root.to_string());
        let spawned = std::thread::Builder::new().spawn(move || setups.check_until_settled(&owned));
        if let Err(error) = spawned {
            let mut held = self.lock();
            held.checking.remove(root);
            let generation = held.checks.get(root).copied().unwrap_or_default();
            drop(held);
            let check = SetupCheck::Unavailable {
                reason: "could not start the setup check".into(),
                detail: error.to_string(),
            };
            self.settle(root, generation, check);
        }
    }

    fn check_until_settled(&self, root: &str) {
        let _released = CheckingRelease { setups: self, root };
        loop {
            let generation = self.lock().checks.get(root).copied().unwrap_or_default();
            let suggest = self.suggest_again();
            let check = check_repo(&self.ports, root, suggest);
            self.journal_suggestion(root, &check);
            self.settle(root, generation, check);
            let mut held = self.lock();
            match held.checking.get_mut(root) {
                Some(again) if *again => *again = false,
                _ => {
                    held.checking.remove(root);
                    return;
                }
            }
        }
    }

    pub fn settings_moved(&self) {
        let suggest = self.suggest_again();
        let requests: Vec<(String, SetupRequest)> = self
            .lock()
            .repos
            .iter()
            .filter_map(|(root, state)| match &state.check {
                SetupCheck::Ready(facts) => Some((root.clone(), facts.plan.request.clone())),
                SetupCheck::Checking | SetupCheck::Unavailable { .. } => None,
            })
            .collect();
        let store = er_store::layout::store();
        let thresholds: HashMap<String, u8> = requests
            .into_iter()
            .map(|(root, request)| {
                let pct = stale_threshold_pct(&store, &request.owner, &request.repo);
                (root, pct)
            })
            .collect();
        let mut held = self.lock();
        for (root, state) in &mut held.repos {
            let SetupCheck::Ready(facts) = &mut state.check else {
                continue;
            };
            facts.suggest = suggest;
            if let Some(pct) = thresholds.get(root) {
                facts.stale_threshold_pct = *pct;
            }
        }
        self.moved(held);
    }

    pub fn recheck_repo(&self, owner: &str, repo: &str) {
        let wanted = er_core::slug::repo_name(owner, repo);
        let roots: Vec<String> = self
            .lock()
            .repos
            .iter()
            .filter(|(_, state)| match &state.check {
                SetupCheck::Ready(facts) => {
                    let request = &facts.plan.request;
                    er_core::slug::repo_name(&request.owner, &request.repo) == wanted
                }
                SetupCheck::Checking | SetupCheck::Unavailable { .. } => false,
            })
            .map(|(root, _)| root.clone())
            .collect();
        for root in roots {
            self.recheck(&root);
        }
    }

    fn settle(&self, root: &str, generation: u64, check: SetupCheck) {
        let mut held = self.lock();
        if held.checks.get(root) != Some(&generation) {
            return;
        }
        let Some(state) = held.repos.get_mut(root) else {
            return;
        };
        if let SetupCheck::Ready(facts) = &check {
            state.dismissed |= facts.dismissed;
        }
        state.check = check;
        self.moved(held);
    }

    fn journal_suggestion(&self, root: &str, check: &SetupCheck) {
        let SetupCheck::Ready(facts) = check else {
            return;
        };
        let dismissed = self
            .lock()
            .repos
            .get(root)
            .is_some_and(|state| state.dismissed);
        let Some((request, entry)) = suggestion(facts).filter(|_| !dismissed && !facts.dismissed)
        else {
            return;
        };
        crate::knowledge::suggest::journal_once(
            &er_store::layout::store(),
            &request.owner,
            &request.repo,
            vec![entry],
            |journal, entry| {
                crate::knowledge::suggest::setup_suggested(journal, &entry.change.subjects)
            },
        );
    }

    pub fn dismiss(&self, root: &str) -> Result<(), ErError> {
        let mut held = self.lock();
        let Some(state) = held.repos.get_mut(root) else {
            return Ok(());
        };
        if state.dismissed {
            return Ok(());
        }
        state.dismissed = true;
        let request = match &state.check {
            SetupCheck::Ready(facts) => Some(facts.plan.request.clone()),
            SetupCheck::Checking | SetupCheck::Unavailable { .. } => None,
        };
        self.moved(held);
        let Some(request) = request else {
            return Ok(());
        };
        record_setup_dismissal(&request.owner, &request.repo, &er_store::layout::store()).map_err(
            |error| {
                refused(format!(
                    "Repo setup: \"Not now\" could not be saved, so the offer returns when er restarts: {error:#}"
                ))
            },
        )
    }

    pub fn accept(&self, root: &str) {
        let mut held = self.lock();
        let Some(state) = held.repos.get_mut(root) else {
            return;
        };
        if !matches!(
            state.run,
            Some(SetupRunState::Done(_) | SetupRunState::Failed { .. })
        ) {
            return;
        }
        state.run = None;
        state.dismissed = true;
        self.moved(held);
    }

    pub fn start(
        &self,
        root: &str,
        commit: &str,
        host: &TaskHost,
        hooks: &TaskHooks,
    ) -> Result<String, ErError> {
        self.start_with(root, commit, host, hooks, Arc::new(LocalJobSink))
    }

    pub(crate) fn start_with(
        &self,
        root: &str,
        commit: &str,
        host: &TaskHost,
        hooks: &TaskHooks,
        sink: Arc<dyn JobSink>,
    ) -> Result<String, ErError> {
        let (request, oid) = self.request(root)?;
        if commit.is_empty() || (commit != oid && commit != short(&oid)) {
            self.recheck(root);
            return Err(refused(
                "Repo setup: the plan changed; look again before starting",
            ));
        }
        let id = super::start_with(
            host,
            hooks,
            request,
            Some(oid),
            sink,
            self.arch.clone().unwrap_or_default(),
        )?;
        let mut held = self.lock();
        if let Some(state) = held.repos.get_mut(root) {
            state.run = Some(SetupRunState::Running(id.clone()));
            state.dismissed = true;
        }
        self.moved(held);
        self.tasks_moved(&host.rows());
        Ok(id)
    }

    pub fn read_again(
        &self,
        root: &str,
        host: &TaskHost,
        hooks: &TaskHooks,
    ) -> Result<String, ErError> {
        self.read_again_with(root, host, hooks, crate::front_end::github::graphql_left)
    }

    pub(crate) fn read_again_with(
        &self,
        root: &str,
        host: &TaskHost,
        hooks: &TaskHooks,
        github_left: fn() -> Option<(u64, u64)>,
    ) -> Result<String, ErError> {
        let (request, _) = self.request(root)?;
        let id = super::start_feedback_with(host, hooks, request, github_left)?;
        let mut held = self.lock();
        if let Some(state) = held.repos.get_mut(root) {
            state.run = Some(SetupRunState::Running(id.clone()));
        }
        self.moved(held);
        self.tasks_moved(&host.rows());
        Ok(id)
    }

    pub fn offers(&self, root: &str) -> bool {
        let held = self.lock();
        held.repos
            .get(root)
            .is_some_and(|state| match (&state.run, &state.check) {
                (None, SetupCheck::Ready(facts)) => !state.dismissed && suggests(facts),
                _ => false,
            })
    }

    fn request(&self, root: &str) -> Result<(SetupRequest, String), ErError> {
        let held = self.lock();
        let state = held.repos.get(root);
        let rechecking = held.checking.contains_key(root);
        match state.map(|state| (&state.check, &state.run)) {
            Some((_, Some(SetupRunState::Running(_)))) => {
                Err(refused("Repo setup is already running for this repository"))
            }
            Some((SetupCheck::Ready(_), _)) if rechecking => Err(refused(
                "Repo setup is still checking this repository; try again in a moment",
            )),
            Some((SetupCheck::Ready(facts), _)) => {
                Ok((facts.plan.request.clone(), facts.plan.commit.clone()))
            }
            Some((SetupCheck::Unavailable { detail, .. }, _)) => {
                Err(refused(format!("Repo setup is not available: {detail}")))
            }
            Some((SetupCheck::Checking, _)) | None => Err(refused(
                "Repo setup is still checking this repository; try again in a moment",
            )),
        }
    }

    pub fn tasks_moved(&self, rows: &[TaskJob]) {
        let mut finished = Vec::new();
        let mut held = self.lock();
        for (root, state) in &mut held.repos {
            let Some(SetupRunState::Running(id)) = &state.run else {
                continue;
            };
            let row = rows
                .iter()
                .find(|row| &row.id == id && row.kind == SETUP_TASK_KIND);
            let next = match row.map(|row| (row.status.as_str(), row.error.clone())) {
                Some(("done", _)) => SetupRunState::Done(id.clone()),
                Some(("failed" | "cancelled", error)) => SetupRunState::Failed {
                    id: id.clone(),
                    error: error.unwrap_or_else(|| "the setup task stopped".into()),
                },
                Some(_) => continue,
                None => SetupRunState::Failed {
                    id: id.clone(),
                    error: "the setup task ended before it reported".into(),
                },
            };
            state.run = Some(next);
            finished.push(root.clone());
        }
        if finished.is_empty() {
            return;
        }
        self.moved(held);
        for root in finished {
            self.recheck(&root);
        }
    }
}

fn suggests(facts: &SetupFacts) -> bool {
    match facts.staleness {
        SetupStaleness::NeverSetUp => true,
        SetupStaleness::Stale(_) => facts.suggest.suggest_on_instruction_files,
        SetupStaleness::Current => false,
    }
}

fn suggestion(facts: &SetupFacts) -> Option<(SetupRequest, ActivityEntry)> {
    use crate::knowledge::suggest;
    let SetupStaleness::Stale(stale) = &facts.staleness else {
        return None;
    };
    if !facts.suggest.suggest_on_instruction_files {
        return None;
    }
    let subjects = suggest::ids(
        stale
            .added
            .iter()
            .chain(&stale.changed)
            .chain(&stale.removed)
            .cloned(),
    );
    let entry = suggest::suggestion(
        ActivityArea::Setup,
        suggest::SETUP_OFFERED,
        suggest::INSTRUCTION_FILES,
        subjects,
    );
    Some((facts.plan.request.clone(), entry))
}

pub fn check_repo(ports: &Ports, root: &str, suggest: RepoSetupConfig) -> SetupCheck {
    match facts(ports, root, suggest) {
        Ok(facts) => SetupCheck::Ready(Box::new(facts)),
        Err(error) => SetupCheck::Unavailable {
            reason: error.to_string(),
            detail: format!("{error:#}"),
        },
    }
}

fn facts(ports: &Ports, root: &str, suggest: RepoSetupConfig) -> anyhow::Result<SetupFacts> {
    let plan = plan(ports, root)?;
    let store = er_store::layout::store();
    let request = &plan.request;
    let staleness = repo_setup_staleness(
        &*ports.git,
        &store,
        &ProfileSource {
            repo_root: &request.repo_root,
            rev: &plan.commit,
            owner: &request.owner,
            repo: &request.repo,
        },
    )?;
    let summary = load_repo_profile(&request.owner, &request.repo, &store)
        .map(|profile| summary(ports, &store, request, &profile));
    let dismissed = load_setup_dismissal(&request.owner, &request.repo, &store).is_some();
    let last_run = last_run(&store, &request.owner, &request.repo);
    let stale_threshold_pct = stale_threshold_pct(&store, &request.owner, &request.repo);
    Ok(SetupFacts {
        plan,
        staleness,
        dismissed,
        summary,
        last_run,
        suggest,
        stale_threshold_pct,
    })
}

fn stale_threshold_pct(store: &ArtifactStore, owner: &str, repo: &str) -> u8 {
    er_store::kinds::knowledge::load_knowledge(owner, repo, store).map_or(
        er_core::knowledge::DEFAULT_STALE_THRESHOLD_PCT,
        |knowledge| knowledge.settings.stale_threshold_pct,
    )
}

fn settings_wire(facts: &SetupFacts) -> wire::RepoSetupSettings {
    wire::RepoSetupSettings {
        stale_threshold_pct: u32::from(facts.stale_threshold_pct),
        suggest_on_instruction_files: facts.suggest.suggest_on_instruction_files,
        suggest_on_out_of_date_docs: facts.suggest.suggest_on_out_of_date_docs,
        suggest_on_flagged_docs: facts.suggest.suggest_on_flagged_docs,
        github_feedback_agent_pass: facts.suggest.github_feedback_agent_pass,
    }
}

pub fn last_run(store: &ArtifactStore, owner: &str, repo: &str) -> Option<wire::SetupRunSummary> {
    let journal = er_store::kinds::activity::load_journal(owner, repo, store)?;
    journal.entries.iter().rev().find_map(run_summary)
}

fn run_summary(entry: &ActivityEntry) -> Option<wire::SetupRunSummary> {
    let ActivityTrigger::SetupRun { run } = &entry.trigger else {
        return None;
    };
    if entry.area != ActivityArea::Setup {
        return None;
    }
    Some(wire::SetupRunSummary {
        run_id: run.clone(),
        entry_id: entry.id.clone(),
        at: entry.at.clone(),
        result: crate::activity::resource::wire_result(&entry.result)?,
        wrote: entry.change.subjects.clone(),
        steps: entry
            .steps
            .iter()
            .filter_map(|step| {
                let result = match step.result {
                    StepResult::Done => wire::SetupStepResult::Done,
                    StepResult::Unchanged => wire::SetupStepResult::Unchanged,
                    StepResult::Skipped => wire::SetupStepResult::Skipped,
                    StepResult::Failed => wire::SetupStepResult::Failed,
                    StepResult::Unknown(_) => return None,
                };
                let (note, action) = step_offer(step, result);
                Some(wire::SetupRunStep {
                    note,
                    action,
                    step: step.step.clone(),
                    agent: step.agent.clone(),
                    wrote: step.wrote.clone(),
                    took_ms: step.took_ms,
                    result,
                })
            })
            .collect(),
    })
}

fn step_offer(
    step: &er_core::activity::ActivityStep,
    result: wire::SetupStepResult,
) -> (Option<String>, Option<String>) {
    use super::github_feedback::{note_text, READ_AGAIN_ACTION};
    match step.step.as_str() {
        super::STEP_MAP if result == wire::SetupStepResult::Skipped => (
            Some(super::MAP_RUNTIME_NOTE.to_string()),
            Some(crate::arch::IMPORT_ACTION.to_string()),
        ),
        super::STEP_GITHUB_FEEDBACK => (
            step.note.as_deref().and_then(note_text).map(str::to_string),
            Some(READ_AGAIN_ACTION.to_string()),
        ),
        super::STEP_GITHUB_REPLIES => (
            step.note
                .as_deref()
                .and_then(crate::agent_jobs::feedback_condense::note_text)
                .map(str::to_string),
            None,
        ),
        _ => (None, None),
    }
}

fn instructions(facts: &SetupFacts) -> Vec<wire::RepoSetupInstruction> {
    use wire::RepoSetupInstructionStatus as Status;
    let stale = match &facts.staleness {
        SetupStaleness::Stale(stale) => Some(stale),
        SetupStaleness::NeverSetUp | SetupStaleness::Current => None,
    };
    let never = matches!(facts.staleness, SetupStaleness::NeverSetUp);
    let named = |list: Option<&Vec<String>>, path: &str| {
        list.is_some_and(|list| list.iter().any(|p| p == path))
    };
    let mut held: Vec<wire::RepoSetupInstruction> = facts
        .plan
        .instruction_files
        .iter()
        .chain(&facts.plan.left_out)
        .map(|path| wire::RepoSetupInstruction {
            path: path.clone(),
            status: if never || named(stale.map(|s| &s.added), path) {
                Status::Added
            } else if named(stale.map(|s| &s.changed), path) {
                Status::Changed
            } else {
                Status::Current
            },
        })
        .collect();
    held.extend(
        stale
            .map(|stale| stale.removed.clone())
            .unwrap_or_default()
            .into_iter()
            .map(|path| wire::RepoSetupInstruction {
                path,
                status: Status::Removed,
            }),
    );
    held.sort_by(|a, b| a.path.cmp(&b.path));
    held
}

fn summary(
    ports: &Ports,
    store: &ArtifactStore,
    request: &SetupRequest,
    profile: &RepoProfile,
) -> wire::RepoSetupSummary {
    let memory = load_memory(&request.owner, &request.repo, store)
        .map(|memory| memory.entries)
        .unwrap_or_default()
        .into_iter()
        .filter(|entry| entry.source == MemorySource::Setup)
        .map(|entry| {
            let (file, rule_key) = match entry.origin {
                MemoryOrigin::Setup { file, rule_key, .. } => (file, rule_key),
                _ => (String::new(), String::new()),
            };
            wire::RepoSetupMemory {
                file,
                rule_key,
                text: entry.text,
                enabled: entry.enabled,
            }
        })
        .collect();
    let rules_key = er_git::slug::rules_key(&*ports.git, &request.repo_root, None);
    let table = load_risk_rules_artifact(&rules_key, store).map(|held| held.table);
    let commands = |commands: &[er_core::repo_profile::ProfileCommand]| {
        commands.iter().map(|c| c.command.clone()).collect()
    };
    wire::RepoSetupSummary {
        languages: profile.languages.clone(),
        frameworks: profile.frameworks.clone(),
        build_commands: commands(&profile.build_commands),
        test_commands: commands(&profile.test_commands),
        instruction_files: profile
            .instruction_files
            .iter()
            .map(|file| file.path.clone())
            .collect(),
        memory,
        risk_default: table.as_ref().and_then(|table| table.default.clone()),
        risk_rules: table
            .map(|table| {
                table
                    .rules
                    .into_iter()
                    .map(|(pattern, rule)| wire::RepoSetupRiskRule {
                        pattern,
                        tier: rule.tier,
                        label: rule.label,
                    })
                    .collect()
            })
            .unwrap_or_default(),
        rules_key,
    }
}

pub fn view(root: &str, state: Option<&RepoSetupState>) -> wire::RepoSetup {
    let Some(state) = state else {
        return wire::RepoSetup {
            root: root.to_string(),
            ..wire::RepoSetup::default()
        };
    };
    let facts = match &state.check {
        SetupCheck::Ready(facts) => Some(&**facts),
        SetupCheck::Checking | SetupCheck::Unavailable { .. } => None,
    };
    let (status, reason, detail, task_id) = status_of(state);
    let offer = offered(status, state.dismissed) && facts.is_none_or(suggests);
    wire::RepoSetup {
        root: root.to_string(),
        status,
        reason,
        detail,
        offer,
        plan: facts.map(plan_wire),
        task_id,
        summary: facts.and_then(|facts| facts.summary.clone()),
        last_run: facts.and_then(|facts| facts.last_run.clone()),
        instructions: facts.map(instructions).unwrap_or_default(),
        settings: facts.map(settings_wire),
    }
}

type StatusOf = (
    wire::RepoSetupStatus,
    Option<String>,
    Option<String>,
    Option<String>,
);

fn status_of(state: &RepoSetupState) -> StatusOf {
    use wire::RepoSetupStatus as S;
    match (&state.run, &state.check) {
        (Some(SetupRunState::Running(id)), _) => (S::Running, None, None, Some(id.clone())),
        (Some(SetupRunState::Done(id)), _) => (S::Done, None, None, Some(id.clone())),
        (Some(SetupRunState::Failed { id, error }), _) => {
            (S::Failed, Some(error.clone()), None, Some(id.clone()))
        }
        (None, SetupCheck::Checking) => (S::Checking, None, None, None),
        (None, SetupCheck::Unavailable { reason, detail }) => (
            S::Unavailable,
            Some(reason.clone()),
            Some(detail.clone()),
            None,
        ),
        (None, SetupCheck::Ready(facts)) => (
            match facts.staleness {
                SetupStaleness::NeverSetUp => S::NeverSetUp,
                SetupStaleness::Stale(_) => S::Stale,
                SetupStaleness::Current => S::Current,
            },
            None,
            None,
            None,
        ),
    }
}

fn offered(status: wire::RepoSetupStatus, dismissed: bool) -> bool {
    !dismissed
        && matches!(
            status,
            wire::RepoSetupStatus::NeverSetUp | wire::RepoSetupStatus::Stale
        )
}

fn plan_wire(facts: &SetupFacts) -> wire::RepoSetupPlan {
    let plan = &facts.plan;
    let stale = match &facts.staleness {
        SetupStaleness::Stale(stale) => stale.clone(),
        SetupStaleness::NeverSetUp | SetupStaleness::Current => StaleFiles::default(),
    };
    wire::RepoSetupPlan {
        repo: plan.request.name(),
        default_branch: plan.request.default_branch.clone(),
        commit: short(&plan.commit).to_string(),
        agent_calls: u32::try_from(plan.agent_calls(&facts.suggest, super::FeedbackChoice::Config))
            .unwrap_or(u32::MAX),
        github_calls: u32::try_from(
            plan.github_calls(&facts.suggest, super::FeedbackChoice::Config),
        )
        .unwrap_or(u32::MAX),
        instruction_files: plan.instruction_files.clone(),
        left_out: plan.left_out.clone(),
        added: stale.added,
        changed: stale.changed,
        removed: stale.removed,
        unchanged: plan.unchanged,
    }
}

#[cfg(test)]
mod tests;
