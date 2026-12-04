//! The scoped review: the chosen lenses over the chosen files, or over the
//! whole diff, told to the person once. Planned here as every other run is
//! (ADR 0074).

use er_protocol::ErError;

use super::{
    admit, bucket_dir, review_inputs, review_raw, review_scope, spawn_reviewer, target, RunTab,
};
use crate::tasks::refused;

/// A scoped review request with at least one reviewer. A front end builds
/// it before it looks up the tab, so an empty pick is refused first.
#[derive(Debug)]
pub struct ScopedAsk {
    scope: String,
    paths: Vec<String>,
    reviewers: Vec<String>,
    focus_prompt: Option<String>,
}

impl ScopedAsk {
    pub fn new(
        scope: String,
        paths: Vec<String>,
        reviewers: Vec<String>,
        focus_prompt: Option<String>,
    ) -> Result<Self, ErError> {
        if reviewers.is_empty() {
            return Err(refused("No reviewers selected"));
        }
        Ok(Self {
            scope,
            paths,
            reviewers,
            focus_prompt,
        })
    }
}

/// Runs the reviewers over the paths, or over the whole diff when there are
/// none, and tells the person who started.
pub fn scoped(run: &RunTab<'_>, ask: ScopedAsk) -> Result<(), ErError> {
    let ScopedAsk {
        scope,
        paths,
        reviewers,
        focus_prompt,
    } = ask;
    let content = run.content;
    let scope = review_scope(content, &scope)?;
    let er_dir = content.context.er_dir.clone();
    admit(&er_dir)?;
    bucket_dir(&er_dir, None)
        .map_err(|e| refused(format!("Failed to create branch managed directory: {e}")))?;
    let raw = review_raw(&run.hooks.ports, content, &scope)?;
    if raw.trim().is_empty() {
        return Err(refused("Nothing to review"));
    }
    let id = content.tab.identity();
    let (scoped_files, scope_paths, diff_body) =
        scoped_diff(&er_dir, raw, paths, id.repo_root, id.remote_repo).map_err(refused)?;
    let config = (run.hooks.config)();
    let diff_hash = review_inputs(&run.hooks.ports, content, &config, &er_dir, &diff_body)?;
    let stamps = if scoped_files {
        scope_stamps(&er_dir, &scope_paths, &reviewers)
    } else {
        Default::default()
    };
    let (started, skipped) = spawn_scoped_reviewers(
        &mut |reviewer, target, prompt, stamp| {
            // The run's own message below is its one notice.
            spawn_reviewer(run.host, run.hooks, reviewer, target, prompt, stamp, true)
        },
        target(content, er_dir, scope),
        &reviewers,
        focus_prompt.as_deref(),
        &diff_hash,
        &stamps,
    )
    .map_err(refused)?;
    if started.is_empty() && !skipped.is_empty() {
        return Err(refused(format!(
            "All selected reviewers already running: {}",
            skipped.join(", ")
        )));
    }
    let message = scoped_message(
        &started,
        &skipped,
        scoped_files.then_some(scope_paths.len()),
    );
    (run.hooks.notify)(message, false);
    Ok(())
}

/// The diff a scoped run reviews: `raw` cut to `paths` (sorted, without
/// duplicates) with the file manifest and the overlay directory written into
/// the bucket, or the whole diff without the project's ignored files when
/// `paths` is empty. Answers whether it is scoped, the paths and the diff.
fn scoped_diff(
    er_dir: &str,
    raw: String,
    paths: Vec<String>,
    repo_root: &str,
    remote_repo: Option<&str>,
) -> Result<(bool, Vec<String>, String), String> {
    let scoped_files = !paths.is_empty();
    let mut scope_paths = paths;
    scope_paths.sort();
    scope_paths.dedup();
    let diff_body = if scoped_files {
        let filtered = er_engine::git::filter_raw_diff_by_paths(&raw, &scope_paths);
        if filtered.trim().is_empty() {
            return Err("No diff for selected files".to_string());
        }
        let manifest = scope_paths.join("\n");
        super::write_bucket_scratch(
            er_dir,
            "review-files.txt",
            format!("{manifest}\n").as_bytes(),
        )
        .map_err(|e| format!("Failed to write review-files.txt: {e}"))?;
        // The agent writes only its lens's overlay; the host stamps the
        // scope and the base identity on exit.
        bucket_dir(er_dir, Some(std::path::Path::new("scoped/experts")))
            .map_err(|e| format!("Failed to create scoped output directory: {e}"))?;
        filtered
    } else {
        let ignore = er_engine::projects_pins::review_ignore_globs_for_repo(repo_root, remote_repo);
        if ignore.is_empty() {
            raw
        } else {
            er_engine::git::filter_raw_diff_exclude_globs(&raw, &ignore)
        }
    };
    Ok((scoped_files, scope_paths, diff_body))
}

