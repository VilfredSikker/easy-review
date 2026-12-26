//! The working-tree keys (P69.1): a refusal shows the port's message, and
//! stage, commit and the Git hub draw and write as their parity goldens hold.

use er_service::test_support::{er_core, er_store};
use std::path::Path;
use std::process::Command as Git;
use std::time::{Duration, Instant};

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use er_core::tab_identity::DiffMode;
use er_service::Command;

use super::parity::assert_frame;
use super::parity::assert_json;
use super::shell::Shell;
use super::startup::Args;
use super::tests::{
    fixture, git, key, loaded, path_of, settle, shell, shell_frame, without_review_row, WAIT,
};
use super::tui_view::Mode;
use crate::ui::highlight::Highlighter;

pub(super) fn to_mode(shell: &mut Shell, mode: DiffMode) {
    let tabs = shell.host().registry().tabs_view();
    let entry = tabs.active_entry().unwrap_or_else(|| panic!("no tab"));
    let command = Command::SetDiffMode {
        key: entry.key,
        mode,
        pr_number: None,
    };
    let reply = shell
        .host()
        .post(&entry.descriptor.workspace_key(), command)
        .recv_timeout(WAIT);
    assert!(matches!(reply, Ok(Ok(_))), "{reply:?}");
    settle(shell, |shell| {
        shell
            .active_content()
            .is_some_and(|content| content.tab.mode == mode)
    });
}

fn notice(shell: &Shell) -> String {
    shell.view().notification.clone().unwrap_or_default()
}

fn expire(shell: &mut Shell) {
    // Drawn first, as the loop draws each frame: a refusal holds until then.
    shell_frame(shell, &mut Highlighter::new());
    shell.tick(Instant::now() + Duration::from_secs(60));
}

// The lint gate reads this file alone, without the module's `cfg(test)`.
#[cfg(test)]
fn porcelain(dir: &Path) -> String {
    let out = Git::new("git")
        .args(["status", "--porcelain"])
        .current_dir(dir)
        .output()
        .unwrap_or_else(|e| panic!("{e}"));
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn edited_fixture() -> tempfile::TempDir {
    let repo = fixture(2);
    for (name, value) in [
        ("user.name", "t"),
        ("user.email", "t@t"),
        ("commit.gpgsign", "false"),
    ] {
        git(repo.path(), &["config", name, value]);
    }
    for idx in 0..2 {
        let path = repo.path().join(format!("src/f{idx:03}.rs"));
        std::fs::write(path, format!("let edited_{idx} = {idx};\n"))
            .unwrap_or_else(|e| panic!("{e}"));
    }
    repo
}

#[test]
fn a_refused_push_shows_the_ports_message() {
    let repo = fixture(1);
    let storage = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let args = Args {
        paths: vec![path_of(&repo)],
        ..Args::default()
    };
    er_store::root::with_process_test_storage_root(storage.path(), || {
        let mut shell = shell(&args, storage.path());
        settle(&mut shell, loaded);
        to_mode(&mut shell, DiffMode::Staged);
        expire(&mut shell);

        shell.handle_key(KeyEvent::new(KeyCode::Char('p'), KeyModifiers::CONTROL));
        shell.handle_key(key(KeyCode::Char('y')));
        settle(&mut shell, |shell| shell.in_flight() == 0);
        let shown = notice(&shell);
        assert!(
            shown.starts_with("Push failed: git push failed"),
            "{shown:?}"
        );

        expire(&mut shell);
        let typed = |shell: &Shell| {
            let active = shell.host().registry().tabs_view().active;
            let state = active.and_then(|key| shell.view().tab(key));
            state.map(|state| state.commit_input.clone())
        };
        for code in [KeyCode::Char('c'), KeyCode::Char('m'), KeyCode::Enter] {
            shell.handle_key(key(code));
        }
        shell.handle_key(key(KeyCode::Char('x')));
        assert_eq!(
            typed(&shell).as_deref(),
            Some("m"),
            "an edit landed in flight"
        );
        settle(&mut shell, |shell| !notice(shell).is_empty());
        let shown = notice(&shell);
        assert!(shown.starts_with("git commit failed"), "{shown:?}");
        assert_eq!(shell.view().input_mode, Mode::Commit);
        assert_eq!(
            typed(&shell).as_deref(),
            Some("m"),
            "the refused commit lost its text"
        );
    });
}

#[cfg(unix)]
#[test]
fn a_second_push_waits_for_the_first() {
    use std::os::unix::fs::PermissionsExt;

    let repo = fixture(1);
    let origin = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    git(origin.path(), &["init", "-q", "--bare"]);
    git(repo.path(), &["remote", "add", "origin", &path_of(&origin)]);
    git(repo.path(), &["push", "-q", "-u", "origin", "feature"]);
    let hook = repo.path().join(".git/hooks/pre-push");
    let script = "#!/bin/sh\necho run >> .git/runs\nn=0\nwhile [ ! -e .git/release ] && [ $n -lt 400 ]; do sleep 0.02; n=$((n+1)); done\n";
    std::fs::write(&hook, script).unwrap_or_else(|e| panic!("{e}"));
    std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755))
        .unwrap_or_else(|e| panic!("{e}"));
    let runs = || {
        let log = std::fs::read_to_string(repo.path().join(".git/runs"));
        log.map_or(0, |log| log.lines().count())
    };
    let storage = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let args = Args {
        paths: vec![path_of(&repo)],
        ..Args::default()
    };
    er_store::root::with_process_test_storage_root(storage.path(), || {
        let mut shell = shell(&args, storage.path());
        settle(&mut shell, loaded);
        to_mode(&mut shell, DiffMode::Staged);
        settle(&mut shell, |shell| shell.in_flight() == 0);
        expire(&mut shell);
        let push = |shell: &mut Shell| {
            shell.handle_key(KeyEvent::new(KeyCode::Char('p'), KeyModifiers::CONTROL));
            shell.handle_key(key(KeyCode::Char('y')));
        };

        push(&mut shell);
        let first = notice(&shell);
        settle(&mut shell, |_| runs() == 1);
        push(&mut shell);
        let second = notice(&shell);
        let sent = shell.in_flight();
        std::fs::write(repo.path().join(".git/release"), "").unwrap_or_else(|e| panic!("{e}"));
        settle(&mut shell, |shell| shell.in_flight() == 0);

        assert_eq!((sent, runs()), (1, 1), "a second push ran beside the first");
        assert_eq!(first, "Pushing...");
        assert_eq!(second, "A push is already running");
        assert_eq!(notice(&shell), "Pushed!");

        push(&mut shell);
        settle(&mut shell, |shell| shell.in_flight() == 0);
        assert_eq!(notice(&shell), "Pushed!", "a finished push blocks the next");
    });
}

