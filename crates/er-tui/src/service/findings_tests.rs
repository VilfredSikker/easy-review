//! The findings (P72.1): the AI Summary panel and its checklist toggle, the
//! finding focus, and the finding reply draw and act from the published AI
//! state. The finding steps skip what the Gate hides.

use er_service::test_support::{er_core, er_store};
use std::path::Path;
use std::time::{Duration, Instant};

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use er_core::annotations::ErGithubComments;
use er_core::checklist::ErChecklist;
use er_core::review::ErReview;
use er_store::sidecar_fixtures::{read_sidecar, write_sidecar_json};

use super::parity::assert_frame;
use super::parity::assert_json;
use super::shell::Shell;
use super::tests::{
    fixture, key, loaded, path_of, service_sources, settle, settle_within, shell, shell_frame,
};
use super::threads_tests::{
    active_key, args, both_on, draft_text, er_dir, settle_replies, state, step, type_text,
};
use super::tui_view::Mode;
use crate::ui::highlight::Highlighter;

fn ctrl(c: char) -> KeyEvent {
    KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL)
}

fn finding(id: &str, hunk: usize, line: usize, confidence: &str) -> serde_json::Value {
    serde_json::json!({
        "id": id, "severity": "medium", "title": format!("Finding {id}"),
        "hunk_index": hunk, "line_start": line, "confidence": confidence
    })
}

fn write_review(dir: &str, hash: &str, files: serde_json::Value) {
    let dir = Path::new(dir);
    std::fs::create_dir_all(dir).unwrap_or_else(|e| panic!("{e}"));
    write_sidecar_json::<ErReview>(
        dir,
        serde_json::json!({"version": 1, "diff_hash": hash, "files": files}),
    );
}

fn seed_summary(dir: &str, hash: &str, checked: bool) {
    write_review(
        dir,
        hash,
        serde_json::json!({
            "src/f000.rs": {"risk": "high", "findings": [finding("f1", 0, 4, "informational")]},
            "src/f001.rs": {"risk": "medium", "findings": []},
            "src/f002.rs": {"risk": "low", "findings": [finding("f2", 1, 31, "informational")]}
        }),
    );
    let dir = Path::new(dir);
    std::fs::write(dir.join("summary.md"), "Reads the audience early.\n")
        .unwrap_or_else(|e| panic!("{e}"));
    let item = |id: &str, file: &str, checked: bool| {
        serde_json::json!({
            "id": id, "text": format!("Check {id}"), "checked": checked,
            "related_files": [file]
        })
    };
    let items = [
        item("c1", "src/f000.rs", checked),
        item("c2", "src/f002.rs", false),
        item("c3", "src/f001.rs", true),
    ];
    write_sidecar_json::<ErChecklist>(
        dir,
        serde_json::json!({"version": 1, "diff_hash": hash, "items": items}),
    );
}

fn seed_findings(dir: &str, hash: &str) {
    write_review(
        dir,
        hash,
        serde_json::json!({
            "src/f000.rs": {"risk": "high", "findings": [
                finding("f1", 0, 4, "informational"),
                finding("f2", 1, 31, "informational")
            ]},
            "src/f001.rs": {"risk": "medium", "findings": [finding("f3", 0, 4, "informational")]}
        }),
    );
}

fn seed_gated(dir: &str, hash: &str) {
    write_review(
        dir,
        hash,
        serde_json::json!({
            "src/f000.rs": {"risk": "high", "findings": [
                finding("low", 0, 4, "informational"),
                finding("kept", 0, 5, "tentative"),
                finding("sure", 1, 31, "confirmed")
            ]}
        }),
    );
}

