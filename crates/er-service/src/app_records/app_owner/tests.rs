use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use er_protocol::{ResourceChanged, ResourceKey, ResourceVersion};

use er_core::review_rounds::{ReviewRound, ReviewRounds};
use er_store::{ArtifactKey, ArtifactStore, Scope, Slug};

use super::{AppOwner, SidebarOwner};
use crate::app_records::projects::{self, ProjectRecord, ProjectsFile};
use crate::app_records::sidebar::PrInfo;

fn project(id: &str, root: &str, remote: Option<&str>) -> ProjectRecord {
    ProjectRecord {
        id: id.into(),
        name: id.into(),
        root_path: root.into(),
        remote: remote.map(Into::into),
        tracked_branches: vec!["feature".into()],
        ..Default::default()
    }
}

fn save(file: &ProjectsFile) {
    let key = er_store::layout::app_key::<ProjectsFile>().unwrap();
    er_store::layout::store().write_durable(&key, file).unwrap();
    projects::invalidate_load_cache();
}

fn owner() -> AppOwner {
    AppOwner::new(
        Arc::new(Mutex::new(HashMap::new())),
        Arc::new(Mutex::new(HashMap::new())),
        Arc::new(Mutex::new(HashMap::new())),
        Arc::new(Mutex::new(Some("me".into()))),
        crate::app_records::inbox::InboxState::default(),
    )
}

fn git(worktrees: Vec<er_git::Worktree>) -> er_git::FakeGit {
    er_git::FakeGit::default()
        .with_current_branch(Ok("main".into()))
        .with_rev_parse_verify(Ok(Some("0".repeat(40))))
        .with_list_worktrees(Ok(worktrees))
        .with_for_each_ref(Ok("main|origin/main\nfeature|origin/feature\n".into()))
        .with_branch_merged(Ok(String::new()))
}

fn feature_worktree() -> er_git::Worktree {
    er_git::Worktree {
        path: "/src/a-feature".into(),
        branch: "feature".into(),
        head: "1".repeat(40),
    }
}

fn branches_key(project: &str) -> ResourceKey {
    ResourceKey::Branches {
        project: project.into(),
    }
}

fn version(owner: &AppOwner, key: &ResourceKey) -> u64 {
    owner
        .versions()
        .into_iter()
        .find(|(k, _)| k == key)
        .map_or(0, |(_, version)| version)
}

fn in_storage(test: impl FnOnce()) {
    let tmp = tempfile::tempdir().unwrap();
    er_store::root::with_test_storage_root(tmp.path(), test);
}

/// A refresh that gives one project's branch a worktree moves that
/// project's branches and nothing else. The cache's fingerprint counts
/// branches and does not see the change, so a version that followed it
/// would stay put.
#[test]
fn a_refresh_moves_only_the_branches_it_changed() {
    in_storage(|| {
        save(&ProjectsFile {
            projects: vec![project("a", "/src/a", None), project("b", "/src/b", None)],
            active_id: Some("a".into()),
        });
        let owner = owner();
        owner.refresh_meta(&git(Vec::new()), "");
        let before = owner.versions();
        assert_eq!(before.len(), 3, "{before:?}");

        let fingerprint_moved = owner.refresh_project_meta(&git(vec![feature_worktree()]), "a");
        assert!(
            !fingerprint_moved,
            "the fixture must change what the fingerprint ignores"
        );

        let moved: Vec<ResourceKey> = owner
            .versions()
            .into_iter()
            .filter(|entry| !before.contains(entry))
            .map(|(key, _)| key)
            .collect();
        assert_eq!(moved, vec![branches_key("a")]);
        let (_, branches) = owner.branches("a");
        let feature = branches
            .local_branches
            .iter()
            .find(|branch| branch.name == "feature")
            .expect("feature is tracked");
        assert_eq!(feature.worktree_path.as_deref(), Some("/src/a-feature"));
    });
}

#[test]
fn a_publish_that_changes_nothing_moves_nothing() {
    in_storage(|| {
        save(&ProjectsFile {
            projects: vec![project("a", "/src/a", None)],
            active_id: None,
        });
        let owner = owner();
        assert_eq!(owner.publish().len(), 2);
        let before = owner.versions();
        assert!(owner.publish().is_empty());
        assert_eq!(owner.versions(), before);
    });
}

#[test]
fn a_project_that_returns_never_repeats_a_version() {
    in_storage(|| {
        let file = ProjectsFile {
            projects: vec![project("a", "/src/a", None)],
            active_id: None,
        };
        save(&file);
        let owner = owner();
        owner.refresh_meta(&git(Vec::new()), "");
        let first = version(&owner, &branches_key("a"));

        save(&ProjectsFile::default());
        owner.publish();
        assert_eq!(owner.branches("a"), (0, Default::default()));

        save(&file);
        owner.publish();
        assert!(version(&owner, &branches_key("a")) > first);
    });
}

fn pr(number: u64, head: &str, author: &str) -> PrInfo {
    serde_json::from_value(serde_json::json!({
        "number": number,
        "title": format!("PR {number}"),
        "head_ref": head,
        "state": "OPEN",
        "is_draft": false,
        "author": author,
    }))
    .unwrap()
}

