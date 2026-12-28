use std::sync::Arc;

use crate::github_posts::post::PENDING_REVIEW_BLOCKS_COMMENT;
use er_github::{CreatedComment, FakeGitHub, GhError, PendingReview};

use super::github_sync::{
    acme_7, actor, calls_named, line_two, overview, pending, pr_tab, RAW, WAIT,
};
use crate::error::WorkspaceError;
use crate::protocol::{Command, Event, Reply, ReviewEvent};
use crate::OWN_PR_APPROVAL_REFUSED;

fn created(id: u64) -> CreatedComment {
    CreatedComment {
        id,
        created_at: "2026-01-01T00:00:00Z".to_string(),
        author: "you".to_string(),
    }
}

fn decision_at(event: ReviewEvent, expected_head: &str) -> Command {
    Command::SubmitGithubPrDecision {
        context: pr_tab("/unused"),
        event,
        summary: " fine ".to_string(),
        expected_head: expected_head.to_string(),
    }
}

fn decision(event: ReviewEvent) -> Command {
    decision_at(event, "abc123")
}

#[test]
fn the_pr_level_posts_round_trip() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let bucket = dir.path().join("bucket");
    std::fs::create_dir_all(&bucket)?;
    let bucket = bucket.to_string_lossy().into_owned();
    let github = Arc::new(
        FakeGitHub::default()
            .with_pr_diff_remote(Ok(RAW.to_string()))
            .with_post_general(Ok(created(501)))
            .with_pending_review(Ok(PendingReview::default()))
            .with_pr_head_oid(Ok("abc123".to_string()))
            .with_post_line_comment(Ok(created(502)))
            .with_submit_review_remote(Ok(())),
    );
    er_store::root::with_process_test_storage_root(dir.path(), || -> anyhow::Result<()> {
        let handle = actor(&github);
        let events = handle.subscribe();
        let posted = Reply::CommentPosted { pr: acme_7() };
        let general = Command::PostGithubPrComment {
            context: pr_tab(&bucket),
            body: "ship it".to_string(),
            client_id: None,
        };
        assert_eq!(handle.send_and_wait_with(general, WAIT)?, posted);
        let line = Command::PostGithubLineComment {
            context: pr_tab(&bucket),
            target: line_two(),
            body: "here".to_string(),
            client_id: None,
        };
        assert_eq!(handle.send_and_wait_with(line, WAIT)?, posted);
        assert_eq!(
            handle.send_and_wait_with(decision(ReviewEvent::Comment), WAIT)?,
            Reply::ReviewSubmitted { pr: acme_7() }
        );

        let (general, check, line, submit, drop) = (
            "post_general",
            "pending_review",
            "post_line_comment",
            "submit_review_remote",
            "invalidate_comments",
        );
        let order = calls_named(&github, &[general, check, line, submit, drop]);
        assert_eq!(order, [general, drop, check, line, drop, submit, drop]);
        let announced = events
            .try_iter()
            .filter(|event| matches!(event, Event::CommentPosted { .. }))
            .count();
        assert_eq!(announced, 3);

        let store = er_store::layout::store();
        let scope = er_store::Scope::dir(&bucket)?;
        let er_store::Loaded::Found(stored) =
            er_store::kinds::annotation_store::load_github_comments(&store, &scope)?
        else {
            anyhow::bail!("the line comment was not recorded");
        };
        let ids: Vec<&str> = stored
            .value
            .comments
            .iter()
            .map(|c| c.id.as_str())
            .collect();
        assert_eq!(ids, ["gh-502"]);
        assert_eq!(stored.value.comments[0].line_content, "b-new");
        Ok(())
    })
}

