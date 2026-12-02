//! `session` and `panels`: the chrome that belongs to no tab.
//!
//! `session` has two writers. The settings actor owns the AI pick's labels
//! and the config load error, the desktop the watcher's status, the update
//! check and the rest. Its version is the settings revision plus the
//! desktop's count of its own writes; both only rise, so the sum does too,
//! and a write on either side moves it.

use er_protocol::{AppUpdate, Panels, Reviewer, Session, WatchStatus};
use er_service::SettingsView;

use crate::state::DesktopState;

/// `session`'s version, with the settings revision of `settings`: zero
/// while the settings actor has not started, which is the revision it
/// starts at.
pub fn session_version(desktop: &DesktopState, settings: Option<&SettingsView>) -> u64 {
    settings.map_or(0, |view| view.revision) + desktop.session.revision()
}

/// `session` built from the settings view and the desktop's own state.
pub fn session(desktop: &DesktopState, settings: &SettingsView) -> (u64, Session) {
    let version = session_version(desktop, Some(settings));
    let watch = desktop
        .watch_status
        .lock()
        .map(|status| status.clone())
        .unwrap_or_default();
    let update = desktop
        .session
        .update
        .lock()
        .ok()
        .and_then(|update| update.clone());
    let labels = er_service::ai_labels(&settings.config);
    let session = Session {
        active_ai_label: labels.label,
        active_ai_provider_label: labels.provider,
        active_ai_model_label: labels.model,
        active_ai_effort: labels.effort,
        config_load_error: settings.load_error.clone(),
        app_version: env!("CARGO_PKG_VERSION").to_string(),
        watch_status: WatchStatus {
            active: watch.active,
            branch: watch.branch,
            root_path: watch.root_path,
        },
        update,
        reviewers: er_service::front_end::ai::list_ai_reviewers()
            .into_iter()
            .map(|r| Reviewer {
                kind: r.kind,
                label: r.label,
                description: r.description,
            })
            .collect(),
    };
    (version, session)
}

/// The desktop's mirror of the page's panels, at its toggle count.
pub fn panels(desktop: &DesktopState) -> (u64, Panels) {
    let (revision, open) = desktop
        .view
        .lock()
        .map(|view| (view.panels_revision(), view.panels().clone()))
        .unwrap_or_default();
    (
        revision,
        Panels {
            left: open.left,
            tree: open.tree,
            right: open.right,
        },
    )
}

/// The panels' toggle count, read without building them.
pub fn panels_version(desktop: &DesktopState) -> u64 {
    desktop.view.lock().map_or(0, |view| view.panels_revision())
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct AppUpdateInfo {
    pub current: String,
    pub latest: Option<String>,
    pub update_available: bool,
    pub release_url: Option<String>,
}

const UPDATE_CACHE_TTL: std::time::Duration = std::time::Duration::from_hours(1);

fn fetch_latest_release() -> Result<er_service::front_end::release_update::LatestRelease, String> {
    let config = ureq::Agent::config_builder()
        .timeout_global(Some(std::time::Duration::from_secs(8)))
        .build();
    let agent = ureq::Agent::new_with_config(config);
    let mut response = agent
        .get(er_service::front_end::release_update::RELEASES_LATEST_API)
        .header("User-Agent", "easy-review-desktop")
        .header("Accept", "application/vnd.github+json")
        .call()
        .map_err(|e| format!("GitHub releases request failed: {e}"))?;
    let text = response
        .body_mut()
        .read_to_string()
        .map_err(|e| format!("GitHub releases body read failed: {e}"))?;
    er_service::front_end::release_update::parse_latest_release(&text).map_err(|e| e.to_string())
}

fn check_app_update_inner() -> AppUpdateInfo {
    let current = env!("CARGO_PKG_VERSION").to_string();
    match fetch_latest_release() {
        Ok(release) => {
            let latest = release.version().to_string();
            let update_available =
                er_service::front_end::release_update::version_is_newer(&latest, &current);
            AppUpdateInfo {
                current,
                latest: Some(latest),
                update_available,
                release_url: Some(release.html_url),
            }
        }
        Err(err) => {
            log::debug!("check_app_update: {err}");
            AppUpdateInfo {
                current,
                latest: None,
                update_available: false,
                release_url: None,
            }
        }
    }
}

pub(super) fn app_update_cached() -> AppUpdateInfo {
    use std::sync::Mutex;
    use std::time::Instant;

    struct Cache {
        at: Instant,
        info: AppUpdateInfo,
    }
    static CACHE: Mutex<Option<Cache>> = Mutex::new(None);

    if let Ok(guard) = CACHE.lock() {
        if let Some(c) = guard.as_ref() {
            if c.at.elapsed() < UPDATE_CACHE_TTL {
                return c.info.clone();
            }
        }
    }

    let info = check_app_update_inner();

    if let Ok(mut guard) = CACHE.lock() {
        *guard = Some(Cache {
            at: Instant::now(),
            info: info.clone(),
        });
    }
    info
}

pub fn app_update(info: AppUpdateInfo) -> AppUpdate {
    AppUpdate {
        current: info.current,
        latest: info.latest,
        update_available: info.update_available,
        release_url: info.release_url,
    }
}
