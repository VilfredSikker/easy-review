//! The review submission (P68.2, D3) against a scripted GitHub: the
//! composer's review kind, the review hub's read, remove, refresh and
//! submit, and the review draft in the session file.

use er_service::test_support::{er_github, er_store};
use std::sync::Arc;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use er_github::{FakeGitHub, GhError, PendingReview, PendingReviewComment};
use er_service::{Command, NO_REVIEWED_HEAD, OWN_PR_APPROVAL_REFUSED};

use super::github_tests::{
    calls, git_hub_row, notice, on_pr_7, overview, pr_tab, pr_tab_showing, reviewed_head_of,
    settle_replies, state, type_text, working,
};
use super::review_hub::ReviewHub;
use super::shell::Shell;
use super::startup::After;
use super::tests::{fixture, key, rows, settle_within, shell_frame, WAIT};
use super::tui_view::{Ask, Mode, Overlay, TabViewState};
use crate::ui::highlight::Highlighter;

const REVIEW_ROW: usize = 7;

const FIXTURE_HUNK: &str = "diff --git a/src/f000.rs b/src/f000.rs\n--- a/src/f000.rs\n+++ b/src/f000.rs\n@@ -1,7 +1,7 @@\n let line_0 = 0;\n let line_1 = 1;\n let line_2 = 2;\n-let line_3 = 3;\n+let changed_3 = 3; // edited\n let line_4 = 4;\n let line_5 = 5;\n let line_6 = 6;\n";

fn comment(n: u64, line: u64) -> PendingReviewComment {
    PendingReviewComment {
        id: format!("PRRC_{n}"),
        database_id: Some(100 + n),
        path: "src/f000.rs".into(),
        line: Some(line),
        start_line: None,
        side: "RIGHT".into(),
        body: format!("Point {n}"),
    }
}

fn draft(comments: Vec<PendingReviewComment>) -> PendingReview {
    PendingReview {
        review_id: Some(1),
        comments,
        ..PendingReview::default()
    }
}

fn two() -> FakeGitHub {
    on_pr_7()
        .with_pending_review(Ok(draft(vec![comment(1, 2), comment(2, 4)])))
        .with_pending_review_submit(Ok(2))
}

fn hub(shell: &Shell) -> &ReviewHub {
    let hub = shell.view().review.as_ref();
    hub.unwrap_or_else(|| panic!("the review hub is closed"))
}

fn labels(shell: &Shell) -> Vec<String> {
    hub(shell)
        .rows
        .iter()
        .map(|row| row.label.clone())
        .collect()
}

fn open(shell: &mut Shell) {
    git_hub_row(shell, REVIEW_ROW);
    assert!(matches!(shell.view().overlay, Some(Overlay::Review)));
    settle_replies(shell);
    assert!(hub(shell).loaded(), "the read never landed");
}

fn to_row(shell: &mut Shell, label: &str) {
    for _ in 0..10 {
        shell.handle_key(key(KeyCode::Up));
    }
    for _ in 0..10 {
        let hub = hub(shell);
        if hub.rows[hub.selected].label.starts_with(label) {
            return;
        }
        shell.handle_key(key(KeyCode::Down));
    }
    panic!("no row {label}: {:?}", labels(shell));
}

fn pin_head(github: &FakeGitHub, shell: &Shell) {
    github.script_pr_head_oid(Ok(reviewed_head_of(shell)));
}

fn pin_to_checkout(github: &FakeGitHub, repo: &tempfile::TempDir) {
    github.script_pr_head_oid(Ok(super::github_tests::head_of(repo.path())));
}

fn submits(github: &FakeGitHub) -> Vec<String> {
    calls(github, "pending_review_submit")
}

