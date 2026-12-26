mod post;

use std::sync::Arc;
use std::time::Duration;

use anyhow::{anyhow, bail, Context, Result};
use er_core::change_facts::OwnedRepoRules;
use er_core::config::ErConfig;
use er_core::pr_bot::{
    askpass_holders, confirmed_findings, github_token_holders, missing_provider_keys,
    review_outcome, stored_credentials, PrBotReport, ReviewOutcome,
};
use er_core::pr_bot_post::PrBotFindingInput;
pub use er_core::proposals::Proposals;
use er_core::review_flow::FlowState;
use er_core::review_md::ReviewMdSource;
use er_core::task_target::BackgroundTaskTarget;
use er_github::ports::Ports;

use crate::deps::WorkspaceDeps;
use crate::protocol::{Command, FlowCommand, FlowContext};
use crate::review_flow::arena::ArenaScope;
use crate::review_flow::driver::{filtered_review_diff, ProposalHandling, ReviewFlowInputs};
use crate::{spawn, WorkspaceHandle, WorkspaceView};

pub use er_core::pr_bot::{
    summary_notes, DEFAULT_BOT_LOGIN, EXIT_CLEAN, EXIT_ERROR, EXIT_IMPORTANT,
};
pub use post::{post_findings, PostInputs};

const COMMAND_TIMEOUT: Duration = Duration::from_secs(120);
const POLL: Duration = Duration::from_secs(1);
const STUCK_AFTER_STANDARD: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, Default)]
pub struct EnvVars(Vec<(String, String)>);

impl EnvVars {
    pub fn new(vars: Vec<(String, String)>) -> Self {
        Self(vars)
    }

    pub fn from_process() -> Self {
        Self(
            std::env::vars_os()
                .map(|(name, value)| {
                    (
                        name.to_string_lossy().into_owned(),
                        value.to_string_lossy().into_owned(),
                    )
                })
                .collect(),
        )
    }

    pub fn get(&self, name: &str) -> Option<&str> {
        self.0
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
            .filter(|value| !value.trim().is_empty())
    }