/// A branch carries the number of the open PR whose head it is, among the
/// PRs the sidebar lists as mine or to review; a dismissed PR names none.
#[test]
fn a_branch_carries_its_open_pr_number() {
    in_storage(|| {
        let mut record = project("a", "/src/a", Some("acme/a"));
        save(&ProjectsFile {
            projects: vec![record.clone()],
            active_id: None,
        });
        let owner = owner();
        owner.refresh_meta(&git(Vec::new()), "");
        lock(&owner.pr_cache).insert("acme/a".into(), vec![pr(7, "feature", "someone")]);
        let changed = owner.publish();
        let stamped = |key: ResourceKey| ResourceChanged {
            version: ResourceVersion(version(&owner, &key)),
            key,
        };
        assert_eq!(
            changed,
            vec![stamped(branches_key("a")), stamped(prs_key("acme/a"))]
        );
        let number = |owner: &AppOwner| {
            owner
                .branches("a")
                .1
                .local_branches
                .iter()
                .find(|branch| branch.name == "feature")
                .and_then(|branch| branch.pr_number)
        };
        assert_eq!(number(&owner), Some(7));

        record.dismissed_prs = vec![7];
        save(&ProjectsFile {
            projects: vec![record],
            active_id: None,
        });
        owner.publish();
        assert_eq!(number(&owner), None);
    });
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap()
}

fn production_source(path: &str) -> String {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(root.join(path)).unwrap();
    text.split("#[cfg(test)]\nmod tests {")
        .next()
        .unwrap_or_default()
        .to_string()
}

fn prs_key(remote: &str) -> ResourceKey {
    ResourceKey::Prs {
        remote: remote.into(),
    }
}

/// A head probe's patch through the owner moves the remote's `prs` with no
/// tick between, and the row carries the new commit. The patch changes no
/// row count and no fetch time, so a version that followed those would stay.
#[test]
fn a_head_oid_patch_moves_the_remote_prs() {
    in_storage(|| {
        save(&ProjectsFile {
            projects: vec![project("a", "/src/a", Some("acme/a"))],
            active_id: None,
        });
        let owner = owner();
        let mut row = pr(7, "feature", "someone");
        row.head_oid = "1".repeat(40);
        lock(&owner.pr_cache).insert("acme/a".into(), vec![row, pr(8, "other", "me")]);
        lock(&owner.pr_fetched_at).insert("acme/a".into(), 1_000);
        owner.publish();
        let (before, held) = owner.prs("acme/a");
        assert!(before > 0);

        assert!(owner.patch_pr_head_oid("acme/a", 7, &"2".repeat(40)));

        let (after, prs) = owner.prs("acme/a");
        assert!(after > before, "the patch did not move prs(acme/a)");
        assert_eq!(version(&owner, &prs_key("acme/a")), after);
        assert_eq!(
            (prs.rows.len(), prs.fetched_at_ms),
            (held.rows.len(), held.fetched_at_ms),
            "the fixture must change only what a count-and-time key ignores"
        );
        let row = prs.rows.iter().find(|row| row.number == 7).unwrap();
        assert_eq!(row.head_oid, "2".repeat(40));
        assert!(!owner.patch_pr_head_oid("acme/a", 7, &"2".repeat(40)));
        assert_eq!(
            owner.prs("acme/a").0,
            after,
            "an unchanged oid moves nothing"
        );
    });
}

/// A saved or recent PR the cache does not hold becomes a title-only row,
/// so every number a list names has a row; one with no title is left out.
#[test]
fn an_uncached_saved_pr_has_a_title_only_row() {
    in_storage(|| {
        let mut record = project("a", "", Some("acme/a"));
        record.saved_prs = serde_json::from_value(serde_json::json!([
            {"number": 5, "saved_at_ms": 2, "title": "Saved"},
            {"number": 6, "saved_at_ms": 1, "title": ""},
        ]))
        .unwrap();
        save(&ProjectsFile {
            projects: vec![record],
            active_id: None,
        });
        let owner = owner();
        owner.publish();
        let (_, prs) = owner.prs("acme/a");
        assert_eq!(prs.projects.len(), 1);
        assert_eq!(prs.projects[0].saved, vec![5]);
        let titles: Vec<(u64, &str)> = prs
            .rows
            .iter()
            .map(|row| (row.number, row.title.as_str()))
            .collect();
        assert_eq!(titles, vec![(5, "Saved")]);
        assert_eq!(prs.fetched_at_ms, None);
    });
}

/// The owner keeps the worktree lists of roots an open tab shows and drops
/// the rest, so the keys do not grow with every tab ever opened.
#[test]
fn the_owner_keeps_the_worktrees_of_open_roots_only() {
    in_storage(|| {
        let owner = owner();
        let list = |path: &str| {
            super::worktree_rows(vec![crate::app_records::sidebar::WorktreeRecord {
                path: path.into(),
                branch: "main".into(),
                is_current: true,
                is_pr: false,
                pr_number: None,
                is_merged: false,
                remote: None,
            }])
        };
        let open = |roots: &[&str]| roots.iter().map(|r| r.to_string()).collect();
        owner.hold_worktrees("/a", list("/a"), &open(&["/a", "/b"]));
        owner.hold_worktrees("/b", list("/b"), &open(&["/a", "/b"]));
        owner.publish();
        assert!(owner.worktrees("/a").0 > 0);
        assert_eq!(owner.worktrees("/b").1.worktrees[0].path, "/b");

        owner.hold_worktrees("/c", list("/c"), &open(&["/b", "/c"]));
        owner.publish();
        assert_eq!(owner.worktrees("/a"), (0, Default::default()));
        assert!(owner.worktrees("/b").0 > 0);
        assert!(owner.worktrees("/c").0 > 0);
    });
}

