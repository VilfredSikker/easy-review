use er_core::ai_state::AiState;
use er_core::diff::DiffFile;
use er_core::tab_refresh as core;
use er_store::kinds::tab_refresh::{
    write_comment_anchors, write_note_anchors, write_question_anchors,
};

pub fn relocate_all_comments(
    state: &mut AiState,
    files: &[DiffFile],
    lazy: bool,
    current_hash: &str,
    er_dir: &str,
    comments_dir: impl FnOnce() -> String,
) {
    let moved = core::relocate_all_comments(state, files, lazy, current_hash);
    if moved.questions_changed {
        write_question_anchors(er_dir, moved.questions);
    }
    if moved.notes_changed {
        write_note_anchors(er_dir, moved.notes);
    }
    if moved.comments_changed {
        write_comment_anchors(&comments_dir(), moved.comments);
    }
}
