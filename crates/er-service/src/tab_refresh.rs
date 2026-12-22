use std::borrow::Borrow;
use std::collections::HashMap;

use er_core::ai_state::AiState;
use er_core::attach::{plan_anchor_updates, AnchorPlan, FileFacts};
use er_core::diff::DiffFile;
use er_core::tab_identity::{DiffMode, ResolvedTab};
use er_core::tab_refresh::{reattach, reattach_planned, AnchorUpdates, Reattach};
use er_store::kinds::tab_refresh::{
    write_comment_anchors, write_note_anchors, write_question_anchors,
};

use crate::file_texts::{facts_text_ids, facts_texts, KeptTexts, TextSource};
use crate::history::own_diff;

#[derive(Debug, Clone, Default)]
pub struct Reattachment {
    pub plan: AnchorPlan,
    pub file_hashes: Option<HashMap<String, String>>,
    pub texts: KeptTexts,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct AnchorOwner {
    branch_view: bool,
    own_diff: bool,
    comment_bucket: bool,
}

impl AnchorOwner {
    pub(crate) fn of(tab: &ResolvedTab, er_dir: &str, comments_dir: &str) -> Self {
        Self {
            branch_view: tab.local_branch_view.is_some() && tab.mode != DiffMode::PrDiff,
            own_diff: own_diff(tab.mode),
            comment_bucket: er_dir == comments_dir,
        }
    }

    const fn writes(self) -> bool {
        !self.branch_view && !self.own_diff
    }

    const fn how(self, lazy: bool, current_hash: &str) -> Reattach<'_> {
        Reattach {
            lazy,
            current_hash,
            owns_private: !self.own_diff,
            owns_comments: !self.own_diff && self.comment_bucket,
        }
    }
}

pub(crate) struct Attach<'a, F> {
    pub files: &'a [F],
    pub lazy: bool,
    pub current_hash: &'a str,
    pub file_hashes: Option<HashMap<String, String>>,
    pub owner: AnchorOwner,
    pub texts: TextSource<'a>,
}

impl<F: Borrow<DiffFile>> Attach<'_, F> {
    pub(crate) fn in_memory(self, state: &mut AiState) -> Reattachment {
        let mut facts = FileFacts {
            review_stale: state.is_stale,
            current_hashes: self.file_hashes.clone(),
            blob_ids: self.texts.named_ids(state, self.files),
            ..FileFacts::default()
        };
        let first = plan_anchor_updates(state, self.files, self.lazy, &facts, self.current_hash);
        let texts = self
            .texts
            .gather(state, self.files, self.lazy, &facts, &first);
        facts.texts = facts_texts(&texts);
        facts.text_ids = facts_text_ids(&texts);
        let how = self.owner.how(self.lazy, self.current_hash);
        let plan = if facts.texts.is_empty() {
            reattach_planned(state, self.files, &facts, how, first)
        } else {
            reattach(state, self.files, &facts, how)
        };
        Reattachment {
            plan,
            file_hashes: self.file_hashes,
            texts,
        }
    }

    pub(crate) fn writing_back(
        self,
        state: &mut AiState,
        er_dir: &str,
        comments_dir: &str,
    ) -> Reattachment {
        let owner = self.owner;
        let kept = self.in_memory(state);
        if owner.writes() {
            let updates = AnchorUpdates::of(&kept.plan);
            if !updates.questions.is_empty() {
                write_question_anchors(er_dir, updates.questions);
            }
            if !updates.notes.is_empty() {
                write_note_anchors(er_dir, updates.notes);
            }
            if owner.comment_bucket && !updates.comments.is_empty() {
                write_comment_anchors(comments_dir, updates.comments);
            }
        }
        kept
    }
}
