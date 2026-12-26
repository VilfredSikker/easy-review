use std::collections::BTreeSet;

use er_core::proposals::KnowledgeProposal;

use super::{merge, FinderProposals};
use crate::agent_jobs::stage_job::StagedProposals;

fn finder(lens: &str, raw: serde_json::Value, evidence: &[&str]) -> FinderProposals {
    FinderProposals {
        lens: lens.to_string(),
        staged: StagedProposals {
            raw: Ok(raw.to_string()),
            evidence: evidence.iter().map(|key| (*key).to_string()).collect(),
        },
    }
}

fn broken(lens: &str) -> FinderProposals {
    FinderProposals {
        lens: lens.to_string(),
        staged: StagedProposals {
            raw: Ok("{ not json".to_string()),
            evidence: BTreeSet::new(),
        },
    }
}

fn docs(ids: &[&str]) -> BTreeSet<String> {
    ids.iter().map(|id| (*id).to_string()).collect()
}

#[test]
fn two_finders_proposing_the_same_doc_text_give_one_change() {
    let general = finder(
        "general",
        serde_json::json!({"knowledge": [{
            "body": "# Refunds\nRefunds reverse a posted transfer.",
            "reason": "No doc covers refunds"
        }]}),
        &[],
    );
    let security = finder(
        "security",
        serde_json::json!({"knowledge": [{
            "body": "# Refunds\n  Refunds reverse   a posted transfer.",
            "reason": "Refunds are undocumented"
        }]}),
        &[],
    );

    let merged = merge(&[general, security], &docs(&[])).unwrap();

    assert_eq!(merged.knowledge.len(), 1, "{merged:?}");
    assert!(merged.dropped.is_empty(), "{:?}", merged.dropped);
}

#[test]
fn two_finders_proposing_the_same_memory_text_give_one_entry_with_both_keys() {
    let general = finder(
        "general",
        serde_json::json!({"memory": [{
            "text": "Ledger amounts are integer cents",
            "evidence": ["key-general"]
        }]}),
        &["key-general"],
    );
    let security = finder(
        "security",
        serde_json::json!({"memory": [{
            "text": "Ledger amounts  are integer cents",
            "evidence": ["key-security"]
        }]}),
        &["key-security"],
    );

    let merged = merge(&[general, security], &docs(&[])).unwrap();

    assert_eq!(merged.memory.len(), 1, "{merged:?}");
    assert_eq!(merged.memory[0].evidence, ["key-general", "key-security"]);
}

#[test]
fn evidence_from_another_finder_is_not_borrowed() {
    let general = finder(
        "general",
        serde_json::json!({"memory": [{
            "text": "Ledger amounts are integer cents",
            "evidence": ["key-security"]
        }]}),
        &["key-general"],
    );
    let security = finder("security", serde_json::json!({}), &["key-security"]);

    let merged = merge(&[general, security], &docs(&[])).unwrap();

    assert!(merged.memory.is_empty(), "{merged:?}");
    assert!(
        merged
            .dropped
            .iter()
            .all(|note| note.starts_with("general: ")),
        "{:?}",
        merged.dropped
    );
}

#[test]
fn the_same_verification_from_two_finders_is_kept_once() {
    let ask = serde_json::json!({"knowledge": [{"doc_id": "ledger-posting", "verify": true}]});
    let merged = merge(
        &[
            finder("general", ask.clone(), &[]),
            finder("testing", ask, &[]),
        ],
        &docs(&["ledger-posting"]),
    )
    .unwrap();

    assert_eq!(
        merged.knowledge,
        [KnowledgeProposal::Verify {
            doc_id: "ledger-posting".to_string()
        }]
    );
}

#[test]
fn a_broken_file_beside_a_good_one_is_noted_and_the_good_one_kept() {
    let general = finder(
        "general",
        serde_json::json!({"knowledge": [{"body": "# Refunds", "reason": "Missing"}]}),
        &[],
    );

    let merged = merge(&[general, broken("security")], &docs(&[])).unwrap();

    assert_eq!(merged.knowledge.len(), 1);
    assert_eq!(merged.dropped.len(), 1, "{:?}", merged.dropped);
    assert!(
        merged.dropped[0].starts_with("security: proposals.json is not JSON"),
        "{:?}",
        merged.dropped
    );
}

#[test]
fn only_broken_files_refuse_the_run() {
    let refused = merge(&[broken("general"), broken("security")], &docs(&[])).unwrap_err();

    assert!(refused.starts_with("general: "), "{refused}");
    assert!(refused.contains("; security: "), "{refused}");
}
