use er_service::test_support::{er_git, er_github, er_store};
use std::sync::Arc;

use er_service::front_end::tabs_record::{TabDescriptor, TabKind};
use er_service::front_end::TabKey;
use er_service::{AppCommand, Command, OpenTarget};

use super::{review_flow_test_state, ReviewFlowTestDir};
use crate::resources::content_routes;
use crate::resources::tab_open::service_new_tab;
use crate::state::DesktopState;

const REMOTE: &str = "acme/widgets";

fn diff() -> String {
    let mut raw = String::new();
    for name in ["a", "b"] {
        raw.push_str(&format!(
            "diff --git a/src/{name}.rs b/src/{name}.rs\n--- a/src/{name}.rs\n+++ b/src/{name}.rs\n@@ -1 +1 @@\n-old\n+new\n"
        ));
    }
    raw
}

pub(super) fn ports() -> er_github::Ports {
    let git: Arc<dyn er_git::Git> = Arc::new(
        er_git::FakeGit::default()
            .with_current_branch(Ok("feature".to_string()))
            .with_detect_base_branch(Ok("main".to_string()))
            .with_diff_shortstat((0, 0, 0))
            .with_diff_raw(Ok(diff()))
            .with_diff_against_branch(Ok(diff()))
            .with_diff_checkout_against_base(Ok(diff()))
            .with_is_merge_in_progress(false)
            .with_remote_url(Ok(format!("https://github.com/{REMOTE}.git"))),
    );
    let github: Arc<dyn er_github::GitHub> = Arc::new(
        er_github::FakeGitHub::default()
            .with_pr_state(Ok("OPEN".to_string()))
            .with_pr_diff_remote(Ok(diff()))
            .with_pr_diff(Ok(diff())),
    );
    er_github::Ports { git, github }
}

pub(super) fn state(dir: &ReviewFlowTestDir) -> DesktopState {
    let mut state = review_flow_test_state(dir);
    let settings = dir.path().join("settings").join("config.toml");
    state.service = crate::service::test_host(ports(), settings, &state.app_owner);
    state
}

pub(super) fn with_storage(test: impl FnOnce(&ReviewFlowTestDir)) {
    let dir = ReviewFlowTestDir::new();
    let storage = dir.path().join("storage");
    er_store::root::with_process_test_storage_root(storage, || test(&dir));
}

fn dir_in(dir: &ReviewFlowTestDir, name: &str) -> String {
    let path = dir.path().join(name);
    std::fs::create_dir_all(&path).unwrap_or_else(|e| panic!("{name}: {e}"));
    path.to_string_lossy().into_owned()
}

fn assert_one_key(state: &DesktopState, step: &str) -> TabKey {
    let view = state.service.registry().tabs_view();
    let active = view.active.expect("an active tab");
    let entry = view.active_entry().expect("the active entry");
    let loaded = content_routes::keyed_content(state, active, None);
    assert!(loaded.is_ok(), "{step}: {:?}", loaded.err());
    let on_actor = state
        .service
        .published_view(&entry.descriptor.workspace_key())
        .and_then(|view| view.tab(active).cloned());
    assert!(
        on_actor.is_some(),
        "{step}: no content under the active key"
    );
    if let Ok(mut desktop) = state.view.lock() {
        desktop.browser_mut(active).url = format!("https://example.invalid/{step}");
    }

    crate::tabs::prune(&state.view, state.service.registry());
    let desktop = state.view.lock().unwrap_or_else(|e| e.into_inner());
    assert!(
        desktop.browser(active).url.ends_with(step),
        "{step}: browser key"
    );
    active
}

pub(super) fn kinds(dir: &ReviewFlowTestDir) -> Vec<(&'static str, TabDescriptor)> {
    let root = dir_in(dir, "repo");
    let mut branch = content_routes::working_tab(root.clone());
    branch.kind = TabKind::LocalBranch;
    branch.branch = Some("feature".to_string());
    let local_pr = content_routes::pr_tab(&OpenTarget::PrReview {
        project_id: "widgets".to_string(),
        remote: REMOTE.to_string(),
        pr_number: 7,
        repo_root: root.clone(),
    });
    let remote_pr = content_routes::pr_tab(&OpenTarget::RemotePr {
        owner: "acme".to_string(),
        repo: "widgets".to_string(),
        number: 7,
        repo_root: String::new(),
    });
    vec![
        ("working", content_routes::working_tab(root)),
        ("local branch", branch),
        (
            "worktree",
            content_routes::working_tab(dir_in(dir, "worktree")),
        ),
        ("local PR", local_pr.expect("local PR tab")),
        ("remote PR", remote_pr.expect("remote PR tab")),
    ]
}

