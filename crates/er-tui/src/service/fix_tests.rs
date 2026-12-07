use er_service::test_support::{er_core, er_store};
use std::path::Path;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use er_core::review::ErReview;
use er_core::tab_identity::DiffMode;
use er_store::sidecar_fixtures::write_sidecar_json;

use super::findings_tests::seed_shell;
use super::shell::Shell;
use super::tests::{fixture, key, loaded, path_of, settle, shell};
use super::threads_tests::{active_key, args, er_dir, settle_replies, state};
use super::tui_view::{Ask, Mode};
use super::worktree_tests::to_mode;

const EDITED: &str = "let changed_3 = 3; // edited\nlet line_4 = 4;";

fn seed_fix(dir: &str, hash: &str) {
    let dir = Path::new(dir);
    std::fs::create_dir_all(dir).unwrap_or_else(|e| panic!("{e}"));
    write_sidecar_json::<ErReview>(
        dir,
        serde_json::json!({"version": 1, "diff_hash": hash, "files": {
            "src/f000.rs": {"risk": "high", "findings": [
                {"id": "fix", "severity": "medium", "title": "Has a fix", "hunk_index": 0,
                 "line_start": 4, "confidence": "informational",
                 "existing_code": EDITED, "improved_code": "let fixed_3 = 3;"},
                {"id": "prose", "severity": "medium", "title": "Prose only", "hunk_index": 1,
                 "line_start": 31, "confidence": "informational"}
            ]}
        }}),
    );
}

fn focused(shell: &Shell) -> Option<String> {
    state(shell, active_key(shell)).focused_finding_id.clone()
}

fn focus(shell: &mut Shell, id: &str) {
    for _ in 0..4 {
        if focused(shell).as_deref() == Some(id) {
            return;
        }
        shell.handle_key(KeyEvent::new(KeyCode::Char('k'), KeyModifiers::CONTROL));
    }
    panic!("never focused {id}: {:?}", focused(shell));
}

fn fixed_records(dir: &str) -> usize {
    let Ok(text) = std::fs::read_to_string(Path::new(dir).join("finding-dispositions.json")) else {
        return 0;
    };
    text.matches("\"fixed\"").count()
}

#[test]
fn apply_key_opens_confirm_only_with_an_applicable_fix() {
    let repo = fixture(1);
    super::tests::git(repo.path(), &["reset", "-q", "HEAD~1"]);
    let file = repo.path().join("src/f000.rs");
    let storage = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    er_store::root::with_process_test_storage_root(storage.path(), || {
        let mut shell = shell(&args(vec![path_of(&repo)]), storage.path());
        settle(&mut shell, loaded);
        to_mode(&mut shell, DiffMode::Unstaged);
        seed_shell(&mut shell, seed_fix);
        let before = std::fs::read_to_string(&file).unwrap_or_else(|e| panic!("{e}"));

        focus(&mut shell, "prose");
        shell.handle_key(key(KeyCode::Char('I')));
        assert_eq!(shell.view().input_mode, Mode::Normal);

        focus(&mut shell, "fix");
        shell.handle_key(key(KeyCode::Char('I')));
        assert_eq!(shell.view().input_mode, Mode::Confirm(Ask::ApplyFix));
        shell.handle_key(key(KeyCode::Char('n')));
        assert_eq!(shell.view().input_mode, Mode::Normal);
        shell.handle_key(key(KeyCode::Char('I')));
        shell.handle_key(key(KeyCode::Esc));
        assert_eq!(shell.view().input_mode, Mode::Normal);
        assert_eq!(state(&shell, active_key(&shell)).applying_fix, None);
        settle_replies(&mut shell);
        let unchanged = std::fs::read_to_string(&file).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(unchanged, before, "a cancelled confirm wrote");

        shell.handle_key(key(KeyCode::Char('I')));
        shell.handle_key(key(KeyCode::Char('y')));
        settle_replies(&mut shell);

        let after = std::fs::read_to_string(&file).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            after,
            before.replace(&format!("{EDITED}\n"), "let fixed_3 = 3;\n")
        );
        assert_eq!(fixed_records(&er_dir(&shell)), 1);
    });
}
