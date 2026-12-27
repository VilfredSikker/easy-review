use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;

use er_core::config::InboxConfig;
use er_protocol::{ResourceKey, TaskJob};

use crate::app_records::inbox::{load_inbox_state, InboxState};
use crate::app_records::{AppOwner, SidebarOwner};

fn owner(login: Option<&str>) -> AppOwner {
    AppOwner::new(
        Default::default(),
        Default::default(),
        Default::default(),
        Arc::new(Mutex::new(login.map(Into::into))),
        InboxState::default(),
    )
}

fn in_storage(test: impl FnOnce()) {
    let tmp = tempfile::tempdir().unwrap();
    er_store::root::with_test_storage_root(tmp.path(), test);
}

fn task(id: &str, status: &str) -> TaskJob {
    TaskJob {
        id: id.into(),
        kind: "review".into(),
        label: "branch feature".into(),
        target_label: "feature".into(),
        scope: "branch".into(),
        repo_root: "/src/a".into(),
        branch_label: "feature".into(),
        pr_number: None,
        remote_repo: None,
        er_dir: "/er".into(),
        status: status.into(),
        error: None,
        started_at_ms: 0,
        finished_at_ms: Some(1),
        cost_usd_est: None,
    }
}

fn counting(owner: &AppOwner, shows: bool) -> Arc<AtomicUsize> {
    let shown = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&shown);
    owner.set_notifier(move |_| {
        count.fetch_add(1, Ordering::SeqCst);
        shows
    });
    shown
}

fn kinds(state: &InboxState) -> Vec<&str> {
    state.items.iter().map(|item| item.kind.as_str()).collect()
}

fn notified(owner: &AppOwner, id: &str) -> bool {
    owner.inbox.lock().unwrap().notified_item_ids.contains(id)
}

fn inbox_version(owner: &AppOwner) -> u64 {
    let versions = owner.versions().into_iter();
    let mut inbox = versions.filter(|(key, _)| *key == ResourceKey::Inbox);
    inbox.next().map_or(0, |(_, version)| version)
}

#[test]
fn what_the_sweep_files_survives_a_reload() {
    let prefs = InboxConfig::default();
    in_storage(|| {
        let bumps = owner(None).sweep_inbox(
            &er_github::FakeGitHub::default(),
            &prefs,
            Some(("acme/a".into(), "boom".into())),
        );
        assert_eq!(bumps, ["inbox_refresh_failed"]);
        assert_eq!(kinds(&load_inbox_state()), ["github_refresh_failed"]);
    });
    in_storage(|| {
        // A failed refresh takes in no GitHub notifications, so no `gh` runs.
        let bumps = owner(Some("me")).sweep_inbox(
            &er_github::FakeGitHub::default(),
            &prefs,
            Some(("acme/a".into(), "boom".into())),
        );
        assert_eq!(bumps, ["inbox_items"]);
        assert_eq!(kinds(&load_inbox_state()), ["github_refresh_failed"]);
    });
    in_storage(|| {
        assert!(owner(None).file_tasks(&prefs, &[task("t1", "done")]));
        assert_eq!(kinds(&load_inbox_state()), ["ai_review_done"]);
    });
}

/// A sweep and a task filing each move `inbox` before they answer, with no
/// publish between.
#[test]
fn the_sweep_and_the_filing_move_the_inbox_by_themselves() {
    in_storage(|| {
        let owner = owner(None);
        owner.read_inbox_prefs_from(|| Some(InboxConfig::default()));
        owner.publish();
        let before = inbox_version(&owner);

        owner.sweep_inbox(
            &er_github::FakeGitHub::default(),
            &InboxConfig::default(),
            Some(("acme/a".into(), "boom".into())),
        );
        let swept = inbox_version(&owner);
        assert!(swept > before, "the sweep did not move inbox");
        assert_eq!(owner.inbox().1.items.len(), 1);

        owner.file_tasks(&InboxConfig::default(), &[task("t1", "done")]);
        assert!(
            inbox_version(&owner) > swept,
            "the filing did not move inbox"
        );
    });
}

