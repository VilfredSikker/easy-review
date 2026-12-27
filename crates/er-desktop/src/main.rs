#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(target_os = "macos")]
use er_desktop::browser_native;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use tauri::menu::{MenuBuilder, MenuItemBuilder, PredefinedMenuItem, Submenu};
use tauri::Manager;

use er_desktop::app_shortcuts::{self, AppShortcut};
use er_desktop::browser_registry::BrowserRegistry;
use er_desktop::browser_webview::BrowserWebviewState;
#[cfg(test)]
use er_desktop::comment_tick::comment_sync_recently_synced;
use er_desktop::tab_menu::{self, TabMenuAction};
use er_desktop::watcher::{
    run_active_branch_watcher, spawn_base_probe, WatchStatusRecord, WatchStatusState,
};
use er_desktop::{
    browser_webview, dev_log, main_webview_policy, native_notify, profile_log, tabs, terminal,
    window_placement,
};
use er_service::app_records::app_owner::StatusFetched;
use er_service::app_records::sidebar::{PrInfo, ProjectMeta};
use er_service::app_records::{gh_status_cache, inbox, pr_cache, projects};

#[cfg_attr(
    not(target_os = "macos"),
    expect(
        unused_variables,
        reason = "`app` is only used inside the #[cfg(target_os = \"macos\")] block below"
    )
)]
fn reveal_main_window(
    window: &tauri::Window,
    app: &tauri::AppHandle,
    reason: &str,
) -> tauri::Result<()> {
    // Pre-show clamp: best-effort, avoids a visible flash at a stale position.
    if let Err(e) = window_placement::ensure_window_visible(window) {
        log::warn!("window placement failed during {reason}, recentering: {e}");
        if let Err(center_err) = window.center() {
            log::warn!("window recenter failed during {reason}: {center_err}");
        }
    }
    if let Ok(p) = window.outer_position() {
        log::info!(
            "window placement {reason}: pre-show position ({}, {})",
            p.x,
            p.y
        );
    }

    window.show()?;

    // Post-show clamp: a hidden macOS NSWindow can report a stale position, so
    // the pre-show pass may no-op and `show()` then reveals the window at the
    // restored (possibly off-screen) coordinates. Re-running after show reads
    // the real position and reliably pulls it back onto a monitor.
    if let Err(e) = window_placement::ensure_window_visible(window) {
        log::warn!("post-show window placement failed during {reason}, recentering: {e}");
        if let Err(center_err) = window.center() {
            log::warn!("post-show window recenter failed during {reason}: {center_err}");
        }
    }
    if let Ok(p) = window.outer_position() {
        log::info!(
            "window placement {reason}: post-show position ({}, {})",
            p.x,
            p.y
        );
    }

    if let Err(e) = window.unminimize() {
        log::warn!("window unminimize failed during {reason}: {e}");
    }
    if let Err(e) = window.set_focus() {
        log::warn!("window focus failed during {reason}: {e}");
    }
    #[cfg(target_os = "macos")]
    {
        if let Err(e) = app.show() {
            log::warn!("app show failed during {reason}: {e}");
        }
    }

    Ok(())
}

// Only reachable from the macOS `Reopen` run event.
#[cfg(target_os = "macos")]
fn reveal_main_window_from_handle(app: &tauri::AppHandle, reason: &str) {
    match app.get_window("main") {
        Some(window) => {
            if let Err(e) = reveal_main_window(&window, app, reason) {
                log::warn!("main window reveal failed during {reason}: {e}");
            }
        }
        None => log::warn!("main window missing during {reason}"),
    }
}

// ADR 0125
fn install_app_menu(app: &tauri::AppHandle) -> tauri::Result<()> {
    let pkg = app.package_info();
    let app_name = pkg.name.clone();

    // Select All with the native accelerator. Wired in `on_menu_event` below.
    let select_all = MenuItemBuilder::with_id("er.select_all", "Select All")
        .accelerator("CmdOrCtrl+A")
        .build(app)?;

    let edit_menu = Submenu::with_items(
        app,
        "Edit",
        true,
        &[
            &PredefinedMenuItem::undo(app, None)?,
            &PredefinedMenuItem::redo(app, None)?,
            &PredefinedMenuItem::separator(app)?,
            &PredefinedMenuItem::cut(app, None)?,
            &PredefinedMenuItem::copy(app, None)?,
            &PredefinedMenuItem::paste(app, None)?,
            &select_all,
        ],
    )?;

    let window_menu = Submenu::with_items(
        app,
        "Window",
        true,
        &[
            &PredefinedMenuItem::minimize(app, None)?,
            &PredefinedMenuItem::maximize(app, None)?,
            &PredefinedMenuItem::separator(app)?,
            &tab_menu::menu_item(app, TabMenuAction::NextTab)?,
            &tab_menu::menu_item(app, TabMenuAction::PreviousTab)?,
            &PredefinedMenuItem::separator(app)?,
            &tab_menu::menu_item(app, TabMenuAction::CloseTab)?,
            &tab_menu::menu_item(app, TabMenuAction::CloseWindow)?,
        ],
    )?;

    let mut builder = MenuBuilder::new(app);

    #[cfg(target_os = "macos")]
    {
        let app_submenu = Submenu::with_items(
            app,
            app_name,
            true,
            &[
                &PredefinedMenuItem::about(app, None, None)?,
                &PredefinedMenuItem::separator(app)?,
                &PredefinedMenuItem::services(app, None)?,
                &PredefinedMenuItem::separator(app)?,
                &PredefinedMenuItem::hide(app, None)?,
                &PredefinedMenuItem::hide_others(app, None)?,
                &PredefinedMenuItem::show_all(app, None)?,
                &PredefinedMenuItem::separator(app)?,
                &PredefinedMenuItem::quit(app, None)?,
            ],
        )?;
        builder = builder.item(&app_submenu);
    }

    #[cfg(target_os = "windows")]
    {
        let file_submenu =
            Submenu::with_items(app, "File", true, &[&PredefinedMenuItem::quit(app, None)?])?;
        builder = builder.item(&file_submenu);
    }

    builder = builder.item(&edit_menu);

    let view_menu = Submenu::with_items(
        app,
        "View",
        true,
        &[
            &app_shortcuts::menu_item(app, AppShortcut::BrowserCycle)?,
            &app_shortcuts::menu_item(app, AppShortcut::BrowserFullscreen)?,
            &app_shortcuts::menu_item(app, AppShortcut::ExportReview)?,
        ],
    )?;
    #[cfg(target_os = "macos")]
    {
        view_menu.append(&PredefinedMenuItem::separator(app)?)?;
        view_menu.append(&PredefinedMenuItem::fullscreen(app, None)?)?;
    }
    builder = builder.item(&view_menu);

    let menu = builder.item(&window_menu).build()?;
    app.set_menu(menu)?;

    let _ = app_name;
    app.on_menu_event(|app_handle, event| {
        let id = event.id().as_ref();
        if id == "er.select_all" {
            er_desktop::select_all::select_all(app_handle);
        } else if !tab_menu::handle_menu_event(app_handle, id)
            && !app_shortcuts::handle_menu_event(app_handle, id)
        {
            er_desktop::browser_menu::relay_menu_event(app_handle, id);
        }
    });

    Ok(())
}

