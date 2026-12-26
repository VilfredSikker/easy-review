use std::collections::HashMap;

use super::*;

const PATH: &str = "src/a.rs";

const DIFF: &str = "\
diff --git a/src/a.rs b/src/a.rs
--- a/src/a.rs
+++ b/src/a.rs
@@ -1,7 +1,8 @@
 one
 two
 three
 four
+target
 five
 six
 seven
";

fn finding(line: Option<usize>, content: &str) -> Finding {
    serde_json::from_value(serde_json::json!({
        "id": "f1",
        "severity": "medium",
        "title": "claim",
        "hunk_index": 0,
        "line_start": line,
        "line_content": content,
    }))
    .unwrap()
}

fn file() -> DiffFile {
    parse_diff(DIFF).remove(0)
}

fn strings(lines: &[&str]) -> Vec<String> {
    lines.iter().map(|line| (*line).to_string()).collect()
}

#[test]
fn stamp_fills_empty_line_content_and_three_lines_on_each_side() {
    let mut f = finding(Some(5), "");
    stamp_finding(&mut f, &file());
    assert_eq!(f.line_content, "target");
    assert_eq!(f.context_before, strings(&["two", "three", "four"]));
    assert_eq!(f.context_after, strings(&["five", "six", "seven"]));
}

#[test]
fn stamp_keeps_the_agents_line_content_and_replaces_its_context() {
    let mut f = finding(Some(5), "target");
    f.context_before = strings(&["agent guess"]);
    stamp_finding(&mut f, &file());
    assert_eq!(f.line_content, "target");
    assert_eq!(f.context_before, strings(&["two", "three", "four"]));
}

#[test]
fn stamp_adds_no_context_when_the_agents_line_content_disagrees_with_the_diff() {
    let mut f = finding(Some(5), "something else");
    stamp_finding(&mut f, &file());
    assert_eq!(f.line_content, "something else");
    assert!(f.context_before.is_empty() && f.context_after.is_empty());
}

#[test]
fn stamp_skips_hunk_level_and_outside_hunk_findings() {
    for line in [None, Some(40)] {
        let mut f = finding(line, "");
        stamp_finding(&mut f, &file());
        assert_eq!(f.line_content, "", "{line:?}");
        assert!(f.context_before.is_empty() && f.context_after.is_empty());
    }
}

#[test]
fn stamp_finds_the_line_when_the_hunk_index_is_wrong() {
    let mut f = finding(Some(5), "");
    f.hunk_index = Some(3);
    stamp_finding(&mut f, &file());
    assert_eq!(f.line_content, "target");
    assert_eq!(f.hunk_index, Some(3), "the stored anchor is a key");
}

#[test]
fn stamp_findings_stamps_by_path_and_leaves_other_files_alone() {
    let mut files = HashMap::from([
        (PATH.to_string(), vec![finding(Some(5), "")]),
        ("src/other.rs".to_string(), vec![finding(Some(5), "")]),
    ]);
    stamp_findings(files.iter_mut(), DIFF);
    assert_eq!(files[PATH][0].line_content, "target");
    assert_eq!(files["src/other.rs"][0].line_content, "");
}

#[test]
fn empty_context_is_not_written() {
    let json = serde_json::to_value(finding(Some(5), "target")).unwrap();
    assert!(json.get("context_before").is_none());
    assert!(json.get("context_after").is_none());
}

#[test]
fn stamped_context_round_trips() {
    let mut f = finding(Some(5), "");
    stamp_finding(&mut f, &file());
    let read: Finding = serde_json::from_value(serde_json::to_value(&f).unwrap()).unwrap();
    assert_eq!(read.context_before, f.context_before);
    assert_eq!(read.context_after, f.context_after);
}

#[test]
fn context_is_not_in_the_agent_schema() {
    let schema = serde_json::to_string(&schemars::schema_for!(Finding)).unwrap();
    assert!(schema.contains("line_content"));
    assert!(!schema.contains("context_before"));
    assert!(!schema.contains("context_after"));
}

fn with_agent_context(line: Option<usize>, content: &str) -> Finding {
    let mut f = finding(line, content);
    f.context_before = strings(&["agent before"]);
    f.context_after = strings(&["agent after"]);
    f
}

fn assert_no_context(f: &Finding, case: &str) {
    assert!(
        f.context_before.is_empty() && f.context_after.is_empty(),
        "{case}: {:?} {:?}",
        f.context_before,
        f.context_after
    );
}

#[test]
fn agent_written_context_is_dropped_on_every_path_that_stamps_none() {
    let cases = [
        (
            "line text disagrees",
            with_agent_context(Some(5), "something else"),
        ),
        ("no line_start", with_agent_context(None, "")),
        ("line in no hunk", with_agent_context(Some(40), "")),
    ];
    for (case, mut f) in cases {
        stamp_finding(&mut f, &file());
        assert_no_context(&f, case);
    }
    let mut files = HashMap::from([(
        "src/absent.rs".to_string(),
        vec![with_agent_context(Some(5), "target")],
    )]);
    stamp_findings(files.iter_mut(), DIFF);
    assert_no_context(&files["src/absent.rs"][0], "file absent from the diff");
}

#[test]
fn anchor_at_takes_new_side_lines_only() {
    let file = parse_diff(
        "diff --git a/a.rs b/a.rs\n--- a/a.rs\n+++ b/a.rs\n@@ -1,3 +1,2 @@\n keep\n-gone\n-gone too\n+added\n",
    )
    .remove(0);
    assert_eq!(anchor_at(&file, 1).unwrap().line_content, "keep");
    let added = anchor_at(&file, 2).unwrap();
    assert_eq!(added.line_content, "added");
    assert_eq!(added.context_before, ["keep", "gone", "gone too"]);
    assert_eq!(
        anchor_at(&file, 3),
        None,
        "a deleted line is not on the new side"
    );
    assert_eq!(anchor_at(&file, 50), None);
}
