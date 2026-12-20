//! The scoped review: the chosen lenses over the chosen files, or over the
//! whole diff, told to the person once. Planned here as every other run is
//! (ADR 0074).

use er_protocol::ErError;

use std::sync::Arc;

use er_core::prepared_diff::ScopedInputs;

use super::{
    admit, bucket_dir, review_inputs, review_raw, review_scope, spawn_reviewer, target, RunTab,
    ScopedLaunch,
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
    let mut scope_paths = paths;
    scope_paths.sort();
    scope_paths.dedup();
    let inputs = scoped_inputs(&er_dir, &raw, &scope_paths).map_err(refused)?;
    let full = super::filtered(raw, content);
    let config = (run.hooks.config)();
    let full_hash = review_inputs(&run.hooks.ports, content, &config, &er_dir, &full)?;
    let diff_hash = inputs.as_ref().map_or_else(
        || full_hash.clone(),
        |inputs| inputs.diff_hash().to_string(),
    );
    let stamps = if inputs.is_some() {
        let mut stamps = scope_stamps(&er_dir, &scope_paths, &reviewers, None);
        advance_unmoved_overlays(&er_dir, &mut stamps, &full_hash);
        stamps
    } else {
        Default::default()
    };
    let (started, skipped) = spawn_scoped_reviewers(
        &mut |reviewer, target, prompt, stamp| {
            let scoped = ScopedLaunch {
                stamp,
                inputs: inputs.clone(),
            };
            // The run's own message below is its one notice.
            spawn_reviewer(run.host, run.hooks, reviewer, target, prompt, scoped, true)
        },
        target(content, er_dir, scope),
        &reviewers,
        focus_prompt.as_deref(),
        &diff_hash,
        &stamps,
        super::memory(&run.hooks.ports, content).as_deref(),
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
        inputs.is_some().then_some(scope_paths.len()),
    );
    (run.hooks.notify)(message, false);
    Ok(())
}

fn scoped_inputs(
    er_dir: &str,
    raw: &str,
    scope_paths: &[String],
) -> Result<Option<Arc<ScopedInputs>>, String> {
    if scope_paths.is_empty() {
        return Ok(None);
    }
    let filtered = er_core::diff::filter_raw_diff_by_paths(raw, scope_paths);
    if filtered.trim().is_empty() {
        return Err("No diff for selected files".to_string());
    }
    // The agent writes only its lens's overlay; the host stamps the
    // scope and the base identity on exit.
    bucket_dir(er_dir, Some(std::path::Path::new("scoped/experts")))
        .map_err(|e| format!("Failed to create scoped output directory: {e}"))?;
    Ok(Some(Arc::new(ScopedInputs::new(&filtered, scope_paths))))
}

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
pub(crate) fn scope_stamps(
    er_dir: &str,
    scope_paths: &[String],
    reviewer_kinds: &[String],
    advances_to: Option<&str>,
) -> std::collections::HashMap<String, er_core::scoped::ScopedRunStamp> {
    use er_core::experts::ReviewerKind;

    let er_path = std::path::Path::new(er_dir);
    let store = er_store::layout::store();
    let Ok(scope) = er_store::Scope::dir(er_dir) else {
        return std::collections::HashMap::new();
    };
    let mut stamps = std::collections::HashMap::new();
    for kind in reviewer_kinds {
        let Some(parsed) = er_core::experts::parse_reviewer_kind(kind) else {
            continue;
        };
        let (command_name, base) = match &parsed {
            ReviewerKind::Triage => continue,
            ReviewerKind::General => (
                "review".to_string(),
                base_identity(&store, &scope, (), |review: &er_core::review::ErReview| {
                    (&review.diff_hash, &review.created_at)
                }),
            ),
            ReviewerKind::Professor => (
                "professor".to_string(),
                base_identity(
                    &store,
                    &scope,
                    (),
                    |review: &er_core::professor::ProfessorReview| {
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
                        |review: &er_core::experts::ExpertReview| {
                            (&review.diff_hash, &review.created_at)
                        },
                    ),
                )
            }
        };
        let Some(overlay_path) = er_store::kinds::scoped_stamp::scoped_overlay_path(&command_name)
        else {
            continue;
        };
        stamps.insert(
            kind.clone(),
            er_core::scoped::ScopedRunStamp {
                scope_paths: scope_paths.to_vec(),
                base_diff_hash: base.0,
                base_created_at: base.1,
                previous_overlay: previous_overlay(&store, &scope, &er_path.join(&overlay_path)),
                advances_to: advances_to.map(str::to_string),
            },
        );
    }
    stamps
}

