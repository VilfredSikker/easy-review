//! The run planners. Each reads one tab's published content and the settings
//! view, prepares the bucket and queues the agent on the task host. Planning
//! runs git, so a front end calls these off its loop (ADR 0074).

pub mod diagram;
pub mod fix;
pub mod scoped;
pub mod tree;

use er_agent::prompts;
use er_core::experts::ReviewerKind;
use er_core::scoped::{apply_scoped_review, ScopedRunStamp};
use std::sync::Arc;

use crate::agent_jobs::agent_prompt;
use er_core::config::{AiSelection, ErConfig};
use er_core::tab_identity::DiffMode;
use er_core::task_target::BackgroundTaskTarget;
use er_github::ports::Ports;
use er_protocol::ErError;
use er_store::scratch::bucket_dir;

use crate::content::TabContent;
use crate::tab_identity::tour_bucket_er_dir;
use crate::tasks::{self, refused, Launch, TaskHooks, TaskHost};

pub struct RunTab<'a> {
    pub host: &'a TaskHost,
    pub hooks: &'a TaskHooks,
    pub content: &'a TabContent,
}

pub fn review(run: &RunTab<'_>, scope: &str) -> Result<(), ErError> {
    let content = run.content;
    let scope = review_scope(content, scope)?;
    let er_dir = content.context.er_dir.clone();
    admit(&er_dir)?;
    let raw = filtered(review_raw(&run.hooks.ports, content, &scope)?, content);
    if raw.trim().is_empty() {
        return Err(refused("Nothing to review"));
    }
    bucket_dir(&er_dir, None)
        .map_err(|e| refused(format!("Failed to create branch managed directory: {e}")))?;
    let diff_hash = review_inputs(
        &run.hooks.ports,
        content,
        &(run.hooks.config)(),
        &er_dir,
        &raw,
    )?;
    let target = target(content, er_dir, scope);
    let sections = repo_sections(&run.hooks.ports, content, &raw);
    let prompt = sections.apply(prompts::build_review_prompt_prepared_diff(
        &target.scope,
        &target.er_dir,
        &target.base_branch,
        &target.branch_label,
        &diff_hash,
        None,
    ));
    let pr = target.pr_number;
    queue(run, "review", "review", target, prompt, None)?;
    sections.record_reads(pr, "review");
    Ok(())
}

pub fn tour(run: &RunTab<'_>) -> Result<(), ErError> {
    let content = run.content;
    let id = content.tab.identity();
    let er_dir = tour_bucket_er_dir(&id, &*run.hooks.ports.git)
        .unwrap_or_else(|| content.context.er_dir.clone());
    // No admission check: a tour prepares its own diff and writes only
    // `tour.json`, so it can run beside a review flow.
    let diff_dir = er_store::kinds::prepared_inputs::tour_input_dir(&er_dir);
    bucket_dir(&er_dir, Some(below_bucket(&er_dir, &diff_dir)))
        .map_err(|e| refused(format!("Failed to create tour managed directory: {e}")))?;
    let raw = filtered(review_raw(&run.hooks.ports, content, "branch")?, content);
    if raw.trim().is_empty() {
        return Err(refused("Nothing to tour"));
    }
    let diff_hash = er_store::kinds::prepared_inputs::ensure_diff_artifacts(&diff_dir, &raw)
        .map_err(refused)?;
    let scope_label = if id.tour_context_is_pr() {
        "PR diff"
    } else {
        "branch diff"
    };
    let prompt = prompts::build_tour_prompt_split_dirs(
        scope_label,
        &diff_dir,
        &er_dir,
        "tour.json",
        &diff_hash,
    );
    let target = target(content, er_dir, "branch".to_string());
    queue(
        run,
        tasks::TOUR_TASK_KIND,
        tasks::TOUR_TASK_KIND,
        target,
        prompt,
        None,
    )
}

/// The prompt names the repo, not a diff.
pub fn importance(run: &RunTab<'_>) -> Result<(), ErError> {
    let content = run.content;
    if content.tab.identity().is_remote() {
        return Err(refused(
            "Ranking importance needs a local clone of this repo",
        ));
    }
    if content.tab.repo_root.is_empty() {
        return Err(refused(
            "Open a repository first — there is nothing to rank",
        ));
    }
    let er_dir = content.context.er_dir.clone();
    admit(&er_dir)?;
    let prompt =
        prompts::build_importance_prompt(&content.diff.meta.rules_key, &content.tab.repo_root);
    let target = target(content, er_dir, "branch".to_string());
    queue(
        run,
        prompts::IMPORTANCE_TASK_KIND,
        "importance",
        target,
        prompt,
        None,
    )
}

