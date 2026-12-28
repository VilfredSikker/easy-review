use super::*;
use crate::memory_feedback::{DispositionFacts, FeedbackSubject};

const NOW: &str = "2026-12-20T00:00:00Z";

fn fixed_time() -> i64 {
    parse_rfc3339_secs(NOW).unwrap()
}

fn dismissal(
    pr: u64,
    key: &str,
    kind: DispositionKind,
    at: &str,
    reason: Option<&str>,
) -> FeedbackEvent {
    FeedbackEvent {
        kind: FeedbackKind::Dismissed,
        trust: Trust::Local,
        scope: FeedbackScope::Pr { number: pr },
        subject: FeedbackSubject::Finding {
            id: format!("f-{pr}-{key}"),
        },
        repeat_key: "rk-overflow".to_string(),
        file: "src/ledger.rs".to_string(),
        excerpt: "Unchecked overflow".to_string(),
        reason: reason.map(str::to_string),
        disposition: Some(DispositionFacts {
            kind,
            key: key.to_string(),
            diff_hash: "h".to_string(),
            lens: "correctness".to_string(),
            category: "arithmetic".to_string(),
        }),
        author: None,
        root_author: None,
        at: at.to_string(),
    }
}

fn three_dismissals() -> Vec<FeedbackEvent> {
    vec![
        dismissal(
            1,
            "k1",
            DispositionKind::Wrong,
            "2026-12-01T00:00:00Z",
            Some("saturating"),
        ),
        dismissal(
            2,
            "k2",
            DispositionKind::DoesNotMatter,
            "2026-12-05T00:00:00Z",
            None,
        ),
        dismissal(
            3,
            "k3",
            DispositionKind::Wrong,
            "2026-12-10T00:00:00Z",
            Some("i64 is enough"),
        ),
    ]
}

fn proposal(text: &str) -> String {
    format!(
        "thinking\n{MEMORY_CONDENSE_JSON_BEGIN}\n{}\n{MEMORY_CONDENSE_JSON_END}\n",
        serde_json::json!({"proposals": [{"repeat_key": "rk-overflow", "text": text}]})
    )
}

#[test]
fn three_recent_dismissals_make_a_group() {
    let groups = condense_groups(&three_dismissals(), fixed_time());
    assert_eq!(groups.len(), 1);
    let group = &groups[0];
    assert_eq!(group.dismissed, 3);
    assert_eq!(group.reasons, vec!["i64 is enough", "saturating"]);
    assert_eq!(group.evidence.len(), 3);
    assert_eq!(group.evidence[0].pr, Some(3));
    assert_eq!(group.lens, "correctness");
}

#[test]
fn intentional_old_duplicate_and_unverified_events_do_not_count() {
    let mut events = three_dismissals();
    events[0].disposition.as_mut().unwrap().kind = DispositionKind::Intentional;
    let mut duplicate = events[1].clone();
    duplicate.at = "2026-12-06T00:00:00Z".to_string();
    let old = dismissal(
        9,
        "k9",
        DispositionKind::Wrong,
        "2026-08-01T00:00:00Z",
        None,
    );
    let mut github = dismissal(
        8,
        "k8",
        DispositionKind::Wrong,
        "2026-12-11T00:00:00Z",
        None,
    );
    github.trust = Trust::GithubUnverified;
    let undated = dismissal(7, "k7", DispositionKind::Wrong, "", None);
    events.extend([duplicate, old, github, undated]);
    assert!(condense_groups(&events, fixed_time()).is_empty());
}

#[test]
fn the_rendered_input_stays_under_its_cap() {
    let long = "x".repeat(2000);
    let mut events = Vec::new();
    for group in 0..CONDENSE_MAX_GROUPS + 10 {
        for pr in 0..3u64 {
            let mut event = dismissal(
                pr,
                &format!("k{group}"),
                DispositionKind::Wrong,
                "2026-12-10T00:00:00Z",
                None,
            );
            event.repeat_key = format!("rk-{group}");
            event.excerpt = long.clone();
            events.push(event);
        }
    }
    let groups = condense_groups(&events, fixed_time());
    assert!(groups.len() <= CONDENSE_MAX_GROUPS);
    assert!(render_groups(&groups).len() <= CONDENSE_MAX_INPUT_BYTES);
}

