//! The finding, checklist and review-artifact writes, run as actor effects.
//! Each writes the tab's view bucket through an engine helper, and the actor
//! then reads its readers' AI state again, so the workspace stays the one
//! writer of the AI section.

use crate::handle::WorkspaceError;
use crate::protocol::{ReviewArtifact, TabContext};

fn failed(context: &str, error: impl std::fmt::Display) -> WorkspaceError {
    WorkspaceError::Failed(format!("{context}: {error:#}"))
}

fn not_found(finding_id: &str) -> WorkspaceError {
    WorkspaceError::Failed(format!("Finding not found: {finding_id}"))
}

pub(crate) fn dismiss_finding(ctx: &TabContext, finding_id: &str) -> Result<(), WorkspaceError> {
    let removed =
        er_store::kinds::finding_cleanup::remove_finding_from_sidecars(&ctx.er_dir, finding_id)
            .map_err(|error| failed("Failed to remove finding", error))?;
    if !removed {
        return Err(not_found(finding_id));
    }
    // The finding is gone either way; a thread left behind shows unlinked.
    let _ = er_store::kinds::finding_cleanup::delete_threads_linked_to_finding(
        &ctx.er_dir,
        &ctx.comments_dir,
        finding_id,
    );
    let mut promotions = er_store::kinds::promotions::load_finding_promotions(&ctx.er_dir);
    if promotions.remove(finding_id).is_some() {
        er_store::kinds::promotions::save_finding_promotions(&ctx.er_dir, &promotions)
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
    let found =
        er_store::kinds::finding_cleanup::set_finding_resolved(&ctx.er_dir, finding_id, resolved)
            .map_err(|error| failed("Failed to update finding", error))?;
    if found {
        Ok(())
    } else {
        Err(not_found(finding_id))
    }
}

pub(crate) fn remove_finding_thread(
    ctx: &TabContext,
    finding_id: &str,
) -> Result<(), WorkspaceError> {
    er_store::kinds::finding_cleanup::delete_threads_linked_to_finding(
        &ctx.er_dir,
        &ctx.comments_dir,
        finding_id,
    )
    .map(drop)
    .map_err(|error| failed("Failed to remove finding thread", error))
}

pub(crate) fn update_finding_response(
    ctx: &TabContext,
    finding_id: &str,
    response_id: &str,
    body: &str,
) -> Result<(), WorkspaceError> {
    er_store::kinds::finding_responses::update_finding_response(
        &ctx.er_dir,
        finding_id,
        response_id,
        body,
    )
    .map_err(|error| failed("Failed to update the response", error))
}

pub(crate) fn append_finding_response(
    ctx: &TabContext,
    finding_id: &str,
    body: &str,
) -> Result<(), WorkspaceError> {
    er_store::kinds::finding_responses::append_finding_response(&ctx.er_dir, finding_id, body)
        .map(drop)
        .map_err(|error| failed("Failed to save finding validation", error))
}

pub(crate) fn delete_finding_response(
    ctx: &TabContext,
    finding_id: &str,
    response_id: &str,
) -> Result<(), WorkspaceError> {
    er_store::kinds::finding_responses::delete_finding_response(
        &ctx.er_dir,
        finding_id,
        response_id,
    )
    .map_err(|error| failed("Failed to delete the response", error))
}

/// Flips one checklist item's flag from the stored value, so the store's
/// lock orders two toggles sent close together. An item the checklist no
/// longer holds writes nothing: the generator rewrote it since the page
/// read it.
pub(crate) fn toggle_checklist_item(ctx: &TabContext, item_id: &str) -> Result<(), WorkspaceError> {
    let store = er_store::layout::store();
    let scope =
        er_store::Scope::dir(&ctx.er_dir).map_err(|error| failed("open the bucket", error))?;
    match er_store::kinds::checklist_store::toggle_checked(&store, &scope, item_id) {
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
        ReviewArtifact::Triage => er_store::kinds::review_cleanup::cleanup_triage(&ctx.er_dir),
        ReviewArtifact::Review => {
            er_store::kinds::review_cleanup::cleanup_review_artifacts(&ctx.er_dir)
        }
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
    crate::review_flow::arena::hold_bucket_admission(&ctx.er_dir)
        .map_err(|error| WorkspaceError::Failed(format!("{error:#}")))
}

pub(crate) fn delete_diagram(ctx: &TabContext, id: &str) -> Result<(), WorkspaceError> {
    if !er_core::diagram::is_safe_diagram_id(id) {
        return Err(WorkspaceError::Failed(format!("Invalid diagram id: {id}")));
    }
    let delete_failed = |error| failed("Failed to delete diagram", error);
    let scope = er_store::Scope::dir(&ctx.er_dir).map_err(delete_failed)?;
    let slot =
        er_store::DiagramId::new(id).map_err(|error| failed("Failed to delete diagram", error))?;
    let key = er_store::ArtifactKey::<er_core::diagram::ErDiagram>::new(scope, slot)
        .map_err(delete_failed)?;
    let store = er_store::layout::store();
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
