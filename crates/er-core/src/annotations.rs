use serde::{Deserialize, Serialize};

use crate::artifact::Artifact;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::comments::CommentType;
use crate::diff::{DiffFile, DiffHunk};
use crate::github_feedback::Vote;

static ANNOTATION_SEQ: AtomicU64 = AtomicU64::new(0);

pub fn new_annotation_id(prefix: &str) -> String {
    let seq = ANNOTATION_SEQ.fetch_add(1, Ordering::Relaxed);
    let millis = crate::clock::now_epoch_ms();
    format!("{prefix}{millis}-{seq}")
}

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct ErQuestions {
    pub version: u32,
    pub diff_hash: String,
    #[serde(default)]
    pub questions: Vec<PrivateAnnotation>,
}

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct ErNotes {
    pub version: u32,
    pub diff_hash: String,
    #[serde(default)]
    pub notes: Vec<PrivateAnnotation>,
}

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct PrivateAnnotation {
    pub id: String,
    #[serde(default)]
    pub timestamp: String,
    pub file: String,
    pub hunk_index: Option<usize>,
    pub line_start: Option<usize>,
    /// Inclusive end line when the question spans multiple diff lines (same side as `line_start`).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[serde(default)]
    pub line_end: Option<usize>,
    #[serde(default)]
    pub line_content: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub line_text: Vec<String>,
    pub text: String,
    #[serde(default)]
    pub resolved: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolved_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolved_by_commit: Option<String>,
    /// Runtime-only staleness flag (not persisted)
    #[serde(skip)]
    pub stale: bool,
    /// Up to 3 content lines before the target line in the same hunk
    #[serde(default)]
    pub context_before: Vec<String>,
    /// Up to 3 content lines after the target line in the same hunk
    #[serde(default)]
    pub context_after: Vec<String>,
    /// Old-side line number from diff at creation time
    #[serde(default)]
    pub old_line_start: Option<usize>,
    /// "LEFT" for old-side (deleted lines) or "RIGHT" for new-side/unified (default)
    #[serde(default = "default_review_side")]
    pub side: String,
    /// Hunk header string at creation time
    #[serde(default)]
    pub hunk_header: String,
    /// "original" | "relocated" | "lost"
    #[serde(default = "default_anchor_status")]
    pub anchor_status: String,
    /// Diff hash when this comment was last relocated
    #[serde(default)]
    pub relocated_at_hash: String,
    /// ID of the question this is a reply to (None = top-level question)
    #[serde(skip_serializing_if = "Option::is_none")]
    #[serde(default)]
    pub in_reply_to: Option<String>,
    /// Author display name (defaults to "You")
    #[serde(default = "default_author")]
    pub author: String,
    /// ID of the GitHub comment this question was promoted to (if any).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[serde(default)]
    pub promoted_to: Option<String>,
    /// When set, this question thread is tied to an AI finding (`prof-*`, etc.).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[serde(default)]
    pub finding_ref: Option<String>,
    /// Which AI action wrote this reply (`AI_ACTION_ASK`, `AI_ACTION_ELABORATE`);
    /// `None` for a person's text. A string rather than an enum so a sidecar
    /// written by a newer build with an action this one does not know still
    /// loads instead of failing the whole file.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[serde(default)]
    pub ai_action: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blob_id: Option<String>,
}

pub const AI_ACTION_ASK: &str = "ask";
pub const AI_ACTION_ELABORATE: &str = "elaborate";

impl PrivateAnnotation {
    pub fn is_document_anchor(&self) -> bool {
        self.hunk_index.is_none() && self.line_start.is_some()
    }

    pub fn is_file_level(&self) -> bool {
        self.hunk_index.is_none() && self.line_start.is_none() && self.hunk_header.is_empty()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, schemars::JsonSchema)]