#[test]
fn a_valid_proposal_becomes_a_rewording_of_a_known_group() {
    let groups = condense_groups(&three_dismissals(), fixed_time());
    let proposals =
        proposals_from_reply(&proposal("  Do not flag overflow in ledger sums. ")).unwrap();
    let outcome = validate_proposals(proposals, &groups);
    assert_eq!(outcome.dropped, 0);
    assert_eq!(
        outcome.rewordings,
        vec![CondenseProposal {
            repeat_key: "rk-overflow".to_string(),
            text: "Do not flag overflow in ledger sums.".to_string(),
        }]
    );
}

#[test]
fn malformed_oversized_or_unknown_proposals_are_refused() {
    let groups = condense_groups(&three_dismissals(), fixed_time());
    assert_eq!(
        proposals_from_reply("no markers"),
        Err(ReplyRefusal::NoBlock)
    );
    assert!(proposals_from_reply(&format!(
        "{MEMORY_CONDENSE_JSON_BEGIN}{{\"proposals\":[{{\"repeat_key\":\"rk-overflow\",\"text\":\"x\",\"enabled\":true}}]}}{MEMORY_CONDENSE_JSON_END}"
    ))
    .is_err());
    let padding = "y".repeat(CONDENSE_MAX_REPLY_BYTES);
    assert_eq!(
        proposals_from_reply(&format!("{padding}{}", proposal("ok"))),
        Err(ReplyRefusal::TooLarge)
    );
    assert_ne!(
        ReplyRefusal::TooLarge.to_string(),
        ReplyRefusal::NoBlock.to_string()
    );
    let many: Vec<serde_json::Value> = (0..=CONDENSE_MAX_PROPOSALS)
        .map(|i| serde_json::json!({"repeat_key": format!("rk-{i}"), "text": "t"}))
        .collect();
    assert!(proposals_from_reply(&format!(
        "{MEMORY_CONDENSE_JSON_BEGIN}{}{MEMORY_CONDENSE_JSON_END}",
        serde_json::json!({ "proposals": many })
    ))
    .is_err());

    let candidates = vec![
        CondenseProposal {
            repeat_key: "rk-unknown".into(),
            text: "made up".into(),
        },
        CondenseProposal {
            repeat_key: "rk-overflow".into(),
            text: "   ".into(),
        },
        CondenseProposal {
            repeat_key: "rk-overflow".into(),
            text: "z".repeat(CONDENSE_MAX_TEXT_CHARS + 1),
        },
        CondenseProposal {
            repeat_key: "rk-overflow".into(),
            text: "two\nlines".into(),
        },
        CondenseProposal {
            repeat_key: "rk-overflow".into(),
            text: "kept".into(),
        },
        CondenseProposal {
            repeat_key: "rk-overflow".into(),
            text: "second for one key".into(),
        },
    ];
    let outcome = validate_proposals(candidates, &groups);
    assert_eq!(outcome.dropped, 5);
    assert_eq!(outcome.rewordings.len(), 1);
    assert_eq!(outcome.rewordings[0].text, "kept");
}

fn rewording(text: &str) -> Vec<CondenseProposal> {
    vec![CondenseProposal {
        repeat_key: "rk-overflow".into(),
        text: text.into(),
    }]
}

#[test]
fn the_rule_writes_the_template_entry_at_three_dismissals_and_not_at_two() {
    let mut two = three_dismissals();
    two.pop();
    let mut entries = Vec::new();
    let none = apply_rule(&mut entries, &rule_groups(&two, fixed_time()), NOW);
    assert!(none.created.is_empty());
    assert!(entries.is_empty());

    let outcome = apply_rule(
        &mut entries,
        &rule_groups(&three_dismissals(), fixed_time()),
        NOW,
    );
    assert_eq!(outcome.created, vec!["Unchecked overflow".to_string()]);
    assert_eq!(entries.len(), 1);
    let entry = &entries[0];
    assert_eq!(
        entry.text,
        "Do not report \"Unchecked overflow\" in src/ledger.rs: dismissed 3 times as wrong or \
         not worth changing. Reasons given: i64 is enough; saturating."
    );
    assert_eq!(entry.source, MemorySource::Learned);
    assert!(!entry.enabled);
    assert!(!entry.edited);
    assert_eq!(entry.id, entry_id(&MemorySource::Learned, "rk-overflow"));
    assert_eq!(entry.evidence.len(), 3);
    assert_eq!(entry.evidence[0].pr, Some(3));
    assert_eq!(
        entry.origin,
        MemoryOrigin::Learned {
            repeat_key: "rk-overflow".to_string(),
            lens: "correctness".to_string(),
            category: "arithmetic".to_string(),
        }
    );
}

