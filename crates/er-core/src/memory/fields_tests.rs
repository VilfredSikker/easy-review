use super::*;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct OldBuildEntry {
    id: String,
    text: String,
    source: MemorySource,
    #[serde(default, skip_serializing_if = "MemoryOrigin::is_user")]
    origin: MemoryOrigin,
    #[serde(default)]
    evidence: Vec<serde_json::Value>,
    enabled: bool,
    created_at: String,
    updated_at: String,
    #[serde(default)]
    edited: bool,
    #[serde(flatten)]
    extra: serde_json::Map<String, serde_json::Value>,
}

fn proposed() -> MemoryEntry {
    MemoryEntry {
        id: "agent-1".to_string(),
        text: "Postings are append-only.".to_string(),
        source: MemorySource::User,
        origin: MemoryOrigin::User,
        evidence: Vec::new(),
        enabled: false,
        created_at: "2026-12-01T00:00:00Z".to_string(),
        updated_at: "2026-12-01T00:00:00Z".to_string(),
        edited: false,
        scope: Some("crates/ledger-store/**".to_string()),
        kind: Some(MemoryKind::Check),
        proposal: Some(MemoryProposal {
            run: "run-7".to_string(),
            pr: Some(421),
            flow: "deep".to_string(),
            from_contributor: true,
            finding_keys: vec!["crates/ledger-store/post.rs::update".to_string()],
            extra: serde_json::Map::new(),
        }),
        extra: serde_json::Map::new(),
    }
}

#[test]
fn an_old_build_keeps_the_new_fields_through_extra() {
    let written = serde_json::to_value(proposed()).unwrap();
    let old: OldBuildEntry = serde_json::from_value(written.clone()).unwrap();
    assert_eq!(old.extra["scope"], "crates/ledger-store/**");
    assert_eq!(old.extra["kind"], "check");
    assert_eq!(old.extra["proposal"]["pr"], 421);
    let rewritten = serde_json::to_value(&old).unwrap();
    assert_eq!(rewritten, written);
    let back: MemoryEntry = serde_json::from_value(rewritten).unwrap();
    assert_eq!(back, proposed());
}

#[test]
fn an_entry_without_the_new_fields_writes_none_of_them() {
    let mut plain = proposed();
    plain.scope = None;
    plain.kind = None;
    plain.proposal = None;
    let written = serde_json::to_value(&plain).unwrap();
    let keys = written.as_object().unwrap();
    assert!(!keys.contains_key("scope"));
    assert!(!keys.contains_key("kind"));
    assert!(!keys.contains_key("proposal"));
}

#[test]
fn an_unreadable_new_field_drops_that_field_and_keeps_the_entry() {
    let mut raw = serde_json::to_value(proposed()).unwrap();
    raw["scope"] = serde_json::json!(7);
    raw["proposal"] = serde_json::json!("not an object");
    let artifact: MemoryArtifact = serde_json::from_value(serde_json::json!({
        "repo": "northwind/ledger",
        "entries": [raw],
    }))
    .unwrap();
    assert_eq!(artifact.entries.len(), 1);
    let entry = &artifact.entries[0];
    assert_eq!(entry.scope, None);
    assert_eq!(entry.proposal, None);
    assert_eq!(entry.kind, Some(MemoryKind::Check));
}

#[test]
fn an_unknown_kind_and_proposal_keys_from_a_newer_build_round_trip() {
    let mut raw = serde_json::to_value(proposed()).unwrap();
    raw["kind"] = serde_json::json!("guide");
    raw["proposal"]["reply_ids"] = serde_json::json!(["r-1"]);
    let entry: MemoryEntry = serde_json::from_value(raw.clone()).unwrap();
    assert_eq!(
        entry.kind,
        Some(MemoryKind::Unknown(serde_json::json!("guide")))
    );
    assert_eq!(serde_json::to_value(&entry).unwrap(), raw);
}

#[test]
fn the_scope_is_trimmed_and_a_blank_one_is_no_scope() {
    let mut entry = proposed();
    entry.scope = Some("  src/ledger/**  ".to_string());
    assert_eq!(entry.scope(), Some("src/ledger/**"));
    entry.scope = Some("   ".to_string());
    assert_eq!(entry.scope(), None);
}