#[test]
fn an_item_is_shown_once() {
    in_storage(|| {
        let owner = owner(None);
        let shown = counting(&owner, true);
        let prefs = InboxConfig::default();
        assert!(owner.file_tasks(&prefs, &[task("t1", "done")]));
        assert_eq!(shown.load(Ordering::SeqCst), 1);

        owner.flush_notifications(&prefs);
        assert!(!owner.file_tasks(&prefs, &[task("t1", "done")]));
        assert_eq!(shown.load(Ordering::SeqCst), 1, "an item was shown twice");
        assert!(notified(&owner, "inbox-ai-t1-done"));
    });
}

/// A shown item's mark is saved by the filing that showed it, so a restart
/// does not show it again.
#[test]
fn a_shown_mark_is_saved_with_the_filing() {
    in_storage(|| {
        let owner = owner(None);
        let _shown = counting(&owner, true);
        assert!(owner.file_tasks(&InboxConfig::default(), &[task("t1", "done")]));
        let saved = load_inbox_state().notified_item_ids;
        assert!(
            saved.contains("inbox-ai-t1-done"),
            "the mark was not saved: {saved:?}"
        );
    });
}

/// The notifier runs after the filing loop has dropped its guard and takes
/// the inbox lock afresh, so a finished review never waits on its own lock.
#[test]
fn ai_review_done_inbox_notify_does_not_deadlock() {
    let tmp = tempfile::tempdir().unwrap();
    let storage = tmp.path().to_path_buf();
    let owner = Arc::new(owner(None));
    let _shown = counting(&owner, true);
    let (tx, rx) = mpsc::channel();
    let filer = Arc::clone(&owner);
    std::thread::spawn(move || {
        let file = || filer.file_tasks(&InboxConfig::default(), &[task("t1", "done")]);
        let _ = tx.send(er_store::root::with_test_storage_root(storage, file));
    });
    let filed = rx.recv_timeout(Duration::from_millis(500));
    assert_eq!(
        filed,
        Ok(true),
        "inbox notify path deadlocked (re-entrant lock on ai_review_done)"
    );
    assert_eq!(owner.inbox.lock().unwrap().items.len(), 1);
}

#[test]
fn disabled_notify_kind_is_not_marked_notified() {
    in_storage(|| {
        let owner = owner(None);
        let shown = counting(&owner, true);
        let mut prefs = InboxConfig::default();
        prefs.notify.ai_review_done = false;
        assert!(owner.file_tasks(&prefs, &[task("skip", "done")]));
        assert_eq!(shown.load(Ordering::SeqCst), 0);
        assert!(
            !notified(&owner, "inbox-ai-skip-done"),
            "disabled notify kinds must not be marked notified"
        );
    });
}

#[test]
fn failed_native_send_is_not_marked_notified() {
    in_storage(|| {
        let owner = owner(None);
        let shown = counting(&owner, false);
        assert!(owner.file_tasks(&InboxConfig::default(), &[task("fail-send", "done")]));
        assert_eq!(shown.load(Ordering::SeqCst), 1);
        assert!(
            !notified(&owner, "inbox-ai-fail-send-done"),
            "a failed native send must not be marked notified"
        );
    });
}

#[test]
fn flush_pending_respects_passed_prefs() {
    in_storage(|| {
        let owner = owner(None);
        assert!(owner.file_tasks(&InboxConfig::default(), &[task("flush-skip", "done")]));
        let shown = counting(&owner, true);

        let mut prefs = InboxConfig::default();
        prefs.notify.ai_review_done = false;
        owner.flush_notifications(&prefs);
        assert_eq!(shown.load(Ordering::SeqCst), 0);
        assert!(
            !notified(&owner, "inbox-ai-flush-skip-done"),
            "flush must honor the prefs it was given, not disk defaults"
        );

        owner.flush_notifications(&InboxConfig::default());
        assert_eq!(shown.load(Ordering::SeqCst), 1);
    });
}