#[test]
fn a_draft_review_is_submitted_with_its_decision() {
    let storage = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    er_store::root::with_process_test_storage_root(storage.path(), || {
        let (_dirs, mut shell, github) = pr_tab(two(), storage.path());
        pin_head(&github, &shell);
        open(&mut shell);
        let listed = labels(&shell);
        assert_eq!(listed[0], "Pending review: 2 comments");
        assert_eq!(listed[1..3], ["src/f000.rs:2", "src/f000.rs:4"]);
        to_row(&mut shell, "Decision");
        shell.handle_key(key(KeyCode::Enter));
        to_row(&mut shell, "Submit review");
        shell.handle_key(key(KeyCode::Enter));
        shell.handle_key(key(KeyCode::Enter));
        settle_replies(&mut shell);
        let sent = submits(&github);
        assert_eq!(sent.len(), 1, "{:?}", github.calls());
        assert!(sent[0].contains("event=\"APPROVE\""), "{sent:?}");
        assert!(calls(&github, "submit_review").is_empty());
        let read = github
            .calls()
            .iter()
            .position(|c| c.starts_with("pending_review("));
        let submit = github
            .calls()
            .iter()
            .position(|c| c.starts_with("pending_review_submit("));
        assert!(read < submit, "{:?}", github.calls());
        assert!(shell.view().review.is_none() && shell.view().overlay.is_none());
        assert_eq!(notice(&shell), "Review submitted");
    });
}

#[test]
fn request_changes_goes_with_its_summary() {
    let storage = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    er_store::root::with_process_test_storage_root(storage.path(), || {
        let (_dirs, mut shell, github) = pr_tab(two(), storage.path());
        pin_head(&github, &shell);
        let mut hl = Highlighter::new();
        open(&mut shell);
        to_row(&mut shell, "Decision");
        shell.handle_key(key(KeyCode::Enter));
        shell.handle_key(key(KeyCode::Enter));
        let frame = rows(&shell_frame(&mut shell, &mut hl)).join("\n");
        assert!(frame.contains("Decision: Request changes"), "{frame}");
        to_row(&mut shell, "Summary");
        shell.handle_key(key(KeyCode::Enter));
        assert_eq!(shell.view().input_mode, Mode::ReviewSummary);
        type_text(&mut shell, "Fix it");
        let frame = rows(&shell_frame(&mut shell, &mut hl)).join("\n");
        assert!(frame.contains(" summary  Fix it"), "{frame}");
        shell.handle_key(key(KeyCode::Enter));
        assert!(matches!(shell.view().overlay, Some(Overlay::Review)));
        to_row(&mut shell, "Submit review");
        shell.handle_key(key(KeyCode::Enter));
        settle_replies(&mut shell);
        let sent = submits(&github);
        assert_eq!(sent.len(), 1, "{:?}", github.calls());
        assert!(
            sent[0].contains("event=\"REQUEST_CHANGES\", body=\"Fix it\""),
            "{sent:?}"
        );
    });
}

#[test]
fn a_working_tab_cannot_submit_a_review() {
    let repo = fixture(1);
    let storage = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let github = Arc::new(two());
    pin_to_checkout(&github, &repo);
    er_store::root::with_process_test_storage_root(storage.path(), || {
        let mut shell = working(&repo, &github, storage.path());
        open(&mut shell);
        to_row(&mut shell, "Decision");
        shell.handle_key(key(KeyCode::Enter));
        to_row(&mut shell, "Submit review");
        shell.handle_key(key(KeyCode::Enter));
        shell.handle_key(key(KeyCode::Enter));
        settle_replies(&mut shell);
        assert_eq!(notice(&shell), NO_REVIEWED_HEAD);
        assert!(submits(&github).is_empty(), "{:?}", github.calls());
        assert!(matches!(shell.view().overlay, Some(Overlay::Review)));
    });
}

#[test]
fn a_remove_names_the_comment_by_its_node_id() {
    let repo = fixture(1);
    let storage = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let github = Arc::new(two().with_pending_review_remove_comment(Ok(())));
    er_store::root::with_process_test_storage_root(storage.path(), || {
        let mut shell = working(&repo, &github, storage.path());
        open(&mut shell);
        to_row(&mut shell, "src/f000.rs:4");
        shell.handle_key(key(KeyCode::Enter));
        let asked = Mode::Confirm(Ask::RemoveReviewComment);
        assert_eq!(shell.view().input_mode, asked);
        github.set_pending_review(Ok(draft(vec![comment(1, 2)])));
        shell.handle_key(key(KeyCode::Char('y')));
        settle_replies(&mut shell);
        let removed = calls(&github, "pending_review_remove_comment");
        assert_eq!(
            removed,
            ["pending_review_remove_comment(comment_node_id=\"PRRC_2\")"]
        );
        assert_eq!(
            labels(&shell)[..2],
            ["Pending review: 1 comments", "src/f000.rs:2"]
        );
        assert!(matches!(shell.view().overlay, Some(Overlay::Review)));
    });
}