#[test]
fn every_kind_keeps_one_key_through_open_duplicate_and_replace() {
    with_storage(|dir| {
        register_project(&dir_in(dir, "repo"));
        let replacement = content_routes::working_tab(dir_in(dir, "replacement"));
        for (kind, tab) in kinds(dir) {
            let state = state(dir);
            let opened = content_routes::open(&state, tab.clone(), false);
            assert!(opened.is_ok(), "{kind}: {opened:?}");
            assert_one_key(&state, kind);

            let duplicated = service_new_tab(&state);
            assert!(duplicated.is_ok(), "{kind}: {duplicated:?}");
            let duplicate = assert_one_key(&state, &format!("{kind} duplicate"));

            let replaced = content_routes::open(&state, replacement.clone(), true);
            assert!(replaced.is_ok(), "{kind}: {replaced:?}");
            let new = assert_one_key(&state, &format!("{kind} replace"));
            assert_ne!(new, duplicate);
            let view = state.service.registry().tabs_view();
            assert!(
                view.key_at(1).is_none_or(|key| key != duplicate),
                "{kind}: the replaced tab stayed"
            );
            let old_actor = state.service.published_view(&tab.workspace_key());
            assert!(
                old_actor.is_none_or(|view| view.tab(duplicate).is_none()),
                "{kind}: the replaced tab's content stayed"
            );
        }
    });
}

fn register_project(root: &str) {
    let record = er_service::app_records::projects::ProjectRecord {
        id: "widgets".to_string(),
        name: "widgets".to_string(),
        root_path: root.to_string(),
        remote: Some(REMOTE.to_string()),
        ..Default::default()
    };
    let saved = er_store::kinds::projects_pins::update(|file| {
        file.projects.push(record);
        Ok(true)
    });
    assert!(saved.is_ok(), "{saved:?}");
    er_service::app_records::projects::invalidate_load_cache();
}

fn broken_tab(dir: &ReviewFlowTestDir, name: &str) -> TabDescriptor {
    TabDescriptor {
        kind: TabKind::LocalPr,
        pr_number: None,
        ..content_routes::working_tab(dir_in(dir, name))
    }
}

#[test]
fn a_restore_with_every_tab_broken_leaves_a_working_tab_on_the_launch_root() {
    with_storage(|dir| {
        let saved = crate::tabs::save_tabs(&[broken_tab(dir, "gone"), broken_tab(dir, "lost")], 1);
        assert!(saved.is_ok(), "{saved:?}");
        let state = state(dir);
        let launch = dir_in(dir, "launch");

        crate::tabs::restore(
            &state.view,
            state.service.registry(),
            &ports(),
            Some(&launch),
        );

        let view = state.service.registry().tabs_view();
        let tabs: Vec<_> = view
            .tabs
            .iter()
            .map(|tab| {
                (
                    tab.descriptor.kind.clone(),
                    tab.descriptor.repo_root.clone(),
                )
            })
            .collect();
        assert_eq!(tabs, vec![(TabKind::Working, launch.clone())]);
        assert_eq!(Some(view.tabs[0].key), view.active);
        let root = crate::app_owner::startup::launch_root(state.service.registry(), None);
        assert_eq!(root, launch, "the launch root");
    });
}

#[test]
fn the_launch_root_comes_from_the_registry() {
    with_storage(|dir| {
        let (one, two) = (dir_in(dir, "one"), dir_in(dir, "two"));
        let saved = crate::tabs::save_tabs(
            &[
                content_routes::working_tab(one),
                content_routes::working_tab(two.clone()),
            ],
            1,
        );
        assert!(saved.is_ok(), "{saved:?}");
        let state = state(dir);
        crate::tabs::restore(&state.view, state.service.registry(), &ports(), None);

        let registry = state.service.registry();
        let fallback = dir_in(dir, "fallback");
        assert_eq!(
            crate::app_owner::startup::launch_root(registry, Some(&fallback)),
            two
        );
        let remote = content_routes::pr_tab(&OpenTarget::RemotePr {
            owner: "acme".to_string(),
            repo: "widgets".to_string(),
            number: 7,
            repo_root: String::new(),
        })
        .expect("remote PR tab");
        assert!(content_routes::open(&state, remote, false).is_ok());
        assert_eq!(
            crate::app_owner::startup::launch_root(registry, Some(&fallback)),
            fallback
        );
    });
}