#[test]
fn a_line_comment_is_refused_while_a_review_is_pending() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let github = Arc::new(
        FakeGitHub::default()
            .with_pr_diff_remote(Ok(RAW.to_string()))
            .with_pending_review(Ok(pending()))
            .with_pr_head_oid(Ok("abc123".to_string()))
            .with_post_line_comment(Ok(created(503))),
    );
    er_store::root::with_process_test_storage_root(dir.path(), || -> anyhow::Result<()> {
        let handle = actor(&github);
        let line = Command::PostGithubLineComment {
            context: pr_tab(&dir.path().to_string_lossy()),
            target: line_two(),
            body: "here".to_string(),
            client_id: None,
        };
        let reply = handle.send_and_wait_with(line, WAIT);
        let refused = reply
            .as_ref()
            .is_err_and(|error| error.to_string().contains(PENDING_REVIEW_BLOCKS_COMMENT));
        assert!(refused, "the line comment was not refused: {reply:?}");
        assert!(
            calls_named(&github, &["post_line_comment"]).is_empty(),
            "the refused comment was posted: {:?}",
            github.calls()
        );
        Ok(())
    })
}

#[test]
fn a_line_comment_resent_after_an_unknown_outcome_reconciles_instead_of_posting_again(
) -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let github = Arc::new(
        FakeGitHub::default()
            .with_pr_diff_remote(Ok(RAW.to_string()))
            .with_pending_review(Ok(PendingReview::default()))
            .with_pr_head_oid(Ok("abc123".to_string()))
            .with_post_line_comment(Err(GhError::Timeout)),
    );
    er_store::root::with_process_test_storage_root(dir.path(), || -> anyhow::Result<()> {
        let handle = actor(&github);
        let line = |client_id: &str| Command::PostGithubLineComment {
            context: pr_tab(&dir.path().to_string_lossy()),
            target: line_two(),
            body: "here".to_string(),
            client_id: Some(client_id.to_string()),
        };
        let first = handle.send_and_wait_with(line("line-1"), WAIT);
        assert!(first.is_err(), "{first:?}");
        assert_eq!(calls_named(&github, &["post_line_comment"]).len(), 1);

        let resent = handle.send_and_wait_with(line("line-1"), WAIT);
        assert!(resent.is_err(), "{resent:?}");
        assert_eq!(
            calls_named(&github, &["post_line_comment"]).len(),
            1,
            "the resend posted a second copy: {:?}",
            github.calls()
        );

        let other = handle.send_and_wait_with(line("line-2"), WAIT);
        assert!(other.is_err(), "{other:?}");
        assert_eq!(calls_named(&github, &["post_line_comment"]).len(), 2);
        Ok(())
    })
}

#[test]
fn approving_your_own_pr_decision_is_refused() {
    let github = Arc::new(
        FakeGitHub::default()
            .with_viewer_login(Ok("you".to_string()))
            .with_overview_remote(Ok(Some(overview("You"))))
            .with_submit_review_remote(Ok(())),
    );
    let reply = actor(&github).send_and_wait_with(decision(ReviewEvent::Approve), WAIT);
    let refused = WorkspaceError::Failed(OWN_PR_APPROVAL_REFUSED.to_string());
    assert_eq!(reply, Err(refused));
    assert!(calls_named(&github, &["submit_review_remote"]).is_empty());
}

#[test]
fn a_decision_is_posted_at_the_reviewed_commit() {
    let github = Arc::new(
        FakeGitHub::default()
            .with_pr_head_oid(Ok("abc123".to_string()))
            .with_submit_review_remote(Ok(())),
    );
    let reply = actor(&github).send_and_wait_with(decision(ReviewEvent::Comment), WAIT);
    assert_eq!(reply, Ok(Reply::ReviewSubmitted { pr: acme_7() }));
    let posted = calls_named(&github, &["submit_review_remote"]);
    assert_eq!(posted, ["submit_review_remote"]);
    let call = github
        .calls()
        .into_iter()
        .find(|call| call.starts_with("submit_review_remote("))
        .unwrap_or_default();
    assert!(call.contains("commit_id=\"abc123\""), "{call}");
}

#[test]
fn a_decision_posts_the_trimmed_reviewed_commit() {
    let github = Arc::new(
        FakeGitHub::default()
            .with_pr_head_oid(Ok("abc123".to_string()))
            .with_submit_review_remote(Ok(())),
    );
    let reply =
        actor(&github).send_and_wait_with(decision_at(ReviewEvent::Comment, " abc123\n"), WAIT);
    assert_eq!(reply, Ok(Reply::ReviewSubmitted { pr: acme_7() }));
    let call = github
        .calls()
        .into_iter()
        .find(|call| call.starts_with("submit_review_remote("))
        .unwrap_or_default();
    assert!(call.contains("commit_id=\"abc123\""), "{call}");
}