pub fn memory_condense(run: &RunTab<'_>) -> Result<(), ErError> {
    let content = run.content;
    let git = &*run.hooks.ports.git;
    let Some((owner, repo)) = crate::agent_jobs::memory_condense::condense_repo(
        git,
        &content.tab.repo_root,
        content.tab.remote_repo.as_deref(),
    ) else {
        return Err(refused(
            "Memory is kept per GitHub repository, and this one has no GitHub remote",
        ));
    };
    let store = er_store::layout::store();
    let authors = crate::agent_jobs::memory_condense::feedback_authors();
    let groups =
        crate::agent_jobs::memory_condense::condense_input(&store, &owner, &repo, &authors);
    if groups.is_empty() {
        return Err(refused(format!(
            "Nothing to learn yet: no finding was dismissed {} times in the last {} days",
            er_core::memory_condense::CONDENSE_MIN_DISMISSALS,
            er_core::memory_condense::CONDENSE_WINDOW_DAYS,
        )));
    }
    let prompt = er_agent::memory_condense_prompt::build_memory_condense_prompt(
        &format!("{owner}/{repo}"),
        &er_core::memory_condense::render_groups(&groups),
    );
    let er_dir = content.context.er_dir.clone();
    let target = target(content, er_dir, "branch".to_string());
    queue(
        run,
        er_agent::memory_condense_prompt::MEMORY_CONDENSE_TASK_KIND,
        er_agent::memory_condense_prompt::MEMORY_CONDENSE_TASK_KIND,
        target,
        prompt,
        None,
    )
}

pub fn expert(run: &RunTab<'_>, scope: &str, expert_id: &str) -> Result<(), ErError> {
    if er_core::experts::expert_by_id(expert_id).is_none() {
        return Err(refused(format!("Unknown expert: {expert_id}")));
    }
    let content = run.content;
    let scope = review_scope(content, scope)?;
    let er_dir = content.context.er_dir.clone();
    admit(&er_dir)?;
    bucket_dir(&er_dir, None)
        .map_err(|e| refused(format!("Failed to create branch managed directory: {e}")))?;
    let raw = review_raw(&run.hooks.ports, content, &scope)?;
    if raw.trim().is_empty() {
        return Err(refused("Nothing to review"));
    }
    let raw = filtered(raw, content);
    let diff_hash = review_inputs(
        &run.hooks.ports,
        content,
        &(run.hooks.config)(),
        &er_dir,
        &raw,
    )?;
    let sections = repo_sections(&run.hooks.ports, content, &raw);
    let prompt = sections.apply(prompts::build_expert_review_prompt_prepared_diff(
        &scope, &er_dir, expert_id, &diff_hash, None,
    ));
    let reviewer = ReviewerKind::Expert(expert_id.to_string());
    let target = target(content, er_dir, scope);
    let pr = target.pr_number;
    spawn_reviewer(
        run.host,
        run.hooks,
        &reviewer,
        target,
        prompt,
        ScopedLaunch::default(),
        false,
    )
    .map_err(refused)?;
    sections.record_reads(pr, "expert");
    Ok(())
}

pub fn professor(run: &RunTab<'_>) -> Result<(), ErError> {
    let mode = run.content.tab.mode;
    if run.content.context.is_remote {
        return Err(refused(
            "Professor is local-only in v1 — checkout the PR first",
        ));
    }
    if !matches!(
        mode,
        DiffMode::Branch | DiffMode::Unstaged | DiffMode::Staged
    ) {
        return Err(refused("Professor not available in this mode"));
    }
    let (er_dir, diff_hash, _) = prepared_view(run)?;
    let prompt = prompts::build_professor_review_prompt_prepared_diff(
        mode.git_mode(),
        &er_dir,
        None,
        None,
        &diff_hash,
    );
    lens(run, &ReviewerKind::Professor, er_dir, prompt)
}

pub fn triage(run: &RunTab<'_>) -> Result<(), ErError> {
    if run.content.context.is_remote {
        return Err(refused(
            "Triage is local-only in v1 — checkout the PR first",
        ));
    }
    let (er_dir, diff_hash, raw) = prepared_view(run)?;
    let mode = run.content.tab.mode;
    let sections = repo_sections(&run.hooks.ports, run.content, &raw);
    let prompt = sections.apply(prompts::build_triage_review_prompt_prepared_diff(
        mode.git_mode(),
        &er_dir,
        &diff_hash,
    ));
    lens(run, &ReviewerKind::Triage, er_dir, prompt)?;
    sections.record_reads(run.content.tab.identity().pr_number, "triage");
    Ok(())
}

