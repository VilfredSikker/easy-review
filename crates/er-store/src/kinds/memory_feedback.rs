use er_core::accepted_findings::{AcceptedFinding, AcceptedFindings};
use er_core::annotations::ErGithubComments;
use er_core::dispositions::FindingDispositions;
use er_core::experts::ExpertReview;
use er_core::github_feedback::Authors;
use er_core::identity::finding_key;
use er_core::memory_feedback::{fold, BucketSignals, FeedbackEvent, FeedbackScope};
use er_core::professor::ProfessorReview;
use er_core::projection::{build_findings_projection, ProjectionInputs};
use er_core::review::{ErReview, Finding};
use er_core::scoped::{
    apply_scoped_expert, apply_scoped_professor, apply_scoped_review, ScopedExpertReview,
    ScopedProfessorReview, ScopedReview,
};
use er_core::slug::repo_storage_slug;
use er_core::validation::{adopt_validation_hash, ValidationReview};
use std::collections::HashMap;

use crate::{Artifact, ArtifactKey, ArtifactStore, Loaded, Scope, Slug};

pub fn collect_feedback(
    store: &ArtifactStore,
    owner: &str,
    repo: &str,
    authors: &Authors,
) -> Vec<FeedbackEvent> {
    let Ok(slug) = Slug::new(&repo_storage_slug(owner, repo)) else {
        return Vec::new();
    };
    fold(
        repo_buckets(store, &slug)
            .into_iter()
            .map(|(label, scope)| (label, read_bucket(store, &scope, authors))),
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

fn read_bucket(store: &ArtifactStore, scope: &Scope, authors: &Authors) -> BucketSignals {
    let mut general = found::<ErReview>(store, scope, ());
    if let Some(overlay) = found::<ScopedReview>(store, scope, ()) {
        apply_scoped_review(&mut general, &overlay);
    }
    let mut professor = found::<ProfessorReview>(store, scope, ());
    if let Some(overlay) = found::<ScopedProfessorReview>(store, scope, ()) {
        apply_scoped_professor(&mut professor, &overlay);
    }
    let mut experts: Vec<ExpertReview> = store
        .list::<ExpertReview>(scope)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|slot| found::<ExpertReview>(store, scope, slot))
        .collect();
    for slot in store.list::<ScopedExpertReview>(scope).unwrap_or_default() {
        if let Some(overlay) = found::<ScopedExpertReview>(store, scope, slot) {
            apply_scoped_expert(&mut experts, &overlay);
        }
    }
    let accepted = found::<AcceptedFindings>(store, scope, ());
    let validation = found::<ValidationReview>(store, scope, ());
    let sources = Sources {
        general,
        experts: &experts,
        professor: professor.as_ref(),
    };
    let projected_keys = validation
        .as_ref()
        .map(|validation| {
            let rows = accepted.as_ref().map_or(&[][..], |held| &held.findings[..]);
            keys_by_id(sources.project(rows, Some(validation)))
        })
        .unwrap_or_default();
    let mut findings: Vec<(String, Finding)> = sources
        .project(&[], None)
        .into_iter()
        .flat_map(|review| review.files)
        .flat_map(|(file, review)| {
            review
                .findings
                .into_iter()
                .map(move |finding| (file.clone(), finding))
        })
        .collect();
    findings.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.id.cmp(&b.1.id)));
    BucketSignals {
        dispositions: found::<FindingDispositions>(store, scope, ()),
        accepted,
        findings,
        github_comments: found::<ErGithubComments>(store, scope, ()),
        projected_keys,
        authors: authors.clone(),
    }
}

struct Sources<'a> {
    general: Option<ErReview>,
    experts: &'a [ExpertReview],
    professor: Option<&'a ProfessorReview>,
}

impl Sources<'_> {
    fn project(
        &self,
        accepted: &[AcceptedFinding],
        validation: Option<&ValidationReview>,
    ) -> Option<ErReview> {
        let current = validation.map_or_else(
            || {
                self.general
                    .as_ref()
                    .map(|review| review.diff_hash.clone())
                    .unwrap_or_default()
            },
            |validation| validation.diff_hash.clone(),
        );
        let mut general = self.general.clone();
        if let (Some(general), Some(validation)) = (general.as_mut(), validation) {
            adopt_validation_hash(general, validation, &current);
        }
        build_findings_projection(ProjectionInputs {
            general,
            accepted,
            accepted_outcomes: &[],
            experts: self.experts,
            professor: self.professor,
            arbiter: None,
            validation,
            rounds: None,
            dismissed: &[],
            current_diff_hash: &current,
        })
        .review
    }
}

fn keys_by_id(review: Option<ErReview>) -> HashMap<String, String> {
    review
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

fn found<T: Artifact>(store: &ArtifactStore, scope: &Scope, slot: T::Slot) -> Option<T> {
    let key = ArtifactKey::<T>::new(scope.clone(), slot).ok()?;
    match store.read(&key) {
        Ok(Loaded::Found(stored)) => Some(stored.value),
        _ => None,
    }
}

#[cfg(test)]
mod tests;
