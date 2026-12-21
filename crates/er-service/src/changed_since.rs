use er_core::attach::Placement;
use er_core::changed_since::{changed_since, CodeNow, SavedCode};
use er_core::comments::CommentRef;
use er_core::preview_key::file_text_key;

use crate::content::TabContent;
use crate::file_texts::{current_path, KeptTexts};

pub fn comment_changed_since(content: &TabContent, comment: &CommentRef<'_>) -> bool {
    changed_since_over(content, &content.ai.reattachment.texts, comment)
}

pub(crate) fn changed_since_over(
    content: &TabContent,
    kept: &KeptTexts,
    comment: &CommentRef<'_>,
) -> bool {
    let ai = &content.ai.state;
    let at = ai.comment_placed(comment);
    changed_since(
        SavedCode::of(comment),
        ai.comment_place(comment),
        at,
        comment.side(),
        code_now(content, kept, comment.file(), at),
    )
}

fn code_now<'a>(
    content: &'a TabContent,
    kept: &'a KeptTexts,
    file: &str,
    at: Option<Placement>,
) -> CodeNow<'a> {
    let Some(at) = at else {
        return CodeNow::Unread;
    };
    let Some(path) = current_path(&content.diff.files, file) else {
        return CodeNow::Unread;
    };
    if let Some(index) = at.hunk_index {
        return content
            .diff
            .files
            .iter()
            .find(|diff_file| diff_file.path == path)
            .and_then(|diff_file| diff_file.hunks.get(index))
            .map_or(CodeNow::Unread, CodeNow::Hunk);
    }
    let key = file_text_key(&content.preview_key_inputs(), &path);
    kept.get(&path)
        .filter(|kept| kept.key == key)
        .and_then(|kept| kept.text.as_deref())
        .map_or(CodeNow::Unread, CodeNow::Document)
}