fn prepared_view(run: &RunTab<'_>) -> Result<(String, String, String), ErError> {
    let content = run.content;
    let er_dir = content.context.er_dir.clone();
    admit(&er_dir)?;
    bucket_dir(&er_dir, None)
        .map_err(|e| refused(format!("Failed to create branch managed directory: {e}")))?;
    let scope = content.tab.mode.fetch_scope();
    let raw = filtered(review_raw(&run.hooks.ports, content, scope)?, content);
    if raw.trim().is_empty() {
        return Err(refused("Nothing to review"));
    }
    let config = (run.hooks.config)();
    let hash = review_inputs(&run.hooks.ports, content, &config, &er_dir, &raw)?;
    Ok((er_dir, hash, raw))
}

fn lens(
    run: &RunTab<'_>,
    reviewer: &ReviewerKind,
    er_dir: String,
    prompt: String,
) -> Result<(), ErError> {
    let scope = run.content.tab.mode.fetch_scope().to_string();
    let target = target(run.content, er_dir, scope);
    spawn_reviewer(
        run.host,
        run.hooks,
        reviewer,
        target,
        prompt,
        ScopedLaunch::default(),
        false,
    )
    .map_err(refused)
}

/// Through the agent launcher, as the tab commands run. The comments
/// are the tab's own: its actor relocated them at its last load.
pub fn validate(run: &RunTab<'_>, scope: &str) -> Result<(), ErError> {
    validate_inputs(run, scope, false)
}

pub fn validate_accepted(run: &RunTab<'_>, scope: &str) -> Result<(), ErError> {
    validate_inputs(run, scope, true)
}

