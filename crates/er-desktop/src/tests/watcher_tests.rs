use er_service::test_support::{er_core, er_git, er_github};
use std::path::Path;
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

use er_core::tab_identity::DiffMode;
use er_service::front_end::tabs_record::{TabDescriptor, TabKind};
use er_service::front_end::TabKey;
use er_service::{AppCommand, Command, TabContent};

use super::diff_resource_tests::{state_over, with_storage};
use super::ReviewFlowTestDir;
use crate::resources::content_routes;
use crate::service::actor_key;
use crate::state::DesktopState;
use crate::watcher;

const WAIT: Duration = Duration::from_secs(20);

#[cfg(test)]
pub(super) fn git(dir: &Path, args: &[&str]) -> String {
    let out = std::process::Command::new("git")
        .args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap_or_else(|e| panic!("git {args:?}: {e}"));
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn repo(dir: &ReviewFlowTestDir) -> std::path::PathBuf {
    let root = dir.path().join("repo");
    std::fs::create_dir_all(&root).unwrap_or_else(|e| panic!("repo dir: {e}"));
    git(&root, &["init", "-q", "-b", "main"]);
    std::fs::write(root.join("a.txt"), "one\n").unwrap_or_else(|e| panic!("{e}"));
    git(&root, &["add", "a.txt"]);
    git(&root, &["commit", "-q", "-m", "a"]);
    git(&root, &["branch", "feature"]);
    git(&root, &["checkout", "-q", "feature"]);
    std::fs::write(root.join("b.txt"), "two\n").unwrap_or_else(|e| panic!("{e}"));
    git(&root, &["add", "b.txt"]);
    git(&root, &["commit", "-q", "-m", "b"]);
    git(&root, &["checkout", "-q", "main"]);
    canonical(&root)
}

pub(super) fn canonical(path: &Path) -> std::path::PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn real_state(dir: &ReviewFlowTestDir) -> DesktopState {
    state_over(dir, er_github::Ports::cli())
}

fn branch_view(root: &Path) -> TabDescriptor {
    TabDescriptor {
        kind: TabKind::LocalBranch,
        branch: Some("feature".into()),
        base_ref: Some("main".into()),
        ..content_routes::working_tab(root.to_string_lossy().into_owned())
    }
}

fn load(state: &DesktopState, tab: &TabDescriptor, mode: DiffMode) -> TabKey {
    let added = state
        .service
        .registry()
        .send(AppCommand::NewTab { tab: tab.clone() });
    assert!(added.is_ok(), "{added:?}");
    let key = state.service.registry().tabs_view().active;
    let key = key.unwrap_or_else(|| panic!("no active tab"));
    let load = Command::LoadTab {
        key,
        tab: tab.clone(),
        mode: Some(mode),
    };
    let loaded = state.service.send_and_wait(&actor_key(tab), load);
    assert!(loaded.is_ok(), "{loaded:?}");
    key
}

fn content(state: &DesktopState, key: TabKey, tab: &TabDescriptor) -> std::sync::Arc<TabContent> {
    state
        .service
        .tab_content(key, tab)
        .unwrap_or_else(|| panic!("no content"))
}

fn paths(content: &TabContent) -> Vec<String> {
    content.diff.files.iter().map(|f| f.path.clone()).collect()
}

fn wait_until(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + WAIT;
    while !done() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn a_branch_checked_out_in_a_linked_worktree_loads_that_worktree() {
    with_storage(|dir| {
        let root = repo(dir);
        let wt = dir.path().join("wt");
        git(
            &root,
            &["worktree", "add", "-q", &wt.to_string_lossy(), "feature"],
        );
        let wt = canonical(&wt);
        std::fs::write(wt.join("a.txt"), "edited\n").unwrap_or_else(|e| panic!("{e}"));
        let unstaged = git(&wt, &["diff", "--name-only"]);
        let branch = git(&root, &["diff", "--name-only", "main...feature"]);
        assert_ne!(unstaged, branch, "the fixture's two diffs agree");

        let state = real_state(dir);
        let tab = branch_view(&root);
        let key = load(&state, &tab, DiffMode::Unstaged);
        let loaded = content(&state, key, &tab);
        let checkout = loaded
            .tab
            .checkout_root
            .as_deref()
            .map(|r| canonical(Path::new(r)));
        assert_eq!(
            checkout,
            Some(wt.clone()),
            "the load left the checkout root unset"
        );

        assert_eq!(paths(&loaded), unstaged.lines().collect::<Vec<_>>());
        assert_eq!(paths(&loaded), ["a.txt"]);
    });
}

#[test]
fn a_branch_checked_out_after_the_load_is_followed() {
    with_storage(|dir| {
        let root = repo(dir);
        let state = real_state(dir);
        let tab = branch_view(&root);
        let key = load(&state, &tab, DiffMode::Branch);
        assert_eq!(content(&state, key, &tab).tab.checkout_root, None);

        let wt = dir.path().join("wt");
        git(
            &root,
            &["worktree", "add", "-q", &wt.to_string_lossy(), "feature"],
        );
        let ports = er_github::Ports::cli();
        let mut follower = watcher::Follower::default();
        let watched = follower.next(&state.service, &*ports.git);
        let target = watched.and_then(|w| w.target());
        let wt = canonical(&wt);
        assert_eq!(
            target.map(|(branch, root)| (branch, canonical(Path::new(&root)))),
            Some(("feature".to_string(), wt.clone()))
        );
        wait_until("the reload onto the worktree", || {
            let root = content(&state, key, &tab).tab.checkout_root.clone();
            root.is_some_and(|r| canonical(Path::new(&r)) == wt)
        });
    });
}

#[test]
fn a_file_change_refreshes_the_watched_content_and_clears_its_marks() {
    with_storage(|dir| {
        let root = repo(dir);
        std::fs::write(root.join("a.txt"), "first\n").unwrap_or_else(|e| panic!("{e}"));
        let state = real_state(dir);
        let tab = content_routes::working_tab(root.to_string_lossy().into_owned());
        let key = load(&state, &tab, DiffMode::Unstaged);
        let marked =
            content_routes::write_keyed(&state, super::active_key(&state), None, |context| {
                Command::MarkReviewed {
                    context,
                    path: "a.txt".into(),
                    reviewed: true,
                }
            });
        assert!(marked.is_ok(), "{marked:?}");
        let before = content(&state, key, &tab);
        assert!(before.reviewed.marks.contains_key("a.txt"));
        let diff_before = crate::resources::diff::published_version(&state, key, &tab);

        let ports = er_github::Ports::cli();
        let mut follower = watcher::Follower::default();
        let watched = follower.next(&state.service, &*ports.git);
        assert_eq!(watched.map(|w| w.key), Some(key));
        std::fs::write(root.join("a.txt"), "second\n").unwrap_or_else(|e| panic!("{e}"));
        assert!(
            follower.on_change(&state.service),
            "the change posted no refresh"
        );

        wait_until("the refresh", || {
            content(&state, key, &tab).reviewed.revision > before.reviewed.revision
        });
        let after = content(&state, key, &tab);
        assert!(!after.reviewed.marks.contains_key("a.txt"), "the mark held");
        let diff_after = crate::resources::diff::published_version(&state, key, &tab);
        assert!(diff_after > diff_before, "diff(tab) did not move");
    });
}

#[test]
fn the_watcher_target_is_chosen_from_the_registry() {
    with_storage(|dir| {
        let root = repo(dir);
        let state = real_state(dir);
        let tab = content_routes::working_tab(root.to_string_lossy().into_owned());
        let key = load(&state, &tab, DiffMode::Branch);
        let (tx, rx) = mpsc::channel();
        let service = std::sync::Arc::clone(&state.service);
        std::thread::spawn(move || {
            let ports = er_github::Ports::cli();
            let _ = tx.send(watcher::Follower::default().next(&service, &*ports.git));
        });
        let watched = rx
            .recv_timeout(Duration::from_secs(5))
            .unwrap_or_else(|_| panic!("the watcher never chose"));
        assert_eq!(watched.map(|w| w.key), Some(key));
    });
}

#[test]
fn the_watcher_takes_the_follower_target() {
    let source = include_str!("../watcher.rs");
    let start = source
        .find("fn run_active_branch_watcher(")
        .unwrap_or_else(|| panic!("no watcher"));
    let body = source.get(start..).unwrap_or_default();
    let body = body.split_once("\n}\n").map_or(body, |(body, _)| body);
    let flag_on = body
        .find("let desired =")
        .unwrap_or_else(|| panic!("no target"));
    let choice = body.get(flag_on..).unwrap_or_default();
    let choice = choice.split_once(';').map_or(choice, |(choice, _)| choice);
    assert!(
        choice.contains(".next(&watcher_service"),
        "the watcher does not take the follower's target"
    );
    assert!(
        body.contains("follower.on_change(&watcher_service)"),
        "a file change does not refresh the content"
    );
}

fn diff_of(state: &DesktopState, key: TabKey, tab: &TabDescriptor) -> er_protocol::TabDiff {
    er_service::diff_resource(
        &content(state, key, tab),
        &er_service::DiffInputs::default(),
    )
}

fn rev_parse(dir: &Path, rev: &str) -> String {
    git(dir, &["rev-parse", rev]).trim().to_string()
}

fn post(state: &DesktopState, tips: er_service::RemoteTips) {
    let target = watcher::probe_target(&state.service).unwrap_or_else(|| panic!("no target"));
    assert!(
        watcher::post_tips(&state.service, &target, tips),
        "the tips were not posted"
    );
}

fn main_view(state: &DesktopState, root: &Path) -> (TabKey, TabDescriptor) {
    let tab = TabDescriptor {
        base_ref: Some("main".into()),
        ..content_routes::working_tab(root.to_string_lossy().into_owned())
    };
    (load(state, &tab, DiffMode::Branch), tab)
}

#[test]
fn a_remote_tip_move_lights_the_base_mark_until_the_tip_is_the_base() {
    with_storage(|dir| {
        let root = repo(dir);
        git(&root, &["checkout", "-q", "-b", "upstream"]);
        std::fs::write(root.join("c.txt"), "three\n").unwrap_or_else(|e| panic!("{e}"));
        git(&root, &["add", "c.txt"]);
        git(&root, &["commit", "-q", "-m", "c"]);
        git(&root, &["checkout", "-q", "main"]);
        let (base, tip) = (rev_parse(&root, "main"), rev_parse(&root, "upstream"));
        let state = real_state(dir);
        let (key, tab) = main_view(&state, &root);
        assert_eq!(diff_of(&state, key, &tab).base_behind, None);
        let before = crate::resources::diff::published_version(&state, key, &tab);

        let moved = er_service::RemoteTips {
            base_tip: Some(tip.clone()),
            pr_head: None,
        };
        post(&state, moved);
        let lit = er_protocol::BaseBehind {
            built_from_oid: base.clone(),
            latest_oid: tip,
            commits_behind: Some(1),
        };
        wait_until("the stale mark", || {
            diff_of(&state, key, &tab).base_behind.as_ref() == Some(&lit)
        });
        let after = crate::resources::diff::published_version(&state, key, &tab);
        assert!(after > before, "diff(tab) did not move");

        let back = er_service::RemoteTips {
            base_tip: Some(base),
            pr_head: None,
        };
        post(&state, back);
        wait_until("the mark to clear", || {
            diff_of(&state, key, &tab).base_behind.is_none()
        });
    });
}

#[test]
fn the_divergence_counts_the_checkout_against_the_pr_head() {
    with_storage(|dir| {
        let root = repo(dir);
        let pr_head = rev_parse(&root, "main");
        git(&root, &["checkout", "-q", "feature"]);
        std::fs::write(root.join("a.txt"), "edited\n").unwrap_or_else(|e| panic!("{e}"));
        let state = real_state(dir);
        let (key, tab) = main_view(&state, &root);
        assert_eq!(diff_of(&state, key, &tab).local_branch_divergence, None);

        let tips = er_service::RemoteTips {
            base_tip: None,
            pr_head: Some(pr_head.clone()),
        };
        post(&state, tips.clone());
        let mut divergence = er_protocol::BranchDivergence {
            pr_head_oid: pr_head,
            ahead: Some(1),
            unstaged_files: 1,
        };
        wait_until("the divergence", || {
            diff_of(&state, key, &tab).local_branch_divergence.as_ref() == Some(&divergence)
        });

        git(&root, &["commit", "-q", "-am", "local"]);
        post(&state, tips);
        divergence.ahead = Some(2);
        divergence.unstaged_files = 0;
        wait_until("the count after a commit", || {
            let held = diff_of(&state, key, &tab).local_branch_divergence;
            held.is_some_and(|held| held.ahead == divergence.ahead)
        });
    });
}

#[test]
fn the_probe_finds_the_prs_head_by_number_then_by_branch() {
    let pr = |number: u64, head_ref: &str, head_oid: &str| {
        let pr = serde_json::json!({
            "number": number, "title": "", "head_ref": head_ref, "head_oid": head_oid,
            "state": "OPEN", "is_draft": false, "author": "",
        });
        serde_json::from_value(pr).unwrap_or_else(|e| panic!("{e}"))
    };
    let lists = std::collections::HashMap::from([(
        "acme/w".to_string(),
        vec![pr(1, "topic", "h1"), pr(2, "feature", "h2")],
    )]);
    let target = |pr_number: Option<u64>, branch: Option<&str>| watcher::ProbeTarget {
        key: TabKey::next(),
        tab: content_routes::working_tab("/repo".into()),
        repo_root: "/repo".into(),
        base: None,
        remote: Some("acme/w".into()),
        pr_number,
        branch: branch.map(str::to_string),
        tips: er_service::RemoteTips::default(),
    };
    assert_eq!(
        watcher::pr_head(&lists, &target(Some(1), Some("feature"))).as_deref(),
        Some("h1")
    );
    assert_eq!(
        watcher::pr_head(&lists, &target(None, Some("feature"))).as_deref(),
        Some("h2")
    );
    assert_eq!(watcher::pr_head(&lists, &target(None, Some("other"))), None);
}

#[test]
fn the_probe_target_is_chosen_from_the_registry() {
    with_storage(|dir| {
        let root = repo(dir);
        let state = real_state(dir);
        let (key, _) = main_view(&state, &root);
        let (tx, rx) = mpsc::channel();
        let service = std::sync::Arc::clone(&state.service);
        std::thread::spawn(move || {
            let _ = tx.send(watcher::probe_target(&service));
        });
        let target = rx
            .recv_timeout(Duration::from_secs(5))
            .unwrap_or_else(|_| panic!("the probe never chose"));
        let target = target.unwrap_or_else(|| panic!("no target"));
        assert_eq!((target.key, target.base.as_deref()), (key, Some("main")));
    });
}

#[test]
fn the_probe_never_reads_the_app() {
    let source = include_str!("../watcher.rs");
    let start = source
        .find("fn spawn_base_probe(")
        .unwrap_or_else(|| panic!("no probe"));
    let body = source.get(start..).unwrap_or_default();
    let body = body.split_once("\n}\n").map_or(body, |(body, _)| body);
    assert!(body.contains("probe_target(&service)"));
    for app in ["App", "app_arc", "try_lock"] {
        assert!(!body.contains(app), "the probe reads {app}");
    }
}

type Answer = mpsc::Sender<Result<er_service::Reply, er_service::WorkspaceError>>;

fn moved() -> Result<er_service::Reply, er_service::WorkspaceError> {
    let message = "the tab changed while it loaded; refresh it again".to_string();
    assert!(er_service::refused_as_moved(&message));
    Err(er_service::WorkspaceError::Failed(message))
}

fn landed() -> Result<er_service::Reply, er_service::WorkspaceError> {
    Ok(er_service::Reply::ReviewedChanged { changed: 0 })
}

fn recorder() -> (watcher::SendRefresh, Arc<Mutex<Vec<Answer>>>) {
    let sent: Arc<Mutex<Vec<Answer>>> = Arc::default();
    let record = Arc::clone(&sent);
    let send: watcher::SendRefresh = Arc::new(move || {
        let (tx, rx) = mpsc::channel();
        record.lock().unwrap_or_else(|e| panic!("{e}")).push(tx);
        rx
    });
    (send, sent)
}

fn answer(
    sent: &Mutex<Vec<Answer>>,
    nth: usize,
    reply: Result<er_service::Reply, er_service::WorkspaceError>,
) {
    let tx = sent.lock().unwrap_or_else(|e| panic!("{e}"))[nth].clone();
    let _ = tx.send(reply);
}

fn sent_count(sent: &Mutex<Vec<Answer>>) -> usize {
    sent.lock().unwrap_or_else(|e| panic!("{e}")).len()
}

fn waiter(refreshes: &Arc<watcher::Refreshes>, key: TabKey) -> mpsc::Receiver<u8> {
    let refreshes = Arc::clone(refreshes);
    let (done, finished) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = done.send(refreshes.wait(key));
    });
    finished
}

