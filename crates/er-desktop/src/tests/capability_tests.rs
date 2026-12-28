use std::path::{Path, PathBuf};

use serde_json::Value;
use url::Url;

use crate::browser_webview::child_may_navigate;

fn crate_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn read_json(path: &Path) -> Value {
    let text =
        std::fs::read_to_string(path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("parse {}: {e}", path.display()))
}

fn capabilities() -> Vec<(String, Value)> {
    let dir = crate_dir().join("capabilities");
    let mut found: Vec<(String, Value)> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("read {}: {e}", dir.display()))
        .map(|entry| entry.expect("capability entry").path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
        .map(|path| {
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            (name, read_json(&path))
        })
        .collect();
    found.sort_by(|a, b| a.0.cmp(&b.0));
    assert!(
        !found.is_empty(),
        "no capability files in {}",
        dir.display()
    );
    found
}

#[test]
fn a_remote_capability_grants_only_the_host_message() {
    let remote: Vec<_> = capabilities()
        .into_iter()
        .filter(|(_, cap)| cap.get("remote").is_some())
        .collect();
    assert!(!remote.is_empty(), "no capability has a remote block");
    for (name, cap) in remote {
        assert_eq!(
            cap.get("permissions"),
            Some(&serde_json::json!(["allow-browser-host-message"])),
            "{name} grants a remote page more than allow-browser-host-message"
        );
    }
}

#[test]
fn a_macos_page_holds_no_capability() {
    for (name, cap) in capabilities() {
        if cap.get("remote").is_none() {
            continue;
        }
        assert_eq!(
            cap.get("platforms"),
            Some(&serde_json::json!(["windows", "linux"])),
            "{name} reaches macOS pages, whose runtime posts only from its content world"
        );
    }
}

#[test]
fn the_host_message_permission_allows_only_browser_host_message() {
    let path = crate_dir().join("permissions").join("browser-host.toml");
    let text =
        std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
    let grants: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|line| {
            line.starts_with("commands")
                || line.starts_with("allow")
                || line.starts_with("permissions")
        })
        .collect();
    assert_eq!(
        grants,
        ["commands.allow = [\"browser_host_message\"]"],
        "browser-host.toml grants more than browser_host_message"
    );
}

#[test]
fn a_local_capability_is_scoped_by_webview_not_window() {
    for (name, cap) in capabilities() {
        if cap.get("remote").is_some() {
            continue;
        }
        assert!(
            cap.get("windows").is_none(),
            "{name} names windows, which also covers the review children in that window"
        );
        assert_eq!(
            cap.get("webviews"),
            Some(&serde_json::json!(["main"])),
            "{name} grants more than the main webview"
        );
    }
}

#[test]
fn the_config_lists_capabilities_by_name_only() {
    let conf = read_json(&crate_dir().join("tauri.conf.json"));
    let listed = conf
        .pointer("/app/security/capabilities")
        .and_then(Value::as_array)
        .expect("tauri.conf.json lists app.security.capabilities");
    let known: Vec<String> = capabilities()
        .into_iter()
        .filter_map(|(_, cap)| {
            cap.get("identifier")
                .and_then(Value::as_str)
                .map(String::from)
        })
        .collect();
    for entry in listed {
        let name = entry
            .as_str()
            .unwrap_or_else(|| panic!("tauri.conf.json carries an inline capability: {entry}"));
        assert!(
            known.iter().any(|id| id == name),
            "tauri.conf.json names {name}, which no capability file defines"
        );
    }
}

fn parse(raw: &str) -> Url {
    Url::parse(raw).unwrap_or_else(|e| panic!("{raw}: {e}"))
}

#[test]
fn a_review_child_navigates_to_http_and_https() {
    for raw in [
        "http://localhost:5173/",
        "http://127.0.0.1:3000/a?b=c",
        "https://example.com/",
        "https://preview.vercel.app/page#x",
    ] {
        assert!(child_may_navigate(&parse(raw)), "{raw} was refused");
    }
}

#[test]
fn a_review_child_refuses_every_other_scheme() {
    for raw in [
        "erps://evil/",
        "erp://localhost/",
        "tauri://localhost/",
        "ipc://localhost/terminal_spawn",
        "file:///etc/passwd",
        "javascript:alert(1)",
        "data:text/html,hi",
        "blob:https://example.com/1234",
        "about:blank",
        "asset://localhost/x",
    ] {
        assert!(!child_may_navigate(&parse(raw)), "{raw} was allowed");
    }
}

#[test]
fn a_review_page_has_no_custom_scheme_to_fetch_through() {
    let main = std::fs::read_to_string(crate_dir().join("src").join("main.rs"))
        .unwrap_or_else(|e| panic!("read main.rs: {e}"));
    assert!(
        !main.contains("uri_scheme_protocol("),
        "main.rs registers a scheme, which tauri installs on every review child"
    );
    let conf = read_json(&crate_dir().join("tauri.conf.json"));
    let csp = conf
        .pointer("/app/security/csp")
        .and_then(Value::as_str)
        .expect("tauri.conf.json carries a csp");
    let proxied: Vec<&str> = csp
        .split([' ', ';'])
        .filter(|source| source.starts_with("erp"))
        .collect();
    assert_eq!(proxied, Vec::<&str>::new());
}

fn csp_sources(directive: &str) -> Vec<String> {
    let conf = read_json(&crate_dir().join("tauri.conf.json"));
    let csp = conf
        .pointer("/app/security/csp")
        .and_then(Value::as_str)
        .expect("tauri.conf.json carries a csp");
    let prefix = format!("{directive} ");
    csp.split(';')
        .map(str::trim)
        .find_map(|entry| entry.strip_prefix(prefix.as_str()))
        .unwrap_or_else(|| panic!("the csp names {directive}"))
        .split_whitespace()
        .map(String::from)
        .collect()
}

fn remote_sources(directive: &str) -> Vec<String> {
    csp_sources(directive)
        .into_iter()
        .filter(|source| source.starts_with("https") || source.starts_with("wss"))
        .collect()
}

#[test]
fn the_main_webview_loads_remote_images_only_from_githubs_hosts() {
    assert_eq!(
        remote_sources("img-src"),
        ["https://github.com", "https://*.githubusercontent.com"]
    );
}

#[test]
fn the_main_webview_connects_only_to_the_app_its_ipc_and_the_dev_server() {
    assert_eq!(
        csp_sources("connect-src"),
        [
            "'self'",
            "tauri:",
            "ipc:",
            "http://ipc.localhost",
            "http://localhost:*",
            "http://127.0.0.1:*"
        ]
    );
}

#[test]
fn the_main_webview_frames_nothing() {
    assert_eq!(csp_sources("frame-src"), ["'none'"]);
}
