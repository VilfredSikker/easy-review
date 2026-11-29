//! The three resource commands. The default build registers them too, as
//! every flag-on command has a flag-off twin, and answers each as
//! unsupported.

use er_protocol::{Ack, Command, ErError, Resource, ResourceKey, ResourceVersion, Versioned};
use tauri::State;

use crate::state::DesktopState;

/// Applies one command and names the versions it moved. Off the main thread:
/// a settings write waits on the actor and its save, and a sidebar command
/// may call git.
#[tauri::command]
pub async fn er_send(
    command: Command,
    app: tauri::AppHandle,
    state: State<'_, DesktopState>,
) -> Result<Ack, ErError> {
    let desktop = state.inner().clone();
    let emitter = app.clone();
    let applied = blocking(move || {
        let notify = |level, message| {
            super::notice::emit(&emitter, &super::notice::notice(level, message));
        };
        let effects = super::send::Effects {
            notify: &notify,
            check_update: || super::session::app_update(app_update_cached()),
            webviews: &emitter,
            pick_folder: &pick_folder,
        };
        super::send::apply(&desktop, command, &effects)
    })
    .await?;
    match applied.uninstalled {
        Some(result) => finish_uninstall(&app, result)
            .map(|_| applied.ack)
            .map_err(|message| ErError {
                kind: er_protocol::ErErrorKind::Refused,
                message,
            }),
        None => Ok(applied.ack),
    }
}

/// Each key's content at its published version, in the order asked. Off the
/// main thread: the first `settings` read starts the settings actor, which
/// loads the config.
#[tauri::command]
pub async fn er_fetch(
    keys: Vec<ResourceKey>,
    state: State<'_, DesktopState>,
) -> Result<Vec<Versioned<Resource>>, ErError> {
    let desktop = state.inner().clone();
    blocking(move || super::fetch_all(&desktop, keys)).await
}

/// Each key's published version, so a listener that attached late learns
/// what it missed without fetching the content.
#[tauri::command]
pub async fn er_versions(
    keys: Vec<ResourceKey>,
    state: State<'_, DesktopState>,
) -> Result<Vec<ResourceVersion>, ErError> {
    let desktop = state.inner().clone();
    blocking(move || {
        keys.into_iter()
            .map(|key| super::version(&desktop, key))
            .collect()
    })
    .await
}

fn pick_folder() -> Option<String> {
    rfd::FileDialog::new()
        .set_title("Select a git repository")
        .pick_folder()
        .map(|path| path.to_string_lossy().into_owned())
}

async fn blocking<T, F>(f: F) -> Result<T, ErError>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, ErError> + Send + 'static,
{
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|e| ErError {
            kind: er_protocol::ErErrorKind::Internal,
            message: format!("blocking task failed: {e}"),
        })?
}

/// Quits after an uninstall that asked for it, and reports what failed.
fn finish_uninstall(
    app_handle: &tauri::AppHandle,
    result: er_service::front_end::uninstall::UninstallResult,
) -> Result<er_service::front_end::uninstall::UninstallResult, String> {
    if !result.failed.is_empty() && !result.should_quit {
        let msg = format!("Uninstall failed:\n{}", result.failed.join("\n"));
        log::error!("run_uninstall: {msg}");
        return Err(msg);
    }

    if result.should_quit {
        let handle = app_handle.clone();
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(400));
            handle.exit(0);
        });
    }

    if !result.failed.is_empty() {
        let msg = format!(
            "Uninstall partially failed (quitting so in-use paths can be removed):\n{}",
            result.failed.join("\n")
        );
        log::error!("run_uninstall: {msg}");
        return Err(msg);
    }

    Ok(result)
}

/// Result of comparing the running desktop build to GitHub Releases latest.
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

/// The update check behind a 1 h cache, shared by the command and the wire's
/// `check_app_update`. Blocking: a miss asks GitHub.
fn app_update_cached() -> AppUpdateInfo {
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
