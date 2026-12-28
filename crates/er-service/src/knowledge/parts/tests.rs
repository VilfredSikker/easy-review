use er_core::knowledge::{KnowledgeDoc, KnowledgeSource};

use super::*;

fn doc(id: &str, part: Option<&str>, routes: &[&str], follows: bool, edited: bool) -> KnowledgeDoc {
    KnowledgeDoc {
        id: id.to_string(),
        title: format!("{id} notes"),
        body: "How the ledger posts invoices.".to_string(),
        routes: routes.iter().map(ToString::to_string).collect(),
        part: part.map(str::to_string),
        commit: None,
        checked_at: "2026-12-20T10:00:00Z".to_string(),
        source: KnowledgeSource::Map,
        edited,
        follows_part: follows,
        extra: serde_json::Map::new(),
    }
}

fn artifact(docs: Vec<KnowledgeDoc>) -> KnowledgeArtifact {
    let mut artifact = KnowledgeArtifact::empty("northwind/ledger");
    artifact.docs = docs;
    artifact
}

fn map(parts: &[(&str, &[&str])]) -> PartRoutes {
    parts
        .iter()
        .map(|(id, paths)| {
            (
                (*id).to_string(),
                paths.iter().map(ToString::to_string).collect(),
            )
        })
        .collect()
}

#[test]
fn a_following_doc_takes_its_part_paths_and_an_edited_one_keeps_its_routes() {
    let mut held = artifact(vec![
        doc(
            "d-follow",
            Some("billing/invoices"),
            &["src/invoices/**"],
            true,
            false,
        ),
        doc(
            "d-edited",
            Some("billing/invoices"),
            &["src/invoices/**"],
            true,
            true,
        ),
        doc(
            "d-own",
            Some("billing/invoices"),
            &["src/invoices/**"],
            false,
            false,
        ),
        doc(
            "d-gone",
            Some("billing/refunds"),
            &["src/refunds/**"],
            true,
            false,
        ),
    ]);
    let parts = map(&[("billing/invoices", &["src/billing/invoices/**"])]);

    let moved = follow_parts(&mut held, &parts);

    assert_eq!(moved, ["d-follow"]);
    assert_eq!(held.docs[0].routes, ["src/billing/invoices/**"]);
    assert_eq!(held.docs[1].routes, ["src/invoices/**"]);
    assert_eq!(held.docs[2].routes, ["src/invoices/**"]);
    assert_eq!(held.docs[3].routes, ["src/refunds/**"]);
    assert!(follow_parts(&mut held, &parts).is_empty());
}

#[test]
fn bad_and_repeated_part_paths_are_dropped_and_a_part_with_none_left_changes_nothing() {
    let parts = map(&[
        (
            "tax",
            &["src/tax/**", "src/{tax", "src/tax/**", "src/rates/*.ts"],
        ),
        ("pay", &["src/***"]),
    ]);
    assert_eq!(
        part_route(&parts, "tax").unwrap(),
        ["src/tax/**", "src/rates/*.ts"]
    );
    assert_eq!(part_route(&parts, "pay"), None);

    let mut held = artifact(vec![doc(
        "d-pay",
        Some("pay"),
        &["src/pay/**"],
        true,
        false,
    )]);
    assert!(follow_parts(&mut held, &parts).is_empty());
    assert_eq!(held.docs[0].routes, ["src/pay/**"]);
}

#[test]
fn routes_stop_at_the_doc_limit() {
    let paths: Vec<String> = (0..MAX_ROUTES_PER_DOC + 5)
        .map(|n| format!("src/part{n}/**"))
        .collect();
    assert_eq!(routes_of(&paths).len(), MAX_ROUTES_PER_DOC);
}
