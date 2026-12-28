use er_service::test_support::{er_core, er_git, er_github, er_store};
use std::sync::Arc;

use er_core::tab_identity::DiffMode;
use er_protocol::{Command, ErErrorKind};
use er_service::app_records::SidebarOwner;
use er_service::front_end::tabs_record::{TabDescriptor, TabKind};
use er_service::front_end::TabKey;
use er_service::AppCommand;

use super::annotation_write_tests::view;
use super::diff_command_tests::send;
use super::diff_resource_tests::{fake_git, raw_diff, state_over, with_storage};
use super::on_a_thread;
use crate::resources::content_routes;
use crate::state::DesktopState;
use er_service::app_records::sidebar::PrInfo;

fn github() -> er_github::FakeGitHub {
    er_github::FakeGitHub::default()
        .with_pr_diff(Ok(raw_diff()))
        .with_pr_commits(Ok(Vec::new()))
        .with_pr_base_branch(Ok("main".into()))
        .with_fetch_pr_base_ref(Ok("origin/main".into()))
        .with_get_repo_info(Ok(("acme".into(), "widgets".into())))
        .with_run_pr_action(Ok(()))
        .with_post_general(Ok(er_github::CreatedComment {
            id: 501,
            created_at: "2026-01-01T00:00:00Z".into(),
            author: "you".into(),
        }))
}

fn listed_pr(head_ref: &str, head_oid: &str) -> PrInfo {
    serde_json::from_value(serde_json::json!({
        "number": 7, "title": "", "head_ref": head_ref, "state": "OPEN",
        "is_draft": false, "author": "", "head_oid": head_oid
    }))
    .unwrap_or_else(|e| panic!("{e}"))
}

fn list_only(state: &DesktopState, lists: Vec<(&str, PrInfo)>) {
    let mut cache = state
        .app_owner
        .pr_cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    cache.clear();
    for (slug, pr) in lists {
        cache.insert(slug.into(), vec![pr]);
    }
}

fn with_pr_tab(test: impl FnOnce(&DesktopState, TabKey, &er_github::FakeGitHub)) {
    with_pr_tab_over(github(), test);
}

fn with_pr_tab_over(
    fake: er_github::FakeGitHub,
    test: impl FnOnce(&DesktopState, TabKey, &er_github::FakeGitHub),
) {
    with_storage(|dir| {
        let fake = Arc::new(fake);
        let git: Arc<dyn er_git::Git> = Arc::new(
            fake_git()
                .with_diff_against_branch(Ok(raw_diff()))
                .with_fetch(Ok(())),
        );
        let gh: Arc<dyn er_github::GitHub> = fake.clone();
        let state = state_over(dir, er_github::Ports { git, github: gh });
        let root = dir.path().join("repo");
        std::fs::create_dir_all(&root).unwrap_or_else(|e| panic!("repo dir: {e}"));
        let tab = TabDescriptor {
            kind: TabKind::LocalPr,
            pr_owner: Some("acme".into()),
            pr_repo: Some("widgets".into()),
            pr_number: Some(7),
            pr_head_ref: Some("topic".into()),
            ..content_routes::working_tab(root.to_string_lossy().into_owned())
        };
        let opened = content_routes::open(&state, tab, false);
        assert!(opened.is_ok(), "{opened:?}");
        let key = state.service.registry().tabs_view().active;
        let key = key.unwrap_or_else(|| panic!("no active tab"));
        list_only(&state, vec![("acme/widgets", listed_pr("topic", "abc"))]);
        test(&state, key, &fake);
    });
}

fn posts(github: &er_github::FakeGitHub) -> usize {
    github
        .calls()
        .iter()
        .filter(|call| call.starts_with("post_general"))
        .count()
}

#[test]
fn a_github_post_through_er_send_names_its_tab() {
    with_pr_tab(|state, key, github| {
        let tab = er_service::wire_tab_key(key);
        let body = "ship it".to_string();
        let sent = send(
            state,
            "PR comment",
            Command::PostGithubPrComment {
                tab,
                body,
                client_id: None,
            },
        );
        assert!(sent.is_ok(), "{sent:?}");
        assert_eq!(posts(github), 1);
        let closed = er_protocol::TabKey(tab.0 + 100);
        let body = "again".to_string();
        let gone = send(
            state,
            "PR comment",
            Command::PostGithubPrComment {
                tab: closed,
                body,
                client_id: None,
            },
        );
        assert_eq!(gone.map_err(|e| e.kind).err(), Some(ErErrorKind::NotFound));
        assert_eq!(posts(github), 1);
    });
}

