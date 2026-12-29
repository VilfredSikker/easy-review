use super::*;

const DECLARED: &str = include_str!("../../../../er-core/src/arch/fixtures/declared.er-arch.json");

fn names(from: &str, to: &str) -> ExceptionNames {
    ExceptionNames {
        from: from.into(),
        to: to.into(),
        path: None,
    }
}

fn exceptions(text: &str) -> Vec<serde_json::Value> {
    let doc: serde_json::Value = serde_json::from_str(&scan::without_comments(text)).unwrap();
    doc["rules"]["exceptions"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

#[test]
fn an_exception_lands_at_the_end_of_the_list_and_leaves_the_rest_of_the_file_as_it_was() {
    let text = "{\n  \"layers\": [\"Front\", \"Core\"],\n  \"rules\": {\n    \"exceptions\": [\n      { \"from\": \"cli\", \"to\": \"disk\" }\n    ]\n  }\n}\n";
    let next = with_exception(text, &names("web", "service:stripe"))
        .unwrap()
        .unwrap();
    assert_eq!(
        next,
        "{\n  \"layers\": [\"Front\", \"Core\"],\n  \"rules\": {\n    \"exceptions\": [\n      { \"from\": \"cli\", \"to\": \"disk\" },\n      { \"from\": \"web\", \"to\": \"service:stripe\", \"why\": \"Marked as on purpose from the er Map.\" }\n    ]\n  }\n}\n"
    );
}

#[test]
fn a_model_with_no_rules_or_no_list_gains_them_and_keeps_its_comments() {
    let bare = "{\n  // the parts\n  \"parts\": []\n}\n";
    let next = with_exception(bare, &names("web", "api")).unwrap().unwrap();
    assert!(next.contains("// the parts"));
    assert_eq!(exceptions(&next).len(), 1);
    assert_eq!(exceptions(&next)[0]["to"], "api");

    let no_list = "{ \"rules\": { \"ports\": { \"disk\": \"store\" } } }";
    let next = with_exception(no_list, &names("web", "api"))
        .unwrap()
        .unwrap();
    assert_eq!(exceptions(&next)[0]["from"], "web");

    let empty = "{\n  \"rules\": {\n    \"exceptions\": [\n    ]\n  }\n}\n";
    let next = with_exception(empty, &names("web", "api"))
        .unwrap()
        .unwrap();
    assert_eq!(exceptions(&next).len(), 1);

    let nothing = "{}";
    let next = with_exception(nothing, &names("web", "api"))
        .unwrap()
        .unwrap();
    assert_eq!(exceptions(&next).len(), 1);
}

#[test]
fn the_same_exception_twice_writes_nothing_and_a_file_of_another_shape_is_refused() {
    let held = r#"{"rules": {"exceptions": [{"from": "web", "to": "api", "why": "old"}]}}"#;
    assert_eq!(with_exception(held, &names("web", "api")), Ok(None));
    let by_path =
        r#"{"rules": {"exceptions": [{"from": "web", "to": "api", "path": "src/web/a.ts"}]}}"#;
    assert!(with_exception(by_path, &names("web", "api"))
        .unwrap()
        .is_some());
    for broken in [
        "[]",
        "{\"rules\": []}",
        "{\"rules\": {\"exceptions\": {}}}",
        "{\"rules\": ",
        "{} {}",
    ] {
        assert!(matches!(
            with_exception(broken, &names("web", "api")),
            Err(MarkError::Shape(_))
        ));
    }
}

#[test]
fn marking_a_call_writes_architecture_json_and_the_map_then_reads_it() {
    let dir = tempfile::tempdir().unwrap();
    let facts = ArchFacts::parse(DECLARED).unwrap();
    let marked = mark_on_purpose(dir.path(), &facts, "web", "x-svc-stripe").unwrap();
    assert_eq!(marked.path, dir.path().join("architecture.json"));
    assert!(marked.added);
    let text = std::fs::read_to_string(&marked.path).unwrap();
    assert_eq!(exceptions(&text)[0]["to"], "service:stripe");

    let again = mark_on_purpose(dir.path(), &facts, "web", "x-svc-stripe").unwrap();
    assert!(!again.added);

    let bypassed = |facts: &ArchFacts| {
        er_core::arch::findings(facts)
            .port_bypasses
            .iter()
            .any(|b| b.from == "web" && b.to == "x-svc-stripe")
    };
    assert!(bypassed(&facts));
    assert!(!bypassed(&facts_with_marks(facts, dir.path())));
}

#[test]
fn a_hidden_model_is_edited_where_it_is_and_an_unknown_call_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join(".architecture.json"), "{}\n").unwrap();
    let facts = ArchFacts::parse(DECLARED).unwrap();
    let marked = mark_on_purpose(dir.path(), &facts, "ledger", "x-disk").unwrap();
    assert_eq!(marked.path, dir.path().join(".architecture.json"));
    assert!(!dir.path().join("architecture.json").exists());
    assert!(matches!(
        mark_on_purpose(dir.path(), &facts, "nowhere", "x-disk"),
        Err(MarkError::NotOnMap { .. })
    ));
}

