use crate::annotations::side_range_text;
use crate::attach::{Place, Placement};
use crate::comments::CommentRef;
use crate::diff::DiffHunk;

#[derive(Debug, Clone, Copy)]
pub struct SavedCode<'a> {
    pub line_text: &'a [String],
    pub line_content: &'a str,
    pub line_start: Option<usize>,
    pub line_end: Option<usize>,
}

#[derive(Debug, Clone, Copy)]
pub enum CodeNow<'a> {
    Hunk(&'a DiffHunk),
    Document(&'a str),
    Unread,
}

impl<'a> SavedCode<'a> {
    pub fn of(comment: &CommentRef<'a>) -> Self {
        let (line_text, line_content) = match *comment {
            CommentRef::Question(row) | CommentRef::Note(row) => {
                (&row.line_text, &row.line_content)
            }
            CommentRef::GithubComment(row) => (&row.line_text, &row.line_content),
        };
        Self {
            line_text,
            line_content,
            line_start: comment.line_start(),
            line_end: comment.line_end(),
        }
    }

    fn own_lines(&self) -> Vec<&str> {
        if !self.line_text.is_empty() {
            return self.line_text.iter().map(String::as_str).collect();
        }
        let one_line = self.line_end.is_none() || self.line_end == self.line_start;
        if one_line && !self.line_content.is_empty() {
            vec![self.line_content]
        } else {
            Vec::new()
        }
    }
}

pub fn changed_since(
    saved: SavedCode<'_>,
    place: Place,
    at: Option<Placement>,
    side: Option<&str>,
    now: CodeNow<'_>,
) -> bool {
    if place.is_detached() || place == Place::Unverified {
        return false;
    }
    let Some((start, end)) = at.and_then(|at| at.line_start.map(|start| (start, at.line_end)))
    else {
        return false;
    };
    let then = saved.own_lines();
    let now: Vec<String> = match now {
        CodeNow::Hunk(hunk) => side_range_text(hunk, start, end, side),
        CodeNow::Document(text) => document_range(text, start, end),
        CodeNow::Unread => return false,
    };
    lines_differ(&then, &now)
}

fn document_range(text: &str, start: usize, end: Option<usize>) -> Vec<String> {
    let end = end.filter(|&end| end >= start).unwrap_or(start);
    text.lines()
        .skip(start.saturating_sub(1))
        .take(end + 1 - start)
        .map(str::to_string)
        .collect()
}

fn lines_differ(then: &[&str], now: &[String]) -> bool {
    !now.is_empty()
        && then
            .iter()
            .zip(now)
            .any(|(then, now)| then.trim_end() != now.trim_end())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::attach::DetachReason;
    use crate::diff::parse_diff;

    const RAW: &str = "\
diff --git a/src/a.rs b/src/a.rs
--- a/src/a.rs
+++ b/src/a.rs
@@ -1,4 +1,5 @@
 fn one() {}
-let x = 0;
+let x = 1;
+let y = 2;
 fn two() {}
 fn tail() {}
";

    fn lines(text: &[&str]) -> Vec<String> {
        text.iter().map(|l| (*l).to_string()).collect()
    }

    fn at(start: usize, end: Option<usize>) -> Option<Placement> {
        Some(Placement {
            hunk_index: Some(0),
            line_start: Some(start),
            line_end: end,
        })
    }

    fn saved<'a>(text: &'a [String], content: &'a str, end: Option<usize>) -> SavedCode<'a> {
        SavedCode {
            line_text: text,
            line_content: content,
            line_start: Some(2),
            line_end: end,
        }
    }

    fn over_hunk(saved: SavedCode<'_>, at: Option<Placement>) -> bool {
        let files = parse_diff(RAW);
        changed_since(
            saved,
            Place::Original,
            at,
            None,
            CodeNow::Hunk(&files[0].hunks[0]),
        )
    }

    #[test]
    fn the_same_lines_have_not_changed_since() {
        let text = lines(&["let x = 1;", "let y = 2;"]);
        assert!(!over_hunk(
            saved(&text, "let x = 1;", Some(3)),
            at(2, Some(3))
        ));
    }

    #[test]
    fn a_differing_inner_line_has_changed_since() {
        let text = lines(&["let x = 1;", "let y = 1;"]);
        assert!(over_hunk(
            saved(&text, "let x = 1;", Some(3)),
            at(2, Some(3))
        ));
    }

    #[test]
    fn trailing_whitespace_and_crlf_are_no_change_but_indentation_is() {
        let trailing = lines(&["let x = 1;  ", "let y = 2;\r"]);
        assert!(!over_hunk(
            saved(&trailing, "let x = 1;", Some(3)),
            at(2, Some(3))
        ));
        let indented = lines(&["    let x = 1;", "let y = 2;"]);
        assert!(over_hunk(
            saved(&indented, "let x = 1;", Some(3)),
            at(2, Some(3))
        ));
    }

    #[test]
    fn a_single_line_item_without_line_text_reads_its_line_content() {
        assert!(!over_hunk(saved(&[], "let x = 1;", None), at(2, None)));
        assert!(over_hunk(saved(&[], "let x = 0;", None), at(2, None)));
    }

    #[test]
    fn an_older_multi_line_item_without_line_text_reads_false() {
        assert!(!over_hunk(
            saved(&[], "let x = 0;", Some(3)),
            at(2, Some(3))
        ));
    }

    #[test]
    fn the_item_is_compared_at_its_reattached_place() {
        let text = lines(&["let y = 2;"]);
        let mut item = saved(&text, "let y = 2;", None);
        item.line_start = Some(9);
        assert!(!over_hunk(item, at(3, None)));
    }

    #[test]
    fn a_detached_item_never_reads_changed_since() {
        let files = parse_diff(RAW);
        let text = lines(&["something else"]);
        let place = Place::detached(DetachReason::LineGone);
        assert!(!changed_since(
            saved(&text, "something else", None),
            place,
            at(2, None),
            None,
            CodeNow::Hunk(&files[0].hunks[0]),
        ));
    }

    #[test]
    fn an_unverified_item_never_reads_changed_since() {
        let files = parse_diff(RAW);
        let text = lines(&["something else"]);
        assert!(!changed_since(
            saved(&text, "something else", None),
            Place::Unverified,
            at(2, None),
            None,
            CodeNow::Hunk(&files[0].hunks[0]),
        ));
    }

    #[test]
    fn unreadable_current_text_reads_false() {
        let text = lines(&["something else"]);
        assert!(!changed_since(
            saved(&text, "something else", None),
            Place::Original,
            at(2, None),
            None,
            CodeNow::Unread,
        ));
        let files = parse_diff(RAW);
        assert!(!changed_since(
            saved(&text, "something else", None),
            Place::Original,
            at(40, None),
            None,
            CodeNow::Hunk(&files[0].hunks[0]),
        ));
    }

    #[test]
    fn a_file_level_item_never_reads_changed_since() {
        let files = parse_diff(RAW);
        let text = lines(&["x"]);
        let none = Some(Placement {
            hunk_index: None,
            line_start: None,
            line_end: None,
        });
        assert!(!changed_since(
            saved(&text, "x", None),
            Place::Original,
            none,
            None,
            CodeNow::Hunk(&files[0].hunks[0]),
        ));
    }

    #[test]
    fn a_document_anchor_reads_the_file_text() {
        let source = "one\ntwo\r\nthree\nfour\n";
        let doc = |start| {
            Some(Placement {
                hunk_index: None,
                line_start: Some(start),
                line_end: Some(start + 1),
            })
        };
        let text = lines(&["two", "three"]);
        let item = saved(&text, "two", Some(3));
        let read = |at| changed_since(item, Place::Original, at, None, CodeNow::Document(source));
        assert!(!read(doc(2)));
        assert!(read(doc(3)));
    }

    #[test]
    fn a_range_cut_at_its_hunk_compares_only_the_saved_lines() {
        let text = lines(&["let x = 1;"]);
        assert!(!over_hunk(
            saved(&text, "let x = 1;", Some(9)),
            at(2, Some(9))
        ));
    }

    #[test]
    fn a_left_side_item_reads_the_old_side() {
        let files = parse_diff(RAW);
        let text = lines(&["let x = 0;"]);
        let read = |side| {
            changed_since(
                saved(&text, "let x = 0;", None),
                Place::Original,
                at(2, None),
                side,
                CodeNow::Hunk(&files[0].hunks[0]),
            )
        };
        assert!(!read(Some("LEFT")));
        assert!(read(Some("RIGHT")));
    }
}
