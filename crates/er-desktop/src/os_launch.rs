//! Desktop OS handoffs: the editor, the default browser and the system file
//! manager.
//!
//! `er::agent_spawn` treats this module as the desktop's one place to launch a
//! program. Every call is a user-visible handoff, so it takes no agent slot.

use portable_pty::CommandBuilder;
use std::path::Path;
use std::process::Command;

/// The command for the in-app terminal: the user's `$SHELL`, falling back to
/// zsh, with the TTY defaults. The PTY handoff itself stays in `terminal.rs`.
pub fn shell_command(cwd: &str) -> CommandBuilder {
    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".into());
    let mut cmd = CommandBuilder::new(shell);
    if !cwd.is_empty() {
        cmd.cwd(cwd);
    }
    cmd.env("TERM", "xterm-256color");
    cmd
}

/// Open `file_path` at `line_num` in VS Code.
pub fn open_vscode_at(repo_root: &str, file_path: &Path, line_num: usize) -> anyhow::Result<()> {
    use anyhow::Context;
    Command::new("code")
        .arg(repo_root)
        .arg("-g")
        .arg(format!("{}:{}", file_path.display(), line_num))
        .spawn()
        .context("Failed to open VS Code (is `code` on PATH?)")?;
    Ok(())
}

pub fn external_http_target(url: &str) -> Result<String, String> {
    let parsed = url::Url::parse(url.trim()).map_err(|e| format!("not a web address: {e}"))?;
    match parsed.scheme() {
        "http" | "https" if parsed.host_str().is_some() => Ok(parsed.to_string()),
        scheme => Err(format!(
            "only http and https addresses open externally, not {scheme}"
        )),
    }
}

/// Open an http(s) URL in the system default browser (shared by the Tauri
/// command and the nav policy).
pub fn open_external_url(url: &str) -> Result<(), String> {
    let url = external_http_target(url)?;
    let result = if cfg!(target_os = "macos") {
        Command::new("open").arg(&url).spawn()
    } else if cfg!(target_os = "linux") {
        Command::new("xdg-open").arg(&url).spawn()
    } else {
        Command::new("explorer").arg(&url).spawn()
    };
    result.map(|_| ()).map_err(|e| e.to_string())
}

/// Reveal `target` in the system file manager.
pub fn reveal_folder(target: &Path) -> Result<(), String> {
    let result = if cfg!(target_os = "macos") {
        Command::new("open").arg(target).spawn()
    } else if cfg!(target_os = "linux") {
        Command::new("xdg-open").arg(target).spawn()
    } else {
        Command::new("explorer").arg(target).spawn()
    };
    result.map(|_| ()).map_err(|e| e.to_string())
}

/// Reveal `target` in the system file manager, selecting it where supported.
pub fn reveal_path(target: &Path) -> Result<(), String> {
    let result = if cfg!(target_os = "macos") {
        Command::new("open").arg("-R").arg(target).spawn()
    } else if cfg!(target_os = "linux") {
        let parent = target.parent().unwrap_or(target);
        Command::new("xdg-open").arg(parent).spawn()
    } else {
        let arg = format!("/select,{}", target.display());
        Command::new("explorer").arg(arg).spawn()
    };
    result.map(|_| ()).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn web_addresses_pass_and_are_normalised() {
        assert_eq!(
            external_http_target(" http://localhost:5173/a?x=1 "),
            Ok("http://localhost:5173/a?x=1".to_string())
        );
        assert!(external_http_target("https://example.com").is_ok());
    }

    #[test]
    fn anything_else_is_refused_before_a_launcher_runs() {
        for url in [
            "file:///etc/passwd",
            "javascript:alert(1)",
            "vscode://open",
            "calc.exe",
            "",
            "http://",
        ] {
            assert!(external_http_target(url).is_err(), "{url}");
            assert!(open_external_url(url).is_err(), "{url}");
        }
    }
}
