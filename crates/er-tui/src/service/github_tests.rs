use er_service::test_support::{er_core, er_github, er_store};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crossterm::event::{KeyCode, KeyEvent};
use er_core::annotations::ErGithubComments;
use er_github::ports::Ports;
use er_github::{BranchPrProbe, CreatedComment, FakeGitHub, GhError, PrLookup, PrOverviewData};
use er_service::front_end::TabKey;
use er_service::github_posts::post::{NO_PR_FOR_COMMENT, RETRY_TOO_EARLY};
use er_service::{EARLIER_VERSION_POSTED, OWN_PR_APPROVAL_REFUSED};
use er_store::sidecar_fixtures::{read_sidecar, write_sidecar_json};

use super::parity::assert_frame;
use super::parity::assert_json;
use super::shell::Shell;
use super::startup::Args;
use super::tests::{
    fixture, git, key, loaded, path_of, plan, plan_on, service_sources, settle, settle_within,
    shell_frame, shell_on, without_review_row, WAIT,
};
use super::tui_view::{Ask, Mode, PrKnown, TabViewState};
use crate::ui::highlight::Highlighter;

pub(super) fn on_pr_7() -> FakeGitHub {
    FakeGitHub::default()
        .with_lookup_pr_for_current_branch(Ok(PrLookup::Present {
            owner: "acme".into(),
            repo: "widgets".into(),
            number: 7,
        }))
        .with_pr_head_oid(Ok("abc123".into()))
}

fn created(id: u64) -> CreatedComment {
    CreatedComment {
        id,
        created_at: "2026-01-01T00:00:00Z".into(),
        author: "you".into(),
    }
}

fn unknown_outcome() -> GhError {
    GhError::Network {
        message: "connection reset".into(),
    }
}

pub(super) fn ports(github: &Arc<FakeGitHub>) -> Ports {
    let github: Arc<dyn er_github::GitHub> = github.clone();
    Ports {
        git: Ports::cli().git,
        github,
    }
}

pub(super) fn working(repo: &tempfile::TempDir, github: &Arc<FakeGitHub>, config: &Path) -> Shell {
    let args = Args {
        paths: vec![path_of(repo)],
        ..Args::default()
    };
    let mut shell = shell_on(ports(github), &plan(&args), config);
    settle(&mut shell, loaded);
    shell
}

fn active_key(shell: &Shell) -> TabKey {
    let tabs = shell.host().registry().tabs_view();
    tabs.active.unwrap_or_else(|| panic!("no active tab"))
}

pub(super) fn state(shell: &Shell) -> &TabViewState {
    let key = active_key(shell);
    shell
        .view()
        .tab(key)
        .unwrap_or_else(|| panic!("no view state"))
}

fn known(shell: &Shell) -> PrKnown {
    let content = shell
        .active_content()
        .unwrap_or_else(|| panic!("no content"));
    shell.view().pr_known(active_key(shell), &content)
}

pub(super) fn notice(shell: &Shell) -> String {
    shell.view().notification.clone().unwrap_or_default()
}

pub(super) fn settle_replies(shell: &mut Shell) {
    settle(shell, |shell| shell.in_flight() == 0);
}

pub(super) fn type_text(shell: &mut Shell, text: &str) {
    for c in text.chars() {
        shell.handle_key(key(KeyCode::Char(c)));
    }
}

pub(super) fn calls(github: &FakeGitHub, name: &str) -> Vec<String> {
    let prefix = format!("{name}(");
    github
        .calls()
        .into_iter()
        .filter(|call| call.starts_with(&prefix))
        .collect()
}

pub(super) fn git_hub_row(shell: &mut Shell, row: usize) {
    shell.handle_key(key(KeyCode::Char('g')));
    for _ in 0..row {
        shell.handle_key(key(KeyCode::Down));
    }
    shell.handle_key(key(KeyCode::Enter));
}

const PULL_ROW: usize = 4;
const COMMENT_ROW: usize = 5;
const APPROVE_ROW: usize = 6;

