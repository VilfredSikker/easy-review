/// The desktop's side of the app owner, which lives in er-service: the
/// startup steps that read `DesktopState`, and the tests of that wiring.
pub mod app_owner {
    pub mod startup;
    #[cfg(test)]
    mod tests {
        mod wiring;
    }
}
pub mod app_shortcuts;
pub mod arena_service;
pub mod browser_capture;
pub mod browser_capture_app;
pub mod browser_children;
pub mod browser_draft_capture;
pub mod browser_drafts;
pub mod browser_menu;
pub mod browser_messages;
#[cfg(target_os = "macos")]
pub mod browser_native;
pub mod browser_nav;
pub mod browser_presentation;
pub mod browser_registry;
pub mod browser_webview;
pub mod cadence;
pub mod comment_tick;
pub mod dev_log;
pub mod direct;
pub mod export;
pub mod flow_service;
pub mod github_image;
pub mod line_commits_cache;
pub mod main_thread;
pub mod main_webview_policy;
pub mod native_notify;
pub mod os_launch;
pub mod page_runtime;
pub mod profile_log;
pub mod resources;
pub mod revision_watcher;
pub mod runs;
pub mod select_all;
pub mod service;
pub mod state;
pub mod status_loop;
pub mod store_registry;
pub mod tab_menu;
pub mod tabs;
pub mod task_hooks;
pub mod terminal;
pub mod view_state;
pub mod watcher;
pub mod window_placement;

#[cfg(test)]
mod tests;
