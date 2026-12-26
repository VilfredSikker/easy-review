//! The in-app shell drawer's PTY sessions, and the dev-server URL the
//! review browser opens first.

use std::path::Path;

use er_protocol::{ErError, ErErrorKind};
use er_service::app_records::projects::normalize_remote_slug;
use er_service::front_end::checkout::resolve_head_checkout;
use er_service::front_end::tabs_record::{TabDescriptor, TabKind};
use portable_pty::CommandBuilder;
use tauri::State;

use super::failed;
use crate::state::{run_blocking, DesktopState};
use crate::terminal::{self, Output, PtySession};

#[derive(serde::Serialize, Clone)]
struct TerminalOutputPayload {
    session_id: String,
    bytes: Vec<u8>,
}

#[derive(serde::Serialize, Clone)]
struct TerminalExitPayload {
    session_id: String,
}

#[derive(serde::Serialize, Clone, Debug, PartialEq, Eq)]
pub struct TabShell {
    pub folder: String,
    pub checkout: Option<String>,
}

fn listed_head(state: &DesktopState, tab: &TabDescriptor) -> Option<String> {
    let remote = format!("{}/{}", tab.pr_owner.as_ref()?, tab.pr_repo.as_ref()?);
    let wanted = normalize_remote_slug(&remote);
    let lists = state.app_owner.pr_cache().lock().ok()?;
    lists
        .iter()
        .filter(|(remote, _)| normalize_remote_slug(remote) == wanted)
        .flat_map(|(_, prs)| prs)
        .find(|pr| Some(pr.number) == tab.pr_number && !pr.head_ref.is_empty())
        .map(|pr| pr.head_ref.clone())
}

struct TabFolders {
    repo_root: String,
    checkout: Option<String>,
}

fn tab_folders(state: &DesktopState, session_id: &str) -> Result<TabFolders, ErError> {
    let wire = terminal::tab_of(session_id).ok_or_else(|| no_session(session_id))?;
    let view = state.service.registry().tabs_view();
    let key = er_service::resolve_tab_key(&view, er_protocol::TabKey(wire))?;
    let entry = view.tabs.iter().find(|entry| entry.key == key);
    let tab = &entry.ok_or_else(|| no_session(session_id))?.descriptor;
    let branch = match (&tab.kind, tab.pr_number) {
        (TabKind::LocalBranch, _) => tab.branch.clone(),
        (TabKind::LocalPr, Some(number)) => tab
            .branch
            .clone()
            .or_else(|| listed_head(state, tab))
            .or_else(|| Some(format!("pr/{number}"))),
        _ => None,
    };
    let checkout = branch
        .and_then(|branch| resolve_head_checkout(&*state.ports.git, &tab.repo_root, &branch))
        .filter(|folder| Path::new(folder).is_dir());
    Ok(TabFolders {
        repo_root: tab.repo_root.clone(),
        checkout,
    })
}

// ADR 0019
pub(crate) fn open_tab_shell(
    state: &DesktopState,
    session_id: &str,
    shell: impl FnOnce(&str) -> CommandBuilder,
    emit: impl Fn(Output<'_>) + Send + 'static,
) -> Result<TabShell, ErError> {
    let TabFolders {
        repo_root,
        checkout,
    } = tab_folders(state, session_id)?;
    let start = checkout.as_deref().unwrap_or(&repo_root);
    let gone = !start.is_empty() && !Path::new(start).is_dir();
    if gone && !terminal::is_open(&state.terminals, session_id) {
        return Err(failed(format!("{start} is not a folder")));
    }
    let listed = |key| {
        er_service::resolve_tab_key(
            &state.service.registry().tabs_view(),
            er_protocol::TabKey(key),
        )
        .is_ok()
    };
    let shell = || shell(start);
    let folder =
        terminal::open(&state.terminals, session_id, shell, listed, emit).map_err(failed)?;
    Ok(TabShell { folder, checkout })
}

#[tauri::command]
pub async fn terminal_spawn(
    session_id: String,
    app_handle: tauri::AppHandle,
    state: State<'_, DesktopState>,
) -> Result<TabShell, ErError> {
    use tauri::Emitter;

    let id = session_id.clone();
    let emit = move |output: Output<'_>| {
        let session_id = id.clone();
        let _ = match output {
            Output::Bytes(bytes) => app_handle.emit(
                "terminal-output",
                TerminalOutputPayload {
                    session_id,
                    bytes: bytes.to_vec(),
                },
            ),
            Output::Exit => app_handle.emit("terminal-exit", TerminalExitPayload { session_id }),
        };
    };
    let desktop = state.inner().clone();
    let shell = crate::os_launch::shell_command;
    run_blocking(move || Ok(open_tab_shell(&desktop, &session_id, shell, emit)))
        .await
        .map_err(failed)?
}

