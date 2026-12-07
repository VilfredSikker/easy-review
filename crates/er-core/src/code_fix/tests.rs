use super::*;
use crate::attach::{attach_findings, DetachReason, FileFacts, Place};
use crate::diff::parse::parse_diff;
use crate::diff::{DiffLine, LineType};
use crate::review::ErFileReview;
use crate::status::FileStatus;

const PATH: &str = "src/a.rs";
const FIXED: &str = "    let a = b[i];\n    use_it(a);";

fn diff_with_lines_above(n: usize) -> Vec<DiffFile> {
    let mut lines = vec![" fn main() {".to_string()];
    lines.extend((1..=n).map(|i| format!("+    above({i});")));
    lines.extend(
        [
            "-    old();",
            "+    let a = b[i];",
            "+    use_it(a);",
            " }",
            " tail",
        ]
        .map(String::from),
    );
    let new_count = lines.iter().filter(|l| !l.starts_with('-')).count();
    let old_count = lines.iter().filter(|l| !l.starts_with('+')).count();
    let raw = format!(
        "diff --git a/{PATH} b/{PATH}\n--- a/{PATH}\n+++ b/{PATH}\n@@ -1,{old_count} +1,{new_count} @@\n{}\n",
        lines.join("\n")
    );
    parse_diff(&raw)
}

fn files() -> Vec<DiffFile> {
    diff_with_lines_above(0)
}

fn fix(line: Option<usize>, existing: Option<&str>, improved: Option<&str>) -> Finding {
    serde_json::from_value(serde_json::json!({
        "id": "f1",
        "severity": "medium",
        "title": "Unchecked index",
        "suggestion": "bound the index",
        "hunk_index": 0,
        "line_start": line,
        "line_content": "    let a = b[i];",
        "existing_code": existing,
        "improved_code": improved,
    }))
    .unwrap()
}

fn matching() -> Finding {
    fix(Some(2), Some(FIXED), Some("    let a = b.get(i);"))
}

fn review_of(findings: Vec<Finding>) -> ErReview {
    serde_json::from_value(serde_json::json!({
        "version": 1,
        "diff_hash": "h",
        "created_at": "t0",
        "files": {},
    }))
    .map(|mut review: ErReview| {
        review.files.insert(
            PATH.to_string(),
            ErFileReview {
                risk: crate::review::RiskLevel::Medium,
                risk_reason: String::new(),
                summary: String::new(),
                findings,
            },
        );
        review
    })
    .unwrap()
}

fn checked<F: Borrow<DiffFile>>(finding: Finding, files: &[F], lazy: bool) -> Finding {
    let mut review = review_of(vec![finding]);
    check_fixes(&mut review, files, lazy);
    review.files[PATH].findings[0].clone()
}

#[test]
fn fix_anchor_matches_new_side_lines() {
    let files = files();
    assert_eq!(
        fix_anchor(&matching(), DiffLookup::Parsed(&files[0])),
        FixAnchor::Matches
    );
    let with_newline = fix(Some(2), Some(&format!("{FIXED}\n")), Some(""));
    assert_eq!(
        fix_anchor(&with_newline, DiffLookup::Parsed(&files[0])),
        FixAnchor::Matches
    );
    let context = fix(Some(4), Some("}\ntail"), Some("}"));
    assert_eq!(
        fix_anchor(&context, DiffLookup::Parsed(&files[0])),
        FixAnchor::Matches
    );
    assert_eq!(
        checked(matching(), &files, false).fix_anchor,
        FixAnchor::Matches
    );
}

#[test]
fn fix_anchor_ignores_trailing_cr() {
    let files = files();
    let crlf = fix(
        Some(2),
        Some("    let a = b[i];\r\n    use_it(a);\r\n"),
        Some("x"),
    );
    assert_eq!(
        fix_anchor(&crlf, DiffLookup::Parsed(&files[0])),
        FixAnchor::Matches
    );
    let mut cr_diff = diff_with_lines_above(0);
    for line in &mut cr_diff[0].hunks[0].lines {
        line.content.push('\r');
    }
    assert_eq!(
        fix_anchor(&matching(), DiffLookup::Parsed(&cr_diff[0])),
        FixAnchor::Matches
    );
    let inner_cr = fix(
        Some(2),
        Some("    let a = b[i];\r \n    use_it(a);"),
        Some("x"),
    );
    assert_eq!(
        fix_anchor(&inner_cr, DiffLookup::Parsed(&files[0])),
        FixAnchor::Mismatch
    );
}

