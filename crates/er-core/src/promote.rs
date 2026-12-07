use crate::ai_state::append_promote_replies;
use crate::annotations::{new_annotation_id, PrivateAnnotation};
use crate::review::{Finding, FixAnchor};

#[doc = r#"```compile_fail
use er_core::promote::PromotedComment;
let _ = PromotedComment {
    path: String::new(),
    hunk_index: None,
    line_start: 1,
    line_end: None,
    side: String::new(),
    body: String::new(),
};
```"#]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PromotedComment {
    path: String,
    hunk_index: Option<usize>,
    line_start: usize,
    line_end: Option<usize>,
    side: String,
    body: String,
}

impl PromotedComment {
    pub fn path(&self) -> &str {
        &self.path
    }

    pub fn hunk_index(&self) -> Option<usize> {
        self.hunk_index
    }

    pub fn line_start(&self) -> usize {
        self.line_start
    }

    pub fn line_end(&self) -> Option<usize> {
        self.line_end
    }

    pub fn side(&self) -> &str {
        &self.side
    }

    pub fn body(&self) -> &str {
        &self.body
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PromotionAnchor {
    pub line_content: String,
    pub context_before: Vec<String>,
    pub context_after: Vec<String>,
    pub old_line_start: Option<usize>,
    pub hunk_header: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PromoteError {
    DocumentAnchor,
    NoLine,
    Detached,
    FixMoved,
    SuggestionOutsidePr,
}

impl std::fmt::Display for PromoteError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::DocumentAnchor => {
                f.write_str("This line is not in the diff, so it cannot become a GitHub comment")
            }
            Self::NoLine => f.write_str(
                "This item has no line in the diff, so it cannot become a GitHub comment",
            ),
            Self::Detached => f.write_str(
                "er could not find this finding's line in the current diff, so it cannot become a GitHub comment",
            ),
            Self::FixMoved => f.write_str(SUGGESTION_HEAD_MOVED),
            Self::SuggestionOutsidePr => f.write_str(
                "A suggestion posts only from the PR's own view; open the PR, or delete the suggestion block",
            ),
        }
    }
}

impl std::error::Error for PromoteError {}

pub fn promote_to_github(
    source: &PrivateAnnotation,
    thread: &[PrivateAnnotation],
    body: Option<String>,
) -> Result<PromotedComment, PromoteError> {
    if source.is_document_anchor() {
        return Err(PromoteError::DocumentAnchor);
    }
    let line_start = source.line_start.ok_or(PromoteError::NoLine)?;
    let replies = replies_of(source, thread);
    let body = body.unwrap_or_else(|| build_promoted_body(&source.text, &replies));
    Ok(PromotedComment {
        path: source.file.clone(),
        hunk_index: source.hunk_index,
        line_start,
        line_end: None,
        side: normal_side(&source.side),
        body,
    })
}

pub fn promote_to_note(
    source: &PrivateAnnotation,
    thread: &[PrivateAnnotation],
    body: Option<String>,
    file: String,
    anchor: PromotionAnchor,
    diff_hash: String,
) -> PrivateAnnotation {
    let replies = replies_of(source, thread);
    let text = body.unwrap_or_else(|| build_promoted_body(&source.text, &replies));
    let hunk_index = if source.is_document_anchor() {
        None
    } else {
        source.hunk_index
    };
    PrivateAnnotation {
        id: new_annotation_id("n-"),
        timestamp: crate::clock::now_rfc3339(),
        file,
        hunk_index,
        line_start: source.line_start,
        line_end: None,
        line_content: anchor.line_content,
        text,
        resolved: false,
        stale: false,
        context_before: anchor.context_before,
        context_after: anchor.context_after,
        old_line_start: anchor.old_line_start,
        side: normal_side(&source.side),
        hunk_header: anchor.hunk_header,
        anchor_status: "original".to_string(),
        relocated_at_hash: diff_hash,
        in_reply_to: None,
        author: "You".to_string(),
        promoted_to: None,
        finding_ref: None,
        ai_action: None,
    }
}

pub const SUGGESTION_HEAD_MOVED: &str = "the PR head moved; refresh and promote again";

pub fn promote_finding(
    file: &str,
    finding: &Finding,
    replies: &[(String, String)],
    body: Option<String>,
    suggest: bool,
) -> Result<PromotedComment, PromoteError> {
    let at = finding.placed().ok_or(PromoteError::Detached)?;
    let line_start = at.line_start.ok_or(PromoteError::NoLine)?;
    let suggestion = if suggest {
        Some(suggestion_of(finding).ok_or(PromoteError::FixMoved)?)
    } else {
        None
    };
    let mut default = if finding.description.is_empty() {
        finding.title.clone()
    } else {
        format!("{}\n\n{}", finding.title, finding.description)
    };
    if let Some((_, block)) = &suggestion {
        default.push_str("\n\n");
        default.push_str(block);
    }
    let default = append_promote_replies(default, replies);
    let body = body.unwrap_or(default);
    Ok(PromotedComment {
        path: file.to_string(),
        hunk_index: at.hunk_index,
        line_start,
        line_end: suggestion.map(|(lines, _)| line_start + lines - 1),
        side: "RIGHT".to_string(),
        body,
    })
}

fn suggestion_of(finding: &Finding) -> Option<(usize, String)> {
    if finding.fix_anchor != FixAnchor::Matches {
        return None;
    }
    let existing = finding.existing_code.as_deref()?;
    let improved = finding.improved_code.as_deref()?;
    let lines = crate::code_fix::code_lines(existing).len();
    let code = improved
        .strip_suffix('\n')
        .map_or(improved, |code| code.strip_suffix('\r').unwrap_or(code));
    let longest = code.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    let fence = "`".repeat((longest + 1).max(3));
    let block = if improved.is_empty() {
        format!("{fence}suggestion\n{fence}")
    } else {
        format!("{fence}suggestion\n{code}\n{fence}")
    };
    Some((lines, block))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SuggestView<'a> {
    NotPr,
    Pr(Option<&'a str>),
}

