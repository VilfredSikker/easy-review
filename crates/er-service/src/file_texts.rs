use std::borrow::Borrow;
use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use er_core::ai_state::AiState;
use er_core::attach::{
    attach_findings, plan_anchor_updates, renamed_from, AnchorPlan, DetachReason, FileFacts, Place,
};
use er_core::diff::DiffFile;
use er_core::preview_key::{file_text_key, supports_preview, PreviewKeyInputs};
use er_core::tab_identity::ResolvedTab;
use er_github::ports::Ports;
use er_github::preview_read::{capture_file_text, PreviewSource};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeptText {
    pub key: String,
    pub text: Option<Arc<str>>,
}

pub type KeptTexts = HashMap<String, KeptText>;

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
        current_hash: &str,
    ) -> KeptTexts {
        let files: Vec<&DiffFile> = files.iter().map(Borrow::borrow).collect();
        wanted(state, &files, lazy, facts, current_hash)
            .into_iter()
            .filter_map(|path| {
                let file = files.iter().find(|file| file.path == path)?;
                Some((path, self.text_of(file)?))
            })
            .collect()
    }

    fn text_of(&self, file: &DiffFile) -> Option<KeptText> {
        let key = file_text_key(&self.inputs, &file.path);
        if let Some(kept) = self.kept.get(&file.path).filter(|kept| kept.key == key) {
            return Some(kept.clone());
        }
        let ports = self.ports?;
        Some(KeptText {
            text: self.read(ports, file),
            key,
        })
    }

    fn read(&self, ports: &Ports, file: &DiffFile) -> Option<Arc<str>> {
        let is_remote = self.tab.identity().is_remote();
        if is_remote {
            return None;
        }
        let source = PreviewSource {
            keys: self.inputs,
            is_remote,
            pr_number: self.tab.pr_number,
            branch_view: self.tab.local_branch_view.is_some(),
            tour_is_pr: self.tab.tour_is_pr,
            github: Arc::clone(&ports.github),
        };
        capture_file_text(&source, &file.path, Some(file.status.clone()))
            .ok()?
            .local_only(self.inputs.repo_root)?
            .read_local(&*ports.git)
            .ok()
            .map(Arc::from)
    }
}

pub(crate) fn facts_texts(kept: &KeptTexts) -> HashMap<String, String> {
    kept.iter()
        .filter_map(|(path, kept)| Some((path.clone(), kept.text.as_deref()?.to_string())))
        .collect()
}

fn wanted(
    state: &AiState,
    files: &[&DiffFile],
    lazy: bool,
    facts: &FileFacts,
    current_hash: &str,
) -> BTreeSet<String> {
    let current = |stored: &str| current_path(files, stored);
    let plan = plan_anchor_updates(state, files, lazy, facts, current_hash);
    let private = state
        .questions
        .iter()
        .flat_map(|questions| &questions.questions)
        .chain(state.notes.iter().flat_map(|notes| &notes.notes));
    let mut wanted = BTreeSet::new();
    for row in private {
        let document = row.in_reply_to.is_none() && row.is_document_anchor();
        if (document && supports_preview(&row.file)) || line_gone(&plan, &row.id) {
            wanted.extend(current(&row.file));
        }
    }
    for comment in state
        .github_comments
        .iter()
        .flat_map(|comments| &comments.comments)
    {
        if line_gone(&plan, &comment.id) {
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