// ADR 0107
pub(crate) fn advance_unmoved_overlays(
    er_dir: &str,
    stamps: &mut std::collections::HashMap<String, er_core::scoped::ScopedRunStamp>,
    full_hash: &str,
) {
    let store = er_store::layout::store();
    let Ok(scope) = er_store::Scope::dir(er_dir) else {
        return;
    };
    for (kind, stamp) in stamps.iter_mut() {
        if overlay_diff_hash(&store, &scope, kind).as_deref() == Some(full_hash) {
            stamp.advances_to = Some(full_hash.to_string());
        }
    }
}

fn overlay_diff_hash(
    store: &er_store::ArtifactStore,
    scope: &er_store::Scope,
    kind: &str,
) -> Option<String> {
    use er_core::experts::ReviewerKind;
    use er_core::scoped::{ScopedExpertReview, ScopedProfessorReview, ScopedReview};

    let (hash, _) = match er_core::experts::parse_reviewer_kind(kind)? {
        ReviewerKind::Triage => return None,
        ReviewerKind::General => base_identity(store, scope, (), |overlay: &ScopedReview| {
            (&overlay.diff_hash, &overlay.created_at)
        }),
        ReviewerKind::Professor => {
            base_identity(store, scope, (), |overlay: &ScopedProfessorReview| {
                (&overlay.diff_hash, &overlay.created_at)
            })
        }
        ReviewerKind::Expert(id) => base_identity(
            store,
            scope,
            er_store::ExpertId::new(&id).ok()?,
            |overlay: &ScopedExpertReview| (&overlay.diff_hash, &overlay.created_at),
        ),
    };
    (!hash.is_empty()).then_some(hash)
}

fn previous_overlay(
    store: &er_store::ArtifactStore,
    scope: &er_store::Scope,
    path: &std::path::Path,
) -> Option<Vec<u8>> {
    match store.read_file_below(scope, path, u64::MAX) {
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

type SpawnReviewer<'a> = dyn FnMut(
        &er_core::experts::ReviewerKind,
        er_core::task_target::BackgroundTaskTarget,
        String,
        Option<er_core::scoped::ScopedRunStamp>,
    ) -> Result<(), String>
    + 'a;

fn spawn_scoped_reviewers(
    spawn: &mut SpawnReviewer<'_>,
    target: er_core::task_target::BackgroundTaskTarget,
    reviewer_kinds: &[String],
    focus_prompt: Option<&str>,
    diff_hash: &str,
    stamps: &std::collections::HashMap<String, er_core::scoped::ScopedRunStamp>,
    memory: Option<&str>,
) -> Result<(Vec<String>, Vec<String>), String> {
    use er_agent::prompts;
    use er_core::experts::ReviewerKind;

    let scope = target.scope.as_str();
    let er_dir = target.er_dir.as_str();

    let mut started = Vec::new();
    let mut skipped = Vec::new();

    for kind in reviewer_kinds {
        let parsed = er_core::experts::parse_reviewer_kind(kind)
            .ok_or_else(|| format!("Unknown reviewer: {kind}"))?;
        let label = er_core::experts::list_ai_reviewers()
            .into_iter()
            .find(|r| r.kind == *kind)
            .map(|r| r.label)
            .unwrap_or_else(|| kind.clone());
        let stamp = stamps.get(kind).cloned();

        let spawn_result = match &parsed {
            ReviewerKind::Triage => {
                let prompt = prompts::with_memory_section(
                    prompts::build_triage_review_prompt_prepared_diff(scope, er_dir, diff_hash),
                    memory,
                );
                spawn(&parsed, target.clone(), prompt, None)
            }
            ReviewerKind::General => {
                let overlay = er_store::kinds::scoped_stamp::scoped_overlay_path("review");
                let prompt = prompts::with_memory_section(
                    prompts::append_file_scope_if_present(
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
                    ),
                    memory,
                );
                spawn(&parsed, target.clone(), prompt, stamp)
            }
            ReviewerKind::Expert(id) => {
                let overlay =
                    er_store::kinds::scoped_stamp::scoped_overlay_path(&format!("expert-{id}"));
                let prompt = prompts::with_memory_section(
                    prompts::append_file_scope_if_present(
                        prompts::build_expert_review_prompt_prepared_diff(
                            scope,
                            er_dir,
                            id,
                            diff_hash,
                            overlay.as_deref(),
                        ),
                        er_dir,
                        overlay.as_deref(),
                    ),
                    memory,
                );
                spawn(&parsed, target.clone(), prompt, stamp)
            }
            ReviewerKind::Professor => {
                let overlay = er_store::kinds::scoped_stamp::scoped_overlay_path("professor");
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
