//! OS handoffs that are not agent runs: the clipboard, the editor and the
//! uninstall helper's detached shell.
//!
//! `er::agent_spawn` treats this module as the engine's one place to launch a
//! program other than an agent. Every call is a user-visible handoff, so it
//! takes no agent slot.

use std::ffi::OsString;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

use anyhow::Context;

pub fn copy_to_clipboard(text: &str) -> anyhow::Result<()> {
    let (cmd, args): (&str, &[&str]) = if cfg!(target_os = "macos") {
        ("pbcopy", &[])
    } else if cfg!(target_os = "windows") {
        ("clip", &[])
    } else {
        let wayland =
            std::env::var_os("WAYLAND_DISPLAY").is_some_and(|display| !display.is_empty());
        linux_clipboard_tool(wayland, is_installed)
            .context("No clipboard tool found: install wl-clipboard, xclip or xsel")?
    };

    let mut child = Command::new(cmd)
        .args(args)
        .stdin(Stdio::piped())
        .spawn()
        .with_context(|| format!("Failed to open clipboard command {cmd}"))?;

    if let Some(ref mut stdin) = child.stdin {
        stdin.write_all(text.as_bytes())?;
    }

    child.wait().context("Clipboard command failed")?;
    Ok(())
}

fn linux_clipboard_tool(
    wayland: bool,
    installed: impl Fn(&str) -> bool,
) -> Option<(&'static str, &'static [&'static str])> {
    const WAYLAND: (&str, &[&str]) = ("wl-copy", &[]);
    const X11: [(&str, &[&str]); 2] = [
        ("xclip", &["-selection", "clipboard"]),
        ("xsel", &["--clipboard", "--input"]),
    ];
    wayland
        .then_some(WAYLAND)
        .into_iter()
        .chain(X11)
        .find(|(tool, _)| installed(tool))
}

fn is_installed(tool: &str) -> bool {
    Command::new("which")
        .arg(tool)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

const WINDOWED_EDITORS: [&str; 23] = [
    "atom",
    "bbedit",
    "clion",
    "codium",
    "gedit",
    "goland",
    "gvim",
    "idea",
    "kate",
    "mate",
    "mvim",
    "notepad",
    "notepad++",
    "nova",
    "phpstorm",
    "pycharm",
    "rubymine",
    "rustrover",
    "subl",
    "vscodium",
    "webstorm",
    "windsurf",
    "xed",
];

pub struct EditorCommand {
    program: String,
    args: Vec<OsString>,
    takes_terminal: bool,
}

impl EditorCommand {
    pub fn from_env(repo_root: &str, file_path: &Path, line: usize) -> Self {
        let editor = std::env::var("EDITOR").unwrap_or_default();
        Self::new(&editor, repo_root, file_path, line)
    }

    fn new(editor: &str, repo_root: &str, file_path: &Path, line: usize) -> Self {
        let mut words = editor_words(editor).into_iter();
        let program = words.next().unwrap_or_else(|| "code".to_string());
        let mut args: Vec<OsString> = words.map(OsString::from).collect();
        let name = Path::new(&program)
            .file_stem()
            .map(|name| name.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        let at_line = format!("{}:{line}", file_path.display());
        let takes_terminal = if name.contains("code") || name.contains("cursor") {
            args.extend([repo_root.into(), "-g".into(), at_line.into()]);
            false
        } else if name.contains("zed") {
            args.extend([repo_root.into(), at_line.into()]);
            false
        } else {
            args.extend([format!("+{line}").into(), file_path.into()]);
            !WINDOWED_EDITORS.contains(&name.as_str())
        };
        Self {
            program,
            args,
            takes_terminal,
        }
    }

    pub const fn takes_terminal(&self) -> bool {
        self.takes_terminal
    }

    pub fn spawn(&self) -> anyhow::Result<()> {
        anyhow::ensure!(
            !self.takes_terminal,
            "$EDITOR {} runs in a terminal, so it cannot open here: set $EDITOR to an editor with its own window",
            self.program
        );
        Command::new(&self.program)
            .args(&self.args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .with_context(|| self.not_opened())?;
        Ok(())
    }

    pub fn run(&self) -> anyhow::Result<()> {
        let status = Command::new(&self.program)
            .args(&self.args)
            .status()
            .with_context(|| self.not_opened())?;
        anyhow::ensure!(status.success(), "{} ended with {status}", self.program);
        Ok(())
    }

    fn not_opened(&self) -> String {
        format!("Failed to open editor {}", self.program)
    }
}

fn editor_words(editor: &str) -> Vec<String> {
    let editor = editor.trim();
    if er_store::mtime::modified(Path::new(editor)).is_some() {
        return vec![editor.to_string()];
    }
    split_words(editor).unwrap_or_else(|| vec![editor.to_string()])
}

fn split_words(text: &str) -> Option<Vec<String>> {
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    let mut quote = None;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        let escapes = |next: &char| matches!(next, '"' | '\'' | '\\') || next.is_whitespace();
        match c {
            _ if quote == Some(c) => quote = None,
            '\\' if quote != Some('\'') && chars.peek().is_some_and(escapes) => {
                word.get_or_insert_default().extend(chars.next());
            }
            '"' | '\'' if quote.is_none() => {
                quote = Some(c);
                word.get_or_insert_default();
            }
            _ if quote.is_none() && c.is_whitespace() => words.extend(word.take()),
            _ => word.get_or_insert_default().push(c),
        }
    }
    words.extend(word);
    quote.is_none().then_some(words)
}

pub fn open_editor(repo_root: &str, file_path: &Path, line: usize) -> anyhow::Result<()> {
    EditorCommand::from_env(repo_root, file_path, line).spawn()
}

#[cfg(unix)]
pub fn spawn_deferred_removal_sh(script: &str) -> std::io::Result<()> {
    Command::new("sh")
        .arg("-c")
        .arg(format!("( {script} ) >/dev/null 2>&1 &"))
        .spawn()?;
    Ok(())
}

#[cfg(windows)]
pub fn spawn_deferred_removal_powershell(script: &str) -> std::io::Result<()> {
    Command::new("powershell")
        .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", script])
        .spawn()?;
    Ok(())
}

/// The process start time used to tell a reused PID apart, on unix.
#[cfg(unix)]
pub fn process_start_token(pid: u32) -> Option<String> {
    let output = Command::new("ps")
        .args(["-p", &pid.to_string(), "-o", "lstart="])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let s = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if s.is_empty() {
        None
    } else {
        Some(s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn command(editor: &str) -> (String, Vec<String>, bool) {
        let command = EditorCommand::new(editor, "/repo", Path::new("/repo/src/a b.rs"), 7);
        let args = command.args.iter();
        let args = args.map(|arg| arg.to_string_lossy().into_owned()).collect();
        (command.program, args, command.takes_terminal)
    }

    #[test]
    fn an_editor_with_arguments_is_a_program_and_its_arguments() {
        let opened = ["/repo", "-g", "/repo/src/a b.rs:7"];
        let (program, args, takes_terminal) = command("code --wait");
        assert_eq!(program, "code");
        assert_eq!(args, [&["--wait"], opened.as_slice()].concat());
        assert!(!takes_terminal);

        for unset in ["", "  "] {
            let (program, args, _) = command(unset);
            assert_eq!(
                (program.as_str(), args.as_slice()),
                ("code", &opened.map(String::from)[..])
            );
        }

        let (program, args, takes_terminal) = command("nvim -u 'my init.lua' --cmd \"set nu\"");
        assert_eq!(program, "nvim");
        assert_eq!(
            args,
            [
                "-u",
                "my init.lua",
                "--cmd",
                "set nu",
                "+7",
                "/repo/src/a b.rs"
            ]
        );
        assert!(takes_terminal);
    }

    #[test]
    fn only_the_program_name_says_whether_the_editor_has_a_window() {
        for windowed in [
            "code-insiders",
            "cursor",
            "zed --wait",
            "gvim -f",
            "/opt/bin/subl",
        ] {
            assert!(!command(windowed).2, "{windowed} has its own window");
        }
        for terminal in ["vim", "nano", "hx", "emacs -nw", "/home/me/code/bin/nvim"] {
            assert!(command(terminal).2, "{terminal} needs the terminal");
        }
    }

    #[test]
    fn a_terminal_editor_is_refused_rather_than_started_without_a_terminal() {
        for terminal in ["vim", "nano", "hx", "emacs -nw"] {
            let editor = EditorCommand::new(terminal, "/repo", Path::new("/repo/a.rs"), 1);
            let error = editor.spawn().unwrap_err().to_string();
            assert!(error.contains("runs in a terminal"), "{terminal}: {error}");
        }
    }

    #[test]
    fn linux_copies_with_the_first_clipboard_tool_installed() {
        let only = |tools: &'static [&'static str]| move |tool: &str| tools.contains(&tool);
        let tool =
            |wayland, installed| linux_clipboard_tool(wayland, installed).map(|(tool, _)| tool);
        assert_eq!(tool(true, only(&["wl-copy", "xclip"])), Some("wl-copy"));
        assert_eq!(tool(false, only(&["wl-copy", "xclip"])), Some("xclip"));
        assert_eq!(tool(true, only(&["xsel"])), Some("xsel"));
        assert_eq!(tool(true, only(&[])), None);
    }

    #[test]
    fn a_path_with_a_space_opens_quoted_escaped_or_bare() {
        let dir = tempfile::tempdir().unwrap();
        let editor = dir.path().join("my vim");
        std::fs::write(&editor, "").unwrap();
        let path = editor.to_str().unwrap();
        for editor in [
            path.to_string(),
            format!("'{path}'"),
            path.replace(' ', "\\ "),
        ] {
            assert_eq!(command(&editor).0, path, "{editor}");
        }
        assert_eq!(command("vim 'open").0, "vim 'open");
    }
}
