use std::collections::HashMap;

use anyhow::Context;

use super::annotation_store;
use crate::layout::store;
use crate::Scope;

#[derive(Clone)]
pub struct AnchorUpdate {
    pub hunk_index: Option<usize>,
    pub line_start: Option<usize>,
    pub anchor_status: String,
    pub relocated_at_hash: String,
    pub stale: bool,
}

fn apply_updates<T>(
    items: &mut [T],
    updates: &HashMap<String, AnchorUpdate>,
    id_of: impl Fn(&T) -> &str,
    apply: impl Fn(&mut T, &AnchorUpdate),
) {
    for item in items.iter_mut() {
        if let Some(update) = updates.get(id_of(item)) {
            apply(item, update);
        }
    }
}

pub fn write_question_anchors(er_dir: &str, question_updates: HashMap<String, AnchorUpdate>) {
    if let Ok(scope) = Scope::dir(er_dir) {
        let store = store();
        let _ = annotation_store::update_questions(&store, &scope, move |current| {
            let mut qs = current.context("the questions file is missing or unreadable")?;
            apply_updates(
                &mut qs.questions,
                &question_updates,
                |q| q.id.as_str(),
                |q, update| {
                    q.hunk_index = update.hunk_index;
                    q.line_start = update.line_start;
                    q.anchor_status = update.anchor_status.clone();
                    q.relocated_at_hash = update.relocated_at_hash.clone();
                    q.stale = update.stale;
                },
            );
            Ok::<_, anyhow::Error>(qs)
        });
    }
}

pub fn write_note_anchors(er_dir: &str, note_updates: HashMap<String, AnchorUpdate>) {
    if let Ok(scope) = Scope::dir(er_dir) {
        let store = store();
        let _ = annotation_store::update_notes(&store, &scope, move |current| {
            let mut ns = current.context("the notes file is missing or unreadable")?;
            apply_updates(
                &mut ns.notes,
                &note_updates,
                |n| n.id.as_str(),
                |n, update| {
                    n.hunk_index = update.hunk_index;
                    n.line_start = update.line_start;
                    n.anchor_status = update.anchor_status.clone();
                    n.relocated_at_hash = update.relocated_at_hash.clone();
                    n.stale = update.stale;
                },
            );
            Ok::<_, anyhow::Error>(ns)
        });
    }
}

pub fn write_comment_anchors(comments_dir: &str, comment_updates: HashMap<String, AnchorUpdate>) {
    if let Ok(scope) = Scope::dir(comments_dir) {
        let store = store();
        let _ = annotation_store::update_github_comments(&store, &scope, move |current| {
            let mut gc = current.context("the GitHub comments file is missing or unreadable")?;
            apply_updates(
                &mut gc.comments,
                &comment_updates,
                |c| c.id.as_str(),
                |c, update| {
                    c.hunk_index = update.hunk_index;
                    c.line_start = update.line_start;
                    c.anchor_status = update.anchor_status.clone();
                    c.relocated_at_hash = update.relocated_at_hash.clone();
                    c.stale = update.stale;
                },
            );
            Ok::<_, anyhow::Error>(gc)
        });
    }
}