fn validate_inputs(run: &RunTab<'_>, scope: &str, accepted_only: bool) -> Result<(), ErError> {
    use er_core::accepted_validation::{AskedRow, ASKED_FILE};
    let content = run.content;
    let scope = review_scope(content, scope)?;
    if content.context.is_remote {
        return Err(refused(
            "Validate review is local-only. Check out the PR locally first.",
        ));
    }
    let er_dir = content.context.er_dir.clone();
    admit(&er_dir)?;
    let has_review = !accepted_only && er_store::kinds::review::review_file_exists(&er_dir);
    let in_view = if accepted_only {
        0
    } else {
        github_comment_count(
            content.ai.state.github_comments.as_ref(),
            &content.context.comments_dir,
        )
    };
    // ADR 0114
    let owns_comments = er_dir == content.context.comments_dir;
    let comments_elsewhere = in_view > 0 && !owns_comments;
    let comment_count = if owns_comments { in_view } else { 0 };
    let nothing_to_check = |otherwise: &str| {
        refused(if comments_elsewhere {
            "GitHub comments are validated in PR Diff. Switch to PR Diff first."
        } else {
            otherwise
        })
    };
    let to_check = er_core::accepted_validation::rows_to_check(&content.ai.state);
    if !has_review && comment_count == 0 && to_check.is_empty() {
        return Err(nothing_to_check(
            "Nothing to validate. Run AI review or add GitHub comments first.",
        ));
    }
    let raw = review_raw(&run.hooks.ports, content, &scope)?;
    if raw.trim().is_empty() {
        return Err(refused("Nothing to validate"));
    }
    let to_check = if to_check.is_empty() {
        to_check
    } else {
        accepted_rows_placed_in(&content.ai.state, &raw)
    };
    if !has_review && comment_count == 0 && to_check.is_empty() {
        return Err(nothing_to_check("Nothing to validate"));
    }
    let diff_hash = er_core::hash::compute_diff_hash(&raw);
    if has_review || comment_count > 0 {
        er_store::kinds::prepared_inputs::ensure_diff_artifacts(&er_dir, &raw).map_err(refused)?;
    }
    let ports = &run.hooks.ports;
    let source = crate::review_flow::driver::review_md_source(ports, &content.tab.identity());
    let review_md = er_github::review_md::collect(&*ports.git, &*ports.github, &source, &raw);
    er_store::kinds::prepared_inputs::write_review_md(&er_dir, review_md.as_deref())
        .map_err(refused)?;
    let target = target(content, er_dir.clone(), scope.clone());
    // Told before the launch, so a validation that fails at once tells its
    // failure after it, never under it.
    let parts: Vec<String> = [
        has_review.then(|| "review".to_string()),
        (!to_check.is_empty()).then(|| format!("{} accepted", to_check.len())),
        (comment_count > 0).then(|| format!("{comment_count} comments")),
    ]
    .into_iter()
    .flatten()
    .collect();
    let elsewhere = if comments_elsewhere {
        ". GitHub comments are validated in PR Diff."
    } else {
        ""
    };
    (run.hooks.notify)(
        format!("Validation started ({}){elsewhere}", parts.join(" + ")),
        false,
    );
    let review = if has_review {
        let (review, validation) = validation_inputs(&er_dir);
        let prompt = prompts::build_validate_prompt_prepared_diff(
            &scope,
            &er_dir,
            &diff_hash,
            review.as_ref(),
            validation.as_ref(),
        );
        agent(run, target.clone(), "validate", &prompt)
    } else {
        Ok(())
    };
    let comments = if comment_count > 0 {
        let prompt =
            prompts::build_validate_github_comments_prompt_prepared_diff(&er_dir, &diff_hash);
        agent(run, target.clone(), "validate-comments", &prompt)
    } else {
        Ok(())
    };
    let accepted = if to_check.is_empty() {
        Ok(())
    } else {
        let (root, reviewed_ref) =
            crate::review_flow::driver::branch_execution_root(&content.tab.identity());
        let prompt = prompts::build_validate_accepted_prompt_prepared_diff(
            &er_dir,
            &diff_hash,
            &to_check,
            &er_store::layout::read_found::<er_core::accepted_validation::AcceptedValidation>(
                &er_dir,
                (),
            )
            .map(|held| held.outcomes)
            .unwrap_or_default(),
        );
        let prompt = prompts::with_reviewed_ref_note(prompt, reviewed_ref.as_deref());
        let asked: Vec<AskedRow> = (to_check.iter())
            .map(|row| AskedRow {
                id: row.id.clone(),
                accepted_at: row.accepted_at.clone(),
            })
            .collect();
        let asked = serde_json::to_string(&asked).map_err(|error| refused(error.to_string()))?;
        let inputs =
            er_core::prepared_diff::ScopedInputs::new(&raw, &[]).with_file(ASKED_FILE, asked);
        agent_in(
            run,
            target,
            root,
            "validate-accepted",
            &prompt,
            Some(inputs),
        )
    };
    let refusals: Vec<String> = [
        ("review", review),
        ("comments", comments),
        ("accepted findings", accepted),
    ]
    .into_iter()
    .filter_map(|(part, launched)| Some(format!("{part}: {}", launched.err()?.message)))
    .collect();
    if refusals.is_empty() {
        return Ok(());
    }
    let rest = if refusals.len() < parts.len() {
        ". The other checks are running"
    } else {
        ""
    };
    Err(refused(format!(
        "Not started: {}{rest}",
        refusals.join("; ")
    )))
}

// ADR 0142
fn accepted_rows_placed_in(
    ai: &er_core::ai_state::AiState,
    raw: &str,
) -> Vec<er_core::accepted_validation::RowToCheck> {
    use er_core::place::Place;
    let mut ai = ai.clone();
    let files = er_core::diff::parse_diff(raw);
    if let Some(review) = ai.review.as_mut() {
        let shown = review.clone();
        er_core::attach::attach_findings(
            review,
            &files,
            false,
            &er_core::attach::FileFacts::default(),
        );
        for (path, file) in &mut review.files {
            for (row, seen) in file.findings.iter_mut().zip(&shown.files[path].findings) {
                let seen_knows_more = match seen.place {
                    Place::OutsideHunks { .. } => row.place.is_detached(),
                    Place::Unverified => row.place == Place::Original,
                    _ => false,
                };
                if seen_knows_more {
                    row.place = seen.place;
                }
            }
        }
    }
    let mut rows = er_core::accepted_validation::rows_to_check(&ai);
    for row in &mut rows {
        match er_core::attach::placed_path(&files, &row.file) {
            Some(path) if path != row.file => {
                row.place = format!("{}, file renamed to {path}", row.place);
            }
            _ => {}
        }
    }
    rows
}

pub fn selection(config: &ErConfig) -> AiSelection {
    let hub = &config.ai_hub;
    let saved = hub.resolve_default_selection(&config.agent);
    let provider = hub.resolve_provider_id(saved.provider_id.as_deref());
    let model = provider
        .as_deref()
        .and_then(|provider| hub.resolve_model_id(provider, saved.model_id.as_deref()));
    let effort = er_core::config::resolve_effort_for_model(
        hub,
        &config.agent,
        provider.as_deref(),
        model.as_deref(),
        saved.effort.as_deref(),
        None,
    );
    AiSelection {
        provider_id: provider,
        model_id: model,
        effort,
    }
}