#[test]
fn a_burst_of_refused_refreshes_posts_its_events_and_at_most_three_resends() {
    let refreshes = Arc::new(watcher::Refreshes::default());
    let (send, sent) = recorder();
    let key = TabKey::next();
    assert!(refreshes.post(key, Arc::clone(&send)));
    let waiter = waiter(&refreshes, key);
    wait_until("the waiter to take the first reply", || {
        refreshes.awaiting(key)
    });
    for _ in 1..10 {
        assert!(!refreshes.post(key, Arc::clone(&send)));
    }
    answer(&sent, 0, moved());
    for nth in 1..=4 {
        wait_until("the pending refresh or a resend", || {
            sent_count(&sent) == nth + 1
        });
        answer(&sent, nth, moved());
    }
    let resent = waiter
        .recv_timeout(WAIT)
        .unwrap_or_else(|e| panic!("the waiter did not finish: {e}"));
    assert_eq!((resent, sent_count(&sent)), (3, 5));
}

#[test]
fn changes_during_a_refresh_wait_for_it_and_send_one_more() {
    let refreshes = Arc::new(watcher::Refreshes::default());
    let (send, sent) = recorder();
    let key = TabKey::next();
    assert!(refreshes.post(key, Arc::clone(&send)));
    for _ in 1..20 {
        assert!(!refreshes.post(key, Arc::clone(&send)));
    }
    assert_eq!(sent_count(&sent), 1, "one refresh runs at a time");

    let waiter = waiter(&refreshes, key);
    answer(&sent, 0, landed());
    wait_until("the pending refresh", || sent_count(&sent) == 2);
    answer(&sent, 1, landed());
    let resent = waiter
        .recv_timeout(WAIT)
        .unwrap_or_else(|e| panic!("the waiter did not finish: {e}"));
    assert_eq!((resent, sent_count(&sent)), (0, 2));
}

