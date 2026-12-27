use std::path::PathBuf;

use anyhow::{anyhow, bail};
use er_core::annotations::{
    line_anchor_at, normalize_line_end, resolve_anchor, take_comment_id, AnnotationInput,
    ErGithubComments, ErNotes, ErQuestions, GithubComment, PrivateAnnotation, WrittenAnnotation,
    WrittenPayload,
};
use er_core::comments::CommentType;

use crate::{
    Artifact, ArtifactKey, ArtifactStore, Loaded, Registry, RelPath, Scope, StoreError,
    UpdateError, DEFAULT_LOCK_TIMEOUT,
};

#[derive(Debug, Clone, PartialEq)]
pub struct Updated<T> {
    pub value: T,
    pub was_unreadable: bool,
}

pub fn register(registry: &mut Registry) -> Result<(), StoreError> {
    registry.register::<ErQuestions>()?;
    registry.register::<ErNotes>()?;
    registry.register::<ErGithubComments>()?;
    Ok(())
}

fn key<T: Artifact<Slot = ()>>(scope: &Scope) -> Result<ArtifactKey<T>, StoreError> {
    ArtifactKey::<T>::new(scope.clone(), ())
}

pub fn load_questions(
    store: &ArtifactStore,
    scope: &Scope,
) -> Result<Loaded<ErQuestions>, StoreError> {
    store.read(&key(scope)?)
}

pub fn questions_text(store: &ArtifactStore, scope: &Scope) -> Result<Loaded<String>, StoreError> {
    store.read_text(scope, &RelPath::new(ErQuestions::FILE)?)
}

pub fn load_notes(store: &ArtifactStore, scope: &Scope) -> Result<Loaded<ErNotes>, StoreError> {
    store.read(&key(scope)?)
}

pub fn load_github_comments(
    store: &ArtifactStore,
    scope: &Scope,
) -> Result<Loaded<ErGithubComments>, StoreError> {
    store.read(&key(scope)?)
}

pub fn update_questions<E, F>(
    store: &ArtifactStore,
    scope: &Scope,
    f: F,
) -> Result<Updated<ErQuestions>, UpdateError<E>>
where
    F: FnOnce(Option<ErQuestions>) -> Result<ErQuestions, E>,
{
    let (value, unreadable) = store.update_durable(&key(scope)?, DEFAULT_LOCK_TIMEOUT, f)?;
    Ok(Updated {
        value,
        was_unreadable: unreadable.is_some(),
    })
}

pub fn update_notes<E, F>(
    store: &ArtifactStore,
    scope: &Scope,
    f: F,
) -> Result<Updated<ErNotes>, UpdateError<E>>
where
    F: FnOnce(Option<ErNotes>) -> Result<ErNotes, E>,
{
    let (value, unreadable) = store.update_durable(&key(scope)?, DEFAULT_LOCK_TIMEOUT, f)?;
    Ok(Updated {
        value,
        was_unreadable: unreadable.is_some(),
    })
}

pub fn update_github_comments<E, F>(
    store: &ArtifactStore,
    scope: &Scope,
    f: F,
) -> Result<Updated<ErGithubComments>, UpdateError<E>>
where
    F: FnOnce(Option<ErGithubComments>) -> Result<ErGithubComments, E>,
{
    let (value, unreadable) = store.update(&key(scope)?, DEFAULT_LOCK_TIMEOUT, f)?;
    Ok(Updated {
        value,
        was_unreadable: unreadable.is_some(),
    })
}

pub fn delete<T: Artifact<Slot = ()>>(
    store: &ArtifactStore,
    scope: &Scope,
) -> Result<(), StoreError> {
    store.delete(&key::<T>(scope)?)
}

pub fn path_of<T: Artifact<Slot = ()>>(
    store: &ArtifactStore,
    scope: &Scope,
) -> Result<PathBuf, StoreError> {
    Ok(store.path(&key::<T>(scope)?))
}

