//! Per-lens scoped re-review overlays and the host stamps that make them
//! trustworthy.
//!
//! A scoped run writes only `scoped/general.json`, `scoped/professor.json` or
//! `scoped/experts/<id>.json`; the full review's files stay untouched. The
//! loader applies a fresh overlay to its lens before projection, and replies
//! and resolves find their row in that overlay.
//!
//! The agent writes the payload; the host stamps `scope_paths`, the base file's
//! identity and a completion marker when the run exits. Freshness is checked by
//! the projection/loader, never by the store (#401): an overlay is applied only
//! while its captured base identity still matches.

use super::validation::ValidationReview;
use er_core::scoped::{
    re_id_expert_files, re_id_professor_files, re_id_review_files, scope_set, sorted_unique,
};
use er_store::kinds::scoped_overlay::OverlayStop;
use er_store::{Artifact, ArtifactKey, ArtifactStore, ExpertId, Scope};

pub use er_core::scoped::{
    apply_scoped_expert, apply_scoped_professor, apply_scoped_review, ScopedExpertReview,
    ScopedProfessorReview, ScopedReview,
};
pub use er_store::kinds::scoped_overlay::{edit_finding_overlays, with_finding_in_overlay};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScopedRunStamp {
    /// Host-written from `review-files.txt`, sorted and de-duplicated.
    pub scope_paths: Vec<String>,
    /// The lens's base file identity captured before the agent starts.
    pub base_diff_hash: String,
    pub base_created_at: String,
    /// The overlay bytes at spawn, for the second-run merge and the unchanged check.
    pub previous_overlay: Option<Vec<u8>>,
}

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

fn unchanged_since_spawn(path: &std::path::Path, stamp: &ScopedRunStamp) -> bool {
    let current = super::overlay_files::read_bytes(path);
    stamp
        .previous_overlay
        .as_deref()
        .is_some_and(|captured| captured == current.as_slice())
}

fn previous_identity_matches(
    stamp: &ScopedRunStamp,
    base_diff_hash: &str,
    base_created_at: &str,
) -> bool {
    base_diff_hash == stamp.base_diff_hash && base_created_at == stamp.base_created_at
}

fn read_previous<T: Artifact>(stamp: &ScopedRunStamp) -> Option<T> {
    let bytes = stamp.previous_overlay.as_deref()?;
    let value: serde_json::Value = serde_json::from_slice(bytes).ok()?;
    match er_store::envelope::parse::<T>(value) {
        er_store::Loaded::Found(stored) => Some(stored.value),
        _ => None,
    }
}

