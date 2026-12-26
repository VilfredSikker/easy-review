use std::sync::mpsc::Sender;
use std::sync::Arc;

use anyhow::Context;
use er_agent::agent_log::{log_job_progress, AgentLogEntry, AgentLogSource};
use er_agent::agent_run::AgentRunHandle;
use er_agent::job::{JobProgress, RetryPolicy};
use er_agent::jobs::{JobLimits, JobSink, LocalJobSink};
use er_agent::knowledge_refresh_prompt::{
    build_knowledge_refresh_prompt, RefreshBrief, KNOWLEDGE_REFRESH_JSON_BEGIN,
    KNOWLEDGE_REFRESH_JSON_END, KNOWLEDGE_REFRESH_TASK_KIND, REFRESH_DIFF_FILE, REFRESH_DOC_FILE,
};
use er_core::activity::ActivityTrigger;
use er_core::config::{AiSelection, ErConfig};
use er_core::knowledge::freshness::{doc_routes, FreshnessState};
use er_core::knowledge::{KnowledgeDoc, ProposalFrom, ProposalTrigger};
use er_core::proposals::{KnowledgeChange, KnowledgeProposal};
use er_core::repo_profile::TREE_LISTING_MAX_BYTES;
use er_core::routes::RouteSet;
use er_core::task_target::BackgroundTaskTarget;
use er_git::Git;
use er_github::GitHub;
use er_protocol::ErError;
use er_store::ArtifactStore;

use super::freshness::FreshnessCache;
use super::{default_branch_head, KnowledgeEditError, KnowledgeRepo};
use crate::agent_jobs::agent_prompt::AgentPromptRun;
use crate::agent_jobs::cost::estimate_prompt_cost_usd;
use crate::agent_jobs::stage_job::{StageJob, StageJobRequest};
use crate::tasks::{self, refused, TaskHooks, TaskHost};

pub const REFRESH_ACTION: &str = "refresh_knowledge";

const STAGE_DIR: &str = ".er-refresh/";
const MAX_FILES: usize = 40;
const MAX_FILE_BYTES: usize = 64 * 1024;
const MAX_STAGED_BYTES: usize = 512 * 1024;
const MAX_DIFF_BYTES: usize = 256 * 1024;
const MAX_REPLY_BYTES: usize = 512 * 1024;
const PROGRESS_CAPACITY: usize = 256;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefreshRequest {
    pub remote: String,
    pub root: String,
    pub doc_ids: Vec<String>,
}

pub struct RefreshRun<'a> {
    pub request: &'a RefreshRequest,
    pub git: &'a Arc<dyn Git>,
    pub github: &'a Arc<dyn GitHub>,
    pub store: &'a ArtifactStore,
    pub config: &'a ErConfig,
    pub selection: &'a AiSelection,
    pub sink: &'a dyn JobSink,
    pub handle: Arc<AgentRunHandle>,
    pub log: &'a Sender<AgentLogEntry>,
    pub run_id: &'a str,
    pub priced: &'a dyn Fn(Option<f32>),
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct RefreshOutcome {
    pub pending: Vec<String>,
    pub unchanged: Vec<String>,
    pub failed: Vec<String>,
    pub missed: Option<String>,
}

struct Staged {
    files: Vec<String>,
    left_out: usize,
    has_diff: bool,
}

struct Drafted {
    body: String,
    reason: String,
}

fn bucket(git: &dyn Git, root: &str) -> Result<(String, String), ErError> {
    let branch = crate::setup::default_branch(git, root)
        .map_err(|error| refused(format!("Knowledge refresh: {error:#}")))?;
    let er_dir = crate::tab_identity::local_branch_bucket_dir(git, root, &branch)
        .to_string_lossy()
        .into_owned();
    Ok((branch, er_dir))
}

fn target(request: &RefreshRequest, branch: String, er_dir: String) -> BackgroundTaskTarget {
    BackgroundTaskTarget {
        repo_root: request.root.clone(),
        er_dir,
        branch_label: request.remote.clone(),
        base_branch: branch,
        scope: KNOWLEDGE_REFRESH_TASK_KIND.to_string(),
        pr_number: None,
        remote_repo: None,
        managed_local: true,
    }
}

fn plan(git: &dyn Git, store: &ArtifactStore, request: &RefreshRequest) -> Result<(), ErError> {
    if request.root.trim().is_empty() {
        return Err(refused(
            "Knowledge refresh needs a checkout of the repository; open it first",
        ));
    }
    let repo = KnowledgeRepo::for_remote(store, &request.remote).map_err(edit_refused)?;
    let artifact = repo.read().map_err(edit_refused)?;
    let head = default_branch_head(git, &request.root).map_err(edit_refused)?;
    let docs = chosen_docs(git, &request.root, &head, &artifact, &request.doc_ids)
        .map_err(edit_refused)?;
    if docs.is_empty() {
        return Err(refused(
            "No knowledge doc is out of date, so there is nothing to refresh",
        ));
    }
    Ok(())
}