fn my_open_pr() -> crate::app_records::sidebar::PrInfo {
    serde_json::from_value(serde_json::json!({
        "number": 7, "title": "T", "head_ref": "f", "state": "OPEN",
        "is_draft": false, "author": "me",
    }))
    .unwrap()
}

fn checks_calls_over_two_sweeps(error: er_github::GhError) -> usize {
    let github = er_github::FakeGitHub::default().with_pr_check_rollups(Err(error));
    let owner = owner(Some("me"));
    owner.cache_pr("acme/a", my_open_pr());
    let prefs = InboxConfig::default();
    owner.sweep_inbox(&github, &prefs, None);
    owner.sweep_inbox(&github, &prefs, None);
    github
        .calls()
        .iter()
        .filter(|call| call.starts_with("pr_check_rollups"))
        .count()
}

fn my_pr(number: u64) -> crate::app_records::sidebar::PrInfo {
    let mut pr = my_open_pr();
    pr.number = number;
    pr
}

#[test]
fn ci_for_every_authored_pr_is_one_rollup_call_per_repo() {
    in_storage(|| {
        let github = er_github::FakeGitHub::default().with_pr_check_rollups(Ok(vec![
            (7, Some("SUCCESS".into())),
            (8, Some("PENDING".into())),
            (9, None),
        ]));
        let owner = owner(Some("me"));
        for number in [7, 8, 9] {
            owner.cache_pr("acme/a", my_pr(number));
        }

        owner.sweep_inbox(&github, &InboxConfig::default(), None);

        let calls = github.calls();
        let rollups: Vec<&String> = calls
            .iter()
            .filter(|call| call.starts_with("pr_check_rollups"))
            .collect();
        assert_eq!(rollups.len(), 1, "{calls:?}");
        assert!(rollups[0].contains("numbers=[7, 8, 9]"), "{calls:?}");
        assert!(
            !calls
                .iter()
                .any(|call| call.starts_with("pr_checks_remote")),
            "no PR turned red, so no per-PR checks call: {calls:?}"
        );
        let inbox = owner.inbox.lock().unwrap();
        assert_eq!(inbox.ci_state["acme/a#7"].check_state, "success");
        assert_eq!(inbox.ci_state["acme/a#8"].check_state, "pending");
        assert_eq!(inbox.ci_state["acme/a#9"].check_state, "unknown");
    });
}

#[test]
fn a_pr_that_turns_red_reads_its_failing_check_names_once() {
    in_storage(|| {
        let github = er_github::FakeGitHub::default()
            .with_pr_check_rollups(Ok(vec![(7, Some("FAILURE".into()))]))
            .with_pr_checks_remote(Ok(vec![er_github::CheckRun {
                name: "test".into(),
                status: "COMPLETED".into(),
                conclusion: "FAILURE".into(),
                ..Default::default()
            }]));
        let owner = owner(Some("me"));
        owner.cache_pr("acme/a", my_open_pr());

        owner.sweep_inbox(&github, &InboxConfig::default(), None);

        let inbox = owner.inbox.lock().unwrap();
        assert_eq!(inbox.ci_state["acme/a#7"].check_state, "failure");
        assert_eq!(
            inbox.ci_state["acme/a#7"].failing_checks,
            vec!["test".to_string()]
        );
        let calls = github.calls();
        assert_eq!(
            calls
                .iter()
                .filter(|call| call.starts_with("pr_checks_remote"))
                .count(),
            1,
            "{calls:?}"
        );
    });
}

fn failing_test_check() -> er_github::CheckRun {
    er_github::CheckRun {
        name: "test".into(),
        status: "COMPLETED".into(),
        conclusion: "FAILURE".into(),
        ..Default::default()
    }
}

fn names_calls(github: &er_github::FakeGitHub) -> usize {
    github
        .calls()
        .iter()
        .filter(|call| call.starts_with("pr_checks_remote"))
        .count()
}