#[test]
fn a_tab_that_holds_still_is_not_resolved_on_every_turn() {
    with_storage(|dir| {
        let (ports, git) = held_ports(Arc::default(), mpsc::channel().0);
        let state = state_over(dir, ports);
        let root = dir.path().join("repo");
        std::fs::create_dir_all(&root).unwrap_or_else(|e| panic!("{e}"));
        let tab = content_routes::working_tab(root.to_string_lossy().into_owned());
        let key = load(&state, &tab, DiffMode::Branch);
        let lookups = || {
            let calls = git.calls();
            calls
                .iter()
                .filter(|call| call.starts_with("current_branch("))
                .count()
        };
        let before = lookups();
        let mut follower = watcher::Follower::default();
        for _ in 0..10 {
            let watched = follower.next(&state.service, &*git);
            assert_eq!(watched.map(|w| w.key), Some(key));
        }
        assert_eq!(lookups() - before, 1);
    });
}

#[test]
fn a_refresh_superseded_before_its_refusal_is_not_resent() {
    let refreshes = Arc::new(watcher::Refreshes::default());
    let (send, sent) = recorder();
    let key = TabKey::next();
    assert!(refreshes.post(key, Arc::clone(&send)));
    let waiter = waiter(&refreshes, key);
    wait_until("the waiter to take the first reply", || {
        refreshes.awaiting(key)
    });
    assert!(!refreshes.post(key, Arc::clone(&send)));
    answer(&sent, 0, moved());
    wait_until("the pending refresh", || sent_count(&sent) == 2);
    answer(&sent, 1, landed());
    let resent = waiter
        .recv_timeout(WAIT)
        .unwrap_or_else(|e| panic!("the waiter did not finish: {e}"));
    assert_eq!((resent, sent_count(&sent)), (0, 2));
    assert!(
        refreshes.post(key, send),
        "a later refresh starts a new waiter"
    );
}