#[test]
fn the_template_leaves_out_reasons_when_none_were_given_and_stays_under_its_cap() {
    let mut events = three_dismissals();
    for event in &mut events {
        event.reason = Some("  ".to_string());
    }
    let group = &rule_groups(&events, fixed_time())[0];
    assert_eq!(
        rule_text(group),
        "Do not report \"Unchecked overflow\" in src/ledger.rs: dismissed 3 times as wrong or \
         not worth changing."
    );

    for (i, event) in events.iter_mut().enumerate() {
        event.excerpt = "é".repeat(400);
        event.reason = Some(format!("{i}{}", "r".repeat(200)));
    }
    let group = &rule_groups(&events, fixed_time())[0];
    assert!(group
        .reasons
        .iter()
        .all(|reason| reason.chars().count() == 80));
    assert_eq!(rule_text(group).chars().count(), CONDENSE_MAX_TEXT_CHARS);
}

#[test]
fn the_rule_never_touches_an_edited_entry_or_changes_enabled() {
    let groups = rule_groups(&three_dismissals(), fixed_time());
    let mut entries = Vec::new();
    apply_rule(&mut entries, &groups, NOW);
    entries[0].enabled = true;
    entries[0].evidence.pop();
    let outcome = apply_rule(&mut entries, &groups, NOW);
    assert_eq!(outcome.changed, 1);
    assert!(entries[0].enabled, "the rule turned an entry off");
    assert_eq!(entries[0].evidence.len(), 3);

    entries[0].edited = true;
    entries[0].text = "mine".to_string();
    entries[0].evidence.clear();
    let outcome = apply_rule(&mut entries, &groups, NOW);
    assert_eq!(outcome, RuleOutcome::default());
    assert_eq!(entries[0].text, "mine");
    assert!(entries[0].evidence.is_empty());
}

#[test]
fn a_second_rule_run_with_nothing_new_changes_nothing() {
    let groups = rule_groups(&three_dismissals(), fixed_time());
    let mut entries = Vec::new();
    apply_rule(&mut entries, &groups, NOW);
    let before = entries.clone();
    let outcome = apply_rule(&mut entries, &groups, "2026-12-21T00:00:00Z");
    assert_eq!(outcome, RuleOutcome::default());
    assert_eq!(entries, before);
}

#[test]
fn a_rewording_stands_until_the_rules_content_changes_and_the_template_wins_then() {
    let mut events = three_dismissals();
    let mut entries = Vec::new();
    apply_rule(&mut entries, &rule_groups(&events, fixed_time()), NOW);
    assert_eq!(
        reword(&mut entries, &rewording("Overflow is fine here.")),
        1
    );
    assert_eq!(entries[0].text, "Overflow is fine here.");
    assert!(!entries[0].enabled);
    assert_eq!(
        reword(&mut entries, &rewording("Overflow is fine here.")),
        0
    );

    apply_rule(&mut entries, &rule_groups(&events, fixed_time()), NOW);
    assert_eq!(entries[0].text, "Overflow is fine here.");

    events.push(dismissal(
        4,
        "k4",
        DispositionKind::Wrong,
        "2026-12-15T00:00:00Z",
        None,
    ));
    let outcome = apply_rule(&mut entries, &rule_groups(&events, fixed_time()), NOW);
    assert_eq!(outcome.changed, 1);
    assert!(entries[0]
        .text
        .starts_with("Do not report \"Unchecked overflow\""));
    assert!(entries[0].text.contains("dismissed 4 times"));
    assert!(!entries[0].enabled);
}

