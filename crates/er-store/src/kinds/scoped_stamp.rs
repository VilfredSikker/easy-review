use std::collections::HashMap;

use er_core::scoped::{
    merge_expert, merge_professor, merge_review, previous_identity_matches, scope_set,
    ScopedExpertReview, ScopedProfessorReview, ScopedReview, ScopedRunStamp,
};
use er_core::validation::ValidationReview;

use crate::kinds::scoped_overlay::OverlayStop;
use crate::{Artifact, ArtifactKey, ArtifactStore, ExpertId, Loaded, RelPath, Scope};

pub fn scoped_overlay_path(command_name: &str) -> Option<String> {
    match command_name {
        "review" => Some("scoped/general.json".to_string()),
        "professor" => Some("scoped/professor.json".to_string()),
        _ => command_name
            .strip_prefix("expert-")
            .filter(|id| ExpertId::new(id).is_ok())
            .map(|id| format!("scoped/experts/{id}.json")),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum StampWrite {
    Written,
    Unchanged,
    Absent,
}

pub fn stamp_scoped_overlay(
    store: &ArtifactStore,
    scope: &Scope,
    command_name: &str,
    stamp: &ScopedRunStamp,
) -> anyhow::Result<bool> {
    match command_name {
        "review" => stamp_review(store, scope, stamp),
        "professor" => stamp_professor(store, scope, stamp),
        _ => match command_name.strip_prefix("expert-") {
            Some(id) => stamp_expert(store, scope, id, stamp),
            None => Ok(false),
        },
    }
}

fn unchanged_since_spawn<T: Artifact>(
    store: &ArtifactStore,
    key: &ArtifactKey<T>,
    stamp: &ScopedRunStamp,
) -> bool {
    let current = match store.read_text(key.scope(), key.relative_path()) {
        Ok(Loaded::Found(stored)) => stored.value.into_bytes(),
        _ => Vec::new(),
    };
    stamp
        .previous_overlay
        .as_deref()
        .is_some_and(|captured| captured == current.as_slice())
}

fn read_previous<T: Artifact>(stamp: &ScopedRunStamp) -> Option<T> {
    let bytes = stamp.previous_overlay.as_deref()?;
    let value: serde_json::Value = serde_json::from_slice(bytes).ok()?;
    match crate::envelope::parse::<T>(value) {
        crate::Loaded::Found(stored) => Some(stored.value),
        _ => None,
    }
}

fn update_stamp<T, S, M>(
    store: &ArtifactStore,
    key: &ArtifactKey<T>,
    command_name: &str,
    stamp: &ScopedRunStamp,
    previous: Option<T>,
    strict: S,
    merge: M,
) -> anyhow::Result<StampWrite>
where
    T: Artifact,
    S: FnOnce(&T) -> anyhow::Result<()>,
    M: FnOnce(T, Option<&T>, &ScopedRunStamp) -> T,
{
    let scope = key.scope();
    let path = store.path(key);
    let mut unchanged = false;
    let mut failure = None;
    let outcome = store.update(key, crate::DEFAULT_LOCK_TIMEOUT, |current| {
        if unchanged_since_spawn(store, key, stamp) {
            unchanged = true;
            return Err(OverlayStop::NoMatch);
        }
        let Some(agent) = current else {
            if store.exists(key) {
                let reason = match store.read(key) {
                    Ok(crate::Loaded::Unreadable(reason)) => format!("{reason:?}"),
                    _ => "unreadable".to_string(),
                };
                failure = Some(anyhow::anyhow!(
                    "{} is unreadable: {reason}",
                    path.display()
                ));
            }
            return Err(OverlayStop::Missing);
        };
        if let Err(error) = strict(&agent) {
            failure = Some(error);
            return Err(OverlayStop::NoMatch);
        }
        Ok(merge(agent, previous.as_ref(), stamp))
    });
    match outcome {
        Ok(_) => {
            remove_prev_file(store, scope, command_name);
            Ok(StampWrite::Written)
        }
        Err(crate::UpdateError::Apply(OverlayStop::NoMatch)) => match failure {
            Some(error) => Err(error),
            None if unchanged => {
                remove_prev_file(store, scope, command_name);
                Ok(StampWrite::Unchanged)
            }
            None => Ok(StampWrite::Absent),
        },
        Err(crate::UpdateError::Apply(OverlayStop::Missing)) => match failure {
            Some(error) => Err(error),
            None => Ok(StampWrite::Absent),
        },
        Err(crate::UpdateError::Store(crate::StoreError::NewerVersion { found, .. })) => Err(
            anyhow::anyhow!("{} is unreadable: newer version {found}", path.display()),
        ),
        Err(crate::UpdateError::Store(error)) => Err(error.into()),
    }
}

fn stamp_review(
    store: &ArtifactStore,
    scope: &Scope,
    stamp: &ScopedRunStamp,
) -> anyhow::Result<bool> {
    let key = ArtifactKey::<ScopedReview>::new(scope.clone(), ())?;
    let previous = read_previous::<ScopedReview>(stamp).filter(|previous| {
        previous_identity_matches(stamp, &previous.base_diff_hash, &previous.base_created_at)
    });
    let outcome = update_stamp(
        store,
        &key,
        "review",
        stamp,
        previous,
        |_| Ok(()),
        merge_review,
    )?;
    if outcome == StampWrite::Written {
        drop_validation_outcomes_for_paths(store, scope, &stamp.scope_paths)?;
    }
    Ok(outcome != StampWrite::Absent)
}

fn drop_validation_outcomes_for_paths(
    store: &ArtifactStore,
    scope: &Scope,
    paths: &[String],
) -> anyhow::Result<()> {
    let key = ArtifactKey::<ValidationReview>::new(scope.clone(), ())?;
    let outcome = store.update(&key, crate::DEFAULT_LOCK_TIMEOUT, |current| {
        let Some(mut validation) = current else {
            return Err(OverlayStop::Missing);
        };
        let scope = scope_set(paths);
        let before = validation.outcomes.len();
        validation
            .outcomes
            .retain(|outcome| !scope.contains(outcome.file.as_str()));
        if validation.outcomes.len() == before {
            return Err(OverlayStop::NoMatch);
        }
        Ok(validation)
    });
    match outcome {
        Ok(_) => Ok(()),
        Err(crate::UpdateError::Apply(_)) => Ok(()),
        Err(crate::UpdateError::Store(crate::StoreError::NewerVersion { .. })) => Ok(()),
        Err(crate::UpdateError::Store(error)) => Err(error.into()),
    }
}

fn stamp_professor(
    store: &ArtifactStore,
    scope: &Scope,
    stamp: &ScopedRunStamp,
) -> anyhow::Result<bool> {
    let key = ArtifactKey::<ScopedProfessorReview>::new(scope.clone(), ())?;
    let previous = read_previous::<ScopedProfessorReview>(stamp).filter(|previous| {
        previous_identity_matches(stamp, &previous.base_diff_hash, &previous.base_created_at)
    });
    let outcome = update_stamp(
        store,
        &key,
        "professor",
        stamp,
        previous,
        |_| Ok(()),
        merge_professor,
    )?;
    Ok(outcome != StampWrite::Absent)
}

fn stamp_expert(
    store: &ArtifactStore,
    scope: &Scope,
    expert_id: &str,
    stamp: &ScopedRunStamp,
) -> anyhow::Result<bool> {
    let Ok(slot) = ExpertId::new(expert_id) else {
        return Ok(false);
    };
    let key = ArtifactKey::<ScopedExpertReview>::new(scope.clone(), slot)?;
    let previous = read_previous::<ScopedExpertReview>(stamp).filter(|previous| {
        previous_identity_matches(stamp, &previous.base_diff_hash, &previous.base_created_at)
    });
    let outcome = update_stamp(
        store,
        &key,
        &format!("expert-{expert_id}"),
        stamp,
        previous,
        |agent| {
            anyhow::ensure!(
                agent.expert_id == expert_id,
                "{expert_id} wrote an overlay naming expert_id {:?}",
                agent.expert_id
            );
            Ok(())
        },
        merge_expert,
    )?;
    Ok(outcome != StampWrite::Absent)
}

fn remove_prev_file(store: &ArtifactStore, scope: &Scope, command_name: &str) {
    if let Some(file) = prev_file(command_name) {
        let _ = store.remove_scratch(scope, &file);
    }
}

fn prev_file(command_name: &str) -> Option<RelPath> {
    let name = match command_name {
        "review" => "review.prev.json".to_string(),
        "professor" => "professor.prev.json".to_string(),
        _ => format!(
            "experts/{}.prev.json",
            command_name.strip_prefix("expert-")?
        ),
    };
    RelPath::new(name).ok()
}

pub fn clear_full_run_artifacts(
    store: &ArtifactStore,
    scope: &Scope,
    command_name: &str,
) -> anyhow::Result<()> {
    match command_name {
        "review" => {
            store.delete(&ArtifactKey::<ScopedReview>::new(scope.clone(), ())?)?;
            store.delete(&ArtifactKey::<ValidationReview>::new(scope.clone(), ())?)?;
        }
        "professor" => {
            store.delete(&ArtifactKey::<ScopedProfessorReview>::new(
                scope.clone(),
                (),
            )?)?;
        }
        _ => {
            if let Some(Ok(slot)) = command_name.strip_prefix("expert-").map(ExpertId::new) {
                store.delete(&ArtifactKey::<ScopedExpertReview>::new(
                    scope.clone(),
                    slot,
                )?)?;
            }
        }
    }
    remove_prev_file(store, scope, command_name);
    let _ = store.remove_scratch(scope, &RelPath::new("review-files.txt")?);
    Ok(())
}

pub fn scope_stamps(
    er_dir: &str,
    scope_paths: &[String],
    reviewer_kinds: &[String],
    advances_to: Option<&str>,
) -> HashMap<String, ScopedRunStamp> {
    use er_core::experts::ReviewerKind;

    let er_path = std::path::Path::new(er_dir);
    let store = crate::layout::store();
    let Ok(scope) = Scope::dir(er_dir) else {
        return HashMap::new();
    };
    let mut stamps = HashMap::new();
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
                let Ok(slot) = ExpertId::new(id) else {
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
        let Some(overlay_path) = scoped_overlay_path(&command_name) else {
            continue;
        };
        stamps.insert(
            kind.clone(),
            ScopedRunStamp {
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
pub fn advance_unmoved_overlays(
    er_dir: &str,
    stamps: &mut HashMap<String, ScopedRunStamp>,
    full_hash: &str,
) {
    let store = crate::layout::store();
    let Ok(scope) = Scope::dir(er_dir) else {
        return;
    };
    for (kind, stamp) in stamps.iter_mut() {
        if overlay_diff_hash(&store, &scope, kind).as_deref() == Some(full_hash) {
            stamp.advances_to = Some(full_hash.to_string());
        }
    }
}

fn overlay_diff_hash(store: &ArtifactStore, scope: &Scope, kind: &str) -> Option<String> {
    use er_core::experts::ReviewerKind;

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
            ExpertId::new(&id).ok()?,
            |overlay: &ScopedExpertReview| (&overlay.diff_hash, &overlay.created_at),
        ),
    };
    (!hash.is_empty()).then_some(hash)
}

fn previous_overlay(
    store: &ArtifactStore,
    scope: &Scope,
    path: &std::path::Path,
) -> Option<Vec<u8>> {
    match store.read_file_below(scope, path, u64::MAX) {
        Ok(Loaded::Found(stored)) => Some(stored.value),
        _ => None,
    }
}

fn base_identity<T: Artifact>(
    store: &ArtifactStore,
    scope: &Scope,
    slot: T::Slot,
    pick: impl Fn(&T) -> (&str, &str),
) -> (String, String) {
    let Ok(key) = ArtifactKey::<T>::new(scope.clone(), slot) else {
        return (String::new(), String::new());
    };
    let Ok(Loaded::Found(stored)) = store.read(&key) else {
        return (String::new(), String::new());
    };
    let (diff_hash, created_at) = pick(&stored.value);
    (diff_hash.to_string(), created_at.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kinds::scoped_overlay::{edit_finding_overlays, with_finding_in_overlay};
    use crate::root::with_test_storage_root;
    use crate::test_support::{read_sidecar, write_sidecar};
    use er_core::identity::finding_key;
    use er_core::professor::{ProfessorFileReview, PROFESSOR_ID_PREFIX};
    use er_core::review::{Confidence, ErFileReview, ErReview, Finding, RiskLevel};
    use er_core::scoped::apply_scoped_review;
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
            place: er_core::place::Place::Original,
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

    fn base_review(files: Vec<(&str, Vec<Finding>)>) -> ErReview {
        ErReview {
            version: 1,
            diff_hash: "hash".to_string(),
            created_at: "t0".to_string(),
            base_branch: "main".to_string(),
            head_branch: "feat".to_string(),
            files: files
                .into_iter()
                .map(|(path, findings)| (path.to_string(), er_file(findings)))
                .collect(),
            file_hashes: HashMap::new(),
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
        let root =
            std::env::temp_dir().join(format!("er-scoped-overlay-{label}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let dir = root.join("bucket");
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn root(dir: &std::path::Path) -> &std::path::Path {
        dir.parent().unwrap()
    }

    #[test]
    fn no_overlay_files_changes_nothing() {
        let dir = temp_dir("no-files");
        with_test_storage_root(root(&dir), || {
            let store = crate::layout::store();
            let scope = Scope::dir(dir.to_str().unwrap()).unwrap();
            let stamp = ScopedRunStamp {
                scope_paths: vec!["src/a.rs".to_string()],
                base_diff_hash: String::new(),
                base_created_at: String::new(),
                previous_overlay: None,
                advances_to: None,
            };
            assert!(!stamp_scoped_overlay(&store, &scope, "review", &stamp).unwrap());
            assert!(!stamp_scoped_overlay(&store, &scope, "professor", &stamp).unwrap());
            assert!(!stamp_scoped_overlay(&store, &scope, "expert-security", &stamp).unwrap());
        });
        let _ = std::fs::remove_dir_all(root(&dir));
    }

    #[test]
    fn stamp_overlay_merges_and_re_ids() {
        let dir = temp_dir("merge");
        with_test_storage_root(root(&dir), || {
            let store = crate::layout::store();
            let scope = Scope::dir(dir.to_str().unwrap()).unwrap();
            std::fs::create_dir_all(dir.join("scoped/experts")).unwrap();
            let path = dir.join("scoped/general.json");

            let first = scoped(
                vec![
                    (
                        "src/a.rs",
                        vec![finding("", "Dup", 4), finding("", "Dup", 4)],
                    ),
                    ("src/b.rs", vec![finding("", "First B", 2)]),
                ],
                &["src/a.rs", "src/b.rs"],
            );
            write_sidecar(&dir, &first);
            let stamp = ScopedRunStamp {
                scope_paths: vec!["src/a.rs".to_string(), "src/b.rs".to_string()],
                base_diff_hash: String::new(),
                base_created_at: String::new(),
                previous_overlay: None,
                advances_to: None,
            };
            assert!(stamp_scoped_overlay(&store, &scope, "review", &stamp).unwrap());

            let stamped: ScopedReview = read_sidecar(&dir);
            assert!(stamped.host_stamped);
            assert_eq!(stamped.scope_paths, vec!["src/a.rs", "src/b.rs"]);
            let a_ids: Vec<&str> = stamped.files["src/a.rs"]
                .findings
                .iter()
                .map(|finding| finding.id.as_str())
                .collect();
            assert_eq!(a_ids.len(), 2);
            assert_ne!(a_ids[0], a_ids[1], "duplicate rows must get unique ids");
            assert!(a_ids.iter().all(|id| id.starts_with("scoped-")));

            let previous = std::fs::read(&path).unwrap();
            let second = scoped(
                vec![("src/c.rs", vec![finding("", "Second C", 8)])],
                &["src/c.rs"],
            );
            write_sidecar(&dir, &second);
            let stamp = ScopedRunStamp {
                scope_paths: vec!["src/c.rs".to_string()],
                base_diff_hash: String::new(),
                base_created_at: String::new(),
                previous_overlay: Some(previous),
                advances_to: None,
            };
            assert!(stamp_scoped_overlay(&store, &scope, "review", &stamp).unwrap());
            let merged: ScopedReview = read_sidecar(&dir);
            assert_eq!(merged.scope_paths, vec!["src/a.rs", "src/b.rs", "src/c.rs"]);
            assert!(merged.files.contains_key("src/a.rs"));
            assert!(merged.files.contains_key("src/b.rs"));
            assert!(merged.files.contains_key("src/c.rs"));
        });
        let _ = std::fs::remove_dir_all(root(&dir));
    }

    #[test]
    fn second_scoped_run_keeps_the_first_paths() {
        let dir = temp_dir("second-run");
        with_test_storage_root(root(&dir), || {
            let store = crate::layout::store();
            let scope = Scope::dir(dir.to_str().unwrap()).unwrap();
            std::fs::create_dir_all(dir.join("scoped/experts")).unwrap();
            let path = dir.join("scoped/general.json");
            let stamp = |scope_paths: Vec<String>| ScopedRunStamp {
                scope_paths,
                base_diff_hash: "hash".to_string(),
                base_created_at: "t0".to_string(),
                previous_overlay: None,
                advances_to: None,
            };

            let first = scoped(vec![("src/a.rs", vec![finding("", "A", 1)])], &["src/a.rs"]);
            write_sidecar(&dir, &first);
            assert!(stamp_scoped_overlay(
                &store,
                &scope,
                "review",
                &stamp(vec!["src/a.rs".into()])
            )
            .unwrap());

            let previous = std::fs::read(&path).unwrap();
            let second = scoped(vec![("src/b.rs", vec![finding("", "B", 2)])], &["src/b.rs"]);
            write_sidecar(&dir, &second);
            let mut second_stamp = stamp(vec!["src/b.rs".into()]);
            second_stamp.previous_overlay = Some(previous);
            assert!(stamp_scoped_overlay(&store, &scope, "review", &second_stamp).unwrap());

            let merged: ScopedReview = read_sidecar(&dir);
            assert_eq!(merged.scope_paths, vec!["src/a.rs", "src/b.rs"]);
            assert_eq!(merged.files["src/a.rs"].findings[0].title, "A");
            assert_eq!(merged.files["src/b.rs"].findings[0].title, "B");
        });
        let _ = std::fs::remove_dir_all(root(&dir));
    }

    #[test]
    fn duplicate_overlay_rows_get_unique_ids() {
        let dir = temp_dir("duplicate-ids");
        with_test_storage_root(root(&dir), || {
            let store = crate::layout::store();
            let scope = Scope::dir(dir.to_str().unwrap()).unwrap();
            std::fs::create_dir_all(dir.join("scoped/experts")).unwrap();
            let overlay = scoped(
                vec![(
                    "src/a.rs",
                    vec![finding("", "Dup", 4), finding("", "Dup", 4)],
                )],
                &["src/a.rs"],
            );
            write_sidecar(&dir, &overlay);
            let stamp = ScopedRunStamp {
                scope_paths: vec!["src/a.rs".to_string()],
                base_diff_hash: "hash".to_string(),
                base_created_at: "t0".to_string(),
                previous_overlay: None,
                advances_to: None,
            };
            assert!(stamp_scoped_overlay(&store, &scope, "review", &stamp).unwrap());
            let stamped: ScopedReview = read_sidecar(&dir);
            let ids: Vec<&str> = stamped.files["src/a.rs"]
                .findings
                .iter()
                .map(|finding| finding.id.as_str())
                .collect();
            assert_eq!(ids.len(), 2);
            assert_ne!(ids[0], ids[1]);
            assert!(ids[0].starts_with("scoped-"));
            assert!(ids[1].starts_with("scoped-"));
        });
        let _ = std::fs::remove_dir_all(root(&dir));
    }

    #[test]
    fn unchanged_scoped_output_is_kept() {
        use er_core::validation::{ValidationOutcome, ValidationResult};
        let dir = temp_dir("unchanged");
        with_test_storage_root(root(&dir), || {
            let store = crate::layout::store();
            let scope = Scope::dir(dir.to_str().unwrap()).unwrap();
            std::fs::create_dir_all(dir.join("scoped/experts")).unwrap();
            let path = dir.join("scoped/general.json");
            let overlay = scoped(
                vec![("src/a.rs", vec![finding("scoped-k", "Kept", 1)])],
                &["src/a.rs"],
            );
            write_sidecar(&dir, &overlay);
            let bytes = std::fs::read(&path).unwrap();
            let validation = ValidationReview {
                version: 1,
                diff_hash: "hash".to_string(),
                review_created_at: "t0".to_string(),
                created_at: "t1".to_string(),
                outcomes: vec![ValidationOutcome {
                    key: "k-a".to_string(),
                    result: ValidationResult::Persists,
                    file: "src/a.rs".to_string(),
                    patch: Default::default(),
                }],
            };
            write_sidecar(&dir, &validation);
            let stamp = ScopedRunStamp {
                scope_paths: vec!["src/a.rs".to_string()],
                base_diff_hash: "hash".to_string(),
                base_created_at: "t0".to_string(),
                previous_overlay: Some(bytes.clone()),
                advances_to: None,
            };
            assert!(stamp_scoped_overlay(&store, &scope, "review", &stamp).unwrap());
            assert_eq!(std::fs::read(&path).unwrap(), bytes);
            let kept: ValidationReview = read_sidecar(&dir);
            assert_eq!(
                kept.outcomes.len(),
                1,
                "no row was re-produced, so its validation outcome still applies"
            );
        });
        let _ = std::fs::remove_dir_all(root(&dir));
    }

    #[test]
    fn stale_base_identity_drops_the_previous_overlay() {
        let dir = temp_dir("stale-previous");
        with_test_storage_root(root(&dir), || {
            let store = crate::layout::store();
            let scope = Scope::dir(dir.to_str().unwrap()).unwrap();
            std::fs::create_dir_all(dir.join("scoped/experts")).unwrap();
            let mut previous = scoped(
                vec![("src/old.rs", vec![finding("", "Old", 1)])],
                &["src/old.rs"],
            );
            previous.base_diff_hash = "older-base".to_string();
            let previous_bytes = serde_json::to_vec(&previous).unwrap();
            write_sidecar(&dir, &previous);
            let agent = scoped(
                vec![("src/new.rs", vec![finding("", "New", 2)])],
                &["src/new.rs"],
            );
            write_sidecar(&dir, &agent);
            let stamp = ScopedRunStamp {
                scope_paths: vec!["src/new.rs".to_string()],
                base_diff_hash: "hash".to_string(),
                base_created_at: "t0".to_string(),
                previous_overlay: Some(previous_bytes),
                advances_to: None,
            };
            assert!(stamp_scoped_overlay(&store, &scope, "review", &stamp).unwrap());
            let merged: ScopedReview = read_sidecar(&dir);
            assert!(!merged.files.contains_key("src/old.rs"));
            assert_eq!(merged.scope_paths, vec!["src/new.rs"]);
        });
        let _ = std::fs::remove_dir_all(root(&dir));
    }

    #[test]
    fn stamp_does_not_trust_the_agents_scope_paths() {
        let dir = temp_dir("agent-scope");
        with_test_storage_root(root(&dir), || {
            let store = crate::layout::store();
            let scope = Scope::dir(dir.to_str().unwrap()).unwrap();
            std::fs::create_dir_all(dir.join("scoped/experts")).unwrap();
            let agent = scoped(
                vec![
                    ("src/a.rs", vec![finding("", "Agent A", 1)]),
                    ("src/b.rs", vec![finding("", "Agent B", 2)]),
                ],
                &["src/b.rs"],
            );
            write_sidecar(&dir, &agent);
            let stamp = ScopedRunStamp {
                scope_paths: vec!["src/a.rs".to_string()],
                base_diff_hash: "hash".to_string(),
                base_created_at: "t0".to_string(),
                previous_overlay: None,
                advances_to: None,
            };
            assert!(stamp_scoped_overlay(&store, &scope, "review", &stamp).unwrap());

            let stored: ScopedReview = read_sidecar(&dir);
            assert_eq!(
                stored.scope_paths,
                vec!["src/a.rs"],
                "the manifest, not the agent, sets the scope"
            );
            assert!(stored.files.contains_key("src/a.rs"));
            assert!(
                !stored.files.contains_key("src/b.rs"),
                "a row outside the manifest is not merged"
            );

            let mut review = Some(base_review(vec![
                ("src/a.rs", vec![finding("base-a", "Base A", 1)]),
                ("src/b.rs", vec![finding("base-b", "Base B", 2)]),
            ]));
            assert!(apply_scoped_review(&mut review, &stored));
            let review = review.unwrap();
            assert!(
                review.files["src/b.rs"]
                    .findings
                    .iter()
                    .any(|f| f.title == "Base B"),
                "the base row on the agent-claimed path survives"
            );
        });
        let _ = std::fs::remove_dir_all(root(&dir));
    }

    #[test]
    fn full_run_of_a_lens_drops_its_scoped_overlay() {
        let dir = temp_dir("full-run");
        with_test_storage_root(root(&dir), || {
            let store = crate::layout::store();
            let scope = Scope::dir(dir.to_str().unwrap()).unwrap();
            std::fs::create_dir_all(dir.join("scoped/experts")).unwrap();
            let write = |relative: &str, value: &str| {
                let path = dir.join(relative);
                if let Some(parent) = path.parent() {
                    std::fs::create_dir_all(parent).unwrap();
                }
                std::fs::write(path, value).unwrap();
            };
            write("scoped/general.json", r#"{"version":1,"files":{}}"#);
            write("scoped/professor.json", r#"{"version":1,"files":{}}"#);
            write(
                "scoped/experts/security.json",
                r#"{"version":1,"expert_id":"security","files":{}}"#,
            );
            write("validation.json", r#"{"version":1,"outcomes":[]}"#);
            write("review-files.txt", "src/a.rs\n");
            write("review.prev.json", "{}");
            write("professor.prev.json", "{}");
            write("experts/security.prev.json", "{}");

            clear_full_run_artifacts(&store, &scope, "review").unwrap();
            assert!(!dir.join("scoped/general.json").exists());
            assert!(!dir.join("validation.json").exists());
            assert!(!dir.join("review-files.txt").exists());
            assert!(!dir.join("review.prev.json").exists());
            assert!(dir.join("scoped/professor.json").exists());
            assert!(dir.join("scoped/experts/security.json").exists());

            clear_full_run_artifacts(&store, &scope, "expert-security").unwrap();
            assert!(!dir.join("scoped/experts/security.json").exists());
            assert!(!dir.join("experts/security.prev.json").exists());
            assert!(dir.join("scoped/professor.json").exists());

            clear_full_run_artifacts(&store, &scope, "professor").unwrap();
            assert!(!dir.join("scoped/professor.json").exists());
            assert!(!dir.join("professor.prev.json").exists());
        });
        let _ = std::fs::remove_dir_all(root(&dir));
    }

    #[test]
    fn edit_finding_overlays_reaches_the_professor_overlay() {
        let dir = temp_dir("edit");
        with_test_storage_root(root(&dir), || {
            let er_dir = dir.to_str().unwrap();
            std::fs::create_dir_all(dir.join("scoped/experts")).unwrap();
            let overlay = ScopedProfessorReview {
                version: 1,
                diff_hash: "hash".to_string(),
                diff_scope: String::new(),
                created_at: "t1".to_string(),
                focus_prompt: String::new(),
                summary: String::new(),
                files: [(
                    "src/a.rs".to_string(),
                    ProfessorFileReview {
                        findings: vec![finding("scoped-k", "Row", 1)],
                    },
                )]
                .into_iter()
                .collect(),
                scope_paths: vec!["src/a.rs".to_string()],
                base_diff_hash: "hash".to_string(),
                base_created_at: "t0".to_string(),
                host_stamped: true,
            };
            write_sidecar(&dir, &overlay);
            let mut edit = |findings: &mut Vec<Finding>, prefix: Option<&str>| {
                if prefix != Some(PROFESSOR_ID_PREFIX) {
                    return false;
                }
                findings[0].description = "edited".to_string();
                true
            };
            assert!(edit_finding_overlays(er_dir, &mut edit).unwrap());
            let stored: ScopedProfessorReview = read_sidecar(&dir);
            assert_eq!(stored.files["src/a.rs"].findings[0].description, "edited");
        });
        let _ = std::fs::remove_dir_all(root(&dir));
    }

    #[test]
    fn scoped_general_run_drops_outcomes_for_its_paths() {
        use er_core::validation::{ValidationOutcome, ValidationResult};
        let dir = temp_dir("a1-outcomes");
        with_test_storage_root(root(&dir), || {
            let store = crate::layout::store();
            let scope = Scope::dir(dir.to_str().unwrap()).unwrap();
            std::fs::create_dir_all(dir.join("scoped/experts")).unwrap();
            let outcome = |key: &str, file: &str| ValidationOutcome {
                key: key.to_string(),
                result: ValidationResult::Resolved,
                file: file.to_string(),
                patch: Default::default(),
            };
            let validation = ValidationReview {
                version: 1,
                diff_hash: "hash".to_string(),
                review_created_at: "t0".to_string(),
                created_at: "t1".to_string(),
                outcomes: vec![outcome("k-a", "src/a.rs"), outcome("k-b", "src/b.rs")],
            };
            write_sidecar(&dir, &validation);
            let agent = scoped(
                vec![("src/a.rs", vec![finding("", "New A", 2)])],
                &["src/a.rs"],
            );
            write_sidecar(&dir, &agent);
            let stamp = ScopedRunStamp {
                scope_paths: vec!["src/a.rs".to_string()],
                base_diff_hash: "hash".to_string(),
                base_created_at: "t0".to_string(),
                previous_overlay: None,
                advances_to: None,
            };
            assert!(stamp_scoped_overlay(&store, &scope, "review", &stamp).unwrap());

            let stored: ValidationReview = read_sidecar(&dir);
            let files: Vec<&str> = stored
                .outcomes
                .iter()
                .map(|outcome| outcome.file.as_str())
                .collect();
            assert_eq!(files, ["src/b.rs"], "only re-reviewed paths drop out");
        });
        let _ = std::fs::remove_dir_all(root(&dir));
    }

    #[test]
    fn stamp_leaves_review_json_byte_identical() {
        let dir = temp_dir("stamp-review-bytes");
        with_test_storage_root(root(&dir), || {
            let store = crate::layout::store();
            let scope = Scope::dir(dir.to_str().unwrap()).unwrap();
            std::fs::create_dir_all(dir.join("scoped/experts")).unwrap();
            let review_bytes: &[u8] =
                br#"{"version":1,"diff_hash":"hash","created_at":"t0","files":{}}"#;
            std::fs::write(dir.join("review.json"), review_bytes).unwrap();
            let agent = scoped(vec![("src/a.rs", vec![finding("", "A", 1)])], &["src/a.rs"]);
            write_sidecar(&dir, &agent);
            let stamp = ScopedRunStamp {
                scope_paths: vec!["src/a.rs".to_string()],
                base_diff_hash: "hash".to_string(),
                base_created_at: "t0".to_string(),
                previous_overlay: None,
                advances_to: None,
            };
            assert!(stamp_scoped_overlay(&store, &scope, "review", &stamp).unwrap());
            assert_eq!(
                std::fs::read(dir.join("review.json")).unwrap(),
                review_bytes,
                "a scoped stamp writes only its overlay"
            );
        });
        let _ = std::fs::remove_dir_all(root(&dir));
    }

    #[test]
    fn stamp_refuses_a_newer_version_overlay() {
        let dir = temp_dir("newer-overlay");
        with_test_storage_root(root(&dir), || {
            let store = crate::layout::store();
            let scope = Scope::dir(dir.to_str().unwrap()).unwrap();
            std::fs::create_dir_all(dir.join("scoped/experts")).unwrap();
            let newer: &[u8] = br#"{"version":99,"files":{}}"#;
            std::fs::write(dir.join("scoped/general.json"), newer).unwrap();
            let stamp = ScopedRunStamp {
                scope_paths: vec!["src/a.rs".to_string()],
                base_diff_hash: String::new(),
                base_created_at: String::new(),
                previous_overlay: None,
                advances_to: None,
            };
            let error = stamp_scoped_overlay(&store, &scope, "review", &stamp).unwrap_err();
            assert!(error.to_string().contains("unreadable"), "{error}");
            assert_eq!(
                std::fs::read(dir.join("scoped/general.json")).unwrap(),
                newer,
                "an overlay a newer build owns is not rewritten"
            );
        });
        let _ = std::fs::remove_dir_all(root(&dir));
    }

    #[test]
    fn stamp_does_not_rewrite_a_newer_or_unreadable_validation() {
        let dir = temp_dir("newer-validation");
        with_test_storage_root(root(&dir), || {
            let store = crate::layout::store();
            let scope = Scope::dir(dir.to_str().unwrap()).unwrap();
            std::fs::create_dir_all(dir.join("scoped/experts")).unwrap();
            crate::test_support::write_sidecar_json::<ErReview>(
                &dir,
                serde_json::json!({"version":1,"diff_hash":"hash","created_at":"t0","files":{}}),
            );
            let agent = scoped(vec![("src/a.rs", vec![finding("", "A", 1)])], &["src/a.rs"]);
            write_sidecar(&dir, &agent);
            let stamp = ScopedRunStamp {
                scope_paths: vec!["src/a.rs".to_string()],
                base_diff_hash: "hash".to_string(),
                base_created_at: "t0".to_string(),
                previous_overlay: None,
                advances_to: None,
            };
            for bytes in [&br#"{"version":99,"outcomes":[]}"#[..], b"not json"] {
                std::fs::write(dir.join("validation.json"), bytes).unwrap();
                assert!(stamp_scoped_overlay(&store, &scope, "review", &stamp).unwrap());
                assert_eq!(
                    std::fs::read(dir.join("validation.json")).unwrap(),
                    bytes,
                    "a validation a newer build owns, or one that cannot be read, is left alone"
                );
            }
        });
        let _ = std::fs::remove_dir_all(root(&dir));
    }

    #[test]
    fn overlay_ids_do_not_collide_with_base_ids() {
        let dir = temp_dir("ids");
        with_test_storage_root(root(&dir), || {
            let store = crate::layout::store();
            let scope = Scope::dir(dir.to_str().unwrap()).unwrap();
            std::fs::create_dir_all(dir.join("scoped/experts")).unwrap();
            let overlay = scoped(
                vec![("src/a.rs", vec![finding("", "Same row", 1)])],
                &["src/a.rs"],
            );
            write_sidecar(&dir, &overlay);
            let stamp = ScopedRunStamp {
                scope_paths: vec!["src/a.rs".to_string()],
                base_diff_hash: String::new(),
                base_created_at: String::new(),
                previous_overlay: None,
                advances_to: None,
            };
            assert!(stamp_scoped_overlay(&store, &scope, "review", &stamp).unwrap());

            let stored: ScopedReview = read_sidecar(&dir);
            let key = finding_key("src/a.rs", Some(1), None, "Same row");
            let overlay_id = stored.files["src/a.rs"].findings[0].id.clone();
            assert_eq!(overlay_id, format!("scoped-{key}"));
            assert_ne!(overlay_id, key, "the overlay row cannot shadow the base id");
        });
        let _ = std::fs::remove_dir_all(root(&dir));
    }

    #[test]
    fn scoped_overlay_path_names_one_file_per_lens() {
        assert_eq!(
            scoped_overlay_path("review").as_deref(),
            Some("scoped/general.json")
        );
        assert_eq!(
            scoped_overlay_path("professor").as_deref(),
            Some("scoped/professor.json")
        );
        assert_eq!(
            scoped_overlay_path("expert-security").as_deref(),
            Some("scoped/experts/security.json")
        );
        assert_eq!(scoped_overlay_path("triage"), None);
        assert_eq!(scoped_overlay_path("summary"), None);
    }

    fn edit_row(
        id: &'static str,
        note: &'static str,
    ) -> impl FnMut(&mut Vec<Finding>, Option<&str>) -> bool {
        move |findings, _prefix| {
            let Some(finding) = findings.iter_mut().find(|f| f.id == id) else {
                return false;
            };
            std::thread::sleep(std::time::Duration::from_millis(80));
            finding.description = note.to_string();
            true
        }
    }

    #[test]
    fn concurrent_overlay_edits_keep_both_rows() {
        let dir = temp_dir("race-edit");
        crate::root::with_process_test_storage_root(root(&dir), || {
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
            let spawn = |id: &'static str, note: &'static str| {
                let er_dir = er_dir.clone();
                let barrier = std::sync::Arc::clone(&barrier);
                std::thread::spawn(move || {
                    barrier.wait();
                    let mut edit = edit_row(id, note);
                    assert!(edit_finding_overlays(&er_dir, &mut edit).unwrap());
                })
            };
            let first = spawn("scoped-a", "first edit");
            let second = spawn("scoped-b", "second edit");
            barrier.wait();
            first.join().unwrap();
            second.join().unwrap();

            let stored: ScopedReview = read_sidecar(&dir);
            let rows = &stored.files["src/a.rs"].findings;
            assert!(
                rows.iter().any(|f| f.description == "first edit"),
                "the first edit survived"
            );
            assert!(
                rows.iter().any(|f| f.description == "second edit"),
                "the second edit survived"
            );
        });
        let _ = std::fs::remove_dir_all(root(&dir));
    }

    #[test]
    fn concurrent_reply_and_stamp_keep_both_changes() {
        let dir = temp_dir("race-stamp");
        crate::root::with_process_test_storage_root(root(&dir), || {
            std::fs::create_dir_all(dir.join("scoped/experts")).unwrap();
            let agent = scoped(
                vec![
                    ("src/a.rs", vec![finding("scoped-a", "A", 1)]),
                    ("src/b.rs", vec![finding("scoped-b", "B", 2)]),
                ],
                &["src/a.rs", "src/b.rs"],
            );
            write_sidecar(
                &dir,
                &scoped(
                    vec![
                        ("src/a.rs", vec![finding("scoped-a", "A old", 1)]),
                        ("src/b.rs", vec![finding("scoped-b", "B old", 2)]),
                        ("src/c.rs", vec![finding("scoped-c", "C", 3)]),
                    ],
                    &["src/a.rs", "src/b.rs", "src/c.rs"],
                ),
            );
            let previous_key =
                ArtifactKey::<ScopedReview>::new(Scope::dir(&dir).unwrap(), ()).unwrap();
            let previous = std::fs::read(crate::layout::store().path(&previous_key)).unwrap();
            write_sidecar(&dir, &agent);
            let er_dir = dir.to_string_lossy().into_owned();
            let barrier = std::sync::Arc::new(std::sync::Barrier::new(3));

            let reply_dir = er_dir.clone();
            let reply_barrier = std::sync::Arc::clone(&barrier);
            let reply = std::thread::spawn(move || {
                reply_barrier.wait();
                let mut edit = Some(|f: &mut Finding| -> anyhow::Result<()> {
                    std::thread::sleep(std::time::Duration::from_millis(80));
                    f.responses.push(er_core::review::AiResponse {
                        id: "r1".to_string(),
                        in_reply_to: String::new(),
                        timestamp: "t1".to_string(),
                        text: "answered".to_string(),
                        new_findings: Vec::new(),
                    });
                    Ok(())
                });
                assert!(with_finding_in_overlay(&reply_dir, "scoped-b", &mut edit).unwrap());
            });

            let stamp_dir = er_dir.clone();
            let stamp_barrier = std::sync::Arc::clone(&barrier);
            let stamp = std::thread::spawn(move || {
                stamp_barrier.wait();
                std::thread::sleep(std::time::Duration::from_millis(20));
                let store = crate::layout::store();
                let scope = Scope::dir(&stamp_dir).unwrap();
                let stamp = ScopedRunStamp {
                    scope_paths: vec!["src/a.rs".to_string()],
                    base_diff_hash: "hash".to_string(),
                    base_created_at: "t0".to_string(),
                    previous_overlay: Some(previous),
                    advances_to: None,
                };
                assert!(stamp_scoped_overlay(&store, &scope, "review", &stamp).unwrap());
            });

            barrier.wait();
            reply.join().unwrap();
            stamp.join().unwrap();

            let stored: ScopedReview = read_sidecar(&dir);
            assert!(
                stored.files.contains_key("src/c.rs"),
                "the stamp restored the path the agent dropped"
            );
            assert!(
                stored.files["src/b.rs"]
                    .findings
                    .iter()
                    .any(|f| f.responses.iter().any(|r| r.text == "answered")),
                "the reply on the previous-scope path survived the stamp"
            );
            assert!(stored.files.contains_key("src/a.rs"));
        });
        let _ = std::fs::remove_dir_all(root(&dir));
    }

    #[test]
    fn concurrent_validation_drops_keep_both_paths() {
        use er_core::validation::{ValidationOutcome, ValidationResult};
        let dir = temp_dir("race-drop");
        crate::root::with_process_test_storage_root(root(&dir), || {
            std::fs::create_dir_all(dir.join("scoped/experts")).unwrap();
            let outcome = |key: &str, file: &str| ValidationOutcome {
                key: key.to_string(),
                result: ValidationResult::Persists,
                file: file.to_string(),
                patch: Default::default(),
            };
            let validation = ValidationReview {
                version: 1,
                diff_hash: "hash".to_string(),
                review_created_at: "t0".to_string(),
                created_at: "t1".to_string(),
                outcomes: vec![outcome("k-a", "src/a.rs"), outcome("k-b", "src/b.rs")],
            };
            write_sidecar(&dir, &validation);
            let er_dir = dir.to_string_lossy().into_owned();
            let guard = crate::layout::store()
                .lock_scope(&Scope::dir(&er_dir).unwrap(), crate::DEFAULT_LOCK_TIMEOUT)
                .unwrap();
            let barrier = std::sync::Arc::new(std::sync::Barrier::new(3));
            let spawn = |path: &'static str| {
                let er_dir = er_dir.clone();
                let barrier = std::sync::Arc::clone(&barrier);
                std::thread::spawn(move || {
                    let store = crate::layout::store();
                    let scope = Scope::dir(&er_dir).unwrap();
                    barrier.wait();
                    drop_validation_outcomes_for_paths(&store, &scope, &[path.to_string()])
                        .unwrap();
                })
            };
            let first = spawn("src/a.rs");
            let second = spawn("src/b.rs");
            barrier.wait();
            std::thread::sleep(std::time::Duration::from_millis(300));
            drop(guard);
            first.join().unwrap();
            second.join().unwrap();

            let stored: ValidationReview = read_sidecar(&dir);
            assert!(
                stored.outcomes.is_empty(),
                "both paths' outcomes were dropped"
            );
        });
        let _ = std::fs::remove_dir_all(root(&dir));
    }
}
