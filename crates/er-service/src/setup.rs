use std::collections::{BTreeMap, HashMap};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use anyhow::Context;
use er_agent::agent_log::{log_job_progress, AgentLogEntry, AgentLogSource};
use er_agent::agent_run::AgentRunHandle;
use er_agent::job::{JobProgress, RetryPolicy};
use er_agent::jobs::{JobLimits, JobSink, LocalJobSink};
use er_agent::prompts;
use er_core::activity::{
    ActivityArea, ActivityChange, ActivityEntry, ActivityResult, ActivityStep, StepResult,
};
use er_core::config::{AiSelection, ErConfig, RepoSetupConfig};
use er_core::knowledge::{KnowledgeArtifact, KnowledgeDoc};
use er_core::memory::{replace_source, MemorySource};
use er_core::repo_profile::{InstructionFile, RepoProfile};
use er_core::setup_digest::{parse_setup_digest, SetupDigest, MAX_DIGEST_INPUT_BYTES};
use er_core::slug::repo_name;
use er_core::task_target::BackgroundTaskTarget;
use er_git::Git;
use er_github::ports::Ports;
use er_github::GitHub;
use er_protocol::{ErError, TaskJob};
use er_store::kinds::memory::memory_present;
use er_store::kinds::repo_profile::{load_repo_profile, read_repo_profile, ProfileState};
use er_store::kinds::repo_txn::{with_repo_lock, RepoTxn};
use er_store::kinds::risk_rules::load_risk_rules_artifact;
use er_store::ArtifactStore;
use er_store::Unreadable;

use crate::activity::{
    DISMISSAL_SUBJECT, KNOWLEDGE_SUBJECT, MEMORY_SUBJECT, PROFILE_SUBJECT, RISK_RULES_SUBJECT,
};
use crate::agent_jobs::agent_prompt::AgentPromptRun;
use crate::agent_jobs::cost::estimate_prompt_cost_usd;
use crate::agent_jobs::feedback_condense::Admitted;
use crate::agent_jobs::job_staging::JobStaging;
use crate::agent_jobs::stage_job::{StageJob, StageJobRequest};
use crate::arch::{ArchRunner, Extracted};
use crate::knowledge::parts::part_routes;
use crate::knowledge::setup_docs::{
    holds_replaceable, listed_parts, parse_setup_docs, profile_facts, replace_setup_docs, SetupDocs,
};
use crate::repo_profile::{scan_repo_with_texts, ProfileSource};
use crate::tasks::{self, refused, TaskHooks, TaskHost};

pub mod github_feedback;
pub mod offer;
pub mod undo;

use undo::SetupBefore;

const PROGRESS_CAPACITY: usize = 256;

pub const STEP_READ: &str = "read_repo";
pub const STEP_MAP: &str = "extract_map";
pub const STEP_DIGEST: &str = "digest_instructions";
pub const STEP_RANK: &str = "rank_risk_rules";
pub const STEP_WRITE: &str = "write_results";
pub const STEP_CLEAR: &str = "clear_not_now";
pub const STEP_GITHUB_FEEDBACK: &str = "read_github_feedback";
pub const STEP_GITHUB_REPLIES: &str = "condense_github_replies";
pub const MAP_SUBJECT: &str = "arch_map";
pub const MAP_RUNTIME_NOTE: &str = "needs Node 18+ or Bun";

#[derive(Debug, Default)]
struct Steps(Vec<ActivityStep>);

impl Steps {
    fn add(
        &mut self,
        step: &str,
        agent: Option<&str>,
        started: std::time::Instant,
        result: StepResult,
        wrote: &[&str],
    ) {
        self.0.push(ActivityStep {
            wrote: wrote.iter().map(|subject| (*subject).to_string()).collect(),
            took_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
            ..ActivityStep::new(step, agent.map(str::to_string), result)
        });
    }

    fn push(&mut self, step: ActivityStep) {
        self.0.push(step);
    }
}

fn changed_or_not(wrote: &[&str]) -> StepResult {
    if wrote.is_empty() {
        StepResult::Unchanged
    } else {
        StepResult::Done
    }
}

