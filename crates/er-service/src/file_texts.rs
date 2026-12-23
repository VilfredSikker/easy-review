use std::borrow::Borrow;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use er_core::ai_state::AiState;
use er_core::annotations::PrivateAnnotation;
use er_core::attach::{attach_findings, placed_path, renamed_from, AnchorPlan, FileFacts};
use er_core::diff::DiffFile;
use er_core::place::{DetachReason, Place};
use er_core::preview_key::{file_text_key, supports_preview, PreviewKeyInputs};
use er_core::tab_identity::ResolvedTab;
use er_github::ports::Ports;
use er_github::preview_read::{
    capture_file_text, named_blob_id, text_blob_id, PreviewSource, SourceRule,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeptText {
    pub key: String,
    pub text: Option<Arc<str>>,
    pub blob_id: Option<String>,
}

pub type KeptTexts = HashMap<String, KeptText>;

pub(crate) const MAX_KEPT_BYTES: usize = 16 * 1024 * 1024;

pub(crate) fn kept_bytes(kept: &KeptTexts) -> usize {
    kept.values()
        .filter_map(|kept| kept.text.as_ref())
        .map(|text| text.len())
        .sum()
}

pub(crate) struct TextSource<'a> {
    pub inputs: PreviewKeyInputs<'a>,
    pub tab: &'a ResolvedTab,
    pub kept: &'a KeptTexts,
    pub ports: Option<&'a Ports>,
}

impl TextSource<'_> {
    pub(crate) fn gather<F: Borrow<DiffFile>>(
        &self,
        state: &AiState,
        files: &[F],
        lazy: bool,
        facts: &FileFacts,
        plan: &AnchorPlan,
    ) -> KeptTexts {
        let files: Vec<&DiffFile> = files.iter().map(Borrow::borrow).collect();
        let mut held = 0;
        wanted(state, &files, lazy, facts, plan)
            .into_iter()
            .filter_map(|path| {
                let file = files.iter().find(|file| file.path == path)?;
                Some((path, within_budget(self.text_of(file)?, &mut held)))
            })
            .collect()
    }

    pub(crate) fn named_ids<F: Borrow<DiffFile>>(
        &self,
        state: &AiState,
        files: &[F],
    ) -> HashMap<String, String> {
        let files: Vec<&DiffFile> = files.iter().map(Borrow::borrow).collect();
        document_rows(state)
            .filter_map(|row| placed_path(&files, &row.file))
            .filter_map(|path| {
                let file = files.iter().find(|file| file.path == path)?;
                let id = named_blob_id(
                    &self.inputs,
                    self.rule(),
                    &file.path,
                    Some(file.status.clone()),
                )?;
                Some((path, id))
            })
            .collect()
    }

    pub(crate) fn kept_text(&self, file: &DiffFile, text: &str) -> KeptText {
        KeptText {
            key: file_text_key(&self.inputs, &file.path),
            text: Some(Arc::from(text)),
            blob_id: self.text_id(file, text),
        }
    }

    fn text_id(&self, file: &DiffFile, text: &str) -> Option<String> {
        text_blob_id(
            &self.inputs,
            self.rule(),
            &file.path,
            Some(file.status.clone()),
            text.as_bytes(),
        )
    }

    fn rule(&self) -> SourceRule {
        SourceRule {
            is_remote: self.tab.identity().is_remote(),
            pr_number: self.tab.pr_number,
            branch_view: self.tab.local_branch_view.is_some(),
            tour_is_pr: self.tab.tour_is_pr,
        }
    }

    fn text_of(&self, file: &DiffFile) -> Option<KeptText> {
        let key = file_text_key(&self.inputs, &file.path);
        if let Some(kept) = self.kept.get(&file.path).filter(|kept| kept.key == key) {
            return Some(kept.clone());
        }
        let ports = self.ports?;
        Some(match self.read(ports, file) {
            Some(text) => self.kept_text(file, &text),
            None => KeptText {
                key,
                text: None,
                blob_id: None,
            },
        })
    }

    fn read(&self, ports: &Ports, file: &DiffFile) -> Option<String> {
        let rule = self.rule();
        if rule.is_remote {
            return None;
        }
        let source = PreviewSource {
            keys: self.inputs,
            is_remote: rule.is_remote,
            pr_number: rule.pr_number,
            branch_view: rule.branch_view,
            tour_is_pr: rule.tour_is_pr,
            github: Arc::clone(&ports.github),
        };
        capture_file_text(&source, &file.path, Some(file.status.clone()))
            .ok()?
            .local_only(self.inputs.repo_root)?
            .read_local(&*ports.git)
            .ok()
    }
}

