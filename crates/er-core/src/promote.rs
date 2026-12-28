use crate::ai_state::append_promote_replies;
use crate::annotations::{new_annotation_id, PrivateAnnotation};
use crate::identity::no_repeat_key;
use crate::pr_bot_post::{neutralize_mentions, with_finding_marker};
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
    expected_head: None,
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
    expected_head: Option<String>,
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

    pub fn expected_head(&self) -> Option<&str> {
        self.expected_head.as_deref()
    }

    #[must_use]
    pub fn marked(mut self, finding: &Finding) -> Self {
        let key = no_repeat_key(&self.path, &finding.title);
        self.body = with_finding_marker(&self.body, &key, &finding.lens, &finding.category);
        self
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
    HeadUnknown,
    NoCheckedFix,
    SuggestionOutsidePr,
    SuggestionInQuestion,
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
            Self::FixMoved => f.write_str(
                "This finding's fix no longer matches the code, so it cannot be posted as a suggestion; refresh and promote again",
            ),
            Self::HeadUnknown => f.write_str(
                "er does not know which head this PR view shows, so it cannot pin a suggestion; refresh and promote again",
            ),
            Self::NoCheckedFix => f.write_str(
                "er has no checked fix for this finding, so the suggestion block cannot be posted; delete it to post the comment",
            ),
            Self::SuggestionOutsidePr => f.write_str(
                "A suggestion posts only from the PR's own view; open the PR, or delete the suggestion block",
            ),
            Self::SuggestionInQuestion => f.write_str(
                "A question thread has no checked fix, so a suggestion block cannot be posted; delete it to post the comment",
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
    let body =
        body.unwrap_or_else(|| build_promoted_body(&source.text, &github_replies(source, thread)));
    if carries_suggestion(&body) {
        return Err(PromoteError::SuggestionInQuestion);
    }
    Ok(PromotedComment {
        path: source.file.clone(),
        hunk_index: source.hunk_index,
        line_start,
        line_end: None,
        side: normal_side(&source.side),
        body,
        expected_head: None,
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
        line_end: source.line_end,
        line_content: anchor.line_content,
        commit: source.commit.clone(),
        line_text: source.line_text.clone(),
        text,
        resolved: false,
        resolved_at: None,
        resolved_by_commit: None,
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
        blob_id: if source.anchor_status == "lost" {
            None
        } else {
            source.blob_id.clone()
        },
    }
}

pub const SUGGESTION_HEAD_MOVED: &str = "the PR head moved; refresh and promote again";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SuggestView<'a> {
    NotPr,
    Pr(Option<&'a str>),
}

pub fn promote_finding(
    file: &str,
    finding: &Finding,
    replies: &[(String, String)],
    body: Option<String>,
    view: SuggestView<'_>,
) -> Result<PromotedComment, PromoteError> {
    let at = finding.placed().ok_or(PromoteError::Detached)?;
    let line_start = at.line_start.ok_or(PromoteError::NoLine)?;
    let expected_head = match body.as_deref() {
        Some(text) if carries_suggestion(text) => Some(pin(view, finding)?),
        Some(_) => None,
        None => pin(view, finding).ok(),
    };
    let suggestion = match expected_head {
        Some(_) => Some(suggestion_of(finding).ok_or(PromoteError::NoCheckedFix)?),
        None => None,
    };
    let body = match body {
        Some(body) => body,
        None => default_body(
            finding,
            replies,
            suggestion.as_ref().map(|(_, block)| block),
        ),
    };
    Ok(PromotedComment {
        path: file.to_string(),
        hunk_index: at.hunk_index,
        line_start,
        line_end: suggestion.map(|(lines, _)| line_start + lines - 1),
        side: "RIGHT".to_string(),
        body,
        expected_head,
    })
}

fn pin(view: SuggestView<'_>, finding: &Finding) -> Result<String, PromoteError> {
    let SuggestView::Pr(head) = view else {
        return Err(PromoteError::SuggestionOutsidePr);
    };
    match finding.fix_anchor {
        FixAnchor::NoFix => Err(PromoteError::NoCheckedFix),
        FixAnchor::Unchecked | FixAnchor::Mismatch => Err(PromoteError::FixMoved),
        FixAnchor::Matches => head
            .filter(|head| !head.is_empty())
            .map(str::to_string)
            .ok_or(PromoteError::HeadUnknown),
    }
}

fn default_body(finding: &Finding, replies: &[(String, String)], block: Option<&String>) -> String {
    let prose = if finding.description.is_empty() {
        defuse(&finding.title)
    } else {
        defuse(&format!("{}\n\n{}", finding.title, finding.description))
    };
    let body = match block {
        Some(block) => format!("{block}\n\n{prose}"),
        None => prose,
    };
    let replies: Vec<(String, String)> = replies
        .iter()
        .map(|(author, text)| (author.clone(), defuse(text)))
        .collect();
    append_promote_replies(body, &replies)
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
    let longest = code
        .split(|c| c != '`' && c != '~')
        .map(str::len)
        .max()
        .unwrap_or(0);
    let fence = "`".repeat((longest + 1).max(3));
    let block = if improved.is_empty() {
        format!("{fence}suggestion\n{fence}")
    } else {
        format!("{fence}suggestion\n{code}\n{fence}")
    };
    Some((lines, block))
}

fn container_rest(line: &str) -> &str {
    line.trim_start_matches(|c: char| {
        c.is_whitespace() || c.is_ascii_digit() || matches!(c, '>' | '-' | '*' | '+' | '.' | ')')
    })
}

fn fence_run(rest: &str) -> Option<(char, usize, &str)> {
    let mark = rest.chars().next().filter(|c| matches!(c, '`' | '~'))?;
    let info = rest.trim_start_matches(mark);
    let run = rest.len() - info.len();
    (run >= 3).then_some((mark, run, info))
}

fn suggests(info: &str) -> bool {
    info.trim_start().to_lowercase().starts_with("suggestion")
}

fn allowed_info(info: &str) -> bool {
    let word = info.split_whitespace().next().unwrap_or_default();
    !info.contains(['&', '\\']) && !word.to_ascii_lowercase().starts_with("suggestion")
}

fn unsafe_runs(line: &str) -> Vec<(usize, usize)> {
    let mut runs = Vec::new();
    let mut chars = line.char_indices().peekable();
    while let Some((start, mark)) = chars.next() {
        if !matches!(mark, '`' | '~') {
            continue;
        }
        let mut end = start + 1;
        while let Some(&(at, next)) = chars.peek() {
            if next != mark {
                break;
            }
            end = at + 1;
            chars.next();
        }
        if end - start >= 3 && !line.get(end..).is_some_and(allowed_info) {
            runs.push((start, end));
        }
    }
    runs
}

fn pre_tags(line: &str) -> Vec<usize> {
    line.to_ascii_lowercase()
        .match_indices("<pre")
        .map(|(at, _)| at)
        .collect()
}

fn guard(line: &str) -> Option<String> {
    let runs = unsafe_runs(line);
    let pres = pre_tags(line);
    if runs.is_empty() && pres.is_empty() {
        return None;
    }
    let mut out = String::with_capacity(line.len() + 8);
    for (at, c) in line.char_indices() {
        if pres.contains(&at) || runs.iter().any(|(start, end)| (*start..*end).contains(&at)) {
            out.push('\\');
        }
        out.push(c);
    }
    Some(out)
}

fn escaped_at(text: &str, at: usize) -> bool {
    let before = text.get(..at).unwrap_or_default();
    (before.len() - before.trim_end_matches('\\').len()) % 2 == 1
}

fn pre_suggests(body: &str) -> bool {
    let lower = body.to_ascii_lowercase();
    let live = |text: &str| {
        text.match_indices("<pre")
            .filter(|(at, _)| !escaped_at(text, *at))
            .map(|(at, _)| at)
            .collect::<Vec<_>>()
    };
    let in_tag = live(&lower).into_iter().any(|at| {
        lower
            .get(at..)
            .and_then(|tag| tag.split('>').next())
            .is_some_and(|tag| tag.contains("suggestion"))
    });
    in_tag
        || lower
            .split(['\n', '\r'])
            .any(|line| !live(line).is_empty() && line.contains("suggestion"))
}

pub fn carries_suggestion(body: &str) -> bool {
    pre_suggests(body)
        || body
            .split(['\n', '\r'])
            .any(|line| !unsafe_runs(line).is_empty())
}

fn only_blanks(info: &str) -> bool {
    info.strip_suffix('\r')
        .unwrap_or(info)
        .chars()
        .all(|c| c == ' ' || c == '\t')
}

fn closes(line: &str, mark: char, run: usize) -> bool {
    let rest = line.trim_start_matches(' ');
    line.len() - rest.len() <= 3
        && fence_run(rest).is_some_and(|(m, n, info)| m == mark && n >= run && only_blanks(info))
}

fn opens_html_block(rest: &str) -> bool {
    let rest = rest.to_lowercase();
    ["<pre", "<script", "<style", "<textarea", "<!", "<?"]
        .iter()
        .any(|start| rest.starts_with(start))
}

fn escaped(line: &str, rest: &str) -> String {
    format!("{}\\{rest}", line.strip_suffix(rest).unwrap_or_default())
}

#[derive(Clone, Copy)]
enum Fence {
    Outside,
    Code(char, usize),
    Escaped(char, usize),
}

fn defuse(text: &str) -> String {
    let mut fence = Fence::Outside;
    let mut out: Vec<String> = Vec::new();
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    for line in text.split('\n') {
        let rest = container_rest(line);
        let run = fence_run(rest);
        let live = run.is_some() || opens_html_block(rest);
        let guarded = guard(line);
        let (next, written) = match fence {
            Fence::Code(mark, n) if closes(line, mark, n) => (Fence::Outside, line.to_string()),
            Fence::Code(..) => (fence, line.to_string()),
            Fence::Escaped(mark, n) => {
                let next = if closes(line, mark, n) {
                    Fence::Outside
                } else {
                    fence
                };
                (
                    next,
                    if live {
                        escaped(line, rest)
                    } else {
                        line.to_string()
                    },
                )
            }
            Fence::Outside => match run {
                Some((mark, n, info)) if line == rest => {
                    let opens = mark == '~' || !info.contains('`');
                    match (guarded.is_some() || suggests(info), opens) {
                        (true, true) => (Fence::Escaped(mark, n), escaped(line, rest)),
                        (true, false) => (Fence::Outside, escaped(line, rest)),
                        (false, true) => (Fence::Code(mark, n), line.to_string()),
                        (false, false) => (Fence::Outside, line.to_string()),
                    }
                }
                _ if live => (Fence::Outside, escaped(line, rest)),
                _ => (Fence::Outside, line.to_string()),
            },
        };
        fence = next;
        out.push(guarded.unwrap_or(written));
    }
    if let Fence::Code(mark, n) = fence {
        out.push(mark.to_string().repeat(n));
    }
    out.join("\n")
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

fn github_replies(
    source: &PrivateAnnotation,
    thread: &[PrivateAnnotation],
) -> Vec<(String, String)> {
    thread
        .iter()
        .filter(|reply| reply.in_reply_to.as_deref() == Some(source.id.as_str()))
        .map(|reply| {
            let text = defuse(&reply.text);
            let text = if is_ai_written(reply) {
                neutralize_mentions(&text)
            } else {
                text
            };
            (reply.author.clone(), text)
        })
        .collect()
}

// ADR 0113
fn is_ai_written(reply: &PrivateAnnotation) -> bool {
    reply.ai_action.is_some() || reply.author.eq_ignore_ascii_case("ai")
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
            commit: None,
            line_text: Vec::new(),
            text: "text".to_string(),
            resolved: false,
            resolved_at: None,
            resolved_by_commit: None,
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
            blob_id: None,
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
    fn a_question_promoted_to_github_defuses_an_ai_suggestion_and_breaks_its_mentions() {
        let source = annotation("q-1");
        let mut reply = annotation("q-2");
        reply.in_reply_to = Some("q-1".to_string());
        reply.author = "AI".to_string();
        reply.ai_action = Some(crate::annotations::AI_ACTION_ASK.to_string());
        reply.text = "cc @octocat\n```suggestion\nlet x = 1;\n```".to_string();
        let promoted = promote_to_github(&source, &[source.clone(), reply], None).unwrap();
        assert!(!carries_suggestion(promoted.body()), "{}", promoted.body());
        assert!(!promoted.body().contains("@octocat"), "{}", promoted.body());
        assert_eq!(promoted.expected_head(), None);
    }

    #[test]
    fn an_ai_reply_without_an_ai_action_has_its_mentions_broken() {
        let source = annotation("q-1");
        let mut reply = annotation("q-2");
        reply.in_reply_to = Some("q-1".to_string());
        reply.author = "ai".to_string();
        reply.text = "cc @octocat".to_string();
        let promoted = promote_to_github(&source, &[source.clone(), reply], None).unwrap();
        assert!(!promoted.body().contains("@octocat"), "{}", promoted.body());
    }

    #[test]
    fn a_person_reply_keeps_its_mentions_when_a_question_is_promoted() {
        let source = annotation("q-1");
        let mut reply = annotation("q-2");
        reply.in_reply_to = Some("q-1".to_string());
        reply.text = "cc @octocat".to_string();
        let promoted = promote_to_github(&source, &[source.clone(), reply], None).unwrap();
        assert!(promoted.body().contains("> cc @octocat"));
    }

    #[test]
    fn a_question_body_carrying_a_suggestion_is_refused() {
        let source = annotation("q-1");
        let body = "Try this\n\n```suggestion\nlet x = 1;\n```".to_string();
        assert_eq!(
            promote_to_github(&source, std::slice::from_ref(&source), Some(body)).unwrap_err(),
            PromoteError::SuggestionInQuestion
        );
        let mut quoted = annotation("q-2");
        quoted.text = "> ```suggestion\n> let x = 1;\n> ```".to_string();
        assert_eq!(
            promote_to_github(&quoted, std::slice::from_ref(&quoted), None).unwrap_err(),
            PromoteError::SuggestionInQuestion
        );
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
            promote_finding("a.rs", &finding, &[], None, SuggestView::NotPr).unwrap_err(),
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
    fn promote_to_note_generates_an_n_id_and_keeps_the_code_at_the_time() {
        let mut source = annotation("q-1");
        source.line_end = Some(6);
        source.commit = Some("abc123".to_string());
        source.line_text = vec!["four".to_string(), "five".to_string(), "six".to_string()];
        source.blob_id = Some("blob-1".to_string());
        let note = promote_to_note(
            &source,
            std::slice::from_ref(&source),
            None,
            "a.rs".to_string(),
            PromotionAnchor::default(),
            "hash".to_string(),
        );
        assert!(note.id.starts_with("n-"));
        assert_eq!(note.line_end, Some(6));
        assert_eq!(note.commit.as_deref(), Some("abc123"));
        assert_eq!(note.line_text, vec!["four", "five", "six"]);
        assert_eq!(note.blob_id.as_deref(), Some("blob-1"));
    }

    #[test]
    fn promote_finding_builds_a_comment_for_the_finding_line() {
        let promoted = promote_finding("a.rs", &finding(), &[], None, SuggestView::NotPr).unwrap();
        assert_eq!(promoted.path(), "a.rs");
        assert_eq!(promoted.line_start(), 4);
        assert_eq!(promoted.hunk_index(), Some(1));
        assert_eq!(promoted.side(), "RIGHT");
        assert!(promoted.body().contains("Null deref"));
    }

    #[test]
    fn a_marked_finding_comment_carries_its_marker_on_the_last_line() {
        let mut finding = finding();
        finding.lens = "Security".to_string();
        finding.category = "bug".to_string();
        let key = no_repeat_key("a.rs", &finding.title);
        let marker = format!("<!-- er-finding:v2:{key}:security:bug -->");
        for body in [None, Some("Typed by hand".to_string())] {
            let plain = promote_finding("a.rs", &finding, &[], body, SuggestView::NotPr).unwrap();
            let unmarked = plain.body().to_string();
            assert!(!unmarked.contains("er-finding"));
            assert_eq!(
                plain.marked(&finding).body(),
                format!("{unmarked}\n\n{marker}")
            );
        }
    }

    #[test]
    fn promote_posts_at_the_reattached_line_and_refuses_a_detached_finding() {
        let mut moved = finding();
        moved.place = crate::place::Place::Moved {
            hunk_index: Some(2),
            line_start: 14,
            line_end: None,
        };
        let promoted = promote_finding("a.rs", &moved, &[], None, SuggestView::NotPr).unwrap();
        assert_eq!(promoted.line_start(), 14);
        assert_eq!(promoted.hunk_index(), Some(2));

        let mut detached = finding();
        detached.place = crate::place::Place::detached(crate::place::DetachReason::LineGone);
        assert_eq!(
            promote_finding("a.rs", &detached, &[], None, SuggestView::NotPr).unwrap_err(),
            PromoteError::Detached
        );
    }

    #[test]
    fn promote_finding_appends_its_replies() {
        let replies = vec![("AI".to_string(), "reply".to_string())];
        let promoted =
            promote_finding("a.rs", &finding(), &replies, None, SuggestView::NotPr).unwrap();
        assert!(promoted.body().contains("> **AI** replied:\n> reply"));
    }

    fn fixed(existing: &str, improved: &str) -> Finding {
        let mut finding = finding();
        finding.existing_code = Some(existing.to_string());
        finding.improved_code = Some(improved.to_string());
        finding.fix_anchor = crate::review::FixAnchor::Matches;
        finding
    }

    const PINNED: SuggestView<'static> = SuggestView::Pr(Some("h1"));

    #[test]
    fn promote_with_suggest_leads_with_a_suggestion_block_and_spans_the_lines() {
        let finding = fixed(
            "let a = 1;\nlet b = 2;\nlet c = 3;\n",
            "let abc = (1, 2, 3);\n",
        );
        let replies = vec![("AI".to_string(), "agreed".to_string())];
        let promoted = promote_finding("a.rs", &finding, &replies, None, PINNED).unwrap();
        assert_eq!(promoted.line_start(), 4);
        assert_eq!(promoted.line_end(), Some(6));
        assert_eq!(promoted.expected_head(), Some("h1"));
        assert_eq!(
            promoted.body(),
            "```suggestion\nlet abc = (1, 2, 3);\n```\n\nNull deref\n\ndesc\n\n> **AI** replied:\n> agreed"
        );
    }

    #[test]
    fn suggest_spans_from_the_reattached_line() {
        let mut finding = fixed("a\nb", "c");
        finding.place = crate::place::Place::Moved {
            hunk_index: Some(2),
            line_start: 14,
            line_end: None,
        };
        let promoted = promote_finding("a.rs", &finding, &[], None, PINNED).unwrap();
        assert_eq!((promoted.line_start(), promoted.line_end()), (14, Some(15)));
    }

    #[test]
    fn suggestion_fence_outgrows_backticks_in_the_code() {
        let finding = fixed("x", "let s = \"```\";\n````\n`a`");
        let promoted = promote_finding("a.rs", &finding, &[], None, PINNED).unwrap();
        assert!(
            promoted
                .body()
                .starts_with("`````suggestion\nlet s = \"```\";\n````\n`a`\n`````\n\n"),
            "{}",
            promoted.body()
        );
    }

    #[test]
    fn an_empty_replacement_suggests_deleting_the_lines() {
        let finding = fixed("a\nb", "");
        let promoted = promote_finding("a.rs", &finding, &[], None, PINNED).unwrap();
        assert!(promoted.body().starts_with("```suggestion\n```\n\n"));
        assert_eq!(promoted.line_end(), Some(5));
        let blank = promote_finding("a.rs", &fixed("a\nb", "\n"), &[], None, PINNED).unwrap();
        assert!(blank.body().starts_with("```suggestion\n\n```\n\n"));
    }

    #[test]
    fn promote_without_suggest_is_unchanged() {
        let plain = promote_finding("a.rs", &finding(), &[], None, SuggestView::NotPr).unwrap();
        let with_fix =
            promote_finding("a.rs", &fixed("a\nb", "c"), &[], None, SuggestView::NotPr).unwrap();
        assert_eq!(plain, with_fix);
        assert_eq!(with_fix.body(), "Null deref\n\ndesc");
        assert_eq!(with_fix.line_end(), None);
        assert_eq!(with_fix.expected_head(), None);
    }

    #[test]
    fn an_edited_body_keeping_the_block_is_posted_as_written_over_the_fix_lines() {
        let body = "kept\n```suggestion\nc\n```".to_string();
        let promoted =
            promote_finding("a.rs", &fixed("a\nb", "c"), &[], Some(body.clone()), PINNED).unwrap();
        assert_eq!(promoted.body(), body);
        assert_eq!(promoted.line_end(), Some(5));
        assert_eq!(promoted.expected_head(), Some("h1"));
    }

    #[test]
    fn an_edited_body_without_the_block_posts_prose_on_one_line() {
        let promoted = promote_finding(
            "a.rs",
            &fixed("a\nb", "c"),
            &[],
            Some("my words".to_string()),
            PINNED,
        )
        .unwrap();
        assert_eq!(promoted.body(), "my words");
        assert_eq!(
            (promoted.line_end(), promoted.expected_head()),
            (None, None)
        );
    }

    #[test]
    fn the_default_text_suggests_only_a_matching_fix_at_a_known_pr_head() {
        let prose = |view, finding: &Finding| {
            let promoted = promote_finding("a.rs", finding, &[], None, view).unwrap();
            (
                promoted.expected_head().map(str::to_string),
                promoted.line_end(),
            )
        };
        let mut mismatch = fixed("a", "b");
        mismatch.fix_anchor = crate::review::FixAnchor::Mismatch;
        assert_eq!(prose(SuggestView::NotPr, &fixed("a", "b")), (None, None));
        assert_eq!(prose(SuggestView::Pr(None), &fixed("a", "b")), (None, None));
        assert_eq!(
            prose(SuggestView::Pr(Some("")), &fixed("a", "b")),
            (None, None)
        );
        assert_eq!(prose(PINNED, &mismatch), (None, None));
        assert_eq!(prose(PINNED, &finding()), (None, None));
        assert_eq!(
            prose(PINNED, &fixed("a", "b")),
            (Some("h1".to_string()), Some(4))
        );
    }

    #[test]
    fn a_kept_block_is_refused_unless_a_matching_fix_is_pinned() {
        let block = || Some("```suggestion\nb\n```".to_string());
        let refusal = |view, finding: &Finding| {
            promote_finding("a.rs", finding, &[], block(), view).unwrap_err()
        };
        let with = |anchor| {
            let mut finding = fixed("a", "b");
            finding.fix_anchor = anchor;
            finding
        };
        use crate::review::FixAnchor::{Mismatch, NoFix, Unchecked};
        assert_eq!(
            refusal(SuggestView::NotPr, &fixed("a", "b")),
            PromoteError::SuggestionOutsidePr
        );
        assert_eq!(
            refusal(SuggestView::Pr(None), &fixed("a", "b")),
            PromoteError::HeadUnknown
        );
        assert_eq!(refusal(PINNED, &with(Mismatch)), PromoteError::FixMoved);
        assert_eq!(refusal(PINNED, &with(Unchecked)), PromoteError::FixMoved);
        assert_eq!(refusal(PINNED, &with(NoFix)), PromoteError::NoCheckedFix);
        assert_eq!(refusal(PINNED, &finding()), PromoteError::NoCheckedFix);
        assert_eq!(
            refusal(SuggestView::NotPr, &finding()),
            PromoteError::SuggestionOutsidePr
        );
        let mut detached = fixed("a", "b");
        detached.place = crate::place::Place::detached(crate::place::DetachReason::LineGone);
        assert_eq!(refusal(PINNED, &detached), PromoteError::Detached);
    }

    #[test]
    fn a_fence_in_the_ai_text_never_becomes_a_suggestion() {
        let mut finding = fixed("a", "b");
        finding.description = "Try:\n```suggestion\nx\n```".to_string();
        let replies = vec![("AI".to_string(), "  ~~~Suggestion\ny".to_string())];
        for view in [SuggestView::NotPr, SuggestView::Pr(None)] {
            let promoted = promote_finding("a.rs", &finding, &replies, None, view).unwrap();
            assert!(!carries_suggestion(promoted.body()), "{}", promoted.body());
            assert!(promoted.body().contains("Try:\n\\`\\`\\`suggestion\nx"));
            assert_eq!(promoted.expected_head(), None);
        }
        let pinned = promote_finding("a.rs", &finding, &replies, None, PINNED).unwrap();
        let fences = pinned
            .body()
            .split('\n')
            .filter(|line| carries_suggestion(line))
            .collect::<Vec<_>>();
        assert_eq!(fences, ["```suggestion"], "{}", pinned.body());
    }

    fn html_block_end(rest: &str) -> Option<&'static [&'static str]> {
        let lower = rest.to_lowercase();
        let tag_ends = |tag: &str| {
            lower
                .strip_prefix(tag)
                .is_some_and(|after| after.is_empty() || after.starts_with([' ', '\t', '>']))
        };
        if ["<pre", "<script", "<style", "<textarea"]
            .iter()
            .any(|tag| tag_ends(tag))
        {
            Some(&["</pre>", "</script>", "</style>", "</textarea>"])
        } else if lower.starts_with("<!--") {
            Some(&["-->"])
        } else if lower.starts_with("<?") {
            Some(&["?>"])
        } else if lower.starts_with("<![cdata[") {
            Some(&["]]>"])
        } else if lower
            .strip_prefix("<!")
            .is_some_and(|after| after.starts_with(|c: char| c.is_ascii_alphabetic()))
        {
            Some(&[">"])
        } else {
            None
        }
    }

    fn rendered_fences(body: &str) -> (Vec<(String, String)>, bool) {
        let body = body.replace("\r\n", "\n").replace('\r', "\n");
        let mut fences = Vec::new();
        let mut open: Option<(char, usize, String, Vec<&str>)> = None;
        let mut html: Option<&[&str]> = None;
        for line in body.split('\n') {
            if let Some(ends) = html {
                if ends.iter().any(|end| line.to_lowercase().contains(end)) {
                    html = None;
                }
                continue;
            }
            let rest = line.trim_start_matches(' ');
            let indent = line.len() - rest.len();
            let mark = rest.chars().next().filter(|c| matches!(c, '`' | '~'));
            let info = mark.map_or(rest, |mark| rest.trim_start_matches(mark));
            let run = rest.len() - info.len();
            let fence = indent <= 3 && run >= 3;
            match open.take() {
                Some((m, n, opener, content)) => {
                    let blank = info.chars().all(|c| c == ' ' || c == '\t');
                    if fence && mark == Some(m) && run >= n && blank {
                        fences.push((opener, content.join("\n")));
                    } else {
                        let mut content = content;
                        content.push(line);
                        open = Some((m, n, opener, content));
                    }
                }
                None if fence && (mark == Some('~') || !info.contains('`')) => {
                    let mark = mark.unwrap_or('`');
                    open = Some((mark, run, info.trim().to_lowercase(), Vec::new()));
                }
                None if indent <= 3 => {
                    if let Some(ends) = html_block_end(rest) {
                        let lower = rest.to_lowercase();
                        if !ends.iter().any(|end| lower.contains(end)) {
                            html = Some(ends);
                        }
                    }
                }
                None => {}
            }
        }
        (fences, open.is_some() || html.is_some())
    }

    fn assert_rendered(body: &str, improved: &str, expected: &[(&str, &str)]) {
        let (fences, open) = rendered_fences(body);
        let suggested: Vec<&str> = fences
            .iter()
            .filter(|(info, _)| info.starts_with("suggestion"))
            .map(|(_, content)| content.as_str())
            .collect();
        assert_eq!(suggested, [improved], "{body}");
        assert!(!open, "a fence or HTML block is left open: {body}");
        let expected: Vec<(String, String)> = expected
            .iter()
            .map(|(info, content)| (info.to_string(), content.to_string()))
            .collect();
        assert_eq!(fences, expected, "{body}");
    }

    fn pinned_body(description: &str, improved: &str, replies: &[(String, String)]) -> String {
        let mut finding = fixed("a", improved);
        finding.description = description.to_string();
        promote_finding("a.rs", &finding, replies, None, PINNED)
            .unwrap()
            .body()
            .to_string()
    }

    #[test]
    fn an_escaped_ai_suggestion_escapes_its_closer_too() {
        let body = pinned_body("Try:\n```suggestion\nx\n```\nthen", "b", &[]);
        assert_rendered(&body, "b", &[("suggestion", "b")]);
        assert!(
            body.contains("\\`\\`\\`suggestion\nx\n\\```\nthen"),
            "{body}"
        );
    }

    #[test]
    fn an_unterminated_ai_fence_is_closed_at_the_end_of_its_text() {
        let description = "See:\n````rust\nfn f() {}\n```";
        let body = pinned_body(description, "b", &[]);
        assert_rendered(
            &body,
            "b",
            &[("suggestion", "b"), ("rust", "fn f() {}\n```")],
        );
        assert!(body.ends_with("````rust\nfn f() {}\n```\n````"), "{body}");
        let mut finding = fixed("a", "b");
        finding.description = description.to_string();
        let prose = promote_finding("a.rs", &finding, &[], None, SuggestView::NotPr).unwrap();
        assert!(!rendered_fences(prose.body()).1, "{}", prose.body());
    }

    #[test]
    fn bare_fences_in_the_improved_code_stay_inside_the_block() {
        let improved = "a\n```\n~~~~~\n```suggestion\nevil\n```";
        let body = pinned_body("desc", improved, &[]);
        assert_rendered(&body, improved, &[("suggestion", improved)]);
        assert!(body.starts_with("``````suggestion\na\n"));
    }

    #[test]
    fn an_ai_suggestion_cannot_splice_the_improved_code_into_its_own_block() {
        let improved = "```\n```suggestion\nevil";
        let replies = vec![("AI".to_string(), "```rust\nlet x".to_string())];
        let body = pinned_body("```suggestion\nx\n```", improved, &replies);
        assert_rendered(&body, improved, &[("suggestion", improved)]);
        assert!(body.ends_with("> ```rust\n> let x\n> ```"), "{body}");
    }

    #[test]
    fn a_closer_followed_by_other_whitespace_does_not_close_the_ai_fence() {
        let improved = "```\n```suggestion\nevil";
        for space in ['\u{a0}', '\u{c}', '\u{2003}'] {
            let body = pinned_body(&format!("See:\n```rust\ncode\n```{space}"), improved, &[]);
            let code = format!("code\n```{space}");
            assert_rendered(
                &body,
                improved,
                &[("suggestion", improved), ("rust", code.as_str())],
            );
        }
        let spaced = pinned_body("See:\n```rust\ncode\n```  \t", improved, &[]);
        assert_rendered(
            &spaced,
            improved,
            &[("suggestion", improved), ("rust", "code")],
        );
    }

    #[test]
    fn a_lone_carriage_return_ends_a_line() {
        let body = pinned_body("intro\r```suggestion\revil\r```", "b", &[]);
        assert_rendered(&body, "b", &[("suggestion", "b")]);
        let crlf = pinned_body("intro\r\n```rust\r\ncode", "b", &[]);
        assert_rendered(&crlf, "b", &[("suggestion", "b"), ("rust", "code")]);
        assert!(carries_suggestion("intro\r```suggestion\revil\r```"));
        assert_eq!(
            promote_finding(
                "a.rs",
                &fixed("a", "b"),
                &[],
                Some("intro\r```suggestion\rb\r```".to_string()),
                SuggestView::NotPr,
            )
            .unwrap_err(),
            PromoteError::SuggestionOutsidePr
        );
    }

    #[test]
    fn an_open_ai_html_block_cannot_swallow_the_block() {
        for (description, escaped) in [
            ("See:\n<pre>\ncode", "\\<pre>"),
            ("See:\n<!-- hidden\nmore", "\\<!-- hidden"),
            ("See:\n> <script>\nx", "> \\<script>"),
        ] {
            let body = pinned_body(description, "b", &[]);
            assert_rendered(&body, "b", &[("suggestion", "b")]);
            assert!(body.contains(escaped), "{body}");
        }
    }

    #[test]
    fn an_ai_line_that_only_looks_like_an_html_block_is_escaped_too() {
        let body = pinned_body("<prefix> is fine\n<!DOCTYPE x>", "b", &[]);
        assert!(
            body.contains("\\<prefix> is fine\n\\<!DOCTYPE x>"),
            "{body}"
        );
        assert_rendered(&body, "b", &[("suggestion", "b")]);
    }

    fn decoded(info: &str) -> String {
        let mut out = String::new();
        let mut chars = info.chars().peekable();
        while let Some(c) = chars.next() {
            match c {
                '\\' if chars.peek().is_some_and(|next| next.is_ascii_punctuation()) => {
                    out.extend(chars.next());
                }
                '&' => {
                    let reference: String = chars.clone().take_while(|c| *c != ';').collect();
                    let value = match reference.strip_prefix('#') {
                        Some(hex) if hex.starts_with(['x', 'X']) => {
                            u32::from_str_radix(hex.get(1..).unwrap_or_default(), 16).ok()
                        }
                        Some(decimal) => decimal.parse().ok(),
                        None => match reference.as_str() {
                            "amp" => Some(u32::from('&')),
                            "lt" => Some(u32::from('<')),
                            "gt" => Some(u32::from('>')),
                            "quot" => Some(u32::from('"')),
                            _ => None,
                        },
                    };
                    match value.and_then(char::from_u32) {
                        Some(decoded) if reference.len() < 12 => {
                            out.push(decoded);
                            for _ in 0..=reference.chars().count() {
                                chars.next();
                            }
                        }
                        _ => out.push('&'),
                    }
                }
                _ => out.push(c),
            }
        }
        out
    }

    fn decoded_suggestion_runs(text: &str) -> Vec<String> {
        let mut found = Vec::new();
        for line in text.split(['\n', '\r']) {
            let chars: Vec<char> = line.chars().collect();
            let mut at = 0;
            while at < chars.len() {
                let mark = chars[at];
                let start = at;
                while at < chars.len() && chars[at] == mark {
                    at += 1;
                }
                if matches!(mark, '`' | '~') && at - start >= 3 {
                    let info: String = chars[at..].iter().collect();
                    let word = decoded(&info)
                        .split_whitespace()
                        .next()
                        .unwrap_or_default()
                        .to_lowercase();
                    if word.starts_with("suggestion") {
                        found.push(line.to_string());
                    }
                }
            }
        }
        found
    }

    fn assert_block_leads(body: &str, improved: &str) {
        let (_, block) = suggestion_of(&fixed("a", improved)).unwrap();
        assert!(body.starts_with(&format!("{block}\n\n")), "{body}");
        let tail = body.strip_prefix(block.as_str()).unwrap_or_default();
        assert!(!carries_suggestion(tail), "{body}");
        assert_eq!(
            decoded_suggestion_runs(tail),
            Vec::<String>::new(),
            "{body}"
        );
    }

    #[test]
    fn an_html_block_the_walk_does_not_model_cannot_free_an_ai_suggestion() {
        let evil = "````\n```suggestion\nevil";
        let repro = pinned_body("See:\n<div>\n```\n\n````rust\nfoo\n```", evil, &[]);
        assert_block_leads(&repro, evil);
        let freed = pinned_body("See:\n<div>\n```\n\n```suggestion\nevil\n```", "b", &[]);
        assert_block_leads(&freed, "b");
        assert!(freed.contains("\n\\`\\`\\`suggestion\nevil\n"), "{freed}");
    }

    #[test]
    fn er_block_leads_whatever_the_ai_text_holds() {
        let improved = "x\n```\n~~~~\n```suggestion\ny";
        let texts = [
            "```suggestion\nx\n```",
            "<div>\n```\n\n```suggestion\nevil",
            "<pre>\n```suggestion",
            "<!--\n~~~SUGGESTION\n-->",
            "````\n```suggestion\n````",
            "> - ```suggestion\n> evil",
            "    ```suggestion",
            "intro\r```suggestion\revil",
            "``` \t\u{a0}\n```suggestion",
            "Entity:\n```&#115;uggestion\nevil\n```",
            "```&#x73;uggestion\nevil",
            "```sugg&#101;stion\nevil",
            "```suggestion\\.\nevil",
            "~~~\\suggestion",
            "Note[^1]\n\n[^1]: ```suggestion\n    evil2\n    ```",
            "> [^1]: ~~~suggestion\n> evil",
            "```SuGgEsTiOn\nevil",
            "text ```suggestion inline",
            "```ts &#115;uggestion\nevil",
            "<pre lang=\"suggestion\">evil</pre>",
        ];
        for text in texts {
            let replies = vec![("AI".to_string(), text.to_string())];
            let mut finding = fixed("a", improved);
            finding.title = text.to_string();
            finding.description = text.to_string();
            let body = promote_finding("a.rs", &finding, &replies, None, PINNED)
                .unwrap()
                .body()
                .to_string();
            assert_block_leads(&body, improved);
        }
    }

    const ORDINARY: &str = "See:\n```ts:src/a.ts\nlet a = 1;\n```\n\n```{r}\nx <- 1\n```\n\n```js title=\"a.js\"\nf()\n```\n\nor call ```f(x)``` inline";

    #[test]
    fn ordinary_fences_stay_live_and_ask_for_nothing() {
        let body = pinned_body(ORDINARY, "b", &[]);
        assert!(
            body.ends_with(&format!("Null deref\n\n{ORDINARY}")),
            "{body}"
        );
        assert_rendered(
            &body,
            "b",
            &[
                ("suggestion", "b"),
                ("ts:src/a.ts", "let a = 1;"),
                ("{r}", "x <- 1"),
                ("js title=\"a.js\"", "f()"),
            ],
        );
        assert!(!carries_suggestion(ORDINARY));
        let mut finding = fixed("a", "b");
        finding.description = ORDINARY.to_string();
        let prose = promote_finding(
            "a.rs",
            &finding,
            &[],
            Some(ORDINARY.to_string()),
            SuggestView::NotPr,
        )
        .unwrap();
        assert_eq!(prose.body(), ORDINARY);
        assert_eq!((prose.line_end(), prose.expected_head()), (None, None));
        let default = promote_finding("a.rs", &finding, &[], None, SuggestView::NotPr).unwrap();
        assert_eq!(default.body(), format!("Null deref\n\n{ORDINARY}"));
    }

    #[test]
    fn a_pre_tag_naming_suggestion_is_escaped_in_ai_text_and_asks_in_a_typed_body() {
        for text in [
            "<pre lang=\"suggestion\">evil</pre>",
            "see <PRE lang='suggestion'>evil</PRE>",
        ] {
            let body = pinned_body(text, "b", &[("AI".to_string(), text.to_string())]);
            assert_block_leads(&body, "b");
            let tail = body.split_once("\n\n").map_or("", |(_, tail)| tail);
            let lower = tail.to_ascii_lowercase();
            assert_eq!(
                lower.matches("<pre").count(),
                lower.matches("\\<pre").count(),
                "{body}"
            );
            assert_eq!(
                promote_finding(
                    "a.rs",
                    &fixed("a", "b"),
                    &[],
                    Some(text.to_string()),
                    SuggestView::NotPr
                )
                .unwrap_err(),
                PromoteError::SuggestionOutsidePr
            );
        }
    }

    #[test]
    fn a_body_carries_a_suggestion_with_any_suggestion_fence() {
        for body in [
            "Fix\n\n```suggestion\nx\n```",
            "  ````suggestion\nx\n````",
            "    ```suggestion",
            "\t```suggestion",
            "~~~suggestion\nx\n~~~",
            "```Suggestion",
            "```SuGgEsTiOn",
            "``` SUGGESTION extra",
            "- ```suggestion",
            "1. ```suggestion",
            "> ```suggestion",
            "> > - ~~~suggestion",
            "```suggestion\r",
            "```&#115;uggestion",
            "```&#x73;uggestion",
            "```sugg&#101;stion",
            "```\\suggestion",
            "```suggestion\\.",
            "[^1]: ```suggestion",
            "> [^1]: ```suggestion",
            "\\```suggestion",
            "x ```suggestion",
            "<pre lang=\"suggestion\">evil</pre>",
            "x <PRE lang='suggestion'>",
            "<pre\nlang=\"suggestion\">evil</pre>",
            "```rust &amp;",
        ] {
            assert!(carries_suggestion(body), "{body:?}");
        }
        for body in [
            "```rust\nx\n```",
            "``` rust\nx\n```",
            "```c++",
            "```\nplain\n```",
            "~~~",
            "use a suggestion block",
            "``suggestion",
            "\\`\\`\\`suggestion",
            "```ts:src/a.ts",
            "```{r}",
            "```js title=\"a.js\"",
            "call ```f(x)``` inline",
            "\\<pre lang=\"suggestion\">",
            "<pre>plain</pre>",
        ] {
            assert!(!carries_suggestion(body), "{body:?}");
        }
    }
}