fn held_ports(
    hold: Arc<Mutex<Option<mpsc::Receiver<()>>>>,
    entered: mpsc::Sender<()>,
) -> (er_github::Ports, Arc<er_git::FakeGit>) {
    let entered = Mutex::new(entered);
    let git = Arc::new(
        er_git::FakeGit::default()
            .with_current_branch(Ok("feature".to_string()))
            .with_detect_base_branch(Ok("main".to_string()))
            .with_diff_shortstat((0, 0, 0))
            .with_diff_raw(Ok(String::new()))
            .with_is_merge_in_progress(false)
            .with_diff_raw_hook(move || {
                let held = hold.lock().unwrap_or_else(|e| panic!("{e}")).take();
                if let Some(release) = held {
                    let _ = entered.lock().unwrap_or_else(|e| panic!("{e}")).send(());
                    let _ = release.recv();
                }
            }),
    );
    let github: Arc<dyn er_github::GitHub> = Arc::new(er_github::FakeGitHub::default());
    let ports = er_github::Ports {
        git: Arc::clone(&git) as Arc<dyn er_service::front_end::Git>,
        github,
    };
    (ports, git)
}

fn diff_fetches(git: &er_git::FakeGit) -> usize {
    git.calls()
        .iter()
        .filter(|call| call.starts_with("diff_raw("))
        .count()
}