    pub fn in_ci(&self) -> bool {
        ["GITHUB_ACTIONS", "CI"].iter().any(|name| {
            self.get(name).is_some_and(|value| {
                value.trim().eq_ignore_ascii_case("true") || value.trim() == "1"
            })
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrTarget {
    pub repo_root: String,
    pub owner: String,
    pub repo: String,
    pub pr: u64,
}

impl PrTarget {
    pub fn slug(&self) -> String {
        format!("{}/{}", self.owner, self.repo)
    }

    pub fn bucket(&self) -> String {
        let slug = er_core::slug::repo_storage_slug(&self.owner, &self.repo);
        er_store::layout::resolve_managed_root_for_pr_bucket(&slug, self.pr).er_dir()
    }
}

pub fn resolve_target(ports: &Ports, dir: &str, repo: Option<&str>, pr: u64) -> Result<PrTarget> {
    let repo_root = ports
        .git
        .repo_root_in(dir)
        .map_err(|error| anyhow!("{dir} is not a git repository: {error}"))?;
    let (owner, repo) = match repo.map(str::trim).filter(|slug| !slug.is_empty()) {
        Some(slug) => {
            let parsed = er_github::RepoSlug::parse(slug)
                .ok_or_else(|| anyhow!("--repo must be owner/name, got {slug:?}"))?;
            (parsed.owner, parsed.repo)
        }
        None => ports
            .github
            .get_repo_info(&*ports.git, &repo_root)
            .map_err(|error| anyhow!("cannot tell which GitHub repository this is: {error}"))?,
    };
    Ok(PrTarget {
        repo_root,
        owner,
        repo,
        pr,
    })
}

pub fn refuse_stored_credential(ports: &Ports, repo_root: &str, in_ci: bool) -> Result<()> {
    let listing = ports
        .git
        .config_list_all(repo_root)
        .map_err(|error| anyhow!("cannot read this repository's git config: {error}"))?;
    let found = stored_credentials(&listing, in_ci);
    if found.is_empty() {
        return Ok(());
    }
    bail!(
        "the git config this checkout reads stores a credential an agent could use: {}. \
         Check out with persist-credentials: false and remove it before reviewing (ADR 0137)",
        found.join("; ")
    )
}

pub fn refuse_token_in_ci(env: &EnvVars) -> Result<()> {
    if !env.in_ci() {
        return Ok(());
    }
    let pairs = || {
        env.0
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str()))
    };
    let askpass = askpass_holders(pairs());
    if !askpass.is_empty() {
        bail!(
            "the review step sets {}, a program git would run to fetch a credential; unset it \
             for the review step (ADR 0137)",
            askpass.join(", ")
        );
    }
    let held = github_token_holders(pairs());
    if held.is_empty() {
        return Ok(());
    }
    bail!(
        "the review step holds a GitHub token in {}; give the token only to the job that runs \
         `er review --post`, which starts no agent (ADR 0137)",
        held.join(", ")
    )
}

pub fn preflight_agents(config: &ErConfig, env: &EnvVars) -> Result<()> {
    let pools = er_agent::flow_providers::resolve_review_models(&config.ai_hub).map_err(|error| {
        anyhow!("no review agent is ready: {error:#}. Install an agent CLI and configure it in agents.toml")
    })?;
    if pools.fast.is_empty() || pools.standard.is_empty() {
        bail!(
            "no review agent is ready: the review flow needs an installed agent CLI for its Fast \
             and Standard models. Install one (for example `claude`) and configure it in agents.toml"
        );
    }
    if !env.in_ci() {
        return Ok(());
    }
    let providers: Vec<(String, String)> = pools
        .fast
        .iter()
        .chain(&pools.standard)
        .filter_map(|model| {
            let provider = config.ai_hub.providers.get(&model.provider_id)?;
            Some((model.provider_id.clone(), provider.command.clone()))
        })
        .collect();
    let missing = missing_provider_keys(&providers, |var| env.get(var).is_some());
    if !missing.is_empty() {
        bail!(
            "no provider key is set for the review agents: {}. Pass the key to the review step as a secret",
            missing.join("; ")
        );
    }
    Ok(())
}

pub fn run_review(
    ports: &Ports,
    config: &ErConfig,
    target: &PrTarget,
    base: &str,
) -> Result<Proposals> {
    let er_dir = target.bucket();
    if er_dir.is_empty() {
        bail!("cannot resolve storage for {}#{}", target.slug(), target.pr);
    }
    let view = review_inputs(ports, config, target, base, &er_dir)?;
    let effort = config
        .ai_hub
        .resolve_default_selection(&config.agent)
        .effort;
    let context = || FlowContext {
        config: Arc::new(config.clone()),
        effort: effort.clone(),
        view: Ok(view.clone()),
    };
    let handle = spawn(WorkspaceDeps::new(ports.clone()));
    let events = handle.subscribe();
    handle
        .send_and_wait_with(
            Command::Flow(FlowCommand::Start {
                context: context(),
                scope: "branch".into(),
                full: false,
            }),
            COMMAND_TIMEOUT,
        )
        .map_err(|error| anyhow!("the review flow did not start: {error}"))?;
    let mut capped: Option<std::time::Instant> = None;
    loop {
        let view = handle.view();
        match flow_phase(&view, &er_dir) {
            Phase::Running => {}
            Phase::AwaitingConfirmation if capped.is_none() => {
                capped = Some(std::time::Instant::now());
                run_standard(&handle, context(), &er_dir)?;
            }
            Phase::AwaitingConfirmation => {
                if capped.is_some_and(|since| since.elapsed() > STUCK_AFTER_STANDARD) {
                    bail!("the review flow still waits for a Deep confirmation after it was run as Standard; the review is incomplete");
                }
            }
            Phase::Over => {
                return Ok(view
                    .review_flow(&er_dir)
                    .and_then(|live| live.flow.listed_proposals.clone())
                    .unwrap_or_default())
            }
            Phase::Missing => bail!("the review flow disappeared before it finished"),
        }
        let _ = events.recv_timeout(POLL);
    }
}

fn run_standard(handle: &WorkspaceHandle, context: FlowContext, er_dir: &str) -> Result<()> {
    handle
        .send_and_wait_with(
            Command::Flow(FlowCommand::RunStandard {
                context,
                er_dir: er_dir.to_string(),
            }),
            COMMAND_TIMEOUT,
        )
        .map(|_| ())
        .map_err(|error| anyhow!("could not run the Deep review as Standard: {error}"))
}

enum Phase {
    Running,
    AwaitingConfirmation,
    Over,
    Missing,
}

fn flow_phase(view: &WorkspaceView, er_dir: &str) -> Phase {
    let Some(live) = view.review_flow(er_dir) else {
        return Phase::Missing;
    };
    if live.flow.state == FlowState::AwaitingConfirmation {
        return Phase::AwaitingConfirmation;
    }
    if live.flow.is_running() || live.draining {
        Phase::Running
    } else {
        Phase::Over
    }
}

fn review_inputs(
    ports: &Ports,
    config: &ErConfig,
    target: &PrTarget,
    base: &str,
    er_dir: &str,
) -> Result<ReviewFlowInputs> {
    let raw = ports
        .git
        .diff_against_branch(&target.repo_root, base, "HEAD")
        .map_err(|error| anyhow!("cannot diff HEAD against {base}: {error}"))?;
    let ignore_globs =
        crate::app_records::projects::pins::review_ignore_globs_for_repo(&target.repo_root, None);
    let raw_diff = filtered_review_diff(&raw, &ignore_globs);
    if raw_diff.trim().is_empty() {
        bail!("PR #{} has nothing to review against {base}", target.pr);
    }
    let rules_key = er_git::slug::rules_key(&*ports.git, &target.repo_root, None);
    let owned_rules = OwnedRepoRules {
        file_kinds: config
            .file_kinds
            .repo(&rules_key)
            .cloned()
            .unwrap_or_default(),
        risk: config.risk_rules_merged(
            &rules_key,
            er_store::kinds::risk_rules::load_risk_rules_table(&rules_key),
        ),
    };
    let label = format!("pr-{}", target.pr);
    Ok(ReviewFlowInputs {
        target: BackgroundTaskTarget {
            repo_root: target.repo_root.clone(),
            er_dir: er_dir.to_string(),
            branch_label: label.clone(),
            base_branch: base.to_string(),
            scope: "branch".into(),
            pr_number: Some(target.pr),
            remote_repo: None,
            managed_local: true,
        },
        arena_scope: ArenaScope::Branch,
        repo_root: target.repo_root.clone(),
        reviewed_ref_note: None,
        branch_ref: label,
        base_branch: base.to_string(),
        raw_diff,
        view_diff_hash: er_core::hash::compute_diff_hash(&raw),
        owned_rules,
        review_md_source: ReviewMdSource::Git {
            repo_root: target.repo_root.clone(),
            base_ref: base.to_string(),
        },
        proposals: ProposalHandling::ListOnly,
    })
}

pub struct StoredReview {
    pub outcome: ReviewOutcome,
    pub notes: Vec<String>,
    pub findings: Vec<PrBotFindingInput>,
    pub diff: String,
}

pub fn read_review(target: &PrTarget, missing_is_incomplete: bool) -> Result<StoredReview> {
    let er_dir = target.bucket();
    let store = er_store::layout::store();
    let scope = er_store::Scope::dir(&er_dir)?;
    let record = er_store::kinds::workflow_record::load(&store, &scope)
        .context("read the review's workflow record")?;
    let Some(record) = record else {
        if missing_is_incomplete {
            let outcome = ReviewOutcome::missing();
            return Ok(StoredReview {
                notes: summary_notes(&outcome),
                outcome,
                findings: Vec::new(),
                diff: String::new(),
            });
        }
        bail!(
            "no review of {}#{} is stored here; run `er review --pr {}` first, with the same ER_STORAGE_ROOT",
            target.slug(),
            target.pr,
            target.pr
        );
    };
    let triage = er_store::kinds::triage::load_triage_review(&er_dir);
    let outcome = review_outcome(&record, triage.as_ref());
    let findings = if outcome.complete {
        let ai = er_store::kinds::loader::load_ai_state(&er_dir, &record.diff_hash, None);
        confirmed_findings(&ai)
    } else {
        Vec::new()
    };
    let diff = er_store::kinds::prepared_inputs::read_diff_tmp(&er_dir).unwrap_or_default();
    Ok(StoredReview {
        notes: summary_notes(&outcome),
        outcome,
        findings,
        diff,
    })
}

pub fn report(target: &PrTarget, stored: &StoredReview) -> PrBotReport {
    PrBotReport::new(target.slug(), target.pr, &stored.outcome, &stored.findings)
}

#[cfg(test)]
#[path = "pr_bot_tests.rs"]
mod tests;
