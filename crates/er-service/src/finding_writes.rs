//! The finding, checklist and review-artifact writes, run as actor effects.
//! Each writes the tab's view bucket through an engine helper, and the actor
//! then reads its readers' AI state again, so the workspace stays the one
//! writer of the AI section.

use er_core::accepted_findings::AcceptedFindings;
use er_engine::ai;

use crate::handle::WorkspaceError;
use crate::protocol::{ReviewArtifact, TabContext};

fn failed(context: &str, error: impl std::fmt::Display) -> WorkspaceError {
    WorkspaceError::Failed(format!("{context}: {error:#}"))
}

fn not_found(finding_id: &str) -> WorkspaceError {
    WorkspaceError::Failed(format!("Finding not found: {finding_id}"))
}

struct Located {
    file: String,
    finding: ai::Finding,
    group: Vec<String>,
}

fn locate(ctx: &TabContext, finding_id: &str) -> Option<Located> {
    let state = ai::load_ai_state(&ctx.er_dir, &ctx.diff_hash, None);
    let review = state.review?;
    let (file, findings) = review.files.into_iter().find_map(|(file, review)| {
        review
            .findings
            .iter()
            .any(|finding| finding.id == finding_id)
            .then_some((file, review.findings))
    })?;
    let key_of = |finding: &ai::Finding| {
        er_core::identity::finding_key(&file, finding.line_start, &finding.title)
    };
    let finding = findings
        .iter()
        .find(|finding| finding.id == finding_id)?
        .clone();
    let key = key_of(&finding);
    let group = if state.arbiter_graded_keys.contains(&key) {
        findings
            .iter()
            .filter(|row| key_of(row) == key)
            .map(|row| row.id.clone())
            .collect()
    } else {
        vec![finding.id.clone()]
    };
    Some(Located {
        file,
        finding,
        group,
    })
}

pub(crate) fn dismiss_finding(ctx: &TabContext, finding_id: &str) -> Result<(), WorkspaceError> {
    let group = locate(ctx, finding_id)
        .map_or_else(|| vec![finding_id.to_string()], |located| located.group);
    let mut removed = false;
    for id in &group {
        removed |= ai::remove_finding_from_sidecars(&ctx.er_dir, id)
            .map_err(|error| failed("Failed to remove finding", error))?;
    }
    removed |= edit_accepted(ctx, |accepted| accepted.remove_ids(&group))
        .map_err(|error| failed("Failed to remove the accepted finding", error))?;
    if !removed {
        return Err(not_found(finding_id));
    }
    let mut promotions = ai::load_finding_promotions(&ctx.er_dir);
    let mut promoted = false;
    for id in &group {
        let _ = ai::delete_threads_linked_to_finding(&ctx.er_dir, &ctx.comments_dir, id);
        promoted |= promotions.remove(id).is_some();
    }
    if promoted {
        ai::save_finding_promotions(&ctx.er_dir, &promotions)
            .map_err(|error| failed("Failed to update finding promotions", error))?;
    }
    Ok(())
}

// ADR 0047
pub(crate) fn set_finding_resolved(
    ctx: &TabContext,
    finding_id: &str,
    resolved: bool,
) -> Result<(), WorkspaceError> {
    let found = ai::set_finding_resolved(&ctx.er_dir, finding_id, resolved)
        .map_err(|error| failed("Failed to update finding", error))?;
    let resolved_at = er_core::clock::now_rfc3339();
    let accepted = edit_accepted(ctx, |accepted| {
        accepted.set_resolved(finding_id, resolved, &resolved_at)
    })
    .map_err(|error| failed("Failed to update the accepted finding", error))?;
    if found || accepted {
        Ok(())
    } else {
        Err(not_found(finding_id))
    }
}

// ADR 0105
fn edit_accepted(
    ctx: &TabContext,
    edit: impl FnOnce(&mut AcceptedFindings) -> bool,
) -> Result<bool, er_store::StoreError> {
    let scope = er_store::Scope::dir(&ctx.er_dir)?;
    let key = er_store::ArtifactKey::<AcceptedFindings>::new(scope, ())?;
    let store = er_store::layout::store();
    if !store.exists(&key) {
        return Ok(false);
    }
    let outcome = store.update(&key, er_store::DEFAULT_LOCK_TIMEOUT, |current| {
        let mut accepted = current.ok_or(())?;
        if edit(&mut accepted) {
            Ok(accepted)
        } else {
            Err(())
        }
    });
    match outcome {
        Ok(_) => Ok(true),
        Err(er_store::UpdateError::Apply(())) => Ok(false),
        Err(er_store::UpdateError::Store(error)) => Err(error),
    }
}

pub(crate) fn remove_finding_thread(
    ctx: &TabContext,
    finding_id: &str,
) -> Result<(), WorkspaceError> {
    ai::delete_threads_linked_to_finding(&ctx.er_dir, &ctx.comments_dir, finding_id)
        .map(drop)
        .map_err(|error| failed("Failed to remove finding thread", error))
}