pub(crate) fn agent(
    run: &RunTab<'_>,
    target: BackgroundTaskTarget,
    name: &str,
    prompt: &str,
) -> Result<(), ErError> {
    agent_on_diff(run, target, name, prompt, None)
}

pub(crate) fn agent_on_diff(
    run: &RunTab<'_>,
    target: BackgroundTaskTarget,
    name: &str,
    prompt: &str,
    inputs: Option<er_core::prepared_diff::ScopedInputs>,
) -> Result<(), ErError> {
    let root = target.repo_root.clone();
    agent_in(run, target, root, name, prompt, inputs)
}

fn agent_in(
    run: &RunTab<'_>,
    target: BackgroundTaskTarget,
    repo_root: String,
    name: &str,
    prompt: &str,
    inputs: Option<er_core::prepared_diff::ScopedInputs>,
) -> Result<(), ErError> {
    let content = run.content;
    let config = (run.hooks.config)();
    let er_dir = target.er_dir.clone();
    tasks::hold_agent(run.host, run.hooks, target, name, |log_tx| {
        agent_prompt::launch_agent_prompt(agent_prompt::AgentPromptRequest {
            name,
            prompt,
            inputs,
            repo_root,
            er_dir,
            is_remote: content.context.is_remote,
            remote_repo: content.tab.remote_repo.clone(),
            post_context: crate::github_sync::post_context(&content.context),
            config: &config,
            selection: selection(&config),
            git: run.hooks.ports.git.clone(),
            github: run.hooks.ports.github.clone(),
            log_tx,
        })
    })
    .map(|_| ())
    .map_err(refused)
}

#[derive(Debug, Clone, Default)]
pub(crate) struct ScopedLaunch {
    pub(crate) stamp: Option<ScopedRunStamp>,
    pub(crate) inputs: Option<Arc<er_core::prepared_diff::ScopedInputs>>,
}

/// Queues one finding lens, under its task kind and command name; `quiet`
/// leaves its start for the caller to tell.
pub(crate) fn spawn_reviewer(
    host: &TaskHost,
    hooks: &TaskHooks,
    reviewer: &ReviewerKind,
    target: BackgroundTaskTarget,
    prompt: String,
    scoped: ScopedLaunch,
    quiet: bool,
) -> Result<(), String> {
    let ScopedLaunch { stamp, inputs } = scoped;
    let (kind, name, stamp) = match reviewer {
        ReviewerKind::Triage => (
            er_core::triage::triage_task_kind(),
            "triage".to_string(),
            None,
        ),
        ReviewerKind::General => ("review".to_string(), "review".to_string(), stamp),
        ReviewerKind::Professor => (
            er_core::professor::professor_task_kind(),
            "professor".to_string(),
            stamp,
        ),
        ReviewerKind::Expert(id) => {
            let def = er_core::experts::expert_by_id(id)
                .ok_or_else(|| format!("unknown expert: {id}"))?;
            (
                er_core::experts::expert_task_kind(id),
                format!("expert-{}", def.id),
                stamp,
            )
        }
    };
    crate::review_flow::arena::check_bucket_admission(&target.er_dir).map_err(|e| e.to_string())?;
    let launch = Launch {
        quiet,
        scoped_inputs: inputs,
        ..launch((hooks.config)(), &kind, &name, target, prompt, stamp)
    };
    tasks::enqueue(host, hooks, launch).map(|_| ())
}

fn queue(
    run: &RunTab<'_>,
    kind: &str,
    name: &str,
    target: BackgroundTaskTarget,
    prompt: String,
    stamp: Option<ScopedRunStamp>,
) -> Result<(), ErError> {
    let launch = launch((run.hooks.config)(), kind, name, target, prompt, stamp);
    tasks::enqueue(run.host, run.hooks, launch)
        .map(|_| ())
        .map_err(refused)
}

pub(crate) fn launch(
    config: Arc<ErConfig>,
    kind: &str,
    name: &str,
    target: BackgroundTaskTarget,
    prompt: String,
    scoped_stamp: Option<ScopedRunStamp>,
) -> Launch {
    Launch {
        kind: kind.to_string(),
        command_name: name.to_string(),
        target,
        prompt,
        prepared_diff: true,
        host_write_diagram: None,
        scoped_stamp,
        scoped_inputs: None,
        selection: selection(&config),
        config,
        quiet: false,
    }
}