#[test]
fn a_pull_reads_github_and_moves_the_ai_section() {
    let repo = fixture(1);
    let storage = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let listed: er_github::GitHubComment = serde_json::from_value(serde_json::json!({
        "id": 42, "body": "from github", "path": "src/f000.rs", "line": 4,
        "original_line": 4, "side": "RIGHT", "user": { "login": "reviewer" },
        "created_at": "2026-01-01T00:00:00Z", "updated_at": "2026-01-01T00:00:00Z",
    }))
    .unwrap_or_else(|e| panic!("{e}"));
    let bundle = er_github::PrCommentBundle {
        comments: vec![listed],
        threads: std::collections::HashMap::new(),
    };
    let github = Arc::new(on_pr_7().with_pr_comment_bundle_cached(Ok(Arc::new(bundle))));
    er_store::root::with_process_test_storage_root(storage.path(), || {
        let mut shell = working(&repo, &github, storage.path());
        let before = shell.active_content().map_or(0, |c| c.ai.revision);
        shell.handle_key(key(KeyCode::Char('G')));
        shell.handle_key(key(KeyCode::Char('G')));
        settle_replies(&mut shell);
        let content = shell.active_content().unwrap_or_else(|| panic!("gone"));
        assert!(content.ai.revision > before, "the AI section did not move");
        let rows = read_sidecar::<ErGithubComments>(Path::new(&content.context.comments_dir));
        assert_eq!(rows.comments.len(), 1, "{:?}", rows.comments);
        assert_eq!(notice(&shell), "GitHub sync: 1 from GitHub, 0 local kept");
        assert_eq!(known(&shell), PrKnown::Present);
        let read = calls(&github, "pr_comment_bundle_cached");
        assert_eq!(read.len(), 1, "a pull in flight was sent again");
        let order: Vec<String> = github
            .calls()
            .into_iter()
            .filter(|call| {
                call.starts_with("invalidate_comments") || call.starts_with("pr_comment")
            })
            .collect();
        assert!(
            order
                .first()
                .is_some_and(|call| call.starts_with("invalidate")),
            "the pull read the cached bundle: {order:?}"
        );
    });
}

#[test]
fn a_pull_with_no_pr_marks_the_tab_absent() {
    let repo = fixture(1);
    let storage = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let github =
        Arc::new(FakeGitHub::default().with_lookup_pr_for_current_branch(Ok(PrLookup::Absent)));
    er_store::root::with_process_test_storage_root(storage.path(), || {
        let mut shell = working(&repo, &github, storage.path());
        git_hub_row(&mut shell, PULL_ROW);
        settle_replies(&mut shell);
        assert_eq!(notice(&shell), NO_PR_FOR_COMMENT);
        assert_eq!(known(&shell), PrKnown::Absent);
        shell.handle_key(key(KeyCode::Char('c')));
        assert_eq!(shell.view().input_mode, Mode::Normal);
        git_hub_row(&mut shell, 7);
        assert_eq!(notice(&shell), "No PR for this branch");
        assert!(shell.view().review.is_none());
    });
}

/// A local PR tab on #7 of acme/widgets, its refs fetched. Answers the repo
/// and its origin, which must outlive the shell.
pub(super) fn pr_tab(
    script: FakeGitHub,
    config: &Path,
) -> ([tempfile::TempDir; 2], Shell, Arc<FakeGitHub>) {
    let raw = "diff --git a/src/f000.rs b/src/f000.rs\n--- a/src/f000.rs\n+++ b/src/f000.rs\n@@ -1 +1 @@\n-a\n+b\n";
    pr_tab_showing(script, config, raw)
}