/// Which project and branch are active is the frontend's to derive from
/// `tabs`; no sidebar wire type or builder carries it.
#[test]
fn no_sidebar_resource_says_what_is_active() {
    let protocol =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../er-protocol/src/sidebar.rs");
    let protocol = std::fs::read_to_string(protocol).unwrap();
    for (path, text) in [
        ("er-protocol/src/sidebar.rs", protocol),
        (
            "src/app_records/app_owner.rs",
            production_source("src/app_records/app_owner.rs"),
        ),
    ] {
        for field in ["is_active", "is_current", "isActive", "isCurrent"] {
            assert!(!text.contains(field), "{path} carries {field}");
        }
    }
}

#[test]
fn the_owner_never_names_the_app() {
    let text = production_source("src/app_records/app_owner.rs");
    for name in ["AppState", "Mutex<App>", "crate::route_helpers"] {
        assert!(!text.contains(name), "app_owner.rs names {name}");
    }
}

/// An inbox write publishes before it answers: the owner's version of
/// `inbox` moves with no publish between, and the read shows the write.
/// Before the owner reads the prefs it publishes no inbox at all.
#[test]
fn an_inbox_write_moves_the_inbox() {
    in_storage(|| {
        let owner = owner();
        owner.inbox.lock().unwrap().items = vec![inbox_item("a", "ci_failed")];
        owner.publish();
        assert_eq!(owner.inbox(), (0, er_protocol::Inbox::default()));
        assert_eq!(version(&owner, &ResourceKey::Inbox), 0);

        owner.read_inbox_prefs_from(|| Some(er_core::config::InboxConfig::default()));
        owner.publish();
        let (before, inbox) = owner.inbox();
        assert!(before > 0);
        assert_eq!(inbox.unread_count, 1);

        owner
            .write_inbox(|inbox| {
                inbox.mark_item_read("a", 9);
            })
            .unwrap();
        let (after, inbox) = owner.inbox();
        assert!(after > before, "the write did not move inbox");
        assert_eq!(version(&owner, &ResourceKey::Inbox), after);
        assert_eq!(
            (inbox.unread_count, inbox.items[0].read_at_ms),
            (0, Some(9))
        );
    });
}

fn inbox_item(id: &str, kind: &str) -> crate::app_records::inbox::InboxItem {
    crate::app_records::inbox::InboxItem {
        id: id.into(),
        kind: kind.into(),
        severity: "info".into(),
        title: format!("title {id}"),
        body: format!("body {id}"),
        source: "github".into(),
        target: crate::app_records::inbox::InboxTarget {
            project_id: Some("a".into()),
            repo_root: None,
            remote: Some("acme/a".into()),
            pr_number: Some(7),
            branch: None,
            url: None,
        },
        created_at_ms: 1,
        read_at_ms: None,
        dedupe_key: id.into(),
    }
}

/// A PR-list refresh tells the change hook about each remote it fetched and
/// about the sweep's end, with their fields; the desktop logs what it hears.
#[test]
fn a_pr_list_refresh_reports_to_the_change_hook() {
    in_storage(|| {
        save(&ProjectsFile {
            projects: vec![project("a", "/src/a", Some("acme/a"))],
            active_id: None,
        });
        let owner = owner();
        let heard = Arc::new(Mutex::new(Vec::new()));
        let hears = Arc::clone(&heard);
        owner.set_change_hook(move |kind, fields| {
            let names: Vec<&str> = fields.iter().map(|(name, _)| *name).collect();
            lock(&hears).push(format!("{kind}: {}", names.join(" ")));
        });
        let github = || -> Arc<dyn er_github::GitHub> {
            Arc::new(er_github::FakeGitHub::default().with_pr_list_summaries(Ok(Vec::new())))
        };

        assert!(owner.refresh_prs(github()).is_empty());
        assert_eq!(
            *lock(&heard),
            [
                "pr_list_fetch: count remote ms",
                "pr_list_refresh_done: remotes ms"
            ]
        );

        lock(&heard).clear();
        assert_eq!(owner.refresh_remote_prs(github(), "acme/a"), Ok(()));
        assert_eq!(*lock(&heard), ["pr_list_fetch: count remote ms"]);
    });
}