#[test]
fn main_takes_the_launch_root_from_the_registry() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/main.rs");
    let raw = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{e}"));
    // Whitespace and a trailing comma dropped, so a rustfmt reflow of the
    // call does not move the check.
    let source = raw
        .split_whitespace()
        .collect::<String>()
        .replace(",)", ")");
    let restore = source.find("tabs::restore(").expect("the restore");
    let read = "letlaunch_root=er_desktop::app_owner::startup::launch_root(\
                service.registry(),restore_root.as_deref());";
    let at = source
        .find(read)
        .expect("the launch root reads the registry");
    assert!(at > restore, "the launch root is read before the restore");
    assert_eq!(
        source.matches("letlaunch_root").count(),
        1,
        "another launch root"
    );
}

#[test]
fn cmd_t_on_a_remote_pr_tab_opens_a_working_tab_with_a_root() {
    with_storage(|dir| {
        let root = dir_in(dir, "widgets");
        register_project(&root);
        let state = state(dir);
        let remote = content_routes::pr_tab(&OpenTarget::RemotePr {
            owner: "acme".to_string(),
            repo: "widgets".to_string(),
            number: 7,
            repo_root: String::new(),
        })
        .expect("remote PR tab");
        assert!(content_routes::open(&state, remote, false).is_ok());

        let opened = service_new_tab(&state);

        assert!(opened.is_ok(), "{opened:?}");
        let view = state.service.registry().tabs_view();
        let active = view.active_entry().expect("an active tab");
        assert_eq!(active.descriptor.kind, TabKind::Working);
        assert_eq!(active.descriptor.repo_root, root);
    });
}

#[test]
fn an_open_pr_is_selected_whatever_its_tab_kind() {
    for remote_first in [false, true] {
        with_storage(|dir| open_one_pr_as_both_kinds(dir, remote_first));
    }
}

fn open_one_pr_as_both_kinds(dir: &ReviewFlowTestDir, remote_first: bool) {
    {
        let root = dir_in(dir, "widgets");
        let local = content_routes::pr_tab(&OpenTarget::PrReview {
            project_id: "widgets".to_string(),
            remote: REMOTE.to_string(),
            pr_number: 7,
            repo_root: root.clone(),
        })
        .expect("local PR tab");
        let remote = content_routes::pr_tab(&OpenTarget::RemotePr {
            owner: "acme".to_string(),
            repo: "widgets".to_string(),
            number: 7,
            repo_root: String::new(),
        })
        .expect("remote PR tab");
        let (open, again) = if remote_first {
            (remote, local)
        } else {
            (local, remote)
        };
        let state = state(dir);
        assert!(content_routes::open(&state, open, false).is_ok());
        let key = state.service.registry().tabs_view().active;
        let other = content_routes::working_tab(dir_in(dir, "other"));
        assert!(content_routes::open(&state, other, false).is_ok());

        let opened = content_routes::open(&state, again.clone(), false);

        assert!(opened.is_ok(), "{opened:?}");
        let view = state.service.registry().tabs_view();
        assert_eq!(view.tabs.len(), 2, "{:?} opened a second tab", again.kind);
        assert_eq!(view.active, key, "the open PR's tab is not active");
    }
}

#[test]
fn two_working_tabs_on_one_repo_keep_two_keys_and_two_contents() {
    with_storage(|dir| {
        let state = state(dir);
        let root = dir_in(dir, "repo");
        for _ in 0..2 {
            let opened =
                content_routes::open(&state, content_routes::working_tab(root.clone()), false);
            assert!(opened.is_ok(), "{opened:?}");
        }
        let view = state.service.registry().tabs_view();
        let keys: Vec<TabKey> = view.tabs.iter().map(|entry| entry.key).collect();
        assert_eq!(keys.len(), 2);
        assert_ne!(keys[0], keys[1]);
        let actor = state
            .service
            .published_view(&root)
            .expect("the repo's actor");
        assert!(keys.iter().all(|key| actor.tab(*key).is_some()));
    });
}

#[test]
fn a_restore_follows_the_registry_and_closes_a_broken_tab() {
    with_storage(|dir| {
        let first = content_routes::working_tab(dir_in(dir, "one"));
        let broken = TabDescriptor {
            kind: TabKind::LocalPr,
            pr_number: None,
            ..content_routes::working_tab(dir_in(dir, "gone"))
        };
        let last = content_routes::working_tab(dir_in(dir, "two"));
        let saved = crate::tabs::save_tabs(&[first, broken, last.clone()], 2);
        assert!(saved.is_ok(), "{saved:?}");
        let state = state(dir);

        crate::tabs::restore(&state.view, state.service.registry(), &ports(), None);

        let view = state.service.registry().tabs_view();
        assert_eq!(view.tabs.len(), 2, "the broken tab stayed open");
        let active = view.active_entry().expect("an active tab");
        assert_eq!(active.descriptor.repo_root, last.repo_root);
    });
}