#[test]
fn failing_check_names_that_could_not_be_read_are_read_on_the_next_sweep() {
    in_storage(|| {
        let github = er_github::FakeGitHub::default()
            .with_pr_check_rollups(Ok(vec![(7, Some("FAILURE".into()))]))
            .with_pr_checks_remote(Err(er_github::GhError::RateLimited {
                reset_epoch_secs: None,
                kind: er_github::RateKind::Exhausted,
                message: String::new(),
            }));
        let owner = owner(Some("me"));
        owner.cache_pr("acme/a", my_open_pr());
        let prefs = InboxConfig::default();

        owner.sweep_inbox(&github, &prefs, None);
        assert!(owner.inbox.lock().unwrap().ci_state["acme/a#7"]
            .failing_checks
            .is_empty());

        let github = github.with_pr_checks_remote(Ok(vec![failing_test_check()]));
        owner.sweep_inbox(&github, &prefs, None);

        let inbox = owner.inbox.lock().unwrap();
        assert_eq!(inbox.ci_state["acme/a#7"].check_state, "failure");
        assert_eq!(
            inbox.ci_state["acme/a#7"].failing_checks,
            vec!["test".to_string()]
        );
        assert_eq!(names_calls(&github), 2);
    });
}

#[test]
fn a_red_pr_rereads_its_failing_check_names_when_its_head_moves() {
    in_storage(|| {
        let github = er_github::FakeGitHub::default()
            .with_pr_check_rollups(Ok(vec![(7, Some("FAILURE".into()))]))
            .with_pr_checks_remote(Ok(vec![failing_test_check()]));
        let owner = owner(Some("me"));
        let mut pr = my_open_pr();
        pr.head_oid = "aaa".into();
        owner.cache_pr("acme/a", pr.clone());
        let prefs = InboxConfig::default();

        owner.sweep_inbox(&github, &prefs, None);
        owner.sweep_inbox(&github, &prefs, None);
        assert_eq!(names_calls(&github), 1);

        pr.head_oid = "bbb".into();
        owner.cache_pr("acme/a", pr);
        owner.sweep_inbox(&github, &prefs, None);
        assert_eq!(names_calls(&github), 2);
    });
}

#[test]
fn a_checks_failure_waits_out_the_ci_ttl_and_a_rate_limit_does_not() {
    in_storage(|| {
        let failed = er_github::GhError::NotFound {
            message: "gone".into(),
        };
        assert_eq!(checks_calls_over_two_sweeps(failed), 1);
    });
    in_storage(|| {
        let limited = er_github::GhError::RateLimited {
            reset_epoch_secs: None,
            kind: er_github::RateKind::Exhausted,
            message: String::new(),
        };
        assert_eq!(checks_calls_over_two_sweeps(limited), 2);
    });
}

#[test]
fn a_pr_that_fails_again_after_passing_files_a_new_item_and_notifies() {
    in_storage(|| {
        let owner = owner(Some("me"));
        let shown = counting(&owner, true);
        let prefs = InboxConfig::default();
        let mut pr = my_open_pr();
        for (head, rollup) in [("aaa", "FAILURE"), ("bbb", "SUCCESS"), ("ccc", "FAILURE")] {
            std::thread::sleep(Duration::from_millis(2));
            pr.head_oid = head.into();
            owner.cache_pr("acme/a", pr.clone());
            let github = er_github::FakeGitHub::default()
                .with_pr_check_rollups(Ok(vec![(7, Some(rollup.into()))]))
                .with_pr_checks_remote(Ok(vec![failing_test_check()]));
            owner.sweep_inbox(&github, &prefs, None);
            owner.inbox.lock().unwrap().mark_all_read(1);
        }

        let inbox = owner.inbox.lock().unwrap();
        let failures = kinds(&inbox)
            .into_iter()
            .filter(|kind| *kind == "ci_failed");
        assert_eq!(failures.count(), 2, "{:?}", kinds(&inbox));
        assert_eq!(shown.load(Ordering::SeqCst), 2);
    });
}
