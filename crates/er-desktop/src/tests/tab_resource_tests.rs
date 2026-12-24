use er_service::test_support::{er_core, er_git, er_github, er_store};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use er_protocol::{
    Ack, BrowserLayout, Command, ErErrorKind, PrOpenHint, Resource, ResourceChanged, ResourceKey,
    TabKind,
};
use er_service::front_end::TabKey;
use er_service::wire_tab_key;
use url::Url;

use super::{on_a_thread, review_flow_test_state, ReviewFlowTestDir};
use crate::browser_children::{
    speaks_for_active_tab, ChildSurfaces, ChildWebviews, PageStep, PaneBounds, TabChildren,
};
use crate::browser_presentation::{Present, Presentation, PresentationOwner};
use crate::browser_registry::BrowserRegistry;
use crate::browser_webview::{BrowserWebviewState, TabWebviews};
use crate::resources::content_routes;
use crate::resources::routed::Effects;
use crate::resources::send::apply;
use crate::state::DesktopState;
use crate::view_state::ViewStateHandle;

const REMOTE: &str = "acme/widgets";
const WAIT: Duration = Duration::from_secs(5);

fn diff() -> String {
    "diff --git a/src/a.rs b/src/a.rs\n--- a/src/a.rs\n+++ b/src/a.rs\n@@ -1 +1 @@\n-a\n+b\n"
        .to_string()
}

fn ports() -> er_github::Ports {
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
            .with_pr_diff(Ok(diff()))
            .with_pr_head_oid_remote(Ok("head-1".to_string()))
            .with_overview_remote(Ok(Some(remote_overview())))
            .with_commits_remote(Ok(Vec::new())),
    );
    er_github::Ports { git, github }
}