#[test]
fn a_restore_with_no_saved_tabs_opens_the_launch_root() {
    with_storage(|dir| {
        let state = state(dir);
        crate::tabs::restore(&state.view, state.service.registry(), &ports(), None);
        assert!(state.service.registry().tabs_view().tabs.is_empty());
        let launch = dir_in(dir, "launch");
        crate::tabs::restore(
            &state.view,
            state.service.registry(),
            &ports(),
            Some(&launch),
        );
        let view = state.service.registry().tabs_view();
        let roots: Vec<&str> = view
            .tabs
            .iter()
            .map(|t| t.descriptor.repo_root.as_str())
            .collect();
        assert_eq!(roots, [launch.as_str()]);
        assert_eq!(view.active, Some(view.tabs[0].key));
    });
}

#[test]
fn opening_an_open_pr_selects_its_tab() {
    with_storage(|dir| {
        let state = state(dir);
        let pr = content_routes::pr_tab(&OpenTarget::RemotePr {
            owner: "acme".to_string(),
            repo: "widgets".to_string(),
            number: 7,
            repo_root: String::new(),
        })
        .expect("remote PR tab");
        let first = content_routes::open(&state, pr.clone(), false);
        assert!(first.is_ok(), "{first:?}");
        let key = state.service.registry().tabs_view().active;
        let other = content_routes::open(
            &state,
            content_routes::working_tab(dir_in(dir, "repo")),
            false,
        );
        assert!(other.is_ok(), "{other:?}");

        let again = content_routes::open(&state, pr, false);

        assert!(again.is_ok(), "{again:?}");
        let view = state.service.registry().tabs_view();
        assert_eq!(view.tabs.len(), 2, "the PR opened a second tab");
        assert_eq!(view.active, key, "the open PR's tab is not active");
    });
}

#[test]
fn an_annotation_writes_through_the_registry_tab_content() {
    with_storage(|dir| {
        let state = state(dir);
        let root = dir_in(dir, "repo-under-review");
        let tab = content_routes::working_tab(root.clone());
        let key = open_unloaded(&state, &tab);
        assert!(state.service.tab_content(key, &tab).is_none());

        let written =
            content_routes::write_keyed(&state, key, None, |context| Command::MarkReviewed {
                context,
                path: "src/a.rs".to_string(),
                reviewed: true,
            });

        assert!(written.is_ok(), "{written:?}");
        let content = state
            .service
            .tab_content(key, &tab)
            .expect("the route loaded it");
        assert!(content.reviewed.marks.contains_key("src/a.rs"));
        assert_eq!(content.context.repo_root, root);
    });
}

fn open_unloaded(state: &DesktopState, tab: &TabDescriptor) -> TabKey {
    let opened = state
        .service
        .registry()
        .send(AppCommand::NewTab { tab: tab.clone() });
    assert!(opened.is_ok(), "{opened:?}");
    state
        .service
        .registry()
        .tabs_view()
        .active
        .expect("the new tab")
}

fn slow_state(dir: &ReviewFlowTestDir) -> DesktopState {
    let git = er_git::FakeGit::default()
        .with_current_branch(Ok("feature".to_string()))
        .with_detect_base_branch(Ok("main".to_string()))
        .with_diff_shortstat((0, 0, 0))
        .with_diff_raw(Ok(diff()))
        .with_diff_raw_hook(|| std::thread::sleep(std::time::Duration::from_millis(300)))
        .with_is_merge_in_progress(false)
        .with_remote_url(Ok(format!("https://github.com/{REMOTE}.git")));
    let ports = er_github::Ports {
        git: Arc::new(git),
        ..ports()
    };
    let mut state = review_flow_test_state(dir);
    let settings = dir.path().join("settings").join("config.toml");
    state.service = crate::service::test_host(ports, settings, &state.app_owner);
    state
}

#[test]
fn an_open_whose_tab_a_later_open_replaces_while_it_loads_succeeds() {
    with_storage(|dir| {
        let state = Arc::new(slow_state(dir));
        let first = {
            let state = Arc::clone(&state);
            let tab = content_routes::working_tab(dir_in(dir, "first"));
            std::thread::spawn(move || content_routes::open(&state, tab, false))
        };
        while state.service.registry().tabs_view().tabs.is_empty() {
            std::thread::yield_now();
        }

        let second = content_routes::open(
            &state,
            content_routes::working_tab(dir_in(dir, "second")),
            true,
        );

        assert!(second.is_ok(), "{second:?}");
        let first = first.join().expect("the first open finished");
        assert!(first.is_ok(), "{first:?}");
        let view = state.service.registry().tabs_view();
        assert_eq!(view.tabs.len(), 1, "the replaced tab stayed");
    });
}
