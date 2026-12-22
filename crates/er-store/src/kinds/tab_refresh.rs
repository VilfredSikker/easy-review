use std::collections::HashMap;

use anyhow::Context;

use super::annotation_store;
use crate::layout::store;
use crate::Scope;

pub use er_core::tab_refresh::AnchorUpdate;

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
                    q.line_end = update.line_end;
                    q.anchor_status = update.anchor_status.clone();
                    q.relocated_at_hash = update.relocated_at_hash.clone();
                    q.stale = update.stale;
                    q.blob_id = update.blob_id.clone();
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
                    n.line_end = update.line_end;
                    n.anchor_status = update.anchor_status.clone();
                    n.relocated_at_hash = update.relocated_at_hash.clone();
                    n.stale = update.stale;
                    n.blob_id = update.blob_id.clone();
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
                    c.line_end = update.line_end;
                    c.anchor_status = update.anchor_status.clone();
                    c.relocated_at_hash = update.relocated_at_hash.clone();
                    c.stale = update.stale;
                },
            );
            Ok::<_, anyhow::Error>(gc)
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use er_core::annotations::{ErGithubComments, ErNotes, ErQuestions, PrivateAnnotation};
    use tempfile::tempdir;

    fn question(id: &str) -> PrivateAnnotation {
        PrivateAnnotation {
            id: id.to_string(),
            timestamp: String::new(),
            file: "a.rs".to_string(),
            hunk_index: Some(0),
            line_start: Some(4),
            line_end: None,
            line_content: String::new(),
            commit: None,
            line_text: Vec::new(),
            text: "text".to_string(),
            resolved: false,
            resolved_at: None,
            resolved_by_commit: None,
            stale: false,
            context_before: Vec::new(),
            context_after: Vec::new(),
            old_line_start: None,
            side: "RIGHT".to_string(),
            hunk_header: String::new(),
            anchor_status: "original".to_string(),
            relocated_at_hash: String::new(),
            in_reply_to: None,
            author: "You".to_string(),
            promoted_to: None,
            finding_ref: None,
            ai_action: None,
            blob_id: None,
        }
    }

    fn save(er_dir: &str, ids: &[&str]) {
        let scope = Scope::dir(er_dir).unwrap();
        let questions = ErQuestions {
            version: 1,
            diff_hash: "hash".to_string(),
            questions: ids.iter().map(|id| question(id)).collect(),
        };
        annotation_store::update_questions(&store(), &scope, |_| {
            Ok::<_, std::convert::Infallible>(questions)
        })
        .unwrap();
    }

    #[test]
    fn a_question_added_between_the_relocation_pass_and_the_write_survives() {
        let dir = tempdir().unwrap();
        crate::root::with_test_storage_root(dir.path(), || {
            let er = dir.path().to_str().unwrap();
            save(er, &["q-1"]);
            let moved = AnchorUpdate {
                hunk_index: Some(1),
                line_start: Some(9),
                line_end: Some(11),
                anchor_status: "relocated".to_string(),
                relocated_at_hash: "next".to_string(),
                stale: false,
                blob_id: None,
            };
            let updates = HashMap::from([("q-1".to_string(), moved)]);
            save(er, &["q-1", "q-2"]);
            write_question_anchors(er, updates);

            let scope = Scope::dir(er).unwrap();
            let crate::Loaded::Found(stored) =
                annotation_store::load_questions(&store(), &scope).unwrap()
            else {
                panic!("the questions file is missing");
            };
            let questions = stored.value.questions;
            let ids: Vec<&str> = questions.iter().map(|q| q.id.as_str()).collect();
            assert_eq!(ids, ["q-1", "q-2"]);
            assert_eq!(questions[0].line_start, Some(9));
            assert_eq!(questions[0].line_end, Some(11));
            assert_eq!(questions[0].anchor_status, "relocated");
            assert_eq!(questions[1].line_start, Some(4));
        });
    }

    fn moved() -> AnchorUpdate {
        AnchorUpdate {
            hunk_index: Some(1),
            line_start: Some(9),
            line_end: Some(11),
            anchor_status: "relocated".to_string(),
            relocated_at_hash: "next".to_string(),
            stale: false,
            blob_id: None,
        }
    }

    #[test]
    fn a_note_added_between_the_relocation_pass_and_the_write_survives() {
        let dir = tempdir().unwrap();
        crate::root::with_test_storage_root(dir.path(), || {
            let er = dir.path().to_str().unwrap();
            let scope = Scope::dir(er).unwrap();
            let save_notes = |ids: &[&str]| {
                let notes = ErNotes {
                    version: 1,
                    diff_hash: "hash".to_string(),
                    notes: ids.iter().map(|id| question(id)).collect(),
                };
                annotation_store::update_notes(&store(), &scope, |_| {
                    Ok::<_, std::convert::Infallible>(notes)
                })
                .unwrap();
            };
            save_notes(&["n-1"]);
            let updates = HashMap::from([("n-1".to_string(), moved())]);
            save_notes(&["n-1", "n-2"]);
            write_note_anchors(er, updates);

            let crate::Loaded::Found(stored) =
                annotation_store::load_notes(&store(), &scope).unwrap()
            else {
                panic!("the notes file is missing");
            };
            let notes = stored.value.notes;
            assert_eq!(notes.len(), 2);
            assert_eq!(notes[0].line_start, Some(9));
            assert_eq!(notes[1].line_start, Some(4));
        });
    }

    #[test]
    fn a_comment_added_between_the_relocation_pass_and_the_write_survives() {
        let dir = tempdir().unwrap();
        crate::root::with_test_storage_root(dir.path(), || {
            let er = dir.path().to_str().unwrap();
            let scope = Scope::dir(er).unwrap();
            let comment = |id: &str| -> er_core::annotations::GithubComment {
                serde_json::from_value(serde_json::json!({
                    "id": id,
                    "file": "a.rs",
                    "hunk_index": 0,
                    "line_start": 4,
                    "line_end": null,
                    "comment": "text",
                }))
                .unwrap()
            };
            let save_comments = |ids: &[&str]| {
                let comments = ErGithubComments {
                    version: 1,
                    diff_hash: "hash".to_string(),
                    github: None,
                    comments: ids.iter().map(|id| comment(id)).collect(),
                };
                annotation_store::update_github_comments(&store(), &scope, |_| {
                    Ok::<_, std::convert::Infallible>(comments)
                })
                .unwrap();
            };
            save_comments(&["c-1"]);
            let updates = HashMap::from([("c-1".to_string(), moved())]);
            save_comments(&["c-1", "c-2"]);
            write_comment_anchors(er, updates);

            let crate::Loaded::Found(stored) =
                annotation_store::load_github_comments(&store(), &scope).unwrap()
            else {
                panic!("the comments file is missing");
            };
            let comments = stored.value.comments;
            assert_eq!(comments.len(), 2);
            assert_eq!(comments[0].line_start, Some(9));
            assert_eq!(comments[1].line_start, Some(4));
        });
    }
}