pub(crate) fn agent_name(run: &SetupRun<'_>) -> String {
    let raw = run.selection.provider_id.clone().unwrap_or_else(|| {
        let command = &run.config.agent.command;
        command.rsplit('/').next().unwrap_or(command).to_string()
    });
    er_core::agent_text::item_id(&raw).map_or_else(|_| "agent".to_string(), str::to_string)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetupRequest {
    pub repo_root: String,
    pub default_branch: String,
    pub owner: String,
    pub repo: String,
    pub er_dir: String,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum FeedbackChoice {
    #[default]
    Config,
    On,
    Off,
    Only,
}

impl FeedbackChoice {
    pub fn reads(self, setup: &RepoSetupConfig, first_setup: bool) -> bool {
        match self {
            Self::On | Self::Only => true,
            Self::Off => false,
            Self::Config => setup.github_feedback && first_setup,
        }
    }

    fn row(self, setup: &RepoSetupConfig, first_setup: bool) -> bool {
        match self {
            Self::Config => first_setup,
            Self::On | Self::Off | Self::Only => self.reads(setup, first_setup),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SetupOutcome {
    Unchanged,
    Written(SetupWrites),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetupWrites {
    pub entries: usize,
    pub dropped: usize,
    pub docs: usize,
    pub memory: bool,
    pub profile: bool,
    pub feedback: usize,
    pub before: Box<SetupBefore>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetupPlan {
    pub request: SetupRequest,
    pub commit: String,
    pub instruction_files: Vec<String>,
    pub left_out: Vec<String>,
    pub unchanged: bool,
    pub first_setup: bool,
}

impl SetupPlan {
    pub fn github_calls(&self, setup: &RepoSetupConfig, choice: FeedbackChoice) -> usize {
        if choice.reads(setup, self.first_setup) {
            github_feedback::estimate(setup.feedback_prs())
        } else {
            0
        }
    }

    pub fn agent_calls(&self, setup: &RepoSetupConfig, choice: FeedbackChoice) -> usize {
        let pass =
            usize::from(setup.github_feedback_agent_pass && choice.reads(setup, self.first_setup));
        if choice == FeedbackChoice::Only {
            pass
        } else if self.unchanged {
            0
        } else if self.instruction_files.is_empty() {
            1 + pass
        } else {
            2 + pass
        }
    }
}

pub struct SetupRun<'a> {
    pub request: &'a SetupRequest,
    pub git: &'a Arc<dyn Git>,
    pub github: &'a Arc<dyn GitHub>,
    pub store: &'a ArtifactStore,
    pub arch: &'a ArchRunner,
    pub config: &'a ErConfig,
    pub selection: &'a AiSelection,
    pub sink: &'a dyn JobSink,
    pub handle: Arc<AgentRunHandle>,
    pub log: &'a Sender<AgentLogEntry>,
    pub priced: &'a dyn Fn(Option<f32>),
    pub feedback: FeedbackChoice,
    pub github_left: &'a dyn Fn() -> Option<(u64, u64)>,
}

impl SetupRequest {
    fn check(&self) -> Result<(), ErError> {
        if self.repo_root.trim().is_empty() {
            return Err(refused(
                "Open a repository first — there is nothing to set up",
            ));
        }
        if self.owner.trim().is_empty() || self.repo.trim().is_empty() {
            return Err(refused("Setup needs the repository's owner and name"));
        }
        if self.default_branch.trim().is_empty() {
            return Err(refused("Setup needs the repository's default branch"));
        }
        if self.er_dir.trim().is_empty() {
            return Err(refused("Setup needs a bucket to run in"));
        }
        Ok(())
    }

    fn name(&self) -> String {
        repo_name(&self.owner, &self.repo)
    }

    pub fn target(&self) -> BackgroundTaskTarget {
        BackgroundTaskTarget {
            repo_root: self.repo_root.clone(),
            er_dir: self.er_dir.clone(),
            branch_label: self.name(),
            base_branch: self.default_branch.clone(),
            scope: prompts::SETUP_TASK_KIND.to_string(),
            pr_number: None,
            remote_repo: None,
            managed_local: true,
        }
    }
}

pub fn plan(ports: &Ports, dir: &str) -> anyhow::Result<SetupPlan> {
    let repo_root = ports
        .git
        .repo_root_in(dir)
        .map_err(|error| anyhow::Error::msg(error.to_string()))
        .with_context(|| format!("{dir} is not a git repository"))?;
    let (owner, repo) = ports
        .github
        .get_repo_info(&*ports.git, &repo_root)
        .map_err(|error| anyhow::Error::msg(error.to_string()))
        .context("cannot tell which GitHub repository this is")?;
    let default_branch = default_branch(&*ports.git, &repo_root)?;
    let er_dir =
        crate::tab_identity::local_branch_bucket_dir(&*ports.git, &repo_root, &default_branch)
            .to_string_lossy()
            .into_owned();
    let request = SetupRequest {
        repo_root,
        default_branch,
        owner,
        repo,
        er_dir,
    };
    request
        .check()
        .map_err(|error| anyhow::anyhow!(error.message))?;
    let commit = ports
        .git
        .rev_parse_commit(&request.repo_root, &request.default_branch)
        .map_err(|error| {
            anyhow::anyhow!("{} does not name a commit: {error}", request.default_branch)
        })?;
    let scanned = scan_repo_with_texts(
        &*ports.git,
        &ProfileSource {
            repo_root: &request.repo_root,
            rev: &commit,
            owner: &request.owner,
            repo: &request.repo,
        },
        MAX_DIGEST_INPUT_BYTES,
    )?;
    let rules_key = er_git::slug::rules_key(&*ports.git, &request.repo_root, None);
    let store = er_store::layout::store();
    let unchanged = is_current(&store, &request, &scanned.profile, &rules_key)?;
    let first_setup = first_setup(&store, &request);
    let (sent, left_out): (Vec<_>, Vec<_>) = scanned
        .profile
        .instruction_files
        .iter()
        .map(|file| file.path.clone())
        .partition(|path| scanned.instruction_texts.contains_key(path));
    Ok(SetupPlan {
        request,
        commit,
        instruction_files: sent,
        left_out,
        unchanged,
        first_setup,
    })
}

fn first_setup(store: &ArtifactStore, request: &SetupRequest) -> bool {
    load_repo_profile(&request.owner, &request.repo, store).is_none()
}

pub(crate) fn default_branch(git: &dyn Git, repo_root: &str) -> anyhow::Result<String> {
    let symref = git
        .for_each_ref(
            repo_root,
            "%(symref:short)",
            None,
            "refs/remotes/origin/HEAD",
        )
        .unwrap_or_default();
    if let Some(name) = symref
        .trim()
        .strip_prefix("origin/")
        .filter(|n| !n.is_empty())
    {
        let local = git.show_ref_verify(repo_root, &format!("refs/heads/{name}"));
        return Ok(if local.unwrap_or(false) {
            name.to_string()
        } else {
            format!("origin/{name}")
        });
    }
    for name in ["main", "master"] {
        if git
            .show_ref_verify(repo_root, &format!("refs/heads/{name}"))
            .unwrap_or(false)
        {
            return Ok(name.to_string());
        }
    }
    anyhow::bail!(
        "cannot tell the default branch: origin/HEAD is not set and there is no local main or master (try `git remote set-head origin --auto`)"
    )
}

pub fn run_headless(
    ports: &Ports,
    plan: &SetupPlan,
    feedback: FeedbackChoice,
    progress: &(dyn Fn(&str) + Sync),
) -> anyhow::Result<SetupOutcome> {
    let (config, load_error) = crate::config::load_global_config_checked();
    if let Some(error) = load_error {
        anyhow::bail!("{}", error.banner());
    }
    run_headless_with(
        ports,
        plan,
        &Headless {
            config: &config,
            sink: &LocalJobSink,
            arch: &ArchRunner::new(),
            feedback,
            github_left: &crate::front_end::github::graphql_left,
        },
        progress,
    )
}

pub(crate) struct Headless<'a> {
    pub config: &'a ErConfig,
    pub sink: &'a dyn JobSink,
    pub arch: &'a ArchRunner,
    pub feedback: FeedbackChoice,
    pub github_left: &'a dyn Fn() -> Option<(u64, u64)>,
}

pub(crate) fn run_headless_with(
    ports: &Ports,
    plan: &SetupPlan,
    headless: &Headless<'_>,
    progress: &(dyn Fn(&str) + Sync),
) -> anyhow::Result<SetupOutcome> {
    let Headless {
        config,
        sink,
        arch,
        feedback,
        github_left,
    } = *headless;
    let selection = crate::runs::selection(config);
    let store = er_store::layout::store();
    std::thread::scope(|scope| {
        let (log, lines) = std::sync::mpsc::channel::<AgentLogEntry>();
        scope.spawn(move || {
            for line in lines {
                if matches!(line.source, AgentLogSource::Status) {
                    progress(&line.text);
                }
            }
        });
        let run = SetupRun {
            request: &plan.request,
            git: &ports.git,
            github: &ports.github,
            store: &store,
            arch,
            config,
            selection: &selection,
            sink,
            handle: AgentRunHandle::new(),
            log: &log,
            priced: &|_| {},
            feedback,
            github_left,
        };
        let outcome = if feedback == FeedbackChoice::Only {
            run_feedback_again(&run)
        } else {
            run_setup_at(&run, &plan.commit)
        };
        drop(log);
        outcome
    })
}

pub fn start(host: &TaskHost, hooks: &TaskHooks, request: SetupRequest) -> Result<String, ErError> {
    request.check()?;
    start_with(
        host,
        hooks,
        request,
        None,
        Arc::new(LocalJobSink),
        ArchRunner::new(),
    )
}

pub(crate) fn start_with(
    host: &TaskHost,
    hooks: &TaskHooks,
    request: SetupRequest,
    oid: Option<String>,
    sink: Arc<dyn JobSink>,
    arch: ArchRunner,
) -> Result<String, ErError> {
    spawn_run(
        host,
        hooks,
        request,
        SetupJob::Full(oid),
        sink,
        arch,
        crate::front_end::github::graphql_left,
    )
}

pub(crate) fn start_feedback_with(
    host: &TaskHost,
    hooks: &TaskHooks,
    request: SetupRequest,
    github_left: fn() -> Option<(u64, u64)>,
) -> Result<String, ErError> {
    spawn_run(
        host,
        hooks,
        request,
        SetupJob::Feedback,
        Arc::new(LocalJobSink),
        ArchRunner::new(),
        github_left,
    )
}

enum SetupJob {
    Full(Option<String>),
    Feedback,
}

fn spawn_run(
    host: &TaskHost,
    hooks: &TaskHooks,
    request: SetupRequest,
    job: SetupJob,
    sink: Arc<dyn JobSink>,
    arch: ArchRunner,
    github_left: fn() -> Option<(u64, u64)>,
) -> Result<String, ErError> {
    request.check()?;
    let config = (hooks.config)();
    let selection = crate::runs::selection(&config);
    let ports = hooks.ports.clone();
    let tasks = host.clone();
    let target = request.target();
    let (id_tx, id_rx) = std::sync::mpsc::channel::<String>();
    let id = tasks::hold_agent(host, hooks, target, prompts::SETUP_TASK_KIND, move |log| {
        let handle = AgentRunHandle::new();
        let control = Arc::clone(&handle);
        let (done, result) = std::sync::mpsc::channel();
        std::thread::Builder::new()
            .spawn(move || {
                let id = id_rx.recv().ok();
                let priced = |cost| {
                    if let Some(id) = &id {
                        tasks.price(id, cost);
                    }
                };
                let store = er_store::layout::store();
                let run = SetupRun {
                    request: &request,
                    git: &ports.git,
                    github: &ports.github,
                    store: &store,
                    arch: &arch,
                    config: &config,
                    selection: &selection,
                    sink: &*sink,
                    handle: control,
                    log: &log,
                    priced: &priced,
                    feedback: FeedbackChoice::Config,
                    github_left: &github_left,
                };
                let outcome = match &job {
                    SetupJob::Full(Some(oid)) => run_setup_at(&run, oid),
                    SetupJob::Full(None) => run_setup(&run),
                    SetupJob::Feedback => run_feedback_again(&run),
                };
                if let Ok(outcome) = &outcome {
                    status(&log, outcome_line(outcome));
                    if let Some(id) = &id {
                        let wrote = matches!(outcome, SetupOutcome::Written(_));
                        lock_wrote().insert(id.clone(), wrote);
                    }
                }
                let _ = done.send(outcome.map(drop));
            })
            .context("start the setup worker")?;
        Ok(AgentPromptRun {
            run: handle,
            result,
            cost_usd_est: None,
        })
    })
    .map_err(refused)?;
    let _ = id_tx.send(id.clone());
    Ok(id)
}

pub fn take_committed_setup(row: &TaskJob) -> bool {
    row.kind == prompts::SETUP_TASK_KIND
        && row.status == "done"
        && lock_wrote().remove(&row.id).unwrap_or(false)
}

fn lock_wrote() -> std::sync::MutexGuard<'static, HashMap<String, bool>> {
    static WROTE: OnceLock<Mutex<HashMap<String, bool>>> = OnceLock::new();
    WROTE
        .get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
}

pub fn run_setup(run: &SetupRun<'_>) -> anyhow::Result<SetupOutcome> {
    let request = run.request;
    request
        .check()
        .map_err(|error| anyhow::anyhow!(error.message))?;
    let oid = run
        .git
        .rev_parse_commit(&request.repo_root, &request.default_branch)
        .map_err(|error| {
            anyhow::anyhow!(
                "setup: {} does not name a commit: {error}",
                request.default_branch
            )
        })?;
    run_setup_at(run, &oid)
}

pub(crate) fn run_setup_at(run: &SetupRun<'_>, oid: &str) -> anyhow::Result<SetupOutcome> {
    let run_id = format!("setup-{}", er_core::clock::now_epoch_ms());
    let mut steps = Steps::default();
    let outcome = write_setup(run, oid, &run_id, &mut steps)?;
    let request = run.request;
    let dismissed = er_store::kinds::setup_dismissal::setup_dismissal_present(
        &request.owner,
        &request.repo,
        run.store,
    );
    if outcome == SetupOutcome::Unchanged && dismissed {
        with_repo_lock(run.store, &request.owner, &request.repo, |txn| {
            let started = std::time::Instant::now();
            let cleared = clear_dismissal(run, txn);
            let wrote: Vec<&str> = cleared.then_some(DISMISSAL_SUBJECT).into_iter().collect();
            steps.add(STEP_CLEAR, None, started, changed_or_not(&wrote), &wrote);
            journal_setup(
                run,
                txn,
                &run_id,
                wrote,
                std::mem::take(&mut steps.0),
                &SetupBefore::default(),
            );
            anyhow::Ok(())
        })
        .unwrap_or_else(|error| {
            status(
                run.log,
                format!("setup: could not clear the earlier \"Not now\": {error:#}"),
            );
        });
    }
    Ok(outcome)
}

fn clear_dismissal(run: &SetupRun<'_>, txn: &RepoTxn<'_>) -> bool {
    txn.clear_setup_dismissal().unwrap_or_else(|error| {
        status(
            run.log,
            format!("setup: could not clear the earlier \"Not now\": {error:#}"),
        );
        false
    })
}

fn journal_setup<'a>(
    run: &SetupRun<'_>,
    txn: &RepoTxn<'_>,
    run_id: &str,
    changed: impl IntoIterator<Item = &'a str>,
    steps: Vec<ActivityStep>,
    before: &SetupBefore,
) {
    let subjects: Vec<String> = changed.into_iter().map(str::to_string).collect();
    if subjects.is_empty() {
        return;
    }
    let entry = ActivityEntry {
        steps,
        undo: undoable(run, before),
        written_hash: (!before.is_empty()).then(|| before.written_hash()),
        ..ActivityEntry::new(
            ActivityArea::Setup,
            ActivityChange::new("setup_written", subjects),
            crate::activity::setup_run(run_id),
            ActivityResult::Applied,
        )
    };
    if let Some(missed) = crate::activity::journal_in(txn, entry) {
        status(run.log, format!("setup: {missed}"));
    }
}

fn undoable(run: &SetupRun<'_>, before: &SetupBefore) -> Option<er_core::activity::UndoSnapshot> {
    if before.past_cap() {
        status(
            run.log,
            "setup: this run can't be undone: what it replaced is past the undo snapshot's size cap"
                .to_string(),
        );
    }
    before.snapshot()
}

fn write_setup(
    run: &SetupRun<'_>,
    oid: &str,
    run_id: &str,
    steps: &mut Steps,
) -> anyhow::Result<SetupOutcome> {
    let request = run.request;
    request
        .check()
        .map_err(|error| anyhow::anyhow!(error.message))?;
    status(
        run.log,
        format!(
            "setup: reading {} at {}",
            request.default_branch,
            short(oid)
        ),
    );
    let started = std::time::Instant::now();
    let source = ProfileSource {
        repo_root: &request.repo_root,
        rev: oid,
        owner: &request.owner,
        repo: &request.repo,
    };
    let scanned = scan_repo_with_texts(&**run.git, &source, MAX_DIGEST_INPUT_BYTES)?;
    let profile = scanned.profile;
    let rules_key = er_git::slug::rules_key(&**run.git, &request.repo_root, None);
    let first = first_setup(run.store, request);
    if is_current(run.store, request, &profile, &rules_key)? {
        steps.add(STEP_READ, None, started, StepResult::Unchanged, &[]);
        return Ok(SetupOutcome::Unchanged);
    }
    steps.add(STEP_READ, None, started, StepResult::Done, &[]);
    let mapped = extract_map(run, oid, steps);
    stop_if_cancelled(run)?;
    let agent = agent_name(run);
    let sent: Vec<InstructionFile> = profile
        .instruction_files
        .iter()
        .filter(|file| scanned.instruction_texts.contains_key(&file.path))
        .cloned()
        .collect();
    let left_out: Vec<&str> = profile
        .instruction_files
        .iter()
        .filter(|file| !scanned.instruction_texts.contains_key(&file.path))
        .map(|file| file.path.as_str())
        .collect();
    if !left_out.is_empty() {
        status(
            run.log,
            format!(
                "setup: {} instruction files are past the digest's size cap and not read: {}",
                left_out.len(),
                left_out.join(", ")
            ),
        );
    }
    let staging = stage_instruction_files(&scanned.instruction_texts)?;
    let parts = map_parts(run, oid);
    let facts = profile_facts(&profile);
    let mut prompt_bytes = 0;
    let digest_job = match &staging {
        Some(staging) => {
            let paths: Vec<String> = sent.iter().map(|file| file.path.clone()).collect();
            let prompt = prompts::build_setup_digest_prompt(
                &request.name(),
                &paths,
                &prompts::SetupDocsBrief {
                    facts: &facts,
                    parts: &parts,
                },
            );
            prompt_bytes += prompt.len();
            Some(prepare(
                run,
                prompts::SETUP_DIGEST_TASK_KIND,
                prompt,
                Some(staging.path()),
            )?)
        }
        None => None,
    };
    let importance_prompt = prompts::build_importance_prompt(&rules_key, &request.repo_root);
    prompt_bytes += importance_prompt.len();
    (run.priced)(estimate_prompt_cost_usd(
        run.config,
        run.selection,
        prompt_bytes,
    ));
    let importance_job = prepare(run, prompts::IMPORTANCE_TASK_KIND, importance_prompt, None)?;
    stop_if_cancelled(run)?;
    let started = std::time::Instant::now();
    let (digest, drafted) = match digest_job {
        Some(job) => {
            let read = digest(run, job, &sent, &parts, oid)?;
            steps.add(STEP_DIGEST, Some(&agent), started, StepResult::Done, &[]);
            read
        }
        None => {
            steps.add(STEP_DIGEST, None, started, StepResult::Skipped, &[]);
            (
                SetupDigest {
                    entries: Vec::new(),
                    offered: 0,
                    dropped: 0,
                },
                SetupDocs::default(),
            )
        }
    };
    let docs_drafted = drafted.docs.len();
    drop(staging);
    stop_if_cancelled(run)?;
    let rules_before = crate::activity::risk_rules_snapshot(run.store, &rules_key);
    let started = std::time::Instant::now();
    execute(run, prompts::IMPORTANCE_TASK_KIND, importance_job)?;
    let risk_rules = undo::risk_restore(&rules_key, rules_before, run.store, run.config);
    let rules = risk_rules.is_some();
    let ranked: Vec<&str> = rules.then_some(RISK_RULES_SUBJECT).into_iter().collect();
    steps.add(
        STEP_RANK,
        Some(&agent),
        started,
        changed_or_not(&ranked),
        &ranked,
    );
    let setup = &run.config.repo_setup;
    let feedback = run.feedback.row(setup, first).then(|| {
        if run.feedback.reads(setup, first) {
            github_feedback::read(run, run_id)
        } else {
            github_feedback::Read::turned_off()
        }
    });
    let condensed = feedback
        .as_ref()
        .and_then(|read| read.condense(run, run_id));
    stop_if_cancelled(run)?;
    let (entries, dropped) = (digest.entries.len(), digest.dropped);
    let started = std::time::Instant::now();
    let written = with_repo_lock(run.store, &request.owner, &request.repo, |txn| {
        let memory_was = undo::memory_entries(txn)?;
        let profile_was = undo::profile_value(run.store, &request.owner, &request.repo);
        let docs_was = undo::knowledge_docs(txn);
        let mut learned = github_feedback::Applied::default();
        let mut admitted: Admitted = Ok(0);
        let memory = txn.update_memory(|held| {
            replace_source(held, &MemorySource::Setup, digest.entries);
            if let Some(read) = &feedback {
                learned = read.apply(held, run.store, request);
            }
            if let Some(condensed) = &condensed {
                admitted = condensed.apply(held);
            }
        })?;
        if let Some(read) = &feedback {
            steps.push(read.row(learned.wrote()));
        }
        if let Some(condensed) = &condensed {
            steps.push(condensed.row(&admitted));
        }
        let profile = txn.store_repo_profile(profile)?;
        let docs = write_docs(run, txn, drafted.docs);
        let before = SetupBefore {
            rules_key: rules_key.clone(),
            memory: undo::diff(
                &memory_was,
                &undo::memory_entries(txn).unwrap_or_else(|_| memory_was.clone()),
                |entry| &entry.id,
            ),
            profile: undo::whole(
                PROFILE_SUBJECT,
                profile_was,
                undo::profile_value(run.store, &request.owner, &request.repo).as_ref(),
            ),
            risk_rules: risk_rules.clone(),
            docs: match (docs_was, undo::knowledge_docs(txn)) {
                (Some(was), Some(now)) => undo::diff(&was, &now, |doc| &doc.id),
                _ => Vec::new(),
            },
        };
        let cleared = clear_dismissal(run, txn);
        let wrote: Vec<&str> = [
            (memory, MEMORY_SUBJECT),
            (profile, PROFILE_SUBJECT),
            (docs, KNOWLEDGE_SUBJECT),
            (cleared, DISMISSAL_SUBJECT),
        ]
        .into_iter()
        .filter_map(|(wrote, subject)| wrote.then_some(subject))
        .collect();
        steps.add(STEP_WRITE, None, started, changed_or_not(&wrote), &wrote);
        journal_setup(
            run,
            txn,
            run_id,
            mapped
                .iter()
                .copied()
                .chain(wrote.iter().copied())
                .chain(ranked.iter().copied()),
            std::mem::take(&mut steps.0),
            &before,
        );
        Ok(SetupOutcome::Written(SetupWrites {
            entries,
            dropped,
            docs: docs_drafted,
            memory,
            profile,
            feedback: learned.count() + admitted.as_ref().copied().unwrap_or(0),
            before: Box::new(before),
        }))
    });
    if written.is_err() && rules {
        steps.add(STEP_WRITE, None, started, StepResult::Failed, &[]);
        let before = SetupBefore {
            rules_key: rules_key.clone(),
            risk_rules,
            ..SetupBefore::default()
        };
        if let Some(missed) = crate::activity::journal_risk_rules_undoable(
            run.store,
            &request.owner,
            &request.repo,
            crate::activity::setup_run(run_id),
            std::mem::take(&mut steps.0),
            undoable(run, &before),
        ) {
            status(run.log, format!("setup: {missed}"));
        }
    }
    written
}

pub fn run_feedback_again(run: &SetupRun<'_>) -> anyhow::Result<SetupOutcome> {
    let request = run.request;
    request
        .check()
        .map_err(|error| anyhow::anyhow!(error.message))?;
    let run_id = format!("setup-{}", er_core::clock::now_epoch_ms());
    status(run.log, "setup: reading GitHub feedback again".to_string());
    let read = github_feedback::read(run, &run_id);
    let condensed = read.condense(run, &run_id);
    stop_if_cancelled(run)?;
    let started = std::time::Instant::now();
    let mut replies_failure = None;
    let writes = with_repo_lock(run.store, &request.owner, &request.repo, |txn| {
        let memory_was = undo::memory_entries(txn)?;
        let mut learned = github_feedback::Applied::default();
        let mut admitted: Admitted = Ok(0);
        let proposes = read.proposes()
            || condensed
                .as_ref()
                .is_some_and(|condensed| !condensed.proposed().is_empty());
        let memory = proposes
            && txn.update_memory(|held| {
                learned = read.apply(held, run.store, request);
                if let Some(condensed) = &condensed {
                    admitted = condensed.apply(held);
                }
            })?;
        let before = SetupBefore {
            memory: undo::diff(
                &memory_was,
                &undo::memory_entries(txn).unwrap_or_else(|_| memory_was.clone()),
                |entry| &entry.id,
            ),
            ..SetupBefore::default()
        };
        let wrote: Vec<&str> = memory.then_some(MEMORY_SUBJECT).into_iter().collect();
        let mut steps = Steps::default();
        steps.push(read.row(memory && learned.wrote()));
        if let Some(condensed) = &condensed {
            steps.push(condensed.row(&admitted));
            replies_failure = condensed.failure(&admitted);
        }
        steps.add(STEP_WRITE, None, started, changed_or_not(&wrote), &wrote);
        journal_setup(run, txn, &run_id, wrote, steps.0, &before);
        anyhow::Ok(SetupWrites {
            entries: 0,
            dropped: 0,
            docs: 0,
            memory,
            profile: false,
            feedback: learned.count() + admitted.as_ref().copied().unwrap_or(0),
            before: Box::new(before),
        })
    })?;
    if writes.memory {
        return Ok(SetupOutcome::Written(writes));
    }
    if let Some(note) = read.failure() {
        anyhow::bail!("setup: GitHub feedback was not read: {note}");
    }
    if let Some(note) = replies_failure {
        anyhow::bail!("setup: the GitHub replies agent pass wrote nothing: {note}");
    }
    Ok(SetupOutcome::Unchanged)
}

fn is_current(
    store: &ArtifactStore,
    request: &SetupRequest,
    scanned: &RepoProfile,
    rules_key: &str,
) -> anyhow::Result<bool> {
    let held = match read_repo_profile(&request.owner, &request.repo, store)? {
        ProfileState::Found(held) => Some(held),
        ProfileState::Absent | ProfileState::Unreadable(Unreadable::Malformed(_)) => None,
        ProfileState::Unreadable(reason) => {
            anyhow::bail!("setup: the stored repo profile cannot be read: {reason:?}")
        }
        ProfileState::ForeignRepo(other) => {
            anyhow::bail!("setup: the stored repo profile belongs to {other:?}")
        }
    };
    let memory = memory_present(&request.owner, &request.repo, store)
        .context("setup: refusing to run over memory it cannot read")?;
    let Some(held) = held else {
        return Ok(false);
    };
    let rules = load_risk_rules_artifact(rules_key, store).is_some();
    let mut scanned = scanned.clone();
    scanned.keep_unknown_from(&held);
    Ok(memory && rules && scanned == held)
}

fn stage_instruction_files(
    texts: &BTreeMap<String, Vec<u8>>,
) -> anyhow::Result<Option<JobStaging>> {
    if texts.is_empty() {
        return Ok(None);
    }
    let staging = crate::agent_jobs::job_staging::create()
        .context("setup: failed to create the digest's working directory")?;
    for (path, bytes) in texts {
        staging
            .stage_file(path, bytes)
            .with_context(|| format!("setup: failed to stage {path}"))?;
    }
    Ok(Some(staging))
}

fn digest(
    run: &SetupRun<'_>,
    job: StageJob,
    sent: &[InstructionFile],
    parts: &[(String, Vec<String>)],
    oid: &str,
) -> anyhow::Result<(SetupDigest, SetupDocs)> {
    let reply = execute(run, prompts::SETUP_DIGEST_TASK_KIND, job)?;
    let now = er_core::clock::now_rfc3339();
    let digest = parse_setup_digest(&reply, sent, &now)
        .context("setup: the digest agent's reply was refused")?;
    let docs = parse_setup_docs(&reply, parts, oid.trim(), &now);
    status(
        run.log,
        format!(
            "setup: the digest kept {} of {} entries and {} of {} docs",
            digest.entries.len(),
            digest.offered,
            docs.docs.len(),
            docs.offered
        ),
    );
    Ok((digest, docs))
}

fn extract_map(run: &SetupRun<'_>, oid: &str, steps: &mut Steps) -> Vec<&'static str> {
    let request = run.request;
    let started = std::time::Instant::now();
    let extracted =
        run.arch
            .extract_arch_at(run.store, &request.name(), &request.repo_root, oid.trim());
    match extracted {
        Ok(Extracted::Stored(stored)) => {
            if let Some(missed) = stored.missed {
                status(run.log, format!("setup: {missed}"));
            }
            steps.add(STEP_MAP, None, started, StepResult::Done, &[MAP_SUBJECT]);
            vec![MAP_SUBJECT]
        }
        Ok(Extracted::Cached { .. }) => {
            steps.add(STEP_MAP, None, started, StepResult::Unchanged, &[]);
            Vec::new()
        }
        Ok(Extracted::RuntimeMissing) => {
            status(
                run.log,
                format!("setup: the architecture map {MAP_RUNTIME_NOTE}; import a map instead"),
            );
            steps.add(STEP_MAP, None, started, StepResult::Skipped, &[]);
            Vec::new()
        }
        Err(error) => {
            status(
                run.log,
                format!("setup: the architecture map was not extracted: {error}"),
            );
            steps.add(STEP_MAP, None, started, StepResult::Failed, &[]);
            Vec::new()
        }
    }
}

fn map_parts(run: &SetupRun<'_>, oid: &str) -> Vec<(String, Vec<String>)> {
    let Some(cache) =
        er_store::kinds::arch_map::load_arch_map(&run.request.owner, &run.request.repo, run.store)
    else {
        return Vec::new();
    };
    cache
        .find(oid.trim(), &ArchRunner::extractor_sha())
        .or_else(|| cache.latest())
        .and_then(|held| part_routes(&held.map))
        .map(|parts| listed_parts(&parts))
        .unwrap_or_default()
}

fn write_docs(run: &SetupRun<'_>, txn: &RepoTxn<'_>, docs: Vec<KnowledgeDoc>) -> bool {
    let held = match txn.read_knowledge() {
        Ok(held) => held,
        Err(error) => {
            status(
                run.log,
                format!("setup: knowledge docs were not written: {error}"),
            );
            return false;
        }
    };
    if docs.is_empty() && !held.as_ref().is_some_and(holds_replaceable) {
        return false;
    }
    let mut artifact = held.unwrap_or_else(|| KnowledgeArtifact::empty(txn.repo()));
    replace_setup_docs(&mut artifact, docs);
    txn.write_knowledge(artifact).unwrap_or_else(|error| {
        status(
            run.log,
            format!("setup: knowledge docs were not written: {error}"),
        );
        false
    })
}

pub(crate) fn prepare(
    run: &SetupRun<'_>,
    kind: &str,
    prompt: String,
    execution_root: Option<String>,
) -> anyhow::Result<StageJob> {
    let target = run.request.target();
    StageJob::prepare(
        StageJobRequest {
            kind,
            command_name: kind,
            target: &target,
            execution_root,
            prompt,
            prepared_diff: false,
            host_write_diagram: None,
            scoped_stamp: None,
            scoped_inputs: None,
            staging: None,
            config: run.config,
            selection: run.selection,
        },
        run.git,
        run.github,
    )
}

pub(crate) fn execute(run: &SetupRun<'_>, kind: &str, job: StageJob) -> anyhow::Result<String> {
    let limits = JobLimits {
        slot_cap: run.config.ai_hub.effective_max_concurrent_reviews(),
        ceiling: run.config.ai_hub.effective_max_concurrent_agents(),
        retry: RetryPolicy::none(),
    };
    status(run.log, format!("setup: {kind} started"));
    let is_stream_json = job.is_stream_json();
    let (progress, lines) = std::sync::mpsc::sync_channel::<JobProgress>(PROGRESS_CAPACITY);
    let log = run.log.clone();
    let name: Arc<str> = Arc::from(kind);
    let drain = std::thread::spawn(move || {
        for event in lines {
            log_job_progress(event, is_stream_json, &name, &name, &log);
        }
    });
    let reply = job.run_for_reply(run.sink, limits, Arc::clone(&run.handle), Some(progress));
    let _ = drain.join();
    reply
}

fn stop_if_cancelled(run: &SetupRun<'_>) -> anyhow::Result<()> {
    if run.handle.is_cancelled() {
        return Err(er_agent::agent_run::cancelled());
    }
    Ok(())
}

fn outcome_line(outcome: &SetupOutcome) -> String {
    match outcome {
        SetupOutcome::Unchanged => {
            "setup: nothing changed since the last setup, so nothing was written".to_string()
        }
        SetupOutcome::Written(writes) => format!(
            "setup: {} memory entries from the instruction files ({} dropped), {} from GitHub feedback, {} knowledge docs drafted; memory {}, profile {}",
            writes.entries,
            writes.dropped,
            writes.feedback,
            writes.docs,
            if writes.memory { "written" } else { "unchanged" },
            if writes.profile { "written" } else { "unchanged" },
        ),
    }
}

pub(crate) fn status(log: &Sender<AgentLogEntry>, text: String) {
    let _ = log.send(AgentLogEntry {
        timestamp: std::time::Instant::now(),
        command_name: Arc::from(prompts::SETUP_TASK_KIND),
        source: AgentLogSource::Status,
        text,
    });
}

fn short(oid: &str) -> &str {
    oid.get(..12).unwrap_or(oid)
}

#[cfg(test)]
mod docs_tests;
#[cfg(test)]
mod map_tests;
#[cfg(test)]
mod tests;
