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
    fixture, git, key, loaded, path_of, service_sources, settle, settle_within, shell, shell_frame,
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
    answered(false, answer).0
}

fn remembered(store: &er_store::ArtifactStore) -> Vec<(String, bool)> {
    er_store::kinds::memory::load_memory("acme", "widgets", store)
        .map(|memory| {
            memory
                .entries
                .into_iter()
                .map(|entry| (entry.text, entry.enabled))
                .collect()
        })
        .unwrap_or_default()
}

fn answered(remote: bool, answer: &[KeyCode]) -> (Answered, Vec<(String, bool)>) {
    let repo = fixture(1);
    if remote {
        git(
            repo.path(),
            &["remote", "add", "origin", "git@github.com:acme/widgets.git"],
        );
    }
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
        let store = er_store::ArtifactStore::new(er_store::root::storage_root());
        let answered = Answered {
            focused,
            findings: review_findings(&dir),
            records: dispositions(&dir),
            typed,
            mode: shell.view().input_mode,
        };
        (answered, remembered(&store))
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

fn detached_scene(
    edit: impl FnOnce(&mut er_core::ai_state::AiState),
) -> super::golden_tests::Scene {
    let mut scene = super::golden_tests::section_scene();
    scene.ai(edit);
    scene.state.detached.follow(&scene.content);
    scene
}

fn scene_frame(
    scene: &super::golden_tests::Scene,
    width: u16,
    height: u16,
) -> ratatui::buffer::Buffer {
    let screen = super::golden_tests::screen_of(scene);
    let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(width, height))
        .unwrap_or_else(|e| panic!("{e}"));
    let mut hl = Highlighter::new();
    terminal
        .draw(|f| crate::ui::draw(f, &screen, &mut hl))
        .unwrap_or_else(|e| panic!("{e}"));
    terminal.backend().buffer().clone()
}

fn scene_text(scene: &super::golden_tests::Scene, width: u16, height: u16) -> String {
    let buffer = scene_frame(scene, width, height);
    buffer
        .content
        .chunks(usize::from(width))
        .map(|row| row.iter().map(|cell| cell.symbol()).collect::<String>() + "\n")
        .collect()
}

fn detach(ai: &mut er_core::ai_state::AiState, kind: er_core::place::AnnotationKind, id: &str) {
    let reason = er_core::place::DetachReason::LineGone;
    ai.comment_places.insert(
        (kind, id.to_string()),
        er_core::place::Place::detached(reason),
    );
}

fn every_kind_detached(ai: &mut er_core::ai_state::AiState) {
    use er_core::place::{AnnotationKind, DetachReason, Place};
    crate::golden::seed_review(ai);
    ai.questions = None;
    if let Some(review) = ai.review.as_mut() {
        for file in review.files.values_mut() {
            for finding in &mut file.findings {
                if finding.id == "f1" {
                    finding.place = Place::detached(DetachReason::Ambiguous { near: Some(9) });
                }
            }
        }
    }
    let row = |id: &str, line: usize, text: &str| {
        serde_json::json!({"id": id, "file": "src/auth.rs", "hunk_index": 0,
                           "line_start": line, "text": text})
    };
    ai.questions = Some(
        serde_json::from_value(serde_json::json!({
            "version": 1, "diff_hash": "hash", "questions": [row("q1", 3, "Why compare to er?")]
        }))
        .unwrap_or_else(|e| panic!("{e}")),
    );
    ai.notes = Some(
        serde_json::from_value(serde_json::json!({
            "version": 1, "diff_hash": "hash", "notes": [row("n1", 4, "Check the audience")]
        }))
        .unwrap_or_else(|e| panic!("{e}")),
    );
    ai.github_comments = Some(
        serde_json::from_value(serde_json::json!({
            "version": 1, "diff_hash": "hash", "comments": [{
                "id": "c1", "file": "README.md", "hunk_index": 0, "line_start": 2,
                "comment": "Say what it reviews", "author": "You"
            }]
        }))
        .unwrap_or_else(|e| panic!("{e}")),
    );
    detach(ai, AnnotationKind::Question, "q1");
    detach(ai, AnnotationKind::Note, "n1");
    let gone = Place::detached(DetachReason::FileLeftDiff);
    ai.comment_places
        .insert((AnnotationKind::Comment, "c1".to_string()), gone);
}