#[test]
fn a_pr_comment_retried_under_its_client_id_is_not_posted_twice() {
    let timed_out = github().with_post_general(Err(er_github::GhError::Timeout));
    with_pr_tab_over(timed_out, |state, key, github| {
        let tab = er_service::wire_tab_key(key);
        let comment = |client_id: &str| Command::PostGithubPrComment {
            tab,
            body: "ship it".into(),
            client_id: Some(client_id.into()),
        };
        assert!(send(state, "PR comment", comment("c-draft-1")).is_err());
        assert_eq!(posts(github), 1);
        assert!(send(state, "retry", comment("c-draft-1")).is_err());
        assert_eq!(posts(github), 1, "the retry posted the draft again");
        assert!(send(state, "next draft", comment("c-draft-2")).is_err());
        assert_eq!(posts(github), 2);
    });
}

#[test]
fn a_failed_checks_read_reaches_the_pr_resource() {
    let overview = er_core::pr_overview::PrOverviewData {
        number: 7,
        title: "Ledger totals".into(),
        body: String::new(),
        state: "OPEN".into(),
        author: "octo".into(),
        url: "https://github.com/acme/widgets/pull/7".into(),
        base_branch: "main".into(),
        head_branch: "topic".into(),
        checks: Vec::new(),
        reviewers: Vec::new(),
        checks_error: Some("gh timed out".into()),
    };
    let fake = github().with_overview(Ok(Some(overview)));
    with_pr_tab_over(fake, |state, key, _| {
        let (_, held) = super::pr_resource_tests::pr(state, key);
        let card = held.pr.unwrap_or_else(|| panic!("no PR card"));
        assert_eq!(card.checks_error.as_deref(), Some("gh timed out"));
    });
}

#[test]
fn a_github_reply_painted_elsewhere_is_refused() {
    with_pr_tab(|state, key, _| {
        let painted = view(state, key);
        let moved = content_routes::set_tab_mode(state, key, "branch", DiffMode::Branch, None);
        assert!(moved.is_ok(), "{moved:?}");
        let reply = |tab| Command::ReplyToGithubThread {
            tab,
            view: painted.clone(),
            parent_id: "c-1".into(),
            body: "thanks".into(),
            client_id: Some("c-2".into()),
        };
        let tab = er_service::wire_tab_key(key);
        let refused = send(state, "reply", reply(tab)).err();
        assert_eq!(
            refused.map(|e| (e.kind, e.message)),
            Some((ErErrorKind::Refused, content_routes::MOVED.to_string()))
        );
        let other = state.service.registry().send(AppCommand::NewTab {
            tab: content_routes::working_tab("/elsewhere".into()),
        });
        assert!(other.is_ok(), "{other:?}");
        let closed = er_protocol::TabKey(tab.0 + 100);
        let gone = send(state, "reply", reply(closed)).err();
        assert_eq!(gone.map(|e| e.kind), Some(ErErrorKind::NotFound));
    });
}

#[test]
fn a_pr_action_for_another_pr_is_refused() {
    with_pr_tab(|state, key, _| {
        let tab = er_service::wire_tab_key(key);
        let pr = er_protocol::PrTarget {
            owner: "acme".into(),
            repo: "widgets".into(),
            number: 8,
        };
        let action = er_protocol::PrAction::Close;
        let sent = send(
            state,
            "close",
            Command::RunGithubPrAction { tab, pr, action },
        );
        let refused = sent.err().map(|e| (e.kind, e.message));
        let (kind, message) = refused.unwrap_or_else(|| panic!("the close ran"));
        assert_eq!(kind, ErErrorKind::Refused);
        assert!(message.contains("now shows acme/widgets#7"), "{message}");
    });
}

#[test]
fn a_pr_action_shows_its_result_before_it_answers() {
    with_pr_tab(|state, key, github| {
        let mut closed = super::pr_resource_tests::status("Closed");
        closed.state = "CLOSED".into();
        state
            .app_owner
            .set_status_source(move |_, _, _| Some(closed.clone()));
        assert_eq!(state.app_owner.pr_status("acme/widgets", 7).0, 0);
        let tab = er_service::wire_tab_key(key);
        let pr = er_protocol::PrTarget {
            owner: "acme".into(),
            repo: "widgets".into(),
            number: 7,
        };
        let action = er_protocol::PrAction::Close;
        let sent = send(
            state,
            "close",
            Command::RunGithubPrAction { tab, pr, action },
        );
        let ack = sent.unwrap_or_else(|e| panic!("the close failed: {e:?}"));
        let ran = github.calls().iter().any(|call| {
            call == r#"run_pr_action(owner="acme", repo="widgets", number=7, action=Close)"#
        });
        assert!(
            ran,
            "the close never reached the port: {:?}",
            github.calls()
        );
        let (version, held) = state.app_owner.pr_status("acme/widgets", 7);
        assert!(version > 0, "the action's refresh moved no pr_status");
        let held = held.status.map(|s| s.state);
        assert_eq!(held.as_deref(), Some("CLOSED"));
        let named: Vec<u64> = ack.changed.iter().map(|c| c.version.0).collect();
        assert_eq!(named, vec![version]);
    });
}