pub(super) fn pr_tab_showing(
    script: FakeGitHub,
    config: &Path,
    raw: &str,
) -> ([tempfile::TempDir; 2], Shell, Arc<FakeGitHub>) {
    let repo = fixture(1);
    let origin = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    git(origin.path(), &["init", "-q", "--bare"]);
    git(repo.path(), &["remote", "add", "origin", &path_of(&origin)]);
    git(
        repo.path(),
        &["push", "-q", "origin", "main", "feature:refs/pull/7/head"],
    );
    git(repo.path(), &["fetch", "-q", "origin"]);
    let github = Arc::new(
        script
            .with_ensure_installed(Ok(()))
            .with_pr_diff(Ok(raw.into()))
            .with_pr_base_branch_and_commits(Ok(("main".into(), Vec::new())))
            .with_fetch_pr_base_ref(Ok("origin/main".into()))
            .with_get_repo_info(Ok(("acme".into(), "widgets".into()))),
    );
    let args = Args {
        paths: vec![path_of(&repo)],
        pr: Some(7),
        ..Args::default()
    };
    let mut shell = shell_on(ports(&github), &plan_on(&args, &ports(&github)), config);
    let fetched = |shell: &Shell| {
        shell
            .active_content()
            .is_some_and(|content| content.pr_refs_fetched)
    };
    assert!(settle_within(&mut shell, WAIT, fetched), "no PR refs");
    settle_replies(&mut shell);
    shell.tick(Instant::now() + Duration::from_secs(60));
    ([repo, origin], shell, github)
}

pub(super) fn overview(author: &str) -> PrOverviewData {
    PrOverviewData {
        number: 7,
        title: "T".into(),
        body: String::new(),
        state: "OPEN".into(),
        author: author.into(),
        url: String::new(),
        base_branch: "main".into(),
        head_branch: "feature".into(),
        checks: Vec::new(),
        reviewers: Vec::new(),
    }
}

#[test]
fn approve_sends_one_approve_decision() {
    let storage = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    er_store::root::with_process_test_storage_root(storage.path(), || {
        let script = FakeGitHub::default()
            .with_viewer_login(Ok("me".into()))
            .with_overview_no_checks(Ok(Some(overview("someone"))))
            .with_submit_review(Ok(()));
        let (_dirs, mut shell, github) = pr_tab(script, storage.path());
        github.script_pr_head_oid(Ok(reviewed_head_of(&shell)));
        for _ in 0..2 {
            git_hub_row(&mut shell, APPROVE_ROW);
            assert_eq!(shell.view().input_mode, Mode::Confirm(Ask::ApprovePr));
            shell.handle_key(key(KeyCode::Char('y')));
        }
        settle_replies(&mut shell);
        let submitted = calls(&github, "submit_review");
        assert_eq!(submitted.len(), 1, "{submitted:?}");
        assert!(submitted[0].contains("event=\"APPROVE\""), "{submitted:?}");
        assert_eq!(notice(&shell), "PR approved");
    });
}

#[test]
fn approving_your_own_pr_shows_the_refusal() {
    let storage = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    er_store::root::with_process_test_storage_root(storage.path(), || {
        let script = FakeGitHub::default()
            .with_viewer_login(Ok("me".into()))
            .with_overview_no_checks(Ok(Some(overview("me"))))
            .with_submit_review(Ok(()));
        let (_dirs, mut shell, github) = pr_tab(script, storage.path());
        git_hub_row(&mut shell, APPROVE_ROW);
        shell.handle_key(key(KeyCode::Char('y')));
        settle_replies(&mut shell);
        assert_eq!(notice(&shell), OWN_PR_APPROVAL_REFUSED);
        assert_eq!(shell.settings().times_shown(OWN_PR_APPROVAL_REFUSED), 1);
        assert!(calls(&github, "submit_review").is_empty());
    });
}

fn step(shell: &mut Shell, hl: &mut Highlighter, event: KeyEvent) {
    shell.tick(Instant::now() + Duration::from_secs(60));
    shell.handle_key(event);
    settle_replies(shell);
    without_review_row(shell);
    let frame = shell_frame(shell, hl);
    assert_frame(&format!("{event:?}"), &frame);
}

#[test]
fn a_tab_known_to_have_no_pr_refuses_the_github_composer() {
    let _golden = super::parity::guard();
    let flag_repo = fixture(1);
    let storage = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let github =
        Arc::new(FakeGitHub::default().with_probe_pr_for_current_branch(Ok(BranchPrProbe::Absent)));
    er_store::root::with_process_test_storage_root(storage.path(), || {
        let mut shell = working(&flag_repo, &github, storage.path());
        settle(&mut shell, |shell| known(shell) == PrKnown::Absent);
        let mut hl = Highlighter::new();
        step(&mut shell, &mut hl, key(KeyCode::Char('c')));
        assert_eq!(notice(&shell), NO_PR_FOR_COMMENT);
        let mut hub = vec![key(KeyCode::Char('g'))];
        hub.extend(vec![key(KeyCode::Down); COMMENT_ROW]);
        hub.push(key(KeyCode::Enter));
        for event in hub {
            step(&mut shell, &mut hl, event);
        }
        assert_eq!(shell.view().input_mode, Mode::Normal);
        assert_eq!(notice(&shell), NO_PR_FOR_COMMENT);
    });
}