/// One stamp's read-merge-write, under the store lock.
///
/// `previous` is the overlay captured at spawn, already filtered to this base
/// generation. The merge starts from the file's current value, so a lifecycle
/// write or a second stamp that landed in between is kept.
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
    let outcome = store.update(key, er_store::DEFAULT_LOCK_TIMEOUT, |current| {
        if unchanged_since_spawn(&path, stamp) {
            unchanged = true;
            return Err(OverlayStop::NoMatch);
        }
        let Some(agent) = current else {
            // A file that exists but reads as None arrived from `update` with
            // its bytes unreadable; never replace it.
            if store.exists(key) {
                let reason = match store.read(key) {
                    Ok(er_store::Loaded::Unreadable(reason)) => format!("{reason:?}"),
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
        Err(er_store::UpdateError::Apply(OverlayStop::NoMatch)) => match failure {
            Some(error) => Err(error),
            None if unchanged => {
                remove_prev_file(store, scope, command_name);
                Ok(StampWrite::Unchanged)
            }
            None => Ok(StampWrite::Absent),
        },
        Err(er_store::UpdateError::Apply(OverlayStop::Missing)) => match failure {
            Some(error) => Err(error),
            None => Ok(StampWrite::Absent),
        },
        Err(er_store::UpdateError::Store(er_store::StoreError::NewerVersion { found, .. })) => Err(
            anyhow::anyhow!("{} is unreadable: newer version {found}", path.display()),
        ),
        Err(er_store::UpdateError::Store(error)) => Err(error.into()),
    }
}

/// Union of the previous overlay's paths and this run's manifest. Both are
/// host-owned, so the union cannot widen from what the agent wrote.
fn merge_scope_paths(previous: &[String], new: &[String]) -> Vec<String> {
    sorted_unique(previous.iter().chain(new).cloned().collect())
}

fn merge_review(
    agent: ScopedReview,
    previous: Option<&ScopedReview>,
    stamp: &ScopedRunStamp,
) -> ScopedReview {
    let previous_scope = previous
        .map(|p| scope_set(&p.scope_paths))
        .unwrap_or_default();
    let mut files = previous.map(|p| p.files.clone()).unwrap_or_default();
    let mut file_hashes = previous.map(|p| p.file_hashes.clone()).unwrap_or_default();
    // The agent rewrites the whole file, so its rows for paths the previous
    // overlay never claimed are ignored. A path already in the previous scope
    // keeps its current row, which carries a reply or lifecycle write that
    // landed between the agent's write and this stamp.
    for (path, file) in &agent.files {
        if previous_scope.contains(path.as_str()) {
            files.insert(path.clone(), file.clone());
        }
    }
    for (path, hash) in &agent.file_hashes {
        if previous_scope.contains(path.as_str()) {
            file_hashes.insert(path.clone(), hash.clone());
        }
    }
    let mut merged = ScopedReview {
        version: agent.version,
        diff_hash: agent.diff_hash.clone(),
        created_at: previous
            .map(|p| p.created_at.clone())
            .unwrap_or_else(|| agent.created_at.clone()),
        base_branch: if agent.base_branch.is_empty() {
            previous.map(|p| p.base_branch.clone()).unwrap_or_default()
        } else {
            agent.base_branch.clone()
        },
        head_branch: if agent.head_branch.is_empty() {
            previous.map(|p| p.head_branch.clone()).unwrap_or_default()
        } else {
            agent.head_branch.clone()
        },
        files,
        file_hashes,
        scope_paths: merge_scope_paths(
            previous
                .map(|p| p.scope_paths.as_slice())
                .unwrap_or_default(),
            &stamp.scope_paths,
        ),
        base_diff_hash: stamp.base_diff_hash.clone(),
        base_created_at: stamp.base_created_at.clone(),
        host_stamped: true,
    };
    for path in &stamp.scope_paths {
        merged.files.remove(path);
        merged.file_hashes.remove(path);
    }
    let manifest = scope_set(&stamp.scope_paths);
    for (path, file) in agent.files {
        if manifest.contains(path.as_str()) {
            merged.files.insert(path, file);
        }
    }
    for (path, hash) in agent.file_hashes {
        if manifest.contains(path.as_str()) {
            merged.file_hashes.insert(path, hash);
        }
    }
    re_id_review_files(&mut merged.files);
    merged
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
        // The rows on these paths were re-produced, so the validate pass's
        // outcomes for them no longer describe the rows now shown. Other paths
        // keep theirs; the base's identity did not move, so those still apply.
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
    let outcome = store.update(&key, er_store::DEFAULT_LOCK_TIMEOUT, |current| {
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
        // Absent, no outcome on these paths, or unreadable: leave the bytes.
        Err(er_store::UpdateError::Apply(_)) => Ok(()),
        // A file a newer build owns stays as it is.
        Err(er_store::UpdateError::Store(er_store::StoreError::NewerVersion { .. })) => Ok(()),
        Err(er_store::UpdateError::Store(error)) => Err(error.into()),
    }
}

fn merge_professor(
    agent: ScopedProfessorReview,
    previous: Option<&ScopedProfessorReview>,
    stamp: &ScopedRunStamp,
) -> ScopedProfessorReview {
    let previous_scope = previous
        .map(|p| scope_set(&p.scope_paths))
        .unwrap_or_default();
    let mut files = previous.map(|p| p.files.clone()).unwrap_or_default();
    // Current rows count only for paths the previous overlay already claimed;
    // the agent cannot add a path to the host-owned scope.
    for (path, file) in &agent.files {
        if previous_scope.contains(path.as_str()) {
            files.insert(path.clone(), file.clone());
        }
    }
    let mut merged = ScopedProfessorReview {
        version: agent.version,
        diff_hash: agent.diff_hash.clone(),
        diff_scope: if agent.diff_scope.is_empty() {
            previous.map(|p| p.diff_scope.clone()).unwrap_or_default()
        } else {
            agent.diff_scope.clone()
        },
        created_at: previous
            .map(|p| p.created_at.clone())
            .unwrap_or_else(|| agent.created_at.clone()),
        focus_prompt: if agent.focus_prompt.is_empty() {
            previous.map(|p| p.focus_prompt.clone()).unwrap_or_default()
        } else {
            agent.focus_prompt.clone()
        },
        summary: if agent.summary.is_empty() {
            previous.map(|p| p.summary.clone()).unwrap_or_default()
        } else {
            agent.summary.clone()
        },
        files,
        scope_paths: merge_scope_paths(
            previous
                .map(|p| p.scope_paths.as_slice())
                .unwrap_or_default(),
            &stamp.scope_paths,
        ),
        base_diff_hash: stamp.base_diff_hash.clone(),
        base_created_at: stamp.base_created_at.clone(),
        host_stamped: true,
    };
    for path in &stamp.scope_paths {
        merged.files.remove(path);
    }
    let manifest = scope_set(&stamp.scope_paths);
    for (path, file) in agent.files {
        if manifest.contains(path.as_str()) {
            merged.files.insert(path, file);
        }
    }
    re_id_professor_files(&mut merged.files);
    merged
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

fn merge_expert(
    agent: ScopedExpertReview,
    previous: Option<&ScopedExpertReview>,
    stamp: &ScopedRunStamp,
) -> ScopedExpertReview {
    let previous_scope = previous
        .map(|p| scope_set(&p.scope_paths))
        .unwrap_or_default();
    let mut files = previous.map(|p| p.files.clone()).unwrap_or_default();
    // Current rows count only for paths the previous overlay already claimed;
    // the agent cannot add a path to the host-owned scope.
    for (path, file) in &agent.files {
        if previous_scope.contains(path.as_str()) {
            files.insert(path.clone(), file.clone());
        }
    }
    let mut merged = ScopedExpertReview {
        version: agent.version,
        expert_id: agent.expert_id.clone(),
        diff_hash: agent.diff_hash.clone(),
        diff_scope: if agent.diff_scope.is_empty() {
            previous.map(|p| p.diff_scope.clone()).unwrap_or_default()
        } else {
            agent.diff_scope.clone()
        },
        created_at: previous
            .map(|p| p.created_at.clone())
            .unwrap_or_else(|| agent.created_at.clone()),
        summary: if agent.summary.is_empty() {
            previous.map(|p| p.summary.clone()).unwrap_or_default()
        } else {
            agent.summary.clone()
        },
        files,
        scope_paths: merge_scope_paths(
            previous
                .map(|p| p.scope_paths.as_slice())
                .unwrap_or_default(),
            &stamp.scope_paths,
        ),
        base_diff_hash: stamp.base_diff_hash.clone(),
        base_created_at: stamp.base_created_at.clone(),
        host_stamped: true,
    };
    for path in &stamp.scope_paths {
        merged.files.remove(path);
    }
    let manifest = scope_set(&stamp.scope_paths);
    for (path, file) in agent.files {
        if manifest.contains(path.as_str()) {
            merged.files.insert(path, file);
        }
    }
    re_id_expert_files(&mut merged.files);
    merged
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

/// Delete exactly this lens's old `*.prev.json`; never the questions or notes
/// backups.
fn remove_prev_file(store: &ArtifactStore, scope: &Scope, command_name: &str) {
    let bucket = store.scope_dir(scope);
    match command_name {
        "review" => {
            super::overlay_files::remove(&bucket.join("review.prev.json"));
        }
        "professor" => {
            super::overlay_files::remove(&bucket.join("professor.prev.json"));
        }
        _ => {
            if let Some(id) = command_name.strip_prefix("expert-") {
                super::overlay_files::remove(&bucket.join(format!("experts/{id}.prev.json")));
            }
        }
    }
}

/// Delete exactly a full run's overlay, old snapshot, `review-files.txt`, and
/// for general `validation.json`.
pub fn clear_full_run_artifacts(
    store: &ArtifactStore,
    scope: &Scope,
    command_name: &str,
) -> anyhow::Result<()> {
    let bucket = store.scope_dir(scope);
    match command_name {
        "review" => {
            store.delete(&ArtifactKey::<ScopedReview>::new(scope.clone(), ())?)?;
            store.delete(&ArtifactKey::<ValidationReview>::new(scope.clone(), ())?)?;
            super::overlay_files::remove(&bucket.join("review.prev.json"));
        }
        "professor" => {
            store.delete(&ArtifactKey::<ScopedProfessorReview>::new(
                scope.clone(),
                (),
            )?)?;
            super::overlay_files::remove(&bucket.join("professor.prev.json"));
        }
        _ => {
            if let Some(id) = command_name.strip_prefix("expert-") {
                if let Ok(slot) = ExpertId::new(id) {
                    store.delete(&ArtifactKey::<ScopedExpertReview>::new(
                        scope.clone(),
                        slot,
                    )?)?;
                }
                super::overlay_files::remove(&bucket.join(format!("experts/{id}.prev.json")));
            }
        }
    }
    super::overlay_files::remove(&bucket.join("review-files.txt"));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai::identity::finding_key;
    use crate::ai::professor::{ProfessorFileReview, PROFESSOR_ID_PREFIX};
    use crate::ai::review::{Confidence, ErFileReview, ErReview, Finding, RiskLevel};
    use crate::storage::with_test_storage_root;
    use crate::test_support::{read_sidecar, write_sidecar};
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
            stale: false,
            suggestion: String::new(),
            related_files: vec![],
            outside_diff: false,
            confidence: Confidence::Confirmed,
            verification_plan: String::new(),
            evidence: vec![],
            responses: vec![],
            resolved: false,
            resolved_note: String::new(),
            resolved_at: String::new(),
            promoted_to: None,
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
        let dir =
            std::env::temp_dir().join(format!("er-scoped-overlay-{label}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn no_overlay_files_changes_nothing() {
        let dir = temp_dir("no-files");
        with_test_storage_root(&dir, || {
            let store = crate::store_registry::store();
            let scope = Scope::dir(dir.to_str().unwrap()).unwrap();
            let stamp = ScopedRunStamp {
                scope_paths: vec!["src/a.rs".to_string()],
                base_diff_hash: String::new(),
                base_created_at: String::new(),
                previous_overlay: None,
            };
            assert!(!stamp_scoped_overlay(&store, &scope, "review", &stamp).unwrap());
            assert!(!stamp_scoped_overlay(&store, &scope, "professor", &stamp).unwrap());
            assert!(!stamp_scoped_overlay(&store, &scope, "expert-security", &stamp).unwrap());
        });
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn stamp_overlay_merges_and_re_ids() {
        let dir = temp_dir("merge");
        with_test_storage_root(&dir, || {
            let store = crate::store_registry::store();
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
            };
            assert!(stamp_scoped_overlay(&store, &scope, "review", &stamp).unwrap());
            let merged: ScopedReview = read_sidecar(&dir);
            assert_eq!(merged.scope_paths, vec!["src/a.rs", "src/b.rs", "src/c.rs"]);
            assert!(merged.files.contains_key("src/a.rs"));
            assert!(merged.files.contains_key("src/b.rs"));
            assert!(merged.files.contains_key("src/c.rs"));
        });
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn second_scoped_run_keeps_the_first_paths() {
        let dir = temp_dir("second-run");
        with_test_storage_root(&dir, || {
            let store = crate::store_registry::store();
            let scope = Scope::dir(dir.to_str().unwrap()).unwrap();
            std::fs::create_dir_all(dir.join("scoped/experts")).unwrap();
            let path = dir.join("scoped/general.json");
            let stamp = |scope_paths: Vec<String>| ScopedRunStamp {
                scope_paths,
                base_diff_hash: "hash".to_string(),
                base_created_at: "t0".to_string(),
                previous_overlay: None,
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
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn duplicate_overlay_rows_get_unique_ids() {
        let dir = temp_dir("duplicate-ids");
        with_test_storage_root(&dir, || {
            let store = crate::store_registry::store();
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
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn unchanged_scoped_output_is_kept() {
        use crate::ai::validation::{ValidationOutcome, ValidationResult};
        let dir = temp_dir("unchanged");
        with_test_storage_root(&dir, || {
            let store = crate::store_registry::store();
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
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn stale_base_identity_drops_the_previous_overlay() {
        let dir = temp_dir("stale-previous");
        with_test_storage_root(&dir, || {
            let store = crate::store_registry::store();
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
            };
            assert!(stamp_scoped_overlay(&store, &scope, "review", &stamp).unwrap());
            let merged: ScopedReview = read_sidecar(&dir);
            assert!(!merged.files.contains_key("src/old.rs"));
            assert_eq!(merged.scope_paths, vec!["src/new.rs"]);
        });
        let _ = std::fs::remove_dir_all(dir);
    }

    // The manifest is host-owned. A row the agent writes for a path outside it
    // must not reach the overlay, even when the agent lists that path in its
    // own scope_paths.
    #[test]
    fn stamp_does_not_trust_the_agents_scope_paths() {
        let dir = temp_dir("agent-scope");
        with_test_storage_root(&dir, || {
            let store = crate::store_registry::store();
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
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn full_run_of_a_lens_drops_its_scoped_overlay() {
        let dir = temp_dir("full-run");
        with_test_storage_root(&dir, || {
            let store = crate::store_registry::store();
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
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn edit_finding_overlays_reaches_the_professor_overlay() {
        let dir = temp_dir("edit");
        with_test_storage_root(&dir, || {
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
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn scoped_general_run_drops_outcomes_for_its_paths() {
        use crate::ai::validation::{ValidationOutcome, ValidationResult};
        let dir = temp_dir("a1-outcomes");
        with_test_storage_root(&dir, || {
            let store = crate::store_registry::store();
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
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn stamp_leaves_review_json_byte_identical() {
        let dir = temp_dir("stamp-review-bytes");
        with_test_storage_root(&dir, || {
            let store = crate::store_registry::store();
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
            };
            assert!(stamp_scoped_overlay(&store, &scope, "review", &stamp).unwrap());
            assert_eq!(
                std::fs::read(dir.join("review.json")).unwrap(),
                review_bytes,
                "a scoped stamp writes only its overlay"
            );
        });
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn stamp_refuses_a_newer_version_overlay() {
        let dir = temp_dir("newer-overlay");
        with_test_storage_root(&dir, || {
            let store = crate::store_registry::store();
            let scope = Scope::dir(dir.to_str().unwrap()).unwrap();
            std::fs::create_dir_all(dir.join("scoped/experts")).unwrap();
            let newer: &[u8] = br#"{"version":99,"files":{}}"#;
            std::fs::write(dir.join("scoped/general.json"), newer).unwrap();
            let stamp = ScopedRunStamp {
                scope_paths: vec!["src/a.rs".to_string()],
                base_diff_hash: String::new(),
                base_created_at: String::new(),
                previous_overlay: None,
            };
            let error = stamp_scoped_overlay(&store, &scope, "review", &stamp).unwrap_err();
            assert!(error.to_string().contains("unreadable"), "{error}");
            assert_eq!(
                std::fs::read(dir.join("scoped/general.json")).unwrap(),
                newer,
                "an overlay a newer build owns is not rewritten"
            );
        });
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn stamp_does_not_rewrite_a_newer_or_unreadable_validation() {
        let dir = temp_dir("newer-validation");
        with_test_storage_root(&dir, || {
            let store = crate::store_registry::store();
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
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn overlay_ids_do_not_collide_with_base_ids() {
        let dir = temp_dir("ids");
        with_test_storage_root(&dir, || {
            let store = crate::store_registry::store();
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
            };
            assert!(stamp_scoped_overlay(&store, &scope, "review", &stamp).unwrap());

            let stored: ScopedReview = read_sidecar(&dir);
            let key = finding_key("src/a.rs", Some(1), "Same row");
            let overlay_id = stored.files["src/a.rs"].findings[0].id.clone();
            assert_eq!(overlay_id, format!("scoped-{key}"));
            assert_ne!(overlay_id, key, "the overlay row cannot shadow the base id");
        });
        let _ = std::fs::remove_dir_all(dir);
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

    /// The edit one racing thread applies: rename its own row after a pause,
    /// so a read-then-write has time to overlap the other thread's write.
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
        crate::storage::with_process_test_storage_root(&dir, || {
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
        let _ = std::fs::remove_dir_all(dir);
    }

    // A reply on a previous-scope path races the stamp that re-produces
    // `src/a.rs` and restores `src/c.rs`, which the agent dropped. The stamp
    // must start from the file's current content, or it loses the reply.
    #[test]
    fn concurrent_reply_and_stamp_keep_both_changes() {
        let dir = temp_dir("race-stamp");
        crate::storage::with_process_test_storage_root(&dir, || {
            std::fs::create_dir_all(dir.join("scoped/experts")).unwrap();
            let agent = scoped(
                vec![
                    ("src/a.rs", vec![finding("scoped-a", "A", 1)]),
                    ("src/b.rs", vec![finding("scoped-b", "B", 2)]),
                ],
                &["src/a.rs", "src/b.rs"],
            );
            // The spawn-time capture holds the file's stored bytes, so build it
            // by writing the previous overlay and reading what the store wrote.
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
            let previous =
                std::fs::read(crate::store_registry::store().path(&previous_key)).unwrap();
            write_sidecar(&dir, &agent);
            let er_dir = dir.to_string_lossy().into_owned();
            let barrier = std::sync::Arc::new(std::sync::Barrier::new(3));

            let reply_dir = er_dir.clone();
            let reply_barrier = std::sync::Arc::clone(&barrier);
            let reply = std::thread::spawn(move || {
                reply_barrier.wait();
                let mut edit = Some(|f: &mut Finding| -> anyhow::Result<()> {
                    std::thread::sleep(std::time::Duration::from_millis(80));
                    f.responses.push(crate::ai::review::AiResponse {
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
                // Let the reply take the lock first; the stamp's read then
                // still lands before the reply's write.
                std::thread::sleep(std::time::Duration::from_millis(20));
                let store = crate::store_registry::store();
                let scope = Scope::dir(&stamp_dir).unwrap();
                let stamp = ScopedRunStamp {
                    scope_paths: vec!["src/a.rs".to_string()],
                    base_diff_hash: "hash".to_string(),
                    base_created_at: "t0".to_string(),
                    previous_overlay: Some(previous),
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
        let _ = std::fs::remove_dir_all(dir);
    }

    // Two drops on one validation.json must both land. The scope lock is held
    // while both threads start, so a read-then-write drop reads the same
    // outcomes before either write and loses one every run.
    #[test]
    fn concurrent_validation_drops_keep_both_paths() {
        use crate::ai::validation::{ValidationOutcome, ValidationResult};
        let dir = temp_dir("race-drop");
        crate::storage::with_process_test_storage_root(&dir, || {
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
            let guard = crate::store_registry::store()
                .lock_scope(
                    &Scope::dir(&er_dir).unwrap(),
                    er_store::DEFAULT_LOCK_TIMEOUT,
                )
                .unwrap();
            let barrier = std::sync::Arc::new(std::sync::Barrier::new(3));
            let spawn = |path: &'static str| {
                let er_dir = er_dir.clone();
                let barrier = std::sync::Arc::clone(&barrier);
                std::thread::spawn(move || {
                    let store = crate::store_registry::store();
                    let scope = Scope::dir(&er_dir).unwrap();
                    barrier.wait();
                    drop_validation_outcomes_for_paths(&store, &scope, &[path.to_string()])
                        .unwrap();
                })
            };
            let first = spawn("src/a.rs");
            let second = spawn("src/b.rs");
            barrier.wait();
            // Long enough for both drops to read and wait on the lock.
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
        let _ = std::fs::remove_dir_all(dir);
    }
}