fn head(state: &DesktopState, key: TabKey) -> Option<String> {
    let tabs = state.service.registry().tabs_view();
    let entry = tabs.tabs.iter().find(|entry| entry.key == key)?;
    let content = state.service.tab_content(key, &entry.descriptor)?;
    content.pr.head_oid.clone()
}

fn close_7(
    state: &DesktopState,
    key: TabKey,
    owner: &str,
) -> Result<er_protocol::Ack, er_protocol::ErError> {
    let tab = er_service::wire_tab_key(key);
    let pr = er_protocol::PrTarget {
        owner: owner.into(),
        repo: "widgets".into(),
        number: 7,
    };
    let action = er_protocol::PrAction::Close;
    send(
        state,
        "close",
        Command::RunGithubPrAction { tab, pr, action },
    )
}

fn actions(github: &er_github::FakeGitHub) -> Vec<String> {
    let mut calls = github.calls();
    calls.retain(|call| call.starts_with("run_pr_action("));
    calls
}

fn upstream() -> er_github::PrRepository {
    er_github::PrRepository {
        owner: "acme".into(),
        repo: "widgets".into(),
        is_origin: false,
    }
}

#[test]
fn a_pr_action_never_reaches_the_forks_pr_of_the_same_number() {
    let unread = er_github::GhError::Timeout;
    for (shown, said) in [
        (Ok(upstream()), "acme/widgets#7"),
        (Err(unread), "Could not read the repository"),
    ] {
        let fake = github()
            .with_get_repo_info(Ok(("me".into(), "widgets".into())))
            .with_pr_repository(shown);
        with_pr_tab_over(fake, |state, key, github| {
            list_only(state, vec![("me/widgets", listed_pr("topic", "fork"))]);
            let synced = content_routes::sync_tab(state, key);
            assert!(synced.is_ok(), "{synced:?}");
            assert_ne!(head(state, key).as_deref(), Some("fork"));
            let sent = close_7(state, key, "me");
            assert_eq!(actions(github), Vec::<String>::new(), "{sent:?}");
            let refused = sent.err().map(|e| (e.kind, e.message));
            let (kind, message) = refused.unwrap_or_else(|| panic!("the close ran"));
            assert_eq!(kind, ErErrorKind::Refused);
            assert!(message.contains(said), "{message}");
        });
    }
}