#[test]
fn ai_panel_is_drawn_with_only_detached_items() {
    let mut scene = detached_scene(|ai| {
        ai.questions = Some(
            serde_json::from_value(serde_json::json!({
                "version": 1, "diff_hash": "hash",
                "questions": [{"id": "q1", "file": "src/auth.rs", "hunk_index": 0,
                               "line_start": 3, "text": "Why compare to er?"}]
            }))
            .unwrap_or_else(|e| panic!("{e}")),
        );
        detach(ai, er_core::place::AnnotationKind::Question, "q1");
    });
    assert!(!scene.content.ai.state.has_data());
    super::layers::cycle_panel(&mut scene.state, &scene.content, true);
    super::layers::cycle_panel(&mut scene.state, &scene.content, true);
    assert_eq!(
        scene.state.panel,
        Some(er_core::ai_state::PanelContent::AiSummary)
    );
    let drawn = scene_text(&scene, 140, 24);
    assert!(drawn.contains("[AI]"), "{drawn}");
    assert!(drawn.contains("Could not reattach (1)"), "{drawn}");
    assert!(drawn.contains("question src/auth.rs:3"), "{drawn}");
    assert!(drawn.contains("line gone"), "{drawn}");
    assert!(!drawn.contains("No .er/summary.md"), "{drawn}");
}

#[test]
fn could_not_reattach_section_lists_every_kind() {
    let mut scene = detached_scene(every_kind_detached);
    scene.state.panel = Some(er_core::ai_state::PanelContent::AiSummary);
    let drawn = scene_text(&scene, 140, 30);
    assert!(drawn.contains("Could not reattach (4)"), "{drawn}");
    for row in [
        "comment README.md:2",
        "finding src/auth.rs:2",
        "question src/auth.rs:3",
        "note src/auth.rs:4",
        "file left the diff",
        "ambiguous, near line 9",
        "line gone",
    ] {
        assert!(drawn.contains(row), "{row}\n{drawn}");
    }
    let section = drawn.find("Could not reattach").unwrap_or(usize::MAX);
    let summary = drawn.find("AI Review Summary").unwrap_or(0);
    assert!(section < summary, "{drawn}");

    scene.state.panel = Some(er_core::ai_state::PanelContent::FileDetail);
    let file = scene_text(&scene, 140, 40);
    assert!(file.contains("Could not reattach (3)"), "{file}");
    assert!(file.contains("finding line 2"), "{file}");
    assert!(!file.contains("README.md:2"), "{file}");
}

#[test]
fn a_detached_row_is_not_drawn_in_the_diff() {
    let scene = detached_scene(every_kind_detached);
    let drawn = scene_text(&scene, 120, 40);
    for text in [
        "Why compare to er?",
        "Check the audience",
        "Audience read early",
        "comments from deleted hunks",
    ] {
        assert!(!drawn.contains(text), "{text}\n{drawn}");
    }
    assert!(drawn.contains("Empty token"), "{drawn}");
}

fn panel_on_detached(scene: &mut super::golden_tests::Scene) {
    use crate::input::keys::AiSummaryAction;
    scene.state.panel = Some(er_core::ai_state::PanelContent::AiSummary);
    scene.state.panel_focus = true;
    for action in [AiSummaryAction::ToggleFocus, AiSummaryAction::ToggleFocus] {
        super::findings::summary_key(&mut scene.state, &scene.content, action);
    }
    assert_eq!(
        scene.state.review_focus,
        er_core::ai_state::ReviewFocus::Detached
    );
}

fn press(scene: &super::golden_tests::Scene, code: KeyCode) -> crate::input::keys::TuiAction {
    let screen = super::golden_tests::screen_of(scene);
    crate::input::keys::key_action(key(code), &screen)
}