/// Each kick starts through its guard and fetches on a thread of its own, so
/// a caller (a resource read, a command) never waits on `gh`. Reads the
/// source, so no `gh` runs.
#[test]
fn each_kick_fetches_on_its_own_thread_under_its_guard() {
    let text = production_source("src/app_records/app_owner/fetches.rs");
    for (name, begin, fetch) in [
        (
            "kick_pr_list_refresh",
            "begin_pr_list_refresh()",
            "refresh_prs(",
        ),
        (
            "kick_github_status_refresh",
            "begin_status_fetch(",
            "fetch_and_store_github_status(",
        ),
    ] {
        let pattern = format!("fn {name}(");
        let body = text.split_once(&pattern).map_or("", |(_, rest)| rest);
        let body = body.split("\n    }\n").next().unwrap_or_default();
        let begun = body
            .find(begin)
            .unwrap_or_else(|| panic!("{name} skips {begin}"));
        let spawned = body
            .find("std::thread::spawn(")
            .unwrap_or_else(|| panic!("{name} fetches on its caller's thread"));
        let fetched = body
            .find(fetch)
            .unwrap_or_else(|| panic!("{name} never fetches"));
        assert!(begun < spawned, "{name} spawns before {begin}");
        assert!(spawned < fetched, "{name} fetches on its caller's thread");
    }
    // The fetch an action waits for runs on its caller's thread, under its
    // guard all the same.
    let name = "refresh_status_now";
    let body = text
        .split_once(&format!("fn {name}("))
        .map_or("", |(_, rest)| rest);
    let body = body.split("\n    }\n").next().unwrap_or_default();
    let begun = body.find("begin_status_fetch(");
    let fetched = body.find("fetch_and_store_github_status(");
    assert!(
        matches!((begun, fetched), (Some(b), Some(f)) if b < f),
        "{name} skips begin_status_fetch("
    );
}

fn status_of(number: u64, title: &str) -> crate::app_records::sidebar::GithubStatusRecord {
    serde_json::from_value(serde_json::json!({
        "owner": "acme", "repo": "widgets", "number": number, "url": "u",
        "state": "OPEN", "is_draft": false, "title": title, "body": "",
        "author": "a", "head_ref": "h", "base_ref": "main",
        "labels": [], "checks": [], "comments_count": 0, "reviews_count": 0,
        "recent_comments": [], "recent_reviews": [], "last_updated": "1"
    }))
    .unwrap()
}

fn status_key(number: u64) -> super::StatusKey {
    ("acme".into(), "widgets".into(), number)
}

/// A stored status reaches `pr_status` at a new version with no other
/// publish after it. A status fetch ends with only a guard drop, which
/// moves the status clock; without this publish the page would read the
/// old status at the moved version (ADR 0072).
#[test]
fn a_stored_status_moves_pr_status_by_itself() {
    in_storage(|| {
        let owner = owner();
        owner.publish();
        assert_eq!(owner.pr_status("acme/widgets", 7).0, 0);

        let ticket = crate::app_records::gh_status_cache::begin_fetch();
        assert!(owner.store_github_status(status_key(7), ticket, status_of(7, "Widgets")));
        let (version, held) = owner.pr_status("acme/widgets", 7);
        assert!(version > 0, "the stored status moved no version");
        assert_eq!(held.status.map(|s| s.title).as_deref(), Some("Widgets"));
    });
}

/// A prune drops each status outside the keep-set from `pr_status` at once,
/// so the page never holds a status the cache no longer has.
#[test]
fn a_pruned_status_leaves_pr_status_by_itself() {
    in_storage(|| {
        let owner = owner();
        for number in [7, 8] {
            let ticket = crate::app_records::gh_status_cache::begin_fetch();
            assert!(owner.store_github_status(status_key(number), ticket, status_of(number, "W")));
        }
        assert!(owner.pr_status("acme/widgets", 8).1.status.is_some());

        owner.prune_statuses(&[status_key(7)].into_iter().collect());
        assert!(owner.pr_status("acme/widgets", 7).1.status.is_some());
        assert_eq!(
            owner.pr_status("acme/widgets", 8),
            (0, er_protocol::PrStatus::default()),
            "the pruned status is still published"
        );
        assert!(owner.status(&status_key(8)).is_none());
    });
}

/// A refresh on the caller's thread stores what it fetched and publishes
/// before it returns, so a command that answers after it shows the result,
/// and its guard ends with it.
#[test]
fn a_refresh_now_shows_its_status_before_it_returns() {
    in_storage(|| {
        let owner = Arc::new(owner());
        owner.set_status_source(|_, _, number| Some(status_of(number, "Closed")));
        owner.publish();
        let clock = owner.status_fetch_revision(&status_key(7));

        owner.refresh_status_now(&er_github::FakeGitHub::default(), "acme", "widgets", 7);
        let (version, held) = owner.pr_status("acme/widgets", 7);
        assert!(version > 0, "the refresh moved no version");
        assert_eq!(held.status.map(|s| s.title).as_deref(), Some("Closed"));
        assert_eq!(owner.status_fetch_revision(&status_key(7)), clock + 2);
        assert!(!owner.status_fetching(&status_key(7)));
    });
}

#[test]
fn a_read_kick_holds_the_next_read_off_even_when_its_fetch_panics() {
    in_storage(|| {
        let owner = Arc::new(owner());
        owner.set_status_source(|_, _, _| panic!("the fetch died"));
        let github: Arc<dyn er_github::GitHub> = Arc::new(er_github::FakeGitHub::default());
        let key = status_key(7);
        owner.kick_status_on_read(github, "acme".into(), "widgets".into(), 7);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while owner.status_fetch_revision(&key) < 2 && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert_eq!(
            owner.status_fetch_revision(&key),
            2,
            "the fetch never ended"
        );
        assert!(!owner.claim_status_read(&key, std::time::Instant::now()));
    });
}