#[test]
fn a_working_tab_in_a_fork_acts_on_the_upstream_pr_it_shows() {
    let fake = github()
        .with_get_repo_info(Ok(("me".into(), "widgets".into())))
        .with_pr_repository(Ok(upstream()));
    with_pr_tab_over(fake, |state, key, github| {
        let entry = state.service.registry().tabs_view();
        let entry = entry.tabs.iter().find(|entry| entry.key == key);
        let root = entry.map(|entry| entry.descriptor.repo_root.clone());
        let root = root.unwrap_or_else(|| panic!("no tab"));
        let opened = content_routes::open(state, content_routes::working_tab(root), false);
        assert!(opened.is_ok(), "{opened:?}");
        let key = super::active_key(state);
        let shown = content_routes::set_tab_mode(state, key, "pr", DiffMode::PrDiff, Some(7));
        assert!(shown.is_ok(), "{shown:?}");
        state.app_owner.set_status_source(|_, _, _| None);
        let sent = close_7(state, key, "acme");
        assert!(sent.is_ok(), "{sent:?}");
        assert_eq!(
            actions(github),
            [r#"run_pr_action(owner="acme", repo="widgets", number=7, action=Close)"#]
        );
    });
}

#[test]
fn a_numbered_tab_never_takes_another_repositorys_pr() {
    with_pr_tab(|state, key, _| {
        let others = || {
            vec![
                ("other/things", listed_pr("topic", "other-head")),
                ("another/thing", listed_pr("x", "another-head")),
            ]
        };
        let status = || crate::resources::pr::status_key(state, key);
        let own = Some(("acme".to_string(), "widgets".to_string(), 7));
        let sync = || {
            let synced = content_routes::sync_tab(state, key);
            let synced = synced.unwrap_or_else(|e| panic!("sync: {e}"));
            (synced.status_key, head(state, key))
        };

        list_only(state, others());
        assert_eq!(status(), None);
        let (named, head) = sync();
        assert_eq!(named, None);
        let foreign = ["other-head", "another-head"];
        assert!(
            !head.iter().any(|h| foreign.contains(&h.as_str())),
            "{head:?}"
        );

        let mut lists = others();
        lists.push(("Acme/Widgets", listed_pr("topic", "own-head")));
        list_only(state, lists);
        let cased = Some(("Acme".to_string(), "Widgets".to_string(), 7));
        assert_eq!(status(), cased);
        assert_eq!(sync(), (cased, Some("own-head".to_string())));

        list_only(state, vec![("acme/widgets", listed_pr("topic", "abc"))]);
        assert_eq!(status(), own);
    });
}

#[test]
fn a_numbered_tab_with_no_readable_origin_names_no_status() {
    let unread = er_github::GhError::Local {
        message: "no origin".into(),
    };
    with_pr_tab_over(github().with_get_repo_info(Err(unread)), |state, key, _| {
        assert_eq!(crate::resources::pr::status_key(state, key), None);
    });
}

#[test]
fn no_desktop_module_runs_a_pr_action_itself() {
    let needle = ["gh_pr", "actions"].join("_");
    for (path, text) in super::pr_resource_tests::sources() {
        assert!(!text.contains(&needle), "{path} names {needle}");
    }
}

#[test]
fn the_comment_tick_syncs_the_active_pr() {
    with_pr_tab(|state, _, github| {
        let before = github.calls().len();
        let ticked = on_a_thread(state, "the comment tick", |state| {
            crate::comment_tick::tick(
                state,
                &mut Default::default(),
                crate::cadence::TODAY.comments,
            )
        });
        let (pr, _) = ticked.unwrap_or_else(|| panic!("the tick skipped"));
        assert_eq!(pr, ("acme".into(), "widgets".into(), 7));
        assert!(
            github.calls().len() > before,
            "the sync never reached the workspace's GitHub"
        );
    });
}

#[test]
fn an_edit_of_a_posted_comment_reaches_github_first() {
    with_pr_tab(|state, key, github| {
        let tabs = state.service.registry().tabs_view();
        let entry = tabs.tabs.iter().find(|entry| entry.key == key);
        let tab = entry.map(|entry| entry.descriptor.clone());
        let tab = tab.unwrap_or_else(|| panic!("no tab"));
        let content = state.service.tab_content(key, &tab);
        let dir = content.map(|c| c.context.comments_dir.clone());
        let dir = dir.unwrap_or_else(|| panic!("not loaded"));
        er_store::sidecar_fixtures::write_sidecar_json::<er_core::annotations::ErGithubComments>(
            std::path::Path::new(&dir),
            serde_json::json!({
                "version": 1, "diff_hash": "older",
                "github": {"pr_number": 7, "owner": "acme", "repo": "widgets"},
                "comments": [{
                    "id": "gh-11", "file": "src/f0.rs", "hunk_index": 0, "line_start": 1,
                    "comment": "posted", "author": "You", "source": "github", "github_id": 11
                }]
            }),
        );
        let reload = er_service::Command::ReloadSidecars { key };
        let reloaded = state
            .service
            .send_and_wait(&crate::service::actor_key(&tab), reload);
        assert!(reloaded.is_ok(), "{reloaded:?}");
        let edit = Command::UpdateThreadMessage {
            tab: er_service::wire_tab_key(key),
            view: view(state, key),
            id: "gh-11".into(),
            body: "edited".into(),
        };
        let refused = send(state, "edit", edit).err().map(|e| e.message);
        let message = refused.unwrap_or_else(|| panic!("the edit skipped GitHub"));
        assert!(message.starts_with("Failed to update comment"), "{message}");
        let edits = github.calls();
        let edits: Vec<_> = edits
            .iter()
            .filter(|call| call.starts_with("update_review_comment("))
            .collect();
        assert_eq!(edits.len(), 1, "{edits:?}");
        let rows = er_store::sidecar_fixtures::read_sidecar::<er_core::annotations::ErGithubComments>(
            std::path::Path::new(&dir),
        );
        assert_eq!(
            rows.comments[0].comment, "posted",
            "a refused edit changed the row"
        );
    });
}

#[test]
fn a_delete_of_a_posted_comment_reaches_github() {
    with_pr_tab(|state, key, github| {
        let tabs = state.service.registry().tabs_view();
        let entry = tabs.tabs.iter().find(|entry| entry.key == key);
        let tab = entry.map(|entry| entry.descriptor.clone());
        let tab = tab.unwrap_or_else(|| panic!("no tab"));
        let content = state.service.tab_content(key, &tab);
        let dir = content.map(|c| c.context.comments_dir.clone());
        let dir = dir.unwrap_or_else(|| panic!("not loaded"));
        er_store::sidecar_fixtures::write_sidecar_json::<er_core::annotations::ErGithubComments>(
            std::path::Path::new(&dir),
            serde_json::json!({
                "version": 1, "diff_hash": "older",
                "github": {"pr_number": 7, "owner": "acme", "repo": "widgets"},
                "comments": [{
                    "id": "gh-12", "file": "src/f0.rs", "hunk_index": 0, "line_start": 1,
                    "comment": "posted", "author": "You", "source": "github", "github_id": 12
                }]
            }),
        );
        let reload = er_service::Command::ReloadSidecars { key };
        let reloaded = state
            .service
            .send_and_wait(&crate::service::actor_key(&tab), reload);
        assert!(reloaded.is_ok(), "{reloaded:?}");
        let delete = Command::DeleteGithubComment {
            tab: er_service::wire_tab_key(key),
            view: view(state, key),
            id: "gh-12".into(),
        };

        let _ = send(state, "delete", delete);

        let deletes = github.calls();
        let deletes: Vec<_> = deletes
            .iter()
            .filter(|call| call.starts_with("delete_comment("))
            .collect();
        assert_eq!(deletes.len(), 1, "{deletes:?}");
    });
}

fn pending_reads(github: &er_github::FakeGitHub) -> (usize, usize) {
    let read = |calls: Vec<String>| {
        calls
            .iter()
            .filter(|call| call.starts_with("pending_review("))
            .count()
    };
    (read(github.calls()), read(github.background_calls()))
}

fn read_pending(state: &DesktopState, tab: er_protocol::TabKey) -> er_protocol::PendingReview {
    match crate::resources::github_writes::pending_review(state, tab) {
        Ok((_, er_protocol::Resource::PendingReview(review))) => *review,
        other => panic!("not a pending review: {other:?}"),
    }
}

#[test]
fn a_hundred_pending_review_reads_make_one_background_github_call() {
    with_pr_tab(|state, key, github| {
        github.set_pending_review(Ok(er_github::PendingReview {
            review_id: Some(9),
            ..Default::default()
        }));
        let tab = er_service::wire_tab_key(key);
        for _ in 0..100 {
            assert_eq!(read_pending(state, tab).review_id, Some(9));
        }
        assert_eq!(pending_reads(github), (1, 1));
    });
}

#[test]
fn a_failed_pending_review_write_reads_github_again() {
    with_pr_tab(|state, key, github| {
        github.set_pending_review(Ok(er_github::PendingReview::default()));
        let tab = er_service::wire_tab_key(key);
        assert_eq!(read_pending(state, tab).review_id, None);
        let removed = send(
            state,
            "remove pending",
            Command::RemovePendingReviewComment {
                tab,
                comment_id: "c1".into(),
            },
        );
        assert!(removed.is_err(), "the fake scripts no removal: {removed:?}");
        github.set_pending_review(Ok(er_github::PendingReview {
            review_id: Some(3),
            ..Default::default()
        }));
        assert_eq!(read_pending(state, tab).review_id, Some(3));
        assert_eq!(pending_reads(github), (2, 2));
    });
}

#[test]
fn a_pending_review_write_leaves_its_read_back_for_the_next_read() {
    let fake = github().with_pending_review_remove_comment(Ok(()));
    with_pr_tab_over(fake, |state, key, github| {
        github.set_pending_review(Ok(er_github::PendingReview {
            review_id: Some(3),
            ..Default::default()
        }));
        let tab = er_service::wire_tab_key(key);
        assert_eq!(read_pending(state, tab).review_id, Some(3));
        github.set_pending_review(Ok(er_github::PendingReview::default()));
        let removed = send(
            state,
            "remove pending",
            Command::RemovePendingReviewComment {
                tab,
                comment_id: "c1".into(),
            },
        );
        assert!(removed.is_ok(), "{removed:?}");
        assert_eq!(read_pending(state, tab).review_id, None);
        assert_eq!(pending_reads(github), (2, 1));
    });
}