fn edit_refused(error: KnowledgeEditError) -> ErError {
    refused(format!("Knowledge refresh: {error}"))
}

pub fn start_refresh(
    host: &TaskHost,
    hooks: &TaskHooks,
    request: RefreshRequest,
) -> Result<String, ErError> {
    start_refresh_with(host, hooks, request, Arc::new(LocalJobSink))
}

pub(crate) fn start_refresh_with(
    host: &TaskHost,
    hooks: &TaskHooks,
    request: RefreshRequest,
    sink: Arc<dyn JobSink>,
) -> Result<String, ErError> {
    let ports = hooks.ports.clone();
    plan(&*ports.git, &er_store::layout::store(), &request)?;
    let (branch, er_dir) = bucket(&*ports.git, &request.root)?;
    let target = target(&request, branch, er_dir);
    let config = (hooks.config)();
    let selection = crate::runs::selection(&config);
    let tasks = host.clone();
    let (id_tx, id_rx) = std::sync::mpsc::channel::<String>();
    let id = tasks::hold_agent(
        host,
        hooks,
        target,
        KNOWLEDGE_REFRESH_TASK_KIND,
        move |log| {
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
                    let run_id = id
                        .clone()
                        .unwrap_or_else(|| format!("refresh-{}", er_core::clock::now_epoch_ms()));
                    let store = er_store::layout::store();
                    let run = RefreshRun {
                        request: &request,
                        git: &ports.git,
                        github: &ports.github,
                        store: &store,
                        config: &config,
                        selection: &selection,
                        sink: &*sink,
                        handle: control,
                        log: &log,
                        run_id: &run_id,
                        priced: &priced,
                    };
                    let outcome = refresh_docs(&run);
                    if let Ok(outcome) = &outcome {
                        status(&log, outcome_line(outcome));
                    }
                    let _ = done.send(outcome.map(drop));
                })
                .context("start the knowledge refresh worker")?;
            Ok(AgentPromptRun {
                run: handle,
                result,
                cost_usd_est: None,
            })
        },
    )
    .map_err(refused)?;
    let _ = id_tx.send(id.clone());
    Ok(id)
}

pub fn refresh_docs(run: &RefreshRun<'_>) -> anyhow::Result<RefreshOutcome> {
    let request = run.request;
    let git = &**run.git;
    let repo = KnowledgeRepo::for_remote(run.store, &request.remote)?;
    let artifact = repo.read()?;
    let head = default_branch_head(git, &request.root)?;
    let docs = chosen_docs(git, &request.root, &head, &artifact, &request.doc_ids)?;
    if docs.is_empty() {
        anyhow::bail!("No knowledge doc is out of date, so there is nothing to refresh");
    }
    let (branch, er_dir) =
        bucket(git, &request.root).map_err(|error| anyhow::anyhow!(error.message))?;
    let target = target(request, branch, er_dir);
    let mut outcome = RefreshOutcome::default();
    let mut spent = 0;
    let mut first_error = None;
    for doc in docs {
        if run.handle.is_cancelled() {
            return Err(er_agent::agent_run::cancelled());
        }
        let drafted = draft(run, &target, &doc, &head, &mut spent);
        match drafted.and_then(|drafted| queue(run, &repo, &doc, drafted)) {
            Ok(Some((pending, missed))) => {
                outcome.pending.push(pending);
                if let Some(missed) = missed {
                    outcome.missed.get_or_insert(missed);
                }
            }
            Ok(None) => outcome.unchanged.push(doc.id.clone()),
            Err(error) => {
                status(
                    run.log,
                    format!(
                        "knowledge refresh: doc {} was not refreshed: {error:#}",
                        doc.id
                    ),
                );
                first_error.get_or_insert(error);
                outcome.failed.push(doc.id.clone());
            }
        }
    }
    match first_error {
        Some(error) if outcome.pending.is_empty() && outcome.unchanged.is_empty() => Err(error),
        _ => Ok(outcome),
    }
}