#[test]
fn a_failed_status_fetch_holds_reads_off_longer_after_each_failure() {
    in_storage(|| {
        let owner = Arc::new(owner());
        owner.set_status_source(|_, _, _| None);
        let github = er_github::FakeGitHub::default();
        let key = status_key(7);
        let start = std::time::Instant::now();
        assert!(owner.claim_status_read(&key, start));

        assert_eq!(
            owner.fetch_and_store_github_status(&github, "acme", "widgets", 7),
            super::StatusFetched::Failed
        );
        let after = |secs| start + std::time::Duration::from_secs(secs);
        assert!(!owner.claim_status_read(&key, after(1)));
        assert!(!owner.claim_status_read(&key, after(44)));
        assert!(owner.claim_status_read(&key, after(76)));

        assert_eq!(
            owner.fetch_and_store_github_status(&github, "acme", "widgets", 7),
            super::StatusFetched::Failed
        );
        assert!(!owner.claim_status_read(&key, after(89)));
        assert!(owner.claim_status_read(&key, after(151)));

        for _ in 0..8 {
            owner.fetch_and_store_github_status(&github, "acme", "widgets", 7);
        }
        assert!(!owner.claim_status_read(&key, after(224)));
        assert!(owner.claim_status_read(&key, after(301)));
    });
}

/// A status fetch moves the revision of its own PR alone, on its start and on
/// its end, so no other PR's `pr_status` is pushed for it.
#[test]
fn a_status_fetch_moves_only_its_own_revision() {
    in_storage(|| {
        let owner = Arc::new(owner());
        let (mine, other) = (status_key(7), status_key(8));
        assert_eq!(owner.status_fetch_revision(&mine), 0);
        // The other PR has fetched before, so it has a count to wrongly move.
        drop(owner.begin_status_fetch(&other));
        assert_eq!(owner.status_fetch_revision(&other), 2);

        let fetch = owner.begin_status_fetch(&mine).expect("begins");
        assert_eq!(owner.status_fetch_revision(&mine), 1);
        assert_eq!(owner.status_fetch_revision(&other), 2);

        drop(fetch);
        assert_eq!(owner.status_fetch_revision(&mine), 2);
        assert_eq!(owner.status_fetch_revision(&other), 2);
        assert_eq!(owner.status_fetched().len(), 2);
    });
}

#[test]
fn a_stored_status_carries_its_template_gaps_to_the_wire() {
    let mut record = status_of(7, "Widgets");
    record.body_gaps = vec!["The Problem".into(), "How we fix".into()];
    assert_eq!(
        super::github_status(&record, None).body_gaps,
        vec!["The Problem", "How we fix"]
    );
}

fn reviewer(
    name: &str,
    state: Option<&str>,
    commit: Option<&str>,
) -> crate::app_records::sidebar::GhReviewerSummary {
    crate::app_records::sidebar::GhReviewerSummary {
        reviewer: name.into(),
        is_team: false,
        requested: false,
        state: state.map(Into::into),
        commit_oid: commit.map(Into::into),
    }
}

#[test]
fn github_status_marks_an_approval_on_an_older_commit() {
    let head = "def5678".repeat(5);
    let old = "abc1234".repeat(5);
    let mut record = status_of(7, "Widgets");
    record.head_oid = head.clone();
    record.reviewers = vec![
        reviewer("bob", Some("APPROVED"), Some(&old)),
        reviewer("carol", Some("APPROVED"), Some(&head)),
        reviewer("dan", Some("DISMISSED"), Some(&old)),
        reviewer("erin", Some("APPROVED"), None),
        reviewer("fay", None, None),
    ];
    let wire = super::github_status(&record, None).reviewers;
    let marked: Vec<(&str, bool)> = wire
        .iter()
        .map(|r| (r.reviewer.as_str(), r.covers_older_commit))
        .collect();
    assert_eq!(
        marked,
        vec![
            ("bob", true),
            ("carol", false),
            ("dan", false),
            ("erin", false),
            ("fay", false),
        ]
    );
    assert_eq!(wire[0].commit_oid.as_deref(), Some(old.as_str()));
}

fn listed_status(
    state: &str,
    reviewer: &str,
    review: Option<&str>,
) -> crate::app_records::sidebar::GithubStatusRecord {
    let mut status = status_of(7, "Widgets");
    status.state = state.into();
    status.reviewers = vec![crate::app_records::sidebar::GhReviewerSummary {
        reviewer: reviewer.into(),
        is_team: false,
        requested: review.is_none(),
        state: review.map(Into::into),
        commit_oid: None,
    }];
    status
}

fn listed_owner() -> AppOwner {
    save(&ProjectsFile {
        projects: vec![project("w", "/src/widgets", Some("acme/widgets"))],
        active_id: None,
    });
    let owner = owner();
    lock(&owner.pr_cache).insert("acme/widgets".into(), vec![pr(7, "feature", "alice")]);
    owner.publish();
    assert_eq!(listed(&owner).to_review, vec![7]);
    owner
}

fn listed(owner: &AppOwner) -> er_protocol::ProjectPrs {
    owner.prs("acme/widgets").1.projects.remove(0)
}

fn store(owner: &AppOwner, status: crate::app_records::sidebar::GithubStatusRecord) -> bool {
    let ticket = crate::app_records::gh_status_cache::begin_fetch();
    owner.store_github_status(status_key(7), ticket, status)
}

#[test]
fn a_fetched_status_with_my_approval_takes_the_pr_off_to_review() {
    in_storage(|| {
        let owner = listed_owner();
        let before = version(&owner, &prs_key("acme/widgets"));

        assert!(store(&owner, listed_status("OPEN", "Me", Some("APPROVED"))));

        assert!(version(&owner, &prs_key("acme/widgets")) > before);
        assert!(listed(&owner).to_review.is_empty());
        let (_, prs) = owner.prs("acme/widgets");
        assert!(prs
            .rows
            .iter()
            .any(|row| row.number == 7 && row.approved_by_me));
    });
}