#[test]
fn x_on_a_detached_finding_opens_the_disposition_prompt() {
    use crate::input::keys::{AiSummaryAction, NormalAction, TuiAction};
    let mut scene = detached_scene(every_kind_detached);
    panel_on_detached(&mut scene);
    super::findings::summary_key(&mut scene.state, &scene.content, AiSummaryAction::Next);
    assert_eq!(scene.state.focused_finding_id.as_deref(), Some("f1"));
    assert_eq!(scene.state.focused_comment_id, None);
    assert_eq!(
        press(&scene, KeyCode::Char('x')),
        TuiAction::Normal(NormalAction::AskDismissFinding)
    );
}

#[test]
fn x_on_a_detached_comment_offers_close_and_delete() {
    use crate::input::keys::{NormalAction, TuiAction, Write};
    use crate::screen::view::ConfirmAction;
    let mut scene = detached_scene(every_kind_detached);
    panel_on_detached(&mut scene);
    assert_eq!(scene.state.focused_comment_id.as_deref(), Some("c1"));
    assert_eq!(
        press(&scene, KeyCode::Char('x')),
        TuiAction::Normal(NormalAction::AskDeleteComment)
    );
    let asked = super::threads::ask_delete(&mut scene.state, &scene.content);
    assert!(matches!(
        asked,
        super::threads::Focus::AskDelete {
            delete: true,
            close: true
        }
    ));
    assert_eq!(scene.state.deleting_comment.as_deref(), Some("c1"));
    let mut screen = super::golden_tests::screen_of(&scene);
    screen.chrome.input_mode =
        crate::screen::view::InputMode::Confirm(ConfirmAction::DeleteComment {
            delete: true,
            close: true,
        });
    let keyed = |code| crate::input::keys::key_action(key(code), &screen);
    assert_eq!(
        keyed(KeyCode::Char('c')),
        TuiAction::Write(Write::CloseComment)
    );
    assert_eq!(
        keyed(KeyCode::Char('y')),
        TuiAction::Write(Write::DeleteComment)
    );
}

#[test]
fn another_authors_detached_comment_offers_close_only() {
    let mut scene = detached_scene(|ai| {
        every_kind_detached(ai);
        if let Some(gc) = ai.github_comments.as_mut() {
            gc.comments[0].source = "github".into();
            gc.comments[0].author = "octo".into();
        }
    });
    panel_on_detached(&mut scene);
    let asked = super::threads::ask_delete(&mut scene.state, &scene.content);
    assert!(matches!(
        asked,
        super::threads::Focus::AskDelete {
            delete: false,
            close: true
        }
    ));
}

#[test]
fn closing_a_detached_question_posts_resolve_thread() {
    let repo = fixture(1);
    let storage = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    er_store::root::with_process_test_storage_root(storage.path(), || {
        let mut shell = shell(&args(vec![path_of(&repo)]), storage.path());
        settle(&mut shell, loaded);
        seed_shell(&mut shell, |dir, hash| {
            std::fs::create_dir_all(dir).unwrap_or_else(|e| panic!("{e}"));
            write_sidecar_json::<er_core::annotations::ErQuestions>(
                Path::new(dir),
                serde_json::json!({"version": 1, "diff_hash": hash, "questions": [{
                    "id": "q-lost", "file": "src/f000.rs", "hunk_index": 0, "line_start": 4,
                    "line_content": "let gone = 0;", "anchor_status": "lost",
                    "relocated_at_hash": hash, "text": "Was this right?"
                }]}),
            );
        });
        let mut hl = Highlighter::new();
        for code in [
            KeyCode::Char('p'),
            KeyCode::Char('p'),
            KeyCode::Tab,
            KeyCode::Char('x'),
        ] {
            shell_frame(&mut shell, &mut hl);
            shell.handle_key(key(code));
        }
        assert_eq!(
            shell.view().input_mode,
            Mode::Confirm(super::tui_view::Ask::DeleteComment {
                delete: true,
                close: true
            })
        );
        shell.handle_key(key(KeyCode::Char('c')));
        settle_replies(&mut shell);
        let questions =
            read_sidecar::<er_core::annotations::ErQuestions>(Path::new(&er_dir(&shell)));
        assert_eq!(questions.questions.len(), 1);
        assert!(questions.questions[0].resolved);
    });
}

