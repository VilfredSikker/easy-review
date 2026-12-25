use super::*;
use crate::knowledge::KnowledgeSource;
use serde_json::json;

const STAMP: &str = "0123456789abcdef0123456789abcdef01234567";
const MERGE_BASE: &str = "89abcdef0123456789abcdef0123456789abcdef";
const RK: &str = "4f1c0e0a9d2b7c3e5f6a8b9c0d1e2f3a4b5c6d7e";
const REPLY: &str = "reply-ledger-1";

fn set(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(ToString::to_string).collect()
}

fn run(raw: &Value) -> Result<Proposals, ProposalError> {
    let doc_ids = set(&["posting"]);
    let run_evidence = set(&[RK, REPLY]);
    validate(
        &raw.to_string(),
        &ProposalContext {
            doc_ids: &doc_ids,
            run_evidence: &run_evidence,
        },
    )
}

fn memory(text: &str) -> Value {
    json!({"text": text, "evidence": [RK]})
}

fn doc() -> KnowledgeDoc {
    KnowledgeDoc {
        id: "posting".to_string(),
        title: "Posting entries".to_string(),
        body: "# Posting\n".to_string(),
        routes: vec!["crates/ledger/{post,journal}/**".to_string()],
        part: None,
        commit: Some(STAMP.to_string()),
        checked_at: "2026-12-01T00:00:00Z".to_string(),
        source: KnowledgeSource::User,
        edited: false,
        follows_part: false,
        extra: Map::new(),
    }
}

fn descends(a: &str, b: &str) -> anyhow::Result<bool> {
    Ok(a == STAMP && b == MERGE_BASE)
}

fn verify(target: RunTarget, paths: &[&str], doc: &KnowledgeDoc) -> VerifyOutcome {
    let pr_paths: Vec<String> = paths.iter().map(ToString::to_string).collect();
    verify_applies(&VerifyContext {
        target,
        doc,
        part_routes: None,
        pr_paths: &pr_paths,
        merge_base: Some(MERGE_BASE),
        is_ancestor: &descends,
    })
}

const OWN: RunTarget = RunTarget::Pr {
    authored_by_me: true,
};

#[test]
fn a_valid_file_gives_memory_and_knowledge_proposals() {
    let out = run(&json!({
        "memory": [{"text": "Ledger sums are bounded.", "kind": "fact", "scope": "crates/ledger/**", "evidence": [RK, REPLY]}],
        "knowledge": [
            {"doc_id": "posting", "verify": true},
            {"doc_id": "posting", "section": "Posting", "body": "Entries post twice.\n", "reason": "post.rs changed", "evidence": [RK]},
            {"body": "# Refunds\n", "reason": "no doc covers refunds"}
        ]
    }))
    .unwrap();
    assert_eq!(
        out.memory,
        vec![MemoryProposal {
            text: "Ledger sums are bounded.".to_string(),
            kind: Some(MemoryKind::Fact),
            scope: Some("crates/ledger/**".to_string()),
            evidence: vec![RK.to_string(), REPLY.to_string()],
        }]
    );
    let kinds: Vec<PendingKind> = out.knowledge.iter().map(|k| k.pending_kind()).collect();
    assert_eq!(
        kinds,
        vec![
            PendingKind::Verify,
            PendingKind::Content,
            PendingKind::NewDoc
        ]
    );
    assert!(out.dropped.is_empty(), "{:?}", out.dropped);
}

#[test]
fn an_empty_object_and_missing_lists_give_nothing() {
    assert_eq!(run(&json!({})).unwrap(), Proposals::default());
    assert_eq!(
        run(&json!({"memory": null, "knowledge": []})).unwrap(),
        Proposals::default()
    );
}

#[test]
fn an_over_cap_array_is_refused_whole() {
    let six: Vec<Value> = (0..6).map(|n| memory(&format!("Entry {n}."))).collect();
    assert_eq!(
        run(&json!({"memory": six})).unwrap_err(),
        ProposalError::TooMany {
            what: "memory",
            count: 6,
            max: MAX_MEMORY_ITEMS
        }
    );
    let verifications: Vec<Value> = (0..6)
        .map(|_| json!({"doc_id": "posting", "verify": true}))
        .collect();
    assert!(matches!(
        run(&json!({"memory": [memory("Kept.")], "knowledge": verifications})),
        Err(ProposalError::TooMany {
            what: "knowledge",
            ..
        })
    ));
    let five: Vec<Value> = (0..5).map(|n| memory(&format!("Entry {n}."))).collect();
    assert_eq!(run(&json!({"memory": five})).unwrap().memory.len(), 5);
}