#[test]
fn a_watcher_refresh_moved_by_a_switch_is_sent_again() {
    with_storage(|dir| {
        let hold: Arc<Mutex<Option<mpsc::Receiver<()>>>> = Arc::default();
        let (entered_tx, entered) = mpsc::channel();
        let (ports, git) = held_ports(Arc::clone(&hold), entered_tx);
        let state = state_over(dir, ports);
        let root = dir.path().join("repo");
        std::fs::create_dir_all(&root).unwrap_or_else(|e| panic!("{e}"));
        let tab = content_routes::working_tab(root.to_string_lossy().into_owned());
        let key = load(&state, &tab, DiffMode::Branch);
        let before = diff_fetches(&git);

        let (release, held) = mpsc::channel();
        *hold.lock().unwrap_or_else(|e| panic!("{e}")) = Some(held);
        assert!(watcher::refresh(&state.service, key, &tab, true));
        entered
            .recv_timeout(WAIT)
            .unwrap_or_else(|e| panic!("the refresh never fetched: {e}"));
        let switch = Command::SetDiffMode {
            key,
            mode: DiffMode::Unstaged,
            pr_number: None,
        };
        let switched = state.service.send_and_wait(&actor_key(&tab), switch);
        assert!(switched.is_ok(), "{switched:?}");
        let _ = release.send(());

        wait_until("the refused refresh to be sent again", || {
            diff_fetches(&git) == before + 3
        });
    });
}