/// Geometry the `window-state` plugin *saves*. MAXIMIZED is kept so the plugin
/// detects the maximized state and preserves the last *windowed* size+position
/// (it skips overwriting them while maximized) instead of persisting the zoomed
/// dimensions as if they were the windowed size.
fn window_state_save_flags() -> tauri_plugin_window_state::StateFlags {
    use tauri_plugin_window_state::StateFlags;
    StateFlags::SIZE
        | StateFlags::POSITION
        | StateFlags::MAXIMIZED
        | StateFlags::FULLSCREEN
        | StateFlags::DECORATIONS
}

/// Geometry we *restore* on launch. MAXIMIZED is dropped so the window always
/// reopens as a normal resizable window at its last windowed size+position,
/// never auto-zoomed to fill the screen.
fn window_state_restore_flags() -> tauri_plugin_window_state::StateFlags {
    use tauri_plugin_window_state::StateFlags;
    StateFlags::SIZE | StateFlags::POSITION | StateFlags::FULLSCREEN | StateFlags::DECORATIONS
}

fn window_state(window: &tauri::Window, focused: bool) -> er_desktop::cadence::Window {
    er_desktop::cadence::derive(
        focused,
        window.is_minimized().unwrap_or(false),
        window.is_visible().unwrap_or(true),
    )
}

/// Whether the pr-head-probe loop should SKIP the `gh` subprocess this tick: it
/// already probed this PR less than `ttl` ago (the throttle), regardless of
/// whether the OID changed. Pure so the throttle is unit-testable.
fn probe_recently_done(
    last_probe: Option<&std::time::Instant>,
    now: std::time::Instant,
    ttl: std::time::Duration,
) -> bool {
    last_probe.is_some_and(|last_at| now.saturating_duration_since(*last_at) < ttl)
}