/// What a scoped run tells the person: who started, over how many files,
/// and who was already running.
fn scoped_message(started: &[String], skipped: &[String], file_count: Option<usize>) -> String {
    let file_note = match file_count {
        Some(count) => format!(" for {count} file{}", if count == 1 { "" } else { "s" }),
        None => String::new(),
    };
    if skipped.is_empty() {
        format!(
            "Started {} reviewer(s){file_note}: {}",
            started.len(),
            started.join(", ")
        )
    } else {
        format!(
            "Started {} reviewer(s){file_note}: {} (skipped: {})",
            started.len(),
            started.join(", "),
            skipped.join(", ")
        )
    }
}

/// Per-lens stamps for a scoped run: the sorted selected paths, the base
/// file's identity captured before the agent starts, and the overlay bytes.
fn scope_stamps(
    er_dir: &str,
    scope_paths: &[String],
    reviewer_kinds: &[String],
) -> std::collections::HashMap<String, er_engine::ai::ScopedRunStamp> {
    use er_engine::ai::ReviewerKind;

    let er_path = std::path::Path::new(er_dir);
    let store = er_engine::store_registry::store();
    let Ok(scope) = er_store::Scope::dir(er_dir) else {
        return std::collections::HashMap::new();
    };
    let mut stamps = std::collections::HashMap::new();
    for kind in reviewer_kinds {
        let Some(parsed) = er_engine::ai::parse_reviewer_kind(kind) else {
            continue;
        };
        let (command_name, base) = match &parsed {
            ReviewerKind::Triage => continue,
            ReviewerKind::General => (
                "review".to_string(),
                base_identity(&store, &scope, (), |review: &er_engine::ai::ErReview| {
                    (&review.diff_hash, &review.created_at)
                }),
            ),
            ReviewerKind::Professor => (
                "professor".to_string(),
                base_identity(
                    &store,
                    &scope,
                    (),
                    |review: &er_engine::ai::ProfessorReview| {
                        (&review.diff_hash, &review.created_at)
                    },
                ),
            ),
            ReviewerKind::Expert(id) => {
                let Ok(slot) = er_store::ExpertId::new(id) else {
                    continue;
                };
                (
                    format!("expert-{id}"),
                    base_identity(
                        &store,
                        &scope,
                        slot,
                        |review: &er_engine::ai::ExpertReview| {
                            (&review.diff_hash, &review.created_at)
                        },
                    ),
                )
            }
        };
        let Some(overlay_path) = er_engine::ai::scoped_overlay_path(&command_name) else {
            continue;
        };
        stamps.insert(
            kind.clone(),
            er_engine::ai::ScopedRunStamp {
                scope_paths: scope_paths.to_vec(),
                base_diff_hash: base.0,
                base_created_at: base.1,
                previous_overlay: previous_overlay(&store, &scope, &er_path.join(&overlay_path)),
            },
        );
    }
    stamps
}

fn previous_overlay(
    store: &er_store::ArtifactStore,
    scope: &er_store::Scope,
    path: &std::path::Path,
) -> Option<Vec<u8>> {
    match store.read_file_below(scope, path, er_store::MAX_ARTIFACT_BYTES) {
        Ok(er_store::Loaded::Found(stored)) => Some(stored.value),
        _ => None,
    }
}