#[test]
fn the_hub_reads_again_when_the_review_changes() {
    let repo = fixture(1);
    let storage = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let github = Arc::new(two().with_pending_review_remove_comment(Ok(())));
    er_store::root::with_process_test_storage_root(storage.path(), || {
        let mut shell = working(&repo, &github, storage.path());
        open(&mut shell);
        github.set_pending_review(Ok(draft(vec![comment(1, 2)])));
        let content = shell.active_content().unwrap_or_else(|| panic!("gone"));
        let remove = Command::RemovePendingReviewComment {
            context: content.context.clone(),
            comment_node_id: "PRRC_2".into(),
        };
        let workspace = content.context.workspace_key();
        let replies = shell.host().post(&workspace, remove);
        let reply = replies.recv_timeout(WAIT);
        assert!(matches!(reply, Ok(Ok(_))), "{reply:?}");
        let one = |shell: &Shell| labels(shell)[0] == "Pending review: 1 comments";
        assert!(settle_within(&mut shell, WAIT, one), "{:?}", labels(&shell));
    });
}

#[test]
fn a_refused_submit_keeps_the_hub() {
    let repo = fixture(1);
    let storage = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let github = Arc::new(
        two()
            .with_viewer_login(Ok("me".into()))
            .with_overview_no_checks(Ok(Some(overview("me")))),
    );
    er_store::root::with_process_test_storage_root(storage.path(), || {
        let mut shell = working(&repo, &github, storage.path());
        open(&mut shell);
        to_row(&mut shell, "Summary");
        shell.handle_key(key(KeyCode::Enter));
        type_text(&mut shell, "LGTM");
        shell.handle_key(key(KeyCode::Enter));
        to_row(&mut shell, "Decision");
        shell.handle_key(key(KeyCode::Enter));
        to_row(&mut shell, "Submit review");
        shell.handle_key(key(KeyCode::Enter));
        settle_replies(&mut shell);
        assert_eq!(notice(&shell), OWN_PR_APPROVAL_REFUSED);
        assert_eq!(shell.settings().times_shown(OWN_PR_APPROVAL_REFUSED), 1);
        assert!(submits(&github).is_empty());
        assert!(matches!(shell.view().overlay, Some(Overlay::Review)));
        assert_eq!(hub(&shell).summary, "LGTM");
    });
}

fn ctrl(c: char) -> KeyEvent {
    KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL)
}

#[test]
fn the_review_kind_adds_to_the_pending_review() {
    let storage = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    er_store::root::with_process_test_storage_root(storage.path(), || {
        // Four rows down is the deleted line 4, five the line added in its
        // place; a draft restored with a range ends on line 5.
        let cases = [
            (4, "LEFT", None, false),
            (5, "RIGHT", None, false),
            (5, "RIGHT", Some(5), false),
            (4, "LEFT", None, true),
        ];
        for (downs, side, end, refused) in cases {
            let answer = if refused {
                Err(GhError::Network {
                    message: "connection reset".into(),
                })
            } else {
                Ok(())
            };
            let script = two().with_pending_review_add_comment(answer);
            let (_dirs, mut shell, github) = pr_tab_showing(script, storage.path(), FIXTURE_HUNK);
            pin_head(&github, &shell);
            for _ in 0..downs {
                shell.handle_key(key(KeyCode::Down));
            }
            shell.handle_key(key(KeyCode::Char('c')));
            shell.handle_key(ctrl('t'));
            assert!(
                state(&shell).draft.review,
                "Ctrl+T did not reach the review kind"
            );
            let tab = shell.host().registry().tabs_view().active;
            let tab = tab.unwrap_or_else(|| panic!("no active tab"));
            if let Some(state) = shell.view_mut().tab_mut_if_open(tab) {
                state.draft.line_end = end;
            }
            type_text(&mut shell, "Join the review");
            shell.handle_key(key(KeyCode::Enter));
            settle_replies(&mut shell);
            let added = calls(&github, "pending_review_add_comment");
            assert_eq!(added.len(), 1, "{:?}", github.calls());
            let lines = match end {
                Some(end) => format!("line: {end}, start_line: Some(4)"),
                None => "line: 4, start_line: None".to_string(),
            };
            let entry = format!(
                "file: \"src/f000.rs\", {lines}, body: \"Join the review\", side: \"{side}\""
            );
            assert!(added[0].contains(&entry), "{added:?}");
            assert!(calls(&github, "post_line_comment").is_empty());
            let text = state(&shell).draft.textarea.lines().join("\n");
            if refused {
                assert_eq!(text, "Join the review");
                assert_eq!(shell.view().input_mode, Mode::Comment);
            } else {
                assert_eq!(text, "");
                assert_eq!(notice(&shell), "Comment added to your pending review");
            }
        }
    });
}