#[test]
fn a_switch_moved_by_a_watcher_refresh_is_sent_again() {
    with_storage(|dir| {
        let hold: Arc<Mutex<Option<mpsc::Receiver<()>>>> = Arc::default();
        let (entered_tx, entered) = mpsc::channel();
        let (ports, git) = held_ports(Arc::clone(&hold), entered_tx);
        let state = state_over(dir, ports);
        let root = dir.path().join("repo");
        std::fs::create_dir_all(&root).unwrap_or_else(|e| panic!("{e}"));
        let tab = content_routes::working_tab(root.to_string_lossy().into_owned());
        let key = load(&state, &tab, DiffMode::Unstaged);
        let before = diff_fetches(&git);

        let (release, held) = mpsc::channel();
        *hold.lock().unwrap_or_else(|e| panic!("{e}")) = Some(held);
        let switched = std::thread::scope(|scope| {
            let switch = scope
                .spawn(|| content_routes::set_tab_mode(&state, key, "tour", DiffMode::Tour, None));
            entered
                .recv_timeout(WAIT)
                .unwrap_or_else(|e| panic!("the switch never fetched: {e}"));
            let refresh = Command::RefreshDiff {
                key,
                force: false,
                adopt_head_oid: None,
                background: true,
            };
            let refreshed = state.service.send_and_wait(&actor_key(&tab), refresh);
            assert!(refreshed.is_ok(), "{refreshed:?}");
            let _ = release.send(());
            switch
                .join()
                .unwrap_or_else(|_| panic!("the switch panicked"))
        });

        assert_eq!(switched, Ok(()));
        assert_eq!(content(&state, key, &tab).tab.mode, DiffMode::Tour);
        assert_eq!(diff_fetches(&git), before + 3);
    });
}