#[test]
fn enter_on_an_outside_hunk_finding_widens_the_context() {
    let mut scene = detached_scene(|ai| {
        crate::golden::seed_review(ai);
        if let Some(review) = ai.review.as_mut() {
            for file in review.files.values_mut() {
                file.findings[0].place = er_core::place::Place::OutsideHunks { line_start: 30 };
            }
        }
    });
    scene.state.focused_finding_id = Some("f1".into());
    let key = er_service::front_end::TabKey::next();
    match super::findings::jump_to_focused(key, &mut scene.state, &scene.content) {
        super::findings::Focused::Widen { command, notice } => {
            assert!(notice.contains("Line 30"), "{notice}");
            assert!(matches!(
                *command,
                er_service::Command::SetFileContext { lines: 24, .. }
            ));
        }
        _ => panic!("no context was widened"),
    }
}

#[test]
fn enter_on_a_detached_finding_says_why() {
    let mut scene = detached_scene(every_kind_detached);
    scene.state.focused_finding_id = Some("f1".into());
    let key = er_service::front_end::TabKey::next();
    match super::findings::jump_to_focused(key, &mut scene.state, &scene.content) {
        super::findings::Focused::Notice(notice) => {
            assert!(notice.contains("ambiguous, near line 9"), "{notice}");
        }
        _ => panic!("no notice"),
    }
}

fn moved_finding(ai: &mut er_core::ai_state::AiState) {
    crate::golden::seed_review(ai);
    ai.questions = None;
    if let Some(review) = ai.review.as_mut() {
        for file in review.files.values_mut() {
            file.findings[0].line_start = Some(40);
            file.findings[0].place = er_core::place::Place::Moved {
                hunk_index: Some(0),
                line_start: 3,
                line_end: None,
            };
        }
    }
}

#[test]
fn finding_banner_renders_at_its_reattached_line() {
    let _golden = super::parity::guard();
    let scene = detached_scene(moved_finding);
    let frame = scene_frame(&scene, 100, 20);
    let drawn = scene_text(&scene, 100, 20);
    let line = drawn
        .lines()
        .position(|row| row.contains("audience == \"er\""))
        .unwrap_or_else(|| panic!("{drawn}"));
    let banner = drawn
        .lines()
        .position(|row| row.contains("Audience read early"))
        .unwrap_or_else(|| panic!("{drawn}"));
    assert_eq!(banner, line + 1, "{drawn}");
    assert_frame("moved", &frame);
}

#[test]
fn earlier_review_finding_shows_its_tag() {
    let _golden = super::parity::guard();
    let mut scene = detached_scene(|ai| {
        crate::golden::seed_review(ai);
        ai.questions = None;
        if let Some(review) = ai.review.as_mut() {
            for file in review.files.values_mut() {
                file.findings[0].earlier_review = true;
                file.findings[1].place = er_core::place::Place::Unverified;
            }
        }
    });
    let drawn = scene_text(&scene, 140, 20);
    assert!(drawn.contains("[from an earlier review]"), "{drawn}");
    assert!(drawn.contains("[may have moved]"), "{drawn}");
    assert_frame("diff", &scene_frame(&scene, 140, 20));
    scene.state.panel = Some(er_core::ai_state::PanelContent::FileDetail);
    let panel = scene_text(&scene, 160, 30);
    assert!(panel.contains("[from an earlier review]"), "{panel}");
    assert_frame("panel", &scene_frame(&scene, 160, 30));
}

fn document_note(ai: &mut er_core::ai_state::AiState, place: er_core::place::Place) {
    ai.notes = Some(
        serde_json::from_value(serde_json::json!({
            "version": 1, "diff_hash": "hash", "notes": [{
                "id": "d1", "file": "README.md", "line_start": 40,
                "line_content": "## Usage", "text": "Explain the flags"
            }]
        }))
        .unwrap_or_else(|e| panic!("{e}")),
    );
    ai.comment_places.insert(
        (er_core::place::AnnotationKind::Note, "d1".to_string()),
        place,
    );
}

