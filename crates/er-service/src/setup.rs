use std::sync::mpsc::Sender;
use std::sync::Arc;

use anyhow::Context;
use er_agent::agent_log::{log_job_progress, AgentLogEntry, AgentLogSource};
use er_agent::agent_run::AgentRunHandle;
use er_agent::job::{JobProgress, RetryPolicy};
use er_agent::jobs::{JobLimits, JobSink, LocalJobSink};
use er_agent::prompts;
use er_core::config::{AiSelection, ErConfig};
use er_core::memory::{replace_source, MemorySource};
use er_core::repo_profile::{RepoProfile, MAX_FILE_BYTES};
use er_core::setup_digest::{parse_setup_digest, SetupDigest};
use er_core::slug::repo_name;
use er_core::task_target::BackgroundTaskTarget;
use er_git::Git;
use er_github::ports::Ports;
use er_github::GitHub;
use er_protocol::{ErError, TaskJob};
use er_store::kinds::memory::update_memory;
use er_store::kinds::repo_profile::{read_repo_profile, store_repo_profile, ProfileState};
use er_store::ArtifactStore;
use er_store::Unreadable;

use crate::agent_jobs::agent_prompt::AgentPromptRun;
use crate::agent_jobs::stage_job::{StageJob, StageJobRequest};
use crate::repo_profile::{scan_repo_profile, ProfileSource};
use crate::tasks::{self, refused, TaskHooks, TaskHost};

const PROGRESS_CAPACITY: usize = 256;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetupRequest {
    pub repo_root: String,
    pub default_branch: String,
    pub owner: String,
    pub repo: String,
    pub er_dir: String,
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
    pub memory: bool,
    pub profile: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetupPlan {
    pub request: SetupRequest,
    pub commit: String,
    pub instruction_files: Vec<String>,
    pub unchanged: bool,
}

impl SetupPlan {
    pub fn agent_calls(&self) -> usize {
        if self.unchanged {
            0
        } else if self.instruction_files.is_empty() {
            1
        } else {
            2
        }
    }
}

pub struct SetupRun<'a> {
    pub request: &'a SetupRequest,
    pub git: &'a Arc<dyn Git>,
    pub github: &'a Arc<dyn GitHub>,
    pub store: &'a ArtifactStore,
    pub config: &'a ErConfig,
    pub selection: &'a AiSelection,
    pub sink: &'a dyn JobSink,
    pub handle: Arc<AgentRunHandle>,
    pub log: &'a Sender<AgentLogEntry>,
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
        .map_err(|error| anyhow::anyhow!("{dir} is not a git repository: {error}"))?;
    let (owner, repo) = ports
        .github
        .get_repo_info(&*ports.git, &repo_root)
        .map_err(|error| anyhow::anyhow!("cannot tell which GitHub repository this is: {error}"))?;
    let default_branch = ports
        .git
        .detect_base_branch(&repo_root)
        .map_err(|error| anyhow::anyhow!("cannot tell the default branch: {error}"))?;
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
    let profile = scan_repo_profile(
        &*ports.git,
        &ProfileSource {
            repo_root: &request.repo_root,
            rev: &commit,
            owner: &request.owner,
            repo: &request.repo,
        },
    )?;
    let unchanged = is_current(&er_store::layout::store(), &request, &profile)?;
    let instruction_files = profile
        .instruction_files
        .iter()
        .map(|file| file.path.clone())
        .collect();
    Ok(SetupPlan {
        request,
        commit,
        instruction_files,
        unchanged,
    })
}

pub fn run_headless(
    ports: &Ports,
    request: &SetupRequest,
    progress: &(dyn Fn(&str) + Sync),
) -> anyhow::Result<SetupOutcome> {
    let (config, load_error) = crate::config::load_global_config_checked();
    if let Some(error) = load_error {
        anyhow::bail!("{}", error.banner());
    }
    run_headless_with(ports, request, &config, &LocalJobSink, progress)
}

pub(crate) fn run_headless_with(
    ports: &Ports,
    request: &SetupRequest,
    config: &ErConfig,
    sink: &dyn JobSink,
    progress: &(dyn Fn(&str) + Sync),
) -> anyhow::Result<SetupOutcome> {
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
        let outcome = run_setup(&SetupRun {
            request,
            git: &ports.git,
            github: &ports.github,
            store: &store,
            config,
            selection: &selection,
            sink,
            handle: AgentRunHandle::new(),
            log: &log,
        });
        drop(log);
        outcome
    })
}

pub fn start(host: &TaskHost, hooks: &TaskHooks, request: SetupRequest) -> Result<String, ErError> {
    start_with(host, hooks, request, Arc::new(LocalJobSink))
}

pub(crate) fn start_with(
    host: &TaskHost,
    hooks: &TaskHooks,
    request: SetupRequest,
    sink: Arc<dyn JobSink>,
) -> Result<String, ErError> {
    request.check()?;
    let config = (hooks.config)();
    let selection = crate::runs::selection(&config);
    let ports = hooks.ports.clone();
    let target = request.target();
    tasks::hold_agent(host, hooks, target, prompts::SETUP_TASK_KIND, move |log| {
        let handle = AgentRunHandle::new();
        let control = Arc::clone(&handle);
        let (done, result) = std::sync::mpsc::channel();
        std::thread::Builder::new()
            .spawn(move || {
                let store = er_store::layout::store();
                let outcome = run_setup(&SetupRun {
                    request: &request,
                    git: &ports.git,
                    github: &ports.github,
                    store: &store,
                    config: &config,
                    selection: &selection,
                    sink: &*sink,
                    handle: control,
                    log: &log,
                });
                if let Ok(outcome) = &outcome {
                    status(&log, outcome_line(outcome));
                }
                let _ = done.send(outcome.map(drop));
            })
            .context("start the setup worker")?;
        Ok(AgentPromptRun {
            run: handle,
            result,
        })
    })
    .map_err(refused)
}