#[test]
fn a_fetched_status_that_requests_changes_takes_the_pr_off_to_review() {
    in_storage(|| {
        let owner = listed_owner();
        assert!(store(
            &owner,
            listed_status("OPEN", "me", Some("CHANGES_REQUESTED"))
        ));
        assert!(listed(&owner).to_review.is_empty());
    });
}

#[test]
fn a_fetched_merged_status_moves_the_pr_to_recently_merged() {
    in_storage(|| {
        let owner = listed_owner();

        assert!(store(
            &owner,
            listed_status("MERGED", "bob", Some("APPROVED"))
        ));

        let lists = listed(&owner);
        assert!(lists.to_review.is_empty());
        assert_eq!(lists.recently_merged, vec![7]);
        let (_, prs) = owner.prs("acme/widgets");
        assert!(prs
            .rows
            .iter()
            .any(|row| row.number == 7 && row.state == "MERGED"));
    });
}

#[test]
fn a_status_without_my_review_leaves_the_pr_to_review() {
    in_storage(|| {
        let owner = listed_owner();
        let before = version(&owner, &prs_key("acme/widgets"));

        assert!(store(&owner, listed_status("OPEN", "me", None)));

        assert_eq!(listed(&owner).to_review, vec![7]);
        assert_eq!(version(&owner, &prs_key("acme/widgets")), before);
    });
}

#[test]
fn a_superseded_status_leaves_the_list_as_it_is() {
    in_storage(|| {
        let owner = listed_owner();
        let older = crate::app_records::gh_status_cache::begin_fetch();
        assert!(store(
            &owner,
            listed_status("OPEN", "bob", Some("APPROVED"))
        ));

        let stale = listed_status("CLOSED", "me", Some("APPROVED"));
        assert!(!owner.store_github_status(status_key(7), older, stale));

        assert_eq!(listed(&owner).to_review, vec![7]);
    });
}

#[test]
fn a_status_for_a_pr_the_list_lacks_adds_no_row() {
    in_storage(|| {
        let owner = listed_owner();
        let mut status = listed_status("MERGED", "me", Some("APPROVED"));
        status.number = 9;
        let ticket = crate::app_records::gh_status_cache::begin_fetch();
        assert!(owner.store_github_status(("acme".into(), "widgets".into(), 9), ticket, status));

        let (_, prs) = owner.prs("acme/widgets");
        assert!(prs.rows.iter().all(|row| row.number == 7));
    });
}

#[test]
fn a_list_refreshed_after_the_status_fetch_began_keeps_its_row() {
    in_storage(|| {
        let owner = listed_owner();
        lock(&owner.pr_fetched_at).insert("acme/widgets".into(), 2_000);
        let ticket = crate::app_records::gh_status_cache::begin_fetch();
        let merged = listed_status("MERGED", "me", Some("APPROVED"));

        assert!(owner.store_status_begun(status_key(7), ticket, 1_000, merged.clone()));

        assert_eq!(listed(&owner).to_review, vec![7]);
        let (_, prs) = owner.prs("acme/widgets");
        assert!(prs
            .rows
            .iter()
            .any(|row| row.number == 7 && row.state == "OPEN"));

        let ticket = crate::app_records::gh_status_cache::begin_fetch();
        assert!(owner.store_status_begun(status_key(7), ticket, 3_000, merged));
        assert!(listed(&owner).to_review.is_empty());
    });
}

#[test]
fn a_just_merged_pr_leads_a_full_recently_merged() {
    in_storage(|| {
        let owner = listed_owner();
        {
            let mut cache = lock(&owner.pr_cache);
            let rows = cache.get_mut("acme/widgets").unwrap();
            for number in 100..130 {
                let mut row = pr(number, "old", "alice");
                row.state = "MERGED".into();
                row.merged_at = Some(format!("2020-01-01T00:00:{:02}Z", number - 100));
                rows.push(row);
            }
        }

        assert!(store(
            &owner,
            listed_status("MERGED", "bob", Some("APPROVED"))
        ));

        let merged = listed(&owner).recently_merged;
        assert_eq!(
            merged.len(),
            crate::app_records::sidebar::RECENTLY_MERGED_LIMIT
        );
        assert_eq!(merged.first(), Some(&7));
    });
}

#[test]
fn a_fetched_draft_status_takes_the_pr_off_to_review() {
    in_storage(|| {
        let owner = listed_owner();
        let mut status = listed_status("OPEN", "me", None);
        status.is_draft = true;

        assert!(store(&owner, status));

        assert!(listed(&owner).to_review.is_empty());
    });
}