fn readme(scene: &mut super::golden_tests::Scene) {
    let at = scene
        .content
        .diff
        .files
        .iter()
        .position(|file| file.path == "README.md")
        .unwrap_or_else(|| panic!("no README.md"));
    scene.state.selected_file = at;
}

#[test]
fn document_note_lists_its_reattached_line() {
    let mut scene = detached_scene(|ai| {
        document_note(
            ai,
            er_core::place::Place::Moved {
                hunk_index: None,
                line_start: 45,
                line_end: None,
            },
        );
    });
    readme(&mut scene);
    let drawn = scene_text(&scene, 120, 20);
    let row = drawn
        .lines()
        .find(|row| row.contains("You") && row.contains("L45"))
        .unwrap_or_else(|| panic!("{drawn}"));
    assert!(!row.contains("may have moved"), "{row}");
    assert!(drawn.contains("Explain the flags"), "{drawn}");
}

#[test]
fn unverified_document_note_shows_may_have_moved() {
    let mut scene = detached_scene(|ai| document_note(ai, er_core::place::Place::Unverified));
    readme(&mut scene);
    let drawn = scene_text(&scene, 120, 20);
    let row = drawn
        .lines()
        .find(|row| row.contains("L40"))
        .unwrap_or_else(|| panic!("{drawn}"));
    assert!(row.contains("may have moved"), "{row}");
    scene.state.panel = Some(er_core::ai_state::PanelContent::FileDetail);
    let panel = scene_text(&scene, 160, 30);
    assert!(panel.contains("L40  may have moved"), "{panel}");
}

#[test]
fn detached_document_note_is_in_the_section() {
    let reason = er_core::place::DetachReason::LineGone;
    let mut scene = detached_scene(|ai| {
        document_note(ai, er_core::place::Place::detached(reason));
    });
    readme(&mut scene);
    let drawn = scene_text(&scene, 120, 20);
    assert!(!drawn.contains("Explain the flags"), "{drawn}");
    scene.state.panel = Some(er_core::ai_state::PanelContent::AiSummary);
    let panel = scene_text(&scene, 140, 20);
    assert!(panel.contains("note README.md:40"), "{panel}");
}

fn outside_at(line: usize) -> impl FnOnce(&mut er_core::ai_state::AiState) {
    move |ai| {
        crate::golden::seed_review(ai);
        if let Some(review) = ai.review.as_mut() {
            for file in review.files.values_mut() {
                file.findings[0].place = er_core::place::Place::OutsideHunks { line_start: line };
            }
        }
    }
}

#[test]
fn enter_lands_once_the_widened_context_holds_the_line() {
    let mut scene = detached_scene(outside_at(2));
    scene.state.focused_finding_id = Some("f1".into());
    scene.state.current_line = None;
    let key = er_service::front_end::TabKey::next();
    let jumped = super::findings::jump_to_focused(key, &mut scene.state, &scene.content);
    assert!(matches!(jumped, super::findings::Focused::Done));
    let file = &scene.content.diff.files[scene.state.selected_file];
    let line = scene
        .state
        .current_line
        .unwrap_or_else(|| panic!("no line"));
    assert_eq!(
        file.hunks[scene.state.current_hunk].lines[line].new_num,
        Some(2)
    );
}

#[test]
fn enter_at_full_context_does_not_widen_again() {
    let mut scene = detached_scene(outside_at(30));
    scene.state.focused_finding_id = Some("f1".into());
    let path = scene.content.diff.files[scene.state.selected_file]
        .path
        .clone();
    scene
        .state
        .context_sent
        .insert(path, er_service::front_end::git::FULL_CONTEXT);
    let key = er_service::front_end::TabKey::next();
    match super::findings::jump_to_focused(key, &mut scene.state, &scene.content) {
        super::findings::Focused::Notice(notice) => {
            assert!(notice.contains("Line 30 is outside the diff"), "{notice}");
        }
        _ => panic!("widened past the whole file"),
    }
}

