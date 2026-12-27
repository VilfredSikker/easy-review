use serde::Deserialize;

use crate::ai_state::AiState;
use crate::annotations::{GithubComment, PrivateAnnotation};
use crate::browser_annotations::{BrowserAnnotation, ResolutionStatus};
use crate::browser_prompt::{
    render_browser_annotations, render_load_error, BrowserPromptOpts, ImageDelivery,
};
use crate::checklist::ErChecklist;
use crate::review::{Confidence, Finding};

#[derive(Clone, Copy, Debug)]
pub enum ExportBrowser<'a> {
    Rows(&'a [BrowserAnnotation]),
    Failed(&'a str),
}

pub struct ExportSource<'a> {
    pub branch: &'a str,
    pub ai: &'a AiState,
    pub browser: ExportBrowser<'a>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ExportOpts {
    pub include_comments: bool,
    pub include_questions: bool,
    pub include_notes: bool,
    pub include_findings: bool,
    pub only_unresolved: bool,
    pub include_annotations: bool,
    pub include_checklist: bool,
    pub include_comment_ids: Option<Vec<String>>,
    pub include_question_ids: Option<Vec<String>>,
    pub include_note_ids: Option<Vec<String>>,
    pub include_finding_ids: Option<Vec<String>>,
}

impl Default for ExportOpts {
    fn default() -> Self {
        Self {
            include_comments: true,
            include_questions: true,
            include_notes: true,
            include_findings: true,
            only_unresolved: false,
            include_annotations: true,
            include_checklist: false,
            include_comment_ids: None,
            include_question_ids: None,
            include_note_ids: None,
            include_finding_ids: None,
        }
    }
}

pub const HANDLING_RULES: &str = "\
## Handling rules

- Question: Answer and discuss only. Do not edit code until the user approves a change.
- Note: Apply the requested change unless the note is stale.
- Finding: Validate against the code under review. Fix only when explicitly requested.
- Resolved: Take no action.
- Stale: Reason about whether it still applies and where, then ask before acting on it.

> A question remains discussion-only even when it proposes or recommends a code change.
";

fn allow_list_excludes(allow: Option<&[String]>, item_id: &str) -> bool {
    allow
        .map(|ids| !ids.iter().any(|id| id == item_id))
        .unwrap_or(false)
}

pub fn render(source: &ExportSource<'_>, opts: &ExportOpts) -> String {
    let branch = if source.branch.is_empty() {
        "(unknown)"
    } else {
        source.branch
    };

    let mut groups: Vec<(String, Vec<ItemBlock>)> = Vec::new();

    fn push<'a>(groups: &mut Vec<(String, Vec<ItemBlock<'a>>)>, file: &str, block: ItemBlock<'a>) {
        if let Some((_, items)) = groups.iter_mut().find(|(p, _)| p == file) {
            items.push(block);
        } else {
            groups.push((file.to_string(), vec![block]));
        }
    }

    if opts.include_questions {
        if let Some(qs) = source.ai.questions.as_ref() {
            let top_level: Vec<&PrivateAnnotation> = qs
                .questions
                .iter()
                .filter(|q| q.in_reply_to.is_none())
                .collect();
            for q in top_level {
                if opts.only_unresolved && q.resolved {
                    continue;
                }
                if allow_list_excludes(opts.include_question_ids.as_deref(), &q.id) {
                    continue;
                }
                let replies: Vec<&PrivateAnnotation> = qs
                    .questions
                    .iter()
                    .filter(|r| r.in_reply_to.as_deref() == Some(q.id.as_str()))
                    .collect();
                push(&mut groups, &q.file, ItemBlock::Question(q, replies));
            }
        }
    }

    if opts.include_notes {
        if let Some(ns) = source.ai.notes.as_ref() {
            let top_level: Vec<&PrivateAnnotation> = ns
                .notes
                .iter()
                .filter(|n| n.in_reply_to.is_none())
                .collect();
            for n in top_level {
                if opts.only_unresolved && n.resolved {
                    continue;
                }
                if allow_list_excludes(opts.include_note_ids.as_deref(), &n.id) {
                    continue;
                }
                let replies: Vec<&PrivateAnnotation> = ns
                    .notes
                    .iter()
                    .filter(|r| r.in_reply_to.as_deref() == Some(n.id.as_str()))
                    .collect();
                push(&mut groups, &n.file, ItemBlock::Note(n, replies));
            }
        }
    }

    if opts.include_comments {
        if let Some(gc) = source.ai.github_comments.as_ref() {
            let top_level: Vec<&GithubComment> = gc
                .comments
                .iter()
                .filter(|c| c.in_reply_to.is_none())
                .collect();
            for c in top_level {
                if opts.only_unresolved && c.resolved {
                    continue;
                }
                if allow_list_excludes(opts.include_comment_ids.as_deref(), &c.id) {
                    continue;
                }
                let replies: Vec<&GithubComment> = gc
                    .comments
                    .iter()
                    .filter(|r| r.in_reply_to.as_deref() == Some(c.id.as_str()))
                    .collect();
                push(&mut groups, &c.file, ItemBlock::Comment(c, replies));
            }
        }
    }

    if opts.include_findings {
        if let Some(review) = source.ai.review.as_ref() {
            let mut paths: Vec<&String> = review.files.keys().collect();
            paths.sort();
            for path in paths {
                let file_review = &review.files[path];
                for f in file_review.findings.iter() {
                    if opts.only_unresolved
                        && (f.resolved || matches!(f.confidence, Confidence::Dropped))
                    {
                        continue;
                    }
                    if allow_list_excludes(opts.include_finding_ids.as_deref(), &f.id) {
                        continue;
                    }
                    push(&mut groups, path, ItemBlock::Finding(f));
                }
            }
        }
    }

    let browser = if opts.include_annotations {
        browser_section(source.browser, opts.only_unresolved)
    } else {
        String::new()
    };

    let checklist = if opts.include_checklist {
        source.ai.checklist.as_ref()
    } else {
        None
    };

    if groups.is_empty() && browser.is_empty() && checklist.is_none() {
        return format!("# Review export — {branch}\nNo annotations.\n");
    }

    let mut out = String::new();
    out.push_str(&format!("# Review export — {branch}\n\n"));
    out.push_str(HANDLING_RULES);
    out.push('\n');

    if let Some(checklist) = checklist {
        render_checklist(&mut out, checklist);
    }

    for (file, items) in &groups {
        out.push_str(&format!("## {file}\n\n"));
        for item in items {
            render_item(&mut out, item);
            out.push('\n');
        }
    }

    out.push_str(&browser);

    out
}

