use crate::diff::LineType;

pub fn annotate_diff_raw(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() * 2);
    let mut h: i64 = -1;
    let mut n: i64 = 0;
    let mut o: i64 = 0;
    let mut in_header = false;
    for line in raw.lines() {
        if line.starts_with("diff --git") {
            h = -1;
            in_header = true;
        } else if in_header && (line.starts_with("+++") || line.starts_with("---")) {
        } else if let Some(rest) = line.strip_prefix("@@ ") {
            in_header = false;
            h += 1;
            n = parse_hunk_new_start(rest).map(|v| v - 1).unwrap_or(0);
            o = parse_hunk_old_start(rest).map(|v| v - 1).unwrap_or(0);
            out.push_str(&format!("[h{h}] "));
        } else if line.starts_with('+') {
            n += 1;
            out.push_str(&format!("[h{h} L{n}] "));
        } else if line.starts_with('-') {
            o += 1;
            out.push_str(&format!("[h{h} L-{o}] "));
        } else if line.starts_with(' ') {
            o += 1;
            n += 1;
            out.push_str(&format!("[h{h} L{n}] "));
        }
        out.push_str(line);
        out.push('\n');
    }
    out
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScopedInputs {
    diff_hash: String,
    files: Vec<(&'static str, String)>,
}

impl ScopedInputs {
    pub fn new(filtered: &str, scope_paths: &[String]) -> Self {
        let diff_hash = crate::hash::compute_diff_hash(filtered);
        let mut manifest = String::new();
        for path in scope_paths {
            manifest.push_str(path);
            manifest.push('\n');
        }
        Self {
            files: vec![
                ("diff-tmp", filtered.to_string()),
                ("diff-annotated", annotate_diff_raw(filtered)),
                (".diff-tmp.sha256", diff_hash.clone()),
                ("review-files.txt", manifest),
            ],
            diff_hash,
        }
    }

    #[must_use]
    pub fn with_file(mut self, name: &'static str, text: String) -> Self {
        self.files.push((name, text));
        self
    }

    pub fn diff_hash(&self) -> &str {
        &self.diff_hash
    }

    pub fn files(&self) -> &[(&'static str, String)] {
        &self.files
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HunkTarget {
    pub path: String,
    pub line: Option<usize>,
    pub hunk: Option<usize>,
}

pub fn hunks_for_findings(raw_diff: &str, targets: &[HunkTarget]) -> String {
    let files = crate::diff::parse_diff(raw_diff);
    let mut out = String::new();
    let mut seen: Vec<(String, usize)> = Vec::new();

    for HunkTarget { path, line, hunk } in targets {
        let Some(file) = files.iter().find(|f| &f.path == path) else {
            continue;
        };
        let found = match (line, hunk) {
            (Some(target), _) => file
                .hunks
                .iter()
                .enumerate()
                .find(|(_, h)| h.lines.iter().any(|dl| dl.new_num == Some(*target))),
            (None, Some(index)) => file.hunks.get(*index).map(|h| (*index, h)),
            (None, None) => file.hunks.first().map(|h| (0, h)),
        };
        let Some((index, hunk)) = found else {
            continue;
        };
        if seen.contains(&(path.clone(), index)) {
            continue;
        }
        seen.push((path.clone(), index));

        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str("--- a/");
        out.push_str(path);
        out.push_str("\n+++ b/");
        out.push_str(path);
        out.push('\n');
        out.push_str(&hunk.header);
        out.push('\n');
        for dl in &hunk.lines {
            out.push(line_prefix(dl.line_type));
            out.push_str(&dl.content);
            out.push('\n');
        }
    }
    out
}

const fn line_prefix(line_type: LineType) -> char {
    match line_type {
        LineType::Add => '+',
        LineType::Delete => '-',
        LineType::Context | LineType::Fold(_) => ' ',
    }
}

fn parse_hunk_new_start(rest: &str) -> Option<i64> {
    let (_, after_plus) = rest.split_once('+')?;
    let num: String = after_plus
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    num.parse().ok()
}

fn parse_hunk_old_start(rest: &str) -> Option<i64> {
    let num: String = rest
        .strip_prefix('-')?
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    num.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target(path: &str, line: Option<usize>, hunk: Option<usize>) -> HunkTarget {
        HunkTarget {
            path: path.to_string(),
            line,
            hunk,
        }
    }

    const TWO_HUNK_DIFF: &str = concat!(
        "diff --git a/src/a.rs b/src/a.rs\n",
        "--- a/src/a.rs\n",
        "+++ b/src/a.rs\n",
        "@@ -1,3 +1,4 @@\n",
        " fn first() {}\n",
        "+    let key = input;\n",
        " }\n",
        "@@ -40,3 +41,2 @@\n",
        " fn far_away() {}\n",
        "-    old();\n",
        " }\n",
    );

    const FIXTURE_DIFF: &str = "diff --git a/src/foo.rs b/src/foo.rs\nindex 0000000..1111111 100644\n--- a/src/foo.rs\n+++ b/src/foo.rs\n@@ -1,2 +1,3 @@\n fn foo() {}\n+fn bar() {}\n-fn baz() {}\n fn qux() {}\n";

    #[test]
    fn hunks_for_findings_takes_only_the_anchored_hunk() {
        let diff = concat!(
            "diff --git a/src/a.rs b/src/a.rs\n",
            "--- a/src/a.rs\n",
            "+++ b/src/a.rs\n",
            "@@ -1,3 +1,4 @@\n",
            " fn first() {}\n",
            "+    let key = input;\n",
            " }\n",
            "@@ -40,3 +41,3 @@\n",
            " fn far_away() {}\n",
            "-    old();\n",
            "+    new();\n",
            " }\n",
        );

        let out = hunks_for_findings(diff, &[target("src/a.rs", Some(2), None)]);

        assert!(
            out.contains("let key = input"),
            "the anchored hunk is there"
        );
        assert!(
            !out.contains("far_away"),
            "the rest of the diff is not paid for"
        );
        assert!(out.starts_with("--- a/src/a.rs"), "a real diff excerpt");
    }

    #[test]
    fn hunks_for_findings_dedupes_and_skips_unmatched_targets() {
        let diff = concat!(
            "diff --git a/src/a.rs b/src/a.rs\n",
            "--- a/src/a.rs\n",
            "+++ b/src/a.rs\n",
            "@@ -1,3 +1,4 @@\n",
            " fn first() {}\n",
            "+    let key = input;\n",
            " }\n",
        );

        let out = hunks_for_findings(
            diff,
            &[
                target("src/a.rs", Some(2), None),
                target("src/a.rs", None, None),
                target("src/gone.rs", Some(1), None),
                target("src/a.rs", Some(900), None),
            ],
        );

        assert_eq!(
            out.matches("fn first() {}").count(),
            1,
            "one hunk is sent once, however many findings anchor to it"
        );
        assert!(!out.contains("gone.rs"));
    }

    #[test]
    fn hunks_for_findings_takes_the_named_hunk_when_the_line_is_missing() {
        let out = hunks_for_findings(TWO_HUNK_DIFF, &[target("src/a.rs", None, Some(1))]);

        assert!(out.contains("old();"), "the deleted line's own hunk: {out}");
        assert!(
            !out.contains("let key = input"),
            "not the first hunk: {out}"
        );
    }

    #[test]
    fn hunks_for_findings_ignores_the_hunk_when_the_line_is_given_but_gone() {
        let out = hunks_for_findings(TWO_HUNK_DIFF, &[target("src/a.rs", Some(900), Some(1))]);

        assert!(out.is_empty(), "a stale line sends nothing: {out}");
    }

    #[test]
    fn hunks_for_findings_sends_nothing_for_an_out_of_range_hunk() {
        let out = hunks_for_findings(TWO_HUNK_DIFF, &[target("src/a.rs", None, Some(7))]);

        assert!(
            out.is_empty(),
            "an index the file lacks sends nothing: {out}"
        );
    }

    #[test]
    fn hunks_for_findings_without_targets_is_empty() {
        assert!(hunks_for_findings(FIXTURE_DIFF, &[]).is_empty());
    }

    #[test]
    fn a_deleted_dash_dash_line_inside_a_hunk_keeps_the_numbering() {
        let raw = concat!(
            "diff --git a/q.sql b/q.sql\n",
            "--- a/q.sql\n",
            "+++ b/q.sql\n",
            "@@ -1,4 +1,4 @@\n",
            " select 1;\n",
            "--- x\n",
            "+++ y\n",
            " select 2;\n",
            "-select 3;\n",
        );
        let annotated = annotate_diff_raw(raw);
        assert!(
            annotated.contains("--- a/q.sql\n+++ b/q.sql\n"),
            "{annotated}"
        );
        assert!(annotated.contains("[h0 L-2] --- x\n"), "{annotated}");
        assert!(annotated.contains("[h0 L2] +++ y\n"), "{annotated}");
        assert!(annotated.contains("[h0 L3]  select 2;\n"), "{annotated}");
        assert!(annotated.contains("[h0 L-4] -select 3;\n"), "{annotated}");
    }

    #[test]
    fn annotate_matches_the_awk_contract() {
        let expected = concat!(
            "diff --git a/src/foo.rs b/src/foo.rs\n",
            "index 0000000..1111111 100644\n",
            "--- a/src/foo.rs\n",
            "+++ b/src/foo.rs\n",
            "[h0] @@ -1,2 +1,3 @@\n",
            "[h0 L1]  fn foo() {}\n",
            "[h0 L2] +fn bar() {}\n",
            "[h0 L-2] -fn baz() {}\n",
            "[h0 L3]  fn qux() {}\n",
        );
        assert_eq!(annotate_diff_raw(FIXTURE_DIFF), expected);
    }

    #[test]
    fn annotate_tracks_multi_hunk_and_new_file_indexes() {
        let diff = concat!(
            "diff --git a/a.rs b/a.rs\n",
            "index 0000000..1111111 100644\n",
            "--- a/a.rs\n",
            "+++ b/a.rs\n",
            "@@ -1 +1,2 @@\n",
            " fn one() {}\n",
            "+fn two() {}\n",
            "@@ -10,3 +11,4 @@\n",
            " fn ten() {}\n",
            "+fn eleven() {}\n",
            "-fn nine() {}\n",
        );
        let expected = concat!(
            "diff --git a/a.rs b/a.rs\n",
            "index 0000000..1111111 100644\n",
            "--- a/a.rs\n",
            "+++ b/a.rs\n",
            "[h0] @@ -1 +1,2 @@\n",
            "[h0 L1]  fn one() {}\n",
            "[h0 L2] +fn two() {}\n",
            "[h1] @@ -10,3 +11,4 @@\n",
            "[h1 L11]  fn ten() {}\n",
            "[h1 L12] +fn eleven() {}\n",
            "[h1 L-11] -fn nine() {}\n",
        );
        assert_eq!(annotate_diff_raw(diff), expected);
    }
}