pub fn suggestion_head(
    view: SuggestView<'_>,
    finding: &Finding,
    body: Option<&str>,
) -> Result<Option<String>, PromoteError> {
    let asked = finding.fix_anchor != FixAnchor::NoFix && body.is_none_or(carries_suggestion);
    if !asked {
        return Ok(None);
    }
    match (view, finding.fix_anchor, body) {
        (SuggestView::Pr(Some(head)), FixAnchor::Matches, _) if !head.is_empty() => {
            Ok(Some(head.to_string()))
        }
        (SuggestView::NotPr, _, Some(_)) => Err(PromoteError::SuggestionOutsidePr),
        (SuggestView::Pr(_), _, Some(_)) => Err(PromoteError::FixMoved),
        _ => Ok(None),
    }
}

pub fn carries_suggestion(body: &str) -> bool {
    body.lines().any(|line| {
        let rest = line.trim_start_matches(' ');
        let fenced = rest.trim_start_matches('`');
        line.len() - rest.len() <= 3
            && rest.len() - fenced.len() >= 3
            && fenced.split_whitespace().next() == Some("suggestion")
    })
}

fn build_promoted_body(root_text: &str, replies: &[(String, String)]) -> String {
    let mut out = root_text.trim().to_string();
    for (author, body) in replies {
        out.push_str("\n\n");
        let quoted: String = body
            .lines()
            .map(|line| format!("> {line}"))
            .collect::<Vec<_>>()
            .join("\n");
        out.push_str(&format!("> **{author}** replied:\n{quoted}"));
    }
    out
}

fn replies_of(source: &PrivateAnnotation, thread: &[PrivateAnnotation]) -> Vec<(String, String)> {
    thread
        .iter()
        .filter(|reply| reply.in_reply_to.as_deref() == Some(source.id.as_str()))
        .map(|reply| (reply.author.clone(), reply.text.clone()))
        .collect()
}