#[test]
fn a_stage_writes_and_draws_like_the_app() {
    let _golden = super::parity::guard();
    let repo = edited_fixture();
    let storage = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let path = path_of(&repo);
    er_store::root::with_process_test_storage_root(storage.path(), || {
        let args = Args {
            paths: vec![path.clone()],
            ..Args::default()
        };
        let mut shell = shell(&args, storage.path());
        settle(&mut shell, loaded);
        to_mode(&mut shell, DiffMode::Unstaged);
        shell.handle_key(key(KeyCode::Char('s')));
        settle(&mut shell, |shell| !notice(shell).is_empty());
        assert_json("index", &porcelain(repo.path()));
        let mut hl = Highlighter::new();
        assert_frame("staged", &shell_frame(&mut shell, &mut hl));
    });
}

#[test]
fn a_commit_draws_like_the_app() {
    let _golden = super::parity::guard();
    let repo = edited_fixture();
    git(repo.path(), &["add", "src/f000.rs"]);
    let storage = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let path = path_of(&repo);
    er_store::root::with_process_test_storage_root(storage.path(), || {
        let args = Args {
            paths: vec![path.clone()],
            ..Args::default()
        };
        let mut shell = shell(&args, storage.path());
        settle(&mut shell, loaded);
        to_mode(&mut shell, DiffMode::Staged);
        expire(&mut shell);
        let mut hl = Highlighter::new();
        assert_frame("staged", &shell_frame(&mut shell, &mut hl));

        for code in [KeyCode::Char('c'), KeyCode::Char('o'), KeyCode::Char('k')] {
            shell.handle_key(key(code));
        }
        assert_frame("typing", &shell_frame(&mut shell, &mut hl));

        shell.handle_key(key(KeyCode::Enter));
        settle(&mut shell, |shell| notice(shell).starts_with("Committed!"));
        assert_frame("committed", &shell_frame(&mut shell, &mut hl));
    });
}

#[test]
fn the_git_hub_draws_like_the_app() {
    let _golden = super::parity::guard();
    let repo = fixture(1);
    let storage = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let path = path_of(&repo);
    er_store::root::with_process_test_storage_root(storage.path(), || {
        let args = Args {
            paths: vec![path.clone()],
            ..Args::default()
        };
        let mut shell = shell(&args, storage.path());
        settle(&mut shell, loaded);
        let mut hl = Highlighter::new();
        for code in [KeyCode::Char('g'), KeyCode::Char('j')] {
            shell.handle_key(key(code));
            without_review_row(&mut shell);
            let step = format!("{code:?}");
            assert_frame(&step, &shell_frame(&mut shell, &mut hl));
        }
    });
}