#[test]
fn analytics_moves_only_when_its_repo_bucket_moves() {
    in_storage(|| {
        let owner = owner();
        owner.publish();
        let remote = "acme/widgets";
        let (before, first) = owner.analytics(remote, None);
        assert!(first.reviews_by_flow.is_empty());
        assert!(owner.publish().is_empty());
        let store = ArtifactStore::new(er_store::root::storage_root());
        let scope = Scope::Pr {
            repo: Slug::new(&er_core::slug::repo_storage_slug("acme", "widgets")).unwrap(),
            number: 7,
        };
        let key = ArtifactKey::<ReviewRounds>::new(scope, ()).unwrap();
        store
            .write(
                &key,
                &ReviewRounds {
                    rounds: vec![ReviewRound {
                        n: 1,
                        diff_hash: "h".to_string(),
                        finished_at: "2026-01-01T00:00:00Z".to_string(),
                        ..ReviewRound::default()
                    }],
                    ..ReviewRounds::default()
                },
            )
            .unwrap();

        let changed = owner.publish();

        assert!(changed.iter().any(|change| change.key
            == ResourceKey::Analytics {
                remote: remote.to_string(),
                window_days: None,
            }));
        let (after, second) = owner.analytics(remote, None);
        assert!(after > before);
        assert_eq!(second.reviews_by_flow.len(), 1);
        assert!(owner.publish().is_empty());
    });
}

#[test]
fn a_publish_reads_no_analytics_bucket_that_did_not_change() {
    in_storage(|| {
        let owner = owner();
        owner.publish();
        let remote = "acme/widgets";
        let store = ArtifactStore::new(er_store::root::storage_root());
        let repo = Slug::new(&er_core::slug::repo_storage_slug("acme", "widgets")).unwrap();
        let mut paths = Vec::new();
        for number in 1..=3 {
            let scope = Scope::Pr {
                repo: repo.clone(),
                number,
            };
            let key = ArtifactKey::<ReviewRounds>::new(scope, ()).unwrap();
            store.write(&key, &ReviewRounds::default()).unwrap();
            paths.push(store.path(&key));
        }
        let (_, first) = owner.analytics(remote, None);
        assert_eq!(first.unreadable_buckets, 0);
        for path in &paths {
            let before = std::fs::metadata(path).unwrap();
            let len = usize::try_from(before.len()).unwrap();
            std::fs::write(path, "x".repeat(len)).unwrap();
            let file = std::fs::File::options().write(true).open(path).unwrap();
            file.set_modified(before.modified().unwrap()).unwrap();
        }

        assert!(owner.publish().is_empty(), "an unchanged bucket was read");

        std::fs::write(&paths[0], "changed").unwrap();
        assert_eq!(owner.publish().len(), 1);
        let (_, second) = owner.analytics(remote, None);
        assert_eq!(second.unreadable_buckets, 3);
    });
}

#[test]
fn an_edit_to_read_memory_moves_its_key_at_the_next_publish_and_only_then() {
    in_storage(|| {
        let owner = owner();
        owner.publish();
        let remote = "acme/widgets";
        let key = ResourceKey::Memory {
            remote: remote.to_string(),
        };
        let (before, first) = owner.memory(remote);
        assert!(first.entries.is_empty());
        assert_eq!(version(&owner, &key), before);
        assert!(owner.publish().is_empty());

        owner
            .edit_memory(
                remote,
                er_protocol::MemoryEdit::Add {
                    text: "Prefer early returns".into(),
                },
            )
            .unwrap();
        let changed = owner.publish();

        let moved: Vec<_> = changed.iter().filter(|change| change.key == key).collect();
        assert_eq!(moved.len(), 1);
        let (after, second) = owner.memory(remote);
        assert!(after > before);
        assert_eq!(moved[0].version.0, after);
        assert_eq!(second.entries.len(), 1);
        assert_eq!(second.entries[0].text, "Prefer early returns");
        assert!(owner.publish().is_empty());
        assert_eq!(version(&owner, &key), after);
    });
}

#[test]
fn a_refused_memory_edit_moves_nothing() {
    in_storage(|| {
        let owner = owner();
        owner.publish();
        let remote = "acme/widgets";
        let (before, _) = owner.memory(remote);
        let refused = owner.edit_memory(remote, er_protocol::MemoryEdit::Add { text: "  ".into() });
        assert!(refused.is_err());
        assert!(owner.publish().is_empty());
        assert_eq!(owner.memory(remote).0, before);
    });
}

#[test]
fn an_overlapping_publish_never_stores_an_older_read_as_the_newest() {
    use std::sync::mpsc::channel;
    let tmp = tempfile::tempdir().unwrap();
    er_store::root::with_process_test_storage_root(tmp.path(), || {
        let owner = Arc::new(owner());
        owner.publish();
        let remote = "acme/widgets";
        owner.memory(remote);
        owner.analytics(remote, None);
        let store = ArtifactStore::new(er_store::root::storage_root());
        let rounds = |flows: Vec<ReviewRound>| {
            let scope = Scope::Pr {
                repo: Slug::new(&er_core::slug::repo_storage_slug("acme", "widgets")).unwrap(),
                number: 7,
            };
            let key = ArtifactKey::<ReviewRounds>::new(scope, ()).unwrap();
            let value = ReviewRounds {
                rounds: flows,
                ..ReviewRounds::default()
            };
            store.write(&key, &value).unwrap();
        };
        rounds(Vec::new());

        let (has_read, wait_for_read) = channel();
        let (resume, wait_to_resume) = channel::<()>();
        let slow = Arc::clone(&owner);
        let slow = std::thread::spawn(move || {
            slow.publish_reading(|remote| {
                let older = crate::memory_page::memory_resource(remote);
                has_read.send(()).unwrap();
                wait_to_resume.recv().unwrap();
                older
            });
        });
        wait_for_read.recv().unwrap();

        let add = er_protocol::MemoryEdit::Add {
            text: "Prefer early returns".into(),
        };
        owner.edit_memory(remote, add).unwrap();
        rounds(vec![ReviewRound {
            n: 1,
            diff_hash: "h".to_string(),
            finished_at: "2026-01-01T00:00:00Z".to_string(),
            ..ReviewRound::default()
        }]);
        let (done, wait_for_done) = channel();
        let fast = Arc::clone(&owner);
        let fast = std::thread::spawn(move || {
            fast.publish();
            let _ = done.send(());
        });
        let _ = wait_for_done.recv_timeout(std::time::Duration::from_secs(1));
        resume.send(()).unwrap();
        slow.join().unwrap();
        fast.join().unwrap();

        let entries = owner.memory(remote).1.entries.len();
        let flows = owner.analytics(remote, None).1.reviews_by_flow.len();
        assert_eq!(
            (entries, flows),
            (1, 1),
            "(memory entries, analytics flows)"
        );
    });
}