#[test]
fn the_probe_marks_only_a_no_pr_answer_absent() {
    let storage = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    er_store::root::with_process_test_storage_root(storage.path(), || {
        let repo = fixture(1);
        let failing = Arc::new(
            FakeGitHub::default().with_probe_pr_for_current_branch(Err(unknown_outcome())),
        );
        let mut shell = working(&repo, &failing, storage.path());
        let probed = |_: &Shell| !calls(&failing, "probe_pr_for_current_branch").is_empty();
        settle(&mut shell, probed);
        settle_replies(&mut shell);
        assert_eq!(known(&shell), PrKnown::Unknown);
        shell.handle_key(key(KeyCode::Char('c')));
        assert_eq!(shell.view().input_mode, Mode::Comment);

        let repo = fixture(1);
        let present = Arc::new(FakeGitHub::default().with_probe_pr_for_current_branch(Ok(
            BranchPrProbe::Present {
                number: 7,
                base: "develop".into(),
            },
        )));
        let mut shell = working(&repo, &present, storage.path());
        settle(&mut shell, |shell| known(shell) == PrKnown::Present);
        assert_eq!(notice(&shell), "PR #7 targets develop — run: er --pr 7");
    });
}

#[test]
fn a_refused_github_comment_keeps_its_text_and_its_client_id() {
    let repo = fixture(1);
    let storage = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let github = Arc::new(on_pr_7().with_post_line_comment(Err(unknown_outcome())));
    er_store::root::with_process_test_storage_root(storage.path(), || {
        let mut shell = working(&repo, &github, storage.path());
        for _ in 0..4 {
            shell.handle_key(key(KeyCode::Down));
        }
        shell.handle_key(key(KeyCode::Char('c')));
        type_text(&mut shell, "Look here");
        shell.handle_key(key(KeyCode::Enter));
        settle_replies(&mut shell);
        assert_eq!(shell.view().input_mode, Mode::Comment);
        assert_eq!(state(&shell).draft.textarea.lines().join("\n"), "Look here");
        let shown = notice(&shell);
        assert!(shown.contains("connection reset"), "{shown:?}");
        assert_eq!(shell.settings().times_shown(&shown), 1);

        shell.handle_key(key(KeyCode::Enter));
        settle_replies(&mut shell);
        assert!(
            notice(&shell).ends_with(RETRY_TOO_EARLY),
            "{}",
            notice(&shell)
        );
        let posts = calls(&github, "post_line_comment");
        assert_eq!(posts.len(), 1, "a second copy was posted: {posts:?}");
    });
}

#[test]
fn comment_on_pr_posts_pr_wide_once() {
    let repo = fixture(1);
    let storage = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let github = Arc::new(on_pr_7().with_post_general(Err(unknown_outcome())));
    er_store::root::with_process_test_storage_root(storage.path(), || {
        let mut shell = working(&repo, &github, storage.path());
        git_hub_row(&mut shell, COMMENT_ROW);
        assert_eq!(shell.view().input_mode, Mode::Comment);
        type_text(&mut shell, "Ship it");
        for _ in 0..2 {
            shell.handle_key(key(KeyCode::Enter));
            settle_replies(&mut shell);
        }
        let general = calls(&github, "post_general");
        assert_eq!(general.len(), 1, "{:?}", github.calls());
        assert!(calls(&github, "post_line_comment").is_empty());
        assert!(
            notice(&shell).ends_with(RETRY_TOO_EARLY),
            "{}",
            notice(&shell)
        );
    });
}

