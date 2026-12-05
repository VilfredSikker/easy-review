use std::collections::HashSet;

use er_core::experts::expert_by_id;
use er_core::professor::PROFESSOR_ID_PREFIX;
use er_core::review::Finding;
use er_core::scoped::{ScopedExpertReview, ScopedProfessorReview, ScopedReview};

use crate::layout::store;
use crate::{Artifact, ArtifactKey, ArtifactStore, Scope};

#[derive(Debug)]
pub enum OverlayStop {
    Missing,
    NoMatch,
}

pub fn scope_set(paths: &[String]) -> HashSet<&str> {
    paths.iter().map(String::as_str).collect()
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