#[tauri::command]
pub fn terminal_write(
    session_id: String,
    bytes: Vec<u8>,
    state: State<DesktopState>,
) -> Result<(), ErError> {
    with_session(&state, &session_id, |session| session.write(bytes))
}

#[tauri::command]
pub fn terminal_resize(
    session_id: String,
    rows: u16,
    cols: u16,
    state: State<DesktopState>,
) -> Result<(), ErError> {
    with_session(&state, &session_id, |session| session.resize(rows, cols))
}

// ADR 0019
#[tauri::command]
pub fn terminal_ack(
    session_id: String,
    bytes: usize,
    state: State<DesktopState>,
) -> Result<(), ErError> {
    with_session(&state, &session_id, |session| {
        session.acknowledge(bytes);
        Ok(())
    })
}

// ADR 0019
#[tauri::command]
pub fn terminal_detach(session_id: String, state: State<DesktopState>) -> Result<(), ErError> {
    with_session(&state, &session_id, |session| {
        session.detach();
        Ok(())
    })
}

#[tauri::command]
pub fn terminal_close(session_id: String, state: State<DesktopState>) -> Result<(), ErError> {
    terminal::close(&state.terminals, &session_id);
    Ok(())
}

fn with_session(
    state: &DesktopState,
    session_id: &str,
    act: impl FnOnce(&PtySession) -> anyhow::Result<()>,
) -> Result<(), ErError> {
    let sessions = state.terminals.lock().map_err(failed)?;
    let session = sessions
        .get(session_id)
        .ok_or_else(|| no_session(session_id))?;
    act(session).map_err(failed)
}

// ── Dev-URL detection ─────────────────────────────────────────────────────────

/// Pure helper: given the textual contents of a `package.json`, return the
/// best-guess local dev-server URL. Returns the Vite default if a
/// `package.json` was found but no signal matched.
fn detect_dev_url_from_package_json(text: &str) -> Option<String> {
    let json: serde_json::Value = serde_json::from_str(text).ok()?;
    let scripts = json.get("scripts").and_then(|v| v.as_object());
    let script = scripts
        .and_then(|s| s.get("dev").and_then(|v| v.as_str()))
        .or_else(|| scripts.and_then(|s| s.get("start").and_then(|v| v.as_str())));

    if let Some(cmd) = script {
        // Explicit port flag wins.
        if let Some(port) = explicit_port(cmd) {
            return Some(format!("http://localhost:{port}"));
        }
        if let Some(port) = port_from_command(cmd) {
            return Some(format!("http://localhost:{port}"));
        }
    }
    // package.json present but no signal — fall back to Vite default.
    Some("http://localhost:5173".to_string())
}

/// Scan a script string for `--port N` or `-p N` and return N.
fn explicit_port(cmd: &str) -> Option<u16> {
    let tokens: Vec<&str> = cmd.split_whitespace().collect();
    let mut i = 0;
    while i < tokens.len() {
        let t = tokens[i];
        // --port=N
        if let Some(rest) = t.strip_prefix("--port=") {
            if let Ok(n) = rest.parse() {
                return Some(n);
            }
        }
        if let Some(rest) = t.strip_prefix("-p=") {
            if let Ok(n) = rest.parse() {
                return Some(n);
            }
        }
        // --port N  /  -p N
        if (t == "--port" || t == "-p") && i + 1 < tokens.len() {
            if let Ok(n) = tokens[i + 1].parse() {
                return Some(n);
            }
        }
        i += 1;
    }
    None
}