pub(crate) fn target(content: &TabContent, er_dir: String, scope: String) -> BackgroundTaskTarget {
    let tab = &content.tab;
    BackgroundTaskTarget {
        repo_root: tab.repo_root.clone(),
        er_dir,
        branch_label: tab
            .local_branch_view
            .clone()
            .unwrap_or_else(|| tab.current_branch.clone()),
        base_branch: tab.base_branch.clone(),
        scope,
        pr_number: tab.pr_number,
        remote_repo: tab.remote_repo.clone(),
        managed_local: tab.remote_repo.is_none(),
    }
}

pub(crate) fn review_scope(content: &TabContent, scope: &str) -> Result<String, ErError> {
    resolve_review_scope_in(scope, content.tab.mode).map_err(refused)
}

fn below_bucket<'a>(er_dir: &str, dir: &'a str) -> &'a std::path::Path {
    let dir = std::path::Path::new(dir);
    dir.strip_prefix(er_dir).unwrap_or(dir)
}

pub(crate) fn admit(er_dir: &str) -> Result<(), ErError> {
    crate::review_flow::arena::check_bucket_admission(er_dir).map_err(|e| refused(e.to_string()))
}

pub(crate) fn review_raw(
    ports: &Ports,
    content: &TabContent,
    scope: &str,
) -> Result<String, ErError> {
    crate::flow_view::review_raw_diff(ports, content, scope).map_err(|e| refused(e.to_string()))
}

pub fn filtered(raw: String, content: &TabContent) -> String {
    let id = content.tab.identity();
    let ignore = crate::app_records::projects::pins::review_ignore_globs_for_repo(
        id.repo_root,
        id.remote_repo,
    );
    if ignore.is_empty() {
        raw
    } else {
        er_core::diff::filter_raw_diff_exclude_globs(&raw, &ignore)
    }
}

fn repo_sections(
    ports: &Ports,
    content: &TabContent,
    raw: &str,
) -> crate::knowledge_prompt::ReviewContext {
    let id = content.tab.identity();
    crate::knowledge_prompt::review_context(&*ports.git, id.repo_root, id.remote_repo, raw)
}

pub fn review_inputs(
    ports: &Ports,
    content: &TabContent,
    config: &ErConfig,
    er_dir: &str,
    raw: &str,
) -> Result<String, ErError> {
    let rules = crate::flow_view::review_rules(content, config);
    let source = crate::review_flow::driver::review_md_source(ports, &content.tab.identity());
    let review_md = er_github::review_md::collect(&*ports.git, &*ports.github, &source, raw);
    er_store::kinds::prepared_inputs::ensure_review_inputs(
        er_dir,
        raw,
        rules.as_rules(),
        review_md.as_deref(),
    )
    .map_err(refused)
}

pub fn resolve_review_scope_in(scope: &str, mode: DiffMode) -> Result<String, String> {
    let unavailable = || {
        format!(
            "AI review not available in {} view — switch to All changes, PR Diff, Unstaged, or Staged",
            mode.git_mode()
        )
    };
    let resolved = if scope == "current" {
        match mode {
            DiffMode::Branch | DiffMode::Unstaged | DiffMode::Staged => mode.git_mode().to_string(),
            // Guide (tour) reviews the branch diff it was built from.
            DiffMode::PrDiff | DiffMode::Tour => "branch".to_string(),
            _ => return Err(unavailable()),
        }
    } else if scope == "pr" {
        "branch".to_string()
    } else if matches!(scope, "branch" | "unstaged" | "staged") {
        if matches!(scope, "unstaged" | "staged") && mode == DiffMode::PrDiff {
            return Err(
                "Unstaged/Staged review not available in PR Diff — switch to Unstaged or Staged view"
                    .to_string(),
            );
        }
        scope.to_string()
    } else {
        return Err(format!("Invalid review scope: {scope}"));
    };
    let own = match mode {
        DiffMode::History => return Err(unavailable()),
        DiffMode::Unstaged | DiffMode::Staged => mode.git_mode(),
        _ => "branch",
    };
    if resolved != own {
        let switch_to = if resolved == "branch" {
            "All changes or PR Diff".to_string()
        } else {
            format!("{} view", view_label(&resolved))
        };
        return Err(format!(
            "{} review not available in {} view — switch to {switch_to}",
            view_label(&resolved),
            mode_label(mode),
        ));
    }
    Ok(resolved)
}