fn main() {
    er_service::front_end::init_cli_path();
    dev_log::init();

    let ports = er_service::front_end::Ports::cli();
    let cwd_repo_root = ports.git.repo_root_cwd().ok();

    // With no saved tab, or every saved tab broken, the restore opens a
    // Working tab here, and the launch root falls back to it for a remote PR.
    let restore_root: Option<String> = cwd_repo_root
        .clone()
        .or_else(|| startup_root_from_projects(&projects::load()));

    let pr_cache: Arc<Mutex<HashMap<String, Vec<PrInfo>>>> = Arc::new(Mutex::new(HashMap::new()));
    let pr_cache_fetched_at: Arc<Mutex<HashMap<String, u64>>> =
        Arc::new(Mutex::new(HashMap::new()));
    let meta_cache: Arc<Mutex<HashMap<String, ProjectMeta>>> = Arc::new(Mutex::new(HashMap::new()));
    let gh_user: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
    let app_owner = Arc::new(er_service::app_records::AppOwner::new(
        meta_cache,
        Arc::clone(&pr_cache),
        Arc::clone(&pr_cache_fetched_at),
        Arc::clone(&gh_user),
        inbox::load_inbox_state(),
    ));
    let persisted_statuses =
        gh_status_cache::load_persisted_gh_status_cache().unwrap_or_else(|e| {
            dev_log::startup_record(
                log::Level::Warn,
                format!("failed to load persisted GitHub status cache: {e}"),
            );
            None
        });
    app_owner.restore_statuses(persisted_statuses.unwrap_or_default());
    let arch_queue = er_service::arch::ArchQueue::for_app();
    app_owner.set_map_queue(move |moved| arch_queue.queue(moved));
    let watch_status: WatchStatusState = Arc::new(Mutex::new(WatchStatusRecord::default()));
    let tauri_app_handle: Arc<Mutex<Option<tauri::AppHandle>>> = Arc::new(Mutex::new(None));

    // Resolve the gh user login once at launch in a background thread.
    // Don't block startup; if it fails, leave as None.
    {
        let gh_user_bg = Arc::clone(&gh_user);
        let github = Arc::clone(&ports.github);
        std::thread::spawn(move || {
            let Ok(Some(login)) = github.current_login() else {
                return;
            };
            if login.is_empty() {
                return;
            }
            if let Ok(mut g) = gh_user_bg.lock() {
                *g = Some(login);
            }
        });
    }

    let view_arc: er_desktop::view_state::ViewStateHandle = Arc::default();
    let terminals = terminal::Terminals::default();
    let terminals_for_exit = Arc::clone(&terminals);
    let desktop_revision: Arc<std::sync::atomic::AtomicU64> =
        Arc::new(std::sync::atomic::AtomicU64::new(0));
    // The resource relay's wakes; the relay starts with the window.
    let (resource_wake, resource_wakes) = std::sync::mpsc::channel();
    let session = er_desktop::state::SessionClock::default();
    session.wake_with(resource_wake.clone());
    // One task host for the desktop's runs and the actors' flows, so a flow
    // sees the tasks writing into its bucket.
    let tasks = {
        let clock = session.clock();
        er_service::TaskHost::new(move |_| clock.bump())
    };
    let deps = er_service::WorkspaceDeps::new(ports.clone()).with_tasks(tasks);
    let service = Arc::new(er_desktop::service::host(
        deps,
        er_service::front_end::config::managed_config_path(),
        &app_owner,
        {
            // The revision watcher wakes the tick for this bump.
            let desktop_revision = Arc::clone(&desktop_revision);
            move |_| {
                profile_log::bump_desktop_revision(&desktop_revision, "service_view");
            }
        },
        Some(resource_wake.clone()),
    ));
    app_owner.set_wake(resource_wake);
    app_owner.set_change_hook(profile_log::profile_log);
    app_owner.set_notifier(native_notify::native_notifier(Arc::clone(
        &tauri_app_handle,
    )));
    // The registry loads the saved tabs and issues every tab key.
    tabs::restore(
        &view_arc,
        service.registry(),
        &ports,
        restore_root.as_deref(),
    );
    tabs::follow_service(&service, Arc::clone(&view_arc));
    let browsers = BrowserRegistry::default();
    tabs::follow_browsers(
        &service,
        browsers.clone(),
        browser_webview::child_closer(Arc::clone(&tauri_app_handle)),
    );
    tabs::follow_terminals(&service, Arc::clone(&terminals));
    let launch_root =
        er_desktop::app_owner::startup::launch_root(service.registry(), restore_root.as_deref());
    // Each listed tab's flow bucket, resolved from its descriptor: no tab has
    // loaded yet.
    er_desktop::flow_service::reconcile_on_load(&service.registry().tabs_view(), &ports, &service);
    let desktop = er_desktop::state::DesktopState {
        ports: ports.clone(),
        service: Arc::clone(&service),
        view: Arc::clone(&view_arc),
        app_owner: Arc::clone(&app_owner),
        terminals: Arc::clone(&terminals),
        pending_ai_replies: {
            let clock = session.clock();
            er_service::card_asks::AiReplyJobs::new(move || clock.bump())
        },
        desktop_revision: Arc::clone(&desktop_revision),
        watch_status: Arc::clone(&watch_status),
        tauri_app_handle: Arc::clone(&tauri_app_handle),
        auto_triage_in_flight: Arc::new(Mutex::new(std::collections::HashSet::new())),
        line_commits_cache: Arc::default(),
        log_cache: Default::default(),
        repo_findings: Default::default(),
        knowledge_freshness: Arc::default(),
        arch: Arc::new(er_service::arch::resource::ArchResources::for_app()),
        session: session.clone(),
        live_jobs: Default::default(),
        live_tabs: Default::default(),
        pending_reviews: Default::default(),
    };
    let state = desktop.clone();
    er_desktop::resources::notice::tell_rate_limits(&state);
    er_desktop::app_owner::startup::read_inbox_prefs_from_settings(&desktop);
    er_desktop::app_owner::startup::register_open_projects(&state);

    match pr_cache::load_persisted_pr_cache() {
        Ok(Some(restored)) => {
            app_owner.restore_prs(restored);
            profile_log::bump_desktop_revision(&desktop_revision, "pr_cache_restore");
        }
        Ok(None) => {}
        Err(e) => {
            dev_log::startup_record(
                log::Level::Warn,
                format!("failed to load persisted PR cache: {e}"),
            );
        }
    }

    // Prune both persisted caches to each project's `saved ∪ top-10 recent` PRs
    // so the on-disk files stay small across launches. Skip entirely when no
    // projects are known: an empty keep-set would wipe otherwise-valid caches
    // (e.g. a missing/corrupt projects.json), and the in-memory caps
    // (the registry's PR-open cap; gh_status is memory-only at runtime) already
    // bound in-session growth. The two caches live in different key spaces, so
    // each is pruned against its own derived keep-set.
    {
        let projects_file = projects::load();
        if !projects_file.projects.is_empty() {
            use std::collections::HashSet;
            const KEEP_RECENT: usize = 10;
            let mut pr_open_keep: HashSet<(String, u64)> = HashSet::new();
            let mut gh_status_keep: HashSet<(String, String, u64)> = HashSet::new();
            for proj in &projects_file.projects {
                // gh_status keep-set holds lowercased (owner, repo). Cache keys
                // preserve the opening URL's casing (`tab.remote_repo`), so
                // `prune_gh_status_cache` folds case before comparing — the
                // keep-set must be lowercase, which `normalize_remote_slug` gives.
                let owner_repo = proj
                    .remote
                    .as_deref()
                    .map(projects::normalize_remote_slug)
                    .and_then(|slug| {
                        slug.split_once('/')
                            .map(|(o, r)| (o.to_string(), r.to_string()))
                    });
                let kept_numbers = proj
                    .saved_prs
                    .iter()
                    .map(|e| e.number)
                    .chain(proj.recent_prs.iter().take(KEEP_RECENT).map(|e| e.number));
                for number in kept_numbers {
                    pr_open_keep.insert((proj.id.clone(), number));
                    if let Some((owner, repo)) = owner_repo.as_ref() {
                        gh_status_keep.insert((owner.clone(), repo.clone(), number));
                    }
                }
            }
            // The app registry owns the PR-open cache file and prunes it.
            let prune = er_service::AppCommand::PrunePrOpenCache { keep: pr_open_keep };
            // A prune always acknowledges, so there is no reply to read.
            let _ = state.service.registry().send(prune);
            app_owner.prune_statuses(&gh_status_keep);
        }
    }

    // Background base-branch staleness probe on a 60s cadence. The ONLY new
    // network cost for branch ("Local Diff") freshness. It reads its target
    // from the registry, runs `git ls-remote origin <base>` with no lock held
    // (ANY failure no-ops), and posts origin's tip to the tab's actor
    // (`spawn_base_probe`).
    spawn_base_probe(
        Arc::clone(&service),
        Arc::clone(&ports.git),
        Arc::clone(&pr_cache),
    );

    // ADR 0127
    {
        let probe_state = state.clone();
        let probe_rev = Arc::clone(&desktop_revision);
        let probe_github = ports.github.background();
        std::thread::spawn(move || {
            let signals = er_desktop::cadence::shared();
            let mut regains = signals.regains();
            let mut probe_throttle: HashMap<(String, u64), std::time::Instant> = HashMap::new();
            let mut pace = er_desktop::cadence::Pace::new(std::time::Duration::from_secs(30));
            loop {
                signals.sleep_paced(&mut regains, &mut pace);
                let Some(cadence) = signals.current() else {
                    continue;
                };
                pace.follow(cadence.head_probe);

                let Some((slug, pr_number)) =
                    er_desktop::app_owner::startup::pr_head_probe_target(&probe_state)
                else {
                    continue;
                };

                if probe_recently_done(
                    probe_throttle.get(&(slug.clone(), pr_number)),
                    std::time::Instant::now(),
                    cadence.head_probe,
                ) {
                    continue;
                }

                let Some((owner, repo)) = slug.split_once('/') else {
                    continue;
                };
                let oid = probe_github
                    .pr_head_oid_remote(owner, repo, pr_number)
                    .ok()
                    .filter(|oid| !oid.is_empty());
                let Some(oid) = oid else {
                    pace.failed();
                    continue;
                };
                pace.succeeded();

                let changed = probe_state
                    .app_owner
                    .patch_pr_head_oid(&slug, pr_number, &oid);

                probe_throttle.insert((slug.clone(), pr_number), std::time::Instant::now());

                if changed {
                    profile_log::bump_desktop_revision(&probe_rev, "pr_head_probe");
                }
            }
        });
    }

    {
        let loop_state = state.clone();
        let fetches = Arc::clone(&app_owner);
        let status_github = ports.github.background();
        let mut pace = er_desktop::cadence::Pace::new(std::time::Duration::from_secs(30));
        std::thread::spawn(move || {
            let signals = er_desktop::cadence::shared();
            let mut regains = signals.regains();
            loop {
                signals.sleep_paced(&mut regains, &mut pace);
                let Some(cadence) = signals.current() else {
                    continue;
                };
                pace.follow(cadence.status);

                let key = er_desktop::status_loop::pick(&loop_state);
                let key = key.filter(|(owner, repo, number)| {
                    let last_updated = fetches
                        .status(&(owner.clone(), repo.clone(), *number))
                        .and_then(|snap| snap.last_updated);
                    !gh_status_cache::status_is_fresh(
                        last_updated.as_deref(),
                        er_service::clock::now_epoch_secs(),
                        cadence.status.as_secs(),
                    )
                });
                let Some(key) = key else {
                    continue;
                };
                let Some(_fetch) = fetches.begin_status_fetch(&key) else {
                    continue;
                };
                let (owner, repo, number) = &key;
                match fetches.fetch_and_store_github_status(&*status_github, owner, repo, *number) {
                    StatusFetched::Failed => pace.failed(),
                    StatusFetched::Stored | StatusFetched::Superseded => pace.succeeded(),
                }
            }
        });
    }

    er_desktop::comment_tick::spawn(state.clone());
    er_desktop::direct::github_usage::spawn_minute_summary();

    // Spawn background GitHub comment sync. Three-phase design so network I/O
    // never holds the app mutex:
    //   Phase 1 (brief lock) — snapshot identity + files from active tab.
    //   Phase 2 (no lock)   — fetch comments, review threads, PR overview.
    //   Phase 3 (brief lock) — apply results to the correct tab.

    // Spawn the desktop active-branch watcher. Follows the currently active
    // tab's local-branch checkout (project root or linked worktree) and
    // refreshes the diff when tracked files in that checkout change.
    std::thread::spawn({
        let watcher_status = Arc::clone(&watch_status);
        let watcher_session = session.clone();
        let watcher_desktop_rev = Arc::clone(&desktop_revision);
        let watcher_service = Arc::clone(&service);
        let watcher_git = Arc::clone(&ports.git);
        move || {
            run_active_branch_watcher(
                watcher_status,
                watcher_session,
                watcher_desktop_rev,
                watcher_service,
                watcher_git,
            );
        }
    });

    let bg_fetched_at = Arc::clone(&pr_cache_fetched_at);
    let bg_owner = Arc::clone(&app_owner);
    let bg_desktop_rev = Arc::clone(&desktop_revision);
    let bg_handle = Arc::clone(&tauri_app_handle);
    let bg_state = state.clone();
    let bg_github = ports.github.background();
    std::thread::spawn(move || {
        // Inbox native notifications need `tauri_app_handle`; setup stores it after
        // this thread starts (release builds are especially tight on timing).
        for _ in 0..200 {
            if bg_handle.lock().ok().and_then(|g| g.clone()).is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }

        let run_refresh = || {
            let refresh = bg_owner.begin_pr_list_refresh();
            let failed = bg_owner.refresh_prs(Arc::clone(&bg_github));
            let prefs = er_desktop::app_owner::startup::inbox_prefs(&bg_state);
            for failure in failed {
                er_desktop::app_owner::startup::sweep_inbox(
                    &bg_owner,
                    &*bg_github,
                    &bg_desktop_rev,
                    &prefs,
                    Some(failure),
                );
            }
            er_desktop::app_owner::startup::sweep_inbox(
                &bg_owner,
                &*bg_github,
                &bg_desktop_rev,
                &prefs,
                None,
            );
            drop(refresh);
            profile_log::bump_desktop_revision(&bg_desktop_rev, "pr_cache_refresh");
        };

        let refresh_one = |remote: String, reason: &'static str| {
            let Some(refresh) = bg_owner.begin_pr_list_refresh() else {
                return false;
            };
            let fetched = bg_owner.refresh_remote_prs(Arc::clone(&bg_github), &remote);
            let prefs = er_desktop::app_owner::startup::inbox_prefs(&bg_state);
            let failed = fetched.err().map(|error| (remote, error));
            er_desktop::app_owner::startup::sweep_inbox(
                &bg_owner,
                &*bg_github,
                &bg_desktop_rev,
                &prefs,
                failed,
            );
            drop(refresh);
            profile_log::bump_desktop_revision(&bg_desktop_rev, reason);
            true
        };

        if let Some(active_remote) = pr_cache::active_project_remote() {
            refresh_one(active_remote, "pr_cache_active_remote");
        }

        // Full sweep across all remotes — skip when persisted cache is still fresh.
        if pr_cache::startup_full_refresh_due(&bg_fetched_at) {
            run_refresh();
        } else {
            log::info!("pr_list: skipping startup full sweep (cache still fresh)");
        }

        // ADR 0127
        let signals = er_desktop::cadence::shared();
        let mut regains = signals.regains();
        let mut last_full = Some(std::time::Instant::now());
        let mut fast_tried: HashMap<String, std::time::Instant> = HashMap::new();
        let mut regain_refreshed: Option<std::time::Instant> = None;
        loop {
            let regained = signals.sleep(&mut regains, er_desktop::cadence::TICK, true);
            let Some(cadence) = signals.current() else {
                continue;
            };
            let now = std::time::Instant::now();
            if er_desktop::cadence::due(
                er_desktop::cadence::since(last_full, now),
                cadence.lists,
                false,
                &cadence,
            ) {
                run_refresh();
                last_full = Some(std::time::Instant::now());
                continue;
            }
            let target = er_desktop::cadence::fast_list_target(
                &cadence,
                er_desktop::app_owner::startup::active_pr(&bg_state),
                pr_cache::active_project_remote(),
            );
            let Some(remote) = target else {
                continue;
            };
            let age = er_desktop::cadence::youngest([
                er_desktop::app_owner::startup::list_age(&bg_fetched_at, &remote),
                er_desktop::cadence::since(fast_tried.get(&remote).copied(), now),
            ]);
            let since_regain = er_desktop::cadence::since(regain_refreshed, now);
            if er_desktop::cadence::list_due(age, regained, since_regain, &cadence)
                && refresh_one(remote.clone(), "pr_cache_active_remote")
            {
                fast_tried.insert(remote, std::time::Instant::now());
                if regained {
                    regain_refreshed = Some(std::time::Instant::now());
                }
            }
        }
    });

    // Spawn background meta-cache refresh: keeps per-project git metadata
    // (branches, worktrees, current/base branch) fresh.
    let meta_owner = Arc::clone(&app_owner);
    let meta_desktop_rev = Arc::clone(&desktop_revision);
    let meta_state = state.clone();
    let meta_ports = ports.clone();
    std::thread::spawn(move || {
        #[expect(
            clippy::expect_used,
            reason = "a worker thread that cannot build its runtime has nothing to fall back to"
        )]
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("failed to build tokio runtime");
        rt.block_on(async move {
            // Startup: refresh only the active project so its sidebar is ready
            // ASAP. Then a short delay before the full sweep covers everyone else.
            let active_id = projects::load().active_id.clone();
            if let Some(id) = active_id.as_deref() {
                if meta_owner.refresh_project_meta(&*meta_ports.git, id) {
                    profile_log::bump_desktop_revision(&meta_desktop_rev, "meta_startup_project");
                }
            }
            // First full pass — slight delay so we don't compete with the
            // active tab's diff refresh for git CPU during the first frame.
            tokio::time::sleep(std::time::Duration::from_secs(3)).await;
            if meta_owner.refresh_meta(&*meta_ports.git, &launch_root) {
                profile_log::bump_desktop_revision(&meta_desktop_rev, "meta_startup_full");
            }
            loop {
                profile_log::profile_log("bg_loop", &[("loop", "meta".to_string())]);
                let interval = er_desktop::app_owner::startup::meta_refresh_interval(&meta_state);
                tokio::time::sleep(interval).await;
                let active_id = projects::load().active_id.clone();
                if let Some(id) = active_id.as_deref() {
                    if meta_owner.refresh_project_meta(&*meta_ports.git, id) {
                        profile_log::bump_desktop_revision(&meta_desktop_rev, "meta_tick");
                    }
                }
            }
        });
    });

    // Background warmer: loads the registry's tabs that belong to the active
    // project through the service, after a grace period.
    tabs::spawn_warmer(Arc::clone(&service), std::time::Duration::from_secs(2));

    // Throttles eager geometry saves on move/resize (see the on_window_event
    // handler below). Init to now() so the programmatic resizes fired during the
    // startup restore_state don't trigger a redundant save.
    let window_geom_last_save = Arc::new(Mutex::new(std::time::Instant::now()));
    // Gates eager saves until the window has been placed + shown. The plugin's
    // restore_state fires Moved/Resized while it sets the (possibly off-screen,
    // pre-clamp) position; saving then would persist that bad geometry. Flipped
    // true at the end of the startup reveal.
    let window_ready = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let window_ready_event = Arc::clone(&window_ready);
    #[expect(
        clippy::expect_used,
        reason = "the app cannot run without its Tauri context; failing to build is fatal at startup"
    )]
    let tauri_app = tauri::Builder::default()
        .plugin(
            tauri_plugin_log::Builder::new()
                .level(log::LevelFilter::Info)
                .filter(|metadata| dev_log::enabled_for_log_target(metadata.target()))
                .build(),
        )
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .plugin(
            tauri_plugin_window_state::Builder::default()
                .with_state_flags(window_state_save_flags())
                .skip_initial_state("main")
                .build(),
        )
        .manage(desktop)
        .manage(BrowserWebviewState::default())
        .manage(er_desktop::browser_draft_capture::CaptureInbox::default())
        .manage(er_desktop::browser_menu::BrowserMenuPicks::default())
        .manage(app_shortcuts::AppShortcutRelay::default())
        .manage(browsers)
        .manage(er_desktop::browser_presentation::PresentationOwner::new(
            cfg!(target_os = "macos"),
        ))
        .on_page_load(|webview, payload| {
            if webview.label() == "main"
                && matches!(payload.event(), tauri::webview::PageLoadEvent::Started)
            {
                er_desktop::browser_webview::shell_page_started(webview.app_handle());
            }
        })
        .on_window_event(move |window, event| {
            if window.label() != "main" {
                return;
            }
            match event {
                #[cfg(target_os = "macos")]
                tauri::WindowEvent::Destroyed => browser_native::clear(),
                tauri::WindowEvent::Focused(true) => {
                    er_desktop::cadence::shared().set_window(er_desktop::cadence::Window::Focused);
                }
                tauri::WindowEvent::Focused(false) => {
                    er_desktop::cadence::shared().set_window(window_state(window, false));
                }
                // The window-state plugin only writes geometry to disk on a
                // graceful RunEvent::Exit; move/resize merely update its in-memory
                // cache. A `tauri dev` rebuild (or a crash) hard-kills the app, so
                // that cache is lost and the window reopens at the last *cleanly*
                // saved geometry. Persist eagerly here (throttled to one write per
                // 400ms) so the last position+size survive rebuilds and crashes.
                tauri::WindowEvent::Moved(_) | tauri::WindowEvent::Resized(_) => {
                    use tauri_plugin_window_state::AppHandleExt;
                    if !window_ready_event.load(std::sync::atomic::Ordering::Acquire) {
                        return;
                    }
                    let Ok(mut last) = window_geom_last_save.lock() else {
                        return;
                    };
                    if last.elapsed() >= std::time::Duration::from_millis(400) {
                        *last = std::time::Instant::now();
                        let _ = window
                            .app_handle()
                            .save_window_state(window_state_save_flags());
                    }
                }
                _ => {}
            }
        })
        .setup(move |app| {
            dev_log::replay_startup_records();
            if cfg!(debug_assertions) {
                er_service::front_end::store_registry::startup_audit(
                    er_service::front_end::FrontEnd::Desktop,
                    &er_desktop::store_registry::registry(),
                );
            }
            let window_handle = app.handle().clone();
            er_desktop::cadence::shared().set_reader(move || {
                let window = window_handle.get_window("main")?;
                Some(window_state(&window, window.is_focused().ok()?))
            });
            if let Some(state) = app.try_state::<er_desktop::state::DesktopState>() {
                if let Ok(mut h) = state.tauri_app_handle.lock() {
                    *h = Some(app.handle().clone());
                }
                native_notify::initialize(app.handle());
                er_desktop::app_owner::startup::flush_pending_notifications(&state);
                // Revision watcher: each advance of `desktop_revision` wakes
                // the backend tick, which runs the duties that move resources.
                {
                    use er_desktop::resources::tick;
                    let desktop = state.inner().clone();
                    std::thread::spawn(move || {
                        let never = std::sync::atomic::AtomicBool::new(false);
                        let traced = |revision: u64, delta: u64| {
                            profile_log::profile_log(
                                "revision_tick",
                                &[
                                    ("coalesced_rev", revision.to_string()),
                                    ("delta_rev", delta.to_string()),
                                ],
                            );
                        };
                        tick::follow_revisions(desktop, tick::INTERVAL, &never, &traced);
                    });
                }
                {
                    use er_desktop::resources::relay;
                    use tauri::Emitter;
                    let handle = app.handle().clone();
                    relay::spawn(state.inner().clone(), resource_wakes, move |moved| {
                        let changed = relay::wire(&moved);
                        if changed.is_empty() {
                            return;
                        }
                        if let Err(e) = handle.emit("er://resources", &changed) {
                            log::warn!("resource relay emit failed: {e}");
                        }
                    });
                }
            }

            if let Some(state) = app.try_state::<er_desktop::state::DesktopState>() {
                app.manage(tab_menu::spawn_queue(
                    state.inner().clone(),
                    app.handle().clone(),
                ));
            }
            install_app_menu(app.handle())?;

            #[cfg(target_os = "macos")]
            {
                use tauri::ActivationPolicy;
                app.set_activation_policy(ActivationPolicy::Regular);
            }

            let window_builder =
                tauri::WebviewWindowBuilder::new(app, "main", tauri::WebviewUrl::App("".into()))
                    .title("Easy Review")
                    .inner_size(1400.0, 900.0)
                    .min_inner_size(900.0, 600.0);
            #[cfg(target_os = "macos")]
            let window_builder = window_builder
                .title_bar_style(tauri::TitleBarStyle::Overlay)
                .hidden_title(true);
            let window = window_builder
                // Tauri's OS drag-drop handler unconditionally reports every
                // drag as handled, so wry never forwards to WKWebView's own
                // NSDraggingDestination. That swallows in-page HTML5 drag and
                // drop everywhere (tab strip, sidebar reordering): dragstart
                // fires, the drag session is refused, dragend lands in the same
                // tick. Nothing here consumes tauri://drag-drop file drops.
                .disable_drag_drop_handler()
                .visible(false)
                .transparent(true)
                .on_navigation(main_webview_policy::handle_main_webview_navigation)
                .on_download(main_webview_policy::handle_main_webview_download)
                .on_new_window(|url, _features| {
                    main_webview_policy::handle_main_webview_new_window(&url)
                })
                .build()?;

            use tauri_plugin_window_state::WindowExt;
            // Restore size+position only — NOT visibility. The window stays
            // hidden (`.visible(false)`) until we've clamped it onto a valid
            // monitor, then we show. Restoring VISIBLE would flash the window at
            // the stale off-screen position.
            window.restore_state(window_state_restore_flags())?;
            reveal_main_window(&window.as_ref().window(), app.handle(), "startup")?;
            // The window is placed and shown; eager geometry saves may now run.
            window_ready.store(true, std::sync::atomic::Ordering::Release);
            // Heal any stale off-screen/maximized geometry the restore clamped
            // away: persist the now-valid on-screen position so the next launch
            // restores it directly instead of re-clamping a poisoned prev_x.
            {
                use tauri_plugin_window_state::AppHandleExt;
                let _ = app.handle().save_window_state(window_state_save_flags());
            }

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            er_desktop::resources::commands::er_send,
            er_desktop::resources::commands::er_fetch,
            er_desktop::resources::commands::er_versions,
            er_desktop::direct::window::start_window_drag,
            er_desktop::github_image::fetch_github_image,
            er_desktop::direct::os::open_in_editor,
            er_desktop::direct::os::open_in_vscode,
            er_desktop::direct::os::open_source,
            er_desktop::direct::os::open_url_in_browser,
            er_desktop::direct::os::reveal_er_folder,
            er_desktop::direct::os::reveal_path,
            er_desktop::direct::dev_log::dev_log_filter,
            er_desktop::direct::github_usage::github_usage_report,
            er_desktop::direct::github_usage::set_github_call_log,
            er_desktop::direct::line_commits::line_commits,
            er_desktop::direct::export::export_review,
            er_desktop::direct::export::export_review_to_file,
            er_desktop::direct::export::export_to_agent,
            er_desktop::direct::export::handoff_packet,
            er_desktop::direct::terminal::terminal_spawn,
            er_desktop::direct::terminal::terminal_write,
            er_desktop::direct::terminal::terminal_resize,
            er_desktop::direct::terminal::terminal_ack,
            er_desktop::direct::terminal::terminal_detach,
            er_desktop::direct::terminal::terminal_close,
            er_desktop::direct::terminal::detect_dev_url,
            browser_webview::browser_attach,
            er_desktop::browser_presentation::browser_present,
            er_desktop::browser_presentation::browser_lease_acquire,
            er_desktop::browser_presentation::browser_lease_release,
            er_desktop::browser_presentation::browser_close,
            #[cfg(all(debug_assertions, target_os = "macos"))]
            browser_native::browser_probe_focus,
            #[cfg(all(debug_assertions, target_os = "macos"))]
            browser_native::browser_probe_world,
            #[cfg(all(debug_assertions, target_os = "macos"))]
            browser_native::browser_probe_nav,
            #[cfg(all(debug_assertions, target_os = "macos"))]
            browser_native::browser_probe_snapshot,
            browser_webview::browser_host_message,
            browser_webview::browser_send_to_page,
            browser_webview::browser_set_annotate_mode,
            browser_webview::browser_focus_shell,
            app_shortcuts::app_shortcuts_listen,
            er_desktop::browser_menu::browser_menu,
        ])
        .build(tauri::generate_context!())
        .expect("error building tauri application");

    er_service::front_end::quit::stop_on_signal(
        er_service::front_end::quit::EndSignals::Command,
        || {},
    );
    tauri_app.run(move |handle, event| {
        #[cfg(not(target_os = "macos"))]
        let _ = handle;
        match event {
            tauri::RunEvent::ExitRequested { .. } => {
                // Kill any live shell sessions. Drop runs PtySession::drop on
                // each, which kills + reaps the child.
                if let Ok(mut map) = terminals_for_exit.lock() {
                    map.clear();
                }
            }
            // ADR 0145
            tauri::RunEvent::Exit => er_service::front_end::quit::stop_all_for_quit(),
            #[cfg(target_os = "macos")]
            tauri::RunEvent::Reopen {
                has_visible_windows,
                ..
            } => {
                log::info!(
                    "macOS reopen event received; has_visible_windows={has_visible_windows}"
                );
                reveal_main_window_from_handle(handle, "macos_reopen");
            }
            _ => {}
        }
    });
}