/// Recognize common dev-server commands and return their conventional port.
fn port_from_command(cmd: &str) -> Option<u16> {
    let c = cmd.to_lowercase();
    // Order matters: check longer/more-specific patterns first.
    if c.contains("next dev") {
        return Some(3000);
    }
    if c.contains("astro dev") {
        return Some(4321);
    }
    if c.contains("webpack-dev-server") || c.contains("webpack serve") {
        return Some(8080);
    }
    if c.contains("rails server") || c.contains("bin/dev") {
        return Some(3000);
    }
    if c.contains("manage.py runserver") {
        return Some(8000);
    }
    if c.contains("fastapi run") {
        return Some(8000);
    }
    if c.contains("bun --hot") || c.contains("bun run --hot") {
        return Some(3000);
    }
    if c.contains("vite") {
        return Some(5173);
    }
    None
}

#[tauri::command]
pub fn detect_dev_url(repo_root: String) -> Result<Option<String>, ErError> {
    if repo_root.is_empty() {
        return Ok(None);
    }
    let pkg = std::path::Path::new(&repo_root).join("package.json");
    if pkg.exists() {
        let text = std::fs::read_to_string(&pkg).map_err(failed)?;
        return Ok(detect_dev_url_from_package_json(&text));
    }
    // No package.json — caller may extend later (pyproject.toml / Cargo.toml).
    Ok(None)
}

fn no_session(session_id: &str) -> ErError {
    ErError {
        kind: ErErrorKind::NotFound,
        message: format!("no terminal session: {session_id}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_pkg(dir: &std::path::Path, body: &str) {
        std::fs::write(dir.join("package.json"), body).unwrap();
    }

    #[test]
    fn detect_dev_url_vite_default() {
        let tmp = tempfile::tempdir().unwrap();
        write_pkg(tmp.path(), r#"{ "scripts": { "dev": "vite" } }"#);
        let got = detect_dev_url(tmp.path().to_string_lossy().to_string()).unwrap();
        assert_eq!(got.as_deref(), Some("http://localhost:5173"));
    }

    #[test]
    fn detect_dev_url_next() {
        let tmp = tempfile::tempdir().unwrap();
        write_pkg(tmp.path(), r#"{ "scripts": { "dev": "next dev" } }"#);
        let got = detect_dev_url(tmp.path().to_string_lossy().to_string()).unwrap();
        assert_eq!(got.as_deref(), Some("http://localhost:3000"));
    }

    #[test]
    fn detect_dev_url_explicit_port() {
        let tmp = tempfile::tempdir().unwrap();
        write_pkg(
            tmp.path(),
            r#"{ "scripts": { "dev": "vite --port 4200" } }"#,
        );
        let got = detect_dev_url(tmp.path().to_string_lossy().to_string()).unwrap();
        assert_eq!(
            got.as_deref(),
            Some("http://localhost:4200"),
            "explicit --port N should win over framework default"
        );
    }

    #[test]
    fn detect_dev_url_no_package_json() {
        let tmp = tempfile::tempdir().unwrap();
        let got = detect_dev_url(tmp.path().to_string_lossy().to_string()).unwrap();
        assert_eq!(got, None);
    }

    #[test]
    fn detect_dev_url_unknown_command() {
        let tmp = tempfile::tempdir().unwrap();
        write_pkg(
            tmp.path(),
            r#"{ "scripts": { "dev": "node scripts/start.js" } }"#,
        );
        let got = detect_dev_url(tmp.path().to_string_lossy().to_string()).unwrap();
        assert_eq!(
            got.as_deref(),
            Some("http://localhost:5173"),
            "unknown command should fall back to vite default when package.json exists"
        );
    }
}