#[test]
fn file_panel_findings_exclude_a_detached_finding() {
    let mut scene = detached_scene(every_kind_detached);
    scene.state.panel = Some(er_core::ai_state::PanelContent::FileDetail);
    let panel = scene_text(&scene, 140, 40);
    assert!(panel.contains("Findings (1)"), "{panel}");
    assert_eq!(panel.matches("Audience read early").count(), 1, "{panel}");
}

#[test]
fn enter_on_a_detached_comment_in_the_file_panel_says_why() {
    use crate::input::keys::{NormalAction, TuiAction};
    let mut scene = detached_scene(every_kind_detached);
    scene.state.panel = Some(er_core::ai_state::PanelContent::FileDetail);
    scene.state.panel_focus = true;
    super::findings::step_panel(&mut scene.state, &scene.content, true);
    super::findings::step_panel(&mut scene.state, &scene.content, true);
    assert_eq!(scene.state.focused_comment_id.as_deref(), Some("q1"));
    assert_eq!(
        press(&scene, KeyCode::Enter),
        TuiAction::Normal(NormalAction::JumpToFocusedFinding)
    );
    let key = er_service::front_end::TabKey::next();
    match super::findings::jump_to_focused(key, &mut scene.state, &scene.content) {
        super::findings::Focused::Notice(notice) => {
            assert!(notice.contains("Could not reattach: line gone"), "{notice}");
            assert!(notice.contains("x to close or delete"), "{notice}");
        }
        _ => panic!("no notice"),
    }
    assert!(scene.state.panel_focus);
    assert_eq!(
        press(&scene, KeyCode::Char('x')),
        TuiAction::Normal(NormalAction::AskDeleteComment)
    );
}

fn resolved_detached_question(ai: &mut er_core::ai_state::AiState) {
    ai.questions = Some(
        serde_json::from_value(serde_json::json!({
            "version": 1, "diff_hash": "hash",
            "questions": [{"id": "q1", "file": "src/auth.rs", "hunk_index": 0,
                           "line_start": 3, "text": "Why compare to er?", "resolved": true,
                           "anchor_status": "relocated"}]
        }))
        .unwrap_or_else(|e| panic!("{e}")),
    );
    detach(ai, er_core::place::AnnotationKind::Question, "q1");
}

#[test]
fn a_resolved_detached_thread_stays_drawn_at_its_stored_place() {
    let mut scene = detached_scene(resolved_detached_question);
    assert!(scene.state.detached.items.is_empty());
    let drawn = scene_text(&scene, 120, 40);
    assert!(drawn.contains("Why compare to er?"), "{drawn}");
    let row = drawn
        .lines()
        .find(|row| row.contains("resolved"))
        .unwrap_or_else(|| panic!("{drawn}"));
    assert!(row.contains("? could not reattach"), "{row}");
    assert!(!row.contains("moved"), "{row}");
    scene.state.panel = Some(er_core::ai_state::PanelContent::FileDetail);
    let panel = scene_text(&scene, 160, 40);
    let row = panel
        .lines()
        .find(|row| row.contains("? could not reattach"))
        .unwrap_or_else(|| panic!("{panel}"));
    assert!(!row.contains("h1:L3"), "{row}");
    assert!(!panel.contains("h1:L3"), "{panel}");
    scene.state.panel = None;
    scene.state.layers.hide_resolved = true;
    let hidden = scene_text(&scene, 120, 40);
    assert!(!hidden.contains("Why compare to er?"), "{hidden}");
}

#[test]
fn detached_rows_take_focus_on_arrival_and_release_it_when_gone() {
    let mut scene = detached_scene(every_kind_detached);
    super::findings::follow(&mut scene.state, &scene.content);
    assert_eq!(
        scene.state.review_focus,
        er_core::ai_state::ReviewFocus::Detached
    );
    scene.state.focused_comment_id = Some("q1".into());
    scene.ai(|ai| {
        ai.comment_places.clear();
        ai.questions = None;
        ai.notes = None;
        ai.github_comments = None;
        crate::golden::seed_review(ai);
        ai.questions = None;
    });
    super::findings::follow(&mut scene.state, &scene.content);
    assert!(scene.state.detached.items.is_empty());
    assert_eq!(
        scene.state.review_focus,
        er_core::ai_state::ReviewFocus::Files
    );
    assert_eq!(scene.state.focused_comment_id, None);
    assert_eq!(scene.state.focused_finding_id, None);
}