pub struct GitHubSyncState {
    #[serde(default)]
    pub pr_number: Option<u64>,
    #[serde(default)]
    pub owner: String,
    #[serde(default)]
    pub repo: String,
    #[serde(default)]
    pub last_synced: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct ErGithubComments {
    pub version: u32,
    pub diff_hash: String,
    #[serde(default)]
    pub github: Option<GitHubSyncState>,
    #[serde(default)]
    pub comments: Vec<GithubComment>,
}

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct GithubComment {
    pub id: String,
    #[serde(default)]
    pub timestamp: String,
    pub file: String,
    pub hunk_index: Option<usize>,
    pub line_start: Option<usize>,
    pub line_end: Option<usize>,
    #[serde(default)]
    pub line_content: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub line_text: Vec<String>,
    pub comment: String,
    #[serde(default)]
    pub in_reply_to: Option<String>,
    #[serde(default)]
    pub resolved: bool,
    /// "local" | "github"
    #[serde(default = "default_source")]
    pub source: String,
    /// GitHub comment ID (for sync/dedup)
    #[serde(skip_serializing_if = "Option::is_none")]
    #[serde(default)]
    pub github_id: Option<u64>,
    /// Author display name ("You" for local, GitHub login for remote)
    #[serde(default = "default_author")]
    pub author: String,
    /// Persisted GitHub review-thread outdated state.
    #[serde(default)]
    pub outdated: bool,
    /// Runtime-only staleness flag (not persisted)
    #[serde(skip)]
    pub stale: bool,
    /// Up to 3 content lines before the target line in the same hunk
    #[serde(default)]
    pub context_before: Vec<String>,
    /// Up to 3 content lines after the target line in the same hunk
    #[serde(default)]
    pub context_after: Vec<String>,
    /// Old-side line number from diff at creation time
    #[serde(default)]
    pub old_line_start: Option<usize>,
    /// Hunk header string at creation time
    #[serde(default)]
    pub hunk_header: String,
    /// "original" | "relocated" | "lost"
    #[serde(default = "default_anchor_status")]
    pub anchor_status: String,
    /// Diff hash when this comment was last relocated
    #[serde(default)]
    pub relocated_at_hash: String,
    /// Optional reference to an AI finding this comment responds to
    #[serde(skip_serializing_if = "Option::is_none")]
    #[serde(default)]
    pub finding_ref: Option<String>,
    /// "LEFT" for old-side (deleted lines) or "RIGHT" for new-side/unified (default)
    #[serde(default = "default_review_side")]
    pub side: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub votes_up: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub votes_down: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub viewer_vote: Option<Vote>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author_association: Option<String>,
}

impl GithubComment {
    pub fn shown_text(&self) -> &str {
        crate::pr_bot_post::without_marker(&self.comment)
    }
}

fn default_source() -> String {
    "local".to_string()
}

fn default_review_side() -> String {
    "RIGHT".to_string()
}

fn default_anchor_status() -> String {
    "original".to_string()
}

pub const LOCAL_AUTHOR: &str = "You";

fn default_author() -> String {
    LOCAL_AUTHOR.to_string()
}

impl Artifact for ErQuestions {
    const KIND: &'static str = "questions";
    const VERSION: u32 = 1;
    const FILE: &'static str = "questions.json";
    type Slot = ();

    fn diff_hash(&self) -> Option<&str> {
        Some(&self.diff_hash)
    }
}

impl Artifact for ErNotes {
    const KIND: &'static str = "notes";
    const VERSION: u32 = 1;
    const FILE: &'static str = "notes.json";
    type Slot = ();

    fn diff_hash(&self) -> Option<&str> {
        Some(&self.diff_hash)
    }
}

impl Artifact for ErGithubComments {
    const KIND: &'static str = "github-comments";
    const VERSION: u32 = 1;
    const FILE: &'static str = "github-comments.json";
    type Slot = ();