#[test]
fn a_decision_is_refused_once_the_pr_head_moved() {
    for event in [
        ReviewEvent::Approve,
        ReviewEvent::Comment,
        ReviewEvent::RequestChanges,
    ] {
        let github = Arc::new(
            FakeGitHub::default()
                .with_viewer_login(Ok("you".to_string()))
                .with_overview_remote(Ok(Some(overview("someone"))))
                .with_pr_head_oid(Ok("def4567890".to_string()))
                .with_submit_review_remote(Ok(())),
        );
        let reply = actor(&github).send_and_wait_with(decision(event), WAIT);
        let message = reply
            .err()
            .map(|error| error.to_string())
            .unwrap_or_default();
        assert!(
            message.contains("head moved from abc123 to def4567"),
            "{event:?}: {message}"
        );
        assert!(
            calls_named(&github, &["submit_review_remote"]).is_empty(),
            "{event:?}: a review was posted on a moved head: {:?}",
            github.calls()
        );
    }
}

#[test]
fn a_decision_with_no_reviewed_commit_is_refused() {
    let github = Arc::new(
        FakeGitHub::default()
            .with_pr_head_oid(Ok("abc123".to_string()))
            .with_submit_review_remote(Ok(())),
    );
    let reply = actor(&github).send_and_wait_with(decision_at(ReviewEvent::Comment, " "), WAIT);
    let refused = WorkspaceError::Failed(crate::NO_REVIEWED_HEAD.to_string());
    assert_eq!(reply, Err(refused));
    assert!(calls_named(&github, &["submit_review_remote"]).is_empty());
}

#[test]
fn a_decision_error_crosses_the_service_typed() {
    let refused = GhError::Unprocessable {
        message: "Validation Failed".to_string(),
    };
    let github = Arc::new(
        FakeGitHub::default()
            .with_pr_head_oid(Ok("abc123".to_string()))
            .with_submit_review_remote(Err(refused.clone())),
    );
    let reply = actor(&github).send_and_wait_with(decision(ReviewEvent::RequestChanges), WAIT);
    assert_eq!(reply, Err(WorkspaceError::Github(refused)));
}

fn posted_thread() -> anyhow::Result<(tempfile::TempDir, String)> {
    let dir = tempfile::tempdir()?;
    let bucket = dir.path().join("bucket");
    std::fs::create_dir_all(&bucket)?;
    let row = |id: &str, github_id: u64, parent: Option<&str>| {
        serde_json::json!({
            "id": id, "timestamp": "2026-01-01T00:00:00Z", "file": "src/b.rs",
            "hunk_index": 0, "line_start": 1, "line_content": "b-one",
            "comment": "posted", "author": "You", "source": "github",
            "github_id": github_id, "in_reply_to": parent, "side": "RIGHT"
        })
    };
    er_store::sidecar_fixtures::write_sidecar_json::<er_core::annotations::ErGithubComments>(
        &bucket,
        serde_json::json!({
            "version": 1, "diff_hash": "",
            "github": {"pr_number": 7, "owner": "acme", "repo": "widgets"},
            "comments": [
                row("gh-11", 11, None),
                row("gh-12", 12, Some("gh-11")),
                row("gh-13", 13, Some("gh-11"))
            ]
        }),
    );
    Ok((dir, bucket.to_string_lossy().into_owned()))
}

fn stored_ids(bucket: &str) -> anyhow::Result<Vec<String>> {
    let store = er_store::layout::store();
    let scope = er_store::Scope::dir(bucket)?;
    let er_store::Loaded::Found(stored) =
        er_store::kinds::annotation_store::load_github_comments(&store, &scope)?
    else {
        anyhow::bail!("the comments file is gone");
    };
    Ok(stored.value.comments.into_iter().map(|c| c.id).collect())
}