/// Root to open when the CWD is not a repo, which is every Finder launch.
///
/// The active project comes first, but only while its folder still exists:
/// a repo that was moved or deleted would otherwise abort startup before any
/// window appears. Falls back to the first saved project that is still on disk.
fn startup_root_from_projects(file: &projects::ProjectsFile) -> Option<String> {
    let on_disk = |p: &&projects::ProjectRecord| {
        !p.root_path.is_empty() && std::path::Path::new(&p.root_path).is_dir()
    };
    let active = file
        .active_id
        .as_ref()
        .and_then(|id| file.projects.iter().find(|p| &p.id == id))
        .filter(on_disk);
    active
        .or_else(|| file.projects.iter().find(on_disk))
        .map(|p| p.root_path.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn app_menu_source() -> &'static str {
        let source = include_str!("main.rs");
        let after = source
            .split_once("fn install_app_menu")
            .map_or("", |(_, rest)| rest);
        after.split_once("\nfn ").map_or(after, |(menu, _)| menu)
    }

    #[test]
    fn the_app_menu_carries_the_tab_items_and_no_predefined_close_window() {
        let menu = app_menu_source();
        assert!(!menu.contains("close_window("), "⌘W would close the window");
        for action in [
            "TabMenuAction::NextTab",
            "TabMenuAction::PreviousTab",
            "TabMenuAction::CloseTab",
            "TabMenuAction::CloseWindow",
        ] {
            assert_eq!(menu.matches(action).count(), 1, "{action}");
        }
    }

    #[test]
    fn the_view_menu_carries_each_app_shortcut_once_before_the_browser_menu_relay() {
        let menu = app_menu_source();
        for shortcut in [
            "AppShortcut::BrowserCycle",
            "AppShortcut::BrowserFullscreen",
            "AppShortcut::ExportReview",
        ] {
            assert_eq!(menu.matches(shortcut).count(), 1, "{shortcut}");
        }
        let shortcuts = menu.find("app_shortcuts::handle_menu_event(");
        let browser = menu.find("browser_menu::relay_menu_event(");
        assert!(shortcuts.is_some() && shortcuts < browser);
    }

    #[test]
    fn a_tab_menu_pick_is_routed_before_the_browser_menu_relay() {
        let menu = app_menu_source();
        let select_all = menu.find("er_desktop::select_all::select_all(");
        let tabs = menu.find("tab_menu::handle_menu_event(");
        let browser = menu.find("browser_menu::relay_menu_event(");
        assert!(select_all.is_some() && tabs.is_some() && browser.is_some());
        assert!(select_all < tabs && tabs < browser);
        assert!(menu.contains("!tab_menu::handle_menu_event("));
    }

    // ── comment_sync_recently_synced (skip gate) ──
    // `base` is the synced-at instant; `base + elapsed` is "now", so the gate
    // sees exactly `elapsed` since the last sync without depending on wall time.

    #[test]
    fn comment_sync_skips_when_same_oid_within_ttl() {
        let base = Instant::now();
        let entry = ("oid-abc".to_string(), base);
        assert!(comment_sync_recently_synced(
            Some(&entry),
            "oid-abc",
            base + Duration::from_secs(100),
            Duration::from_secs(300),
        ));
    }

    #[test]
    fn comment_sync_syncs_when_same_oid_but_ttl_expired() {
        let base = Instant::now();
        let entry = ("oid-abc".to_string(), base);
        assert!(!comment_sync_recently_synced(
            Some(&entry),
            "oid-abc",
            base + Duration::from_secs(400),
            Duration::from_secs(300),
        ));
    }

    #[test]
    fn comment_sync_syncs_when_oid_differs_even_if_recent() {
        // A new push (different head OID) must sync immediately regardless of TTL.
        let base = Instant::now();
        let entry = ("oid-old".to_string(), base);
        assert!(!comment_sync_recently_synced(
            Some(&entry),
            "oid-new",
            base + Duration::from_secs(5),
            Duration::from_secs(300),
        ));
    }

    #[test]
    fn comment_sync_never_skips_on_empty_oid() {
        // Fail open: an unknown/empty cached OID must keep syncing every tick.
        let base = Instant::now();
        let entry = ("".to_string(), base);
        assert!(!comment_sync_recently_synced(
            Some(&entry),
            "",
            base + Duration::from_secs(1),
            Duration::from_secs(300),
        ));
    }

    #[test]
    fn comment_sync_never_skips_with_no_prior_entry() {
        assert!(!comment_sync_recently_synced(
            None,
            "oid-abc",
            Instant::now(),
            Duration::from_secs(300),
        ));
    }

    // ── probe_recently_done (throttle) ──

    #[test]
    fn probe_skips_within_throttle_window() {
        let base = Instant::now();
        assert!(probe_recently_done(
            Some(&base),
            base + Duration::from_secs(30),
            Duration::from_secs(60),
        ));
    }

    #[test]
    fn probe_runs_after_throttle_window() {
        let base = Instant::now();
        assert!(!probe_recently_done(
            Some(&base),
            base + Duration::from_secs(90),
            Duration::from_secs(60),
        ));
    }

    #[test]
    fn probe_at_exactly_ttl_boundary_runs() {
        // age == ttl → `<` excludes it → not throttled (probe runs).
        let base = Instant::now();
        assert!(!probe_recently_done(
            Some(&base),
            base + Duration::from_secs(60),
            Duration::from_secs(60),
        ));
    }

    #[test]
    fn probe_runs_with_no_prior_entry() {
        assert!(!probe_recently_done(
            None,
            Instant::now(),
            Duration::from_secs(60),
        ));
    }

    // ── startup_root_from_projects ──

    fn projects_file(active: &str, roots: &[(&str, &str)]) -> projects::ProjectsFile {
        let projects: Vec<_> = roots
            .iter()
            .map(|(id, root)| serde_json::json!({ "id": id, "name": id, "root_path": root }))
            .collect();
        serde_json::from_value(serde_json::json!({ "active_id": active, "projects": projects }))
            .expect("projects file")
    }

    #[test]
    fn startup_root_prefers_active_project_on_disk() {
        let a = tempfile::tempdir().expect("tempdir");
        let b = tempfile::tempdir().expect("tempdir");
        let (a, b) = (a.path().to_str().unwrap(), b.path().to_str().unwrap());
        let file = projects_file("b", &[("a", a), ("b", b)]);
        assert_eq!(startup_root_from_projects(&file).as_deref(), Some(b));
    }

    #[test]
    fn startup_root_skips_active_project_whose_folder_is_gone() {
        // A moved repo left the active project pointing at a missing folder,
        // and the Finder launch exited before any window appeared.
        let live = tempfile::tempdir().expect("tempdir");
        let live = live.path().to_str().unwrap();
        let gone = std::env::temp_dir().join("er-startup-root-missing-repo");
        let file = projects_file("gone", &[("gone", gone.to_str().unwrap()), ("live", live)]);
        assert_eq!(startup_root_from_projects(&file).as_deref(), Some(live));
    }

    #[test]
    fn startup_root_is_none_when_no_project_folder_exists() {
        let gone = std::env::temp_dir().join("er-startup-root-missing-repo");
        let file = projects_file("gone", &[("gone", gone.to_str().unwrap()), ("empty", "")]);
        assert_eq!(startup_root_from_projects(&file), None);
    }
}