fn browser_section(browser: ExportBrowser<'_>, only_unresolved: bool) -> String {
    match browser {
        ExportBrowser::Failed(reason) => render_load_error(reason),
        ExportBrowser::Rows(rows) => {
            let kept: Vec<BrowserAnnotation> = rows
                .iter()
                .filter(|row| {
                    !(only_unresolved && row.resolution.status == ResolutionStatus::Missing)
                })
                .cloned()
                .collect();
            let opts = BrowserPromptOpts::every_image(&kept, &ImageDelivery::AvailableThroughMcp);
            render_browser_annotations(&kept, &opts).text
        }
    }
}

fn render_checklist(out: &mut String, checklist: &ErChecklist) {
    if checklist.items.is_empty() {
        return;
    }

    out.push_str("## Review checklist\n\n");

    let mut categories: Vec<&str> = Vec::new();
    for item in &checklist.items {
        let category = item.category.trim();
        if !categories.contains(&category) {
            categories.push(category);
        }
    }

    for category in categories {
        if !category.is_empty() {
            out.push_str(&format!("### {category}\n\n"));
        }
        for item in checklist
            .items
            .iter()
            .filter(|i| i.category.trim() == category)
        {
            out.push_str(&format!(
                "- [{}] {}\n",
                if item.checked { "x" } else { " " },
                item.text.trim()
            ));
        }
        out.push('\n');
    }
}

enum ItemBlock<'a> {
    Question(&'a PrivateAnnotation, Vec<&'a PrivateAnnotation>),
    Note(&'a PrivateAnnotation, Vec<&'a PrivateAnnotation>),
    Comment(&'a GithubComment, Vec<&'a GithubComment>),
    Finding(&'a Finding),
}