#[test]
fn fix_anchor_mismatch_keeps_the_finding() {
    let files = files();
    let edited = fix(
        Some(2),
        Some("    let a = b[j];\n    use_it(a);"),
        Some("x"),
    );
    let after = checked(edited, &files, false);
    assert_eq!(after.fix_anchor, FixAnchor::Mismatch);
    assert_eq!(after.title, "Unchecked index");
    assert_eq!(after.suggestion, "bound the index");
    assert_eq!(
        after.existing_code.as_deref(),
        Some("    let a = b[j];\n    use_it(a);")
    );
    assert_eq!(after.line_start, Some(2));

    let indented = fix(Some(2), Some("let a = b[i];"), Some("x"));
    assert_eq!(
        fix_anchor(&indented, DiffLookup::Parsed(&files[0])),
        FixAnchor::Mismatch
    );
    assert_eq!(
        fix_anchor(&matching(), DiffLookup::Absent),
        FixAnchor::Mismatch
    );
    let absent = checked(matching(), &[] as &[DiffFile], false);
    assert_eq!(absent.fix_anchor, FixAnchor::Mismatch);
    assert_eq!(absent.title, "Unchecked index");
}

#[test]
fn fix_anchor_follows_the_reattached_line() {
    let before = files();
    let after = diff_with_lines_above(2);
    let mut review = review_of(vec![matching()]);
    let facts = FileFacts {
        review_stale: true,
        ..FileFacts::default()
    };
    attach_findings(&mut review, &before, false, &facts);
    check_fixes(&mut review, &before, false);
    assert_eq!(
        review.files[PATH].findings[0].fix_anchor,
        FixAnchor::Matches
    );

    attach_findings(&mut review, &after, false, &facts);
    let finding = &review.files[PATH].findings[0];
    assert!(matches!(finding.place, Place::Moved { line_start: 4, .. }));
    assert_eq!(finding.line_start, Some(2), "the stored line stays");
    assert_eq!(
        fix_anchor(finding, DiffLookup::Parsed(&after[0])),
        FixAnchor::Matches
    );
    check_fixes(&mut review, &after, false);
    assert_eq!(
        review.files[PATH].findings[0].fix_anchor,
        FixAnchor::Matches
    );

    let mut unplaced = matching();
    unplaced.place = Place::Original;
    assert_eq!(
        fix_anchor(&unplaced, DiffLookup::Parsed(&after[0])),
        FixAnchor::Mismatch,
        "the stored line holds other code now"
    );
}

#[test]
fn fix_anchor_of_a_detached_finding_is_unchecked() {
    let files = files();
    for reason in [
        DetachReason::LineGone,
        DetachReason::FileLeftDiff,
        DetachReason::Ambiguous { near: Some(2) },
    ] {
        let mut finding = matching();
        finding.place = Place::detached(reason);
        assert_eq!(
            fix_anchor(&finding, DiffLookup::Parsed(&files[0])),
            FixAnchor::Unchecked
        );
        assert_eq!(
            fix_anchor(&finding, DiffLookup::Absent),
            FixAnchor::Unchecked
        );
    }
}

#[test]
fn fix_anchor_through_a_fold_is_unchecked() {
    let mut files = files();
    let lines = &mut files[0].hunks[0].lines;
    let at = lines
        .iter()
        .position(|line| line.new_num == Some(3))
        .unwrap();
    lines.insert(
        at,
        DiffLine {
            line_type: LineType::Fold(2),
            content: String::new(),
            old_num: None,
            new_num: None,
        },
    );
    assert_eq!(
        fix_anchor(&matching(), DiffLookup::Parsed(&files[0])),
        FixAnchor::Unchecked
    );
}

#[test]
fn fix_anchor_run_that_leaves_its_hunk_is_unchecked() {
    let files = files();
    let past_end = fix(Some(4), Some("}\ntail\nmore"), Some("x"));
    assert_eq!(
        fix_anchor(&past_end, DiffLookup::Parsed(&files[0])),
        FixAnchor::Unchecked
    );
    let outside = fix(Some(40), Some("anything"), Some("x"));
    assert_eq!(
        fix_anchor(&outside, DiffLookup::Parsed(&files[0])),
        FixAnchor::Unchecked
    );
}

#[test]
fn fix_anchor_without_line_start_is_no_fix() {
    let files = files();
    let unanchored = fix(None, Some(FIXED), Some("x"));
    assert_eq!(
        fix_anchor(&unanchored, DiffLookup::Parsed(&files[0])),
        FixAnchor::NoFix
    );
    assert_eq!(
        checked(unanchored, &files, false).fix_anchor,
        FixAnchor::NoFix
    );
    for (existing, improved) in [
        (None, Some("x")),
        (Some(FIXED), None),
        (Some(""), Some("x")),
        (None, None),
    ] {
        let finding = fix(Some(2), existing, improved);
        assert_eq!(
            fix_anchor(&finding, DiffLookup::Parsed(&files[0])),
            FixAnchor::NoFix
        );
    }
}

