use er_core::comments::CommentRef;

use super::*;

fn document_range(id: &str, line_text: &[&str]) -> Value {
    let mut row = document_row(id, "");
    row["line_end"] = json!(OLD_LINE + 1);
    row["line_text"] = json!(line_text);
    row
}

fn question<'a>(content: &'a crate::TabContent, id: &str) -> CommentRef<'a> {
    let row = content
        .ai
        .state
        .questions
        .iter()
        .flat_map(|questions| &questions.questions)
        .find(|row| row.id == id)
        .expect("the question is loaded");
    CommentRef::Question(row)
}

#[test]
fn a_document_anchor_reads_changed_since_from_its_kept_text() -> anyhow::Result<()> {
    with_root(|repo| {
        write_doc(repo, MOVED_TEXT)?;
        let handle = actor_over(git(&doc_raw()));
        let key = TabKey::next();
        load(&handle, key, repo)?;
        write_questions(
            &loaded_bucket(&handle, key)?,
            vec![
                document_range("q-same", &[SENTENCE, "outro"]),
                document_range("q-edit", &[SENTENCE, "old outro"]),
            ],
        );

        handle.send_and_wait_with(refresh(key), WAIT)?;

        let content = content_of(&handle.view(), key)?;
        let mut rows: Vec<_> = wire_of(&content)
            .threads
            .iter()
            .filter(|t| t.file == DOC)
            .map(|t| (t.id.clone(), t.line, t.unverified, t.changed_since))
            .collect();
        rows.sort();
        assert_eq!(
            rows,
            [
                ("q-edit".to_string(), NEW_LINE, false, true),
                ("q-same".to_string(), NEW_LINE, false, false),
            ]
        );
        let edit = question(&content, "q-edit");
        let kept = content.ai.reattachment.texts.clone();
        assert!(crate::changed_since::changed_since_over(
            &content, &kept, &edit
        ));
        let mut stale = kept;
        if let Some(text) = stale.get_mut(DOC) {
            text.key = "an older key".to_string();
        }
        assert!(!crate::changed_since::changed_since_over(
            &content, &stale, &edit
        ));
        Ok(())
    })
}