#[test]
fn a_github_line_comment_posts_like_the_app() {
    let _golden = super::parity::guard();
    let flag_repo = fixture(1);
    let storage = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let script = || Arc::new(on_pr_7().with_post_line_comment(Ok(created(901))));
    let flag_github = script();
    er_store::root::with_process_test_storage_root(storage.path(), || {
        let mut shell = working(&flag_repo, &flag_github, storage.path());
        let mut hl = Highlighter::new();
        let mut keys = vec![key(KeyCode::Down); 4];
        keys.push(key(KeyCode::Char('c')));
        keys.extend("Why gone?".chars().map(|c| key(KeyCode::Char(c))));
        keys.push(key(KeyCode::Enter));
        for event in keys {
            step(&mut shell, &mut hl, event);
        }
        let rows = |dir: &str| {
            let rows = read_sidecar::<ErGithubComments>(Path::new(dir)).comments;
            serde_json::to_value(rows).unwrap_or_else(|e| panic!("{e}"))
        };
        let content = shell.active_content().unwrap_or_else(|| panic!("gone"));
        let flag_rows = rows(&content.context.comments_dir);
        assert_json("sidecar", &flag_rows);
        assert_eq!(flag_rows[0]["side"], "LEFT", "{flag_rows}");
        assert_eq!(calls(&flag_github, "post_line_comment").len(), 1);
    });
}

