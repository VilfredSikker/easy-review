use super::*;
use crate::memory::sent_entry_ids;

fn held(id: &str, source: MemorySource, enabled: bool) -> MemoryEntry {
    MemoryEntry {
        id: id.to_string(),
        text: format!("entry {id}"),
        source,
        origin: MemoryOrigin::User,
        evidence: Vec::new(),
        enabled,
        created_at: "2026-12-01T00:00:00Z".to_string(),
        updated_at: "2026-12-01T00:00:00Z".to_string(),
        edited: false,
        scope: None,
        kind: None,
        proposal: None,
        extra: serde_json::Map::new(),
    }
}

fn record(kind: DispositionKind, reason: Option<&str>) -> FindingDisposition {
    serde_json::from_value(serde_json::json!({
        "key": "k",
        "repeat_key": "rk-1",
        "file": "src/ledger.rs",
        "title": "Unchecked overflow",
        "kind": kind,
        "reason": reason,
        "recorded_at": "2026-12-19T10:00:00Z",
    }))
    .unwrap()
}

#[test]
fn an_added_entry_is_a_users_and_enabled() {
    let mut entries = Vec::new();
    apply(
        &mut entries,
        MemoryEdit::Add {
            text: "  Prefer early returns  ".into(),
        },
    )
    .unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].text, "Prefer early returns");
    assert_eq!(entries[0].source, MemorySource::User);
    assert!(entries[0].enabled);
    assert!(!entries[0].edited);
}

#[test]
fn empty_or_oversized_text_is_refused() {
    let mut entries = Vec::new();
    let empty = MemoryEdit::Add { text: "   ".into() };
    assert_eq!(apply(&mut entries, empty), Err(EditRefused::EmptyText));
    let long = MemoryEdit::Add {
        text: "x".repeat(MEMORY_PROMPT_MAX_BYTES + 1),
    };
    assert_eq!(apply(&mut entries, long), Err(EditRefused::TooLong));
    assert!(entries.is_empty());
}

#[test]
fn editing_a_setup_or_learned_entry_makes_it_the_persons() {
    let mut entries = vec![
        held("s", MemorySource::Setup, true),
        held("l", MemorySource::Learned, false),
    ];
    for id in ["s", "l"] {
        let edit = MemoryEdit::Edit {
            id: id.into(),
            text: "rewritten".into(),
        };
        apply(&mut entries, edit).unwrap();
    }
    assert!(entries.iter().all(|entry| entry.edited));
    assert!(entries.iter().all(|entry| entry.text == "rewritten"));
    assert_ne!(entries[0].updated_at, "2026-12-01T00:00:00Z");
}

#[test]
fn an_edit_with_the_same_text_changes_nothing() {
    let mut entries = vec![held("s", MemorySource::Setup, true)];
    let before = entries.clone();
    let edit = MemoryEdit::Edit {
        id: "s".into(),
        text: "entry s".into(),
    };
    apply(&mut entries, edit).unwrap();
    assert_eq!(entries, before);
}

#[test]
fn disabling_a_learned_entry_rejects_it_and_enabling_does_not() {
    let mut entries = vec![
        held("l", MemorySource::Learned, false),
        held("m", MemorySource::Learned, true),
    ];
    let enable = MemoryEdit::SetEnabled {
        id: "l".into(),
        enabled: true,
    };
    apply(&mut entries, enable).unwrap();
    assert!(entries[0].enabled);
    assert!(!entries[0].edited);
    let disable = MemoryEdit::SetEnabled {
        id: "m".into(),
        enabled: false,
    };
    apply(&mut entries, disable).unwrap();
    assert!(!entries[1].enabled);
    assert!(entries[1].edited, "a rejected learned entry stays rejected");
}

#[test]
fn disabling_a_users_entry_marks_it_edited_so_it_is_not_a_pending_proposal() {
    let mut entries = vec![held("u", MemorySource::User, true)];
    let disable = MemoryEdit::SetEnabled {
        id: "u".into(),
        enabled: false,
    };
    apply(&mut entries, disable).unwrap();
    assert!(!entries[0].enabled);
    assert!(entries[0].edited);
}

#[test]
fn disabling_a_setup_entry_leaves_it_to_setup() {
    let mut entries = vec![held("s", MemorySource::Setup, true)];
    let disable = MemoryEdit::SetEnabled {
        id: "s".into(),
        enabled: false,
    };
    apply(&mut entries, disable).unwrap();
    assert!(!entries[0].enabled);
    assert!(!entries[0].edited);
}

#[test]
fn delete_removes_only_the_named_entry() {
    let mut entries = vec![
        held("a", MemorySource::User, true),
        held("b", MemorySource::User, true),
    ];
    apply(&mut entries, MemoryEdit::Delete { id: "a".into() }).unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].id, "b");
    let missing = apply(&mut entries, MemoryEdit::Delete { id: "a".into() });
    assert_eq!(missing, Err(EditRefused::NoEntry("a".into())));
}

#[test]
fn a_remembered_dismissal_is_an_enabled_user_entry_keyed_by_its_repeat_key() {
    let mut entries = Vec::new();
    let record = record(DispositionKind::Intentional, Some("the ledger saturates"));
    assert!(remember_dismissal(&mut entries, &record, Some(42)).unwrap());
    let entry = &entries[0];
    assert_eq!(entry.id, entry_id(&MemorySource::User, "rk-1"));
    assert_eq!(entry.source, MemorySource::User);
    assert_eq!(entry.origin, MemoryOrigin::User);
    assert!(entry.enabled);
    assert_eq!(
        entry.text,
        "Do not report \"Unchecked overflow\" in src/ledger.rs: dismissed as intentional. Reason given: the ledger saturates"
    );
    assert_eq!(
        entry.evidence,
        vec![MemoryEvidence {
            pr: Some(42),
            repeat_key: "rk-1".into(),
            kind: DispositionKind::Intentional,
            recorded_at: "2026-12-19T10:00:00Z".into(),
        }]
    );
    assert_eq!(sent_entry_ids(&entries), vec![entry.id.as_str()]);
    assert_eq!(entry.scope.as_deref(), Some("src/**"));
    assert_eq!(entry.kind, None);
    assert_eq!(entry.proposal, None);
}

