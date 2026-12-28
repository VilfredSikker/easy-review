use er_service::test_support::{er_git, er_github, er_store};
use std::time::{Duration, Instant};

use crossterm::event::KeyCode;

use super::parity::assert_frame;
use super::parity::assert_json;
use super::shell::Shell;
use super::startup::Args;
use super::tests::{
    fixture, key, loaded, path_of, rows, save_session_of, service_sources, settle, shell,
    shell_frame,
};
use super::tui_view::TabViewState;
use crate::ui::highlight::Highlighter;

fn step(shell: &mut Shell, hl: &mut Highlighter, code: KeyCode) {
    shell.tick(Instant::now() + Duration::from_secs(60));
    shell.handle_key(key(code));
    settle(shell, |shell| shell.in_flight() == 0);
    let frame = shell_frame(shell, hl);
    assert_frame(&format!("{code:?}"), &frame);
}

fn steps(shell: &mut Shell, hl: &mut Highlighter, codes: &[KeyCode]) {
    for &code in codes {
        step(shell, hl, code);
    }
}

fn typed(text: &str) -> Vec<KeyCode> {
    text.chars().map(KeyCode::Char).collect()
}

fn state(shell: &Shell) -> &TabViewState {
    let key = shell.host().registry().tabs_view().active;
    key.and_then(|key| shell.view().tab(key))
        .unwrap_or_else(|| panic!("no view state"))
}

fn start(path: &str, storage: &std::path::Path, filter: Option<&str>) -> Shell {
    let args = Args {
        paths: vec![path.to_string()],
        filter: filter.map(String::from),
        ..Args::default()
    };
    let mut shell = shell(&args, storage);
    settle(&mut shell, loaded);
    shell
}

fn both(storage: &std::path::Path, run: impl FnOnce(&mut Shell, &mut Highlighter)) {
    let flag_repo = fixture(3);
    er_store::root::with_process_test_storage_root(storage, || {
        let mut shell = start(&path_of(&flag_repo), storage, None);
        run(&mut shell, &mut Highlighter::new());
    });
}

#[test]
fn filter_keys_and_history_match_the_app() {
    let _golden = super::parity::guard();
    let storage = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    both(storage.path(), |shell, hl| {
        let mut codes = vec![KeyCode::Char('f')];
        codes.extend(typed("-f000"));
        codes.extend([KeyCode::Enter, KeyCode::Char('F'), KeyCode::Char('j')]);
        codes.extend([KeyCode::Enter, KeyCode::Char('F'), KeyCode::Char('j')]);
        steps(shell, hl, &codes);
        assert_json("history", &state(shell).filter_history);
        steps(shell, hl, &[KeyCode::Esc, KeyCode::Esc]);
        assert_json("expr", &state(shell).filter_expr);
        assert_json("history", &state(shell).filter_history);
    });
}

#[test]
fn search_keys_match_the_app() {
    let _golden = super::parity::guard();
    let storage = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    both(storage.path(), |shell, hl| {
        let codes = [
            KeyCode::Char('/'),
            KeyCode::Char('2'),
            KeyCode::Enter,
            KeyCode::Esc,
            KeyCode::Char('/'),
            KeyCode::Char('1'),
            KeyCode::Esc,
        ];
        steps(shell, hl, &codes);
    });
}

#[test]
fn the_filtered_count_draws_like_the_app() {
    let _golden = super::parity::guard();
    let storage = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    both(storage.path(), |shell, hl| {
        let mut codes = vec![KeyCode::Char(' '), KeyCode::Char('f')];
        codes.extend(typed("-f000"));
        codes.push(KeyCode::Enter);
        steps(shell, hl, &codes);
        let top = rows(&shell_frame(shell, hl))[1].clone();
        assert!(top.contains("0/2 · 1/3 reviewed"), "{top}");
    });
}