fn seed_posted(shell: &mut Shell, author: &str) -> String {
    let content = shell.active_content().unwrap_or_else(|| panic!("gone"));
    let dir = content.context.comments_dir.clone();
    let row = |id: &str, github_id: u64, parent: Option<&str>| {
        serde_json::json!({
            "id": id, "timestamp": "2026-01-01T00:00:00Z", "file": "src/f000.rs",
            "hunk_index": 0, "line_start": 4, "line_content": "let changed_3 = 3; // edited",
            "comment": "posted",
            "author": author, "source": "github", "github_id": github_id,
            "in_reply_to": parent, "side": "RIGHT"
        })
    };
    write_sidecar_json::<ErGithubComments>(
        Path::new(&dir),
        serde_json::json!({
            "version": 1, "diff_hash": content.context.branch_diff_hash,
            "github": {"pr_number": 7, "owner": "acme", "repo": "widgets"},
            "comments": [row("gh-11", 11, None), row("gh-12", 12, Some("gh-11"))]
        }),
    );
    let moved = |shell: &Shell| {
        shell
            .active_content()
            .is_some_and(|now| now.ai.revision > content.ai.revision)
    };
    let deadline = Instant::now() + WAIT;
    let mut ahead = 0;
    while !moved(shell) && Instant::now() < deadline {
        ahead += 2;
        shell.tick(Instant::now() + Duration::from_secs(ahead));
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(moved(shell), "the posted comment never loaded");
    super::tests::let_the_reload_notice_go(shell);
    shell.handle_key(key(KeyCode::Char('J')));
    assert_eq!(state(shell).focused_comment_id.as_deref(), Some("gh-11"));
    dir
}

fn comment_ids(dir: &str) -> Vec<String> {
    let rows = read_sidecar::<ErGithubComments>(Path::new(dir)).comments;
    rows.into_iter().map(|row| row.id).collect()
}

#[test]
fn r_on_a_posted_comment_replies_in_its_thread() {
    let storage = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    er_store::root::with_process_test_storage_root(storage.path(), || {
        for refused in [false, true] {
            let repo = fixture(1);
            let answer = if refused {
                Err(unknown_outcome())
            } else {
                Ok(created(13))
            };
            let github = Arc::new(on_pr_7().with_post_reply(answer));
            let mut shell = working(&repo, &github, storage.path());
            seed_posted(&mut shell, "reviewer");
            shell.handle_key(key(KeyCode::Char('r')));
            type_text(&mut shell, "Agreed");
            let sends = if refused { 2 } else { 1 };
            for _ in 0..sends {
                shell.handle_key(key(KeyCode::Enter));
                settle_replies(&mut shell);
            }
            let replies = calls(&github, "post_reply");
            assert_eq!(replies.len(), 1, "{:?}", github.calls());
            assert!(replies[0].contains("in_reply_to=11"), "{replies:?}");
            if refused {
                assert!(
                    notice(&shell).ends_with(RETRY_TOO_EARLY),
                    "{}",
                    notice(&shell)
                );
            } else {
                assert_eq!(notice(&shell), "Comment posted to GitHub");
            }
        }
    });
}

#[test]
fn e_on_a_posted_comment_edits_it_on_github_first() {
    let storage = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    er_store::root::with_process_test_storage_root(storage.path(), || {
        for refused in [false, true] {
            let repo = fixture(1);
            let answer = if refused {
                Err(GhError::Forbidden {
                    message: "not yours".into(),
                })
            } else {
                Ok(())
            };
            let github = Arc::new(on_pr_7().with_update_review_comment(answer));
            let mut shell = working(&repo, &github, storage.path());
            let dir = seed_posted(&mut shell, "You");
            shell.handle_key(key(KeyCode::Char('e')));
            assert_eq!(shell.view().input_mode, Mode::Comment);
            type_text(&mut shell, "Now ");
            let text = state(&shell).draft.textarea.lines().join("\n");
            shell.handle_key(key(KeyCode::Enter));
            shell.handle_key(key(KeyCode::Enter));
            settle_replies(&mut shell);
            let edits = calls(&github, "update_review_comment");
            assert_eq!(edits.len(), 1, "{:?}", github.calls());
            assert!(edits[0].contains("comment_id=11"), "{edits:?}");
            let rows = read_sidecar::<ErGithubComments>(Path::new(&dir)).comments;
            if refused {
                assert_eq!(rows[0].comment, "posted", "a refused edit changed the row");
                assert_eq!(shell.view().input_mode, Mode::Comment);
                let shown = notice(&shell);
                assert!(shown.starts_with("Failed to update comment"), "{shown}");
            } else {
                assert_eq!(rows[0].comment, text);
                assert!(
                    notice(&shell).starts_with("Comment updated"),
                    "{}",
                    notice(&shell)
                );
            }
        }
    });
}

#[test]
fn x_on_a_posted_comment_deletes_it_on_github_first() {
    let storage = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    er_store::root::with_process_test_storage_root(storage.path(), || {
        for refused in [false, true] {
            let repo = fixture(1);
            let answer = if refused {
                Err(GhError::Forbidden {
                    message: "not yours".into(),
                })
            } else {
                Ok(())
            };
            let github = Arc::new(on_pr_7().with_delete_comment(answer));
            let mut shell = working(&repo, &github, storage.path());
            let dir = seed_posted(&mut shell, "You");
            let presses = if refused { 2 } else { 1 };
            for _ in 0..presses {
                shell.handle_key(key(KeyCode::Char('x')));
                shell.handle_key(key(KeyCode::Char('y')));
            }
            settle_replies(&mut shell);
            let deletes = calls(&github, "delete_comment");
            if refused {
                assert_eq!(deletes.len(), 1, "{deletes:?}");
                assert_eq!(comment_ids(&dir), ["gh-11", "gh-12"]);
                assert!(notice(&shell).contains("not yours"), "{}", notice(&shell));
            } else {
                assert_eq!(deletes.len(), 2, "{deletes:?}");
                assert!(comment_ids(&dir).is_empty());
                assert_eq!(notice(&shell), "Comment deleted");
            }
        }
    });
}

/// A refusal that adopted an earlier post drops the draft's client id, so
/// the next send is a new comment; any other refusal keeps it.
#[test]
fn an_adopted_earlier_version_drops_the_client_id() {
    let mut state = TabViewState::default();
    for (message, kept) in [("GitHub is down", true), (EARLIER_VERSION_POSTED, false)] {
        state.draft.client_id = Some("c-1".into());
        state.sent = Some("text".into());
        super::github::refused(&mut state, message);
        assert!(state.sent.is_none());
        assert_eq!(state.draft.client_id.is_some(), kept, "{message}");
    }
}

/// Every GitHub write goes through the service: no TUI module calls the
/// port's writes or an approve of its own, and the PR probe is the one GitHub
/// read a module makes, in its own module, which calls nothing else.
#[test]
fn github_writes_reach_github_only_through_the_service() {
    let banned = [
        "gh_pr_approve",
        "gh_pending_review",
        ".approve(",
        ".delete_comment(",
        ".post_reply(",
        ".post_general(",
        ".post_line_comment(",
        ".submit_review(",
        "pending_review_submit",
    ];
    for (name, text) in &service_sources() {
        let flat: String = text.split_whitespace().collect();
        for word in banned {
            assert!(!flat.contains(word), "{name} names {word}");
        }
        let probes = flat.contains("probe_pr_for_current_branch");
        assert_eq!(probes, name == "pr_probe.rs", "{name} probes");
        if name == "pr_probe.rs" {
            for call in flat.split("github.").skip(1) {
                assert!(
                    call.starts_with("probe_pr_for_current_branch("),
                    "{name} calls github.{}",
                    call.chars().take(30).collect::<String>()
                );
            }
            for word in ["Command::", ".post(", "ServiceHost"] {
                assert!(!flat.contains(word), "{name} names {word}");
            }
        }
    }
}

#[test]
fn a_comment_whose_pr_lookup_fails_keeps_its_text() {
    let repo = fixture(1);
    let storage = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let github =
        Arc::new(FakeGitHub::default().with_lookup_pr_for_current_branch(Err(unknown_outcome())));
    er_store::root::with_process_test_storage_root(storage.path(), || {
        let mut shell = working(&repo, &github, storage.path());
        for _ in 0..4 {
            shell.handle_key(key(KeyCode::Down));
        }
        shell.handle_key(key(KeyCode::Char('c')));
        type_text(&mut shell, "keep me too");
        shell.handle_key(key(KeyCode::Enter));
        settle_replies(&mut shell);
        assert_eq!(shell.view().input_mode, Mode::Comment);
        assert_eq!(
            state(&shell).draft.textarea.lines().join("\n"),
            "keep me too"
        );
        let shown = notice(&shell);
        assert!(shown.contains("not posted"), "{shown:?}");
        assert!(calls(&github, "post_line_comment").is_empty());
    });
}

pub(super) fn head_of(dir: &Path) -> String {
    let root = dir.to_string_lossy();
    Ports::cli()
        .git
        .rev_parse_verify(&root, "HEAD")
        .ok()
        .flatten()
        .unwrap_or_else(|| panic!("no HEAD in {root}"))
}

pub(super) fn reviewed_head_of(shell: &Shell) -> String {
    shell
        .active_content()
        .and_then(|content| content.pr.head_oid.clone())
        .unwrap_or_else(|| panic!("the PR tab holds no head"))
}

#[test]
fn approve_is_pinned_to_the_head_the_tab_was_built_from() {
    let storage = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    er_store::root::with_process_test_storage_root(storage.path(), || {
        let script = FakeGitHub::default()
            .with_viewer_login(Ok("me".into()))
            .with_overview_no_checks(Ok(Some(overview("someone"))))
            .with_submit_review(Ok(()));
        let (_dirs, mut shell, github) = pr_tab(script, storage.path());
        let reviewed = reviewed_head_of(&shell);
        github.script_pr_head_oid(Ok(reviewed.clone()));
        git_hub_row(&mut shell, APPROVE_ROW);
        shell.handle_key(key(KeyCode::Char('y')));
        settle_replies(&mut shell);
        let submitted = calls(&github, "submit_review");
        assert_eq!(submitted.len(), 1, "{submitted:?}");
        assert!(
            submitted[0].contains(&format!("commit_id={reviewed:?}")),
            "{submitted:?}"
        );
    });
}

#[test]
fn approving_after_the_pr_head_moved_is_refused() {
    let storage = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    er_store::root::with_process_test_storage_root(storage.path(), || {
        let script = FakeGitHub::default()
            .with_viewer_login(Ok("me".into()))
            .with_overview_no_checks(Ok(Some(overview("someone"))))
            .with_submit_review(Ok(()));
        let (_dirs, mut shell, github) = pr_tab(script, storage.path());
        github.script_pr_head_oid(Ok("f".repeat(40)));
        git_hub_row(&mut shell, APPROVE_ROW);
        shell.handle_key(key(KeyCode::Char('y')));
        settle_replies(&mut shell);
        assert!(notice(&shell).contains("head moved"), "{}", notice(&shell));
        assert!(calls(&github, "submit_review").is_empty());
    });
}