pub(crate) fn update_finding_response(
    ctx: &TabContext,
    finding_id: &str,
    response_id: &str,
    body: &str,
) -> Result<(), WorkspaceError> {
    ai::update_finding_response(&ctx.er_dir, finding_id, response_id, body)
        .map_err(|error| failed("Failed to update the response", error))
}

pub(crate) fn append_finding_response(
    ctx: &TabContext,
    finding_id: &str,
    body: &str,
) -> Result<(), WorkspaceError> {
    ai::append_finding_response(&ctx.er_dir, finding_id, body)
        .map(drop)
        .map_err(|error| failed("Failed to save finding validation", error))
}

pub(crate) fn delete_finding_response(
    ctx: &TabContext,
    finding_id: &str,
    response_id: &str,
) -> Result<(), WorkspaceError> {
    ai::delete_finding_response(&ctx.er_dir, finding_id, response_id)
        .map_err(|error| failed("Failed to delete the response", error))
}

/// Flips one checklist item's flag from the stored value, so the store's
/// lock orders two toggles sent close together. An item the checklist no
/// longer holds writes nothing: the generator rewrote it since the page
/// read it.
pub(crate) fn toggle_checklist_item(ctx: &TabContext, item_id: &str) -> Result<(), WorkspaceError> {
    let store = er_engine::store_registry::store();
    let scope =
        er_store::Scope::dir(&ctx.er_dir).map_err(|error| failed("open the bucket", error))?;
    match ai::checklist_store::toggle_checked(&store, &scope, item_id) {
        Ok(_) | Err(er_store::UpdateError::Apply(_)) => Ok(()),
        Err(er_store::UpdateError::Store(error)) => {
            Err(failed("Failed to toggle checklist item", error))
        }
    }
}

/// Deletes the triage, or every review artifact, while it holds the bucket's
/// admission: refused while a review flow holds it, and no flow takes it
/// until the delete is done.
pub(crate) fn delete_review_artifact(
    ctx: &TabContext,
    artifact: ReviewArtifact,
) -> Result<(), WorkspaceError> {
    let _admitted = admitted(ctx)?;
    let deleted = match artifact {
        ReviewArtifact::Triage => ai::review_cleanup::cleanup_triage(&ctx.er_dir),
        ReviewArtifact::Review => ai::review_cleanup::cleanup_review_artifacts(&ctx.er_dir),
    };
    deleted.map_err(|error| failed("Failed to delete the review", error))
}

/// Runs one of the draft clears on the view bucket, holding its admission as
/// the review delete does.
pub(crate) fn clear_drafts(
    ctx: &TabContext,
    clear: fn(&str) -> Result<(), er_store::StoreError>,
) -> Result<(), WorkspaceError> {
    let _admitted = admitted(ctx)?;
    clear(&ctx.er_dir).map_err(|error| failed("Failed to clear", error))
}

fn admitted(ctx: &TabContext) -> Result<er_store::LeaseGuard, WorkspaceError> {
    er_engine::arena::hold_bucket_admission(&ctx.er_dir)
        .map_err(|error| WorkspaceError::Failed(format!("{error:#}")))
}