#[test]
fn a_working_tab_cannot_add_to_the_pending_review() {
    let repo = fixture(1);
    let storage = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let github = Arc::new(two().with_pending_review_add_comment(Ok(())));
    pin_to_checkout(&github, &repo);
    er_store::root::with_process_test_storage_root(storage.path(), || {
        let mut shell = working(&repo, &github, storage.path());
        for _ in 0..4 {
            shell.handle_key(key(KeyCode::Down));
        }
        shell.handle_key(key(KeyCode::Char('c')));
        shell.handle_key(ctrl('t'));
        assert!(
            state(&shell).draft.review,
            "Ctrl+T did not reach the review kind"
        );
        type_text(&mut shell, "Join the review");
        shell.handle_key(key(KeyCode::Enter));
        settle_replies(&mut shell);
        assert_eq!(notice(&shell), NO_REVIEWED_HEAD);
        let added = calls(&github, "pending_review_add_comment");
        assert!(added.is_empty(), "{:?}", github.calls());
        let text = state(&shell).draft.textarea.lines().join("\n");
        assert_eq!(text, "Join the review");
        assert_eq!(shell.view().input_mode, Mode::Comment);
    });
}

#[test]
fn a_review_draft_survives_the_session() {
    let repo = fixture(1);
    let storage = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let github = Arc::new(two());
    er_store::root::with_process_test_storage_root(storage.path(), || {
        let mut shell = working(&repo, &github, storage.path());
        for _ in 0..4 {
            shell.handle_key(key(KeyCode::Down));
        }
        shell.handle_key(key(KeyCode::Char('c')));
        shell.handle_key(ctrl('t'));
        type_text(&mut shell, "Later");
        let content = shell.active_content().unwrap_or_else(|| panic!("gone"));
        let saved = super::session::capture(&content, state(&shell));
        assert_eq!(saved.comment_draft_type, "review");
        let mut restored = TabViewState::default();
        super::session::restore(&mut restored, saved, &content);
        assert!(restored.draft.review);
        assert_eq!(restored.draft.textarea.lines(), ["Later"]);
    });
}

#[test]
fn a_lost_submit_answers_as_a_refusal() {
    let storage = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    er_store::root::with_process_test_storage_root(storage.path(), || {
        let (_dirs, mut shell, github) = pr_tab(two(), storage.path());
        pin_head(&github, &shell);
        open(&mut shell);
        let (tab, workspace) = (hub(&shell).key, hub(&shell).workspace.clone());
        shell.lose_write(tab, workspace, After::ReviewSubmit);
        settle_replies(&mut shell);
        assert!(
            notice(&shell).contains("stopped before it answered"),
            "{}",
            notice(&shell)
        );
        assert!(matches!(shell.view().overlay, Some(Overlay::Review)));
        to_row(&mut shell, "Submit review");
        shell.handle_key(key(KeyCode::Enter));
        settle_replies(&mut shell);
        assert_eq!(submits(&github).len(), 1, "{:?}", github.calls());
    });
}