pub fn write_annotation(
    store: &ArtifactStore,
    input: &AnnotationInput<'_>,
) -> anyhow::Result<WrittenAnnotation> {
    let id = take_comment_id(
        input.client_id.clone(),
        match input.kind {
            CommentType::Question => "q-",
            CommentType::Note => "n-",
            CommentType::GitHubComment => "c-",
        },
    );
    let timestamp = er_core::clock::now_rfc3339();
    let side = input.side.unwrap_or("RIGHT").to_string();
    let author = input
        .attribution
        .author
        .clone()
        .unwrap_or_else(|| "You".to_string());
    let is_reply = input.reply_to.is_some();

    match input.kind {
        CommentType::Question | CommentType::Note => {
            if is_reply {
                bail!("question and note replies go through er-service's thread writer");
            }
            let (hunk_index, anchor) = resolve_anchor(input);
            let annotation = PrivateAnnotation {
                id: id.clone(),
                timestamp,
                file: input.file.to_string(),
                hunk_index,
                line_start: anchor.line_start,
                line_end: normalize_line_end(anchor.line_start, input.line_num_end),
                line_content: anchor.line_content,
                commit: input.commit.clone(),
                line_text: anchor.line_text,
                text: input.text.to_string(),
                resolved: false,
                resolved_at: None,
                resolved_by_commit: None,
                stale: false,
                context_before: anchor.context_before,
                context_after: anchor.context_after,
                old_line_start: anchor.old_line_start,
                side,
                hunk_header: anchor.hunk_header,
                anchor_status: "original".to_string(),
                relocated_at_hash: input.diff_hash.to_string(),
                in_reply_to: None,
                author,
                promoted_to: None,
                finding_ref: input.finding_ref.clone(),
                ai_action: input.attribution.ai_action.clone(),
                blob_id: input.document_anchor.as_ref().and(input.blob_id.clone()),
            };
            let scope = Scope::dir(input.er_dir)?;
            match input.kind {
                CommentType::Question => {
                    let path = path_of::<ErQuestions>(store, &scope)?;
                    let updated = update_questions(store, &scope, |current| {
                        let mut questions = current.unwrap_or_else(|| ErQuestions {
                            version: 1,
                            diff_hash: input.branch_diff_hash.to_string(),
                            questions: Vec::new(),
                        });
                        questions.diff_hash = input.branch_diff_hash.to_string();
                        questions.questions.push(annotation);
                        Ok::<_, std::convert::Infallible>(questions)
                    })
                    .map_err(|error| anyhow!("{error}"))?;
                    Ok(WrittenAnnotation {
                        id,
                        path,
                        was_unreadable: updated.was_unreadable,
                        is_reply,
                        payload: WrittenPayload::Questions(updated.value),
                    })
                }
                _ => {
                    let path = path_of::<ErNotes>(store, &scope)?;
                    let updated = update_notes(store, &scope, |current| {
                        let mut notes = current.unwrap_or_else(|| ErNotes {
                            version: 1,
                            diff_hash: input.branch_diff_hash.to_string(),
                            notes: Vec::new(),
                        });
                        notes.diff_hash = input.branch_diff_hash.to_string();
                        notes.notes.push(annotation);
                        Ok::<_, std::convert::Infallible>(notes)
                    })
                    .map_err(|error| anyhow!("{error}"))?;
                    Ok(WrittenAnnotation {
                        id,
                        path,
                        was_unreadable: updated.was_unreadable,
                        is_reply,
                        payload: WrittenPayload::Notes(updated.value),
                    })
                }
            }
        }
        CommentType::GitHubComment => {
            let anchor = line_anchor_at(
                input.file_data,
                input.hunk_idx,
                input.line_num,
                input.line_num_end,
                input.side,
            );
            let comment = GithubComment {
                votes_up: None,
                votes_down: None,
                viewer_vote: None,
                author_association: None,
                id: id.clone(),
                timestamp,
                file: input.file.to_string(),
                hunk_index: Some(input.hunk_idx),
                line_start: anchor.line_start,
                line_end: normalize_line_end(anchor.line_start, input.line_num_end),
                line_content: anchor.line_content,
                commit: if is_reply { None } else { input.commit.clone() },
                line_text: if is_reply {
                    Vec::new()
                } else {
                    anchor.line_text
                },
                comment: input.text.to_string(),
                in_reply_to: input.reply_to.clone(),
                resolved: false,
                source: "local".to_string(),
                github_id: None,
                author,
                outdated: false,
                stale: false,
                context_before: anchor.context_before,
                context_after: anchor.context_after,
                old_line_start: anchor.old_line_start,
                hunk_header: anchor.hunk_header,
                anchor_status: "original".to_string(),
                relocated_at_hash: input.diff_hash.to_string(),
                finding_ref: input.finding_ref.clone(),
                side,
            };
            let scope = Scope::dir(input.comments_dir)?;
            let path = path_of::<ErGithubComments>(store, &scope)?;
            let updated = update_github_comments(store, &scope, |current| {
                let mut gc = current.unwrap_or_else(|| ErGithubComments {
                    version: 1,
                    diff_hash: input.branch_diff_hash.to_string(),
                    github: None,
                    comments: Vec::new(),
                });
                gc.diff_hash = input.branch_diff_hash.to_string();
                gc.comments.push(comment);
                Ok::<_, std::convert::Infallible>(gc)
            })
            .map_err(|error| anyhow!("{error}"))?;
            Ok(WrittenAnnotation {
                id,
                path,
                was_unreadable: updated.was_unreadable,
                is_reply,
                payload: WrittenPayload::Comments(updated.value),
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ArtifactStore, Loaded, StoreError};
    use er_core::annotations::{GithubComment, PrivateAnnotation};
    use tempfile::TempDir;

    fn annotation(id: &str) -> PrivateAnnotation {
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

    fn github_comment(id: &str) -> GithubComment {
        GithubComment {
            votes_up: None,
            votes_down: None,
            viewer_vote: None,
            author_association: None,
            id: id.to_string(),
            timestamp: String::new(),
            file: "a.rs".to_string(),
            hunk_index: Some(0),
            line_start: Some(4),
            line_end: None,
            line_content: String::new(),
            commit: None,
            line_text: Vec::new(),
            comment: "text".to_string(),
            in_reply_to: None,
            resolved: false,
            source: "github".to_string(),
            github_id: Some(1),
            author: "You".to_string(),
            outdated: false,
            stale: false,
            context_before: Vec::new(),
            context_after: Vec::new(),
            old_line_start: None,
            hunk_header: String::new(),
            anchor_status: "original".to_string(),
            relocated_at_hash: String::new(),
            finding_ref: None,
            side: "RIGHT".to_string(),
        }
    }

    fn questions() -> ErQuestions {
        ErQuestions {
            version: 1,
            diff_hash: "hash".to_string(),
            questions: vec![annotation("q-1")],
        }
    }

    fn notes() -> ErNotes {
        ErNotes {
            version: 1,
            diff_hash: "hash".to_string(),
            notes: vec![annotation("n-1")],
        }
    }

    fn github_comments() -> ErGithubComments {
        ErGithubComments {
            version: 1,
            diff_hash: "hash".to_string(),
            github: None,
            comments: vec![github_comment("gh-1")],
        }
    }

    fn store_and_scope(tmp: &TempDir) -> (ArtifactStore, Scope) {
        (
            ArtifactStore::new(tmp.path()),
            Scope::dir(tmp.path()).unwrap(),
        )
    }

    #[test]
    fn questions_are_stored_in_an_envelope() {
        let tmp = TempDir::new().unwrap();
        let (store, scope) = store_and_scope(&tmp);
        let payload = questions();
        update_questions(&store, &scope, |_| {
            Ok::<_, std::convert::Infallible>(payload.clone())
        })
        .unwrap();
        let path = path_of::<ErQuestions>(&store, &scope).unwrap();
        let raw: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        assert_eq!(raw["kind"], "questions");
        assert_eq!(raw["version"], ErQuestions::VERSION);
        assert_eq!(raw["payload"], serde_json::to_value(&payload).unwrap());
    }

    #[test]
    fn notes_are_stored_in_an_envelope() {
        let tmp = TempDir::new().unwrap();
        let (store, scope) = store_and_scope(&tmp);
        let payload = notes();
        update_notes(&store, &scope, |_| {
            Ok::<_, std::convert::Infallible>(payload.clone())
        })
        .unwrap();
        let path = path_of::<ErNotes>(&store, &scope).unwrap();
        let raw: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        assert_eq!(raw["kind"], "notes");
        assert_eq!(raw["version"], ErNotes::VERSION);
        assert_eq!(raw["payload"], serde_json::to_value(&payload).unwrap());
    }

    #[test]
    fn github_comments_are_stored_in_an_envelope() {
        let tmp = TempDir::new().unwrap();
        let (store, scope) = store_and_scope(&tmp);
        let payload = github_comments();
        update_github_comments(&store, &scope, |_| {
            Ok::<_, std::convert::Infallible>(payload.clone())
        })
        .unwrap();
        let path = path_of::<ErGithubComments>(&store, &scope).unwrap();
        let raw: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        assert_eq!(raw["kind"], "github-comments");
        assert_eq!(raw["version"], ErGithubComments::VERSION);
        assert_eq!(raw["payload"], serde_json::to_value(&payload).unwrap());
    }

    #[test]
    fn a_bare_file_an_agent_wrote_is_unreadable() {
        let tmp = TempDir::new().unwrap();
        let (store, scope) = store_and_scope(&tmp);
        let path = path_of::<ErQuestions>(&store, &scope).unwrap();
        std::fs::write(
            path,
            r#"{"diff_hash":"hash","version":1,"questions":[{"id":"q-1","file":"a.rs","text":"text","extra":true}]}"#,
        )
        .unwrap();
        match load_questions(&store, &scope).unwrap() {
            Loaded::Unreadable(crate::Unreadable::Malformed(reason)) => {
                assert!(reason.contains("missing envelope"), "{reason}");
            }
            other => panic!("expected a missing-envelope error, got {other:?}"),
        }
    }

    #[test]
    fn an_update_over_a_bare_file_writes_an_enveloped_file_with_only_the_new_content() {
        let tmp = TempDir::new().unwrap();
        let (store, scope) = store_and_scope(&tmp);
        let path = path_of::<ErQuestions>(&store, &scope).unwrap();
        std::fs::write(
            &path,
            r#"{"diff_hash":"old","version":1,"questions":[{"id":"old","file":"a.rs","text":"old"}]}"#,
        )
        .unwrap();
        let updated = update_questions(&store, &scope, |current| {
            assert!(current.is_none(), "a bare file is not a merge base");
            Ok::<_, std::convert::Infallible>(questions())
        })
        .unwrap();
        assert!(updated.was_unreadable);
        let raw: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        assert_eq!(raw["kind"], "questions");
        assert_eq!(
            raw["payload"]["questions"],
            serde_json::to_value(&questions().questions).unwrap()
        );
    }

    #[test]
    fn a_newer_questions_file_is_not_overwritten() {
        let tmp = TempDir::new().unwrap();
        let (store, scope) = store_and_scope(&tmp);
        let path = path_of::<ErQuestions>(&store, &scope).unwrap();
        let newer = r#"{"kind":"questions","version":99,"diff_hash":null,"producer":"host","written_at":"2026-11-13T00:00:00Z","payload":{"version":1,"diff_hash":"hash","questions":[]}}"#;
        std::fs::write(&path, newer).unwrap();
        let error = update_questions(
            &store,
            &scope,
            |_| -> Result<ErQuestions, std::convert::Infallible> {
                panic!("the closure must not run for a newer file")
            },
        )
        .unwrap_err();
        assert!(matches!(
            &error,
            UpdateError::Store(StoreError::NewerVersion { found: 99, .. })
        ));
        let message = error.to_string();
        assert!(message.contains("questions.json"), "{message}");
        assert!(message.contains("99"), "{message}");
        assert_eq!(std::fs::read_to_string(path).unwrap(), newer);
    }

    #[test]
    fn update_reports_an_unreadable_file() {
        let tmp = TempDir::new().unwrap();
        let (store, scope) = store_and_scope(&tmp);
        let path = path_of::<ErQuestions>(&store, &scope).unwrap();
        std::fs::write(path, "{ not json").unwrap();
        let payload = questions();
        let updated = update_questions(&store, &scope, |current| {
            assert!(current.is_none());
            Ok::<_, std::convert::Infallible>(payload)
        })
        .unwrap();
        assert!(updated.was_unreadable);
    }

    #[test]
    fn github_comments_live_in_the_pr_bucket() {
        let tmp = TempDir::new().unwrap();
        let pr_bucket = tmp.path().join("repos/r/prs/pr-7");
        let scope = Scope::dir(&pr_bucket).unwrap();
        let store = ArtifactStore::new(tmp.path());
        update_github_comments(&store, &scope, |_| {
            Ok::<_, std::convert::Infallible>(github_comments())
        })
        .unwrap();
        let path = path_of::<ErGithubComments>(&store, &scope).unwrap();
        assert!(path.ends_with("repos/r/prs/pr-7/github-comments.json"));
        assert!(matches!(
            load_github_comments(&store, &scope).unwrap(),
            Loaded::Found(_)
        ));
        assert!(matches!(
            load_notes(&store, &scope).unwrap(),
            Loaded::Absent
        ));
        assert!(matches!(
            load_questions(&store, &scope).unwrap(),
            Loaded::Absent
        ));
    }

    const RAW: &str = "\
diff --git a/src/a.rs b/src/a.rs
--- a/src/a.rs
+++ b/src/a.rs
@@ -1,3 +1,3 @@
 line one
-old line
+new line
 line three
";

    fn input<'a>(
        dir: &'a str,
        files: &'a [er_core::diff::DiffFile],
        kind: CommentType,
        client_id: Option<&str>,
    ) -> AnnotationInput<'a> {
        AnnotationInput {
            kind,
            file: "src/a.rs",
            hunk_idx: 0,
            line_num: Some(2),
            line_num_end: None,
            text: "a body",
            side: Some("RIGHT"),
            reply_to: None,
            finding_ref: None,
            client_id: client_id.map(str::to_string),
            attribution: er_core::annotations::ReplyAttribution::default(),
            branch_diff_hash: "branch-hash",
            diff_hash: "diff-hash",
            file_data: files.first(),
            document_anchor: None,
            parent_document_anchor: None,
            blob_id: None,
            commit: None,
            er_dir: dir,
            comments_dir: dir,
        }
    }

    #[test]
    fn a_question_or_note_reply_is_refused_and_writes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let dir_text = dir.path().to_string_lossy().into_owned();
        let store = ArtifactStore::new(dir.path());
        let files = er_core::diff::parse_diff(RAW);
        for kind in [CommentType::Question, CommentType::Note] {
            let mut reply = input(&dir_text, &files, kind, None);
            reply.reply_to = Some("q-root".to_string());
            let refused = write_annotation(&store, &reply).map(|written| written.id);
            assert!(refused.is_err(), "a reply was written: {refused:?}");
        }
        let scope = Scope::dir(&dir_text).unwrap();
        assert!(matches!(
            load_questions(&store, &scope).unwrap(),
            Loaded::Absent
        ));
        assert!(matches!(
            load_notes(&store, &scope).unwrap(),
            Loaded::Absent
        ));
    }

    #[test]
    fn a_client_id_survives_every_kind_of_write() {
        let dir = tempfile::tempdir().unwrap();
        let dir_text = dir.path().to_string_lossy().into_owned();
        let store = ArtifactStore::new(dir.path());
        let files = er_core::diff::parse_diff(RAW);
        let written = |kind, prefix| {
            let id = format!("{prefix}opt-1");
            let input = input(&dir_text, &files, kind, Some(id.as_str()));
            write_annotation(&store, &input).unwrap()
        };
        assert_eq!(written(CommentType::Question, "q-").id, "q-opt-1");
        assert_eq!(written(CommentType::Note, "n-").id, "n-opt-1");
        assert_eq!(written(CommentType::GitHubComment, "c-").id, "c-opt-1");

        let Loaded::Found(questions) =
            load_questions(&store, &Scope::dir(&dir_text).unwrap()).unwrap()
        else {
            panic!("questions were not written");
        };
        assert_eq!(questions.value.questions[0].id, "q-opt-1");
        assert_eq!(questions.value.questions[0].anchor_status, "original");
        assert_eq!(questions.value.questions[0].line_start, Some(2));
        assert_eq!(questions.value.questions[0].line_content, "new line");
    }

    #[test]
    fn a_mismatched_prefix_gets_a_fresh_id() {
        let dir = tempfile::tempdir().unwrap();
        let dir_text = dir.path().to_string_lossy().into_owned();
        let store = ArtifactStore::new(dir.path());
        let files = er_core::diff::parse_diff(RAW);
        let input = input(&dir_text, &files, CommentType::Question, Some("n-opt-9"));
        let written = write_annotation(&store, &input).unwrap();
        assert!(written.id.starts_with("q-"), "got {}", written.id);
        assert_ne!(written.id, "n-opt-9");
    }

    #[test]
    fn a_comment_keeps_its_code_at_the_time_and_a_reply_does_not() {
        let dir = tempfile::tempdir().unwrap();
        let dir_text = dir.path().to_string_lossy().into_owned();
        let store = ArtifactStore::new(dir.path());
        let files = er_core::diff::parse_diff(RAW);
        let mut top = input(&dir_text, &files, CommentType::GitHubComment, Some("c-top"));
        top.commit = Some("head-sha".to_string());
        top.line_num = Some(2);
        top.line_num_end = Some(3);
        write_annotation(&store, &top).unwrap();
        let mut reply = input(
            &dir_text,
            &files,
            CommentType::GitHubComment,
            Some("c-reply"),
        );
        reply.commit = Some("head-sha".to_string());
        reply.line_num = Some(2);
        reply.line_num_end = Some(3);
        reply.reply_to = Some("c-top".to_string());
        write_annotation(&store, &reply).unwrap();

        let Loaded::Found(stored) =
            load_github_comments(&store, &Scope::dir(&dir_text).unwrap()).unwrap()
        else {
            panic!("comments were not written");
        };
        let top = stored
            .value
            .comments
            .iter()
            .find(|c| c.id == "c-top")
            .unwrap();
        assert_eq!(top.commit.as_deref(), Some("head-sha"));
        assert_eq!(
            top.line_text,
            vec!["new line".to_string(), "line three".to_string()]
        );
        let reply = stored
            .value
            .comments
            .iter()
            .find(|c| c.id == "c-reply")
            .unwrap();
        assert_eq!(reply.commit, None);
        assert!(reply.line_text.is_empty());
    }

    #[test]
    fn the_target_names_the_file_not_the_selection() {
        let dir = tempfile::tempdir().unwrap();
        let dir_text = dir.path().to_string_lossy().into_owned();
        let store = ArtifactStore::new(dir.path());
        let files = er_core::diff::parse_diff(RAW);
        let mut input = input(&dir_text, &files, CommentType::Note, None);
        input.file = "src/a.rs";
        let written = write_annotation(&store, &input).unwrap();
        let Loaded::Found(notes) = load_notes(&store, &Scope::dir(&dir_text).unwrap()).unwrap()
        else {
            panic!("notes were not written");
        };
        assert_eq!(notes.value.notes[0].id, written.id);
        assert_eq!(notes.value.notes[0].file, "src/a.rs");
        assert_eq!(notes.value.notes[0].line_content, "new line");
    }
}
