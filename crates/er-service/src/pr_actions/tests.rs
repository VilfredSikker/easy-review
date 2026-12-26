use std::sync::Arc;
use std::time::Duration;

use er_github::actions::MergeMethod;
use er_github::ports::Ports;
use er_github::FakeGitHub;

use super::*;
use crate::protocol::Command;

fn fake() -> FakeGitHub {
    FakeGitHub::default()
}

#[test]
fn requests_deserialize_from_the_frontend_shape() {
    let merge: PrActionRequest = serde_json::from_str(
        r#"{"kind":"merge","method":"squash","expected_head":"abc","delete_branch":true}"#,
    )
    .unwrap();
    assert_eq!(
        merge,
        PrActionRequest::Merge {
            method: MergeMethod::Squash,
            auto: false,
            admin: false,
            expected_head: "abc".into(),
            delete_branch: true,
        }
    );
    let bypass: PrActionRequest = serde_json::from_str(
        r#"{"kind":"merge","method":"squash","admin":true,"expected_head":"abc"}"#,
    )
    .unwrap();
    assert!(matches!(
        bypass,
        PrActionRequest::Merge {
            admin: true,
            auto: false,
            ..
        }
    ));
    let update: PrActionRequest =
        serde_json::from_str(r#"{"kind":"update_branch","rebase":true}"#).unwrap();
    assert_eq!(update, PrActionRequest::UpdateBranch { rebase: true });
    for (json, want) in [
        (r#"{"kind":"close"}"#, PrActionRequest::Close),
        (r#"{"kind":"reopen"}"#, PrActionRequest::Reopen),
        (r#"{"kind":"mark_ready"}"#, PrActionRequest::MarkReady),
        (
            r#"{"kind":"convert_to_draft"}"#,
            PrActionRequest::ConvertToDraft,
        ),
        (r#"{"kind":"delete_branch"}"#, PrActionRequest::DeleteBranch),
        (
            r#"{"kind":"restore_branch"}"#,
            PrActionRequest::RestoreBranch,
        ),
        (
            r#"{"kind":"disable_auto_merge"}"#,
            PrActionRequest::DisableAutoMerge,
        ),
    ] {
        assert_eq!(serde_json::from_str::<PrActionRequest>(json).unwrap(), want);
    }
}

#[test]
fn target_must_match_the_active_pr() {
    let target = PrRef {
        owner: "Org".into(),
        repo: "Repo".into(),
        number: 7,
    };
    assert!(matches(&target, "org", "repo", 7));
    // Same number, another repo: the confirm was built for a different PR.
    assert!(!matches(&target, "org", "other", 7));
    assert!(!matches(&target, "org", "repo", 8));
}

#[test]
fn branch_is_deleted_only_once_the_merge_has_landed() {
    assert_eq!(merged_now(Ok("MERGED".into())), Ok(true));
    // Merge queue: gh enqueued the PR; deleting now would drop it.
    assert_eq!(merged_now(Ok("OPEN".into())), Ok(false));
    let err = merged_now(Err(anyhow::anyhow!("timeout"))).unwrap_err();
    assert!(err.contains("branch was kept"), "{err}");
}

#[test]
fn unknown_merge_method_is_rejected_at_the_boundary() {
    let json = r#"{"kind":"merge","method":"fast-forward","expected_head":"abc"}"#;
    assert!(serde_json::from_str::<PrActionRequest>(json).is_err());
}

#[test]
fn branch_of_an_open_pr_is_never_deleted() {
    assert!(not_open("OPEN").is_err());
    assert!(not_open("MERGED").is_ok());
    assert!(not_open("CLOSED").is_ok());
}

#[test]
fn merge_without_expected_head_is_rejected_at_the_boundary() {
    assert!(
        serde_json::from_str::<PrActionRequest>(r#"{"kind":"merge","method":"merge"}"#).is_err()
    );
}

fn fork_status(state: &str) -> GithubStatusRecord {
    let mut s = open_status();
    s.state = state.into();
    s.is_cross_repository = true;
    s.head_oid = "abc".into();
    s
}

#[test]
fn branch_actions_on_a_fork_pr_are_refused_before_any_gh_call() {
    // The base repo may hold an unrelated branch with the fork's branch
    // name; deleting it there would destroy someone else's work.
    let merged = fork_status("MERGED");
    let github = fake();
    for action in [
        PrActionRequest::DeleteBranch,
        PrActionRequest::RestoreBranch,
    ] {
        let err = perform(&github, &action, "o", "r", 1, Some(&merged)).unwrap_err();
        assert!(err.contains("fork"), "{err}");
    }
    assert_eq!(github.calls(), Vec::<String>::new());
}

#[test]
fn merge_with_delete_on_a_fork_pr_is_refused_before_merging() {
    let open = fork_status("OPEN");
    let merge = PrActionRequest::Merge {
        method: MergeMethod::Merge,
        auto: false,
        admin: false,
        expected_head: "abc".into(),
        delete_branch: true,
    };
    let err = perform(&fake(), &merge, "o", "r", 1, Some(&open)).unwrap_err();
    // Not "Merged, but …": the refusal came before the merge ran.
    assert!(err.contains("fork") && !err.contains("Merged"), "{err}");
}

fn open_status() -> GithubStatusRecord {
    serde_json::from_value(serde_json::json!({
        "owner": "o", "repo": "r", "number": 1, "url": "", "state": "OPEN",
        "is_draft": false, "title": "", "body": "", "author": "",
        "head_ref": "feat/x", "base_ref": "main", "labels": [], "checks": [],
        "comments_count": 0, "reviews_count": 0,
        "recent_comments": [], "recent_reviews": [], "last_updated": null
    }))
    .unwrap()
}

#[test]
fn deleting_an_open_prs_branch_is_refused_before_any_gh_call() {
    let status = open_status();
    let action = PrActionRequest::DeleteBranch;
    let err = perform(&fake(), &action, "o", "r", 1, Some(&status)).unwrap_err();
    assert!(err.contains("before deleting"), "{err}");
}

/// The merge is pinned to the head of the diff the page showed (ADR
/// 0040), whatever head the status cache holds.
#[test]
fn a_merge_pins_the_head_the_page_showed() {
    let mut status = open_status();
    status.head_oid = "cached-head".into();
    let merge = PrActionRequest::Merge {
        method: MergeMethod::Squash,
        auto: false,
        admin: false,
        expected_head: "page-head".into(),
        delete_branch: false,
    };
    let sent = std::cell::RefCell::new(Vec::new());
    let record = |action: PrAction| {
        sent.borrow_mut().push(action);
        Ok(())
    };
    assert_eq!(
        perform_with(&fake(), &merge, "o", "r", 1, Some(&status), &record),
        Ok(())
    );
    let pinned = PrAction::Merge {
        method: MergeMethod::Squash,
        auto: false,
        admin: false,
        head_oid: "page-head".into(),
    };
    assert_eq!(sent.into_inner(), vec![pinned]);
}

#[test]
fn branch_actions_need_loaded_status() {
    let action = PrActionRequest::RestoreBranch;
    let err = perform(&fake(), &action, "o", "r", 1, None).unwrap_err();
    assert!(err.contains("not loaded"), "{err}");
}

/// The action runs on an effect thread, through the workspace's port: the
/// guard panics a port call on the actor thread, which would answer
/// `Disconnected`.
#[test]
fn a_pr_action_runs_through_the_port_off_the_actor() {
    let github = Arc::new(fake().with_run_pr_action(Ok(())));
    let port: Arc<dyn GitHub> = github.clone();
    let handle = crate::spawn(WorkspaceDeps::new(Ports::with_github(port)));
    let pr = PrRef {
        owner: "acme".into(),
        repo: "widgets".into(),
        number: 7,
    };
    let command = Command::RunGithubPrAction {
        pr,
        action: PrActionRequest::Close,
        cached: None,
    };
    let reply = handle.send_and_wait_with(command, Duration::from_secs(5));
    assert_eq!(reply, Ok(Reply::Acknowledged));
    assert_eq!(
        github.calls(),
        vec![r#"run_pr_action(owner="acme", repo="widgets", number=7, action=Close)"#.to_string()]
    );
}

/// A failed call answers the port's text as it is, which the desktop shows.
#[test]
fn a_failed_pr_action_answers_its_text() {
    let github = Arc::new(fake().with_pr_state(Ok("OPEN".into())));
    let port: Arc<dyn GitHub> = github.clone();
    let handle = crate::spawn(WorkspaceDeps::new(Ports::with_github(port)));
    let pr = PrRef {
        owner: "acme".into(),
        repo: "widgets".into(),
        number: 7,
    };
    let mut closed = open_status();
    closed.state = "CLOSED".into();
    let command = Command::RunGithubPrAction {
        pr,
        action: PrActionRequest::DeleteBranch,
        cached: Some(Box::new(closed)),
    };
    let reply = handle.send_and_wait_with(command, Duration::from_secs(5));
    assert_eq!(
        reply,
        Err(WorkspaceError::Failed(
            "Close or merge the PR before deleting its branch.".into()
        ))
    );
}