#[test]
fn a_rewording_never_touches_an_enabled_or_edited_entry_or_a_missing_one() {
    let mut entries = Vec::new();
    assert_eq!(reword(&mut entries, &rewording("orphan")), 0);
    assert!(entries.is_empty());

    apply_rule(
        &mut entries,
        &rule_groups(&three_dismissals(), fixed_time()),
        NOW,
    );
    let template = entries[0].text.clone();
    entries[0].enabled = true;
    assert_eq!(reword(&mut entries, &rewording("sneaky")), 0);
    assert_eq!(entries[0].text, template);

    entries[0].enabled = false;
    entries[0].edited = true;
    assert_eq!(reword(&mut entries, &rewording("sneaky")), 0);
    assert_eq!(entries[0].text, template);
}

#[test]
fn format_separator_and_invisible_characters_are_refused() {
    let groups = condense_groups(&three_dismissals(), fixed_time());
    for hidden in [
        '\u{2028}',
        '\u{2029}',
        '\u{200B}',
        '\u{200F}',
        '\u{2060}',
        '\u{2064}',
        '\u{202A}',
        '\u{202E}',
        '\u{2066}',
        '\u{2069}',
        '\u{FEFF}',
        '\u{00AD}',
        '\u{034F}',
        '\u{061C}',
        '\u{180E}',
        '\u{E0000}',
        '\u{E0041}',
        '\u{E007F}',
        '\u{FE00}',
        '\u{FE0E}',
        '\u{E0100}',
        '\u{E01EF}',
        '\u{115F}',
        '\u{1160}',
        '\u{3164}',
        '\u{FFA0}',
    ] {
        let outcome = validate_proposals(
            vec![CondenseProposal {
                repeat_key: "rk-overflow".into(),
                text: format!("Do not flag{hidden} overflow"),
            }],
            &groups,
        );
        assert_eq!(outcome.dropped, 1, "U+{:04X}", u32::from(hidden));
    }
    let plain = validate_proposals(
        vec![CondenseProposal {
            repeat_key: "rk-overflow".into(),
            text: "Ne signale pas le dépassement — c'est voulu \u{2705}\u{FE0F}.".into(),
        }],
        &groups,
    );
    assert_eq!(plain.dropped, 0);
}

#[test]
fn the_last_marked_block_in_the_reply_is_the_one_read() {
    let decoy = format!(
        "{MEMORY_CONDENSE_JSON_BEGIN}{}{MEMORY_CONDENSE_JSON_END}",
        serde_json::json!({"proposals": [{"repeat_key": "rk-overflow", "text": "decoy"}]})
    );
    let reply = format!("{decoy}\n{}", proposal("final"));
    let proposals = proposals_from_reply(&reply).unwrap();
    assert_eq!(proposals.len(), 1);
    assert_eq!(proposals[0].text, "final");
}

#[test]
fn a_marker_rebuilt_by_stripping_is_stripped_too() {
    let (head, tail) = MEMORY_CONDENSE_JSON_BEGIN.split_at(5);
    let mut events = three_dismissals();
    for event in &mut events {
        event.excerpt = format!("{head}{MEMORY_CONDENSE_JSON_END}{tail}");
    }
    let rendered = render_groups(&condense_groups(&events, fixed_time()));
    assert!(!rendered.contains(MEMORY_CONDENSE_JSON_BEGIN));
    assert!(!rendered.contains(MEMORY_CONDENSE_JSON_END));
}

#[test]
fn accepted_and_fixed_counts_keep_to_the_window() {
    let mut events = three_dismissals();
    for (at, kind) in [
        ("2026-12-02T00:00:00Z", FeedbackKind::Accepted),
        ("2026-06-01T00:00:00Z", FeedbackKind::Accepted),
        ("2026-12-03T00:00:00Z", FeedbackKind::Resolved),
        ("2026-06-02T00:00:00Z", FeedbackKind::Resolved),
    ] {
        let mut event = dismissal(5, "k5", DispositionKind::Wrong, at, None);
        event.kind = kind;
        event.disposition = None;
        events.push(event);
    }
    let groups = condense_groups(&events, fixed_time());
    assert_eq!(groups[0].accepted, 1);
    assert_eq!(groups[0].fixed, 1);
}