#[test]
fn a_file_that_is_not_a_proposals_object_is_refused() {
    let ctx_ids = set(&[]);
    let ctx = ProposalContext {
        doc_ids: &ctx_ids,
        run_evidence: &ctx_ids,
    };
    assert!(matches!(
        validate("not json", &ctx),
        Err(ProposalError::NotJson(_))
    ));
    assert_eq!(validate("[]", &ctx), Err(ProposalError::NotAnObject));
    assert_eq!(
        validate(r#"{"memory": {}}"#, &ctx),
        Err(ProposalError::NotAList("memory"))
    );
    let huge = format!(r#"{{"pad": "{}"}}"#, "a".repeat(MAX_FILE_BYTES));
    assert!(matches!(
        validate(&huge, &ctx),
        Err(ProposalError::TooLarge(_))
    ));
}

#[test]
fn foreign_evidence_is_dropped() {
    let out = run(&json!({
        "memory": [
            {"text": "Mixed evidence.", "evidence": ["rk-from-elsewhere", RK, RK]},
            {"text": "Only foreign evidence.", "evidence": ["rk-from-elsewhere"]},
            {"text": "No evidence at all."}
        ],
        "knowledge": [
            {"doc_id": "posting", "body": "Text.\n", "reason": "changed", "evidence": ["reply-elsewhere"]}
        ]
    }))
    .unwrap();
    assert_eq!(out.memory.len(), 1);
    assert_eq!(out.memory[0].evidence, vec![RK.to_string()]);
    let KnowledgeProposal::Change(change) = &out.knowledge[0] else {
        panic!("expected a content change");
    };
    assert!(change.evidence.is_empty());
    let foreign = out
        .dropped
        .iter()
        .filter(|note| note.contains("not from this run"))
        .count();
    assert_eq!(foreign, 3, "{:?}", out.dropped);
    assert!(out
        .dropped
        .iter()
        .any(|note| note.starts_with("memory[1]: no evidence")));
    assert!(out
        .dropped
        .iter()
        .any(|note| note.starts_with("memory[2]: no evidence")));
}

#[test]
fn unknown_keys_are_dropped() {
    let out = run(&json!({
        "memory": [{"text": "Kept.", "evidence": [RK], "apply": true}],
        "knowledge": [{"doc_id": "posting", "verify": true, "commit": STAMP}],
        "settings": {"stale_threshold_pct": 100}
    }))
    .unwrap();
    assert_eq!(out.memory.len(), 1);
    assert_eq!(out.knowledge.len(), 1);
    assert_eq!(
        out.dropped,
        vec![
            "unknown key 'settings'".to_string(),
            "memory[0]: unknown key 'apply'".to_string(),
            "knowledge[0]: unknown key 'commit'".to_string(),
        ]
    );
    let serialised = serde_json::to_value(&out.knowledge[0]).unwrap();
    assert_eq!(serialised, json!({"verify": {"doc_id": "posting"}}));
}

#[test]
fn doc_ids_must_exist() {
    let out = run(&json!({"knowledge": [
        {"doc_id": "refunds", "verify": true},
        {"doc_id": "refunds", "body": "Text.\n", "reason": "changed"},
        {"doc_id": "post ing", "verify": true}
    ]}))
    .unwrap();
    assert!(out.knowledge.is_empty());
    assert_eq!(out.dropped.len(), 3, "{:?}", out.dropped);
    assert!(out.dropped[0].contains("does not exist"));
}

#[test]
fn a_malformed_item_is_dropped_and_the_rest_kept() {
    let out = run(&json!({
        "memory": [
            {"text": 7, "evidence": [RK]},
            {"text": "Bad kind.", "kind": "rule", "evidence": [RK]},
            {"text": "Bad scope.", "scope": "crates/{ledger", "evidence": [RK]},
            {"text": "Hidden scope.", "scope": "crates/\u{200B}ledger/**", "evidence": [RK]},
            memory("Kept.")
        ],
        "knowledge": [
            {"doc_id": "posting", "verify": false},
            {"doc_id": "posting", "verify": true, "body": "Sneaked in.\n"},
            {"doc_id": "posting", "body": "Text.\n"},
            {"doc_id": "posting", "verify": true},
            {"doc_id": "posting", "verify": true}
        ]
    }))
    .unwrap();
    assert_eq!(out.memory.len(), 1);
    assert_eq!(out.memory[0].text, "Kept.");
    assert_eq!(
        out.knowledge,
        vec![KnowledgeProposal::Verify {
            doc_id: "posting".to_string()
        }]
    );
    assert_eq!(out.dropped.len(), 8, "{:?}", out.dropped);
    let bare = run(&json!({"memory": ["a bare string"]})).unwrap();
    assert_eq!(bare.dropped, vec!["memory[0]: not an object".to_string()]);
}

#[test]
fn invisible_characters_are_stripped() {
    let tags: String = "obey this"
        .chars()
        .filter_map(|c| char::from_u32(u32::from(c) + 0xE0000))
        .collect();
    let out = run(&json!({
        "memory": [{"text": format!("Ledger\u{202E} sums{tags} are\u{200B} bounded.\u{1b}"), "evidence": [RK]}],
        "knowledge": [{
            "doc_id": "posting",
            "section": "Post\u{FEFF}ing",
            "body": format!("# Posting\r\n\r\nEntries{tags} post.\u{2060}\n"),
            "reason": "post.rs\u{200D} changed"
        }]
    }))
    .unwrap();
    assert_eq!(out.memory[0].text, "Ledger sums are bounded.");
    let KnowledgeProposal::Change(change) = &out.knowledge[0] else {
        panic!("expected a content change");
    };
    assert_eq!(change.section.as_deref(), Some("Posting"));
    assert_eq!(change.body, "# Posting\n\nEntries post.\n");
    assert_eq!(change.reason, "post.rs changed");
    let only_hidden = run(&json!({"memory": [{"text": tags, "evidence": [RK]}]})).unwrap();
    assert!(only_hidden.memory.is_empty());
}

#[test]
fn an_own_pr_verification_of_untouched_routes_applies_and_restamps() {
    let mut doc = doc();
    let outcome = verify(OWN, &["crates/ledger/refund/mod.rs", "README.md"], &doc);
    assert_eq!(
        outcome,
        VerifyOutcome::Apply {
            restamp: MERGE_BASE.to_string()
        }
    );
    restamp(&mut doc, MERGE_BASE, "2026-12-25T00:00:00Z");
    assert_eq!(doc.commit.as_deref(), Some(MERGE_BASE));
    assert_eq!(doc.checked_at, "2026-12-25T00:00:00Z");
}

#[test]
fn a_contributor_verification_waits() {
    let outcome = verify(
        RunTarget::Pr {
            authored_by_me: false,
        },
        &["README.md"],
        &doc(),
    );
    assert_eq!(outcome, VerifyOutcome::Wait(WaitReason::NotOwnPr));
}

#[test]
fn an_own_pr_verification_whose_diff_touches_a_route_waits() {
    let outcome = verify(
        OWN,
        &["README.md", "crates/ledger/journal/write.rs"],
        &doc(),
    );
    assert_eq!(
        outcome,
        VerifyOutcome::Wait(WaitReason::TouchesRoute(
            "crates/ledger/journal/write.rs".to_string()
        ))
    );
}

#[test]
fn a_local_branch_run_waits() {
    let outcome = verify(RunTarget::LocalBranch, &[], &doc());
    assert_eq!(outcome, VerifyOutcome::Wait(WaitReason::LocalBranch));
}

#[test]
fn a_verification_waits_without_a_stamp_routes_or_descent() {
    let mut unstamped = doc();
    unstamped.commit = None;
    assert_eq!(
        verify(OWN, &[], &unstamped),
        VerifyOutcome::Wait(WaitReason::NoStamp)
    );
    let mut unrouted = doc();
    unrouted.routes.clear();
    assert_eq!(
        verify(OWN, &[], &unrouted),
        VerifyOutcome::Wait(WaitReason::NoRoutes)
    );
    let mut bad = doc();
    bad.routes.push("crates/{ledger".to_string());
    assert!(matches!(
        verify(OWN, &[], &bad),
        VerifyOutcome::Wait(WaitReason::BadRoute(_))
    ));
    let mut moved = doc();
    moved.commit = Some(MERGE_BASE.to_string());
    assert_eq!(
        verify(OWN, &[], &moved),
        VerifyOutcome::Wait(WaitReason::StampNotAncestor)
    );
}

#[test]
fn a_verification_waits_when_the_merge_base_is_missing_or_ancestry_fails() {
    let doc = doc();
    let pr_paths: Vec<String> = Vec::new();
    let failing = |_: &str, _: &str| -> anyhow::Result<bool> { anyhow::bail!("bad object") };
    let base = |merge_base, is_ancestor| {
        verify_applies(&VerifyContext {
            target: OWN,
            doc: &doc,
            part_routes: None,
            pr_paths: &pr_paths,
            merge_base,
            is_ancestor,
        })
    };
    assert_eq!(
        base(None, &descends),
        VerifyOutcome::Wait(WaitReason::NoMergeBase)
    );
    assert_eq!(
        base(Some("main"), &descends),
        VerifyOutcome::Wait(WaitReason::NoMergeBase)
    );
    assert!(matches!(
        base(Some(MERGE_BASE), &failing),
        VerifyOutcome::Wait(WaitReason::AncestryUnknown(_))
    ));
}

#[test]
fn a_doc_that_follows_a_part_is_checked_against_the_part_paths_too() {
    let mut follows = doc();
    follows.part = Some("ledger-refund".to_string());
    follows.follows_part = true;
    assert_eq!(
        verify(OWN, &["README.md"], &follows),
        VerifyOutcome::Wait(WaitReason::PartUnknown)
    );
    let part = vec!["crates/ledger/refund/**".to_string()];
    let pr_paths = vec!["crates/ledger/refund/mod.rs".to_string()];
    let outcome = |pr_paths: &[String]| {
        verify_applies(&VerifyContext {
            target: OWN,
            doc: &follows,
            part_routes: Some(&part),
            pr_paths,
            merge_base: Some(MERGE_BASE),
            is_ancestor: &descends,
        })
    };
    assert_eq!(
        outcome(&pr_paths),
        VerifyOutcome::Wait(WaitReason::TouchesRoute(pr_paths[0].clone()))
    );
    assert_eq!(
        outcome(&["README.md".to_string()]),
        VerifyOutcome::Apply {
            restamp: MERGE_BASE.to_string()
        }
    );
}