#[test]
fn shift_w_then_a_reason_dismisses_and_remembers_why() {
    let mut keys = vec![KeyCode::Char('W')];
    keys.extend(typed("generated code"));
    keys.push(KeyCode::Enter);
    let (answered, memory) = answered(true, &keys);
    assert_dismissed(&answered);
    assert_eq!(
        answered.records,
        [("wrong".to_string(), Some("generated code".to_string()))]
    );
    assert_eq!(memory.len(), 1, "{memory:?}");
    assert!(memory[0].1, "a remembered dismissal is written enabled");
    assert!(
        memory[0]
            .0
            .ends_with("dismissed as wrong. Reason given: generated code"),
        "{memory:?}"
    );
}

#[test]
fn remembering_needs_a_reason_and_keeps_the_field_open() {
    let keys = [KeyCode::Char('I'), KeyCode::Enter];
    let (answered, memory) = answered(true, &keys);
    assert_untouched(&answered);
    assert_eq!(
        answered.mode,
        Mode::RememberReason(er_service::front_end::ai::DispositionKind::Intentional)
    );
    assert!(memory.is_empty());
}

#[test]
fn a_plain_dismissal_remembers_nothing() {
    let mut keys = vec![KeyCode::Char('w')];
    keys.extend(typed("not reachable"));
    keys.push(KeyCode::Enter);
    let (answered, memory) = answered(true, &keys);
    assert_dismissed(&answered);
    assert!(memory.is_empty());
}

fn memory_rows(shell: &Shell) -> Vec<String> {
    let page = shell.view().memory.as_ref();
    let page = page.unwrap_or_else(|| panic!("the memory page is closed"));
    page.rows.iter().map(|row| row.label.clone()).collect()
}

#[test]
fn the_memory_page_adds_toggles_and_deletes_an_entry() {
    let repo = fixture(1);
    git(
        repo.path(),
        &["remote", "add", "origin", "git@github.com:acme/widgets.git"],
    );
    let storage = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    er_store::root::with_process_test_storage_root(storage.path(), || {
        let store = er_store::ArtifactStore::new(er_store::root::storage_root());
        let mut shell = shell(&args(vec![path_of(&repo)]), storage.path());
        settle(&mut shell, loaded);
        shell.handle_key(key(KeyCode::Char('M')));
        assert!(matches!(
            shell.view().overlay,
            Some(super::tui_view::Overlay::Memory)
        ));
        settle_replies(&mut shell);
        assert_eq!(memory_rows(&shell)[0], "Memory for acme/widgets: 0 entries");

        shell.handle_key(key(KeyCode::Char('a')));
        assert_eq!(shell.view().input_mode, Mode::MemoryText);
        for code in typed("Prefer early returns") {
            shell.handle_key(key(code));
        }
        shell.handle_key(key(KeyCode::Enter));
        settle_replies(&mut shell);
        assert_eq!(
            remembered(&store),
            [("Prefer early returns".to_string(), true)]
        );
        assert_eq!(memory_rows(&shell)[1], "Prefer early returns");

        shell.handle_key(key(KeyCode::Char(' ')));
        settle_replies(&mut shell);
        assert_eq!(
            remembered(&store),
            [("Prefer early returns".to_string(), false)]
        );

        shell.handle_key(key(KeyCode::Char('e')));
        for _ in 0.."returns".len() {
            shell.handle_key(key(KeyCode::Backspace));
        }
        for code in typed("exits") {
            shell.handle_key(key(code));
        }
        shell.handle_key(key(KeyCode::Enter));
        settle_replies(&mut shell);
        assert_eq!(
            remembered(&store),
            [("Prefer early exits".to_string(), false)]
        );

        shell.handle_key(key(KeyCode::Char('d')));
        assert_eq!(
            shell.view().input_mode,
            Mode::Confirm(super::tui_view::Ask::DeleteMemory)
        );
        shell.handle_key(key(KeyCode::Char('y')));
        settle_replies(&mut shell);
        assert!(remembered(&store).is_empty());
        assert_eq!(memory_rows(&shell)[0], "Memory for acme/widgets: 0 entries");

        shell.handle_key(key(KeyCode::Esc));
        assert!(shell.view().overlay.is_none());
        assert!(shell.view().memory.is_none());
    });
}

