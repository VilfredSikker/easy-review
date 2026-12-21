use er_core::accepted_findings::AcceptedFindings;
use er_core::dispositions::{
    self, Answer, DispositionKind, FindingDisposition, FindingDispositions, Stamp,
};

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
    finding: er_core::review::Finding,
    group: Vec<String>,
}

pub(crate) fn locates(ctx: &TabContext, finding_id: &str) -> bool {
    locate(ctx, finding_id).is_some()
}

fn locate(ctx: &TabContext, finding_id: &str) -> Option<Located> {
    let state = er_store::kinds::loader::load_ai_state(&ctx.er_dir, &ctx.diff_hash, None);
    let review = state.review?;
    let (file, findings) = review.files.into_iter().find_map(|(file, review)| {
        review
            .findings
            .iter()
            .any(|finding| finding.id == finding_id)
            .then_some((file, review.findings))
    })?;
    let key_of = |finding: &er_core::review::Finding| {
        er_core::identity::finding_key(
            &file,
            finding.line_start,
            finding.hunk_index,
            &finding.title,
        )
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

fn group_of(located: Option<&Located>, finding_id: &str) -> Vec<String> {
    located.map_or_else(
        || vec![finding_id.to_string()],
        |located| located.group.clone(),
    )
}

pub(crate) fn dismiss_finding(
    ctx: &TabContext,
    finding_id: &str,
    disposition: DispositionKind,
    reason: Option<&str>,
) -> Result<(), WorkspaceError> {
    dismiss_finding_recorded(ctx, finding_id, disposition, reason).map(drop)
}

pub(crate) fn dismiss_finding_recorded(
    ctx: &TabContext,
    finding_id: &str,
    disposition: DispositionKind,
    reason: Option<&str>,
) -> Result<Option<FindingDisposition>, WorkspaceError> {
    if disposition.keeps_finding() {
        return resolve(ctx, finding_id, true, reason).map(|()| None);
    }
    let located = locate(ctx, finding_id);
    let group = group_of(located.as_ref(), finding_id);
    let mut removed = false;
    for id in &group {
        removed |= er_store::kinds::finding_cleanup::remove_finding_from_sidecars(&ctx.er_dir, id)
            .map_err(|error| failed("Failed to remove finding", error))?;
    }
    removed |= edit_accepted(ctx, |accepted| accepted.remove_ids(&group))
        .map_err(|error| failed("Failed to remove the accepted finding", error))?;
    if !removed {
        return Err(not_found(finding_id));
    }
    let recorded = located.map_or(Ok(None), |located| {
        record(
            ctx,
            &located,
            Answer {
                kind: disposition,
                reason,
            },
        )
        .map(Some)
    });
    let mut promotions = er_store::kinds::promotions::load_finding_promotions(&ctx.er_dir);
    let mut promoted = false;
    for id in &group {
        let _ = er_store::kinds::finding_cleanup::delete_threads_linked_to_finding(
            &ctx.er_dir,
            &ctx.comments_dir,
            id,
        );
        promoted |= promotions.remove(id).is_some();
    }
    if promoted {
        er_store::kinds::promotions::save_finding_promotions(&ctx.er_dir, &promotions)
            .map_err(|error| failed("Failed to update finding promotions", error))?;
    }
    recorded
}

// ADR 0047
pub(crate) fn set_finding_resolved(
    ctx: &TabContext,
    finding_id: &str,
    resolved: bool,
) -> Result<(), WorkspaceError> {
    resolve(ctx, finding_id, resolved, None)
}

fn resolve(
    ctx: &TabContext,
    finding_id: &str,
    resolved: bool,
    reason: Option<&str>,
) -> Result<(), WorkspaceError> {
    let located = locate(ctx, finding_id);
    let group = group_of(located.as_ref(), finding_id);
    let mut found = false;
    for id in &group {
        found |= er_store::kinds::finding_cleanup::set_finding_resolved(&ctx.er_dir, id, resolved)
            .map_err(|error| failed("Failed to update finding", error))?;
    }
    let resolved_at = er_core::clock::now_rfc3339();
    found |= edit_accepted(ctx, |accepted| {
        let mut held = false;
        for id in &group {
            held |= accepted.set_resolved(id, resolved, &resolved_at);
        }
        held
    })
    .map_err(|error| failed("Failed to update the accepted finding", error))?;
    if !found {
        return Err(not_found(finding_id));
    }
    match located {
        Some(located) if resolved => record(
            ctx,
            &located,
            Answer {
                kind: DispositionKind::Fixed,
                reason,
            },
        )
        .map(drop),
        Some(located) => retract_fixed(ctx, &located),
        None => Ok(()),
    }
}

fn record(
    ctx: &TabContext,
    located: &Located,
    answer: Answer<'_>,
) -> Result<FindingDisposition, WorkspaceError> {
    let recorded_at = er_core::clock::now_rfc3339();
    let disposition = dispositions::from_finding(
        &located.file,
        &located.finding,
        answer,
        Stamp {
            diff_hash: &ctx.diff_hash,
            recorded_at: &recorded_at,
        },
    );
    edit_dispositions(ctx, |held| {
        held.upsert(disposition.clone());
        true
    })?;
    Ok(disposition)
}

fn retract_fixed(ctx: &TabContext, located: &Located) -> Result<(), WorkspaceError> {
    let key = er_core::identity::finding_key(
        &located.file,
        located.finding.line_start,
        located.finding.hunk_index,
        &located.finding.title,
    );
    let held = er_store::layout::read_found::<FindingDispositions>(&ctx.er_dir, ());
    if !held.is_some_and(|held| held.holds_fixed(&key, &located.group)) {
        return Ok(());
    }
    edit_dispositions(ctx, |held| held.retract_fixed(&key, &located.group))
}

fn edit_dispositions(
    ctx: &TabContext,
    edit: impl FnOnce(&mut FindingDispositions) -> bool,
) -> Result<(), WorkspaceError> {
    let record_failed = |error| failed("Failed to record how the finding was answered", error);
    let scope = er_store::Scope::dir(&ctx.er_dir).map_err(record_failed)?;
    let key =
        er_store::ArtifactKey::<FindingDispositions>::new(scope, ()).map_err(record_failed)?;
    let outcome =
        er_store::layout::store().update(&key, er_store::DEFAULT_LOCK_TIMEOUT, |current| {
            let mut held = current.unwrap_or_default();
            if edit(&mut held) {
                Ok(held)
            } else {
                Err(())
            }
        });
    match outcome {
        Ok(_) | Err(er_store::UpdateError::Apply(())) => Ok(()),
        Err(er_store::UpdateError::Store(error)) => Err(record_failed(error)),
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
            head_oid: None,
        }
    }

    fn in_bucket(test: impl FnOnce(&TabContext)) {
        let dir = tempfile::tempdir().unwrap();
        er_store::root::with_test_storage_root(dir.path(), || {
            let bucket = dir.path().join("bucket");
            std::fs::create_dir_all(&bucket).unwrap();
            let mut ctx = context(&bucket);
            ctx.diff_hash = "hash".to_string();
            test(&ctx);
        });
    }

    fn seed_review(ctx: &TabContext, findings: serde_json::Value) {
        er_store::sidecar_fixtures::write_sidecar_json::<er_core::review::ErReview>(
            std::path::Path::new(&ctx.er_dir),
            serde_json::json!({
                "version": 1, "diff_hash": "hash",
                "files": { "src/a.rs": { "risk": "high", "findings": findings } }
            }),
        );
    }

    fn grade(ctx: &TabContext, line: usize, title: &str) {
        let key = er_core::identity::finding_key("src/a.rs", Some(line), None, title);
        er_store::sidecar_fixtures::write_sidecar_json::<er_core::arbiter::ArbiterReview>(
            std::path::Path::new(&ctx.er_dir),
            serde_json::json!({
                "version": 1, "diff_hash": "hash",
                "verdicts": [{ "id": key, "file": "src/a.rs", "verdict": "kept", "confidence": "confirmed" }]
            }),
        );
    }

    fn review_ids(ctx: &TabContext) -> Vec<String> {
        er_store::layout::read_found::<er_core::review::ErReview>(&ctx.er_dir, ())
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

            dismiss_finding(ctx, "general-row", DispositionKind::Wrong, None).unwrap();

            assert_eq!(review_ids(ctx), ["other"]);
        });
    }

    fn seed_accepted(ctx: &TabContext, id: &str) {
        seed_accepted_row(ctx, id, "accepted claim", 3);
    }

    fn seed_accepted_row(ctx: &TabContext, id: &str, title: &str, line: usize) {
        er_store::sidecar_fixtures::write_sidecar_json::<AcceptedFindings>(
            std::path::Path::new(&ctx.er_dir),
            serde_json::json!({
                "version": 1,
                "findings": [{
                    "file": "src/a.rs", "run_finding_id": "k1", "run_id": "r", "run_diff_hash": "hash",
                    "accepted_at": "t0",
                    "finding": { "id": id, "severity": "high", "title": title, "line_start": line }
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

            dismiss_finding(ctx, "arena-r-k1", DispositionKind::Intentional, None).unwrap();

            assert!(accepted(ctx).is_empty());
            let held = dispositions(ctx);
            assert_eq!(held.len(), 1);
            assert_eq!(held[0].kind, DispositionKind::Intentional);
            assert_eq!(held[0].finding_id, "arena-r-k1");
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

    fn dispositions(ctx: &TabContext) -> Vec<er_core::dispositions::FindingDisposition> {
        er_store::layout::read_found::<FindingDispositions>(&ctx.er_dir, ())
            .map(|held| held.dispositions)
            .unwrap_or_default()
    }

    fn dispositions_path(ctx: &TabContext) -> std::path::PathBuf {
        std::path::Path::new(&ctx.er_dir).join("finding-dispositions.json")
    }

    fn seed_one(ctx: &TabContext) {
        seed_review(
            ctx,
            serde_json::json!([{
                "id": "f-1", "severity": "high", "title": "Missing check", "line_start": 7,
                "lens": "security", "category": "correctness", "confidence": "confirmed"
            }]),
        );
    }

    #[test]
    fn dismiss_records_after_removal() {
        in_bucket(|ctx| {
            seed_one(ctx);

            dismiss_finding(ctx, "f-1", DispositionKind::Wrong, Some(" not reachable ")).unwrap();

            assert!(review_ids(ctx).is_empty());
            let held = dispositions(ctx);
            assert_eq!(held.len(), 1);
            let record = &held[0];
            assert_eq!(record.kind, DispositionKind::Wrong);
            assert_eq!(record.reason.as_deref(), Some("not reachable"));
            assert!(!record.finding_kept);
            assert_eq!(record.finding_id, "f-1");
            assert_eq!(record.file, "src/a.rs");
            assert_eq!(record.lens, "security");
            assert_eq!(record.category, "correctness");
            assert_eq!(record.title, "Missing check");
            assert_eq!(record.severity, er_core::review::RiskLevel::High);
            assert_eq!(record.diff_hash, "hash");
            assert_eq!(
                record.key,
                er_core::identity::finding_key("src/a.rs", Some(7), None, "Missing check")
            );
            assert_eq!(
                record.repeat_key,
                er_core::identity::no_repeat_key("src/a.rs", "Missing check")
            );
        });
    }

    #[test]
    fn dismiss_unknown_id_writes_nothing() {
        in_bucket(|ctx| {
            seed_one(ctx);

            assert!(dismiss_finding(ctx, "nope", DispositionKind::Wrong, None).is_err());

            assert_eq!(review_ids(ctx), ["f-1"]);
            assert!(!dispositions_path(ctx).exists());
        });
    }

    #[test]
    fn dismissing_the_same_finding_again_on_one_diff_replaces_its_record() {
        in_bucket(|ctx| {
            seed_one(ctx);
            dismiss_finding(ctx, "f-1", DispositionKind::Wrong, None).unwrap();
            seed_one(ctx);
            dismiss_finding(ctx, "f-1", DispositionKind::DoesNotMatter, None).unwrap();

            let kinds: Vec<_> = dispositions(ctx).iter().map(|d| d.kind).collect();
            assert_eq!(kinds, [DispositionKind::DoesNotMatter]);
        });
    }

    #[test]
    fn a_failed_record_keeps_the_removal() {
        in_bucket(|ctx| {
            seed_one(ctx);
            std::fs::create_dir_all(dispositions_path(ctx)).unwrap();

            assert!(dismiss_finding(ctx, "f-1", DispositionKind::Wrong, None).is_err());

            assert!(review_ids(ctx).is_empty());
        });
    }

    #[test]
    fn resolve_records_fixed_and_unresolve_retracts() {
        in_bucket(|ctx| {
            seed_one(ctx);
            dismiss_finding(ctx, "f-1", DispositionKind::Fixed, Some("guarded")).unwrap();

            assert_eq!(review_ids(ctx), ["f-1"]);
            let held = dispositions(ctx);
            assert_eq!(held.len(), 1);
            assert_eq!(held[0].kind, DispositionKind::Fixed);
            assert!(held[0].finding_kept);
            assert_eq!(held[0].reason.as_deref(), Some("guarded"));

            set_finding_resolved(ctx, "f-1", false).unwrap();
            assert!(dispositions(ctx).is_empty());

            set_finding_resolved(ctx, "f-1", true).unwrap();
            let held = dispositions(ctx);
            assert_eq!(held.len(), 1);
            assert_eq!(held[0].reason, None);
        });
    }

    fn review_resolved(ctx: &TabContext) -> Vec<(String, bool)> {
        er_store::layout::read_found::<er_core::review::ErReview>(&ctx.er_dir, ())
            .map(|review| {
                review
                    .files
                    .values()
                    .flat_map(|file| file.findings.iter().map(|f| (f.id.clone(), f.resolved)))
                    .collect()
            })
            .unwrap_or_default()
    }

    fn seed_collapsed(ctx: &TabContext) {
        seed_collapsed_resolved(ctx, false);
    }

    fn seed_collapsed_resolved(ctx: &TabContext, resolved: bool) {
        seed_review(
            ctx,
            serde_json::json!([
                { "id": "general-row", "severity": "high", "title": "same claim", "line_start": 9, "lens": "general", "resolved": resolved },
                { "id": "security-row", "severity": "high", "title": "Same  claim", "line_start": 9, "lens": "security", "resolved": resolved },
                { "id": "other", "severity": "low", "title": "other claim", "line_start": 4, "lens": "general" }
            ]),
        );
        grade(ctx, 9, "same claim");
    }

    fn seed_fixed(ctx: &TabContext, finding_id: &str, title: &str) {
        er_store::sidecar_fixtures::write_sidecar_json::<FindingDispositions>(
            std::path::Path::new(&ctx.er_dir),
            serde_json::json!({
                "dispositions": [{
                    "key": er_core::identity::finding_key("src/a.rs", Some(9), None, title),
                    "finding_id": finding_id, "file": "src/a.rs", "line_start": 9, "title": title,
                    "kind": "fixed", "finding_kept": true, "diff_hash": "hash"
                }]
            }),
        );
    }

    #[test]
    fn reopen_retracts_fixed_after_the_diff_hash_moved() {
        in_bucket(|ctx| {
            seed_one(ctx);
            let mut first = ctx.clone();
            first.diff_hash = "h1".to_string();
            set_finding_resolved(&first, "f-1", true).unwrap();
            assert_eq!(dispositions(ctx).len(), 1);

            let mut moved = ctx.clone();
            moved.diff_hash = "h2".to_string();
            set_finding_resolved(&moved, "f-1", false).unwrap();

            assert!(dispositions(ctx)
                .iter()
                .all(|held| held.kind != DispositionKind::Fixed));
        });
    }

    #[test]
    fn fixed_resolves_the_collapsed_siblings() {
        in_bucket(|ctx| {
            seed_collapsed(ctx);

            dismiss_finding(ctx, "general-row", DispositionKind::Fixed, None).unwrap();

            assert_eq!(
                review_resolved(ctx),
                [
                    ("general-row".to_string(), true),
                    ("security-row".to_string(), true),
                    ("other".to_string(), false)
                ]
            );
            assert_eq!(dispositions(ctx).len(), 1);
        });
    }

    #[test]
    fn fixed_resolves_an_accepted_sibling_in_the_collapsed_group() {
        in_bucket(|ctx| {
            seed_collapsed(ctx);
            seed_accepted_row(ctx, "arena-r-k1", "same claim", 9);

            dismiss_finding(ctx, "general-row", DispositionKind::Fixed, None).unwrap();

            assert_eq!(accepted(ctx), [("arena-r-k1".to_string(), true)]);
        });
    }

    #[test]
    fn reopen_reopens_the_collapsed_siblings_and_retracts_fixed() {
        in_bucket(|ctx| {
            seed_collapsed_resolved(ctx, true);
            seed_fixed(ctx, "general-row", "same claim");

            set_finding_resolved(ctx, "general-row", false).unwrap();

            assert!(review_resolved(ctx).iter().all(|(_, resolved)| !resolved));
            assert!(dispositions(ctx).is_empty());
        });
    }

    #[test]
    fn reopen_from_one_sibling_retracts_fixed_recorded_on_another() {
        in_bucket(|ctx| {
            seed_collapsed_resolved(ctx, true);
            seed_fixed(ctx, "security-row", "Same  claim");

            set_finding_resolved(ctx, "general-row", false).unwrap();

            assert!(dispositions(ctx).is_empty());
        });
    }

    #[test]
    fn reopening_a_finding_never_answered_writes_nothing() {
        in_bucket(|ctx| {
            seed_one(ctx);

            set_finding_resolved(ctx, "f-1", false).unwrap();

            assert!(!dispositions_path(ctx).exists());
        });
    }

    #[test]
    fn review_cleanup_keeps_dispositions() {
        in_bucket(|ctx| {
            seed_one(ctx);
            dismiss_finding(ctx, "f-1", DispositionKind::Wrong, None).unwrap();

            delete_review_artifact(ctx, ReviewArtifact::Review).unwrap();

            assert_eq!(dispositions(ctx).len(), 1);
        });
    }

    #[test]
    fn a_diagram_delete_removes_only_its_file() {
        let dir = tempfile::tempdir().unwrap();
        er_store::root::with_test_storage_root(dir.path(), || {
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