#[test]
fn a_posted_delete_removes_its_rows_only_once_github_has() -> anyhow::Result<()> {
    let no = || {
        Err(GhError::Forbidden {
            message: "not yours".to_string(),
        })
    };
    let cases = [
        (
            vec![no()],
            Some("Deleted 0 of 2 replies on GitHub; GitHub refused the next one"),
        ),
        (
            vec![Ok(()), no()],
            Some("Deleted 1 of 2 replies on GitHub; GitHub refused the next one"),
        ),
        (
            vec![Ok(()), Ok(()), no()],
            Some("Deleted 2 of 2 replies on GitHub; GitHub refused the comment itself"),
        ),
        (vec![Ok(()), Ok(()), Ok(())], None),
    ];
    for (answers, said) in cases {
        let (dir, bucket) = posted_thread()?;
        let tried = answers.len();
        let github = Arc::new(FakeGitHub::default().with_delete_comment_answers(answers));
        er_store::root::with_process_test_storage_root(dir.path(), || {
            let handle = actor(&github);
            let delete = Command::DeleteGithubComment {
                context: pr_tab(&bucket),
                id: "gh-11".to_string(),
            };
            let reply = handle.send_and_wait_with(delete, WAIT);
            let left = stored_ids(&bucket)?;
            let calls = github.calls();
            let deletes: Vec<&String> = calls
                .iter()
                .filter(|call| call.starts_with("delete_comment("))
                .collect();
            assert_eq!(deletes.len(), tried, "{calls:?}");
            assert!(
                deletes[0].contains("comment_id=12"),
                "the root went first: {deletes:?}"
            );
            let dropped = calls
                .iter()
                .any(|call| call.starts_with("invalidate_comments"));
            assert_eq!(dropped, tried > 1, "{calls:?}");
            match said {
                None => assert!(left.is_empty() && reply.is_ok(), "{left:?} {reply:?}"),
                Some(prefix) => {
                    assert_eq!(
                        left,
                        ["gh-11", "gh-12", "gh-13"],
                        "a refused delete lost rows"
                    );
                    let message = reply.err().map(|e| e.to_string()).unwrap_or_default();
                    assert!(message.starts_with(prefix), "{message}");
                    let next = if tried == 3 {
                        "retry"
                    } else {
                        "Delete that reply on GitHub"
                    };
                    assert!(message.contains(next), "{message}");
                }
            }
            Ok::<_, anyhow::Error>(())
        })?;
    }
    Ok(())
}

fn stored_text(bucket: &str, id: &str) -> anyhow::Result<String> {
    let store = er_store::layout::store();
    let scope = er_store::Scope::dir(bucket)?;
    let er_store::Loaded::Found(stored) =
        er_store::kinds::annotation_store::load_github_comments(&store, &scope)?
    else {
        anyhow::bail!("the comments file is gone");
    };
    let row = stored.value.comments.into_iter().find(|c| c.id == id);
    Ok(row.map(|row| row.comment).unwrap_or_default())
}

fn edits(github: &FakeGitHub) -> usize {
    let calls = github.calls();
    calls
        .iter()
        .filter(|call| call.starts_with("update_review_comment("))
        .count()
}

fn authored(bucket: &str, author: &str) {
    let dir = std::path::Path::new(bucket);
    let mut stored =
        er_store::sidecar_fixtures::read_sidecar::<er_core::annotations::ErGithubComments>(dir);
    stored.comments[1].author = author.to_string();
    let value = serde_json::to_value(&stored).unwrap_or_else(|e| panic!("{e}"));
    er_store::sidecar_fixtures::write_sidecar_json::<er_core::annotations::ErGithubComments>(
        dir, value,
    );
}