#[test]
fn a_refused_memory_entry_keeps_the_typed_text_to_fix() {
    let repo = fixture(1);
    git(
        repo.path(),
        &["remote", "add", "origin", "git@github.com:acme/widgets.git"],
    );
    let storage = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    er_store::root::with_process_test_storage_root(storage.path(), || {
        let store = er_store::ArtifactStore::new(er_store::root::storage_root());
        let mut shell = shell(&args(vec![path_of(&repo)]), storage.path());
        settle(&mut shell, loaded);
        shell.handle_key(key(KeyCode::Char('M')));
        settle_replies(&mut shell);

        shell.handle_key(key(KeyCode::Char('a')));
        shell.handle_key(key(KeyCode::Char('\u{200B}')));
        shell.handle_key(key(KeyCode::Enter));
        settle_replies(&mut shell);

        assert!(remembered(&store).is_empty());
        assert_eq!(shell.view().input_mode, Mode::MemoryText);
        let page = shell.view().memory.as_ref();
        assert_eq!(page.map(|page| page.draft.as_str()), Some("\u{200B}"));

        shell.handle_key(key(KeyCode::Backspace));
        for code in typed("Prefer early returns") {
            shell.handle_key(key(code));
        }
        shell.handle_key(key(KeyCode::Enter));
        settle_replies(&mut shell);
        assert_eq!(
            remembered(&store),
            [("Prefer early returns".to_string(), true)]
        );
        assert_eq!(shell.view().input_mode, Mode::Normal);
        assert_eq!(
            shell.view().memory.as_ref().map(|page| page.draft.as_str()),
            Some("")
        );
    });
}

fn vote_row(id: &str, status: er_protocol::MemoryStatus) -> er_protocol::MemoryRow {
    er_protocol::MemoryRow {
        id: id.to_string(),
        text: "Do not report \"Unchecked total\"".to_string(),
        source: er_protocol::MemorySource::Learned,
        enabled: status == er_protocol::MemoryStatus::Kept,
        edited: false,
        sent: false,
        updated_at: String::new(),
        evidence: 0,
        status,
        evidence_detail: None,
        proposed_by: Some(er_protocol::MemoryProposedBy {
            flow: er_service::FEEDBACK_FLOW.to_string(),
            pr: None,
            votes_up: Some(1),
            votes_down: Some(3),
            prs: vec![12, 19],
        }),
        from_contributor: Some(false),
        used_30d: None,
        last_used: None,
        scope: None,
        kind: None,
    }
}

#[test]
fn the_memory_page_says_where_a_waiting_vote_entry_came_from() {
    let mut page =
        super::memory_page::MemoryPage::open(er_service::front_end::TabKey::next(), "ledger");
    page.load(er_protocol::Memory {
        repo: "northwind/ledger".to_string(),
        entries: vec![
            vote_row("m-1", er_protocol::MemoryStatus::Waiting),
            vote_row("m-2", er_protocol::MemoryStatus::Kept),
        ],
        ..er_protocol::Memory::default()
    });
    let labels: Vec<&str> = page.rows.iter().map(|row| row.label.as_str()).collect();
    assert_eq!(
        labels[1..],
        [
            "Do not report \"Unchecked total\"",
            "  From GitHub votes at setup",
            "  voted down 3 of 4 times on PRs #12, #19",
            "Do not report \"Unchecked total\"",
        ]
    );
    assert_eq!(page.selected, 1);
}
