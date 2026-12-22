use er_core::experts::{expert_by_id, expert_id_for_id_prefix};
use er_core::findings::apply_to_findings;
use er_core::professor::PROFESSOR_ID_PREFIX;
use er_core::review::Finding;
use er_core::scoped::scope_set;
use er_core::scoped::{ScopedExpertReview, ScopedProfessorReview, ScopedReview};

use crate::layout::store;
use crate::{Artifact, ArtifactKey, ArtifactStore, ExpertId, Scope};

#[derive(Debug)]
pub enum OverlayStop {
    Missing,
    NoMatch,
}

pub fn review_files_for_edit(overlay: &mut ScopedReview) -> Vec<&mut Vec<Finding>> {
    let scope = scope_set(&overlay.scope_paths);
    overlay
        .files
        .iter_mut()
        .filter(|(path, _)| scope.contains(path.as_str()))
        .map(|(_, file)| &mut file.findings)
        .collect()
}

pub fn professor_files_for_edit(overlay: &mut ScopedProfessorReview) -> Vec<&mut Vec<Finding>> {
    let scope = scope_set(&overlay.scope_paths);
    overlay
        .files
        .iter_mut()
        .filter(|(path, _)| scope.contains(path.as_str()))
        .map(|(_, file)| &mut file.findings)
        .collect()
}

pub fn expert_files_for_edit(overlay: &mut ScopedExpertReview) -> Vec<&mut Vec<Finding>> {
    let scope = scope_set(&overlay.scope_paths);
    overlay
        .files
        .iter_mut()
        .filter(|(path, _)| scope.contains(path.as_str()))
        .map(|(_, file)| &mut file.findings)
        .collect()
}

pub fn update_overlay_files<T, F>(
    store: &ArtifactStore,
    key: &ArtifactKey<T>,
    apply: F,
) -> anyhow::Result<bool>
where
    T: Artifact,
    F: FnOnce(&mut T) -> anyhow::Result<bool>,
{
    let mut failure = None;
    let outcome = store.update(key, crate::DEFAULT_LOCK_TIMEOUT, |current| {
        let Some(mut overlay) = current else {
            return Err(OverlayStop::Missing);
        };
        match apply(&mut overlay) {
            Ok(true) => Ok(overlay),
            Ok(false) => Err(OverlayStop::NoMatch),
            Err(error) => {
                failure = Some(error);
                Err(OverlayStop::NoMatch)
            }
        }
    });
    match outcome {
        Ok(_) => Ok(true),
        Err(crate::UpdateError::Apply(OverlayStop::NoMatch)) => match failure {
            Some(error) => Err(error),
            None => Ok(false),
        },
        Err(crate::UpdateError::Apply(OverlayStop::Missing)) => Ok(false),
        Err(crate::UpdateError::Store(crate::StoreError::NewerVersion { .. })) => Ok(false),
        Err(crate::UpdateError::Store(error)) => Err(error.into()),
    }
}

pub fn edit_finding_overlays<F>(er_dir: &str, edit: &mut F) -> anyhow::Result<bool>
where
    F: FnMut(&mut Vec<Finding>, Option<&str>) -> bool,
{
    let store = store();
    let scope = Scope::dir(er_dir)?;
    let mut changed = false;

    let review_key = ArtifactKey::<ScopedReview>::new(scope.clone(), ())?;
    changed |= update_overlay_files(&store, &review_key, |overlay| {
        let mut edited = false;
        for findings in review_files_for_edit(overlay) {
            edited |= edit(findings, None);
        }
        Ok(edited)
    })?;

    let professor_key = ArtifactKey::<ScopedProfessorReview>::new(scope.clone(), ())?;
    changed |= update_overlay_files(&store, &professor_key, |overlay| {
        let mut edited = false;
        for findings in professor_files_for_edit(overlay) {
            edited |= edit(findings, Some(PROFESSOR_ID_PREFIX));
        }
        Ok(edited)
    })?;

    for slot in store.list::<ScopedExpertReview>(&scope)? {
        let key = ArtifactKey::<ScopedExpertReview>::new(scope.clone(), slot.clone())?;
        let mut prefix = None;
        changed |= update_overlay_files(&store, &key, |overlay| {
            prefix = expert_by_id(&overlay.expert_id).map(|def| def.id_prefix);
            let mut edited = false;
            for findings in expert_files_for_edit(overlay) {
                edited |= edit(findings, prefix);
            }
            Ok(edited)
        })?;
    }

    Ok(changed)
}