/// Seeds the shell's active tab with `seed`, and waits for its AI section
/// to move, on a clock the reload tick runs on.
pub(super) fn seed_shell(shell: &mut Shell, seed: impl Fn(&str, &str)) {
    let before = shell
        .active_content()
        .unwrap_or_else(|| panic!("no content"));
    seed(&before.context.er_dir, &before.context.branch_diff_hash);
    let moved = |shell: &Shell| {
        shell
            .active_content()
            .is_some_and(|now| now.ai.revision > before.ai.revision)
    };
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut ahead = 3600;
    while !moved(shell) && Instant::now() < deadline {
        ahead += 1;
        shell.tick(Instant::now() + Duration::from_secs(ahead));
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(moved(shell), "the seeded sidecars never reached the shell");
    super::tests::let_the_reload_notice_go(shell);
}

fn checked_flags(dir: &str) -> Vec<bool> {
    read_sidecar::<ErChecklist>(Path::new(dir))
        .items
        .iter()
        .map(|item| item.checked)
        .collect()
}

#[test]
fn the_ai_summary_panel_draws_and_acts_like_the_app() {
    let _golden = super::parity::guard();
    let flag_repo = fixture(3);
    let storage = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    er_store::root::with_process_test_storage_root(storage.path(), || {
        let mut shell = both_on(&flag_repo, storage.path());
        seed_shell(&mut shell, |dir, hash| {
            seed_summary(dir, hash, false);
        });
        let mut hl = Highlighter::new();
        let codes = [
            KeyCode::Char('p'),
            KeyCode::Char('p'),
            KeyCode::Tab,
            KeyCode::Char('k'),
            KeyCode::Char('k'),
            KeyCode::Char('j'),
            // Space on the files column writes nothing.
            KeyCode::Char(' '),
            KeyCode::Tab,
            KeyCode::Char('k'),
            KeyCode::Char(' '),
            KeyCode::Char('d'),
            KeyCode::Char('u'),
            KeyCode::Enter,
            KeyCode::Esc,
        ];
        for code in codes {
            step(&mut shell, &mut hl, key(code));
        }
        let flag_dir = er_dir(&shell);
        assert_eq!(checked_flags(&flag_dir), [false, true, true]);
        assert_json("checked", &checked_flags(&flag_dir));
    });
}

#[test]
fn the_finding_focus_draws_like_the_app() {
    let _golden = super::parity::guard();
    let flag_repo = fixture(520);
    let storage = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    er_store::root::with_process_test_storage_root(storage.path(), || {
        let mut shell = both_on(&flag_repo, storage.path());
        let stub = |shell: &Shell, idx: usize| {
            shell
                .active_content()
                .is_some_and(|content| super::tui_view::is_stub(&content.diff.files[idx]))
        };
        settle_within(&mut shell, Duration::from_secs(5), |shell| !stub(shell, 0));
        seed_shell(&mut shell, seed_findings);
        assert!(stub(&shell, 1), "the second file loaded parsed");
        let mut hl = Highlighter::new();
        let mut keys = vec![ctrl('k'); 3];
        keys.push(ctrl('j'));
        keys.extend(
            [
                KeyCode::Char('p'),
                KeyCode::Tab,
                KeyCode::Char('j'),
                KeyCode::Char('k'),
                KeyCode::Char('k'),
                KeyCode::Enter,
                KeyCode::Tab,
                KeyCode::Esc,
            ]
            .map(key),
        );
        for event in keys {
            step(&mut shell, &mut hl, event);
            if event == ctrl('k') {
                settle_within(&mut shell, Duration::from_secs(5), |shell| !stub(shell, 1));
                let frame = shell_frame(&mut shell, &mut hl);
                assert_frame("parsed", &frame);
            }
        }
    });
}

fn focused(shell: &Shell) -> Option<String> {
    state(shell, active_key(shell)).focused_finding_id.clone()
}

/// With the Gate raised past a finding, Ctrl+j/k and the File panel's j/k
/// never land on it, where the old TUI's Ctrl+k did.
#[test]
fn finding_steps_skip_what_the_gate_hides() {
    let _golden = super::parity::guard();
    let flag_repo = fixture(1);
    let storage = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    er_store::root::with_process_test_storage_root(storage.path(), || {
        let mut shell = both_on(&flag_repo, storage.path());
        seed_shell(&mut shell, seed_gated);
        let mut hl = Highlighter::new();
        step(&mut shell, &mut hl, key(KeyCode::Char('T')));
        let mut flag = Vec::new();
        for _ in 0..3 {
            shell.handle_key(ctrl('k'));
            flag.extend(focused(&shell));
        }
        assert_eq!(flag, ["sure", "kept", "sure"]);

        shell.handle_key(key(KeyCode::Char('p')));
        shell.handle_key(key(KeyCode::Tab));
        let mut panel = Vec::new();
        for _ in 0..3 {
            shell.handle_key(key(KeyCode::Char('j')));
            panel.extend(focused(&shell));
        }
        assert_eq!(panel, ["kept", "sure", "kept"]);
    });
}

/// `r` on a focused finding opens a reply whose submit writes the finding's
/// thread: a root that names the finding under the painted id, then the
/// reply (ruling 5 on #653).
#[test]
fn a_finding_reply_writes_a_root_and_the_reply() {
    let repo = fixture(1);
    let storage = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    er_store::root::with_process_test_storage_root(storage.path(), || {
        let mut shell = shell(&args(vec![path_of(&repo)]), storage.path());
        settle(&mut shell, loaded);
        seed_shell(&mut shell, seed_findings);
        let tab = active_key(&shell);
        shell.handle_key(ctrl('k'));
        shell.handle_key(key(KeyCode::Char('r')));
        assert_eq!(shell.view().input_mode, Mode::Comment);
        type_text(&mut shell, "Looks wrong");
        shell.handle_key(key(KeyCode::Enter));
        let painted = state(&shell, tab).draft.client_id.clone();
        settle_replies(&mut shell);

        let content = shell
            .active_content()
            .unwrap_or_else(|| panic!("no content"));
        let rows =
            read_sidecar::<ErGithubComments>(Path::new(&content.context.comments_dir)).comments;
        let shape: Vec<_> = rows
            .iter()
            .map(|row| {
                (
                    row.comment.as_str(),
                    row.finding_ref.as_deref(),
                    row.in_reply_to.is_some(),
                )
            })
            .collect();
        assert_eq!(
            shape,
            [
                ("Follow-up on this finding.", Some("f2"), false),
                ("Looks wrong", None, true),
            ]
        );
        assert_eq!(Some(&rows[0].id), painted.as_ref());
        assert!(painted.is_some_and(|id| id.starts_with("c-")));
        assert_eq!(rows[1].in_reply_to.as_ref(), Some(&rows[0].id));
        assert_eq!(shell.view().input_mode, Mode::Normal);
        assert_eq!(draft_text(&shell, tab), "");

        // The reply moved the AI section, and the finding is still there, so
        // its focus stays; a review without it drops the focus.
        let mut hl = Highlighter::new();
        shell_frame(&mut shell, &mut hl);
        assert_eq!(focused(&shell).as_deref(), Some("f2"));
        seed_shell(&mut shell, |dir, hash| {
            let only = serde_json::json!({"src/f000.rs": {"risk": "high", "findings": [
                finding("f1", 0, 4, "informational")
            ]}});
            write_review(dir, hash, only);
        });
        shell_frame(&mut shell, &mut hl);
        assert_eq!(focused(&shell), None);
    });
}

#[test]
fn a_checklist_toggle_lands_on_its_tab_with_the_notice_of_the_press() {
    let (first, second) = (fixture(3), fixture(3));
    let storage = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    er_store::root::with_process_test_storage_root(storage.path(), || {
        let mut shell = shell(
            &args(vec![path_of(&first), path_of(&second)]),
            storage.path(),
        );
        settle(&mut shell, loaded);
        seed_shell(&mut shell, |dir, hash| seed_summary(dir, hash, false));
        let a_dir = er_dir(&shell);
        shell.handle_key(key(KeyCode::Char(']')));
        settle(&mut shell, loaded);
        seed_shell(&mut shell, |dir, hash| seed_summary(dir, hash, true));
        let b_dir = er_dir(&shell);
        shell.handle_key(key(KeyCode::Char('[')));
        settle(&mut shell, loaded);

        let codes = [
            KeyCode::Char('p'),
            KeyCode::Char('p'),
            KeyCode::Tab,
            KeyCode::Tab,
            KeyCode::Char(' '),
            KeyCode::Esc,
            KeyCode::Char(']'),
        ];
        for code in codes {
            shell.handle_key(key(code));
        }
        settle_replies(&mut shell);
        assert_eq!(
            shell.view().notification.as_deref(),
            Some(super::findings::checklist_notice(true))
        );
        assert_eq!(checked_flags(&a_dir), [true, false, true]);
        assert_eq!(checked_flags(&b_dir), [true, false, true]);
    });
}

/// No TUI module writes the checklist itself or compares a finding's
/// grade with the Gate: the toggle is the service's, and the Gate's rule is
/// `Finding::passes`.
#[test]
fn findings_keep_the_checklist_write_and_the_gate_rule_out_of_the_tui() {
    let words = [
        "checklist_store",
        "set_checked",
        "toggle_checked",
        "toggle_checklist_item_at",
        "trust_rank(",
    ];
    for (name, text) in &service_sources() {
        let flat: String = text.split_whitespace().collect();
        for word in words {
            assert!(!flat.contains(word), "{name} names {word}");
        }
        for line in text.lines() {
            let code = line.split("//").next().unwrap_or_default();
            let bare = code.replace("=>", "").replace("->", "");
            let compares = ["<", ">", "==", "!="].iter().any(|op| bare.contains(op));
            let gate = ["min_trust", "Confidence::"]
                .iter()
                .any(|word| bare.contains(word));
            assert!(
                !(compares && gate),
                "{name} compares a grade with the Gate: {line}"
            );
        }
    }
}

fn compose_finding_reply(shell: &mut Shell) {
    shell.handle_key(ctrl('k'));
    shell.handle_key(key(KeyCode::Char('r')));
    type_text(shell, "Looks wrong");
}

#[test]
fn enter_while_a_finding_reply_is_in_flight_writes_one_thread() {
    let repo = fixture(1);
    let storage = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    er_store::root::with_process_test_storage_root(storage.path(), || {
        let mut shell = shell(&args(vec![path_of(&repo)]), storage.path());
        settle(&mut shell, loaded);
        seed_shell(&mut shell, seed_findings);
        compose_finding_reply(&mut shell);
        shell.handle_key(key(KeyCode::Enter));
        shell.handle_key(key(KeyCode::Enter));
        settle_replies(&mut shell);
        let content = shell
            .active_content()
            .unwrap_or_else(|| panic!("no content"));
        let rows =
            read_sidecar::<ErGithubComments>(Path::new(&content.context.comments_dir)).comments;
        let texts: Vec<&str> = rows.iter().map(|row| row.comment.as_str()).collect();
        assert_eq!(texts, ["Follow-up on this finding.", "Looks wrong"]);
    });
}

#[test]
fn a_refused_finding_reply_keeps_its_text_and_id() {
    let repo = fixture(1);
    let storage = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    er_store::root::with_process_test_storage_root(storage.path(), || {
        let mut shell = shell(&args(vec![path_of(&repo)]), storage.path());
        settle(&mut shell, loaded);
        seed_shell(&mut shell, seed_findings);
        let tab = active_key(&shell);
        compose_finding_reply(&mut shell);
        // The finding leaves the review before the reply goes out.
        let content = shell
            .active_content()
            .unwrap_or_else(|| panic!("no content"));
        let only = serde_json::json!({"src/f000.rs": {"risk": "high", "findings": [
            finding("f1", 0, 4, "informational")
        ]}});
        write_review(
            &content.context.er_dir,
            &content.context.branch_diff_hash,
            only,
        );
        shell.handle_key(key(KeyCode::Enter));
        let painted = state(&shell, tab).draft.client_id.clone();
        settle_replies(&mut shell);
        assert_eq!(shell.view().input_mode, Mode::Comment);
        assert_eq!(draft_text(&shell, tab), "Looks wrong");
        assert!(state(&shell, tab).sent.is_none(), "the composer is stuck");
        assert!(painted.as_deref().is_some_and(|id| id.starts_with("c-")));
        assert_eq!(state(&shell, tab).draft.client_id, painted);
        let notice = shell.view().notification.clone().unwrap_or_default();
        assert!(notice.contains("Finding not found"), "{notice:?}");
    });
}

#[test]
fn the_summary_jump_onto_a_stub_draws_like_the_app() {
    let _golden = super::parity::guard();
    let flag_repo = fixture(520);
    let storage = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    er_store::root::with_process_test_storage_root(storage.path(), || {
        let mut shell = both_on(&flag_repo, storage.path());
        let stub = |shell: &Shell, idx: usize| {
            shell
                .active_content()
                .is_some_and(|content| super::tui_view::is_stub(&content.diff.files[idx]))
        };
        settle_within(&mut shell, Duration::from_secs(5), |shell| !stub(shell, 0));
        seed_shell(&mut shell, seed_findings);
        assert!(stub(&shell, 1), "the second file loaded parsed");
        let mut hl = Highlighter::new();
        let codes = [
            KeyCode::Char('p'),
            KeyCode::Char('p'),
            KeyCode::Tab,
            KeyCode::Char('k'),
            KeyCode::Enter,
        ];
        for code in codes {
            step(&mut shell, &mut hl, key(code));
        }
        settle_within(&mut shell, Duration::from_secs(5), |shell| !stub(shell, 1));
        let frame = shell_frame(&mut shell, &mut hl);
        assert_frame("summary enter onto stub", &frame);
    });
}

/// Enter in the AI Summary panel focuses the first anchored finding the
/// Gate shows, as Ctrl+j/k does; the old TUI focused the first one whatever
/// the Gate.
#[test]
fn the_summary_jump_focuses_the_first_finding_the_gate_shows() {
    let flag_repo = fixture(1);
    let storage = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    er_store::root::with_process_test_storage_root(storage.path(), || {
        let mut shell = both_on(&flag_repo, storage.path());
        seed_shell(&mut shell, seed_gated);
        let codes = [
            KeyCode::Char('T'),
            KeyCode::Char('p'),
            KeyCode::Char('p'),
            KeyCode::Tab,
            KeyCode::Enter,
        ];
        for code in codes {
            shell.handle_key(key(code));
        }
        assert_eq!(focused(&shell).as_deref(), Some("kept"));
    });
}

fn review_findings(dir: &str) -> Vec<(String, bool)> {
    read_sidecar::<ErReview>(Path::new(dir))
        .files
        .values()
        .flat_map(|file| file.findings.iter())
        .map(|finding| (finding.id.clone(), finding.resolved))
        .collect()
}

fn dispositions(dir: &str) -> Vec<(String, Option<String>)> {
    let Ok(text) = std::fs::read_to_string(Path::new(dir).join("finding-dispositions.json")) else {
        return Vec::new();
    };
    let stored: serde_json::Value = serde_json::from_str(&text).unwrap_or_else(|e| panic!("{e}"));
    stored["payload"]["dispositions"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|row| {
            let kind = row["kind"].as_str().unwrap_or_default().to_string();
            (kind, row["reason"].as_str().map(str::to_string))
        })
        .collect()
}

struct Answered {
    focused: String,
    findings: Vec<(String, bool)>,
    records: Vec<(String, Option<String>)>,
    typed: String,
    mode: Mode,
}

impl Answered {
    fn kinds(&self) -> Vec<&str> {
        self.records.iter().map(|(kind, _)| kind.as_str()).collect()
    }
}

fn answer_focused_finding(answer: &[KeyCode]) -> Answered {
    let repo = fixture(1);
    let storage = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    er_store::root::with_process_test_storage_root(storage.path(), || {
        let mut shell = shell(&args(vec![path_of(&repo)]), storage.path());
        settle(&mut shell, loaded);
        seed_shell(&mut shell, seed_findings);
        shell.handle_key(ctrl('k'));
        let focused = focused(&shell).unwrap_or_else(|| panic!("no finding focused"));
        shell.handle_key(key(KeyCode::Char('x')));
        assert_eq!(
            shell.view().input_mode,
            Mode::Confirm(super::tui_view::Ask::DismissFinding)
        );
        for code in answer {
            shell.handle_key(key(*code));
        }
        let typed = shell.view().base_input.clone();
        settle_replies(&mut shell);
        let dir = er_dir(&shell);
        Answered {
            focused,
            findings: review_findings(&dir),
            records: dispositions(&dir),
            typed,
            mode: shell.view().input_mode,
        }
    })
}

fn typed(text: &str) -> Vec<KeyCode> {
    text.chars().map(KeyCode::Char).collect()
}

fn assert_dismissed(answered: &Answered) {
    let findings = &answered.findings;
    assert!(
        findings.iter().all(|(id, _)| *id != answered.focused),
        "{findings:?}"
    );
    assert_eq!(findings.len(), 2);
    assert_eq!(answered.mode, Mode::Normal);
}

fn assert_untouched(answered: &Answered) {
    assert_eq!(answered.findings.len(), 3);
    assert!(answered.findings.iter().all(|(_, resolved)| !resolved));
    assert!(answered.records.is_empty());
}

#[test]
fn w_opens_the_reason_field_and_writes_nothing_yet() {
    let answered = answer_focused_finding(&[KeyCode::Char('w')]);
    assert_untouched(&answered);
    assert_eq!(
        answered.mode,
        Mode::DismissReason(er_service::front_end::ai::DispositionKind::Wrong)
    );
}

#[test]
fn w_then_reason_posts_the_typed_reason() {
    let mut keys = vec![KeyCode::Char('w')];
    keys.extend(typed("  not reachable "));
    keys.push(KeyCode::Enter);
    let answered = answer_focused_finding(&keys);
    assert_dismissed(&answered);
    assert_eq!(
        answered.records,
        [("wrong".to_string(), Some("not reachable".to_string()))]
    );
}

#[test]
fn i_and_m_open_the_reason_field_too() {
    for (code, kind) in [('i', "intentional"), ('m', "does_not_matter")] {
        let answered = answer_focused_finding(&[KeyCode::Char(code), KeyCode::Enter]);
        assert_dismissed(&answered);
        assert_eq!(answered.kinds(), [kind]);
    }
}

#[test]
fn empty_enter_posts_no_reason() {
    let mut keys = vec![KeyCode::Char('w')];
    keys.extend(typed("   "));
    keys.push(KeyCode::Enter);
    let answered = answer_focused_finding(&keys);
    assert_dismissed(&answered);
    assert_eq!(answered.records, [("wrong".to_string(), None)]);
}

#[test]
fn esc_in_reason_writes_nothing_and_keeps_the_finding() {
    let mut keys = vec![KeyCode::Char('w')];
    keys.extend(typed("never mind"));
    keys.push(KeyCode::Esc);
    let answered = answer_focused_finding(&keys);
    assert_untouched(&answered);
    assert_eq!(answered.mode, Mode::Normal);
}

#[test]
fn backspace_deletes_last_char() {
    let mut keys = vec![KeyCode::Char('w')];
    keys.extend(typed("dead codex"));
    keys.extend([KeyCode::Backspace, KeyCode::Enter]);
    let answered = answer_focused_finding(&keys);
    assert_eq!(
        answered.records,
        [("wrong".to_string(), Some("dead code".to_string()))]
    );
}

#[test]
fn reason_stops_at_the_cap() {
    let cap = er_service::front_end::ai::MAX_DISPOSITION_REASON_CHARS;
    let mut keys = vec![KeyCode::Char('w')];
    keys.extend(typed(&"a".repeat(cap + 1)));
    let answered = answer_focused_finding(&keys);
    assert_eq!(answered.typed.chars().count(), cap);
    assert!(answered.records.is_empty());
}

#[test]
fn x_then_f_resolves_the_finding_and_records_fixed() {
    let answered = answer_focused_finding(&[KeyCode::Char('f')]);
    let findings = &answered.findings;
    assert!(
        findings.contains(&(answered.focused.clone(), true)),
        "{findings:?}"
    );
    assert_eq!(answered.records, [("fixed".to_string(), None)]);
    assert_eq!(answered.mode, Mode::Normal);
}

#[test]
fn n_on_the_dismiss_prompt_writes_nothing() {
    let answered = answer_focused_finding(&[KeyCode::Char('n')]);
    assert_untouched(&answered);
    assert_eq!(answered.mode, Mode::Normal);
}

#[test]
fn esc_on_the_dismiss_prompt_writes_nothing() {
    let answered = answer_focused_finding(&[KeyCode::Esc]);
    assert_untouched(&answered);
    assert_eq!(answered.mode, Mode::Normal);
}