/// The `(diff_hash, created_at)` of a lens's full file, empty when absent.
/// Read through the store so an old enveloped file resolves the same way the
/// loader will read it.
fn base_identity<T: er_store::Artifact>(
    store: &er_store::ArtifactStore,
    scope: &er_store::Scope,
    slot: T::Slot,
    pick: impl Fn(&T) -> (&str, &str),
) -> (String, String) {
    let Ok(key) = er_store::ArtifactKey::<T>::new(scope.clone(), slot) else {
        return (String::new(), String::new());
    };
    let Ok(er_store::Loaded::Found(stored)) = store.read(&key) else {
        return (String::new(), String::new());
    };
    let (diff_hash, created_at) = pick(&stored.value);
    (diff_hash.to_string(), created_at.to_string())
}

/// Starts one scoped reviewer through `spawn`, which takes its kind, its
/// target, its prompt and its stamp.
type SpawnReviewer<'a> = dyn FnMut(
        &er_engine::ai::ReviewerKind,
        er_engine::task_target::BackgroundTaskTarget,
        String,
        Option<er_engine::ai::ScopedRunStamp>,
    ) -> Result<(), String>
    + 'a;

fn spawn_scoped_reviewers(
    spawn: &mut SpawnReviewer<'_>,
    target: er_engine::task_target::BackgroundTaskTarget,
    reviewer_kinds: &[String],
    focus_prompt: Option<&str>,
    diff_hash: &str,
    stamps: &std::collections::HashMap<String, er_engine::ai::ScopedRunStamp>,
) -> Result<(Vec<String>, Vec<String>), String> {
    use er_engine::ai::{prompts, ReviewerKind};

    let scope = target.scope.as_str();
    let er_dir = target.er_dir.as_str();

    let mut started = Vec::new();
    let mut skipped = Vec::new();

    for kind in reviewer_kinds {
        let parsed = er_engine::ai::parse_reviewer_kind(kind)
            .ok_or_else(|| format!("Unknown reviewer: {kind}"))?;
        let label = er_engine::ai::list_ai_reviewers()
            .into_iter()
            .find(|r| r.kind == *kind)
            .map(|r| r.label)
            .unwrap_or_else(|| kind.clone());
        let stamp = stamps.get(kind).cloned();

        let spawn_result = match &parsed {
            ReviewerKind::Triage => {
                let prompt =
                    prompts::build_triage_review_prompt_prepared_diff(scope, er_dir, diff_hash);
                spawn(&parsed, target.clone(), prompt, None)
            }
            ReviewerKind::General => {
                let overlay = er_engine::ai::scoped_overlay_path("review");
                let prompt = prompts::append_file_scope_if_present(
                    prompts::build_review_prompt_prepared_diff(
                        scope,
                        er_dir,
                        &target.base_branch,
                        &target.branch_label,
                        diff_hash,
                        overlay.as_deref(),
                    ),
                    er_dir,
                    overlay.as_deref(),
                );
                spawn(&parsed, target.clone(), prompt, stamp)
            }
            ReviewerKind::Expert(id) => {
                let overlay = er_engine::ai::scoped_overlay_path(&format!("expert-{id}"));
                let prompt = prompts::append_file_scope_if_present(
                    prompts::build_expert_review_prompt_prepared_diff(
                        scope,
                        er_dir,
                        id,
                        diff_hash,
                        overlay.as_deref(),
                    ),
                    er_dir,
                    overlay.as_deref(),
                );
                spawn(&parsed, target.clone(), prompt, stamp)
            }
            ReviewerKind::Professor => {
                let overlay = er_engine::ai::scoped_overlay_path("professor");
                let prompt = prompts::append_file_scope_if_present(
                    prompts::build_professor_review_prompt_prepared_diff(
                        scope,
                        er_dir,
                        focus_prompt,
                        overlay.as_deref(),
                        diff_hash,
                    ),
                    er_dir,
                    overlay.as_deref(),
                );
                spawn(&parsed, target.clone(), prompt, stamp)
            }
        };

        match spawn_result {
            Ok(()) => started.push(label),
            Err(msg) => {
                if msg.contains("already running") {
                    skipped.push(label);
                } else {
                    return Err(msg);
                }
            }
        }
    }

    Ok((started, skipped))
}