fn within_budget(mut kept: KeptText, held: &mut usize) -> KeptText {
    let size = kept.text.as_ref().map_or(0, |text| text.len());
    if held.saturating_add(size) > MAX_KEPT_BYTES {
        kept.text = None;
        kept.blob_id = None;
    } else {
        *held += size;
    }
    kept
}

pub(crate) fn facts_texts(kept: &KeptTexts) -> HashMap<String, Arc<str>> {
    kept.iter()
        .filter_map(|(path, kept)| Some((path.clone(), Arc::clone(kept.text.as_ref()?))))
        .collect()
}

pub(crate) fn facts_text_ids(kept: &KeptTexts) -> HashMap<String, String> {
    kept.iter()
        .filter(|(_, kept)| kept.text.is_some())
        .filter_map(|(path, kept)| Some((path.clone(), kept.blob_id.clone()?)))
        .collect()
}

fn document_rows(state: &AiState) -> impl Iterator<Item = &PrivateAnnotation> {
    state
        .questions
        .iter()
        .flat_map(|questions| &questions.questions)
        .chain(state.notes.iter().flat_map(|notes| &notes.notes))
        .filter(|row| row.in_reply_to.is_none() && row.is_document_anchor())
}

fn wanted(
    state: &AiState,
    files: &[&DiffFile],
    lazy: bool,
    facts: &FileFacts,
    plan: &AnchorPlan,
) -> BTreeSet<String> {
    let current = |stored: &str| current_path(files, stored);
    let private = state
        .questions
        .iter()
        .flat_map(|questions| &questions.questions)
        .chain(state.notes.iter().flat_map(|notes| &notes.notes));
    let known: HashSet<&str> = document_rows(state)
        .filter(|row| {
            placed_path(files, &row.file)
                .is_some_and(|path| facts.knows_blob(&path, row.blob_id.as_deref()))
        })
        .map(|row| row.id.as_str())
        .collect();
    let mut wanted = BTreeSet::new();
    for row in private {
        let parent = row.in_reply_to.as_deref().unwrap_or(&row.id);
        if row.is_document_anchor() && known.contains(parent) {
            continue;
        }
        let document = row.in_reply_to.is_none() && row.is_document_anchor();
        if (document && supports_preview(&row.file)) || line_gone(plan, &row.id) {
            wanted.extend(current(&row.file));
        }
    }
    for comment in state
        .github_comments
        .iter()
        .flat_map(|comments| &comments.comments)
    {
        if line_gone(plan, &comment.id) {
            wanted.extend(current(&comment.file));
        }
    }
    if let Some(review) = &state.review {
        let mut review = review.clone();
        attach_findings(&mut review, files, lazy, facts);
        for (path, file) in &review.files {
            if file.findings.iter().any(|finding| gone(finding.place)) {
                wanted.extend(current(path));
            }
        }
    }
    wanted
}

pub(crate) fn current_path<F: Borrow<DiffFile>>(files: &[F], stored: &str) -> Option<String> {
    let renamed = renamed_from(files);
    let files = files.iter().map(Borrow::borrow);
    let mut current = None;
    for file in files {
        if file.path == stored {
            return Some(file.path.clone());
        }
        if current.is_none() && renamed.get(&file.path).is_some_and(|old| old == stored) {
            current = Some(file.path.clone());
        }
    }
    current
}

fn line_gone(plan: &AnchorPlan, id: &str) -> bool {
    [&plan.questions, &plan.notes, &plan.comments]
        .into_iter()
        .filter_map(|planned| planned.get(id))
        .any(|planned| gone(planned.place))
}

fn gone(place: Place) -> bool {
    matches!(
        place,
        Place::Detached {
            reason: DetachReason::LineGone
        }
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texts_past_the_budget_are_dropped() {
        let kept = |size: usize| KeptText {
            key: "key".into(),
            text: Some(Arc::from("x".repeat(size))),
            blob_id: Some("id".into()),
        };
        let mut held = 0;
        let first = within_budget(kept(MAX_KEPT_BYTES - 1), &mut held);
        let second = within_budget(kept(2), &mut held);
        let third = within_budget(kept(1), &mut held);

        assert!(first.text.is_some() && third.text.is_some());
        assert_eq!((second.text, second.blob_id), (None, None));
        assert_eq!(held, MAX_KEPT_BYTES);
    }
}