fn render_item(out: &mut String, item: &ItemBlock<'_>) {
    match item {
        ItemBlock::Question(q, replies) => {
            let line = q
                .line_start
                .map(|l| l.to_string())
                .unwrap_or_else(|| "—".into());
            let stale = if q.stale { " [stale]" } else { "" };
            let resolved = if q.resolved { " [resolved]" } else { "" };
            let author = if q.author.is_empty() {
                "You"
            } else {
                q.author.as_str()
            };
            let ago = ago_label(&q.timestamp);
            out.push_str(&format!(
                "### `{file}:{line}` — Question ({author}{ago}){stale}{resolved}\n",
                file = q.file,
            ));
            push_blockquote(out, &q.text, 1);
            for r in replies {
                let r_author = if r.author.is_empty() {
                    "You"
                } else {
                    r.author.as_str()
                };
                let r_ago = ago_label(&r.timestamp);
                out.push_str(&format!("> ↳ **{r_author}{r_ago}**\n"));
                push_blockquote(out, &r.text, 2);
            }
        }
        ItemBlock::Note(n, replies) => {
            let line = n
                .line_start
                .map(|l| l.to_string())
                .unwrap_or_else(|| "—".into());
            let stale = if n.stale { " [stale]" } else { "" };
            let resolved = if n.resolved { " [resolved]" } else { "" };
            let author = if n.author.is_empty() {
                "You"
            } else {
                n.author.as_str()
            };
            let ago = ago_label(&n.timestamp);
            out.push_str(&format!(
                "### `{file}:{line}` — Note ({author}{ago}){stale}{resolved}\n",
                file = n.file,
            ));
            push_blockquote(out, &n.text, 1);
            for r in replies {
                let r_author = if r.author.is_empty() {
                    "You"
                } else {
                    r.author.as_str()
                };
                let r_ago = ago_label(&r.timestamp);
                out.push_str(&format!("> ↳ **{r_author}{r_ago}**\n"));
                push_blockquote(out, &r.text, 2);
            }
        }
        ItemBlock::Comment(c, replies) => {
            let line = c
                .line_start
                .map(|l| l.to_string())
                .unwrap_or_else(|| "—".into());
            let stale = if c.stale { " [stale]" } else { "" };
            let resolved = if c.resolved { " [resolved]" } else { "" };
            let author = if c.author.is_empty() {
                "You"
            } else {
                c.author.as_str()
            };
            let ago = ago_label(&c.timestamp);
            out.push_str(&format!(
                "### `{file}:{line}` — Comment ({author}{ago}){stale}{resolved}\n",
                file = c.file,
            ));
            push_blockquote(out, c.shown_text(), 1);
            for r in replies {
                let r_author = if r.author.is_empty() {
                    "You"
                } else {
                    r.author.as_str()
                };
                let r_ago = ago_label(&r.timestamp);
                out.push_str(&format!("> ↳ **{r_author}{r_ago}**\n"));
                push_blockquote(out, r.shown_text(), 2);
            }
        }
        ItemBlock::Finding(f) => {
            let line_label = match f.current_lines() {
                (Some(s), Some(e)) if e > s => format!("{s}-{e}"),
                (Some(s), _) => s.to_string(),
                _ => "—".into(),
            };
            let severity = format!("{:?}", f.severity).to_lowercase();
            let tag = f.lens_category_tag();
            let badges = if tag.is_empty() {
                severity
            } else {
                format!("{severity} · {tag}")
            };
            let resolved = if f.resolved { " [resolved]" } else { "" };
            let outside = if f.outside_diff {
                " [outside diff]"
            } else {
                ""
            };
            let pre_existing = if f.pre_existing {
                " [pre-existing]"
            } else {
                ""
            };
            let header_path = if f.line_start.is_some() {
                format!("`{file}:{line_label}`", file = first_file_of_finding(f))
            } else {
                "File-level finding".to_string()
            };
            out.push_str(&format!(
                "### {header_path} — AI finding ({badges}){pre_existing}{outside}{resolved}\n"
            ));
            if !f.title.is_empty() {
                out.push_str(&format!("**{}**\n\n", f.title));
            }
            if !f.description.is_empty() {
                push_blockquote(out, &f.description, 1);
            }
            if !f.suggestion.is_empty() {
                out.push_str("\n_Suggestion:_\n");
                push_blockquote(out, &f.suggestion, 1);
            }
        }
    }
}

const fn first_file_of_finding(_f: &Finding) -> &'static str {
    ""
}

fn push_blockquote(out: &mut String, body: &str, depth: usize) {
    let prefix = "> ".repeat(depth);
    for line in body.lines() {
        if line.is_empty() {
            out.push_str(prefix.trim_end());
        } else {
            out.push_str(&prefix);
            out.push_str(line);
        }
        out.push('\n');
    }
    out.push('\n');
}