pub(crate) fn delete_diagram(ctx: &TabContext, id: &str) -> Result<(), WorkspaceError> {
    if !ai::is_safe_diagram_id(id) {
        return Err(WorkspaceError::Failed(format!("Invalid diagram id: {id}")));
    }
    let delete_failed = |error| failed("Failed to delete diagram", error);
    let scope = er_store::Scope::dir(&ctx.er_dir).map_err(delete_failed)?;
    let slot =
        er_store::DiagramId::new(id).map_err(|error| failed("Failed to delete diagram", error))?;
    let key = er_store::ArtifactKey::<ai::ErDiagram>::new(scope, slot).map_err(delete_failed)?;
    let store = er_engine::store_registry::store();
    // An absent diagram has nothing to delete, and the lock would create the
    // bucket it is taken in.
    if store.exists(&key) {
        store.delete(&key).map_err(delete_failed)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn context(bucket: &std::path::Path) -> TabContext {
        TabContext {
            er_dir: bucket.to_string_lossy().into_owned(),
            comments_dir: bucket.to_string_lossy().into_owned(),
            is_remote: false,
            repo_root: "/repo".to_string(),
            base_branch: "main".to_string(),
            scope: "branch".to_string(),
            remote_repo: None,
            pr_number: None,
            pr_head_ref: None,
            local_branch_view: None,
            checkout_root: None,
            branch_diff_hash: String::new(),
            diff_hash: String::new(),
        }
    }

    fn in_bucket(test: impl FnOnce(&TabContext)) {
        let dir = tempfile::tempdir().unwrap();
        er_engine::storage::with_test_storage_root(dir.path(), || {
            let bucket = dir.path().join("bucket");
            std::fs::create_dir_all(&bucket).unwrap();
            let mut ctx = context(&bucket);
            ctx.diff_hash = "hash".to_string();
            test(&ctx);
        });
    }

    fn seed_review(ctx: &TabContext, findings: serde_json::Value) {
        er_engine::test_support::write_sidecar_json::<ai::ErReview>(
            std::path::Path::new(&ctx.er_dir),
            serde_json::json!({
                "version": 1, "diff_hash": "hash",
                "files": { "src/a.rs": { "risk": "high", "findings": findings } }
            }),
        );
    }

    fn grade(ctx: &TabContext, line: usize, title: &str) {
        let key = er_core::identity::finding_key("src/a.rs", Some(line), title);
        er_engine::test_support::write_sidecar_json::<ai::ArbiterReview>(
            std::path::Path::new(&ctx.er_dir),
            serde_json::json!({
                "version": 1, "diff_hash": "hash",
                "verdicts": [{ "id": key, "file": "src/a.rs", "verdict": "kept", "confidence": "confirmed" }]
            }),
        );
    }

    fn review_ids(ctx: &TabContext) -> Vec<String> {
        er_store::layout::read_found::<ai::ErReview>(&ctx.er_dir, ())
            .map(|review| {
                review
                    .files
                    .values()
                    .flat_map(|file| file.findings.iter().map(|f| f.id.clone()))
                    .collect()
            })
            .unwrap_or_default()
    }

    #[test]
    fn dismiss_removes_the_collapsed_siblings() {
        in_bucket(|ctx| {
            seed_review(
                ctx,
                serde_json::json!([
                    { "id": "general-row", "severity": "high", "title": "same claim", "line_start": 9, "lens": "general" },
                    { "id": "security-row", "severity": "high", "title": "Same  claim", "line_start": 9, "lens": "security" },
                    { "id": "other", "severity": "low", "title": "other claim", "line_start": 4, "lens": "general" }
                ]),
            );
            grade(ctx, 9, "same claim");

            dismiss_finding(ctx, "general-row").unwrap();

            assert_eq!(review_ids(ctx), ["other"]);
        });
    }

    fn seed_accepted(ctx: &TabContext, id: &str) {
        er_engine::test_support::write_sidecar_json::<AcceptedFindings>(
            std::path::Path::new(&ctx.er_dir),
            serde_json::json!({
                "version": 1,
                "findings": [{
                    "file": "src/a.rs", "run_finding_id": "k1", "run_id": "r", "run_diff_hash": "hash",
                    "accepted_at": "t0",
                    "finding": { "id": id, "severity": "high", "title": "accepted claim", "line_start": 3 }
                }]
            }),
        );
    }

    fn accepted(ctx: &TabContext) -> Vec<(String, bool)> {
        er_store::layout::read_found::<AcceptedFindings>(&ctx.er_dir, ())
            .map(|artifact| {
                artifact
                    .findings
                    .into_iter()
                    .map(|row| (row.finding.id, row.finding.resolved))
                    .collect()
            })
            .unwrap_or_default()
    }

    #[test]
    fn dismiss_removes_an_accepted_row() {
        in_bucket(|ctx| {
            seed_accepted(ctx, "arena-r-k1");

            dismiss_finding(ctx, "arena-r-k1").unwrap();

            assert!(accepted(ctx).is_empty());
        });
    }

    #[test]
    fn resolve_sets_an_accepted_row_resolved_and_reopen_clears_it() {
        in_bucket(|ctx| {
            seed_accepted(ctx, "arena-r-k1");

            set_finding_resolved(ctx, "arena-r-k1", true).unwrap();
            assert_eq!(accepted(ctx), [("arena-r-k1".to_string(), true)]);
            set_finding_resolved(ctx, "arena-r-k1", false).unwrap();
            assert_eq!(accepted(ctx), [("arena-r-k1".to_string(), false)]);
        });
    }

    #[test]
    fn a_diagram_delete_removes_only_its_file() {
        let dir = tempfile::tempdir().unwrap();
        er_engine::storage::with_test_storage_root(dir.path(), || {
            let bucket = dir.path().join("bucket");
            std::fs::create_dir_all(bucket.join("diagrams")).unwrap();
            for file in ["diagrams/flows.json", "diagrams/kept.json"] {
                std::fs::write(bucket.join(file), "{}").unwrap();
            }

            delete_diagram(&context(&bucket), "flows").unwrap();
            assert!(!bucket.join("diagrams/flows.json").exists());
            assert!(bucket.join("diagrams/kept.json").exists());
            delete_diagram(&context(&bucket), "flows").unwrap();

            let missing = dir.path().join("missing");
            delete_diagram(&context(&missing), "flows").unwrap();
            assert!(!missing.exists(), "the delete created the bucket");
            assert!(delete_diagram(&context(&bucket), "../flows").is_err());
        });
    }
}
