use super::*;
use serde_json::json;

const STAMP: &str = "0123456789abcdef0123456789abcdef01234567";

fn doc(id: &str) -> KnowledgeDoc {
    KnowledgeDoc {
        id: id.to_string(),
        title: "Posting entries".to_string(),
        body: "# Posting\n\nEntries post through `ledger::post`.\n".to_string(),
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

fn pending(id: &str, kind: PendingKind) -> PendingKnowledge {
    let (doc_id, body) = match kind {
        PendingKind::Verify => (Some("posting".to_string()), None),
        PendingKind::Content => (Some("posting".to_string()), Some("New text.".to_string())),
        _ => (None, Some("# Refunds\n".to_string())),
    };
    PendingKnowledge {
        id: id.to_string(),
        doc_id,
        kind,
        body,
        reason: "The posting path moved.".to_string(),
        from: ProposalFrom {
            trigger: ProposalTrigger::ReviewRun,
            run: Some("run-1".to_string()),
            pr: Some(42),
            finding_keys: vec!["rk-1".to_string()],
            from_contributor: false,
            extra: Map::new(),
        },
        created_at: "2026-12-02T00:00:00Z".to_string(),
        extra: Map::new(),
    }
}

fn artifact() -> KnowledgeArtifact {
    let mut artifact = KnowledgeArtifact::empty("northwind/ledger");
    artifact.docs.push(doc("posting"));
    artifact.pending.push(pending("p-1", PendingKind::Verify));
    artifact.pending.push(pending("p-2", PendingKind::Content));
    artifact.pending.push(pending("p-3", PendingKind::NewDoc));
    artifact
}

#[test]
fn a_known_artifact_round_trips_and_checks() {
    let artifact = artifact();
    artifact.check().unwrap();
    let value = serde_json::to_value(&artifact).unwrap();
    assert!(value.get("unread").is_none());
    assert_eq!(value["settings"]["stale_threshold_pct"], 30);
    assert_eq!(value["docs"][0]["source"], "user");
    assert_eq!(value["pending"][2]["kind"], "new_doc");
    assert_eq!(value["pending"][0]["from"]["trigger"], "review_run");
    let back: KnowledgeArtifact = serde_json::from_value(value).unwrap();
    assert_eq!(back, artifact);
}

#[test]
fn unknown_fields_and_values_survive_a_round_trip() {
    let mut doc = serde_json::to_value(doc("posting")).unwrap();
    doc["source"] = json!({"bot": "crawler"});
    doc["confidence"] = json!(0.5);
    let mut item = serde_json::to_value(pending("p-1", PendingKind::Verify)).unwrap();
    item["kind"] = json!("rename");
    item["from"]["trigger"] = json!("nightly");
    item["from"]["depth"] = json!(2);
    let raw = json!({
        "repo": "northwind/ledger",
        "docs": [doc.clone()],
        "pending": [item.clone()],
        "settings": {"stale_threshold_pct": 40, "aging_pct": 10},
        "layout": "v2"
    });
    let artifact: KnowledgeArtifact = serde_json::from_value(raw.clone()).unwrap();
    artifact.check().unwrap();
    assert!(matches!(
        artifact.docs[0].source,
        KnowledgeSource::Unknown(_)
    ));
    assert!(matches!(artifact.pending[0].kind, PendingKind::Unknown(_)));
    assert_eq!(serde_json::to_value(&artifact).unwrap(), raw);
}

#[test]
fn a_bad_entry_is_dropped_on_read_and_named_by_check() {
    let raw = json!({
        "repo": "northwind/ledger",
        "docs": [serde_json::to_value(doc("posting")).unwrap(), {"id": "half"}],
        "pending": [{"id": 3}],
        "settings": {"stale_threshold_pct": 900}
    });
    let artifact: KnowledgeArtifact = serde_json::from_value(raw).unwrap();
    assert_eq!(artifact.docs.len(), 1);
    assert!(artifact.pending.is_empty());
    assert_eq!(artifact.settings, KnowledgeSettings::default());
    assert_eq!(artifact.unread.len(), 3);
    let KnowledgeError::Unread(entries) = artifact.check().unwrap_err() else {
        panic!("expected unread entries");
    };
    assert!(entries[0].starts_with("docs[1]"));
    assert!(entries[1].starts_with("pending[0]"));
    assert!(entries[2].starts_with("settings"));
}

#[test]
fn a_missing_list_or_setting_reads_as_empty_and_default() {
    let artifact: KnowledgeArtifact =
        serde_json::from_value(json!({"repo": "northwind/ledger"})).unwrap();
    assert_eq!(artifact, KnowledgeArtifact::empty("northwind/ledger"));
    artifact.check().unwrap();
}

#[test]
fn a_proposal_with_no_contributor_flag_is_treated_as_a_contributors() {
    let mut item = serde_json::to_value(pending("p-1", PendingKind::Verify)).unwrap();
    item["from"]
        .as_object_mut()
        .unwrap()
        .remove("from_contributor");
    let item: PendingKnowledge = serde_json::from_value(item).unwrap();
    assert!(item.from.from_contributor);
}

#[test]
fn the_caps_refuse_an_artifact_over_them() {
    let mut artifact = KnowledgeArtifact::empty("northwind/ledger");
    artifact.docs = (0..MAX_DOCS).map(|n| doc(&format!("d-{n}"))).collect();
    artifact.check().unwrap();
    artifact.docs.push(doc("one-more"));
    assert!(matches!(
        artifact.check(),
        Err(KnowledgeError::TooMany { what: "docs", .. })
    ));

    let mut artifact = KnowledgeArtifact::empty("northwind/ledger");
    artifact.docs.push(doc("posting"));
    artifact.pending = (0..=MAX_PENDING)
        .map(|n| pending(&format!("p-{n}"), PendingKind::Verify))
        .collect();
    assert!(matches!(
        artifact.check(),
        Err(KnowledgeError::TooMany {
            what: "pending items",
            ..
        })
    ));
}

#[test]
fn a_body_over_the_byte_cap_is_refused() {
    let mut big = doc("posting");
    big.body = "a".repeat(MAX_BODY_BYTES);
    assert!(clean_doc(big.clone()).is_ok());
    big.body.push('a');
    assert!(clean_doc(big).unwrap_err().to_string().contains("limit"));
}

#[test]
fn routes_are_checked_with_the_route_rules() {
    let mut bad = doc("posting");
    bad.routes = vec!["crates/{ledger".to_string()];
    let error = clean_doc(bad).unwrap_err().to_string();
    assert!(error.contains("route"), "{error}");
    let mut many = doc("posting");
    many.routes = (0..=MAX_ROUTES_PER_DOC)
        .map(|n| format!("dir{n}/**"))
        .collect();
    assert!(clean_doc(many).is_err());
}

#[test]
fn hidden_characters_are_cleaned_on_the_way_in_and_refused_at_rest() {
    let mut raw = doc("posting");
    raw.title = "Posting\u{202E} entries\n".to_string();
    raw.body = "# Posting\r\n\u{200B}ok\n".to_string();
    let cleaned = clean_doc(raw.clone()).unwrap();
    assert_eq!(cleaned.title, "Posting entries");
    assert_eq!(cleaned.body, "# Posting\nok\n");
    let mut artifact = KnowledgeArtifact::empty("northwind/ledger");
    artifact.docs.push(raw);
    let error = artifact.check().unwrap_err().to_string();
    assert!(
        error.contains("its title holds text that is not stored clean"),
        "{error}"
    );

    for hidden in [
        "crates/\u{202E}post/**",
        "crates/\u{200B}post/**",
        "crates/post\n/**",
    ] {
        let mut routed = doc("posting");
        routed.routes = vec![hidden.to_string()];
        let error = clean_doc(routed.clone()).unwrap_err().to_string();
        assert!(error.contains("hidden or control character"), "{error}");
        let mut artifact = KnowledgeArtifact::empty("northwind/ledger");
        artifact.docs.push(routed);
        let error = artifact.check().unwrap_err().to_string();
        assert!(error.contains("hidden or control character"), "{error}");
    }
}

#[test]
fn a_stamp_time_must_be_an_rfc3339_time() {
    for bad in [
        "yesterday",
        " 2026-12-01T00:00:00Z",
        "2026-12-01T00:00:00Z\u{202E}",
    ] {
        let mut stamped = doc("posting");
        stamped.checked_at = bad.to_string();
        let error = clean_doc(stamped).unwrap_err().to_string();
        assert!(error.contains("checked_at"), "{error}");
        let mut item = pending("p-1", PendingKind::Verify);
        item.created_at = bad.to_string();
        let error = clean_pending(item).unwrap_err().to_string();
        assert!(error.contains("created_at"), "{error}");
    }
}

#[test]
fn a_duplicate_id_is_refused() {
    let mut artifact = artifact();
    artifact.docs.push(doc("posting"));
    assert!(matches!(
        artifact.check(),
        Err(KnowledgeError::DuplicateId { what: "docs", .. })
    ));
}

#[test]
fn a_pending_item_must_have_the_shape_of_its_kind() {
    let mut verify = pending("p-1", PendingKind::Verify);
    verify.body = Some("text".to_string());
    assert!(clean_pending(verify).is_err());
    let mut content = pending("p-2", PendingKind::Content);
    content.doc_id = None;
    assert!(clean_pending(content).is_err());
    let mut new_doc = pending("p-3", PendingKind::NewDoc);
    new_doc.doc_id = Some("posting".to_string());
    assert!(clean_pending(new_doc).is_err());
}

#[test]
fn a_commit_stamp_must_be_an_object_id() {
    let mut short = doc("posting");
    short.commit = Some("abc123".to_string());
    assert!(clean_doc(short).is_err());
    let mut none = doc("posting");
    none.commit = None;
    assert!(clean_doc(none).is_ok());
    assert!(is_commit(&"f".repeat(64)));
    assert!(!is_commit(&"F".repeat(40)));
}

#[test]
fn a_threshold_outside_one_to_a_hundred_is_refused() {
    let mut artifact = artifact();
    for pct in [0, 101] {
        artifact.settings.stale_threshold_pct = pct;
        assert_eq!(artifact.check(), Err(KnowledgeError::Threshold(pct)));
    }
}

#[test]
fn a_doc_that_follows_a_part_names_it() {
    let mut follows = doc("posting");
    follows.follows_part = true;
    assert!(clean_doc(follows.clone()).is_err());
    follows.part = Some("ledger-core".to_string());
    assert!(clean_doc(follows).is_ok());
}