fn view_label(scope: &str) -> &'static str {
    match scope {
        "unstaged" => "Unstaged",
        "staged" => "Staged",
        _ => "Branch",
    }
}

const fn mode_label(mode: DiffMode) -> &'static str {
    match mode {
        DiffMode::Branch => "All changes",
        DiffMode::Unstaged => "Unstaged",
        DiffMode::Staged => "Staged",
        DiffMode::History => "History",
        DiffMode::Conflicts => "Conflicts",
        DiffMode::Hidden => "Hidden",
        DiffMode::PrDiff => "PR Diff",
        DiffMode::Tour => "Guide",
    }
}

fn validation_inputs(
    er_dir: &str,
) -> (
    Option<er_core::review::ErReview>,
    Option<er_core::validation::ValidationReview>,
) {
    let Some(base) = er_store::layout::read_found::<er_core::review::ErReview>(er_dir, ()) else {
        return (None, None);
    };
    let mut review = Some(base);
    if let Some(overlay) = er_store::layout::read_found::<er_core::scoped::ScopedReview>(er_dir, ())
    {
        apply_scoped_review(&mut review, &overlay);
    }
    let validation =
        er_store::layout::read_found::<er_core::validation::ValidationReview>(er_dir, ());
    (review, validation)
}

fn github_comment_count(
    loaded: Option<&er_core::annotations::ErGithubComments>,
    comments_dir: &str,
) -> usize {
    if let Some(gc) = loaded {
        return er_core::comments::count_eligible_github_comments(gc);
    }
    let store = er_store::layout::store();
    if let Ok(scope) = er_store::Scope::dir(comments_dir) {
        if let Ok(er_store::Loaded::Found(stored)) =
            er_store::kinds::annotation_store::load_github_comments(&store, &scope)
        {
            return er_core::comments::count_eligible_github_comments(&stored.value);
        }
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_review_scope_accepts_pr_diff_mode() {
        let mode = DiffMode::PrDiff;
        assert_eq!(resolve_review_scope_in("branch", mode).unwrap(), "branch");
        assert_eq!(resolve_review_scope_in("current", mode).unwrap(), "branch");
        assert_eq!(resolve_review_scope_in("pr", mode).unwrap(), "branch");
    }

    #[test]
    fn validate_prompt_lists_scoped_findings() {
        const HASH: &str = "abc123abc123abc123abc123abc123abc123abc123abc123abc123abc123abc1";
        let dir = tempfile::tempdir().unwrap();
        er_store::root::with_test_storage_root(dir.path(), || {
            let path = dir.path();
            er_store::sidecar_fixtures::write_sidecar_json::<er_core::review::ErReview>(
                path,
                serde_json::json!({
                    "version": 1, "diff_hash": HASH, "created_at": "t0",
                    "files": {
                        "src/a.rs": { "risk": "medium", "findings": [
                            { "id": "a1", "severity": "medium", "title": "Old A", "line_start": 1 }
                        ] },
                        "src/b.rs": { "risk": "medium", "findings": [
                            { "id": "b1", "severity": "medium", "title": "Already dropped",
                              "line_start": 2, "confidence": "dropped" }
                        ] }
                    }
                }),
            );
            er_store::sidecar_fixtures::write_sidecar_json::<er_core::scoped::ScopedReview>(
                path,
                serde_json::json!({
                    "version": 1, "diff_hash": HASH, "created_at": "t1",
                    "files": { "src/a.rs": { "risk": "medium", "findings": [
                        { "id": "n1", "severity": "medium", "title": "New A", "line_start": 5 }
                    ] } },
                    "scope_paths": ["src/a.rs"],
                    "base_diff_hash": HASH,
                    "base_created_at": "t0",
                    "host_stamped": true
                }),
            );
            let old_key = er_core::identity::finding_key("src/a.rs", Some(1), None, "Old A");
            let new_key = er_core::identity::finding_key("src/a.rs", Some(5), None, "New A");
            er_store::sidecar_fixtures::write_sidecar_json::<er_core::validation::ValidationReview>(
                path,
                serde_json::json!({
                    "version": 1, "diff_hash": HASH, "review_created_at": "t0",
                    "created_at": "t1",
                    "outcomes": [{ "key": new_key, "file": "src/a.rs", "result": "persists" }]
                }),
            );

            let er_dir = path.to_str().unwrap();
            let (review, validation) = validation_inputs(er_dir);
            let prompt = prompts::build_validate_prompt_prepared_diff(
                "branch",
                er_dir,
                HASH,
                review.as_ref(),
                validation.as_ref(),
            );

            assert!(prompt.contains(&new_key), "{prompt}");
            assert!(prompt.contains("New A"), "the scoped row is listed");
            assert!(!prompt.contains(&old_key), "the replaced row is gone");
            let dropped_key =
                er_core::identity::finding_key("src/b.rs", Some(2), None, "Already dropped");
            assert!(
                !prompt.contains(&dropped_key) && !prompt.contains("Already dropped"),
                "inactive rows are not validated"
            );
            assert!(prompt.contains("t0"), "the review generation is named");
        });
    }

    #[test]
    fn a_row_in_an_unparsed_file_is_placed_before_the_check() {
        let mut ai = er_core::ai_state::AiState::default();
        ai.review = serde_json::from_value(serde_json::json!({
            "version": 1, "diff_hash": "now", "created_at": "t0",
            "files": {"src/a.rs": {"risk": "low", "findings": [{
                "id": "f1", "severity": "low", "title": "Moved",
                "hunk_index": 0, "line_start": 40, "line_content": "moved();"
            }]}}
        }))
        .unwrap();
        ai.unchecked_accepted.insert("f1".into(), "t0".into());
        for file in ai.review.as_mut().unwrap().files.values_mut() {
            file.findings[0].earlier_review = true;
        }
        let raw = "diff --git a/src/a.rs b/src/a.rs\n--- a/src/a.rs\n+++ b/src/a.rs\n\
                   @@ -80,1 +80,2 @@\n keep();\n+moved();\n";
        let rows = accepted_rows_placed_in(&ai, raw);
        assert_eq!(rows[0].line, Some(40));
        assert_eq!(rows[0].place, "moved to line 81");

        for file in ai.review.as_mut().unwrap().files.values_mut() {
            file.findings[0].place = er_core::place::Place::Moved {
                hunk_index: Some(0),
                line_start: 60,
                line_end: None,
            };
        }
        let rows = accepted_rows_placed_in(&ai, raw);
        assert_eq!(
            rows[0].place, "moved to line 81",
            "the diff being checked wins"
        );

        for file in ai.review.as_mut().unwrap().files.values_mut() {
            let row = &mut file.findings[0];
            row.line_content.clear();
            row.earlier_review = false;
            row.place = er_core::place::Place::Unverified;
        }
        let rows = accepted_rows_placed_in(&ai, raw);
        assert_eq!(rows.len(), 1, "a row the view offered is not left out");
    }

    #[test]
    fn validate_inputs_are_empty_without_a_review() {
        let dir = tempfile::tempdir().unwrap();
        er_store::root::with_test_storage_root(dir.path(), || {
            let (review, validation) = validation_inputs(dir.path().to_str().unwrap());
            assert!(review.is_none());
            assert!(validation.is_none());
        });
    }

    #[test]
    fn resolve_review_scope_accepts_tour_mode() {
        // Guide (tour) reviews the branch diff it was regrouped from.
        let mode = DiffMode::Tour;
        assert_eq!(resolve_review_scope_in("branch", mode).unwrap(), "branch");
        assert_eq!(resolve_review_scope_in("current", mode).unwrap(), "branch");
    }

    #[test]
    fn a_row_in_a_renamed_file_names_the_new_path() {
        let raw = "diff --git a/src/old.rs b/src/new.rs\nsimilarity index 80%\n\
                   rename from src/old.rs\nrename to src/new.rs\n\
                   --- a/src/old.rs\n+++ b/src/new.rs\n@@ -1,1 +1,2 @@\n one\n+two\n";
        let review = serde_json::from_value(serde_json::json!({
            "version": 1, "diff_hash": "h", "files": {"src/old.rs": {"risk": "low", "findings": [{
                "id": "f1", "severity": "high", "title": "t", "line_start": 1,
                "line_content": "two"
            }]}}
        }))
        .unwrap();
        let mut ai = er_core::ai_state::AiState::default();
        ai.review = Some(review);
        ai.unchecked_accepted.insert("f1".into(), "t0".into());
        for file in ai.review.as_mut().unwrap().files.values_mut() {
            file.findings[0].earlier_review = true;
        }
        let rows = accepted_rows_placed_in(&ai, raw);
        assert_eq!(rows[0].file, "src/old.rs");
        assert_eq!(rows[0].place, "moved to line 2, file renamed to src/new.rs");
    }
}