#[test]
fn a_kind_filter_reads_the_repo_tables() {
    let _golden = super::parity::guard();
    let flag_repo = fixture(3);
    let storage = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let flag_path = path_of(&flag_repo);
    let git = er_github::ports::Ports::cli().git;
    let slug = er_git::slug::rules_key(&*git, &flag_path, None);
    let config = format!("[file_kinds.\"{slug}\"]\n\"src/f001.rs\" = \"test\"\n");
    std::fs::write(storage.path().join("config.toml"), config).unwrap_or_else(|e| panic!("{e}"));
    er_store::root::with_process_test_storage_root(storage.path(), || {
        let mut shell = start(&flag_path, storage.path(), None);
        let mut hl = Highlighter::new();
        let mut codes = vec![KeyCode::Char('f')];
        codes.extend(typed("-kind:test"));
        codes.push(KeyCode::Enter);
        steps(&mut shell, &mut hl, &codes);
        let listed = rows(&shell_frame(&mut shell, &mut hl)).join("\n");
        assert!(!listed.contains("f001.rs"), "{listed}");
    });
}

#[test]
fn a_start_filter_yields_to_a_saved_one_like_the_app() {
    let _golden = super::parity::guard();
    for saved in [false, true] {
        let flag_repo = fixture(3);
        let storage = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let flag_path = path_of(&flag_repo);
        er_store::root::with_process_test_storage_root(storage.path(), || {
            if saved {
                let first = start(&flag_path, storage.path(), None);
                save_session_of(&first, |session| {
                    session.filter_expr = "f002".into();
                    session.filter_history = vec!["f002".into(), "old".into()];
                });
                drop(first);
            }
            let mut shell = start(&flag_path, storage.path(), Some("f001"));
            let mut hl = Highlighter::new();
            assert_frame("start", &shell_frame(&mut shell, &mut hl));
            let restored = if saved { "f002" } else { "f001" };
            assert_eq!(state(&shell).filter_expr, restored);
            assert_json("expr", &state(&shell).filter_expr);
            assert_json("history", &state(&shell).filter_history);
        });
    }
}

#[test]
fn a_search_that_hides_a_watched_file_snaps_like_the_app() {
    let _golden = super::parity::guard();
    let storage = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let repo = super::watched_tests::watched_repo(storage.path());
    let path = path_of(&repo);
    er_store::root::with_process_test_storage_root(storage.path(), || {
        let mut shell = super::watched_tests::start(&path, storage.path());
        let mut codes = vec![KeyCode::Char('k'), KeyCode::Char('/')];
        codes.extend(typed("f000"));
        for code in codes {
            shell.handle_key(key(code));
        }
        assert!(state(&shell).watched.selected.is_some(), "k left the diff");
        let mut hl = Highlighter::new();
        step(&mut shell, &mut hl, KeyCode::Enter);
        assert_eq!(state(&shell).watched.selected, None);
    });
}

#[test]
fn the_filter_runs_on_the_view_state() {
    let banned = [
        "apply_filter_expr",
        "filter_rules",
        "snap_to_visible",
        ".tab().",
        "tab_mut().",
    ];
    for (name, text) in &service_sources() {
        let flat: String = text.split_whitespace().collect();
        for needle in banned {
            assert!(!flat.contains(needle), "{name} names {needle}");
        }
    }
}

#[test]
fn a_filter_segment_that_does_not_read_is_named_in_the_notice() {
    let storage = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let repo = fixture(3);
    er_store::root::with_process_test_storage_root(storage.path(), || {
        let mut shell = start(&path_of(&repo), storage.path(), None);
        let mut codes = vec![KeyCode::Char('f')];
        codes.extend(typed("kind:bogus,f00"));
        codes.push(KeyCode::Enter);
        for code in codes {
            shell.handle_key(key(code));
            settle(&mut shell, |shell| shell.in_flight() == 0);
        }
        let notice = shell.view().notification.clone().unwrap_or_default();
        assert!(notice.ends_with(" · not read: kind:bogus"), "{notice}");
        assert!(notice.starts_with("Filter: kind:bogus,f00 ("), "{notice}");
    });
}