#[test]
fn a_model_over_the_size_cap_is_refused_and_left_as_it_was() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("architecture.json");
    let big = format!("{{\"pad\": \"{}\"}}", "x".repeat(MAX_MODEL_BYTES as usize));
    std::fs::write(&path, &big).unwrap();
    let facts = ArchFacts::parse(DECLARED).unwrap();
    assert_eq!(
        mark_on_purpose(dir.path(), &facts, "web", "x-svc-stripe"),
        Err(MarkError::TooBig("architecture.json".into()))
    );
    assert_eq!(std::fs::read_to_string(&path).unwrap(), big);
}

#[test]
fn a_trailing_comma_before_a_comment_is_dropped_so_the_marks_still_read() {
    let text = "{\n  \"rules\": {\n    \"exceptions\": [\n      { \"from\": \"cli\", \"to\": \"disk\" }, // cache\n      /* none yet */\n    ],\n  },\n}\n";
    assert_eq!(exceptions(text).len(), 1);
    let next = with_exception(text, &names("web", "api")).unwrap().unwrap();
    let held = exceptions(&next);
    assert_eq!(held.len(), 2);
    assert_eq!(held[1]["from"], "web");
    assert_eq!(
        scan::without_comments("{ \"why\": \"a, ]\" }"),
        "{ \"why\": \"a, ]\" }"
    );
}

#[test]
fn a_new_entry_takes_the_indent_of_the_entry_before_it() {
    let four = "{\n    \"rules\": {\n        \"exceptions\": [\n            { \"from\": \"cli\", \"to\": \"disk\" }\n        ]\n    }\n}\n";
    let next = with_exception(four, &names("web", "api")).unwrap().unwrap();
    assert!(next.contains("\"disk\" },\n            { \"from\": \"web\""));

    let tabs = "{\n\t\"rules\": {\n\t\t\"ports\": {}\n\t}\n}\n";
    let next = with_exception(tabs, &names("web", "api")).unwrap().unwrap();
    assert!(next.contains("{},\n\t\t\"exceptions\": [\n\t\t\t{ \"from\": \"web\""));
    assert_eq!(exceptions(&next).len(), 1);
}

#[test]
fn a_file_with_barewords_that_are_not_json_is_refused() {
    for broken in [
        "{ \"rules\": foo }",
        "{ \"layers\": NaN, \"rules\": {} }",
        "{ \"strict\": True }",
    ] {
        assert!(matches!(
            with_exception(broken, &names("web", "api")),
            Err(MarkError::Shape(_))
        ));
    }
}

#[test]
fn an_exception_for_a_folder_inside_a_part_carries_its_path_and_is_written_once() {
    let mut names = names("web", "service:stripe");
    names.path = Some("src/web/routes/**".into());
    let text = "{\n  \"rules\": {\n    \"exceptions\": [\n      { \"from\": \"web\", \"to\": \"service:stripe\" }\n    ]\n  }\n}\n";
    let next = with_exception(text, &names).unwrap().unwrap();
    let written = exceptions(&next);
    assert_eq!(written.len(), 2);
    assert_eq!(written[1]["path"], "src/web/routes/**");
    assert!(with_exception(&next, &names).unwrap().is_none());
}