pub fn committed_setup(row: &TaskJob) -> bool {
    row.kind == prompts::SETUP_TASK_KIND && row.status == "done"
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
    status(
        run.log,
        format!(
            "setup: reading {} at {}",
            request.default_branch,
            short(&oid)
        ),
    );
    let source = ProfileSource {
        repo_root: &request.repo_root,
        rev: &oid,
        owner: &request.owner,
        repo: &request.repo,
    };
    let profile = scan_repo_profile(&**run.git, &source)?;
    if is_current(run.store, request, &profile)? {
        return Ok(SetupOutcome::Unchanged);
    }
    stop_if_cancelled(run)?;
    let digest = digest(run, &oid, &profile)?;
    stop_if_cancelled(run)?;
    importance(run)?;
    stop_if_cancelled(run)?;
    let (entries, dropped) = (digest.entries.len(), digest.dropped);
    let memory = update_memory(&request.owner, &request.repo, run.store, |held| {
        replace_source(held, &MemorySource::Setup, digest.entries);
    })?;
    let profile = store_repo_profile(&request.owner, &request.repo, run.store, profile)?;
    Ok(SetupOutcome::Written(SetupWrites {
        entries,
        dropped,
        memory,
        profile,
    }))
}

fn is_current(
    store: &ArtifactStore,
    request: &SetupRequest,
    scanned: &RepoProfile,
) -> anyhow::Result<bool> {
    let held = match read_repo_profile(&request.owner, &request.repo, store)? {
        ProfileState::Found(held) => held,
        ProfileState::Absent | ProfileState::Unreadable(Unreadable::Malformed(_)) => {
            return Ok(false)
        }
        ProfileState::Unreadable(reason) => {
            anyhow::bail!("setup: the stored repo profile cannot be read: {reason:?}")
        }
        ProfileState::ForeignRepo(other) => {
            anyhow::bail!("setup: the stored repo profile belongs to {other:?}")
        }
    };
    let mut scanned = scanned.clone();
    scanned.keep_unknown_from(&held);
    Ok(scanned == held)
}

fn digest(run: &SetupRun<'_>, oid: &str, profile: &RepoProfile) -> anyhow::Result<SetupDigest> {
    let files = &profile.instruction_files;
    if files.is_empty() {
        return Ok(SetupDigest {
            entries: Vec::new(),
            offered: 0,
            dropped: 0,
        });
    }
    let staging = crate::agent_jobs::job_staging::create()
        .context("setup: failed to create the digest's working directory")?;
    let max = usize::try_from(MAX_FILE_BYTES).unwrap_or(usize::MAX);
    for file in files {
        let bytes = run
            .git
            .read_blob(&run.request.repo_root, &format!("{oid}:{}", file.path), max)
            .map_err(|error| anyhow::anyhow!("setup: {} could not be read: {error}", file.path))?;
        staging
            .stage_file(&file.path, &bytes)
            .with_context(|| format!("setup: failed to stage {}", file.path))?;
    }
    let paths: Vec<String> = files.iter().map(|file| file.path.clone()).collect();
    let prompt = prompts::build_setup_digest_prompt(&run.request.name(), &paths);
    let reply = stage(
        run,
        prompts::SETUP_DIGEST_TASK_KIND,
        prompt,
        Some(staging.path()),
    )?;
    drop(staging);
    let digest = parse_setup_digest(&reply, files, &er_core::clock::now_rfc3339())
        .context("setup: the digest agent's reply was refused")?;
    status(
        run.log,
        format!(
            "setup: the digest kept {} of {} entries",
            digest.entries.len(),
            digest.offered
        ),
    );
    Ok(digest)
}

fn importance(run: &SetupRun<'_>) -> anyhow::Result<()> {
    let repo_root = &run.request.repo_root;
    let rules_key = er_git::slug::rules_key(&**run.git, repo_root, None);
    let prompt = prompts::build_importance_prompt(&rules_key, repo_root);
    stage(run, prompts::IMPORTANCE_TASK_KIND, prompt, None).map(drop)
}

fn stage(
    run: &SetupRun<'_>,
    kind: &str,
    prompt: String,
    execution_root: Option<String>,
) -> anyhow::Result<String> {
    let target = run.request.target();
    let job = StageJob::prepare(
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
    )?;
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

pub fn outcome_line(outcome: &SetupOutcome) -> String {
    match outcome {
        SetupOutcome::Unchanged => {
            "setup: nothing changed since the last setup, so nothing was written".to_string()
        }
        SetupOutcome::Written(writes) => format!(
            "setup: {} memory entries from the instruction files ({} dropped); memory {}, profile {}",
            writes.entries,
            writes.dropped,
            if writes.memory { "written" } else { "unchanged" },
            if writes.profile { "written" } else { "unchanged" },
        ),
    }
}

fn status(log: &Sender<AgentLogEntry>, text: String) {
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
mod tests;