#[test]
fn a_posted_edit_writes_its_row_only_once_github_has() -> anyhow::Result<()> {
    let refused = GhError::Forbidden {
        message: "not yours".to_string(),
    };
    let cases = [
        ("You", Ok(()), None),
        ("You", Err(refused), Some("Failed to update comment: ")),
        ("reviewer", Ok(()), Some("Can only edit your own messages")),
        ("ai", Ok(()), Some("Cannot edit AI-generated text")),
    ];
    for (author, answer, said) in cases {
        let (dir, bucket) = posted_thread()?;
        let github = Arc::new(FakeGitHub::default().with_update_review_comment(answer));
        er_store::root::with_process_test_storage_root(dir.path(), || {
            authored(&bucket, author);
            let edit = Command::UpdateGithubComment {
                context: pr_tab(&bucket),
                id: "gh-12".to_string(),
                body: " edited ".to_string(),
            };
            let reply = actor(&github).send_and_wait_with(edit, WAIT);
            let calls = github.calls();
            let asked = author == "You";
            assert_eq!(edits(&github), usize::from(asked), "{author}: {calls:?}");
            if asked {
                let edit = calls
                    .iter()
                    .find(|c| c.starts_with("update_review_comment("));
                let edit = edit.map(String::as_str).unwrap_or_default();
                assert!(edit.contains("comment_id=12, body=\"edited\""), "{edit}");
            }
            let text = stored_text(&bucket, "gh-12")?;
            match said {
                None => {
                    assert!(reply.is_ok(), "{reply:?}");
                    assert_eq!(text, "edited");
                    let dropped = calls.iter().any(|c| c.starts_with("invalidate_comments"));
                    assert!(dropped, "the cached list keeps the old body: {calls:?}");
                }
                Some(prefix) => {
                    assert_eq!(text, "posted", "{author}: a refused edit changed the row");
                    let message = reply.err().map(|e| e.to_string()).unwrap_or_default();
                    assert!(message.starts_with(prefix), "{author}: {message}");
                }
            }
            Ok::<_, anyhow::Error>(())
        })?;
    }
    Ok(())
}

#[test]
fn an_edit_is_routed_by_its_id_and_the_stored_row() -> anyhow::Result<()> {
    let (dir, bucket) = posted_thread()?;
    let github = Arc::new(FakeGitHub::default().with_update_review_comment(Ok(())));
    for id in ["q-1", "n-1"] {
        let local = crate::edit_message(pr_tab(&bucket), id.into(), "x".into());
        assert!(matches!(local, Command::UpdateThreadMessage { .. }), "{id}");
    }
    er_store::root::with_process_test_storage_root(dir.path(), || {
        let path = std::path::Path::new(&bucket);
        let mut stored = er_store::sidecar_fixtures::read_sidecar::<
            er_core::annotations::ErGithubComments,
        >(path);
        let mut local = stored.comments[0].clone();
        (local.id, local.github_id) = ("c-9".to_string(), None);
        stored.comments.push(local);
        let value = serde_json::to_value(&stored)?;
        er_store::sidecar_fixtures::write_sidecar_json::<er_core::annotations::ErGithubComments>(
            path, value,
        );
        let edit = crate::edit_message(pr_tab(&bucket), "c-9".into(), "kept here".into());
        let reply = actor(&github).send_and_wait_with(edit, WAIT);
        assert!(reply.is_ok(), "{reply:?}");
        assert!(
            github.calls().is_empty(),
            "an unposted edit reached GitHub: {:?}",
            github.calls()
        );
        assert_eq!(stored_text(&bucket, "c-9")?, "kept here");

        let edit = crate::edit_message(pr_tab(&bucket), "gh-11".into(), "edited".into());
        let reply = actor(&github).send_and_wait_with(edit, WAIT);
        assert!(reply.is_ok(), "{reply:?}");
        assert_eq!(edits(&github), 1, "{:?}", github.calls());
        assert_eq!(stored_text(&bucket, "gh-11")?, "edited");
        Ok::<_, anyhow::Error>(())
    })?;
    Ok(())
}

#[test]
fn github_refusing_an_own_pr_approval_reads_as_the_plain_refusal() {
    let refused = WorkspaceError::Github(GhError::Unprocessable {
        message: "Unprocessable Entity (HTTP 422): Review Can not approve your own pull request"
            .to_string(),
    });
    assert_eq!(
        crate::review_write_message(refused),
        OWN_PR_APPROVAL_REFUSED
    );
    let stale = WorkspaceError::Github(GhError::Unprocessable {
        message: "Unprocessable Entity (HTTP 422): Line could not be resolved".to_string(),
    });
    assert!(crate::review_write_message(stale).contains("Likely causes:"));
}
