use er_core::accepted_findings::AcceptedFindings;
use er_core::annotations::ErGithubComments;
use er_core::dispositions::FindingDispositions;
use er_core::experts::ExpertReview;
use er_core::identity::finding_key;
use er_core::memory_feedback::{fold, BucketSignals, FeedbackEvent, FeedbackScope};
use er_core::professor::ProfessorReview;
use er_core::review::{ErReview, Finding};
use er_core::scoped::{ScopedExpertReview, ScopedProfessorReview, ScopedReview};
use er_core::slug::repo_storage_slug;
use er_core::validation::ValidationReview;
use std::collections::HashMap;

use crate::{Artifact, ArtifactKey, ArtifactStore, Loaded, Scope, Slug};

pub fn collect_feedback(store: &ArtifactStore, owner: &str, repo: &str) -> Vec<FeedbackEvent> {
    let Ok(slug) = Slug::new(&repo_storage_slug(owner, repo)) else {
        return Vec::new();
    };
    fold(
        repo_buckets(store, &slug)
            .into_iter()
            .map(|(label, scope)| (label, read_bucket(store, &scope))),
    )
}

fn repo_buckets(store: &ArtifactStore, slug: &Slug) -> Vec<(FeedbackScope, Scope)> {
    let prs = store
        .pr_scopes(slug)
        .into_iter()
        .filter_map(|scope| match scope {
            Scope::Pr { number, .. } => Some((FeedbackScope::Pr { number }, scope)),
            _ => None,
        });
    let branches = store
        .branch_bucket_scopes(slug)
        .into_iter()
        .filter_map(|scope| match &scope {
            Scope::Branch { branch, view, .. } => Some((
                FeedbackScope::Branch {
                    branch_slug: branch.as_str().to_string(),
                    bucket: view.as_str().to_string(),
                },
                scope,
            )),
            _ => None,
        });
    prs.chain(branches).collect()
}

fn read_bucket(store: &ArtifactStore, scope: &Scope) -> BucketSignals {
    let mut findings = Vec::new();
    if let Some(review) = found::<ErReview>(store, scope, ()) {
        extend(&mut findings, review.files, |file| file.findings);
    }
    if let Some(review) = found::<ProfessorReview>(store, scope, ()) {
        extend(&mut findings, review.files, |file| file.findings);
    }
    if let Some(review) = found::<ScopedReview>(store, scope, ()) {
        extend(&mut findings, review.files, |file| file.findings);
    }
    if let Some(review) = found::<ScopedProfessorReview>(store, scope, ()) {
        extend(&mut findings, review.files, |file| file.findings);
    }
    for slot in store.list::<ExpertReview>(scope).unwrap_or_default() {
        if let Some(review) = found::<ExpertReview>(store, scope, slot) {
            extend(&mut findings, review.files, |file| file.findings);
        }
    }
    for slot in store.list::<ScopedExpertReview>(scope).unwrap_or_default() {
        if let Some(review) = found::<ScopedExpertReview>(store, scope, slot) {
            extend(&mut findings, review.files, |file| file.findings);
        }
    }
    findings.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.id.cmp(&b.1.id)));
    BucketSignals {
        dispositions: found::<FindingDispositions>(store, scope, ()),
        accepted: found::<AcceptedFindings>(store, scope, ()),
        findings,
        github_comments: found::<ErGithubComments>(store, scope, ()),
        projected_keys: projected_keys(store, scope),
    }
}

fn projected_keys(store: &ArtifactStore, scope: &Scope) -> HashMap<String, String> {
    let Some(validation) = found::<ValidationReview>(store, scope, ()) else {
        return HashMap::new();
    };
    let dir = store.scope_dir(scope);
    let Some(er_dir) = dir.to_str() else {
        return HashMap::new();
    };
    let state =
        super::loader::load_ai_state_with_arbiter(er_dir, &validation.diff_hash, None, None);
    state
        .review
        .into_iter()
        .flat_map(|review| review.files)
        .flat_map(|(file, review)| {
            review.findings.into_iter().map(move |finding| {
                let key = finding_key(
                    &file,
                    finding.line_start,
                    finding.hunk_index,
                    &finding.title,
                );
                (finding.id, key)
            })
        })
        .collect()
}

fn extend<F>(
    out: &mut Vec<(String, Finding)>,
    files: HashMap<String, F>,
    findings: impl Fn(F) -> Vec<Finding>,
) {
    for (file, review) in files {
        out.extend(
            findings(review)
                .into_iter()
                .map(|finding| (file.clone(), finding)),
        );
    }
}

fn found<T: Artifact>(store: &ArtifactStore, scope: &Scope, slot: T::Slot) -> Option<T> {
    let key = ArtifactKey::<T>::new(scope.clone(), slot).ok()?;
    match store.read(&key) {
        Ok(Loaded::Found(stored)) => Some(stored.value),
        _ => None,
    }
}

#[cfg(test)]
mod tests;