    fn diff_hash(&self) -> Option<&str> {
        Some(&self.diff_hash)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LineAnchor {
    pub line_start: Option<usize>,
    pub line_content: String,
    pub line_text: Vec<String>,
    pub context_before: Vec<String>,
    pub context_after: Vec<String>,
    pub old_line_start: Option<usize>,
    pub hunk_header: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommentTarget {
    pub file: String,
    pub hunk_idx: usize,
    pub line_num: Option<usize>,
    pub line_num_end: Option<usize>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReplyAttribution {
    pub author: Option<String>,
    pub ai_action: Option<String>,
}

pub fn take_comment_id(client_id: Option<String>, prefix: &str) -> String {
    match client_id {
        Some(id) if !id.is_empty() && id.starts_with(prefix) => id,
        _ => new_annotation_id(prefix),
    }
}

pub const fn normalize_line_end(
    line_start: Option<usize>,
    line_end: Option<usize>,
) -> Option<usize> {
    match (line_start, line_end) {
        (Some(start), Some(end)) if end > start => Some(end),
        _ => None,
    }
}

pub(crate) fn side_range_text(
    hunk: &DiffHunk,
    line: usize,
    line_end: Option<usize>,
    side: Option<&str>,
) -> Vec<String> {
    let use_old = match side {
        Some("LEFT") => hunk.lines.iter().any(|l| l.old_num == Some(line)),
        _ => !hunk.lines.iter().any(|l| l.new_num == Some(line)),
    };
    let end = normalize_line_end(Some(line), line_end).unwrap_or(line);
    hunk.lines
        .iter()
        .filter_map(|l| {
            let number = if use_old { l.old_num } else { l.new_num };
            number
                .filter(|n| (line..=end).contains(n))
                .map(|_| l.content.clone())
        })
        .collect()
}

pub fn line_anchor_at(
    file: Option<&DiffFile>,
    hunk_idx: usize,
    line: Option<usize>,
    line_end: Option<usize>,
    side: Option<&str>,
) -> LineAnchor {
    let Some(df) = file else {
        return LineAnchor::default();
    };
    let Some(hunk) = df.hunks.get(hunk_idx) else {
        return LineAnchor::default();
    };
    let Some(ln) = line else {
        return LineAnchor {
            line_start: None,
            line_content: hunk.header.clone(),
            line_text: Vec::new(),
            context_before: Vec::new(),
            context_after: Vec::new(),
            old_line_start: None,
            hunk_header: hunk.header.clone(),
        };
    };

    let target_idx = match side {
        Some("LEFT") => hunk
            .lines
            .iter()
            .position(|l| l.old_num == Some(ln))
            .or_else(|| hunk.lines.iter().position(|l| l.new_num == Some(ln))),
        Some("RIGHT") => hunk
            .lines
            .iter()
            .position(|l| l.new_num == Some(ln))
            .or_else(|| hunk.lines.iter().position(|l| l.old_num == Some(ln))),
        _ => hunk
            .lines
            .iter()
            .position(|l| l.new_num == Some(ln))
            .or_else(|| hunk.lines.iter().position(|l| l.old_num == Some(ln))),
    };
    let (line_content, old_line_start) = match target_idx {
        Some(idx) => {
            let dl = &hunk.lines[idx];
            (dl.content.clone(), dl.old_num)
        }
        None => (String::new(), None),
    };
    let context_before = match target_idx {
        Some(idx) => {
            let start = idx.saturating_sub(3);
            hunk.lines[start..idx]
                .iter()
                .map(|l| l.content.clone())
                .collect()
        }
        None => Vec::new(),
    };
    let context_after = match target_idx {
        Some(idx) => {
            let end = (idx + 4).min(hunk.lines.len());
            hunk.lines[(idx + 1)..end]
                .iter()
                .map(|l| l.content.clone())
                .collect()
        }
        None => Vec::new(),
    };

    LineAnchor {
        line_start: Some(ln),
        line_content,
        line_text: side_range_text(hunk, ln, line_end, side),
        context_before,
        context_after,
        old_line_start,
        hunk_header: hunk.header.clone(),
    }
}

pub fn document_line_anchor(
    source: &str,
    line: usize,
    line_end: Option<usize>,
) -> Option<LineAnchor> {
    let lines: Vec<&str> = source.lines().collect();
    let idx = line.checked_sub(1).filter(|&i| i < lines.len())?;
    let end = normalize_line_end(Some(line), line_end).unwrap_or(line);
    let end_idx = end.min(lines.len());
    let owned = |range: &[&str]| range.iter().map(|l| (*l).to_string()).collect();
    Some(LineAnchor {
        line_start: Some(line),
        line_content: lines[idx].to_string(),
        line_text: owned(&lines[idx..end_idx]),
        context_before: owned(&lines[idx.saturating_sub(3)..idx]),
        context_after: owned(&lines[idx + 1..(idx + 4).min(lines.len())]),
        old_line_start: None,
        hunk_header: String::new(),
    })
}

pub struct AnnotationInput<'a> {
    pub kind: CommentType,
    pub file: &'a str,
    pub hunk_idx: usize,
    pub line_num: Option<usize>,
    pub line_num_end: Option<usize>,
    pub text: &'a str,
    pub side: Option<&'a str>,
    pub reply_to: Option<String>,
    pub finding_ref: Option<String>,
    pub client_id: Option<String>,
    pub attribution: ReplyAttribution,
    pub branch_diff_hash: &'a str,
    pub diff_hash: &'a str,
    pub file_data: Option<&'a DiffFile>,
    pub document_anchor: Option<LineAnchor>,
    pub parent_document_anchor: Option<LineAnchor>,
    pub blob_id: Option<String>,
    pub commit: Option<String>,
    pub er_dir: &'a str,
    pub comments_dir: &'a str,
}

#[derive(Clone)]
pub enum WrittenPayload {
    Questions(ErQuestions),
    Notes(ErNotes),
    Comments(ErGithubComments),
}

pub struct WrittenAnnotation {
    pub id: String,
    pub path: PathBuf,
    pub was_unreadable: bool,
    pub is_reply: bool,
    pub payload: WrittenPayload,
}

pub fn resolve_anchor(input: &AnnotationInput<'_>) -> (Option<usize>, LineAnchor) {
    let explicit = input
        .document_anchor
        .clone()
        .or_else(|| input.parent_document_anchor.clone());
    match explicit {
        Some(anchor) => (None, anchor),
        None => (
            Some(input.hunk_idx),
            line_anchor_at(
                input.file_data,
                input.hunk_idx,
                input.line_num,
                input.line_num_end,
                input.side,
            ),
        ),
    }
}

pub fn apply_reviewed(
    reviewed: &mut HashMap<String, String>,
    path: &str,
    hash: String,
    reviewed_state: bool,
) -> bool {
    if reviewed_state {
        let changed = reviewed.get(path) != Some(&hash);
        reviewed.insert(path.to_string(), hash);
        changed
    } else {
        reviewed.remove(path).is_some()
    }
}

#[cfg(test)]
mod annotation_tests {
    use super::*;

    #[test]
    fn apply_reviewed_is_idempotent() {
        let mut map = HashMap::new();
        assert!(apply_reviewed(&mut map, "a.rs", "h1".into(), true));
        assert!(!apply_reviewed(&mut map, "a.rs", "h1".into(), true));
        assert!(apply_reviewed(&mut map, "a.rs", "h1".into(), false));
        assert!(!apply_reviewed(&mut map, "a.rs", "h1".into(), false));
    }

    #[test]
    fn a_painted_id_is_kept_only_under_its_own_prefix() {
        assert_eq!(take_comment_id(Some("q-opt-1".into()), "q-"), "q-opt-1");
        assert!(take_comment_id(Some("n-opt-1".into()), "q-").starts_with("q-"));
        assert_ne!(take_comment_id(Some("n-opt-1".into()), "q-"), "n-opt-1");
        assert!(take_comment_id(Some(String::new()), "q-").starts_with("q-"));
        assert!(take_comment_id(None, "c-").starts_with("c-"));
    }

    #[test]
    fn an_annotation_id_is_prefix_millis_dash_sequence() {
        let id = new_annotation_id("n-");
        let rest = id.strip_prefix("n-").unwrap();
        let (millis, seq) = rest.split_once('-').unwrap();
        assert!(millis.parse::<u64>().is_ok(), "{id}");
        assert!(seq.parse::<u64>().is_ok(), "{id}");
        assert!(millis.len() >= 13, "{id}");
    }

    #[test]
    fn two_ids_in_one_millisecond_differ() {
        assert_ne!(new_annotation_id("q-"), new_annotation_id("q-"));
    }

    #[test]
    fn an_old_sidecar_without_code_at_the_time_loads() {
        let old_questions = serde_json::json!({
            "version": 1,
            "diff_hash": "hash",
            "questions": [{
                "id": "q-old",
                "file": "a.rs",
                "hunk_index": 0,
                "line_start": 2,
                "line_content": "old line",
                "text": "why?",
                "context_before": [],
                "context_after": [],
                "side": "RIGHT",
                "hunk_header": "@@ -1,3 +1,3 @@"
            }]
        });
        let questions: ErQuestions = serde_json::from_value(old_questions).unwrap();
        let written = serde_json::to_value(&questions).unwrap();
        assert!(written["questions"][0].get("commit").is_none(), "{written}");
        assert!(
            written["questions"][0].get("line_text").is_none(),
            "{written}"
        );

        let old_comments = serde_json::json!({
            "version": 1,
            "diff_hash": "hash",
            "comments": [{
                "id": "gh-old",
                "file": "a.rs",
                "hunk_index": 0,
                "line_start": 2,
                "line_content": "old line",
                "comment": "why?",
                "side": "RIGHT"
            }]
        });
        let comments: ErGithubComments = serde_json::from_value(old_comments).unwrap();
        let written = serde_json::to_value(&comments).unwrap();
        assert!(written["comments"][0].get("commit").is_none(), "{written}");
        assert!(
            written["comments"][0].get("line_text").is_none(),
            "{written}"
        );
    }

    #[test]
    fn code_at_the_time_round_trips_on_a_question() {
        let stored = serde_json::json!({
            "id": "q-new",
            "file": "a.rs",
            "hunk_index": 0,
            "line_start": 2,
            "text": "why?",
            "commit": "abc123",
            "line_text": ["one", "two", "three"]
        });
        let row: PrivateAnnotation = serde_json::from_value(stored).unwrap();
        let written = serde_json::to_value(&row).unwrap();
        assert_eq!(written["commit"], "abc123");
        assert_eq!(
            written["line_text"],
            serde_json::json!(["one", "two", "three"])
        );
    }

    #[test]
    fn code_at_the_time_round_trips_on_a_github_comment() {
        let stored = serde_json::json!({
            "id": "gh-new",
            "file": "a.rs",
            "hunk_index": 0,
            "line_start": 2,
            "comment": "why?",
            "commit": "abc123",
            "line_text": ["one", "two", "three"]
        });
        let row: GithubComment = serde_json::from_value(stored).unwrap();
        let written = serde_json::to_value(&row).unwrap();
        assert_eq!(written["commit"], "abc123");
        assert_eq!(
            written["line_text"],
            serde_json::json!(["one", "two", "three"])
        );
    }

    #[test]
    fn an_anchor_keeps_every_line_in_the_range_at_the_time() {
        let raw = "\
diff --git a/a.rs b/a.rs
--- a/a.rs
+++ b/a.rs
@@ -1,3 +1,3 @@
 one
-two
+TWO
 three
";
        let files = crate::diff::parse_diff(raw);
        let anchor = line_anchor_at(files.first(), 0, Some(1), Some(3), Some("RIGHT"));
        assert_eq!(anchor.line_text, vec!["one", "TWO", "three"]);

        let document = document_line_anchor("one\ntwo\nthree\nfour\n", 2, Some(3)).unwrap();
        assert_eq!(document.line_text, vec!["two", "three"]);
    }

    #[test]
    fn empty_code_at_the_time_is_not_written() {
        let row: PrivateAnnotation = serde_json::from_value(serde_json::json!({
            "id": "q-empty",
            "file": "a.rs",
            "hunk_index": 0,
            "line_start": 2,
            "text": "why?",
            "line_text": [],
            "commit": null
        }))
        .unwrap();
        let written = serde_json::to_value(&row).unwrap();
        assert!(written.get("commit").is_none(), "{written}");
        assert!(written.get("line_text").is_none(), "{written}");

        let comment: GithubComment = serde_json::from_value(serde_json::json!({
            "id": "gh-empty",
            "file": "a.rs",
            "hunk_index": 0,
            "line_start": 2,
            "comment": "why?",
            "line_text": [],
            "commit": null
        }))
        .unwrap();
        let written = serde_json::to_value(&comment).unwrap();
        assert!(written.get("commit").is_none(), "{written}");
        assert!(written.get("line_text").is_none(), "{written}");
    }
}
