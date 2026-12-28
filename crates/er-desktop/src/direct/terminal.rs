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

// ADR 0181
fn detect_dev_url_from_package_json(text: &str) -> Option<String> {
    let json: serde_json::Value = serde_json::from_str(text).ok()?;
    let scripts = json.get("scripts").and_then(|v| v.as_object());
    let script = scripts
        .and_then(|s| s.get("dev").and_then(|v| v.as_str()))
        .or_else(|| scripts.and_then(|s| s.get("start").and_then(|v| v.as_str())));

    if let Some(cmd) = script {
        if let Some(port) = explicit_port(cmd) {
            return Some(format!("http://localhost:{port}"));
        }
        if let Some(port) = port_from_command(cmd) {
            return Some(format!("http://localhost:{port}"));
        }
    }
    Some("http://localhost:5173".to_string())
}

fn explicit_port(cmd: &str) -> Option<u16> {
    let tokens: Vec<&str> = cmd.split_whitespace().collect();
    let mut i = 0;
    while i < tokens.len() {
        let t = tokens[i];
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
        if (t == "--port" || t == "-p") && i + 1 < tokens.len() {
            if let Ok(n) = tokens[i + 1].parse() {
                return Some(n);
            }
        }
        i += 1;
    }
    None
}

fn port_from_command(cmd: &str) -> Option<u16> {
    let c = cmd.to_lowercase();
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

const PYTHON_SERVERS: [(&str, u16); 6] = [
    ("django", 8000),
    ("fastapi", 8000),
    ("uvicorn", 8000),
    ("flask", 5000),
    ("streamlit", 8501),
    ("gradio", 7860),
];

const RUST_SERVERS: [(&str, u16); 6] = [
    ("leptos", 3000),
    ("loco-rs", 5150),
    ("rocket", 8000),
    ("dioxus", 8080),
    ("yew", 8080),
    ("sycamore", 8080),
];

fn localhost(port: u16) -> String {
    format!("http://localhost:{port}")
}

fn first_server(table: &[(&str, u16)], names: &[String]) -> Option<String> {
    table
        .iter()
        .find(|(name, _)| names.iter().any(|dep| dep == name))
        .map(|(_, port)| localhost(*port))
}

fn table_keys(value: Option<&toml::Value>) -> impl Iterator<Item = String> + '_ {
    value
        .and_then(toml::Value::as_table)
        .into_iter()
        .flat_map(|table| {
            table
                .keys()
                .map(|name| name.to_lowercase().replace('_', "-"))
        })
}

fn requirement_name(requirement: &str) -> String {
    requirement
        .trim()
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        .collect::<String>()
        .to_lowercase()
        .replace('_', "-")
}

fn requirement_names(value: Option<&toml::Value>) -> impl Iterator<Item = String> + '_ {
    value
        .and_then(toml::Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(toml::Value::as_str)
        .map(requirement_name)
}

fn detect_dev_url_from_pyproject(text: &str) -> Option<String> {
    let doc: toml::Value = toml::from_str(text).ok()?;
    let project = doc.get("project");
    let mut names: Vec<String> =
        requirement_names(project.and_then(|p| p.get("dependencies"))).collect();
    let optional = project
        .and_then(|p| p.get("optional-dependencies"))
        .and_then(toml::Value::as_table);
    for group in optional.into_iter().flat_map(|t| t.values()) {
        names.extend(requirement_names(Some(group)));
    }
    let groups = doc.get("dependency-groups").and_then(toml::Value::as_table);
    for group in groups.into_iter().flat_map(|t| t.values()) {
        names.extend(requirement_names(Some(group)));
    }
    let poetry = doc.get("tool").and_then(|t| t.get("poetry"));
    names.extend(table_keys(poetry.and_then(|p| p.get("dependencies"))));
    first_server(&PYTHON_SERVERS, &names)
}

fn detect_dev_url_from_cargo(text: &str) -> Option<String> {
    let doc: toml::Value = toml::from_str(text).ok()?;
    let mut names: Vec<String> = table_keys(doc.get("dependencies")).collect();
    names.extend(table_keys(
        doc.get("workspace").and_then(|w| w.get("dependencies")),
    ));
    first_server(&RUST_SERVERS, &names)
}

type ManifestReader = fn(&str) -> Option<String>;

#[tauri::command]
pub fn detect_dev_url(repo_root: String) -> Result<Option<String>, ErError> {
    if repo_root.is_empty() {
        return Ok(None);
    }
    let root = std::path::Path::new(&repo_root);
    let readers: [(&str, ManifestReader); 3] = [
        ("package.json", detect_dev_url_from_package_json),
        ("pyproject.toml", detect_dev_url_from_pyproject),
        ("Cargo.toml", detect_dev_url_from_cargo),
    ];
    for (name, read) in readers {
        let Some(text) = read_manifest(&root.join(name)) else {
            continue;
        };
        if let Some(url) = read(&text) {
            return Ok(Some(url));
        }
    }
    Ok(None)
}

const MANIFEST_READ_CAP: u64 = 1024 * 1024;