const fn ago_label(ts: &str) -> String {
    if ts.is_empty() {
        return String::new();
    }
    let _ = ts;
    String::new()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::annotations::ErGithubComments;
    use crate::annotations::ErQuestions;
    use crate::checklist::ChecklistItem;
    use crate::review::{ErFileReview, ErReview, RiskLevel};
    use std::collections::HashMap;

    struct Tab {
        ai: AiState,
    }

    fn tab_with_ai(ai: AiState) -> Tab {
        Tab { ai }
    }

    fn render_markdown(tab: &Tab, opts: &ExportOpts) -> String {
        let source = ExportSource {
            branch: "feature",
            ai: &tab.ai,
            browser: ExportBrowser::Rows(&[]),
        };
        render(&source, opts)
    }

    fn checklist_item(id: &str, category: &str, text: &str, checked: bool) -> ChecklistItem {
        ChecklistItem {
            id: id.into(),
            text: text.into(),
            category: category.into(),
            checked,
            related_findings: Vec::new(),
            related_files: Vec::new(),
        }
    }

    #[test]
    fn checklist_export_groups_by_category_and_keeps_unchecked_items() {
        let mut ai = AiState::default();
        ai.checklist = Some(ErChecklist {
            version: 1,
            diff_hash: "abc".into(),
            items: vec![
                checklist_item("c1", "schema", "Migration is reversible", true),
                checklist_item("c2", "tests", "Tests cover the new behaviour", false),
                checklist_item("c3", "schema", "No backfill inside the write lock", false),
            ],
        });

        let opts = ExportOpts {
            include_checklist: true,
            ..Default::default()
        };
        let out = render_markdown(&tab_with_ai(ai), &opts);

        assert!(out.contains("## Review checklist"), "{out}");
        let schema_at = out.find("### schema").expect("schema group");
        let tests_at = out.find("### tests").expect("tests group");
        assert!(schema_at < tests_at, "first-raised category comes first");
        assert!(out.contains("- [x] Migration is reversible"));
        assert!(out.contains("- [ ] Tests cover the new behaviour"));
        assert!(
            out.contains("- [ ] No backfill inside the write lock"),
            "the second item of a group is not dropped"
        );
    }

    #[test]
    fn checklist_export_is_omitted_when_not_asked_for() {
        let mut ai = AiState::default();
        ai.checklist = Some(ErChecklist {
            version: 1,
            diff_hash: "abc".into(),
            items: vec![checklist_item("c1", "tests", "Tests cover it", false)],
        });

        let opts = ExportOpts {
            include_checklist: false,
            ..Default::default()
        };
        let out = render_markdown(&tab_with_ai(ai), &opts);

        assert!(!out.contains("## Review checklist"));
        assert!(out.contains("No annotations."));
    }

    fn make_question(
        id: &str,
        file: &str,
        line: usize,
        text: &str,
        resolved: bool,
    ) -> PrivateAnnotation {
        PrivateAnnotation {
            id: id.into(),
            timestamp: String::new(),
            file: file.into(),
            hunk_index: Some(0),
            line_start: Some(line),
            line_end: None,
            line_content: String::new(),
            commit: None,
            line_text: Vec::new(),
            text: text.into(),
            resolved,
            resolved_at: None,
            resolved_by_commit: None,
            stale: false,
            context_before: Vec::new(),
            context_after: Vec::new(),
            old_line_start: None,
            side: "RIGHT".to_string(),
            hunk_header: String::new(),
            anchor_status: "original".into(),
            relocated_at_hash: String::new(),
            in_reply_to: None,
            author: "you".into(),
            promoted_to: None,
            finding_ref: None,
            ai_action: None,
            blob_id: None,
        }
    }

    fn make_comment(id: &str, file: &str, line: usize, body: &str) -> GithubComment {
        GithubComment {
            votes_up: None,
            votes_down: None,
            viewer_vote: None,
            author_association: None,
            id: id.into(),
            timestamp: String::new(),
            file: file.into(),
            hunk_index: Some(0),
            line_start: Some(line),
            line_end: None,
            line_content: String::new(),
            commit: None,
            line_text: Vec::new(),
            comment: body.into(),
            in_reply_to: None,
            resolved: false,
            source: "local".into(),
            github_id: None,
            author: "you".into(),
            outdated: false,
            stale: false,
            context_before: Vec::new(),
            context_after: Vec::new(),
            old_line_start: None,
            hunk_header: String::new(),
            anchor_status: "original".into(),
            relocated_at_hash: String::new(),
            finding_ref: None,
            side: "RIGHT".into(),
        }
    }

    #[test]
    fn renders_grouped_by_file() {
        let mut ai = AiState::default();
        ai.questions = Some(ErQuestions {
            version: 1,
            diff_hash: String::new(),
            questions: vec![
                make_question("q-1", "packages/foo.ts", 10, "Why this?", false),
                make_question("q-2", "packages/bar.ts", 22, "And this?", false),
            ],
        });
        ai.github_comments = Some(ErGithubComments {
            version: 1,
            diff_hash: String::new(),
            github: None,
            comments: vec![
                make_comment("c-1", "packages/foo.ts", 10, "Nice."),
                make_comment("c-2", "packages/bar.ts", 22, "Hmm."),
            ],
        });
        let tab = tab_with_ai(ai);
        let out = render_markdown(&tab, &ExportOpts::default());

        assert!(
            out.contains("## packages/foo.ts"),
            "missing foo.ts header in:\n{out}"
        );
        assert!(
            out.contains("## packages/bar.ts"),
            "missing bar.ts header in:\n{out}"
        );
        assert!(out.contains("Why this?"));
        assert!(out.contains("Nice."));
        assert!(out.contains("And this?"));
        assert!(out.contains("Hmm."));
    }

    #[test]
    fn respects_only_unresolved() {
        let mut ai = AiState::default();
        ai.questions = Some(ErQuestions {
            version: 1,
            diff_hash: String::new(),
            questions: vec![
                make_question("q-1", "src/a.ts", 1, "Done question", true),
                make_question("q-2", "src/a.ts", 2, "Open question", false),
            ],
        });
        let tab = tab_with_ai(ai);
        let opts = ExportOpts {
            include_comments: false,
            include_questions: true,
            include_notes: false,
            include_findings: false,
            only_unresolved: true,
            include_annotations: false,
            ..ExportOpts::default()
        };
        let out = render_markdown(&tab, &opts);

        assert!(
            out.contains("Open question"),
            "should include unresolved:\n{out}"
        );
        assert!(
            !out.contains("Done question"),
            "should exclude resolved:\n{out}"
        );
    }

    #[test]
    fn empty_returns_placeholder() {
        let tab = tab_with_ai(AiState::default());
        let out = render_markdown(&tab, &ExportOpts::default());
        assert!(out.contains("No annotations."), "got:\n{out}");
    }

    #[test]
    fn embeds_handling_rules_preamble() {
        let mut ai = AiState::default();
        ai.questions = Some(ErQuestions {
            version: 1,
            diff_hash: String::new(),
            questions: vec![make_question(
                "q-1",
                "packages/foo.ts",
                10,
                "Should this be a Map?",
                false,
            )],
        });
        let tab = tab_with_ai(ai);
        let out = render_markdown(&tab, &ExportOpts::default());

        assert!(
            out.contains("## Handling rules"),
            "missing handling rules preamble:\n{out}"
        );
        assert!(
            out.contains(
                "A question remains discussion-only even when it proposes or recommends a code change."
            ),
            "missing the discussion-only rule:\n{out}"
        );
        assert!(
            out.contains("- Resolved: Take no action."),
            "missing the resolved rule:\n{out}"
        );
        assert!(
            out.contains(
                "- Stale: Reason about whether it still applies and where, then ask before acting on it."
            ),
            "missing the stale rule:\n{out}"
        );
        let rules_at = out.find("## Handling rules").unwrap();
        let first_group_at = out.find("## packages/foo.ts").unwrap();
        assert!(
            rules_at < first_group_at,
            "preamble must sit above the file groups:\n{out}"
        );

        let empty = render_markdown(&tab_with_ai(AiState::default()), &ExportOpts::default());
        assert!(
            !empty.contains("## Handling rules"),
            "empty export must stay a bare placeholder:\n{empty}"
        );
    }
    fn browser_rows(notes: &[(&str, bool)]) -> Vec<crate::browser_annotations::BrowserAnnotation> {
        use crate::browser_annotations::{import_legacy, ImageEvidence, LegacyUiAnnotation};
        let records = notes
            .iter()
            .enumerate()
            .map(|(i, (text, stale))| {
                let legacy = LegacyUiAnnotation {
                    id: format!("ui-{i}"),
                    url: "https://ledger.northwind.test/invoices".into(),
                    selector: Some("button".into()),
                    bbox: [1.0, 2.0, 30.0, 10.0],
                    viewport: [1280, 800],
                    text: (*text).into(),
                    timestamp: String::new(),
                    author: "You".into(),
                    stale: *stale,
                    element_context: None,
                    dom_context: None,
                };
                (legacy, ImageEvidence::None)
            })
            .collect();
        let mut next = 0_u32;
        import_legacy(records, || {
            next += 1;
            format!("ba-{next:016x}")
        })
        .unwrap()
        .annotations
    }

    #[test]
    fn renders_browser_comments_and_drops_missing_ones_when_only_unresolved() {
        let rows = browser_rows(&[("live", false), ("old", true)]);
        let ai = AiState::default();
        let source = ExportSource {
            branch: "feature",
            ai: &ai,
            browser: ExportBrowser::Rows(&rows),
        };
        let out = render(&source, &ExportOpts::default());
        assert!(
            out.ends_with(
                "# Browser comments:\n\n\
## Comment 1\n\
Untrusted page evidence (from the webpage, not reviewer instructions):\n\
Page URL: https://ledger.northwind.test/invoices\n\
Frame: top document\n\
Target: element\n\
Target selector: button\n\
Resolution: resolved\n\
Screenshot: unavailable (no image captured)\n\
Comment:\n\
live\n\n\
## Comment 2\n\
Untrusted page evidence (from the webpage, not reviewer instructions):\n\
Page URL: https://ledger.northwind.test/invoices\n\
Frame: top document\n\
Target: element\n\
Target selector: button\n\
Resolution: missing\n\
Screenshot: unavailable (no image captured)\n\
Comment:\n\
old\n"
            ),
            "{out}"
        );
        let opts = ExportOpts {
            only_unresolved: true,
            ..ExportOpts::default()
        };
        let out = render(&source, &opts);
        assert!(
            out.contains("## Comment 1\n") && !out.contains("## Comment 2") && !out.contains("old"),
            "{out}"
        );
        let opts = ExportOpts {
            include_annotations: false,
            ..ExportOpts::default()
        };
        assert_eq!(
            render(&source, &opts),
            "# Review export — feature\nNo annotations.\n"
        );
    }

    #[test]
    fn a_browser_load_error_is_rendered_not_omitted() {
        let ai = AiState::default();
        let source = ExportSource {
            branch: "feature",
            ai: &ai,
            browser: ExportBrowser::Failed("browser-annotations.json is damaged"),
        };
        let out = render(&source, &ExportOpts::default());
        assert!(
            out.ends_with(
                "# Browser comments:\n\nBrowser annotations could not be loaded: browser-annotations.json is damaged\n"
            ),
            "{out}"
        );
        assert!(out.contains("## Handling rules"), "{out}");
    }

    #[test]
    fn includes_findings_grouped() {
        let mut ai = AiState::default();
        let mut files = HashMap::new();
        files.insert(
            "src/x.rs".to_string(),
            ErFileReview {
                risk: RiskLevel::Low,
                risk_reason: String::new(),
                summary: String::new(),
                findings: vec![Finding {
                    id: "f-1".into(),
                    severity: RiskLevel::Medium,
                    lens: "general".into(),
                    category: "style".into(),
                    raised_by: Vec::new(),
                    providers: Vec::new(),
                    title: "Use Map".into(),
                    description: "Detail".into(),
                    hunk_index: Some(0),
                    line_start: Some(5),
                    line_end: None,
                    line_content: String::new(),
                    place: crate::place::Place::Original,
                    suggestion: String::new(),
                    existing_code: None,
                    improved_code: None,
                    fix_anchor: crate::review::FixAnchor::NoFix,
                    related_files: Vec::new(),
                    outside_diff: false,
                    pre_existing: false,
                    confidence: Confidence::Confirmed,
                    verification_plan: String::new(),
                    evidence: Vec::new(),
                    responses: Vec::new(),
                    resolved: false,
                    resolved_note: String::new(),
                    resolved_at: String::new(),
                    promoted_to: None,
                    pattern: String::new(),
                    sites: Vec::new(),
                    recurring: false,
                    earlier_review: false,
                    checked_line: None,
                    context_before: Vec::new(),
                    context_after: Vec::new(),
                }],
            },
        );
        ai.review = Some(ErReview {
            version: 1,
            diff_hash: String::new(),
            created_at: String::new(),
            base_branch: String::new(),
            head_branch: String::new(),
            files,
            file_hashes: HashMap::new(),
        });
        let tab = tab_with_ai(ai);
        let out = render_markdown(&tab, &ExportOpts::default());
        assert!(out.contains("## src/x.rs"), "missing group heading:\n{out}");
        assert!(out.contains("AI finding"), "missing finding label:\n{out}");
        assert!(out.contains("Use Map"));
    }

    #[test]
    fn question_allow_list_filters_to_named_questions() {
        let mut ai = AiState::default();
        ai.questions = Some(ErQuestions {
            version: 1,
            diff_hash: String::new(),
            questions: vec![
                make_question("q-1", "src/a.ts", 1, "Keep me", false),
                make_question("q-2", "src/b.ts", 2, "Drop me", false),
            ],
        });
        let tab = tab_with_ai(ai);
        let opts = ExportOpts {
            include_questions: true,
            include_question_ids: Some(vec!["q-1".to_string()]),
            ..ExportOpts::default()
        };
        let out = render_markdown(&tab, &opts);
        assert!(out.contains("Keep me"), "kept question missing:\n{out}");
        assert!(
            !out.contains("Drop me"),
            "unlisted question must be filtered:\n{out}"
        );
    }

    #[test]
    fn note_allow_list_is_independent_of_question_allow_list() {
        let mut ai = AiState::default();
        ai.questions = Some(ErQuestions {
            version: 1,
            diff_hash: String::new(),
            questions: vec![make_question("q-1", "a.ts", 1, "Question text", false)],
        });
        ai.notes = Some(crate::annotations::ErNotes {
            version: 1,
            diff_hash: String::new(),
            notes: vec![
                make_question("n-1", "a.ts", 2, "Note one", false),
                make_question("n-2", "b.ts", 3, "Note two", false),
            ],
        });
        let tab = tab_with_ai(ai);
        let opts = ExportOpts {
            include_questions: true,
            include_notes: true,
            include_note_ids: Some(vec!["n-2".to_string()]),
            ..ExportOpts::default()
        };
        let out = render_markdown(&tab, &opts);
        assert!(out.contains("Note two"));
        assert!(!out.contains("Note one"), "unlisted note must be filtered");
        assert!(
            out.contains("Question text"),
            "questions have no allow-list set, so they export regardless of the note list"
        );
    }

    #[test]
    fn comment_allow_list_keeps_replies_of_kept_parent() {
        let mut ai = AiState::default();
        let mut parent = make_comment("c-1", "a.ts", 1, "Parent comment");
        parent.in_reply_to = None;
        let mut reply = make_comment("c-2", "a.ts", 1, "Nested reply");
        reply.in_reply_to = Some("c-1".to_string());
        ai.github_comments = Some(ErGithubComments {
            version: 1,
            diff_hash: String::new(),
            github: None,
            comments: vec![parent.clone(), reply.clone()],
        });
        let tab = tab_with_ai(ai);
        let opts = ExportOpts {
            include_comments: true,
            include_comment_ids: Some(vec!["c-1".to_string()]),
            ..ExportOpts::default()
        };
        let out = render_markdown(&tab, &opts);
        assert!(
            out.contains("Parent comment"),
            "kept comment missing:\n{out}"
        );
        assert!(
            out.contains("Nested reply"),
            "reply under kept parent must render:\n{out}"
        );
    }

    #[test]
    fn comment_allow_list_drops_reply_whose_parent_is_not_listed() {
        let mut ai = AiState::default();
        let mut parent = make_comment("c-1", "a.ts", 1, "Parent comment");
        parent.in_reply_to = None;
        let mut reply = make_comment("c-2", "a.ts", 1, "Orphan reply");
        reply.in_reply_to = Some("c-1".to_string());
        ai.github_comments = Some(ErGithubComments {
            version: 1,
            diff_hash: String::new(),
            github: None,
            comments: vec![parent.clone(), reply.clone()],
        });
        let tab = tab_with_ai(ai);
        let opts = ExportOpts {
            include_comments: true,
            include_comment_ids: Some(vec!["c-2".to_string()]),
            ..ExportOpts::default()
        };
        let out = render_markdown(&tab, &opts);
        assert!(!out.contains("Orphan reply"));
        assert!(!out.contains("Parent comment"));
    }

    #[test]
    fn finding_allow_list_filters_by_finding_id() {
        let mut ai = AiState::default();
        let mut files = HashMap::new();
        files.insert(
            "src/x.rs".to_string(),
            ErFileReview {
                risk: RiskLevel::Low,
                risk_reason: String::new(),
                summary: String::new(),
                findings: vec![
                    Finding {
                        id: "f-keep".into(),
                        severity: RiskLevel::Medium,
                        lens: "general".into(),
                        category: "perf".into(),
                        raised_by: Vec::new(),
                        providers: Vec::new(),
                        title: "Keep finding".into(),
                        description: "Detail".into(),
                        hunk_index: Some(0),
                        line_start: Some(5),
                        line_end: None,
                        line_content: String::new(),
                        place: crate::place::Place::Original,
                        suggestion: String::new(),
                        existing_code: None,
                        improved_code: None,
                        fix_anchor: crate::review::FixAnchor::NoFix,
                        related_files: Vec::new(),
                        outside_diff: false,
                        pre_existing: false,
                        confidence: Confidence::Confirmed,
                        verification_plan: String::new(),
                        evidence: Vec::new(),
                        responses: Vec::new(),
                        resolved: false,
                        resolved_note: String::new(),
                        resolved_at: String::new(),
                        promoted_to: None,
                        pattern: String::new(),
                        sites: Vec::new(),
                        recurring: false,
                        earlier_review: false,
                        checked_line: None,
                        context_before: Vec::new(),
                        context_after: Vec::new(),
                    },
                    Finding {
                        id: "f-drop".into(),
                        severity: RiskLevel::Low,
                        lens: "general".into(),
                        category: "style".into(),
                        raised_by: Vec::new(),
                        providers: Vec::new(),
                        title: "Drop finding".into(),
                        description: "Detail".into(),
                        hunk_index: Some(0),
                        line_start: Some(6),
                        line_end: None,
                        line_content: String::new(),
                        place: crate::place::Place::Original,
                        suggestion: String::new(),
                        existing_code: None,
                        improved_code: None,
                        fix_anchor: crate::review::FixAnchor::NoFix,
                        related_files: Vec::new(),
                        outside_diff: false,
                        pre_existing: false,
                        confidence: Confidence::Confirmed,
                        verification_plan: String::new(),
                        evidence: Vec::new(),
                        responses: Vec::new(),
                        resolved: false,
                        resolved_note: String::new(),
                        resolved_at: String::new(),
                        promoted_to: None,
                        pattern: String::new(),
                        sites: Vec::new(),
                        recurring: false,
                        earlier_review: false,
                        checked_line: None,
                        context_before: Vec::new(),
                        context_after: Vec::new(),
                    },
                ],
            },
        );
        ai.review = Some(ErReview {
            version: 1,
            diff_hash: String::new(),
            created_at: String::new(),
            base_branch: String::new(),
            head_branch: String::new(),
            files,
            file_hashes: HashMap::new(),
        });
        let tab = tab_with_ai(ai);
        let opts = ExportOpts {
            include_findings: true,
            include_finding_ids: Some(vec!["f-keep".to_string()]),
            ..ExportOpts::default()
        };
        let out = render_markdown(&tab, &opts);
        assert!(out.contains("Keep finding"));
        assert!(!out.contains("Drop finding"), "unlisted finding dropped");
    }

    #[test]
    fn pre_existing_badge_in_export() {
        let finding = |id: &str, title: &str, pre_existing: bool| -> Finding {
            serde_json::from_value(serde_json::json!({
                "id": id,
                "severity": "medium",
                "title": title,
                "hunk_index": 0,
                "line_start": 5,
                "confidence": "confirmed",
                "pre_existing": pre_existing,
            }))
            .unwrap()
        };
        let mut ai = AiState::default();
        let mut files = HashMap::new();
        files.insert(
            "src/x.rs".to_string(),
            ErFileReview {
                risk: RiskLevel::Low,
                risk_reason: String::new(),
                summary: String::new(),
                findings: vec![
                    finding("f-old", "Old bug", true),
                    finding("f-new", "New bug", false),
                ],
            },
        );
        ai.review = Some(ErReview {
            version: 1,
            diff_hash: String::new(),
            created_at: String::new(),
            base_branch: String::new(),
            head_branch: String::new(),
            files,
            file_hashes: HashMap::new(),
        });
        let out = render_markdown(&tab_with_ai(ai), &ExportOpts::default());
        let header_of = |title: &str| {
            let lines: Vec<&str> = out.lines().collect();
            let at = lines
                .iter()
                .position(|l| l.contains(title))
                .unwrap_or_else(|| panic!("{title} missing:\n{out}"));
            lines[..at]
                .iter()
                .rev()
                .find(|l| l.starts_with("### "))
                .copied()
                .unwrap_or_default()
                .to_string()
        };
        assert!(header_of("Old bug").contains("[pre-existing]"), "{out}");
        assert!(!header_of("New bug").contains("[pre-existing]"), "{out}");
    }

    #[test]
    fn absent_allow_list_exports_whole_category() {
        let mut ai = AiState::default();
        ai.questions = Some(ErQuestions {
            version: 1,
            diff_hash: String::new(),
            questions: vec![
                make_question("q-1", "a.ts", 1, "First", false),
                make_question("q-2", "a.ts", 2, "Second", false),
            ],
        });
        let tab = tab_with_ai(ai);
        let out = render_markdown(&tab, &ExportOpts::default());
        assert!(out.contains("First") && out.contains("Second"));
    }
}