fn knowledge_key(remote: &str, root: &str) -> ResourceKey {
    ResourceKey::Knowledge {
        remote: remote.into(),
        root: root.into(),
    }
}

fn activity_key(remote: &str) -> ResourceKey {
    ResourceKey::Activity {
        remote: remote.into(),
    }
}

fn arch_map_key(remote: &str, root: &str) -> ResourceKey {
    ResourceKey::ArchMap {
        remote: remote.into(),
        root: root.into(),
    }
}

fn ledger_scope() -> Scope {
    Scope::Repo {
        repo: Slug::new(&er_core::slug::repo_storage_slug("northwind", "ledger")).unwrap(),
    }
}

fn write_in_repo_lock(threshold: u8, journal: &str) {
    let store = ArtifactStore::new(er_store::root::storage_root());
    let guard = store
        .lock_scope(&ledger_scope(), er_store::DEFAULT_LOCK_TIMEOUT)
        .unwrap();
    let mut knowledge = er_core::knowledge::KnowledgeArtifact::empty("northwind/ledger");
    knowledge.settings.stale_threshold_pct = threshold;
    er_store::kinds::knowledge::write_knowledge_locked(
        &store,
        &guard,
        "northwind",
        "ledger",
        knowledge,
    )
    .unwrap();
    let file = er_store::RelPath::new(crate::repo_marks::ACTIVITY_FILE).unwrap();
    store.write_text_locked(&guard, &file, journal).unwrap();
}

#[test]
fn an_outside_repo_write_moves_knowledge_and_activity_at_the_next_publish() {
    in_storage(|| {
        let owner = owner();
        owner.publish();
        let remote = "northwind/ledger";
        let root = "/src/ledger";
        let knowledge_before = owner.knowledge_version(remote, root);
        let activity_before = owner.activity_version(remote);
        let map_before = owner.arch_map_version(remote, root);
        assert_eq!(
            version(&owner, &knowledge_key(remote, root)),
            knowledge_before
        );
        assert!(owner.publish().is_empty());

        write_in_repo_lock(40, "{\"entries\":[]}");
        let changed = owner.publish();

        let keys: Vec<_> = changed.iter().map(|change| change.key.clone()).collect();
        assert!(keys.contains(&knowledge_key(remote, root)));
        assert!(keys.contains(&activity_key(remote)));
        assert!(!keys.contains(&arch_map_key(remote, root)));
        assert_eq!(changed.len(), 2);
        let knowledge_after = owner.knowledge_version(remote, root);
        let activity_after = owner.activity_version(remote);
        assert!(knowledge_after > knowledge_before);
        assert!(activity_after > activity_before);
        assert_ne!(knowledge_after, activity_after);
        assert_eq!(owner.arch_map_version(remote, root), map_before);
        for change in &changed {
            assert_eq!(version(&owner, &change.key), change.version.0);
        }

        assert!(owner.publish().is_empty(), "an unchanged mark moved a key");
        assert_eq!(owner.knowledge_version(remote, root), knowledge_after);
        assert_eq!(owner.activity_version(remote), activity_after);
    });
}

#[test]
fn a_repo_file_moves_only_its_own_key() {
    in_storage(|| {
        let owner = owner();
        owner.publish();
        let remote = "northwind/ledger";
        let root = "/src/ledger";
        let activity_before = owner.activity_version(remote);
        let map_before = owner.arch_map_version(remote, root);
        let store = ArtifactStore::new(er_store::root::storage_root());
        let file = er_store::RelPath::new(crate::repo_marks::ARCH_MAP_FILE).unwrap();
        store.write_text(&ledger_scope(), &file, "{}").unwrap();

        let changed = owner.publish();

        assert_eq!(changed.len(), 1);
        assert_eq!(changed[0].key, arch_map_key(remote, root));
        assert!(owner.arch_map_version(remote, root) > map_before);
        assert_eq!(owner.activity_version(remote), activity_before);
    });
}

#[test]
fn an_unread_repo_moves_nothing() {
    in_storage(|| {
        let owner = owner();
        owner.publish();
        write_in_repo_lock(40, "{\"entries\":[]}");
        assert!(owner.publish().is_empty());
        assert!(!owner.versions().iter().any(|(key, _)| matches!(
            key,
            ResourceKey::Knowledge { .. } | ResourceKey::Activity { .. }
        )));
    });
}