fn read_manifest(path: &std::path::Path) -> Option<String> {
    use std::io::Read;
    if !std::fs::symlink_metadata(path).ok()?.file_type().is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .ok()?
        .take(MANIFEST_READ_CAP + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() as u64 > MANIFEST_READ_CAP {
        return None;
    }
    String::from_utf8(bytes).ok()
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

    fn write(dir: &std::path::Path, name: &str, body: &str) {
        std::fs::write(dir.join(name), body).unwrap();
    }

    fn detected(dir: &std::path::Path) -> Option<String> {
        detect_dev_url(dir.to_string_lossy().to_string()).unwrap()
    }

    #[test]
    fn a_python_project_names_its_server_by_its_dependencies() {
        let cases = [
            (
                "[project]\nname = \"ledger\"\ndependencies = [\"Django>=5\", \"psycopg\"]\n",
                Some("http://localhost:8000"),
            ),
            (
                "[project]\ndependencies = [\"uvicorn[standard]>=0.30\"]\n",
                Some("http://localhost:8000"),
            ),
            (
                "[tool.poetry.dependencies]\npython = \"^3.12\"\nFlask = \"^3\"\n",
                Some("http://localhost:5000"),
            ),
            (
                "[dependency-groups]\ndev = [\"streamlit\"]\n",
                Some("http://localhost:8501"),
            ),
            (
                "[project.optional-dependencies]\nui = [\"gradio\"]\n",
                Some("http://localhost:7860"),
            ),
            ("[project]\ndependencies = [\"requests\"]\n", None),
            ("not = [toml", None),
        ];
        for (body, want) in cases {
            let tmp = tempfile::tempdir().unwrap();
            write(tmp.path(), "pyproject.toml", body);
            assert_eq!(detected(tmp.path()).as_deref(), want, "{body}");
        }
    }

    #[test]
    fn a_rust_project_names_its_server_by_its_dependencies() {
        let cases = [
            (
                "[package]\nname = \"ledger\"\n[dependencies]\nleptos = \"0.7\"\n",
                Some("http://localhost:3000"),
            ),
            (
                "[workspace.dependencies]\nrocket = \"0.5\"\n",
                Some("http://localhost:8000"),
            ),
            (
                "[dependencies]\nyew = { version = \"0.21\" }\n",
                Some("http://localhost:8080"),
            ),
            (
                "[dependencies]\nloco-rs = \"0.14\"\n",
                Some("http://localhost:5150"),
            ),
            ("[dependencies]\nserde = \"1\"\n", None),
        ];
        for (body, want) in cases {
            let tmp = tempfile::tempdir().unwrap();
            write(tmp.path(), "Cargo.toml", body);
            assert_eq!(detected(tmp.path()).as_deref(), want, "{body}");
        }
    }

    #[test]
    fn package_json_wins_and_a_silent_manifest_hands_on_to_the_next() {
        let tmp = tempfile::tempdir().unwrap();
        write_pkg(tmp.path(), r#"{ "scripts": { "dev": "next dev" } }"#);
        write(
            tmp.path(),
            "pyproject.toml",
            "[project]\ndependencies = [\"fastapi\"]\n",
        );
        assert_eq!(
            detected(tmp.path()).as_deref(),
            Some("http://localhost:3000")
        );

        let tmp = tempfile::tempdir().unwrap();
        write(
            tmp.path(),
            "pyproject.toml",
            "[project]\ndependencies = [\"requests\"]\n",
        );
        write(
            tmp.path(),
            "Cargo.toml",
            "[dependencies]\nrocket = \"0.5\"\n",
        );
        assert_eq!(
            detected(tmp.path()).as_deref(),
            Some("http://localhost:8000")
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_linked_or_unreadable_manifest_names_nothing_and_hands_on() {
        let tmp = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink("/dev/zero", tmp.path().join("package.json")).unwrap();
        std::fs::write(tmp.path().join("pyproject.toml"), [0xff, 0xfe, 0x00]).unwrap();
        write(
            tmp.path(),
            "Cargo.toml",
            "[dependencies]\nrocket = \"0.5\"\n",
        );
        assert_eq!(
            detected(tmp.path()).as_deref(),
            Some("http://localhost:8000")
        );

        let tmp = tempfile::tempdir().unwrap();
        std::fs::create_dir(tmp.path().join("pyproject.toml")).unwrap();
        write(
            tmp.path(),
            "Cargo.toml",
            "[dependencies]\nleptos = \"0.7\"\n",
        );
        assert_eq!(
            detected(tmp.path()).as_deref(),
            Some("http://localhost:3000")
        );
    }

    #[test]
    fn a_manifest_over_the_cap_is_not_read() {
        let tmp = tempfile::tempdir().unwrap();
        let mut body = String::from("[dependencies]\nrocket = \"0.5\"\n");
        body.push_str(&"#".repeat(MANIFEST_READ_CAP as usize));
        write(tmp.path(), "Cargo.toml", &body);
        assert_eq!(detected(tmp.path()), None);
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