fn normal_side(side: &str) -> String {
    if side.is_empty() {
        "RIGHT".to_string()
    } else {
        side.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn annotation(id: &str) -> PrivateAnnotation {
        PrivateAnnotation {
            id: id.to_string(),
            timestamp: String::new(),
            file: "a.rs".to_string(),
            hunk_index: Some(0),
            line_start: Some(4),
            line_end: None,
            line_content: "line".to_string(),
            text: "text".to_string(),
            resolved: false,
            stale: false,
            context_before: Vec::new(),
            context_after: Vec::new(),
            old_line_start: None,
            side: "RIGHT".to_string(),
            hunk_header: String::new(),
            anchor_status: "original".to_string(),
            relocated_at_hash: String::new(),
            in_reply_to: None,
            author: "You".to_string(),
            promoted_to: None,
            finding_ref: None,
            ai_action: None,
        }
    }

    fn document_annotation() -> PrivateAnnotation {
        let mut annotation = annotation("q-1");
        annotation.hunk_index = None;
        annotation.line_start = Some(6);
        annotation.line_content = "delta".to_string();
        annotation.context_before =
            vec!["alpha".to_string(), "beta".to_string(), "gamma".to_string()];
        annotation
    }

    fn finding() -> Finding {
        serde_json::from_value(serde_json::json!({
            "id": "f-1",
            "severity": "info",
            "title": "Null deref",
            "description": "desc",
            "hunk_index": 1,
            "line_start": 4
        }))
        .unwrap()
    }

    #[test]
    fn promoted_body_quotes_each_reply_with_its_author() {
        let source = annotation("q-1");
        let mut reply = annotation("q-2");
        reply.in_reply_to = Some("q-1".to_string());
        reply.author = "AI".to_string();
        reply.text = "reply".to_string();
        let promoted = promote_to_github(&source, &[source.clone(), reply], None).unwrap();
        assert!(promoted.body().contains("> **AI** replied:\n> reply"));
    }

    #[test]
    fn promoting_a_document_anchor_to_github_is_refused() {
        let source = document_annotation();
        assert_eq!(
            promote_to_github(&source, std::slice::from_ref(&source), None).unwrap_err(),
            PromoteError::DocumentAnchor
        );
    }

    #[test]
    fn promoting_a_question_without_a_line_is_refused() {
        let mut source = annotation("q-1");
        source.line_start = None;
        assert_eq!(
            promote_to_github(&source, std::slice::from_ref(&source), None).unwrap_err(),
            PromoteError::NoLine
        );
    }

    #[test]
    fn promoting_a_finding_without_a_line_is_refused() {
        let mut finding = finding();
        finding.line_start = None;
        assert_eq!(
            promote_finding("a.rs", &finding, &[], None, false).unwrap_err(),
            PromoteError::NoLine
        );
    }

    #[test]
    fn promoting_to_a_note_keeps_the_document_anchor() {
        let source = document_annotation();
        let anchor = PromotionAnchor {
            line_content: source.line_content.clone(),
            context_before: source.context_before.clone(),
            context_after: source.context_after.clone(),
            old_line_start: source.old_line_start,
            hunk_header: source.hunk_header.clone(),
        };
        let note = promote_to_note(
            &source,
            std::slice::from_ref(&source),
            Some("Rename delta".to_string()),
            "README.md".to_string(),
            anchor,
            "hash".to_string(),
        );
        assert_eq!(note.hunk_index, None);
        assert_eq!(note.line_start, Some(6));
        assert_eq!(note.line_content, "delta");
        assert_eq!(note.context_before, vec!["alpha", "beta", "gamma"]);
        assert_eq!(note.text, "Rename delta");
        assert_eq!(note.side, "RIGHT");
        assert_eq!(note.anchor_status, "original");
        assert_eq!(note.relocated_at_hash, "hash");
    }

    #[test]
    fn promote_to_note_generates_an_n_id() {
        let source = annotation("q-1");
        let note = promote_to_note(
            &source,
            std::slice::from_ref(&source),
            None,
            "a.rs".to_string(),
            PromotionAnchor::default(),
            "hash".to_string(),
        );
        assert!(note.id.starts_with("n-"));
    }

    #[test]
    fn promote_finding_builds_a_comment_for_the_finding_line() {
        let promoted = promote_finding("a.rs", &finding(), &[], None, false).unwrap();
        assert_eq!(promoted.path(), "a.rs");
        assert_eq!(promoted.line_start(), 4);
        assert_eq!(promoted.hunk_index(), Some(1));
        assert_eq!(promoted.side(), "RIGHT");
        assert!(promoted.body().contains("Null deref"));
    }

    #[test]
    fn promote_posts_at_the_reattached_line_and_refuses_a_detached_finding() {
        let mut moved = finding();
        moved.place = crate::attach::Place::Moved {
            hunk_index: Some(2),
            line_start: 14,
            line_end: None,
        };
        let promoted = promote_finding("a.rs", &moved, &[], None, false).unwrap();
        assert_eq!(promoted.line_start(), 14);
        assert_eq!(promoted.hunk_index(), Some(2));

        let mut detached = finding();
        detached.place = crate::attach::Place::detached(crate::attach::DetachReason::LineGone);
        assert_eq!(
            promote_finding("a.rs", &detached, &[], None, false).unwrap_err(),
            PromoteError::Detached
        );
    }

    #[test]
    fn promote_finding_appends_its_replies() {
        let replies = vec![("AI".to_string(), "reply".to_string())];
        let promoted = promote_finding("a.rs", &finding(), &replies, None, false).unwrap();
        assert!(promoted.body().contains("> **AI** replied:\n> reply"));
    }

    fn fixed(existing: &str, improved: &str) -> Finding {
        let mut finding = finding();
        finding.existing_code = Some(existing.to_string());
        finding.improved_code = Some(improved.to_string());
        finding.fix_anchor = crate::review::FixAnchor::Matches;
        finding
    }

    #[test]
    fn promote_with_suggest_appends_a_suggestion_block_and_spans_the_lines() {
        let finding = fixed(
            "let a = 1;\nlet b = 2;\nlet c = 3;\n",
            "let abc = (1, 2, 3);\n",
        );
        let replies = vec![("AI".to_string(), "agreed".to_string())];
        let promoted = promote_finding("a.rs", &finding, &replies, None, true).unwrap();
        assert_eq!(promoted.line_start(), 4);
        assert_eq!(promoted.line_end(), Some(6));
        assert_eq!(
            promoted.body(),
            "Null deref\n\ndesc\n\n```suggestion\nlet abc = (1, 2, 3);\n```\n\n> **AI** replied:\n> agreed"
        );
    }

    #[test]
    fn suggest_spans_from_the_reattached_line() {
        let mut finding = fixed("a\nb", "c");
        finding.place = crate::attach::Place::Moved {
            hunk_index: Some(2),
            line_start: 14,
            line_end: None,
        };
        let promoted = promote_finding("a.rs", &finding, &[], None, true).unwrap();
        assert_eq!((promoted.line_start(), promoted.line_end()), (14, Some(15)));
    }

    #[test]
    fn suggestion_fence_outgrows_backticks_in_the_code() {
        let finding = fixed("x", "let s = \"```\";\n````\n`a`");
        let promoted = promote_finding("a.rs", &finding, &[], None, true).unwrap();
        assert!(
            promoted
                .body()
                .ends_with("\n\n`````suggestion\nlet s = \"```\";\n````\n`a`\n`````"),
            "{}",
            promoted.body()
        );
    }

    #[test]
    fn an_empty_replacement_suggests_deleting_the_lines() {
        let finding = fixed("a\nb", "");
        let promoted = promote_finding("a.rs", &finding, &[], None, true).unwrap();
        assert!(promoted.body().ends_with("\n\n```suggestion\n```"));
        assert_eq!(promoted.line_end(), Some(5));
        let blank = promote_finding("a.rs", &fixed("a\nb", "\n"), &[], None, true).unwrap();
        assert!(blank.body().ends_with("\n\n```suggestion\n\n```"));
    }

    #[test]
    fn promote_without_suggest_is_unchanged() {
        let plain = promote_finding("a.rs", &finding(), &[], None, false).unwrap();
        let with_fix = promote_finding("a.rs", &fixed("a\nb", "c"), &[], None, false).unwrap();
        assert_eq!(plain, with_fix);
        assert_eq!(with_fix.body(), "Null deref\n\ndesc");
        assert_eq!(with_fix.line_end(), None);
    }

    #[test]
    fn an_edited_body_is_posted_as_written_over_the_fix_lines() {
        let promoted = promote_finding(
            "a.rs",
            &fixed("a\nb", "c"),
            &[],
            Some("kept my words".to_string()),
            true,
        )
        .unwrap();
        assert_eq!(promoted.body(), "kept my words");
        assert_eq!(promoted.line_end(), Some(5));
    }

    #[test]
    fn suggest_is_refused_unless_the_fix_matches() {
        for anchor in [
            crate::review::FixAnchor::NoFix,
            crate::review::FixAnchor::Unchecked,
            crate::review::FixAnchor::Mismatch,
        ] {
            let mut finding = fixed("a", "b");
            finding.fix_anchor = anchor;
            assert_eq!(
                promote_finding("a.rs", &finding, &[], None, true).unwrap_err(),
                PromoteError::FixMoved,
                "{anchor:?}"
            );
        }
        let mut detached = fixed("a", "b");
        detached.place = crate::attach::Place::detached(crate::attach::DetachReason::LineGone);
        assert_eq!(
            promote_finding("a.rs", &detached, &[], None, true).unwrap_err(),
            PromoteError::Detached
        );
    }

    #[test]
    fn a_suggestion_is_pinned_only_in_a_pr_view_at_a_known_head() {
        let matches = fixed("a", "b");
        let block = Some("```suggestion\nb\n```");
        let at = |view, finding: &Finding, body| suggestion_head(view, finding, body);
        let pinned = SuggestView::Pr(Some("h1"));
        assert_eq!(at(pinned, &matches, None), Ok(Some("h1".to_string())));
        assert_eq!(at(pinned, &matches, block), Ok(Some("h1".to_string())));
        assert_eq!(at(pinned, &matches, Some("prose only")), Ok(None));
        assert_eq!(at(SuggestView::NotPr, &matches, None), Ok(None));
        assert_eq!(
            at(SuggestView::NotPr, &matches, block),
            Err(PromoteError::SuggestionOutsidePr)
        );
        assert_eq!(at(SuggestView::Pr(None), &matches, None), Ok(None));
        assert_eq!(
            at(SuggestView::Pr(None), &matches, block),
            Err(PromoteError::FixMoved)
        );
        let mut mismatch = matches.clone();
        mismatch.fix_anchor = crate::review::FixAnchor::Mismatch;
        assert_eq!(at(pinned, &mismatch, None), Ok(None));
        assert_eq!(at(pinned, &mismatch, block), Err(PromoteError::FixMoved));
        assert_eq!(at(pinned, &finding(), block), Ok(None));
        assert_eq!(at(SuggestView::NotPr, &finding(), block), Ok(None));
    }

    #[test]
    fn a_body_carries_a_suggestion_only_with_a_suggestion_fence() {
        assert!(carries_suggestion("Fix\n\n```suggestion\nx\n```"));
        assert!(carries_suggestion("  ````suggestion\nx\n````"));
        assert!(!carries_suggestion("```rust\nx\n```"));
        assert!(!carries_suggestion("use a suggestion block"));
        assert!(!carries_suggestion("    ```suggestion"));
    }
}