pub fn with_finding_in_overlay<F>(
    er_dir: &str,
    finding_id: &str,
    f: &mut Option<F>,
) -> anyhow::Result<bool>
where
    F: FnOnce(&mut Finding) -> anyhow::Result<()>,
{
    let store = store();
    let scope = Scope::dir(er_dir)?;
    let prefix = finding_id.split_once('-').map(|(prefix, _)| prefix);

    if let Some(expert_id) = prefix.and_then(expert_id_for_id_prefix) {
        let Ok(slot) = ExpertId::new(expert_id) else {
            return Ok(false);
        };
        let key = ArtifactKey::<ScopedExpertReview>::new(scope, slot)?;
        return update_overlay_files(&store, &key, |overlay| {
            let mut files = expert_files_for_edit(overlay);
            apply_to_findings(&mut files, finding_id, prefix, f)
        });
    }

    if prefix == Some(PROFESSOR_ID_PREFIX) {
        let key = ArtifactKey::<ScopedProfessorReview>::new(scope, ())?;
        return update_overlay_files(&store, &key, |overlay| {
            let mut files = professor_files_for_edit(overlay);
            apply_to_findings(&mut files, finding_id, Some(PROFESSOR_ID_PREFIX), f)
        });
    }

    let key = ArtifactKey::<ScopedReview>::new(scope, ())?;
    update_overlay_files(&store, &key, |overlay| {
        let mut files = review_files_for_edit(overlay);
        apply_to_findings(&mut files, finding_id, None, f)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::root::with_test_storage_root;
    use crate::test_support::{read_sidecar, write_sidecar};
    use er_core::review::{Confidence, ErFileReview, RiskLevel};
    use std::collections::HashMap;

    fn finding(id: &str, title: &str, line: usize) -> Finding {
        Finding {
            id: id.to_string(),
            severity: RiskLevel::Medium,
            lens: String::new(),
            category: "correctness".to_string(),
            raised_by: Vec::new(),
            providers: Vec::new(),
            title: title.to_string(),
            description: String::new(),
            hunk_index: Some(0),
            line_start: Some(line),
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

    fn er_file(findings: Vec<Finding>) -> ErFileReview {
        ErFileReview {
            risk: RiskLevel::Medium,
            risk_reason: String::new(),
            summary: String::new(),
            findings,
        }
    }

    fn scoped(files: Vec<(&str, Vec<Finding>)>, scope: &[&str]) -> ScopedReview {
        ScopedReview {
            version: 1,
            diff_hash: "hash".to_string(),
            created_at: "t1".to_string(),
            base_branch: "main".to_string(),
            head_branch: "feat".to_string(),
            files: files
                .into_iter()
                .map(|(path, findings)| (path.to_string(), er_file(findings)))
                .collect(),
            file_hashes: HashMap::new(),
            scope_paths: scope.iter().map(|path| path.to_string()).collect(),
            base_diff_hash: "hash".to_string(),
            base_created_at: "t0".to_string(),
            host_stamped: true,
        }
    }

    fn temp_dir(label: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("er-scoped-overlay-{label}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn reply_to_an_overlay_row_writes_the_overlay() {
        let dir = temp_dir("reply");
        with_test_storage_root(&dir, || {
            let er_dir = dir.to_str().unwrap();
            std::fs::create_dir_all(dir.join("scoped/experts")).unwrap();
            let overlay = scoped(
                vec![("src/a.rs", vec![finding("scoped-k", "Row", 1)])],
                &["src/a.rs"],
            );
            write_sidecar(&dir, &overlay);
            let mut edit = Some(|f: &mut Finding| -> anyhow::Result<()> {
                f.responses.push(er_core::review::AiResponse {
                    id: "r1".to_string(),
                    in_reply_to: String::new(),
                    timestamp: "t1".to_string(),
                    text: "answered".to_string(),
                    new_findings: Vec::new(),
                });
                Ok(())
            });
            assert!(with_finding_in_overlay(er_dir, "scoped-k", &mut edit).unwrap());
            let stored: ScopedReview = read_sidecar(&dir);
            assert_eq!(
                stored.files["src/a.rs"].findings[0].responses[0].text,
                "answered"
            );
            assert!(!stored.files["src/a.rs"].findings[0].resolved);
        });
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn resolve_an_overlay_row_writes_the_overlay() {
        let dir = temp_dir("resolve");
        with_test_storage_root(&dir, || {
            let er_dir = dir.to_str().unwrap();
            std::fs::create_dir_all(dir.join("scoped/experts")).unwrap();
            let overlay = scoped(
                vec![("src/a.rs", vec![finding("scoped-k", "Row", 1)])],
                &["src/a.rs"],
            );
            write_sidecar(&dir, &overlay);
            let mut edit = Some(|f: &mut Finding| -> anyhow::Result<()> {
                f.resolved = true;
                f.resolved_note = "fixed".to_string();
                Ok(())
            });
            assert!(with_finding_in_overlay(er_dir, "scoped-k", &mut edit).unwrap());
            let stored: ScopedReview = read_sidecar(&dir);
            assert!(stored.files["src/a.rs"].findings[0].resolved);
            assert_eq!(stored.files["src/a.rs"].findings[0].resolved_note, "fixed");
        });
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn reply_does_not_rewrite_an_unreadable_overlay() {
        let dir = temp_dir("broken-overlay");
        with_test_storage_root(&dir, || {
            let newer: &[u8] = br#"{"version":99,"host_stamped":true,"scope_paths":["src/a.rs"],"files":{"src/a.rs":{"risk":"medium","findings":[{"id":"scoped-k","severity":"medium","title":"Row","line_start":1}]}}}"#;
            let broken: &[u8] = b"not json";
            std::fs::create_dir_all(dir.join("scoped/experts")).unwrap();
            for bytes in [newer, broken] {
                std::fs::write(dir.join("scoped/general.json"), bytes).unwrap();
                let mut edit = Some(|_: &mut Finding| -> anyhow::Result<()> { Ok(()) });
                assert!(
                    !with_finding_in_overlay(dir.to_str().unwrap(), "scoped-k", &mut edit).unwrap()
                );
                assert_eq!(
                    std::fs::read(dir.join("scoped/general.json")).unwrap(),
                    bytes,
                    "an overlay this build cannot read is left for the next run to replace"
                );
            }
        });
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn concurrent_overlay_replies_keep_both_rows() {
        let dir = temp_dir("race-reply");
        crate::root::with_process_test_storage_root(&dir, || {
            std::fs::create_dir_all(dir.join("scoped/experts")).unwrap();
            let overlay = scoped(
                vec![(
                    "src/a.rs",
                    vec![finding("scoped-a", "A", 1), finding("scoped-b", "B", 2)],
                )],
                &["src/a.rs"],
            );
            write_sidecar(&dir, &overlay);
            let er_dir = dir.to_string_lossy().into_owned();
            let barrier = std::sync::Arc::new(std::sync::Barrier::new(3));
            let spawn = |id: &'static str, text: &'static str| {
                let er_dir = er_dir.clone();
                let barrier = std::sync::Arc::clone(&barrier);
                std::thread::spawn(move || {
                    barrier.wait();
                    let mut edit = Some(|f: &mut Finding| -> anyhow::Result<()> {
                        std::thread::sleep(std::time::Duration::from_millis(80));
                        f.responses.push(er_core::review::AiResponse {
                            id: text.to_string(),
                            in_reply_to: String::new(),
                            timestamp: "t1".to_string(),
                            text: text.to_string(),
                            new_findings: Vec::new(),
                        });
                        Ok(())
                    });
                    assert!(with_finding_in_overlay(&er_dir, id, &mut edit).unwrap());
                })
            };
            let first = spawn("scoped-a", "one");
            let second = spawn("scoped-b", "two");
            barrier.wait();
            first.join().unwrap();
            second.join().unwrap();

            let stored: ScopedReview = read_sidecar(&dir);
            let rows = &stored.files["src/a.rs"].findings;
            assert!(
                rows.iter()
                    .any(|f| f.responses.iter().any(|r| r.text == "one")),
                "the first reply survived"
            );
            assert!(
                rows.iter()
                    .any(|f| f.responses.iter().any(|r| r.text == "two")),
                "the second reply survived"
            );
        });
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn concurrent_overlay_resolves_keep_both_rows() {
        let dir = temp_dir("race-resolve");
        crate::root::with_process_test_storage_root(&dir, || {
            std::fs::create_dir_all(dir.join("scoped/experts")).unwrap();
            let overlay = scoped(
                vec![(
                    "src/a.rs",
                    vec![finding("scoped-a", "A", 1), finding("scoped-b", "B", 2)],
                )],
                &["src/a.rs"],
            );
            write_sidecar(&dir, &overlay);
            let er_dir = dir.to_string_lossy().into_owned();
            let barrier = std::sync::Arc::new(std::sync::Barrier::new(3));
            let spawn = |id: &'static str| {
                let er_dir = er_dir.clone();
                let barrier = std::sync::Arc::clone(&barrier);
                std::thread::spawn(move || {
                    barrier.wait();
                    let mut edit = Some(|f: &mut Finding| -> anyhow::Result<()> {
                        std::thread::sleep(std::time::Duration::from_millis(80));
                        f.resolved = true;
                        f.resolved_note = id.to_string();
                        Ok(())
                    });
                    assert!(with_finding_in_overlay(&er_dir, id, &mut edit).unwrap());
                })
            };
            let first = spawn("scoped-a");
            let second = spawn("scoped-b");
            barrier.wait();
            first.join().unwrap();
            second.join().unwrap();

            let stored: ScopedReview = read_sidecar(&dir);
            let rows = &stored.files["src/a.rs"].findings;
            assert!(rows.iter().all(|f| f.resolved), "both resolves survived");
        });
        let _ = std::fs::remove_dir_all(dir);
    }
}