fn held_switch(
    then: impl FnOnce(&DesktopState, TabKey, &TabDescriptor),
) -> (Result<(), String>, DiffMode) {
    held_switch_between((DiffMode::Unstaged, ("tour", DiffMode::Tour)), then)
}

fn held_switch_between(
    (from, (name, to)): (DiffMode, (&str, DiffMode)),
    then: impl FnOnce(&DesktopState, TabKey, &TabDescriptor),
) -> (Result<(), String>, DiffMode) {
    let mut outcome = None;
    with_storage(|dir| {
        let hold: Arc<Mutex<Option<mpsc::Receiver<()>>>> = Arc::default();
        let (entered_tx, entered) = mpsc::channel();
        let (ports, _git) = held_ports(Arc::clone(&hold), entered_tx);
        let state = state_over(dir, ports);
        let root = dir.path().join("repo");
        std::fs::create_dir_all(&root).unwrap_or_else(|e| panic!("{e}"));
        let tab = content_routes::working_tab(root.to_string_lossy().into_owned());
        let key = load(&state, &tab, from);

        let (release, held) = mpsc::channel();
        *hold.lock().unwrap_or_else(|e| panic!("{e}")) = Some(held);
        let switched = std::thread::scope(|scope| {
            let switch = scope.spawn(|| content_routes::set_tab_mode(&state, key, name, to, None));
            entered
                .recv_timeout(WAIT)
                .unwrap_or_else(|e| panic!("the switch never fetched: {e}"));
            then(&state, key, &tab);
            let _ = release.send(());
            switch
                .join()
                .unwrap_or_else(|_| panic!("the switch panicked"))
        });
        outcome = Some((switched, content(&state, key, &tab).tab.mode));
    });
    outcome.unwrap_or_else(|| panic!("the storage body never ran"))
}

#[test]
fn an_older_switch_moved_by_a_newer_one_is_not_sent_again() {
    let (switched, shown) = held_switch(|state, key, _| {
        let newer = content_routes::set_tab_mode(state, key, "staged", DiffMode::Staged, None);
        assert_eq!(newer, Ok(()));
    });
    assert_eq!(switched, Ok(()));
    assert_eq!(shown, DiffMode::Staged);
}

#[test]
fn an_older_switch_is_not_sent_again_after_a_switch_back_to_the_shown_mode() {
    let (switched, shown) = held_switch(|state, key, tab| {
        let refresh = Command::RefreshDiff {
            key,
            force: false,
            adopt_head_oid: None,
            background: true,
        };
        let refreshed = state.service.send_and_wait(&actor_key(tab), refresh);
        assert!(refreshed.is_ok(), "{refreshed:?}");
        let back = content_routes::set_tab_mode(state, key, "unstaged", DiffMode::Unstaged, None);
        assert_eq!(back, Ok(()));
    });
    assert_eq!(switched, Ok(()));
    assert_eq!(shown, DiffMode::Unstaged);
}

#[test]
fn a_switch_back_to_the_shown_mode_overrides_an_older_switch_in_flight() {
    let (switched, shown) = held_switch(|state, key, _| {
        let back = content_routes::set_tab_mode(state, key, "unstaged", DiffMode::Unstaged, None);
        assert_eq!(back, Ok(()));
    });
    assert_eq!(switched, Ok(()));
    assert_eq!(shown, DiffMode::Unstaged);
}

#[test]
fn a_tour_asked_while_the_switch_away_from_it_loads_stays_on_the_tour() {
    let between = (DiffMode::Tour, ("unstaged", DiffMode::Unstaged));
    let (switched, shown) = held_switch_between(between, |state, key, _| {
        let back = content_routes::set_tab_mode(state, key, "tour", DiffMode::Tour, None);
        assert_eq!(back, Ok(()));
    });
    assert_eq!(switched, Ok(()));
    assert_eq!(shown, DiffMode::Tour);
}
