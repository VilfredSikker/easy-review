use er_protocol::ErError;

use std::sync::Arc;

use er_core::prepared_diff::ScopedInputs;
use er_store::kinds::scoped_stamp::{advance_unmoved_overlays, scope_stamps};
use er_store::scratch::bucket_dir;

use super::{
    admit, review_inputs, review_scope, reviewable_raw, spawn_reviewer, target, RunTab,
    ScopedLaunch,
};
use crate::tasks::refused;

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

// ADR 0188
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
    let full = reviewable_raw(&run.hooks.ports, content, &scope, "Nothing to review")?;
    let (inputs, scope_paths) = scoped_inputs(&er_dir, &full, paths).map_err(refused)?;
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
    let sections = {
        let id = content.tab.identity();
        let paths = if scope_paths.is_empty() {
            crate::knowledge_prompt::diff_paths(&full)
        } else {
            scope_paths.clone()
        };
        crate::knowledge_prompt::review_context_for_paths(
            &*run.hooks.ports.git,
            id.repo_root,
            id.remote_repo,
            &paths,
        )
    };
    let target = target(content, er_dir, scope);
    let pr = target.pr_number;
    let (started, skipped) = spawn_scoped_reviewers(
        &mut |reviewer, target, prompt, stamp| {
            let scoped = ScopedLaunch {
                stamp,
                inputs: inputs.clone(),
            };
            spawn_reviewer(run.host, run.hooks, reviewer, target, prompt, scoped, true)
        },
        target,
        &reviewers,
        focus_prompt.as_deref(),
        &diff_hash,
        &stamps,
        sections.sections(),
    )
    .map_err(refused)?;
    if !started.is_empty() {
        sections.record_reads(pr, "scoped");
    }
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
    selected: Vec<String>,
) -> Result<(Option<Arc<ScopedInputs>>, Vec<String>), String> {
    if selected.is_empty() {
        return Ok((None, selected));
    }
    let filtered = er_core::diff::filter_raw_diff_by_paths(raw, &selected);
    if filtered.trim().is_empty() {
        return Err("No diff for selected files".to_string());
    }
    let in_diff = crate::knowledge_prompt::diff_paths(&filtered);
    bucket_dir(er_dir, Some(std::path::Path::new("scoped/experts")))
        .map_err(|e| format!("Failed to create scoped output directory: {e}"))?;
    let inputs = Arc::new(ScopedInputs::new(&filtered, &in_diff));
    Ok((Some(inputs), in_diff))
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
    sections: er_agent::prompts::RepoSections<'_>,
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
                let prompt = sections.apply(prompts::build_triage_review_prompt_prepared_diff(
                    scope, er_dir, diff_hash,
                ));
                spawn(&parsed, target.clone(), prompt, None)
            }
            ReviewerKind::General => {
                let overlay = er_store::kinds::scoped_stamp::scoped_overlay_path("review");
                let prompt = sections.apply(prompts::append_file_scope_if_present(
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
                ));
                spawn(&parsed, target.clone(), prompt, stamp)
            }
            ReviewerKind::Expert(id) => {
                let overlay =
                    er_store::kinds::scoped_stamp::scoped_overlay_path(&format!("expert-{id}"));
                let prompt = sections.apply(prompts::append_file_scope_if_present(
                    prompts::build_expert_review_prompt_prepared_diff(
                        scope,
                        er_dir,
                        id,
                        diff_hash,
                        overlay.as_deref(),
                    ),
                    er_dir,
                    overlay.as_deref(),
                ));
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

#[cfg(test)]
mod tests {
    use super::scoped_inputs;

    const RAW: &str = "diff --git a/src/a.rs b/src/a.rs\n--- a/src/a.rs\n+++ b/src/a.rs\n@@ -1 +1 @@\n-old\n+new\n";

    #[test]
    fn a_selected_path_the_reviewed_diff_lacks_is_neither_staged_nor_stamped() {
        let dir = tempfile::tempdir().unwrap();
        let er_dir = dir.path().join("bucket");
        let selected = vec!["src/a.rs".to_string(), "Cargo.lock".to_string()];
        let (inputs, scope_paths) = er_store::root::with_test_storage_root(dir.path(), || {
            scoped_inputs(er_dir.to_str().unwrap(), RAW, selected)
        })
        .unwrap();
        assert_eq!(scope_paths, vec!["src/a.rs".to_string()]);
        let inputs = inputs.unwrap();
        let manifest = inputs
            .files()
            .iter()
            .find(|(name, _)| *name == "review-files.txt")
            .map(|(_, text)| text.as_str());
        assert_eq!(manifest, Some("src/a.rs\n"));
    }

    #[test]
    fn a_selection_the_reviewed_diff_wholly_lacks_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let er_dir = dir.path().to_str().unwrap();
        let error = scoped_inputs(er_dir, RAW, vec!["Cargo.lock".to_string()]).unwrap_err();
        assert_eq!(error, "No diff for selected files");
    }
}
