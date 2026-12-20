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
fn a_valid_proposal_becomes_a_disabled_learned_entry() {
    let groups = condense_groups(&three_dismissals(), fixed_time());
    let proposals =
        proposals_from_reply(&proposal("Do not flag overflow in ledger sums.")).unwrap();
    let outcome = validate_proposals(proposals, &groups, NOW);
    assert_eq!(outcome.dropped, 0);
    let entry = &outcome.entries[0];
    assert_eq!(entry.source, MemorySource::Learned);
    assert!(!entry.enabled);
    assert!(!entry.edited);
    assert_eq!(entry.id, entry_id(&MemorySource::Learned, "rk-overflow"));
    assert_eq!(entry.evidence.len(), 3);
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
fn malformed_oversized_or_unknown_proposals_are_refused() {
    let groups = condense_groups(&three_dismissals(), fixed_time());
    assert!(proposals_from_reply("no markers").is_none());
    assert!(proposals_from_reply(&format!(
        "{MEMORY_CONDENSE_JSON_BEGIN}{{\"proposals\":[{{\"repeat_key\":\"rk-overflow\",\"text\":\"x\",\"enabled\":true}}]}}{MEMORY_CONDENSE_JSON_END}"
    ))
    .is_none());
    let padding = "y".repeat(CONDENSE_MAX_REPLY_BYTES);
    assert!(proposals_from_reply(&format!("{padding}{}", proposal("ok"))).is_none());
    let many: Vec<serde_json::Value> = (0..=CONDENSE_MAX_PROPOSALS)
        .map(|i| serde_json::json!({"repeat_key": format!("rk-{i}"), "text": "t"}))
        .collect();
    assert!(proposals_from_reply(&format!(
        "{MEMORY_CONDENSE_JSON_BEGIN}{}{MEMORY_CONDENSE_JSON_END}",
        serde_json::json!({ "proposals": many })
    ))
    .is_none());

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
    let outcome = validate_proposals(candidates, &groups, NOW);
    assert_eq!(outcome.dropped, 5);
    assert_eq!(outcome.entries.len(), 1);
    assert_eq!(outcome.entries[0].text, "kept");
}

#[test]
fn a_merge_never_touches_an_enabled_or_edited_entry_and_keeps_new_ones_off() {
    let groups = condense_groups(&three_dismissals(), fixed_time());
    let fresh = |text: &str| {
        validate_proposals(
            vec![CondenseProposal {
                repeat_key: "rk-overflow".into(),
                text: text.into(),
            }],
            &groups,
            NOW,
        )
        .entries
    };
    let mut entries = Vec::new();
    assert_eq!(merge_learned(&mut entries, fresh("first")), 1);
    assert!(!entries[0].enabled);
    assert_eq!(merge_learned(&mut entries, fresh("first")), 0);
    assert_eq!(merge_learned(&mut entries, fresh("reworded")), 1);
    assert_eq!(entries[0].text, "reworded");
    assert!(!entries[0].enabled);

    entries[0].enabled = true;
    assert_eq!(merge_learned(&mut entries, fresh("sneaky")), 0);
    assert_eq!(entries[0].text, "reworded");

    entries[0].enabled = false;
    entries[0].edited = true;
    assert_eq!(merge_learned(&mut entries, fresh("sneaky")), 0);
    assert_eq!(entries[0].text, "reworded");
}
