use super::annotation_store;
use crate::layout::store;
use anyhow::Context;
use er_core::experts::{expert_by_id, ExpertReview};
use er_core::findings::{matches_finding_id, retain_findings};
use er_core::professor::{ProfessorReview, PROFESSOR_ID_PREFIX};
use er_core::review::{ErReview, Finding};
use std::collections::HashSet;
#[cfg(test)]
use std::path::Path;

enum SidecarStop {
    Missing,
    NotHere,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum SidecarWrite {
    Written,
    Skipped,
}

pub(crate) fn sidecar_update<T, A>(
    store: &crate::ArtifactStore,
    scope: &crate::Scope,
    slot: T::Slot,
    apply: A,
) -> anyhow::Result<SidecarWrite>
where
    T: crate::Artifact,
    A: FnOnce(&mut T) -> anyhow::Result<bool>,
{
    let key = crate::ArtifactKey::<T>::new(scope.clone(), slot)?;
    let mut failure = None;
    let outcome = store.update(&key, crate::DEFAULT_LOCK_TIMEOUT, |current| {
        let Some(mut value) = current else {
            return Err(SidecarStop::Missing);
        };
        match apply(&mut value) {
            Ok(true) => Ok(value),
            Ok(false) => Err(SidecarStop::NotHere),
            Err(error) => {
                failure = Some(error);
                Err(SidecarStop::NotHere)
            }
        }
    });
    match outcome {
        Ok(_) => Ok(SidecarWrite::Written),
        Err(crate::UpdateError::Apply(SidecarStop::NotHere)) => match failure {
            Some(error) => Err(error),
            None => Ok(SidecarWrite::Skipped),
        },
        Err(crate::UpdateError::Apply(SidecarStop::Missing)) => Ok(SidecarWrite::Skipped),
        Err(crate::UpdateError::Store(crate::StoreError::NewerVersion { .. })) => {
            Ok(SidecarWrite::Skipped)
        }
        Err(crate::UpdateError::Store(error)) => Err(error.into()),
    }
}

fn edit_finding_sidecars<F>(er_dir: &str, mut edit: F) -> std::io::Result<bool>
where
    F: FnMut(&mut Vec<Finding>, Option<&str>) -> bool,
{
    if super::scoped_overlay::edit_finding_overlays(er_dir, &mut edit).map_err(io_error)? {
        return Ok(true);
    }

    let store = store();
    let scope = crate::Scope::dir(er_dir).map_err(io_error)?;
    let mut changed = false;

    let review = sidecar_update::<ErReview, _>(&store, &scope, (), |review| {
        let mut edited = false;
        for fr in review.files.values_mut() {
            edited |= edit(&mut fr.findings, None);
        }
        Ok(edited)
    })
    .map_err(io_error)?;
    changed |= review == SidecarWrite::Written;

    let professor = sidecar_update::<ProfessorReview, _>(&store, &scope, (), |prof| {
        let mut edited = false;
        for pfr in prof.files.values_mut() {
            edited |= edit(&mut pfr.findings, Some(PROFESSOR_ID_PREFIX));
        }
        Ok(edited)
    })
    .map_err(io_error)?;
    changed |= professor == SidecarWrite::Written;

    if let Ok(slots) = store.list::<ExpertReview>(&scope) {
        for slot in slots {
            let prefix = expert_by_id(slot.as_str()).map(|def| def.id_prefix);
            let written = sidecar_update::<ExpertReview, _>(&store, &scope, slot, |expert| {
                let mut edited = false;
                for efr in expert.files.values_mut() {
                    edited |= edit(&mut efr.findings, prefix);
                }
                Ok(edited)
            })
            .map_err(io_error)?;
            changed |= written == SidecarWrite::Written;
        }
    }

    Ok(changed)
}

pub fn remove_finding_from_sidecars(er_dir: &str, finding_id: &str) -> std::io::Result<bool> {
    edit_finding_sidecars(er_dir, |findings, prefix| {
        retain_findings(findings, finding_id, prefix)
    })
}

pub fn set_finding_resolved(
    er_dir: &str,
    finding_id: &str,
    resolved: bool,
) -> std::io::Result<bool> {
    let resolved_at = if resolved {
        er_core::clock::now_rfc3339()
    } else {
        String::new()
    };
    let mut found = false;
    edit_finding_sidecars(er_dir, |findings, prefix| {
        let mut changed = false;
        for f in findings
            .iter_mut()
            .filter(|f| matches_finding_id(&f.id, finding_id, prefix))
        {
            found = true;
            changed |= f.set_resolution(resolved, &resolved_at);
        }
        changed
    })?;
    Ok(found)
}

fn io_error(error: impl std::fmt::Display) -> std::io::Error {
    std::io::Error::other(format!("{error}"))
}

fn remove_unlinked<T>(
    items: &mut Vec<T>,
    id_of: impl Fn(&T) -> &str,
    reply_to_of: impl Fn(&T) -> Option<&str>,
    finding_ref_of: impl Fn(&T) -> Option<&str>,
    finding_id: &str,
) -> bool {
    let roots: Vec<String> = items
        .iter()
        .filter(|item| finding_ref_of(item) == Some(finding_id) && reply_to_of(item).is_none())
        .map(|item| id_of(item).to_string())
        .collect();
    if roots.is_empty() {
        return false;
    }
    let root_set: HashSet<&str> = roots.iter().map(String::as_str).collect();
    items.retain(|item| {
        !root_set.contains(id_of(item))
            && !reply_to_of(item).is_some_and(|parent| root_set.contains(parent))
            && finding_ref_of(item) != Some(finding_id)
    });
    true
}

pub fn delete_threads_linked_to_finding(
    er_dir: &str,
    github_comments_dir: &str,
    finding_id: &str,
) -> std::io::Result<bool> {
    let store = store();
    let scope = crate::Scope::dir(er_dir).map_err(io_error)?;
    let gh_scope = crate::Scope::dir(github_comments_dir).map_err(io_error)?;
    let mut changed = false;

    if let crate::Loaded::Found(stored) =
        annotation_store::load_questions(&store, &scope).map_err(io_error)?
    {
        let has_roots = stored.value.questions.iter().any(|question| {
            question.finding_ref.as_deref() == Some(finding_id) && question.in_reply_to.is_none()
        });
        if has_roots {
            let finding = finding_id.to_string();
            annotation_store::update_questions(&store, &scope, move |current| {
                let mut questions =
                    current.context("the questions file is missing or unreadable")?;
                remove_unlinked(
                    &mut questions.questions,
                    |question| question.id.as_str(),
                    |question| question.in_reply_to.as_deref(),
                    |question| question.finding_ref.as_deref(),
                    &finding,
                );
                Ok::<_, anyhow::Error>(questions)
            })
            .map_err(io_error)?;
            changed = true;
        }
    }

    if let crate::Loaded::Found(stored) =
        annotation_store::load_notes(&store, &scope).map_err(io_error)?
    {
        let has_roots = stored.value.notes.iter().any(|note| {
            note.finding_ref.as_deref() == Some(finding_id) && note.in_reply_to.is_none()
        });
        if has_roots {
            let finding = finding_id.to_string();
            annotation_store::update_notes(&store, &scope, move |current| {
                let mut notes = current.context("the notes file is missing or unreadable")?;
                remove_unlinked(
                    &mut notes.notes,
                    |note| note.id.as_str(),
                    |note| note.in_reply_to.as_deref(),
                    |note| note.finding_ref.as_deref(),
                    &finding,
                );
                Ok::<_, anyhow::Error>(notes)
            })
            .map_err(io_error)?;
            changed = true;
        }
    }

    if let crate::Loaded::Found(stored) =
        annotation_store::load_github_comments(&store, &gh_scope).map_err(io_error)?
    {
        let has_roots = stored.value.comments.iter().any(|comment| {
            comment.finding_ref.as_deref() == Some(finding_id) && comment.in_reply_to.is_none()
        });
        if has_roots {
            let finding = finding_id.to_string();
            annotation_store::update_github_comments(&store, &gh_scope, move |current| {
                let mut comments =
                    current.context("the GitHub comments file is missing or unreadable")?;
                remove_unlinked(
                    &mut comments.comments,
                    |comment| comment.id.as_str(),
                    |comment| comment.in_reply_to.as_deref(),
                    |comment| comment.finding_ref.as_deref(),
                    &finding,
                );
                Ok::<_, anyhow::Error>(comments)
            })
            .map_err(io_error)?;
            changed = true;
        }
    }

    Ok(changed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{read_sidecar, read_sidecar_slot, write_sidecar, write_sidecar_slot};
    use er_core::review::{Confidence, Finding, RiskLevel};
    use tempfile::tempdir;

    fn sample_finding(id: &str) -> Finding {
        Finding {
            id: id.to_string(),
            severity: RiskLevel::Medium,
            lens: String::new(),
            category: "correctness".to_string(),
            raised_by: Vec::new(),
            providers: Vec::new(),
            title: "t".to_string(),
            description: String::new(),
            hunk_index: Some(0),
            line_start: Some(1),
            line_end: None,
            line_content: String::new(),
            place: er_core::attach::Place::Original,
            suggestion: String::new(),
            existing_code: None,
            improved_code: None,
            fix_anchor: er_core::review::FixAnchor::NoFix,
            related_files: vec![],
            outside_diff: false,
            pre_existing: false,
            confidence: Confidence::Confirmed,
            verification_plan: String::new(),
            evidence: vec![],
            responses: vec![],
            resolved: false,
            resolved_note: String::new(),
            resolved_at: String::new(),
            promoted_to: None,
            pattern: String::new(),
            sites: Vec::new(),
            recurring: false,
            earlier_review: false,
            checked_line: None,
            context_before: Vec::new(),
            context_after: Vec::new(),
        }
    }

    #[test]
    fn remove_finding_from_review_and_expert_sidecars() {
        let dir = tempdir().unwrap();
        crate::root::with_test_storage_root(dir.path(), || {
            let er = dir.path().to_str().unwrap();
            std::fs::create_dir_all(format!("{er}/experts")).unwrap();

            let review = ErReview {
                version: 1,
                diff_hash: "h".into(),
                created_at: String::new(),
                base_branch: String::new(),
                head_branch: String::new(),
                files: std::iter::once((
                    "a.rs".to_string(),
                    er_core::review::ErFileReview {
                        risk: RiskLevel::Info,
                        risk_reason: String::new(),
                        summary: String::new(),
                        findings: vec![sample_finding("f-2")],
                    },
                ))
                .collect(),
                file_hashes: Default::default(),
            };
            write_sidecar(Path::new(er), &review);

            let expert = ExpertReview {
                version: 1,
                expert_id: "security".into(),
                diff_hash: "h".into(),
                diff_scope: String::new(),
                created_at: String::new(),
                summary: String::new(),
                files: std::iter::once((
                    "a.rs".into(),
                    er_core::experts::ExpertFileReview {
                        findings: vec![sample_finding("f-1")],
                    },
                ))
                .collect(),
            };
            write_sidecar_slot(
                Path::new(er),
                crate::ExpertId::new("security").unwrap(),
                &expert,
            );

            assert!(remove_finding_from_sidecars(er, "sec-f-1").unwrap());

            let review2: ErReview = read_sidecar(Path::new(er));
            assert_eq!(review2.files["a.rs"].findings.len(), 1);
            assert_eq!(review2.files["a.rs"].findings[0].id, "f-2");

            let expert2: ExpertReview =
                read_sidecar_slot(Path::new(er), crate::ExpertId::new("security").unwrap());
            assert!(expert2.files["a.rs"].findings.is_empty());
        });
    }

    #[test]
    fn removing_a_finding_leaves_a_malformed_professor_file_untouched() {
        let dir = tempdir().unwrap();
        crate::root::with_test_storage_root(dir.path(), || {
            let er = dir.path().to_str().unwrap();
            std::fs::write(format!("{er}/professor.json"), "{ not valid json").unwrap();
            let before = std::fs::read_to_string(format!("{er}/professor.json")).unwrap();
            write_expert_with(er, sample_finding("f-1"));

            assert!(remove_finding_from_sidecars(er, "sec-f-1").unwrap());

            assert_eq!(
                std::fs::read_to_string(format!("{er}/professor.json")).unwrap(),
                before,
                "a malformed sidecar is skipped, never rewritten"
            );
            let expert: ExpertReview =
                read_sidecar_slot(Path::new(er), crate::ExpertId::new("security").unwrap());
            assert!(expert.files["a.rs"].findings.is_empty());
        });
    }

    #[test]
    fn removing_a_finding_leaves_a_newer_review_file_untouched() {
        let dir = tempdir().unwrap();
        crate::root::with_test_storage_root(dir.path(), || {
            let er = dir.path().to_str().unwrap();
            let newer = r#"{"version":2,"diff_hash":"h","files":{}}"#;
            std::fs::write(format!("{er}/review.json"), newer).unwrap();
            write_expert_with(er, sample_finding("f-1"));

            assert!(remove_finding_from_sidecars(er, "sec-f-1").unwrap());

            assert_eq!(
                std::fs::read_to_string(format!("{er}/review.json")).unwrap(),
                newer,
                "a newer file is left alone"
            );
            let expert: ExpertReview =
                read_sidecar_slot(Path::new(er), crate::ExpertId::new("security").unwrap());
            assert!(expert.files["a.rs"].findings.is_empty());
        });
    }

    #[test]
    fn a_held_bucket_lock_keeps_the_finding_file_unchanged() {
        let dir = tempdir().unwrap();
        crate::root::with_test_storage_root(dir.path(), || {
            let er = dir.path().to_str().unwrap();
            let review = ErReview {
                version: 1,
                diff_hash: "h".into(),
                created_at: String::new(),
                base_branch: String::new(),
                head_branch: String::new(),
                files: std::iter::once((
                    "a.rs".to_string(),
                    er_core::review::ErFileReview {
                        risk: RiskLevel::Info,
                        risk_reason: String::new(),
                        summary: String::new(),
                        findings: vec![sample_finding("f-1")],
                    },
                ))
                .collect(),
                file_hashes: Default::default(),
            };
            write_sidecar(Path::new(er), &review);
            let before = std::fs::read_to_string(Path::new(er).join("review.json")).unwrap();

            let store = crate::layout::store();
            let scope = crate::Scope::dir(er).unwrap();
            let guard = store
                .lock_scope(&scope, crate::DEFAULT_LOCK_TIMEOUT)
                .unwrap();
            let result = set_finding_resolved(er, "f-1", true);
            drop(guard);

            assert!(result.is_err(), "a held lock must block the rewrite");
            assert_eq!(
                std::fs::read_to_string(Path::new(er).join("review.json")).unwrap(),
                before
            );
        });
    }

    fn write_expert_with(er: &str, finding: Finding) {
        std::fs::create_dir_all(format!("{er}/experts")).unwrap();
        let expert = ExpertReview {
            version: 1,
            expert_id: "security".into(),
            diff_hash: "h".into(),
            diff_scope: String::new(),
            created_at: String::new(),
            summary: String::new(),
            files: std::iter::once((
                "a.rs".into(),
                er_core::experts::ExpertFileReview {
                    findings: vec![finding],
                },
            ))
            .collect(),
        };
        write_sidecar_slot(
            Path::new(er),
            crate::ExpertId::new("security").unwrap(),
            &expert,
        );
    }

    fn read_expert_finding(er: &str) -> Finding {
        let expert: ExpertReview =
            read_sidecar_slot(Path::new(er), crate::ExpertId::new("security").unwrap());
        expert.files["a.rs"].findings[0].clone()
    }

    #[test]
    fn resolving_a_finding_flips_status_and_keeps_the_claim() {
        let dir = tempdir().unwrap();
        crate::root::with_test_storage_root(dir.path(), || {
            let er = dir.path().to_str().unwrap();
            let mut finding = sample_finding("f-1");
            finding.description = "the AI's claim".into();
            write_expert_with(er, finding);

            assert!(set_finding_resolved(er, "sec-f-1", true).unwrap());
            let resolved = read_expert_finding(er);
            assert!(resolved.resolved);
            assert!(!resolved.resolved_at.is_empty());
            assert_eq!(resolved.title, "t");
            assert_eq!(resolved.description, "the AI's claim");

            assert!(set_finding_resolved(er, "sec-f-1", false).unwrap());
            let reopened = read_expert_finding(er);
            assert!(!reopened.resolved);
            assert!(reopened.resolved_at.is_empty());
        });
    }

    #[test]
    fn unresolving_clears_a_leftover_resolved_note() {
        let dir = tempdir().unwrap();
        crate::root::with_test_storage_root(dir.path(), || {
            let er = dir.path().to_str().unwrap();
            let mut finding = sample_finding("f-1");
            finding.resolved = true;
            finding.resolved_note = "null check added".into();
            finding.resolved_at = "2026-01-01T00:00:00Z".into();
            write_expert_with(er, finding);

            assert!(set_finding_resolved(er, "sec-f-1", false).unwrap());
            let reopened = read_expert_finding(er);
            assert!(!reopened.resolved);
            assert!(reopened.resolved_note.is_empty());
            assert!(reopened.resolved_at.is_empty());
        });
    }

    #[test]
    fn resolving_is_idempotent_and_reports_unknown_ids() {
        let dir = tempdir().unwrap();
        crate::root::with_test_storage_root(dir.path(), || {
            let er = dir.path().to_str().unwrap();
            let mut finding = sample_finding("f-1");
            finding.resolved = true;
            finding.resolved_at = "2026-01-01T00:00:00Z".into();
            write_expert_with(er, finding);

            assert!(set_finding_resolved(er, "sec-f-1", true).unwrap());
            assert_eq!(read_expert_finding(er).resolved_at, "2026-01-01T00:00:00Z");
            assert!(!set_finding_resolved(er, "sec-missing", true).unwrap());
        });
    }
}