#[test]
fn a_remembered_dismissal_is_scoped_to_the_findings_folder() {
    assert_eq!(
        folder_scope("crates/ledger-store/src/post.rs").as_deref(),
        Some("crates/ledger-store/src/**")
    );
    assert_eq!(folder_scope("./gen/api.rs").as_deref(), Some("gen/**"));
    assert_eq!(folder_scope("Cargo.toml"), None);
    assert_eq!(folder_scope("/root.rs"), None);
    assert_eq!(folder_scope("src/{a,b}/c.rs"), None);
    assert_eq!(folder_scope("src/*/c.rs"), None);
    let mut entries = Vec::new();
    let mut at_root = record(DispositionKind::Wrong, Some("generated"));
    at_root.file = "build.rs".into();
    remember_dismissal(&mut entries, &at_root, None).unwrap();
    assert_eq!(entries[0].scope, None);
    assert!(entries[0].covers_any(&["src/ledger.rs".to_string()]));
}

#[test]
fn remembering_the_same_finding_again_updates_one_entry_unless_edited() {
    let mut entries = Vec::new();
    let first = record(DispositionKind::Wrong, Some("first"));
    remember_dismissal(&mut entries, &first, None).unwrap();
    let second = record(DispositionKind::Wrong, Some("second"));
    remember_dismissal(&mut entries, &second, None).unwrap();
    assert_eq!(entries.len(), 1);
    assert!(entries[0].text.ends_with("Reason given: second"));
    entries[0].edited = true;
    let third = record(DispositionKind::Wrong, Some("third"));
    assert!(!remember_dismissal(&mut entries, &third, None).unwrap());
    assert!(entries[0].text.ends_with("Reason given: second"));
}

#[test]
fn a_dismissal_with_no_reason_is_not_remembered() {
    let mut entries = Vec::new();
    let record = record(DispositionKind::Wrong, None);
    assert_eq!(
        remember_dismissal(&mut entries, &record, None),
        Err(EditRefused::EmptyText)
    );
    assert!(entries.is_empty());
}

#[test]
fn sent_entry_ids_follow_the_prompt_order_and_skip_disabled_entries() {
    let mut user = held("u", MemorySource::User, true);
    user.updated_at = "2026-12-02T00:00:00Z".into();
    let entries = vec![
        held("s", MemorySource::Setup, true),
        held("l", MemorySource::Learned, false),
        user,
    ];
    assert_eq!(sent_entry_ids(&entries), vec!["u", "s"]);
}

#[test]
fn remembering_a_finding_the_person_turned_off_turns_it_back_on() {
    let mut entries = Vec::new();
    let first = record(DispositionKind::Wrong, Some("first"));
    remember_dismissal(&mut entries, &first, None).unwrap();
    entries[0].enabled = false;
    entries[0].edited = true;
    assert!(remember_dismissal(&mut entries, &first, None).unwrap());
    assert!(entries[0].enabled);
    assert!(entries[0].text.ends_with("Reason given: first"));
}

#[test]
fn a_dismissal_turned_off_comes_back_with_its_old_text() {
    let mut entries = Vec::new();
    let first = record(DispositionKind::Wrong, Some("first"));
    remember_dismissal(&mut entries, &first, None).unwrap();
    let id = entries[0].id.clone();
    let set = |enabled| MemoryEdit::SetEnabled {
        id: id.clone(),
        enabled,
    };
    apply(&mut entries, set(false)).unwrap();
    let again = record(DispositionKind::Wrong, Some("second"));
    assert!(remember_dismissal(&mut entries, &again, None).unwrap());
    assert!(entries[0].enabled);
    assert!(entries[0].text.ends_with("Reason given: first"));

    apply(&mut entries, set(false)).unwrap();
    apply(&mut entries, set(true)).unwrap();
    assert!(entries[0].enabled);
    assert!(entries[0].edited);
}

#[test]
fn invisible_and_control_characters_never_reach_an_entry() {
    let mut entries = Vec::new();
    apply(
        &mut entries,
        MemoryEdit::Add {
            text: "keep\u{202E}\u{200B} this\u{7}\tline\nnext\u{2066}".into(),
        },
    )
    .unwrap();
    assert_eq!(entries[0].text, "keep this  line\nnext");
    assert_eq!(
        entry_text("\u{200B}\u{202E}\u{1}"),
        Err(EditRefused::EmptyText)
    );
    let mut record = record(DispositionKind::Intentional, Some("on\u{202E} purpose\r"));
    record.title = "Over\u{2067}flow\u{0}".into();
    let text = remembered_text(&record, record.reason.as_deref().unwrap_or_default());
    assert_eq!(
        text,
        "Do not report \"Overflow\" in src/ledger.rs: dismissed as intentional. Reason given: on purpose"
    );
}

#[test]
fn a_reason_of_only_invisible_characters_is_not_remembered() {
    let mut entries = Vec::new();
    let record = record(DispositionKind::Wrong, Some("\u{200B}\u{202E}"));
    assert_eq!(
        remember_dismissal(&mut entries, &record, None),
        Err(EditRefused::EmptyText)
    );
}