fn chosen_docs(
    git: &dyn Git,
    root: &str,
    head: &str,
    artifact: &er_core::knowledge::KnowledgeArtifact,
    doc_ids: &[String],
) -> Result<Vec<KnowledgeDoc>, KnowledgeEditError> {
    if !doc_ids.is_empty() {
        let mut docs: Vec<KnowledgeDoc> = Vec::with_capacity(doc_ids.len());
        for id in doc_ids {
            let doc = artifact
                .doc(id)
                .ok_or_else(|| KnowledgeEditError::NoDoc(id.clone()))?;
            if docs.iter().all(|held| held.id != doc.id) {
                docs.push(doc.clone());
            }
        }
        return Ok(docs);
    }
    let threshold = artifact.settings.stale_threshold_pct;
    let mut cache = FreshnessCache::new();
    Ok(artifact
        .docs
        .iter()
        .filter(|doc| {
            cache
                .doc_freshness(git, root, head, 0, doc, threshold)
                .is_ok_and(|freshness| freshness.state == FreshnessState::OutOfDate)
        })
        .cloned()
        .collect())
}

fn draft(
    run: &RefreshRun<'_>,
    target: &BackgroundTaskTarget,
    doc: &KnowledgeDoc,
    head: &str,
    spent: &mut usize,
) -> anyhow::Result<Drafted> {
    let staging = crate::agent_jobs::job_staging::create()
        .context("knowledge refresh: failed to create the working directory")?;
    let staged = stage(run, &staging, doc, head)?;
    let prompt = build_knowledge_refresh_prompt(&RefreshBrief {
        repo: &run.request.remote,
        title: &doc.title,
        routes: &doc.routes,
        stamp: doc.commit.as_deref(),
        head,
        files: &staged.files,
        left_out: staged.left_out,
        has_diff: staged.has_diff,
    });
    *spent += prompt.len();
    (run.priced)(estimate_prompt_cost_usd(run.config, run.selection, *spent));
    let job = StageJob::prepare(
        StageJobRequest {
            kind: KNOWLEDGE_REFRESH_TASK_KIND,
            command_name: KNOWLEDGE_REFRESH_TASK_KIND,
            target,
            execution_root: Some(staging.path()),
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
    let reply = execute(run, job)?;
    drop(staging);
    parse_refresh_reply(&reply)
}

fn stage(
    run: &RefreshRun<'_>,
    staging: &er_agent::job_staging::JobStaging,
    doc: &KnowledgeDoc,
    head: &str,
) -> anyhow::Result<Staged> {
    let git = &**run.git;
    let root = &run.request.root;
    staging
        .stage_file(REFRESH_DOC_FILE, doc.body.as_bytes())
        .context("knowledge refresh: failed to stage the doc")?;
    let routes = doc_routes(doc);
    let mut routed: Vec<String> = git
        .regular_files_at(root, head, TREE_LISTING_MAX_BYTES)?
        .into_iter()
        .map(|file| file.path)
        .filter(|path| routes.matches(path) && !path.starts_with(STAGE_DIR))
        .collect();
    routed.sort();
    let mut files = Vec::new();
    let mut bytes = 0;
    let mut left_out = 0;
    for path in routed {
        if files.len() >= MAX_FILES || bytes >= MAX_STAGED_BYTES {
            left_out += 1;
            continue;
        }
        let Ok(text) = git.read_blob(root, &format!("{head}:{path}"), MAX_FILE_BYTES) else {
            left_out += 1;
            continue;
        };
        if bytes + text.len() > MAX_STAGED_BYTES || staging.stage_file(&path, &text).is_err() {
            left_out += 1;
            continue;
        }
        bytes += text.len();
        files.push(path);
    }
    let diff = routed_diff(git, root, doc, head, &routes);
    let has_diff = !diff.is_empty();
    if has_diff {
        staging
            .stage_file(REFRESH_DIFF_FILE, diff.as_bytes())
            .context("knowledge refresh: failed to stage the diff")?;
    }
    Ok(Staged {
        files,
        left_out,
        has_diff,
    })
}

fn routed_diff(
    git: &dyn Git,
    root: &str,
    doc: &KnowledgeDoc,
    head: &str,
    routes: &RouteSet,
) -> String {
    let Some(commit) = doc.commit.as_deref().filter(|commit| *commit != head) else {
        return String::new();
    };
    let known = git
        .rev_parse_verify(root, &format!("{commit}^{{commit}}"))
        .ok()
        .flatten()
        .is_some();
    if !known {
        return String::new();
    }
    git.diff_raw_range(commit, head, root)
        .map(|raw| keep_routed(&raw, routes))
        .unwrap_or_default()
}

fn section_paths(section: &str) -> impl Iterator<Item = &str> {
    section.lines().take(8).filter_map(|line| {
        line.strip_prefix("--- a/")
            .or_else(|| line.strip_prefix("+++ b/"))
            .or_else(|| line.strip_prefix("rename from "))
            .or_else(|| line.strip_prefix("rename to "))
    })
}

fn keep_routed(raw: &str, routes: &RouteSet) -> String {
    let mut sections: Vec<String> = Vec::new();
    for line in raw.split_inclusive('\n') {
        match sections.last_mut() {
            Some(section) if !line.starts_with("diff --git ") => section.push_str(line),
            _ => sections.push(line.to_string()),
        }
    }
    let mut kept = String::new();
    for section in sections {
        if !section_paths(&section).any(|path| routes.matches(path.trim_end())) {
            continue;
        }
        if kept.len() + section.len() > MAX_DIFF_BYTES {
            kept.push_str("\n[the rest of the diff was left out to keep it small]\n");
            break;
        }
        kept.push_str(&section);
    }
    kept
}

fn parse_refresh_reply(reply: &str) -> anyhow::Result<Drafted> {
    #[derive(serde::Deserialize)]
    struct Reply {
        body: String,
        #[serde(default)]
        reason: String,
    }
    if reply.len() > MAX_REPLY_BYTES {
        anyhow::bail!(
            "the refresh reply is {} bytes; the limit is {MAX_REPLY_BYTES}",
            reply.len()
        );
    }
    let (_, after) = reply
        .rsplit_once(KNOWLEDGE_REFRESH_JSON_BEGIN)
        .with_context(|| {
            format!("the refresh reply has no {KNOWLEDGE_REFRESH_JSON_BEGIN} block")
        })?;
    let (json, _) = after
        .split_once(KNOWLEDGE_REFRESH_JSON_END)
        .with_context(|| format!("the refresh reply has no {KNOWLEDGE_REFRESH_JSON_END}"))?;
    let parsed: Reply =
        serde_json::from_str(json.trim()).context("the refresh reply's block is not valid JSON")?;
    let reason = parsed
        .reason
        .lines()
        .next()
        .unwrap_or_default()
        .trim()
        .to_string();
    Ok(Drafted {
        body: parsed.body,
        reason: if reason.is_empty() {
            "Refreshed against the code".to_string()
        } else {
            reason
        },
    })
}

fn queue(
    run: &RefreshRun<'_>,
    repo: &KnowledgeRepo<'_>,
    doc: &KnowledgeDoc,
    drafted: Drafted,
) -> anyhow::Result<Option<(String, Option<String>)>> {
    if drafted.body.trim() == doc.body.trim() {
        return Ok(None);
    }
    let from = ProposalFrom {
        trigger: ProposalTrigger::Refresh,
        run: Some(run.run_id.to_string()),
        pr: None,
        finding_keys: Vec::new(),
        from_contributor: false,
        extra: serde_json::Map::new(),
    };
    let queued = repo.queue_proposals(
        ActivityTrigger::User {
            action: REFRESH_ACTION.to_string(),
        },
        from,
        vec![KnowledgeProposal::Change(KnowledgeChange {
            doc_id: Some(doc.id.clone()),
            section: None,
            body: drafted.body,
            reason: drafted.reason,
            evidence: Vec::new(),
        })],
    )?;
    let id = queued
        .value
        .into_iter()
        .next()
        .map(|item| item.id)
        .context("the refresh queued nothing")?;
    Ok(Some((id, queued.missed)))
}

fn execute(run: &RefreshRun<'_>, job: StageJob) -> anyhow::Result<String> {
    let limits = JobLimits {
        slot_cap: run.config.ai_hub.effective_max_concurrent_reviews(),
        ceiling: run.config.ai_hub.effective_max_concurrent_agents(),
        retry: RetryPolicy::none(),
    };
    let is_stream_json = job.is_stream_json();
    let (progress, lines) = std::sync::mpsc::sync_channel::<JobProgress>(PROGRESS_CAPACITY);
    let log = run.log.clone();
    let name: Arc<str> = Arc::from(KNOWLEDGE_REFRESH_TASK_KIND);
    let drain = std::thread::spawn(move || {
        for event in lines {
            log_job_progress(event, is_stream_json, &name, &name, &log);
        }
    });
    let reply = job.run_for_reply(run.sink, limits, Arc::clone(&run.handle), Some(progress));
    let _ = drain.join();
    reply
}

fn outcome_line(outcome: &RefreshOutcome) -> String {
    format!(
        "knowledge refresh: {} waiting for review, {} unchanged, {} failed",
        outcome.pending.len(),
        outcome.unchanged.len(),
        outcome.failed.len()
    )
}

fn status(log: &Sender<AgentLogEntry>, text: String) {
    let _ = log.send(AgentLogEntry {
        timestamp: std::time::Instant::now(),
        command_name: Arc::from(KNOWLEDGE_REFRESH_TASK_KIND),
        source: AgentLogSource::Status,
        text,
    });
}

#[cfg(test)]
pub(crate) mod tests;