fn remote_overview() -> er_core::pr_overview::PrOverviewData {
    er_core::pr_overview::PrOverviewData {
        number: 7,
        title: "T".to_string(),
        body: String::new(),
        state: "OPEN".to_string(),
        author: "octo".to_string(),
        url: String::new(),
        base_branch: "main".to_string(),
        head_branch: "feature".to_string(),
        checks: Vec::new(),
        reviewers: Vec::new(),
    }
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

pub(super) fn dir_in(dir: &ReviewFlowTestDir, name: &str) -> String {
    let path = dir.path().join(name);
    std::fs::create_dir_all(&path).unwrap_or_else(|e| panic!("{name}: {e}"));
    path.to_string_lossy().into_owned()
}

pub(super) fn register_project(root: &str) {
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

#[derive(Default)]
struct Webviews {
    steps: Mutex<Vec<(&'static str, TabKey)>>,
}

impl Webviews {
    fn record(&self, step: &'static str, key: TabKey) -> Result<(), er_protocol::ErError> {
        if let Ok(mut steps) = self.steps.lock() {
            steps.push((step, key));
        }
        Ok(())
    }
}

impl TabWebviews for Webviews {
    fn show(&self, _: &ViewStateHandle, key: TabKey) -> Result<(), er_protocol::ErError> {
        self.record("show", key)
    }

    fn navigate(&self, _: &ViewStateHandle, key: TabKey) -> Result<(), er_protocol::ErError> {
        self.record("navigate", key)
    }

    fn navigate_hidden(
        &self,
        _: &ViewStateHandle,
        key: TabKey,
    ) -> Result<(), er_protocol::ErError> {
        self.record("navigate_hidden", key)
    }

    fn sync_chrome(
        &self,
        _: &ViewStateHandle,
        key: TabKey,
        _: bool,
    ) -> Result<(), er_protocol::ErError> {
        self.record("sync", key)
    }

    fn step(
        &self,
        _: &DesktopState,
        key: TabKey,
        step: PageStep,
    ) -> Result<bool, er_protocol::ErError> {
        let name = match step {
            PageStep::Back => "back",
            PageStep::Forward => "forward",
            PageStep::Stop => "stop",
            PageStep::Reload => "reload",
        };
        self.record(name, key)?;
        Ok(true)
    }
}

pub(super) fn send_on_a_thread(
    state: &DesktopState,
    command: Command,
    picked: Option<String>,
) -> Result<Ack, er_protocol::ErError> {
    let what = format!("{command:?}");
    on_a_thread(state, &what, move |state| {
        let pick = move || picked.clone();
        let effects = Effects {
            notify: &|_, _| {},
            check_update: || panic!("no update check in this test"),
            webviews: &crate::browser_webview::NoWebviews,
            pick_folder: &pick,
        };
        apply(state, command, &effects).map(|applied| applied.ack)
    })
}

fn send_tab_command(state: &DesktopState, command: Command) -> er_service::TabsView {
    let what = format!("{command:?}");
    let ack = send_on_a_thread(state, command, None).unwrap_or_else(|e| panic!("{what}: {e:?}"));
    let view = state.service.registry().tabs_view();
    let version = crate::resources::version(state, ResourceKey::Tabs);
    let version = version.unwrap_or_else(|e| panic!("{what}: {e:?}"));
    assert!(version.0 >= view.revision, "{what}: {version:?}");
    assert_eq!(
        ack.changed,
        vec![ResourceChanged {
            key: ResourceKey::Tabs,
            version,
        }],
        "{what}"
    );
    (*view).clone()
}

fn wire(key: TabKey) -> er_protocol::TabKey {
    wire_tab_key(key)
}

fn strip(state: &DesktopState) -> Vec<(TabKind, String)> {
    let view = state.service.registry().tabs_view();
    er_service::tabs_resource(&view)
        .tabs
        .into_iter()
        .map(|row| (row.kind, row.label))
        .collect()
}

#[test]
fn every_tab_command_and_open_answers_through_er_send() {
    with_storage(|dir| {
        let state = state(dir);
        let one = dir_in(dir, "widgets");
        let two = dir_in(dir, "gadgets");
        register_project(&one);

        let project = || "widgets".to_string();
        send_tab_command(
            &state,
            Command::SetActiveProject {
                project_id: project(),
            },
        );
        let picked = send_on_a_thread(&state, Command::OpenWorktree, Some(two.clone()));
        assert!(picked.is_ok(), "open_worktree: {picked:?}");
        let cancelled = send_on_a_thread(&state, Command::OpenWorktree, None);
        assert_eq!(cancelled.map(|ack| ack.changed), Ok(Vec::new()));
        send_tab_command(&state, Command::NewTab);
        assert_eq!(
            strip(&state),
            vec![
                (TabKind::Working, "widgets".to_string()),
                (TabKind::Working, "gadgets".to_string()),
                (TabKind::Working, "gadgets".to_string()),
            ]
        );

        let first = state.service.registry().tabs_view().tabs[0].key;
        let view = send_tab_command(&state, Command::SelectTab { key: wire(first) });
        assert_eq!(view.active, Some(first));
        let view = send_tab_command(
            &state,
            Command::ReorderTabs {
                key: wire(first),
                to_idx: 2,
            },
        );
        assert_eq!(view.tabs[2].key, first);
        assert_eq!(view.active, Some(first));
        let closed = view.tabs[0].key;
        let view = send_tab_command(&state, Command::CloseTab { key: wire(closed) });
        assert!(view.tabs.iter().all(|tab| tab.key != closed));
        let gone = send_on_a_thread(&state, Command::SelectTab { key: wire(closed) }, None);
        assert_eq!(gone.map_err(|e| e.kind), Err(ErErrorKind::NotFound));

        let opens = [
            Command::OpenLocalBranch {
                project_id: project(),
                name: "feature".into(),
                replace: false,
            },
            Command::OpenProjectBranch {
                project_id: project(),
                branch: "topic".into(),
                replace: false,
            },
            Command::OpenRemotePr {
                owner: "acme".into(),
                repo: "gadgets".into(),
                number: 7,
                replace: false,
            },
            Command::OpenPrUrl {
                url: "https://github.com/acme/tools/pull/8".into(),
                replace: false,
            },
            Command::OpenPrReview {
                project_id: project(),
                pr_number: 9,
                replace: false,
            },
        ];
        for open in opens {
            let what = format!("{open:?}");
            let before = state.service.registry().tabs_view().tabs.len();
            let view = send_tab_command(&state, open);
            assert_eq!(view.tabs.len(), before + 1, "{what}");
        }
        let rows = er_service::tabs_resource(&state.service.registry().tabs_view()).tabs;
        let tail: Vec<_> = rows[rows.len() - 5..]
            .iter()
            .map(|row| (row.kind, row.label.clone()))
            .collect();
        assert_eq!(
            tail,
            vec![
                (TabKind::LocalBranch, "feature".to_string()),
                (TabKind::LocalBranch, "topic".to_string()),
                (TabKind::RemotePr, "gadgets#7".to_string()),
                (TabKind::RemotePr, "tools#8".to_string()),
                (TabKind::LocalPr, "widgets#9".to_string()),
            ]
        );

        for prefetch in [
            Command::PrefetchPrOpen {
                project_id: project(),
                pr_number: 9,
                hint: PrOpenHint {
                    base_ref: "main".into(),
                    head_ref: "topic".into(),
                    head_oid: "abc".into(),
                    updated_at: "2026-11-19T00:00:00Z".into(),
                },
            },
            Command::PrefetchRemotePrOpen {
                owner: "acme".into(),
                repo: "gadgets".into(),
                number: 7,
            },
        ] {
            let what = format!("{prefetch:?}");
            let ack = send_on_a_thread(&state, prefetch, None);
            assert_eq!(ack.map(|ack| ack.changed), Ok(Vec::new()), "{what}");
        }
    });
}

pub(super) fn two_tabs(state: &DesktopState, dir: &ReviewFlowTestDir) -> (TabKey, TabKey) {
    for name in ["one", "two"] {
        let tab = content_routes::working_tab(dir_in(dir, name));
        let opened = on_a_thread(state, "open", move |state| {
            content_routes::open(state, tab, false)
        });
        assert!(opened.is_ok(), "{opened:?}");
    }
    let view = state.service.registry().tabs_view();
    let keys = (view.tabs[0].key, view.tabs[1].key);
    assert_eq!(view.active, Some(keys.1));
    keys
}

fn browser_of(state: &DesktopState, key: TabKey) -> crate::view_state::TabBrowserState {
    state
        .view
        .lock()
        .map(|view| view.browser(key))
        .unwrap_or_default()
}

#[test]
fn update_tab_browser_writes_the_tab_it_names_and_navigates_it() {
    with_storage(|dir| {
        let state = state(dir);
        let (first, active) = two_tabs(&state, dir);
        let webviews = Arc::new(Webviews::default());

        let sent = Arc::clone(&webviews);
        let ack = on_a_thread(&state, "update_tab_browser", move |state| {
            let effects = Effects {
                notify: &|_, _| {},
                check_update: || panic!("no update check in this test"),
                webviews: &*sent,
                pick_folder: &|| None,
            };
            let command = Command::UpdateTabBrowser {
                tab: wire(active),
                layout: Some(BrowserLayout::Split),
                url: Some("http://localhost:5173/".into()),
                navigate: true,
                annotate: None,
                tooltips: Some(true),
                split_ratio: None,
            };
            apply(state, command, &effects).map(|applied| applied.ack)
        });
        let ack = ack.unwrap_or_else(|e| panic!("update_tab_browser: {e:?}"));
        let written = browser_of(&state, active);
        assert_eq!(written.url, "http://localhost:5173/");
        assert_eq!(written.layout, crate::view_state::BrowserLayout::Split);
        assert!(written.show_tooltips);
        assert_eq!(browser_of(&state, first), Default::default());

        let fetched = crate::resources::fetch(&state, ResourceKey::View { tab: wire(active) })
            .unwrap_or_else(|e| panic!("view fetch: {e:?}"));
        assert_eq!(
            ack.changed,
            vec![ResourceChanged {
                key: ResourceKey::View { tab: wire(active) },
                version: fetched.version,
            }]
        );
        match fetched.value {
            Resource::View(view) => {
                assert_eq!(view.browser.layout, BrowserLayout::Split);
                assert_eq!(view.browser.url, "http://localhost:5173/");
            }
            other => panic!("not a view: {other:?}"),
        }

        let steps = webviews.steps.lock().map(|s| s.clone()).unwrap_or_default();
        assert_eq!(steps, vec![("navigate", active)]);
    });
}

#[test]
fn cycle_tab_browser_layout_through_er_send_moves_the_tab_it_names() {
    with_storage(|dir| {
        let state = state(dir);
        let (first, active) = two_tabs(&state, dir);
        let webviews = Arc::new(Webviews::default());

        let sent = Arc::clone(&webviews);
        let ack = on_a_thread(&state, "cycle_tab_browser_layout", move |state| {
            let effects = Effects {
                notify: &|_, _| {},
                check_update: || panic!("no update check in this test"),
                webviews: &*sent,
                pick_folder: &|| None,
            };
            let command = Command::CycleTabBrowserLayout { tab: wire(active) };
            apply(state, command, &effects).map(|applied| applied.ack)
        });
        let ack = ack.unwrap_or_else(|e| panic!("cycle_tab_browser_layout: {e:?}"));
        let layout = browser_of(&state, active).layout;
        assert_eq!(layout, crate::view_state::BrowserLayout::Split);
        assert_eq!(browser_of(&state, first), Default::default());

        let fetched = crate::resources::fetch(&state, ResourceKey::View { tab: wire(active) })
            .unwrap_or_else(|e| panic!("view fetch: {e:?}"));
        assert_eq!(
            ack.changed,
            vec![ResourceChanged {
                key: ResourceKey::View { tab: wire(active) },
                version: fetched.version,
            }]
        );
        let steps = webviews.steps.lock().map(|s| s.clone()).unwrap_or_default();
        assert_eq!(steps, vec![("show", active)]);
    });
}

fn apply_with(
    state: &DesktopState,
    webviews: &Arc<Webviews>,
    command: Command,
) -> Result<Ack, er_protocol::ErError> {
    let sent = Arc::clone(webviews);
    let what = format!("{command:?}");
    on_a_thread(state, &what, move |state| {
        let effects = Effects {
            notify: &|_, _| {},
            check_update: || panic!("no update check in this test"),
            webviews: &*sent,
            pick_folder: &|| None,
        };
        apply(state, command, &effects).map(|applied| applied.ack)
    })
}

fn steps(webviews: &Webviews) -> Vec<(&'static str, TabKey)> {
    webviews.steps.lock().map(|s| s.clone()).unwrap_or_default()
}

fn browser_update(tab: TabKey, layout: Option<BrowserLayout>, url: Option<&str>) -> Command {
    Command::UpdateTabBrowser {
        tab: wire(tab),
        layout,
        url: url.map(str::to_string),
        navigate: true,
        annotate: None,
        tooltips: None,
        split_ratio: None,
    }
}

#[test]
fn a_navigate_for_a_background_tab_moves_its_hidden_page_without_showing_it() {
    with_storage(|dir| {
        let state = state(dir);
        let (background, active) = two_tabs(&state, dir);
        let webviews = Arc::new(Webviews::default());

        let navigated = apply_with(
            &state,
            &webviews,
            browser_update(
                background,
                Some(BrowserLayout::Split),
                Some("localhost:3000"),
            ),
        );
        assert!(navigated.is_ok(), "{navigated:?}");
        let cycled = apply_with(
            &state,
            &webviews,
            Command::CycleTabBrowserLayout {
                tab: wire(background),
            },
        );
        assert!(cycled.is_ok(), "{cycled:?}");

        let written = browser_of(&state, background);
        assert_eq!(written.url, "http://localhost:3000/");
        assert_eq!(written.layout, crate::view_state::BrowserLayout::Fullscreen);
        assert_eq!(browser_of(&state, active), Default::default());
        assert_eq!(steps(&webviews), vec![("navigate_hidden", background)]);
    });
}

#[test]
fn a_background_navigate_then_a_switch_shows_the_navigated_page() {
    with_storage(|dir| {
        let state = state(dir);
        let (background, _) = two_tabs(&state, dir);
        let webviews = Arc::new(Webviews::default());

        let navigated = apply_with(
            &state,
            &webviews,
            browser_update(
                background,
                Some(BrowserLayout::Split),
                Some("localhost:3000/b"),
            ),
        );
        assert!(navigated.is_ok(), "{navigated:?}");
        let selected = apply_with(
            &state,
            &webviews,
            Command::SelectTab {
                key: wire(background),
            },
        );
        assert!(selected.is_ok(), "{selected:?}");
        let cycled = apply_with(
            &state,
            &webviews,
            Command::CycleTabBrowserLayout {
                tab: wire(background),
            },
        );
        assert!(cycled.is_ok(), "{cycled:?}");

        assert_eq!(
            browser_of(&state, background).url,
            "http://localhost:3000/b"
        );
        assert_eq!(
            steps(&webviews),
            vec![("navigate_hidden", background), ("show", background)]
        );
    });
}

#[test]
fn opening_a_url_in_a_hidden_pane_navigates_in_one_command() {
    with_storage(|dir| {
        let state = state(dir);
        let (_, active) = two_tabs(&state, dir);
        let webviews = Arc::new(Webviews::default());

        let opened = apply_with(
            &state,
            &webviews,
            browser_update(
                active,
                Some(BrowserLayout::Split),
                Some("http://localhost:5173/b"),
            ),
        );
        assert!(opened.is_ok(), "{opened:?}");

        let written = browser_of(&state, active);
        assert_eq!(written.layout, crate::view_state::BrowserLayout::Split);
        assert_eq!(written.url, "http://localhost:5173/b");
        assert_eq!(steps(&webviews), vec![("navigate", active)]);
    });
}

#[test]
fn a_navigate_to_a_bad_address_answers_invalid_and_writes_nothing() {
    with_storage(|dir| {
        let state = state(dir);
        let (_, active) = two_tabs(&state, dir);
        let webviews = Arc::new(Webviews::default());

        for url in ["javascript:alert(1)", "ftp://x", "how do I center a div"] {
            let refused = apply_with(
                &state,
                &webviews,
                browser_update(active, Some(BrowserLayout::Split), Some(url)),
            )
            .map_err(|e| e.kind);
            assert_eq!(refused, Err(ErErrorKind::Invalid), "{url}");
        }
        assert_eq!(browser_of(&state, active), Default::default());
        assert_eq!(steps(&webviews), Vec::new());
    });
}

#[test]
fn a_browser_command_for_a_closed_tab_answers_not_found() {
    with_storage(|dir| {
        let state = state(dir);
        let (closed, active) = two_tabs(&state, dir);
        let ack = send_on_a_thread(&state, Command::CloseTab { key: wire(closed) }, None);
        assert!(ack.is_ok(), "{ack:?}");
        let webviews = Arc::new(Webviews::default());

        for command in [
            Command::UpdateTabBrowser {
                tab: wire(closed),
                layout: Some(BrowserLayout::Split),
                url: None,
                navigate: false,
                annotate: None,
                tooltips: None,
                split_ratio: None,
            },
            Command::CycleTabBrowserLayout { tab: wire(closed) },
        ] {
            let what = format!("{command:?}");
            let refused = apply_with(&state, &webviews, command).map_err(|e| e.kind);
            assert_eq!(refused, Err(ErErrorKind::NotFound), "{what}");
        }
        assert_eq!(browser_of(&state, active), Default::default());
        assert_eq!(steps(&webviews), Vec::new());
    });
}

#[test]
fn a_layout_change_shows_the_page_without_navigating_it() {
    with_storage(|dir| {
        let state = state(dir);
        let (_, active) = two_tabs(&state, dir);
        let webviews = Arc::new(Webviews::default());

        let ack = apply_with(
            &state,
            &webviews,
            Command::UpdateTabBrowser {
                tab: wire(active),
                layout: Some(BrowserLayout::Split),
                url: None,
                navigate: false,
                annotate: None,
                tooltips: None,
                split_ratio: None,
            },
        );
        assert!(ack.is_ok(), "{ack:?}");
        let ack = apply_with(&state, &webviews, Command::SelectTab { key: wire(active) });
        assert!(ack.is_ok(), "{ack:?}");
        assert_eq!(steps(&webviews), vec![("show", active)]);
    });
}

/// The bodies the tab arm calls take `DesktopState`, which still reaches the
/// Tauri app through `tauri_app_handle`. That handle is `None` in tests, so the
/// thread-run tests cannot see a lock taken through it; this scan can. It
/// reads each named body; the helpers those bodies call go unscanned.
#[test]
fn no_body_the_tab_arm_calls_reaches_the_app() {
    let commands = include_str!("../resources/tab_open.rs");
    let routes = include_str!("../resources/content_routes.rs");
    let bodies = [
        (commands, "fn service_open("),
        (commands, "fn service_open_pr_url("),
        (commands, "fn service_open_remote_pr("),
        (commands, "fn service_open_pr_review("),
        (commands, "fn service_open_folder("),
        (commands, "fn service_open_project_branch("),
        (commands, "fn service_set_active_project("),
        (commands, "fn service_new_tab("),
        (commands, "pub(crate) fn prefetch_pr_open_impl("),
        (commands, "pub(crate) fn prefetch_remote_pr_open_impl("),
        (routes, "fn open("),
        (routes, "fn app_command("),
        (routes, "fn close_key("),
        (routes, "fn drop_content("),
    ];
    let forbidden = ["tauri_app_handle", ".app.lock"];
    for (source, signature) in bodies {
        let body = source
            .split_once(signature)
            .and_then(|(_, rest)| rest.split_once("\n}\n"))
            .map(|(body, _)| body)
            .unwrap_or_else(|| panic!("no {signature}"));
        assert!(
            body.contains("DesktopState"),
            "{signature} does not take DesktopState"
        );
        for name in forbidden {
            assert!(!body.contains(name), "{signature} names {name}");
        }
    }
}

#[test]
fn a_close_prunes_the_closed_tabs_view() {
    with_storage(|dir| {
        let state = state(dir);
        let (first, closed) = two_tabs(&state, dir);
        for key in [first, closed] {
            if let Ok(mut view) = state.view.lock() {
                view.browser_mut(key).url = "http://localhost:5173/".into();
            }
        }
        crate::tabs::follow_service(&state.service, Arc::clone(&state.view));

        let pruned = on_a_thread(&state, "close_tab", move |state| {
            let effects = Effects {
                notify: &|_, _| {},
                check_update: || panic!("no update check in this test"),
                webviews: &crate::browser_webview::NoWebviews,
                pick_folder: &|| None,
            };
            let closed_tab = Command::CloseTab { key: wire(closed) };
            let ack = apply(state, closed_tab, &effects).map(|applied| applied.ack);
            assert!(ack.is_ok(), "{ack:?}");
            let deadline = Instant::now() + WAIT;
            while !browser_of(state, closed).url.is_empty() {
                if Instant::now() > deadline {
                    return false;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            true
        });

        assert!(pruned, "the closed tab's browser state stayed");
        assert_eq!(browser_of(&state, first).url, "http://localhost:5173/");
    });
}

#[test]
#[ignore = "latency harness: run with --ignored --nocapture and paste the numbers in the PR; never a CI assertion"]
fn the_open_target_reports_its_median() {
    const RUNS: usize = 50;
    const WARMUP: usize = 5;
    with_storage(|dir| {
        let state = state(dir);
        let (first, _) = two_tabs(&state, dir);
        let effects = Effects {
            notify: &|_, _| {},
            check_update: || panic!("no update check in this test"),
            webviews: &crate::browser_webview::NoWebviews,
            pick_folder: &|| None,
        };
        let mut samples = Vec::with_capacity(RUNS);
        let mut bytes = 0;
        for run in 0..RUNS {
            let started = Instant::now();
            let ack = apply(&state, Command::NewTab, &effects)
                .unwrap_or_else(|e| panic!("new_tab: {e:?}"))
                .ack;
            let keys: Vec<ResourceKey> = ack.changed.into_iter().map(|c| c.key).collect();
            let fetched: Vec<_> = keys
                .into_iter()
                .map(|key| crate::resources::fetch(&state, key))
                .collect::<Result<_, _>>()
                .unwrap_or_else(|e| panic!("fetch: {e:?}"));
            bytes = serde_json::to_vec(&fetched).map(|v| v.len()).unwrap_or(0);
            if run >= WARMUP {
                samples.push(started.elapsed());
            }
            let opened = state.service.registry().tabs_view().active;
            if let Some(opened) = opened.filter(|key| *key != first) {
                let close = Command::CloseTab { key: wire(opened) };
                let _ = apply(&state, close, &effects);
            }
        }
        samples.sort_unstable();
        let median = samples[samples.len() / 2];
        println!("open target: median {median:?}, answer {bytes} bytes");
    });
}

fn tabs_json(dir: &ReviewFlowTestDir) -> Vec<u8> {
    fn find(path: &std::path::Path) -> Option<std::path::PathBuf> {
        if path.file_name().is_some_and(|name| name == "tabs.json") {
            return Some(path.to_path_buf());
        }
        std::fs::read_dir(path)
            .ok()?
            .flatten()
            .find_map(|entry| find(&entry.path()))
    }
    let path = find(&dir.path().join("storage")).unwrap_or_else(|| panic!("no tabs.json"));
    std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

#[test]
fn a_close_ends_only_its_terminal_and_a_reorder_ends_none() {
    use crate::terminal::tests::{sh, wait_until};

    with_storage(|dir| {
        let state = state(dir);
        let (first, closed) = two_tabs(&state, dir);
        let id = |key: TabKey| format!("tab-{}", key.get());
        for key in [first, closed] {
            crate::terminal::open(
                &state.terminals,
                &id(key),
                || sh(dir.path()),
                |_| true,
                |_| {},
            )
            .unwrap_or_else(|e| panic!("{e}"));
        }
        crate::tabs::follow_terminals(&state.service, Arc::clone(&state.terminals));
        let held = || -> Vec<String> {
            let sessions = state.terminals.lock().unwrap_or_else(|e| panic!("{e}"));
            sessions.keys().cloned().collect()
        };

        let reorder = Command::ReorderTabs {
            key: wire(first),
            to_idx: 1,
        };
        send_tab_command(&state, reorder);
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(held().len(), 2, "a reorder ended a shell");

        send_tab_command(&state, Command::CloseTab { key: wire(closed) });
        wait_until("the closed tab's shell to end", || held().len() == 1);
        assert_eq!(held(), [id(first)]);
    });
}

#[test]
fn a_close_closes_only_its_browser_and_a_reorder_closes_none() {
    with_storage(|dir| {
        let state = state(dir);
        let (first, closed) = two_tabs(&state, dir);
        let tab = content_routes::working_tab(dir_in(dir, "three"));
        let opened = on_a_thread(&state, "open", move |state| {
            content_routes::open(state, tab, false)
        });
        assert!(opened.is_ok(), "{opened:?}");
        let third = state.service.registry().tabs_view().tabs[2].key;
        let browsers = BrowserRegistry::default();
        for key in [first, closed, third] {
            browsers.bump(key);
        }
        let closed_label = browsers.entry(closed).label;
        let seen = Arc::new(Mutex::new(Vec::new()));
        let record = Arc::clone(&seen);
        crate::tabs::follow_browsers(&state.service, browsers.clone(), move |key, label| {
            if let Ok(mut seen) = record.lock() {
                seen.push((key, label.to_string()));
            }
        });

        let reorder = Command::ReorderTabs {
            key: wire(first),
            to_idx: 2,
        };
        send_tab_command(&state, reorder);
        send_tab_command(&state, Command::CloseTab { key: wire(closed) });
        let deadline = Instant::now() + WAIT;
        while seen.lock().map(|seen| seen.is_empty()).unwrap_or(true) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }

        let seen = seen.lock().map(|seen| seen.clone()).unwrap_or_default();
        assert_eq!(seen, vec![(closed, closed_label)]);
        let mut kept = browsers.keys();
        kept.sort();
        assert_eq!(kept, vec![first, third]);
        let saved = tabs_json(dir);
        for key in [first, third] {
            browsers.bump(key);
        }
        assert_eq!(tabs_json(dir), saved);
        let text = String::from_utf8_lossy(&saved);
        assert!(!text.contains("review-browser"), "{text}");
        assert!(!text.contains("generation"), "{text}");
    });
}

#[test]
fn a_browser_tab_key_resolves_only_while_its_tab_is_open() {
    with_storage(|dir| {
        let state = state(dir);
        let (inactive, closed) = two_tabs(&state, dir);
        assert_eq!(
            crate::browser_webview::tab_key(&state, wire(inactive)).ok(),
            Some(inactive)
        );
        send_tab_command(&state, Command::CloseTab { key: wire(closed) });
        let gone = crate::browser_webview::tab_key(&state, wire(closed));
        assert_eq!(gone.map_err(|e| e.kind), Err(ErErrorKind::NotFound));
    });
}

type DuringCreate = Box<dyn FnOnce() + Send>;

#[derive(Default)]
struct Children {
    pages: Mutex<HashMap<String, Url>>,
    shown: Mutex<HashSet<String>>,
    placed: Mutex<HashMap<String, PaneBounds>>,
    created: Mutex<Vec<(TabKey, String, Url)>>,
    fail_create: Mutex<bool>,
    during_create: Mutex<Option<DuringCreate>>,
    announced: Mutex<Vec<(String, Option<Url>)>>,
    stepped: Mutex<Vec<(String, PageStep)>>,
}

impl Children {
    fn page(&self, label: &str) -> Option<Url> {
        self.pages.lock().ok()?.get(label).cloned()
    }

    fn shown(&self) -> Vec<String> {
        let shown = self.shown.lock().map(|s| s.clone()).unwrap_or_default();
        shown.into_iter().collect()
    }

    fn on_screen(&self, label: &str) -> Option<PaneBounds> {
        if !self.shown().iter().any(|shown| shown == label) {
            return None;
        }
        self.placed.lock().ok()?.get(label).copied()
    }

    fn announced(&self) -> Vec<(String, Option<Url>)> {
        self.announced.lock().map(|a| a.clone()).unwrap_or_default()
    }

    fn created(&self) -> Vec<(TabKey, String, Url)> {
        self.created.lock().map(|c| c.clone()).unwrap_or_default()
    }
}

impl ChildWebviews for Children {
    fn url(&self, label: &str) -> Option<Option<Url>> {
        self.page(label).map(Some)
    }

    fn create(&self, key: TabKey, label: &str, target: Url) -> Result<(), String> {
        if self.fail_create.lock().map(|fail| *fail).unwrap_or(false) {
            return Err("the webview could not be created".into());
        }
        let during = self
            .during_create
            .lock()
            .ok()
            .and_then(|mut hook| hook.take());
        if let Some(during) = during {
            during();
        }
        if let Ok(mut created) = self.created.lock() {
            created.push((key, label.to_string(), target.clone()));
        }
        self.load(label, target)?;
        self.place(label, CREATED)?;
        let mut shown = self.shown.lock().map_err(|e| e.to_string())?;
        shown.insert(label.to_string());
        Ok(())
    }

    fn load(&self, label: &str, target: Url) -> Result<(), String> {
        let mut pages = self.pages.lock().map_err(|e| e.to_string())?;
        pages.insert(label.to_string(), target);
        Ok(())
    }

    fn place(&self, label: &str, bounds: PaneBounds) -> Result<(), String> {
        if self.page(label).is_some() {
            let mut placed = self.placed.lock().map_err(|e| e.to_string())?;
            placed.insert(label.to_string(), bounds);
        }
        Ok(())
    }

    fn show(&self, label: &str, _: bool) -> Result<(), String> {
        if self.page(label).is_some() {
            let mut shown = self.shown.lock().map_err(|e| e.to_string())?;
            shown.insert(label.to_string());
        }
        Ok(())
    }

    fn park(&self, label: &str) {
        if let Ok(mut shown) = self.shown.lock() {
            shown.remove(label);
        }
        if let Ok(mut placed) = self.placed.lock() {
            placed.remove(label);
        }
    }

    fn close(&self, label: &str) {
        self.park(label);
        if let Ok(mut pages) = self.pages.lock() {
            pages.remove(label);
        }
    }

    fn refocus(&self) {}

    fn step(&self, label: &str, step: PageStep) -> Result<(), String> {
        let mut stepped = self.stepped.lock().map_err(|e| e.to_string())?;
        stepped.push((label.to_string(), step));
        Ok(())
    }

    fn announce(&self, label: &str) {
        let page = self.page(label);
        if let Ok(mut announced) = self.announced.lock() {
            announced.push((label.to_string(), page));
        }
    }
}

struct Inline<'a> {
    owner: &'a PresentationOwner,
    surfaces: ChildSurfaces<'a>,
}

impl Present for Inline<'_> {
    fn change(&self, change: &mut dyn FnMut(&mut Presentation)) {
        self.owner.change(change);
        let errors = self.owner.apply(&self.surfaces);
        assert!(errors.is_empty(), "{errors:?}");
    }
}

#[derive(Clone)]
struct Panes {
    children: Arc<Children>,
    browsers: BrowserRegistry,
    state: Arc<BrowserWebviewState>,
    owner: PresentationOwner,
    placed: bool,
    seq: Arc<Mutex<u64>>,
}

impl Default for Panes {
    fn default() -> Self {
        Self::preserving(true, false)
    }
}

impl Panes {
    fn preserving(pages: bool, placed: bool) -> Self {
        Self {
            children: Arc::default(),
            browsers: BrowserRegistry::default(),
            state: Arc::default(),
            owner: PresentationOwner::new(pages),
            placed,
            seq: Arc::default(),
        }
    }

    fn placed() -> Self {
        Self::preserving(true, true)
    }

    fn run<T>(&self, body: impl FnOnce(&TabChildren<'_>) -> T) -> T {
        let presenter = Inline {
            owner: &self.owner,
            surfaces: ChildSurfaces {
                children: &*self.children,
                browsers: &self.browsers,
                state: &self.state,
                view: None,
            },
        };
        body(&TabChildren {
            children: &*self.children,
            browsers: &self.browsers,
            state: &self.state,
            presenter: &presenter,
        })
    }

    fn present(
        &self,
        state: &DesktopState,
        key: TabKey,
        bounds: Option<PaneBounds>,
    ) -> Result<(), er_protocol::ErError> {
        let seq = self.seq.lock().map(|mut seq| {
            *seq += 1;
            *seq
        });
        let seq = seq.unwrap_or_default();
        self.run(|children| children.present(state, key, bounds, seq))
    }

    fn settle(&self) {
        let errors = self.owner.apply(&ChildSurfaces {
            children: &*self.children,
            browsers: &self.browsers,
            state: &self.state,
            view: None,
        });
        assert!(errors.is_empty(), "{errors:?}");
    }

    fn lease(&self) -> crate::browser_presentation::LeaseId {
        let (lease, _, _) = self.owner.acquire();
        self.settle();
        lease
    }

    fn release(&self, lease: crate::browser_presentation::LeaseId) {
        self.owner
            .change(|presentation| presentation.release(lease));
        self.settle();
    }

    fn label(&self, key: TabKey) -> String {
        self.browsers.label(key).unwrap_or_default()
    }

    fn apply(&self, state: &DesktopState, command: Command) -> Result<Ack, er_protocol::ErError> {
        let panes = self.clone();
        let what = format!("{command:?}");
        on_a_thread(state, &what, move |state| {
            panes.run(|webviews| {
                let effects = Effects {
                    notify: &|_, _| {},
                    check_update: || panic!("no update check in this test"),
                    webviews,
                    pick_folder: &|| None,
                };
                apply(state, command, &effects).map(|applied| applied.ack)
            })
        })
    }
}

fn at(raw: &str) -> Url {
    crate::browser_nav::normalize_address(raw).unwrap_or_else(|e| panic!("{raw}: {e}"))
}

fn open_in_split(state: &DesktopState, panes: &Panes, key: TabKey, url: &str) {
    let opened = panes.apply(
        state,
        browser_update(key, Some(BrowserLayout::Split), Some(url)),
    );
    assert!(opened.is_ok(), "{opened:?}");
    if panes.placed {
        let presented = panes.present(state, key, Some(PANE));
        assert!(presented.is_ok(), "{presented:?}");
    }
}

#[test]
fn a_lease_parks_the_page_and_its_release_brings_back_the_same_child() {
    with_storage(|dir| {
        let state = state(dir);
        let (_, active) = two_tabs(&state, dir);
        let panes = Panes::placed();
        open_in_split(&state, &panes, active, "localhost:5173/a");
        let label = panes.label(active);
        assert_eq!(panes.children.on_screen(&label), Some(PANE));

        let outer = panes.lease();
        let inner = panes.lease();
        assert!(panes.children.shown().is_empty());
        assert_eq!(panes.children.page(&label), Some(at("localhost:5173/a")));

        panes.release(inner);
        assert!(panes.children.shown().is_empty());
        panes.release(outer);
        assert_eq!(panes.children.on_screen(&label), Some(PANE));
        assert_eq!(panes.label(active), label);
        assert_eq!(panes.children.created().len(), 1);
    });
}

#[test]
fn without_preserved_pages_a_lease_closes_the_page_and_the_release_reopens_it_under_a_new_generation(
) {
    with_storage(|dir| {
        let state = state(dir);
        let (_, active) = two_tabs(&state, dir);
        let panes = Panes::preserving(false, true);
        open_in_split(&state, &panes, active, "localhost:5173/a");
        let old = panes.browsers.entry(active);
        let moved = panes
            .children
            .load(&old.label, at("localhost:5173/a#later"));
        assert!(moved.is_ok(), "{moved:?}");

        let lease = panes.lease();
        assert_eq!(panes.children.page(&old.label), None);
        assert!(panes.children.shown().is_empty());

        panes.release(lease);
        let new = panes.browsers.entry(active);
        assert!(new.generation > old.generation, "{new:?} after {old:?}");
        assert_eq!(
            panes.children.created().last(),
            Some(&(active, new.label.clone(), at("localhost:5173/a#later")))
        );
        assert_eq!(panes.children.on_screen(&new.label), Some(PANE));
        assert_eq!(panes.children.shown(), vec![new.label]);
    });
}
#[test]
fn a_late_event_from_an_old_generation_names_no_tab() {
    with_storage(|dir| {
        let state = state(dir);
        let (_, active) = two_tabs(&state, dir);
        let panes = Panes::preserving(false, true);
        open_in_split(&state, &panes, active, "localhost:5173/a");
        let old = panes.label(active);

        let lease = panes.lease();
        panes.release(lease);
        let new = panes.label(active);

        assert_ne!(old, new);
        assert_eq!(panes.children.page(&new), Some(at("localhost:5173/a")));
        assert_eq!(panes.run(|children| children.current(&old)), None);
        assert_eq!(panes.run(|children| children.current(&new)), Some(active));
    });
}
#[test]
fn a_late_navigate_for_a_tab_switched_away_from_loads_without_showing() {
    with_storage(|dir| {
        let state = state(dir);
        let (first, second) = two_tabs(&state, dir);
        let panes = Panes::placed();
        open_in_split(&state, &panes, first, "localhost:3000/a");
        let selected = panes.apply(&state, Command::SelectTab { key: wire(first) });
        assert!(selected.is_ok(), "{selected:?}");
        let shown = panes
            .run(|children| children.open_page(&state, "localhost:3000/a", wire(first), false));
        assert!(shown.is_ok(), "{shown:?}");
        let selected = panes.apply(&state, Command::SelectTab { key: wire(second) });
        assert!(selected.is_ok(), "{selected:?}");
        open_in_split(&state, &panes, second, "localhost:5173/b");
        assert_eq!(panes.children.shown(), vec![panes.label(second)]);

        let late = panes
            .run(|children| children.open_page(&state, "localhost:3000/late", wire(first), true));
        assert!(late.is_ok(), "{late:?}");
        let ensured = panes
            .run(|children| children.open_page(&state, "localhost:3000/late", wire(first), false));
        assert!(ensured.is_ok(), "{ensured:?}");

        assert_eq!(
            panes.children.page(&panes.label(first)),
            Some(at("localhost:3000/late"))
        );
        assert_eq!(panes.children.shown(), vec![panes.label(second)]);
        let speaks = |label: &str| speaks_for_active_tab(&panes.browsers, &state, label);
        assert!(!speaks(&panes.label(first)));
        assert!(speaks(&panes.label(second)));
    });
}

#[test]
fn only_the_active_tabs_current_child_speaks_for_the_pane() {
    with_storage(|dir| {
        let state = state(dir);
        let (_, active) = two_tabs(&state, dir);
        let panes = Panes::preserving(false, true);
        open_in_split(&state, &panes, active, "localhost:5173/a");
        let old = panes.label(active);
        let lease = panes.lease();
        panes.release(lease);

        assert!(!speaks_for_active_tab(&panes.browsers, &state, &old));
        assert!(speaks_for_active_tab(
            &panes.browsers,
            &state,
            &panes.label(active)
        ));
        assert!(!speaks_for_active_tab(&panes.browsers, &state, "main"));
    });
}

#[test]
fn a_history_step_reaches_only_the_active_tabs_child() {
    with_storage(|dir| {
        let state = state(dir);
        let (first, second) = two_tabs(&state, dir);
        let panes = Panes::placed();
        let selected = panes.apply(&state, Command::SelectTab { key: wire(first) });
        assert!(selected.is_ok(), "{selected:?}");
        open_in_split(&state, &panes, first, "localhost:3000/a");
        let selected = panes.apply(&state, Command::SelectTab { key: wire(second) });
        assert!(selected.is_ok(), "{selected:?}");
        open_in_split(&state, &panes, second, "localhost:5173/b");

        let background =
            panes.run(|children| children.step_history(&state, wire(first), PageStep::Back));
        assert!(background.is_ok(), "{background:?}");
        assert!(panes.children.stepped.lock().is_ok_and(|s| s.is_empty()));

        for step in [PageStep::Back, PageStep::Forward] {
            let stepped = panes.run(|children| children.step_history(&state, wire(second), step));
            assert!(stepped.is_ok(), "{stepped:?}");
        }
        let label = panes.label(second);
        let seen = panes.children.stepped.lock().map(|s| s.clone());
        assert_eq!(
            seen.ok(),
            Some(vec![
                (label.clone(), PageStep::Back),
                (label, PageStep::Forward)
            ])
        );
    });
}

#[test]
fn a_history_step_for_a_closed_tab_is_refused() {
    with_storage(|dir| {
        let state = state(dir);
        let (_, closed) = two_tabs(&state, dir);
        send_tab_command(&state, Command::CloseTab { key: wire(closed) });
        let panes = Panes::placed();
        let refused =
            panes.run(|children| children.step_history(&state, wire(closed), PageStep::Back));
        assert_eq!(refused.map_err(|e| e.kind), Err(ErErrorKind::NotFound));
    });
}

#[test]
fn a_failed_create_after_a_switch_leaves_no_page_over_the_pane() {
    with_storage(|dir| {
        let state = state(dir);
        let (first, second) = two_tabs(&state, dir);
        let panes = Panes::placed();
        let selected = panes.apply(&state, Command::SelectTab { key: wire(first) });
        assert!(selected.is_ok(), "{selected:?}");
        open_in_split(&state, &panes, first, "localhost:3000/a");
        let selected = panes.apply(&state, Command::SelectTab { key: wire(second) });
        assert!(selected.is_ok(), "{selected:?}");
        assert_eq!(panes.children.shown(), vec![panes.label(first)]);

        if let Ok(mut fail) = panes.children.fail_create.lock() {
            *fail = true;
        }
        let failed = panes
            .run(|children| children.open_page(&state, "localhost:5173/b", wire(second), false));

        assert_eq!(failed.map_err(|e| e.kind), Err(ErErrorKind::Internal));
        assert!(panes.children.shown().is_empty());
    });
}

#[test]
fn a_navigate_to_a_bad_address_is_refused_for_a_background_tab_with_no_page() {
    with_storage(|dir| {
        let state = state(dir);
        let (background, _) = two_tabs(&state, dir);
        let panes = Panes::placed();
        for url in ["javascript:alert(1)", "ftp://x", "how do I center a div"] {
            let refused =
                panes.run(|children| children.open_page(&state, url, wire(background), true));
            assert_eq!(
                refused.map_err(|e| e.kind),
                Err(ErErrorKind::Invalid),
                "{url}"
            );
        }
        assert!(panes.children.created().is_empty());
    });
}

#[test]
fn a_tab_closed_while_its_page_opens_leaves_no_child() {
    with_storage(|dir| {
        let state = state(dir);
        let (_, active) = two_tabs(&state, dir);
        let panes = Panes::placed();
        let closing = state.clone();
        let browsers = panes.browsers.clone();
        if let Ok(mut hook) = panes.children.during_create.lock() {
            *hook = Some(Box::new(move || {
                send_tab_command(&closing, Command::CloseTab { key: wire(active) });
                browsers.remove(active);
            }));
        }

        let refused = panes
            .run(|children| children.open_page(&state, "localhost:5173/a", wire(active), false));

        assert_eq!(refused.map_err(|e| e.kind), Err(ErErrorKind::NotFound));
        let created = panes.children.created();
        assert_eq!(created.len(), 1, "{created:?}");
        assert_eq!(panes.children.page(&created[0].1), None);
        assert!(panes.children.shown().is_empty());
        assert_eq!(panes.browsers.label(active), None);
    });
}

#[test]
fn a_navigate_alone_to_the_active_tabs_hidden_pane_loads_it_without_showing_it() {
    with_storage(|dir| {
        let state = state(dir);
        let (_, active) = two_tabs(&state, dir);
        let panes = Panes::placed();
        open_in_split(&state, &panes, active, "localhost:5173/a");
        let hidden = panes.apply(
            &state,
            browser_update(active, Some(BrowserLayout::Hidden), None),
        );
        assert!(hidden.is_ok(), "{hidden:?}");
        let navigated = panes.apply(
            &state,
            browser_update(active, None, Some("localhost:3000/c")),
        );
        assert!(navigated.is_ok(), "{navigated:?}");

        let written = browser_of(&state, active);
        assert_eq!(written.url, "http://localhost:3000/c");
        assert_eq!(written.layout, crate::view_state::BrowserLayout::Hidden);
        assert_eq!(
            panes.children.page(&panes.label(active)),
            Some(at("localhost:3000/c"))
        );
        assert!(panes.children.shown().is_empty());
    });
}

#[test]
fn a_page_for_a_closed_tab_answers_not_found_and_a_forgotten_tab_closes_its_child() {
    with_storage(|dir| {
        let state = state(dir);
        let (closed, open) = two_tabs(&state, dir);
        let panes = Panes::placed();
        open_in_split(&state, &panes, open, "localhost:5173/a");
        let label = panes.label(open);
        panes.state.set_tab_annotate_mode(open, true);
        send_tab_command(&state, Command::CloseTab { key: wire(closed) });

        let refused = panes
            .run(|children| children.open_page(&state, "localhost:5173/x", wire(closed), true));
        assert_eq!(refused.map_err(|e| e.kind), Err(ErErrorKind::NotFound));
        assert_eq!(panes.browsers.label(closed), None);

        panes.run(|children| children.forget(open));
        assert_eq!(panes.children.page(&label), None);
        assert_eq!(panes.browsers.keys(), Vec::new());
        assert!(!panes.state.tab_annotate_mode(open));
    });
}

#[test]
fn showing_a_tabs_existing_page_announces_its_current_url_and_a_new_page_does_not() {
    with_storage(|dir| {
        let state = state(dir);
        let (first, second) = two_tabs(&state, dir);
        let panes = Panes::placed();
        let selected = panes.apply(&state, Command::SelectTab { key: wire(first) });
        assert!(selected.is_ok(), "{selected:?}");
        open_in_split(&state, &panes, first, "localhost:3000/a");
        assert!(panes.children.announced().is_empty());

        let label = panes.label(first);
        let redirected = panes.children.load(&label, at("localhost:3000/after"));
        assert!(redirected.is_ok(), "{redirected:?}");
        let selected = panes.apply(&state, Command::SelectTab { key: wire(second) });
        assert!(selected.is_ok(), "{selected:?}");
        let selected = panes.apply(&state, Command::SelectTab { key: wire(first) });
        assert!(selected.is_ok(), "{selected:?}");
        let shown = panes
            .run(|children| children.open_page(&state, "localhost:3000/a", wire(first), false));
        assert!(shown.is_ok(), "{shown:?}");

        assert_eq!(
            panes.children.announced(),
            vec![(label.clone(), Some(at("localhost:3000/after")))]
        );
        assert_eq!(panes.children.shown(), vec![label]);
    });
}

const CREATED: PaneBounds = PaneBounds {
    x: 0.0,
    y: 0.0,
    width: 800.0,
    height: 600.0,
};

const PANE: PaneBounds = PaneBounds {
    x: 240.0,
    y: 36.0,
    width: 900.0,
    height: 700.0,
};

fn chrome_update(tab: TabKey, annotate: Option<bool>, tooltips: Option<bool>) -> Command {
    Command::UpdateTabBrowser {
        tab: wire(tab),
        layout: None,
        url: None,
        navigate: false,
        annotate,
        tooltips,
        split_ratio: None,
    }
}

#[test]
fn turning_annotate_on_or_off_keeps_the_page_where_the_pane_is() {
    with_storage(|dir| {
        let state = state(dir);
        let (_, active) = two_tabs(&state, dir);
        let panes = Panes::default();
        open_in_split(&state, &panes, active, "localhost:5173/a");
        let placed = panes.present(&state, active, Some(PANE));
        assert!(placed.is_ok(), "{placed:?}");
        let label = panes.label(active);
        assert_eq!(panes.children.on_screen(&label), Some(PANE));

        for update in [
            chrome_update(active, Some(true), None),
            chrome_update(active, None, Some(true)),
            chrome_update(active, Some(false), None),
        ] {
            let what = format!("{update:?}");
            let applied = panes.apply(&state, update);
            assert!(applied.is_ok(), "{applied:?}");
            assert_eq!(panes.children.on_screen(&label), Some(PANE), "{what}");
        }
        assert!(!panes.state.tab_annotate_mode(active));
    });
}

#[test]
fn a_child_shown_again_returns_to_the_pane() {
    with_storage(|dir| {
        let state = state(dir);
        let (_, active) = two_tabs(&state, dir);
        let panes = Panes::placed();
        open_in_split(&state, &panes, active, "localhost:5173/a");
        let label = panes.label(active);

        let lease = panes.lease();
        panes.release(lease);
        assert_eq!(panes.children.on_screen(&label), Some(PANE));

        let hidden = panes.present(&state, active, None);
        assert!(hidden.is_ok(), "{hidden:?}");
        assert_eq!(panes.children.on_screen(&label), None);
        let shown = panes.apply(
            &state,
            browser_update(active, Some(BrowserLayout::Fullscreen), None),
        );
        assert!(shown.is_ok(), "{shown:?}");
        let presented = panes.present(&state, active, Some(PANE));
        assert!(presented.is_ok(), "{presented:?}");
        assert_eq!(panes.children.on_screen(&label), Some(PANE));
        assert_eq!(panes.label(active), label);
    });
}
#[test]
fn a_page_opened_before_the_pane_reports_its_bounds_stays_off_the_main_ui() {
    with_storage(|dir| {
        let state = state(dir);
        let (_, active) = two_tabs(&state, dir);
        let panes = Panes::default();
        open_in_split(&state, &panes, active, "localhost:5173/a");
        let label = panes.label(active);
        assert_eq!(panes.children.page(&label), Some(at("localhost:5173/a")));
        assert_eq!(panes.children.on_screen(&label), None);

        let placed = panes.present(&state, active, Some(PANE));
        assert!(placed.is_ok(), "{placed:?}");
        assert_eq!(panes.children.on_screen(&label), Some(PANE));
    });
}

#[test]
fn the_pane_bounds_place_only_the_active_tabs_page() {
    with_storage(|dir| {
        let state = state(dir);
        let (first, second) = two_tabs(&state, dir);
        let panes = Panes::placed();
        let selected = panes.apply(&state, Command::SelectTab { key: wire(first) });
        assert!(selected.is_ok(), "{selected:?}");
        open_in_split(&state, &panes, first, "localhost:3000/a");
        let selected = panes.apply(&state, Command::SelectTab { key: wire(second) });
        assert!(selected.is_ok(), "{selected:?}");
        let moved = PaneBounds {
            width: 600.0,
            ..PANE
        };

        let placed = panes.present(&state, first, Some(moved));
        assert!(placed.is_ok(), "{placed:?}");
        assert_eq!(panes.children.on_screen(&panes.label(first)), None);
    });
}

#[test]
fn a_backend_reveal_never_brings_back_a_page_the_pane_hid() {
    with_storage(|dir| {
        let state = state(dir);
        let (_, active) = two_tabs(&state, dir);
        let panes = Panes::placed();
        open_in_split(&state, &panes, active, "localhost:5173/a");
        let label = panes.label(active);
        assert_eq!(panes.children.on_screen(&label), Some(PANE));

        let hidden = panes.present(&state, active, None);
        assert!(hidden.is_ok(), "{hidden:?}");
        let toggled = panes.apply(&state, chrome_update(active, Some(true), None));
        assert!(toggled.is_ok(), "{toggled:?}");
        assert_eq!(panes.children.on_screen(&label), None);
    });
}

fn view_ack(state: &DesktopState, tab: TabKey) -> Vec<ResourceChanged> {
    let fetched = crate::resources::fetch(state, ResourceKey::View { tab: wire(tab) })
        .unwrap_or_else(|e| panic!("view fetch: {e:?}"));
    vec![ResourceChanged {
        key: ResourceKey::View { tab: wire(tab) },
        version: fetched.version,
    }]
}

#[test]
fn each_page_step_reaches_the_tab_it_names() {
    with_storage(|dir| {
        let state = state(dir);
        let (first, active) = two_tabs(&state, dir);
        let webviews = Arc::new(Webviews::default());
        let commands = [
            (Command::BrowserBack { tab: wire(active) }, "back"),
            (Command::BrowserForward { tab: wire(first) }, "forward"),
            (Command::BrowserStop { tab: wire(active) }, "stop"),
            (Command::BrowserReload { tab: wire(first) }, "reload"),
        ];
        let mut expected = Vec::new();
        for (command, step) in commands {
            let tab = match command {
                Command::BrowserBack { .. } | Command::BrowserStop { .. } => active,
                _ => first,
            };
            let ack =
                apply_with(&state, &webviews, command).unwrap_or_else(|e| panic!("{step}: {e:?}"));
            assert_eq!(ack.changed, view_ack(&state, tab), "{step}");
            expected.push((step, tab));
        }
        assert_eq!(steps(&webviews), expected);
    });
}

#[test]
fn a_page_step_for_a_closed_tab_is_refused() {
    with_storage(|dir| {
        let state = state(dir);
        let (_, closed) = two_tabs(&state, dir);
        send_tab_command(&state, Command::CloseTab { key: wire(closed) });
        let webviews = Arc::new(Webviews::default());
        let refused = apply_with(
            &state,
            &webviews,
            Command::BrowserBack { tab: wire(closed) },
        );
        assert_eq!(refused.map_err(|e| e.kind), Err(ErErrorKind::NotFound));
        assert!(steps(&webviews).is_empty());
    });
}

#[test]
fn browser_navigate_goes_to_a_new_address_and_reloads_the_committed_one() {
    with_storage(|dir| {
        let state = state(dir);
        let (_, active) = two_tabs(&state, dir);
        let webviews = Arc::new(Webviews::default());
        let navigate = |input: &str| Command::BrowserNavigate {
            tab: wire(active),
            input: input.into(),
        };

        let ack = apply_with(&state, &webviews, navigate("localhost:5173/x"));
        let ack = ack.unwrap_or_else(|e| panic!("navigate: {e:?}"));
        assert_eq!(ack.changed, view_ack(&state, active));
        assert_eq!(browser_of(&state, active).url, "http://localhost:5173/x");
        assert_eq!(steps(&webviews), vec![("navigate", active)]);

        if let Ok(mut view) = state.view.lock() {
            let url = "http://localhost:5173/x".to_string();
            view.apply_nav(active, 1, crate::browser_nav::NavEvent::Committed { url });
        }
        let reloaded = apply_with(&state, &webviews, navigate("http://LOCALHOST:5173/x"));
        assert!(reloaded.is_ok(), "{reloaded:?}");
        let moved = apply_with(&state, &webviews, navigate("localhost:3000/x"));
        assert!(moved.is_ok(), "{moved:?}");
        assert_eq!(browser_of(&state, active).url, "http://localhost:3000/x");
        assert_eq!(
            steps(&webviews),
            vec![
                ("navigate", active),
                ("reload", active),
                ("navigate", active)
            ]
        );

        for bad in ["javascript:alert(1)", "ftp://x", "how do I center a div"] {
            let refused = apply_with(&state, &webviews, navigate(bad));
            assert_eq!(
                refused.map_err(|e| e.kind),
                Err(ErErrorKind::Invalid),
                "{bad}"
            );
        }
        assert_eq!(browser_of(&state, active).url, "http://localhost:3000/x");
    });
}

#[test]
fn the_view_carries_the_tabs_navigation_state() {
    with_storage(|dir| {
        let state = state(dir);
        let (first, active) = two_tabs(&state, dir);
        let before = view_ack(&state, active);
        if let Ok(mut view) = state.view.lock() {
            for event in [
                crate::browser_nav::NavEvent::Requested {
                    url: "http://localhost:5173/redirect/chain".into(),
                },
                crate::browser_nav::NavEvent::CanGoBack { can: true },
            ] {
                view.apply_nav(active, 4, event);
            }
        }
        let after = view_ack(&state, active);
        assert!(after[0].version.0 > before[0].version.0);
        let nav = |tab| match crate::resources::fetch(&state, ResourceKey::View { tab: wire(tab) })
        {
            Ok(fetched) => match fetched.value {
                Resource::View(view) => view.browser.nav,
                other => panic!("not a view: {other:?}"),
            },
            Err(e) => panic!("view fetch: {e:?}"),
        };
        let shown = nav(active);
        assert_eq!(shown.generation, 4);
        assert!(shown.loading && shown.can_go_back);
        assert_eq!(
            shown.requested_url.as_deref(),
            Some("http://localhost:5173/redirect/chain")
        );
        assert_eq!(shown.committed_url, None);
        assert_eq!(nav(first), er_protocol::BrowserNav::default());
    });
}

#[test]
fn a_reload_with_no_page_shown_opens_the_saved_page() {
    with_storage(|dir| {
        let state = state(dir);
        let (_, active) = two_tabs(&state, dir);
        let panes = Panes::placed();
        let quiet = panes.apply(&state, Command::BrowserReload { tab: wire(active) });
        assert!(quiet.is_ok(), "{quiet:?}");
        assert!(
            panes.children.created().is_empty(),
            "no saved page, nothing to open"
        );

        open_in_split(&state, &panes, active, "localhost:5173/a");
        let label = panes.label(active);
        panes.run(|children| children.forget(active));
        let reopened = panes.apply(&state, Command::BrowserReload { tab: wire(active) });
        assert!(reopened.is_ok(), "{reopened:?}");
        let created = panes.children.created();
        assert_eq!(created.len(), 2, "{created:?}");
        assert_ne!(panes.label(active), label);
        assert_eq!(created[1].2, at("localhost:5173/a"));

        let stopped = panes.apply(&state, Command::BrowserStop { tab: wire(active) });
        assert!(stopped.is_ok(), "{stopped:?}");
        let seen = panes
            .children
            .stepped
            .lock()
            .map(|s| s.clone())
            .unwrap_or_default();
        assert_eq!(seen, vec![(panes.label(active), PageStep::Stop)]);
    });
}

#[test]
fn a_page_on_a_hidden_layout_is_never_presented() {
    with_storage(|dir| {
        let state = state(dir);
        let (_, active) = two_tabs(&state, dir);
        let panes = Panes::placed();
        open_in_split(&state, &panes, active, "localhost:5173/a");
        let label = panes.label(active);
        let hidden = panes.apply(
            &state,
            browser_update(active, Some(BrowserLayout::Hidden), None),
        );
        assert!(hidden.is_ok(), "{hidden:?}");
        assert_eq!(panes.children.on_screen(&label), None);
        let presented = panes.present(&state, active, Some(PANE));
        assert!(presented.is_ok(), "{presented:?}");
        assert_eq!(panes.children.on_screen(&label), None);
    });
}

#[test]
fn closing_a_tabs_browser_twice_is_a_no_op() {
    with_storage(|dir| {
        let state = state(dir);
        let (_, active) = two_tabs(&state, dir);
        let panes = Panes::placed();
        open_in_split(&state, &panes, active, "localhost:5173/a");
        let label = panes.label(active);
        panes.run(|children| children.forget(active));
        panes.run(|children| children.forget(active));
        assert_eq!(panes.children.page(&label), None);
        assert!(panes.children.shown().is_empty());
        assert_eq!(panes.browsers.label(active), None);
    });
}

#[test]
fn a_page_created_while_a_modal_holds_a_lease_stays_off_the_modal() {
    with_storage(|dir| {
        let state = state(dir);
        let (_, active) = two_tabs(&state, dir);
        let panes = Panes::placed();
        let lease = panes.lease();
        open_in_split(&state, &panes, active, "localhost:5173/a");
        let label = panes.label(active);
        assert_eq!(panes.children.page(&label), Some(at("localhost:5173/a")));
        assert!(panes.children.shown().is_empty());

        panes.release(lease);
        assert_eq!(panes.children.on_screen(&label), Some(PANE));
    });
}

#[test]
fn a_page_that_never_committed_reopens_at_the_tabs_saved_url() {
    use crate::browser_presentation::Surfaces;
    with_storage(|dir| {
        let state = state(dir);
        let (_, active) = two_tabs(&state, dir);
        let panes = Panes::placed();
        open_in_split(&state, &panes, active, "localhost:5173/a");
        let old = panes.label(active);
        panes.children.close(&old);

        let surfaces = ChildSurfaces {
            children: &*panes.children,
            browsers: &panes.browsers,
            state: &panes.state,
            view: Some(&state.view),
        };
        let reopened = surfaces.recreate(active, &old, PANE);
        let Ok(new) = reopened else {
            panic!("{reopened:?}");
        };
        assert_ne!(new, old);
        assert_eq!(panes.children.page(&new), Some(at("localhost:5173/a")));
        assert_eq!(panes.children.on_screen(&new), Some(PANE));

        let blind = ChildSurfaces {
            view: None,
            ..surfaces
        };
        panes.children.close(&new);
        assert!(blind.recreate(active, &new, PANE).is_err());
    });
}
