use std::collections::{HashMap, HashSet};

use crate::diff::{DiffFile, LineType};
use crate::identity::no_repeat_key;
use crate::relocate::Side;
use crate::review::FindingMark;

pub const SUMMARY_MARKER: &str = "<!-- er-summary:v1 -->";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrBotFindingInput {
    pub file: String,
    pub line_start: Option<usize>,
    pub line_end: Option<usize>,
    pub side: Side,
    pub title: String,
    pub body: String,
    pub mark: FindingMark,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExistingBotComment {
    pub id: u64,
    pub body: String,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SummaryInput {
    pub nit_count: usize,
    pub pre_existing_count: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DiffLineSet {
    new: HashMap<String, HashSet<usize>>,
    old: HashMap<String, HashSet<usize>>,
}

impl DiffLineSet {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn from_files(files: &[DiffFile]) -> Self {
        let mut set = Self::default();
        for file in files {
            for hunk in &file.hunks {
                for line in &hunk.lines {
                    match line.line_type {
                        LineType::Add => {
                            if let Some(num) = line.new_num {
                                set.insert(&file.path, Side::New, num);
                            }
                        }
                        LineType::Delete => {
                            if let Some(num) = line.old_num {
                                set.insert(&file.path, Side::Old, num);
                            }
                        }
                        LineType::Context => {
                            if let Some(num) = line.new_num {
                                set.insert(&file.path, Side::New, num);
                            }
                            if let Some(num) = line.old_num {
                                set.insert(&file.path, Side::Old, num);
                            }
                        }
                        LineType::Fold(_) => {}
                    }
                }
            }
        }
        set
    }

    pub fn insert(&mut self, path: &str, side: Side, line: usize) {
        let lines = match side {
            Side::New => &mut self.new,
            Side::Old => &mut self.old,
        };
        lines.entry(path.to_string()).or_default().insert(line);
    }

    pub fn contains(&self, path: &str, side: Side, line: usize) -> bool {
        let lines = match side {
            Side::New => &self.new,
            Side::Old => &self.old,
        };
        lines.get(path).is_some_and(|set| set.contains(&line))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedLineComment {
    pub path: String,
    pub line_start: usize,
    pub line_end: Option<usize>,
    pub side: Side,
    pub body: String,
}

pub type NewLineComment = PlannedLineComment;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PostPlan {
    pub create: Vec<NewLineComment>,
    pub update: Vec<(u64, String)>,
    pub unchanged: Vec<u64>,
    pub gone: Vec<u64>,
    pub summary_body: String,
}

pub fn parse_marker(body: &str) -> Option<String> {
    let line = body
        .lines()
        .rev()
        .map(str::trim)
        .find(|line| !line.is_empty())?;
    let key = line
        .strip_prefix("<!-- er-finding:v1:")?
        .strip_suffix(" -->")?;
    if key.len() == 40
        && key
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
    {
        Some(key.to_string())
    } else {
        None
    }
}

fn finding_key(finding: &PrBotFindingInput) -> String {
    no_repeat_key(&finding.file, &finding.title)
}

fn render_body(finding: &PrBotFindingInput, key: &str) -> String {
    format!(
        "**{}** {}\n\n{}\n\n<!-- er-finding:v1:{} -->",
        finding.mark.label(),
        finding.title,
        finding.body,
        key
    )
}

fn in_diff(
    finding: &PrBotFindingInput,
    diff_lines: &DiffLineSet,
) -> Option<(usize, Option<usize>)> {
    let start = finding.line_start?;
    if !diff_lines.contains(&finding.file, finding.side, start) {
        return None;
    }
    if finding
        .line_end
        .is_some_and(|end| !diff_lines.contains(&finding.file, finding.side, end))
    {
        return None;
    }
    Some((start, finding.line_end))
}

fn comment_title(body: &str) -> String {
    let first = body
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or_default();
    let title = first
        .strip_prefix("**")
        .and_then(|rest| rest.split_once("** "))
        .map_or(first, |(_, title)| title);
    if title.is_empty() {
        "(untitled)".to_string()
    } else {
        title.to_string()
    }
}

fn build_summary(
    unique: &[&PrBotFindingInput],
    off_diff: &[&PrBotFindingInput],
    gone_titles: &[String],
    summary: SummaryInput,
) -> String {
    let important = unique
        .iter()
        .filter(|finding| finding.mark == FindingMark::Important)
        .count();
    let nit = summary.nit_count
        + unique
            .iter()
            .filter(|finding| finding.mark == FindingMark::Nit)
            .count();
    let pre_existing = summary.pre_existing_count
        + unique
            .iter()
            .filter(|finding| finding.mark == FindingMark::PreExisting)
            .count();
    let mut lines = vec![format!(
        "**Easy Review** — {important} important, {nit} nit, {pre_existing} pre-existing"
    )];
    if !off_diff.is_empty() {
        lines.push(String::new());
        lines.push("### Findings outside the diff".to_string());
        for finding in off_diff {
            let location = match finding.line_start {
                Some(line) => format!("{}:{line}", finding.file),
                None => finding.file.clone(),
            };
            lines.push(format!(
                "- **{}** `{location}`: {}",
                finding.mark.label(),
                finding.title
            ));
        }
    }
    if !gone_titles.is_empty() {
        lines.push(String::new());
        lines.push("### No longer raised".to_string());
        for title in gone_titles {
            lines.push(format!("- {title}"));
        }
    }
    lines.push(String::new());
    lines.push(SUMMARY_MARKER.to_string());
    lines.join("\n")
}

pub fn plan_posts(
    findings: &[PrBotFindingInput],
    existing: &[ExistingBotComment],
    diff_lines: &DiffLineSet,
    summary: SummaryInput,
) -> PostPlan {
    let mut seen = HashSet::new();
    let mut unique = Vec::new();
    for finding in findings {
        if seen.insert(finding_key(finding)) {
            unique.push(finding);
        }
    }

    let mut existing_by_key: HashMap<String, &ExistingBotComment> = HashMap::new();
    for comment in existing {
        if let Some(key) = parse_marker(&comment.body) {
            existing_by_key.entry(key).or_insert(comment);
        }
    }

    let mut create = Vec::new();
    let mut update = Vec::new();
    let mut unchanged = Vec::new();
    let mut off_diff = Vec::new();
    for finding in &unique {
        let finding = *finding;
        let key = finding_key(finding);
        let body = render_body(finding, &key);
        if let Some(comment) = existing_by_key.get(&key) {
            if comment.body == body {
                unchanged.push(comment.id);
            } else {
                update.push((comment.id, body));
            }
            continue;
        }
        if let Some((line_start, line_end)) = in_diff(finding, diff_lines) {
            create.push(PlannedLineComment {
                path: finding.file.clone(),
                line_start,
                line_end,
                side: finding.side,
                body,
            });
        } else {
            off_diff.push(finding);
        }
    }

    let mut gone = Vec::new();
    let mut gone_titles = Vec::new();
    for comment in existing {
        if let Some(key) = parse_marker(&comment.body) {
            if !seen.contains(&key) {
                gone.push(comment.id);
                gone_titles.push(comment_title(&comment.body));
            }
        }
    }

    let summary_body = build_summary(&unique, &off_diff, &gone_titles, summary);
    PostPlan {
        create,
        update,
        unchanged,
        gone,
        summary_body,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diff::parse_diff;

    fn diff() -> DiffLineSet {
        let mut set = DiffLineSet::new();
        for line in 1..=10 {
            set.insert("src/a.rs", Side::New, line);
        }
        for line in 1..=5 {
            set.insert("src/a.rs", Side::Old, line);
        }
        set
    }

    fn finding(file: &str, line: usize, side: Side, title: &str, body: &str) -> PrBotFindingInput {
        PrBotFindingInput {
            file: file.to_string(),
            line_start: Some(line),
            line_end: None,
            side,
            title: title.to_string(),
            body: body.to_string(),
            mark: FindingMark::Important,
        }
    }

    fn body(file: &str, title: &str, description: &str) -> String {
        format!(
            "**Important** {title}\n\n{description}\n\n<!-- er-finding:v1:{} -->",
            no_repeat_key(file, title)
        )
    }

    fn existing_with(id: u64, file: &str, title: &str, description: &str) -> ExistingBotComment {
        ExistingBotComment {
            id,
            body: body(file, title, description),
        }
    }

    struct Case {
        name: &'static str,
        findings: Vec<PrBotFindingInput>,
        existing: Vec<ExistingBotComment>,
        summary: SummaryInput,
        create: Vec<NewLineComment>,
        update: Vec<(u64, String)>,
        unchanged: Vec<u64>,
        gone: Vec<u64>,
        summary_contains: Vec<&'static str>,
    }

    fn case(name: &'static str) -> Case {
        Case {
            name,
            findings: Vec::new(),
            existing: Vec::new(),
            summary: SummaryInput::default(),
            create: Vec::new(),
            update: Vec::new(),
            unchanged: Vec::new(),
            gone: Vec::new(),
            summary_contains: Vec::new(),
        }
    }

    fn created(path: &str, line: usize, title: &str, description: &str) -> NewLineComment {
        NewLineComment {
            path: path.to_string(),
            line_start: line,
            line_end: None,
            side: Side::New,
            body: body(path, title, description),
        }
    }

    #[test]
    fn plan_table() {
        let cases = vec![
            Case {
                findings: vec![finding("src/a.rs", 7, Side::New, "Title", "desc")],
                summary: SummaryInput {
                    nit_count: 2,
                    pre_existing_count: 1,
                },
                create: vec![created("src/a.rs", 7, "Title", "desc")],
                summary_contains: vec!["1 important, 2 nit, 1 pre-existing"],
                ..case("new")
            },
            Case {
                findings: vec![finding("src/a.rs", 7, Side::New, "Title", "desc")],
                existing: vec![existing_with(10, "src/a.rs", "Title", "desc")],
                unchanged: vec![10],
                summary_contains: vec!["1 important"],
                ..case("same")
            },
            Case {
                findings: vec![finding("src/a.rs", 7, Side::New, "Title", "new desc")],
                existing: vec![existing_with(11, "src/a.rs", "Title", "old desc")],
                update: vec![(11, body("src/a.rs", "Title", "new desc"))],
                summary_contains: vec!["1 important"],
                ..case("edited description")
            },
            Case {
                findings: vec![finding("src/a.rs", 7, Side::New, "New title", "desc")],
                existing: vec![existing_with(12, "src/a.rs", "Old title", "desc")],
                create: vec![created("src/a.rs", 7, "New title", "desc")],
                gone: vec![12],
                summary_contains: vec!["1 important", "No longer raised", "Old title"],
                ..case("edited title")
            },
            Case {
                existing: vec![existing_with(13, "src/a.rs", "Removed title", "desc")],
                gone: vec![13],
                summary_contains: vec!["0 important", "No longer raised", "Removed title"],
                ..case("gone")
            },
            Case {
                findings: vec![finding("src/a.rs", 99, Side::New, "Outside", "desc")],
                summary_contains: vec!["1 important", "Findings outside the diff", "Outside"],
                ..case("off-diff")
            },
            Case {
                findings: vec![finding("src/a.rs", 7, Side::Old, "Wrong side", "desc")],
                summary_contains: vec!["1 important", "Findings outside the diff", "Wrong side"],
                ..case("off-diff on the old side")
            },
            Case {
                findings: vec![finding("src/a.rs", 7, Side::New, "Title", "desc")],
                existing: vec![ExistingBotComment {
                    id: 14,
                    body: format!(
                        "> <!-- er-finding:v1:{} -->\n\nThanks, fixed.",
                        no_repeat_key("src/a.rs", "Title")
                    ),
                }],
                create: vec![created("src/a.rs", 7, "Title", "desc")],
                summary_contains: vec!["1 important"],
                ..case("quoted marker ignored")
            },
            Case {
                findings: vec![
                    finding("src/a.rs", 7, Side::New, "Title", "first"),
                    finding("src/a.rs", 7, Side::New, "  TITLE ", "second"),
                ],
                create: vec![created("src/a.rs", 7, "Title", "first")],
                summary_contains: vec!["1 important"],
                ..case("two findings with one key")
            },
        ];

        for case in cases {
            let plan = plan_posts(&case.findings, &case.existing, &diff(), case.summary);
            assert_eq!(plan.create, case.create, "{}", case.name);
            assert_eq!(plan.update, case.update, "{}", case.name);
            assert_eq!(plan.unchanged, case.unchanged, "{}", case.name);
            assert_eq!(plan.gone, case.gone, "{}", case.name);
            assert_eq!(
                plan.summary_body.lines().last(),
                Some(SUMMARY_MARKER),
                "{}",
                case.name
            );
            assert_eq!(parse_marker(&plan.summary_body), None, "{}", case.name);
            for expected in case.summary_contains {
                assert!(
                    plan.summary_body.contains(expected),
                    "{}: summary missing {expected:?}:\n{}",
                    case.name,
                    plan.summary_body
                );
            }
        }
    }

    #[test]
    fn body_has_mark_title_description_and_marker_last() {
        let plan = plan_posts(
            &[finding("src/a.rs", 7, Side::New, "Title", "desc")],
            &[],
            &diff(),
            SummaryInput::default(),
        );
        assert_eq!(
            plan.create[0].body,
            format!(
                "**Important** Title\n\ndesc\n\n<!-- er-finding:v1:{} -->",
                no_repeat_key("src/a.rs", "Title")
            )
        );
        assert_eq!(
            parse_marker(&plan.create[0].body),
            Some(no_repeat_key("src/a.rs", "Title"))
        );
    }

    #[test]
    fn parse_marker_reads_only_the_last_line() {
        let key = no_repeat_key("src/a.rs", "Title");
        let marker = format!("<!-- er-finding:v1:{key} -->");
        assert_eq!(
            parse_marker(&format!("body\n\n{marker}\n")),
            Some(key.clone())
        );
        assert_eq!(parse_marker(&format!("{marker}\nbody")), None);
        assert_eq!(parse_marker(&format!("> {marker}\n\nThanks, fixed.")), None);
        assert_eq!(
            parse_marker(&format!("body\n\n{marker}\n\n")),
            Some(key.clone())
        );
        assert_eq!(parse_marker(&format!("{marker} ")), Some(key.clone()));
        assert_eq!(parse_marker(SUMMARY_MARKER), None);
        assert_eq!(
            parse_marker(&format!("<!-- er-finding:v1:{} -->", "A".repeat(40))),
            None
        );
        assert_eq!(
            parse_marker(&format!("<!-- er-finding:v1:{} -->", "0".repeat(39))),
            None
        );
        assert_eq!(
            parse_marker(&format!("<!-- er-finding:v1:{} -->", "g".repeat(40))),
            None
        );
    }

    #[test]
    fn diff_line_set_reads_both_sides() {
        let raw = "diff --git a/src/a.rs b/src/a.rs\n--- a/src/a.rs\n+++ b/src/a.rs\n@@ -1,3 +1,4 @@\n one\n-two\n+three\n+four\n five\n";
        let files = parse_diff(raw);
        let set = DiffLineSet::from_files(&files);
        for line in 1..=4 {
            assert!(set.contains("src/a.rs", Side::New, line), "new {line}");
        }
        assert!(!set.contains("src/a.rs", Side::New, 5));
        for line in 1..=3 {
            assert!(set.contains("src/a.rs", Side::Old, line), "old {line}");
        }
        assert!(!set.contains("src/a.rs", Side::Old, 4));
        assert!(!set.contains("src/b.rs", Side::New, 1));
    }
}
