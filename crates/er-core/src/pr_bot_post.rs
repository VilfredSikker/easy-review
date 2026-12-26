use std::collections::{HashMap, HashSet};

use crate::diff::{DiffFile, LineType};
use crate::identity::no_repeat_key;
use crate::relocate::Side;
use crate::review::FindingMark;

mod mentions;

pub use mentions::neutralize_mentions;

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
    pub lens: String,
    pub category: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExistingBotComment {
    pub id: u64,
    pub body: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SummaryInput {
    pub nit_count: usize,
    pub pre_existing_count: usize,
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DiffLineSet {
    new: HashMap<String, HashMap<usize, usize>>,
    old: HashMap<String, HashMap<usize, usize>>,
}

impl DiffLineSet {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn from_files(files: &[DiffFile]) -> Self {
        let mut set = Self::default();
        for file in files {
            for (hunk, line) in file
                .hunks
                .iter()
                .enumerate()
                .flat_map(|(index, hunk)| hunk.lines.iter().map(move |line| (index, line)))
            {
                if matches!(line.line_type, LineType::Add | LineType::Context) {
                    if let Some(num) = line.new_num {
                        set.insert_in_hunk(&file.path, Side::New, num, hunk);
                    }
                }
                if matches!(line.line_type, LineType::Delete | LineType::Context) {
                    if let Some(num) = line.old_num {
                        set.insert_in_hunk(&file.path, Side::Old, num, hunk);
                    }
                }
            }
        }
        set
    }

    pub fn insert(&mut self, path: &str, side: Side, line: usize) {
        self.insert_in_hunk(path, side, line, 0);
    }

    fn insert_in_hunk(&mut self, path: &str, side: Side, line: usize, hunk: usize) {
        let lines = match side {
            Side::New => &mut self.new,
            Side::Old => &mut self.old,
        };
        lines
            .entry(path.to_string())
            .or_default()
            .insert(line, hunk);
    }

    pub fn contains(&self, path: &str, side: Side, line: usize) -> bool {
        self.hunk_of(path, side, line).is_some()
    }

    fn hunk_of(&self, path: &str, side: Side, line: usize) -> Option<usize> {
        let lines = match side {
            Side::New => &self.new,
            Side::Old => &self.old,
        };
        lines.get(path)?.get(&line).copied()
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
    pub duplicates: Vec<u64>,
    pub summary_body: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SummaryAction {
    Create(String),
    Update(u64, String),
    Unchanged(u64),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SummaryPlan {
    pub action: SummaryAction,
    pub duplicates: Vec<u64>,
}

const MAX_BODY_CHARS: usize = 32_000;

const TRUNCATED: &str = "\n\n_(truncated: longer than a GitHub comment allows)_";

fn fit(text: String) -> String {
    if text.chars().count() <= MAX_BODY_CHARS {
        return text;
    }
    let mut cut: String = text.chars().take(MAX_BODY_CHARS).collect();
    cut.push_str(TRUNCATED);
    cut
}

fn last_line(body: &str) -> Option<&str> {
    body.lines()
        .rev()
        .map(str::trim)
        .find(|line| !line.is_empty())
}

pub fn is_summary(body: &str) -> bool {
    last_line(body) == Some(SUMMARY_MARKER)
}

pub fn bot_finding_comments<'a>(
    comments: impl IntoIterator<Item = (u64, &'a str, &'a str)>,
    bot_login: &str,
) -> Vec<ExistingBotComment> {
    comments
        .into_iter()
        .filter(|(_, author, body)| {
            author.eq_ignore_ascii_case(bot_login) && parse_marker(body).is_some()
        })
        .map(|(id, _, body)| ExistingBotComment {
            id,
            body: body.to_string(),
        })
        .collect()
}

pub fn bot_summary_comments<'a>(
    comments: impl IntoIterator<Item = (u64, &'a str, &'a str)>,
    bot_login: &str,
) -> Vec<ExistingBotComment> {
    comments
        .into_iter()
        .filter(|(_, author, body)| author.eq_ignore_ascii_case(bot_login) && is_summary(body))
        .map(|(id, _, body)| ExistingBotComment {
            id,
            body: body.to_string(),
        })
        .collect()
}

pub fn plan_summary(existing: &[ExistingBotComment], body: String) -> SummaryPlan {
    let mut summaries: Vec<&ExistingBotComment> = existing
        .iter()
        .filter(|comment| is_summary(&comment.body))
        .collect();
    summaries.sort_by_key(|comment| comment.id);
    let Some((kept, rest)) = summaries.split_first() else {
        return SummaryPlan {
            action: SummaryAction::Create(body),
            duplicates: Vec::new(),
        };
    };
    let action = if kept.body == body {
        SummaryAction::Unchanged(kept.id)
    } else {
        SummaryAction::Update(kept.id, body)
    };
    SummaryPlan {
        action,
        duplicates: rest.iter().map(|comment| comment.id).collect(),
    }
}

pub fn incomplete_summary(notes: &[String]) -> String {
    let mut lines = vec![
        "**Easy Review** — the review is incomplete, so no line comment was posted".to_string(),
    ];
    push_notes(&mut lines, notes);
    with_summary_marker(&lines)
}

fn with_summary_marker(lines: &[String]) -> String {
    format!("{}\n\n{SUMMARY_MARKER}", fit(lines.join("\n")))
}

fn push_notes(lines: &mut Vec<String>, notes: &[String]) {
    if notes.is_empty() {
        return;
    }
    lines.push(String::new());
    for note in notes {
        lines.push(format!("> {}", neutralize_mentions(note)));
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct FindingMarker {
    pub key: String,
    pub lens: Option<String>,
    pub category: Option<String>,
}

const MARKER_TOKEN_MAX_CHARS: usize = 64;

pub fn parse_marker(body: &str) -> Option<FindingMarker> {
    let inner = last_line(body)?
        .strip_prefix("<!-- er-finding:")?
        .strip_suffix(" -->")?;
    if let Some(key) = inner.strip_prefix("v1:") {
        return is_marker_key(key).then(|| FindingMarker {
            key: key.to_string(),
            lens: None,
            category: None,
        });
    }
    let mut parts = inner.strip_prefix("v2:")?.split(':');
    let (key, lens, category) = (parts.next()?, parts.next()?, parts.next()?);
    if parts.next().is_some() || !is_marker_key(key) {
        return None;
    }
    if !is_marker_token(lens) || !is_marker_token(category) {
        return None;
    }
    Some(FindingMarker {
        key: key.to_string(),
        lens: (!lens.is_empty()).then(|| lens.to_string()),
        category: (!category.is_empty()).then(|| category.to_string()),
    })
}

fn is_marker_key(key: &str) -> bool {
    key.len() == 40
        && key
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

fn is_marker_token(raw: &str) -> bool {
    raw.len() <= MARKER_TOKEN_MAX_CHARS
        && raw
            .bytes()
            .all(|byte| matches!(byte, b'a'..=b'z' | b'0'..=b'9' | b'_' | b'-'))
}

fn marker_token(raw: &str) -> String {
    let mut token = String::new();
    for c in raw.chars().map(|c| c.to_ascii_lowercase()) {
        let c = if matches!(c, 'a'..='z' | '0'..='9' | '_') {
            c
        } else {
            '-'
        };
        if c != '-' || !token.ends_with('-') {
            token.push(c);
        }
    }
    token
        .trim_matches('-')
        .chars()
        .take(MARKER_TOKEN_MAX_CHARS)
        .collect::<String>()
        .trim_end_matches('-')
        .to_string()
}

fn split_marker(body: &str) -> Option<(&str, &str)> {
    parse_marker(body)?;
    let body = body.trim_end();
    let (text, marker) = body.rsplit_once('\n').unwrap_or(("", body));
    Some((text.trim_end(), marker.trim()))
}

pub fn without_marker(body: &str) -> &str {
    split_marker(body).map_or(body, |(text, _)| text)
}

pub fn keeping_marker(stored: &str, edited: &str) -> String {
    match split_marker(stored) {
        Some((_, marker)) => format!("{}\n\n{marker}", without_marker(edited).trim_end()),
        None => edited.to_string(),
    }
}

pub(crate) fn with_finding_marker(text: &str, key: &str, lens: &str, category: &str) -> String {
    let text = without_marker(text).trim_end();
    let lens = marker_token(lens);
    let category = marker_token(category);
    format!("{text}\n\n<!-- er-finding:v2:{key}:{lens}:{category} -->")
}

fn finding_key(finding: &PrBotFindingInput) -> String {
    no_repeat_key(&finding.file, &finding.title)
}

fn render_body(finding: &PrBotFindingInput, key: &str) -> String {
    let text = fit(format!(
        "**{}** {}\n\n{}",
        finding.mark.label(),
        neutralize_mentions(&finding.title),
        neutralize_mentions(&finding.body),
    ));
    with_finding_marker(&text, key, &finding.lens, &finding.category)
}

fn in_diff(
    finding: &PrBotFindingInput,
    diff_lines: &DiffLineSet,
) -> Option<(usize, Option<usize>)> {
    let start = finding.line_start?;
    let first = diff_lines.hunk_of(&finding.file, finding.side, start)?;
    let Some(end) = finding.line_end else {
        return Some((start, None));
    };
    let last = diff_lines.hunk_of(&finding.file, finding.side, end)?;
    Some((start, (first == last).then_some(end)))
}

pub(crate) fn comment_title(body: &str) -> String {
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
    summary: &SummaryInput,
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
    push_notes(&mut lines, &summary.notes);
    if !off_diff.is_empty() {
        lines.push(String::new());
        lines.push("### Findings outside the diff".to_string());
        for finding in off_diff {
            let file: String = finding
                .file
                .chars()
                .map(|c| if c == '`' || c.is_control() { '\'' } else { c })
                .collect();
            let file = neutralize_mentions(&file);
            let location = match finding.line_start {
                Some(line) => format!("{file}:{line}"),
                None => file,
            };
            lines.push(format!(
                "- **{}** `{location}`: {}",
                finding.mark.label(),
                neutralize_mentions(&finding.title)
            ));
        }
    }
    if !gone_titles.is_empty() {
        lines.push(String::new());
        lines.push("### No longer raised".to_string());
        for title in gone_titles {
            lines.push(format!("- {}", neutralize_mentions(title)));
        }
    }
    with_summary_marker(&lines)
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
    let mut by_id: Vec<&ExistingBotComment> = existing.iter().collect();
    by_id.sort_by_key(|comment| comment.id);
    let mut duplicates = Vec::new();
    let mut canonical = Vec::new();
    for comment in by_id {
        let Some(FindingMarker { key, .. }) = parse_marker(&comment.body) else {
            continue;
        };
        if existing_by_key.contains_key(&key) {
            duplicates.push(comment.id);
        } else {
            existing_by_key.insert(key.clone(), comment);
            canonical.push((key, comment));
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
    for (key, comment) in canonical {
        if !seen.contains(&key) {
            gone.push(comment.id);
            gone_titles.push(comment_title(&comment.body));
        }
    }

    let summary_body = build_summary(&unique, &off_diff, &gone_titles, &summary);
    PostPlan {
        create,
        update,
        unchanged,
        gone,
        duplicates,
        summary_body,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diff::parse_diff;

    fn marker_key(body: &str) -> Option<String> {
        parse_marker(body).map(|marker| marker.key)
    }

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
            lens: "security".to_string(),
            category: "bug".to_string(),
        }
    }

    fn body(file: &str, title: &str, description: &str) -> String {
        format!(
            "**Important** {title}\n\n{description}\n\n<!-- er-finding:v2:{}:security:bug -->",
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
    fn a_range_across_two_hunks_is_posted_on_its_first_line() {
        let raw = "diff --git a/src/a.rs b/src/a.rs\n--- a/src/a.rs\n+++ b/src/a.rs\n@@ -1,2 +1,3 @@\n one\n+two\n three\n@@ -40,2 +41,3 @@\n x\n+y\n z\n";
        let lines = DiffLineSet::from_files(&parse_diff(raw));
        let ranged = |start, end, side| PrBotFindingInput {
            line_end: Some(end),
            ..finding("src/a.rs", start, side, "Title", "desc")
        };
        for (start, end, side, want) in [
            (2, 42, Side::New, None),
            (1, 41, Side::Old, None),
            (41, 43, Side::New, Some(43)),
        ] {
            let plan = plan_posts(
                &[ranged(start, end, side)],
                &[],
                &lines,
                SummaryInput::default(),
            );
            assert_eq!(plan.create.len(), 1);
            assert_eq!(plan.create[0].line_start, start);
            assert_eq!(plan.create[0].line_end, want);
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
                    ..SummaryInput::default()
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
                findings: vec![finding("x` @org/team `y", 99, Side::New, "Path", "desc")],
                summary_contains: vec!["`x' @\u{200D}org/team 'y:99`"],
                ..case("off-diff path cannot leave its code span")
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
            assert_eq!(marker_key(&plan.summary_body), None, "{}", case.name);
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
                "**Important** Title\n\ndesc\n\n<!-- er-finding:v2:{}:security:bug -->",
                no_repeat_key("src/a.rs", "Title")
            )
        );
        assert_eq!(
            marker_key(&plan.create[0].body),
            Some(no_repeat_key("src/a.rs", "Title"))
        );
    }

    #[test]
    fn without_marker_drops_only_a_trailing_marker() {
        let key = "a".repeat(40);
        let marked = format!("body\n\n<!-- er-finding:v2:{key}:general: -->\n");
        assert_eq!(without_marker(&marked), "body");
        assert_eq!(without_marker(&format!("<!-- er-finding:v1:{key} -->")), "");
        assert_eq!(without_marker("body\n"), "body\n");
    }

    #[test]
    fn keeping_marker_puts_the_stored_marker_back_once() {
        let marker = format!("<!-- er-finding:v1:{} -->", "a".repeat(40));
        let stored = format!("body\n\n{marker}");
        let wanted = format!("new\n\n{marker}");
        assert_eq!(keeping_marker(&stored, "new"), wanted);
        assert_eq!(keeping_marker(&stored, &wanted), wanted);
        assert_eq!(keeping_marker("body", "new"), "new");
    }

    #[test]
    fn parse_marker_reads_only_the_last_line() {
        let key = no_repeat_key("src/a.rs", "Title");
        let marker = format!("<!-- er-finding:v1:{key} -->");
        assert_eq!(
            marker_key(&format!("body\n\n{marker}\n")),
            Some(key.clone())
        );
        assert_eq!(marker_key(&format!("{marker}\nbody")), None);
        assert_eq!(marker_key(&format!("> {marker}\n\nThanks, fixed.")), None);
        assert_eq!(
            marker_key(&format!("body\n\n{marker}\n\n")),
            Some(key.clone())
        );
        assert_eq!(marker_key(&format!("{marker} ")), Some(key.clone()));
        assert_eq!(marker_key(SUMMARY_MARKER), None);
        assert_eq!(
            marker_key(&format!("<!-- er-finding:v1:{} -->", "A".repeat(40))),
            None
        );
        assert_eq!(
            marker_key(&format!("<!-- er-finding:v1:{} -->", "0".repeat(39))),
            None
        );
        assert_eq!(
            marker_key(&format!("<!-- er-finding:v1:{} -->", "g".repeat(40))),
            None
        );
    }

    #[test]
    fn parse_marker_reads_v1_with_no_lens_or_category() {
        let key = no_repeat_key("src/ledger.rs", "Unchecked overflow");
        assert_eq!(
            parse_marker(&format!("body\n\n<!-- er-finding:v1:{key} -->")),
            Some(FindingMarker {
                key,
                lens: None,
                category: None,
            })
        );
    }

    #[test]
    fn parse_marker_reads_v2_with_its_lens_and_category() {
        let key = no_repeat_key("src/ledger.rs", "Unchecked overflow");
        assert_eq!(
            parse_marker(&format!(
                "**Important** Unchecked overflow\n\nbody\n\n<!-- er-finding:v2:{key}:security:input_validation -->"
            )),
            Some(FindingMarker {
                key: key.clone(),
                lens: Some("security".to_string()),
                category: Some("input_validation".to_string()),
            })
        );
        assert_eq!(
            parse_marker(&format!("<!-- er-finding:v2:{key}::bug-risk -->")),
            Some(FindingMarker {
                key: key.clone(),
                lens: None,
                category: Some("bug-risk".to_string()),
            })
        );
        assert_eq!(
            parse_marker(&format!(
                "<!-- er-finding:v2:{key}:security:bug -->\nThanks"
            )),
            None
        );
    }

    #[test]
    fn parse_marker_refuses_a_malformed_v2() {
        let key = no_repeat_key("src/ledger.rs", "Unchecked overflow");
        for body in [
            format!("<!-- er-finding:v2:{key}:security -->"),
            format!("<!-- er-finding:v2:{key}:security:bug:extra -->"),
            format!("<!-- er-finding:v2:{key}:Security:bug -->"),
            format!("<!-- er-finding:v2:{key}:sec urity:bug -->"),
            format!("<!-- er-finding:v2:{key}:security:bug{} -->", '\u{200B}'),
            format!("<!-- er-finding:v2:{key}:{}:bug -->", "a".repeat(65)),
            format!("<!-- er-finding:v2:{}:security:bug -->", "A".repeat(40)),
            format!("<!-- er-finding:v3:{key}:security:bug -->"),
        ] {
            assert_eq!(parse_marker(&body), None, "{body}");
        }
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

    #[test]
    fn a_second_comment_with_one_key_is_a_duplicate_and_the_oldest_is_kept() {
        let plan = plan_posts(
            &[finding("src/a.rs", 7, Side::New, "Title", "new desc")],
            &[
                existing_with(30, "src/a.rs", "Title", "desc"),
                existing_with(20, "src/a.rs", "Title", "desc"),
                existing_with(40, "src/a.rs", "Gone", "desc"),
                existing_with(41, "src/a.rs", "Gone", "desc"),
            ],
            &diff(),
            SummaryInput::default(),
        );
        assert_eq!(
            plan.update,
            vec![(20, body("src/a.rs", "Title", "new desc"))]
        );
        assert!(plan.create.is_empty());
        assert_eq!(plan.gone, vec![40]);
        assert_eq!(plan.duplicates, vec![30, 41]);
        assert_eq!(plan.summary_body.matches("- Gone").count(), 1);
    }

    #[test]
    fn mentions_in_agent_text_are_broken_and_the_marker_stays_last() {
        let plan = plan_posts(
            &[
                finding(
                    "src/a.rs",
                    7,
                    Side::New,
                    "Ping @octocat",
                    "cc @org/team, mail a@b.com, @ alone",
                ),
                finding("src/a.rs", 99, Side::New, "Off @diff", "desc"),
            ],
            &[],
            &diff(),
            SummaryInput {
                notes: vec!["note for @someone".into()],
                ..SummaryInput::default()
            },
        );
        let created = &plan.create[0].body;
        assert!(created.contains("Ping @\u{200D}octocat"), "{created}");
        assert!(created.contains("cc @\u{200D}org/team"), "{created}");
        assert!(created.contains("a@b.com"), "{created}");
        assert!(created.contains("@\u{200D} alone"), "{created}");
        assert!(
            !plan.summary_body.contains("@diff"),
            "{}",
            plan.summary_body
        );
        assert!(
            !plan.summary_body.contains("@someone"),
            "{}",
            plan.summary_body
        );
        assert_eq!(
            marker_key(created),
            Some(no_repeat_key("src/a.rs", "Ping @octocat"))
        );
        assert_eq!(neutralize_mentions(created), *created);
    }

    #[test]
    fn a_marker_inside_an_agent_body_is_not_the_comment_marker() {
        let planted = format!(
            "<!-- er-finding:v1:{} -->",
            no_repeat_key("src/a.rs", "Other")
        );
        let plan = plan_posts(
            &[finding("src/a.rs", 7, Side::New, "Title", &planted)],
            &[],
            &diff(),
            SummaryInput::default(),
        );
        assert_eq!(
            marker_key(&plan.create[0].body),
            Some(no_repeat_key("src/a.rs", "Title"))
        );
    }

    #[test]
    fn a_v1_comment_is_matched_by_key_and_edited_to_v2() {
        let key = no_repeat_key("src/a.rs", "Title");
        let old = ExistingBotComment {
            id: 5,
            body: format!("**Important** Title\n\ndesc\n\n<!-- er-finding:v1:{key} -->"),
        };
        let plan = plan_posts(
            &[finding("src/a.rs", 7, Side::New, "Title", "desc")],
            &[old],
            &diff(),
            SummaryInput::default(),
        );
        assert!(plan.create.is_empty() && plan.gone.is_empty());
        assert_eq!(plan.update, vec![(5, body("src/a.rs", "Title", "desc"))]);
    }

    #[test]
    fn marker_tokens_are_reduced_and_the_marker_stays_last() {
        let mut input = finding("src/a.rs", 7, Side::New, "Title", "desc\n\n");
        input.lens = " Security:Review --> ".to_string();
        input.category = "Input  validation_x\u{200B}".to_string();
        let plan = plan_posts(&[input], &[], &diff(), SummaryInput::default());
        let posted = &plan.create[0].body;
        let key = no_repeat_key("src/a.rs", "Title");
        assert_eq!(
            last_line(posted),
            Some(
                format!("<!-- er-finding:v2:{key}:security-review:input-validation_x -->").as_str()
            )
        );
        assert_eq!(
            parse_marker(posted).and_then(|marker| marker.lens),
            Some("security-review".to_string())
        );

        let long = with_finding_marker("text", &key, &"a".repeat(100), "");
        let marker = parse_marker(&long).expect("a long lens is cut to fit");
        assert_eq!((marker.lens, marker.category), (Some("a".repeat(64)), None));
    }

    #[test]
    fn marking_replaces_a_marker_already_on_the_last_line() {
        let key = no_repeat_key("src/a.rs", "Title");
        let other = no_repeat_key("src/a.rs", "Other");
        let marked = with_finding_marker(
            &format!("text\n\n<!-- er-finding:v1:{other} -->\n"),
            &key,
            "security",
            "bug",
        );
        assert_eq!(
            marked,
            format!("text\n\n<!-- er-finding:v2:{key}:security:bug -->")
        );
    }

    #[test]
    fn only_the_bots_own_marked_comments_count() {
        let marked = body("src/a.rs", "Title", "desc");
        let summary = format!("x\n\n{SUMMARY_MARKER}");
        let comments = [
            (1, "github-actions[bot]", marked.as_str()),
            (2, "author", marked.as_str()),
            (3, "GitHub-Actions[bot]", "no marker"),
            (4, "github-actions[bot]", summary.as_str()),
            (5, "author", summary.as_str()),
        ];
        let findings = bot_finding_comments(comments, "github-actions[bot]");
        assert_eq!(findings.iter().map(|c| c.id).collect::<Vec<_>>(), vec![1]);
        let summaries = bot_summary_comments(comments, "github-actions[bot]");
        assert_eq!(summaries.iter().map(|c| c.id).collect::<Vec<_>>(), vec![4]);
        assert!(bot_finding_comments(comments, "my-bot").is_empty());
    }

    #[test]
    fn the_summary_edits_the_oldest_and_drops_the_rest() {
        let summary = |id: u64, text: &str| ExistingBotComment {
            id,
            body: format!("{text}\n\n{SUMMARY_MARKER}"),
        };
        let wanted = format!("new\n\n{SUMMARY_MARKER}");
        assert_eq!(
            plan_summary(&[], wanted.clone()),
            SummaryPlan {
                action: SummaryAction::Create(wanted.clone()),
                duplicates: vec![],
            }
        );
        assert_eq!(
            plan_summary(&[summary(9, "old"), summary(4, "old")], wanted.clone()),
            SummaryPlan {
                action: SummaryAction::Update(4, wanted.clone()),
                duplicates: vec![9],
            }
        );
        assert_eq!(
            plan_summary(&[summary(4, "new")], wanted).action,
            SummaryAction::Unchanged(4)
        );
    }

    #[test]
    fn an_incomplete_summary_ends_with_the_marker() {
        let body = incomplete_summary(&["The arbiter did not finish.".into()]);
        assert!(body.contains("incomplete"), "{body}");
        assert!(body.contains("The arbiter did not finish."), "{body}");
        assert!(is_summary(&body));
        assert_eq!(marker_key(&body), None);
    }

    #[test]
    fn an_entity_without_a_semicolon_before_an_at_does_not_shield_a_mention() {
        for entity in ["&#32", "&#x20", "&nbsp", "&amp"] {
            let prose = format!("{entity}@octocat");
            let html = format!("<div>\n{entity}@octocat\n</div>");
            let code = format!("`{entity}@octocat`");
            for raw in [prose, html, code] {
                let out = neutralize_mentions(&raw);
                assert!(
                    out.contains(&format!("{entity}@\u{200D}octocat")),
                    "{raw}: {out:?}"
                );
                assert_eq!(neutralize_mentions(&out), out, "{raw}");
            }
        }
        assert_eq!(
            neutralize_mentions(
                "<div>\n&#32@octocat &#x20@octocat &nbsp@octocat &amp@octocat\n</div>"
            ),
            "<div>\n&#32@\u{200D}octocat &#x20@\u{200D}octocat &nbsp@\u{200D}octocat \
             &amp@\u{200D}octocat\n</div>"
        );
        for kept in [
            "foo@bar",
            "a1@b",
            "AT&T@x",
            "`foo@bar`",
            "`a1@b`",
            "`AT&T@x`",
        ] {
            assert_eq!(neutralize_mentions(kept), kept, "{kept}");
        }
    }

    #[test]
    fn code_keeps_its_at_signs_and_still_breaks_a_mention() {
        for kept in [
            "run `\"$@\"` then",
            "`git log @{u}..`",
            "``a ` @{u} ``",
            "`&#64;`",
            "```sh\nexec \"$@\" @{u}\n```\nafter",
            "~~~\n&#64; @ foo@bar\n~~~",
        ] {
            assert_eq!(neutralize_mentions(kept), kept, "{kept}");
        }
        for (raw, broken) in [
            ("`@octocat`", "`@\u{200D}octocat`"),
            ("`&#64;octocat`", "`&#64;\u{200D}octocat`"),
            ("`@&#111;ctocat`", "`@\u{200D}&#111;ctocat`"),
            ("```\n@octocat\n```", "```\n@\u{200D}octocat\n```"),
            ("`unclosed @{u}", "`unclosed @\u{200D}{u}"),
            ("``` `x`\n@{u}", "``` `x`\n@\u{200D}{u}"),
            ("    ```\n@{u}", "    ```\n@\u{200D}{u}"),
            ("```\n@{u}\n```\n@{u}", "```\n@{u}\n```\n@\u{200D}{u}"),
        ] {
            let out = neutralize_mentions(raw);
            assert_eq!(out, broken, "{raw}");
            assert_eq!(neutralize_mentions(&out), out, "{raw}");
        }
    }

    #[test]
    fn html_entity_forms_of_at_are_broken_too() {
        for raw in [
            "&#64;octocat",
            "&#0064;octocat",
            "&#x40;octocat",
            "&#X0040;octocat",
            "&commat;octocat",
            "&COMMAT;octocat",
            "&#64octocat",
            "@&#111;ctocat",
            "&#64;&#111;ctocat",
        ] {
            let out = neutralize_mentions(raw);
            assert!(out.starts_with("@\u{200D}"), "{raw}: {out}");
            assert_eq!(neutralize_mentions(&out), out, "{raw}");
        }
        assert_eq!(neutralize_mentions("&#x40;octocat"), "@\u{200D}octocat");
        assert_eq!(
            neutralize_mentions("&#64;&#111;ctocat"),
            "@\u{200D}&#111;ctocat"
        );
        assert_eq!(
            neutralize_mentions("&amp; &#65; &#x41;"),
            "&amp; &#65; &#x41;"
        );
        assert_eq!(neutralize_mentions("a&#64;b.com"), "a@b.com");
    }

    #[test]
    fn a_long_agent_body_is_cut_to_fit_and_keeps_its_marker() {
        let long = "x".repeat(MAX_BODY_CHARS * 2);
        let plan = plan_posts(
            &[
                finding("src/a.rs", 7, Side::New, "Title", &long),
                finding("src/a.rs", 99, Side::New, &long, "desc"),
            ],
            &[],
            &diff(),
            SummaryInput::default(),
        );
        let body = &plan.create[0].body;
        assert!(
            body.chars().count() < MAX_BODY_CHARS + 200,
            "{}",
            body.len()
        );
        assert!(body.contains("truncated"));
        assert_eq!(marker_key(body), Some(no_repeat_key("src/a.rs", "Title")));
        assert!(plan.summary_body.chars().count() < MAX_BODY_CHARS + 200);
        assert!(is_summary(&plan.summary_body));
    }
}