#[test]
fn fix_over_ten_lines_is_not_offered() {
    let files = files();
    let lines = |n: usize| vec!["x"; n].join("\n");
    let eleven = fix(Some(2), Some(&lines(MAX_EXISTING_LINES + 1)), Some("x"));
    assert_eq!(
        fix_anchor(&eleven, DiffLookup::Parsed(&files[0])),
        FixAnchor::NoFix
    );
    let ten = fix(Some(2), Some(&lines(MAX_EXISTING_LINES)), Some("x"));
    assert_eq!(
        fix_anchor(&ten, DiffLookup::Parsed(&files[0])),
        FixAnchor::Mismatch,
        "ten lines are offered, then checked"
    );
    let long_fix = fix(Some(2), Some(FIXED), Some(&lines(MAX_IMPROVED_LINES + 1)));
    assert_eq!(
        fix_anchor(&long_fix, DiffLookup::Parsed(&files[0])),
        FixAnchor::NoFix
    );
    let forty = fix(Some(2), Some(FIXED), Some(&lines(MAX_IMPROVED_LINES)));
    assert_eq!(
        fix_anchor(&forty, DiffLookup::Parsed(&files[0])),
        FixAnchor::Matches
    );
    let full = "y".repeat(MAX_FIX_BYTES);
    let full_existing = fix(Some(2), Some(&full), Some("x"));
    assert_eq!(
        fix_anchor(&full_existing, DiffLookup::Parsed(&files[0])),
        FixAnchor::Mismatch,
        "4096 bytes are offered, then checked"
    );
    let full_improved = fix(Some(2), Some(FIXED), Some(&full));
    assert_eq!(
        fix_anchor(&full_improved, DiffLookup::Parsed(&files[0])),
        FixAnchor::Matches
    );
    let wide = "y".repeat(MAX_FIX_BYTES + 1);
    let wide_existing = fix(Some(2), Some(&wide), Some("x"));
    assert_eq!(
        fix_anchor(&wide_existing, DiffLookup::Parsed(&files[0])),
        FixAnchor::NoFix
    );
    let wide_improved = fix(Some(2), Some(FIXED), Some(&wide));
    assert_eq!(
        fix_anchor(&wide_improved, DiffLookup::Parsed(&files[0])),
        FixAnchor::NoFix
    );
}

#[test]
fn lazy_unparsed_file_leaves_fix_unchecked() {
    let stub = DiffFile {
        path: PATH.to_string(),
        status: FileStatus::Modified,
        hunks: Vec::new(),
        adds: 2,
        dels: 1,
        compacted: false,
        raw_hunk_count: 1,
        similarity: None,
    };
    assert_eq!(
        fix_anchor(&matching(), DiffLookup::NotParsed),
        FixAnchor::Unchecked
    );
    let lazy = checked(matching(), std::slice::from_ref(&stub), true);
    assert_eq!(lazy.fix_anchor, FixAnchor::Unchecked);
    let compacted = DiffFile {
        compacted: true,
        ..stub
    };
    let compacted = checked(matching(), std::slice::from_ref(&compacted), false);
    assert_eq!(compacted.fix_anchor, FixAnchor::Unchecked);
    let parsed = files();
    assert_eq!(
        checked(matching(), &parsed, true).fix_anchor,
        FixAnchor::Matches
    );
}

#[test]
fn fix_anchor_finds_a_renamed_file_under_its_new_path() {
    let raw = format!(
        "diff --git a/{PATH} b/src/b.rs\nsimilarity index 90%\nrename from {PATH}\nrename to src/b.rs\n--- a/{PATH}\n+++ b/src/b.rs\n@@ -1,4 +1,5 @@\n fn main() {{\n-    old();\n+    let a = b[i];\n+    use_it(a);\n }}\n tail\n"
    );
    let renamed = parse_diff(&raw);
    assert_eq!(
        checked(matching(), &renamed, false).fix_anchor,
        FixAnchor::Matches
    );
}

#[test]
fn check_fixes_takes_shared_files() {
    let shared: Vec<std::sync::Arc<DiffFile>> =
        files().into_iter().map(std::sync::Arc::new).collect();
    assert_eq!(
        checked(matching(), &shared, false).fix_anchor,
        FixAnchor::Matches
    );
}

#[test]
fn leave_unchecked_overwrites_an_earlier_check() {
    let files = files();
    let mut review = review_of(vec![matching(), fix(Some(2), None, None)]);
    check_fixes(&mut review, &files, false);
    assert_eq!(
        review.files[PATH].findings[0].fix_anchor,
        FixAnchor::Matches
    );
    review.files.get_mut(PATH).unwrap().findings[1].fix_anchor = FixAnchor::Mismatch;
    leave_unchecked(&mut review);
    let anchors: Vec<FixAnchor> = review.files[PATH]
        .findings
        .iter()
        .map(|finding| finding.fix_anchor)
        .collect();
    assert_eq!(anchors, [FixAnchor::Unchecked, FixAnchor::NoFix]);
}
