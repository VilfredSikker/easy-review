use crate::diff::{DiffFile, LineType};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Side {
    #[default]
    New,
    Old,
}

impl Side {
    pub fn of(side: &str) -> Self {
        if side.eq_ignore_ascii_case("LEFT") {
            Self::Old
        } else {
            Self::New
        }
    }
}

pub struct CommentAnchor {
    pub hunk_index: Option<usize>,
    pub line_start: Option<usize>,
    pub line_end: Option<usize>,
    pub side: Side,
    pub line_content: String,
    pub context_before: Vec<String>,
    pub context_after: Vec<String>,
    pub old_line_start: Option<usize>,
    pub hunk_header: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RelocationResult {
    Unchanged,
    Relocated {
        new_hunk_index: usize,
        new_line_start: usize,
        new_line_end: Option<usize>,
    },
    Ambiguous {
        near: usize,
    },
    Lost,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextMatch {
    Same,
    Moved { line: usize },
    Gone,
    Ambiguous { near: usize },
}

pub fn shifted_end(start: usize, end: Option<usize>, new_start: usize) -> Option<usize> {
    let end = end?;
    let moved = if new_start >= start {
        end + (new_start - start)
    } else {
        end.saturating_sub(start - new_start)
    };
    Some(moved.max(new_start))
}

pub fn relocate_in_text(anchor: &CommentAnchor, lines: &[&str]) -> TextMatch {
    let Some(stored) = anchor.line_start else {
        return TextMatch::Gone;
    };
    let candidates: Vec<usize> = lines
        .iter()
        .enumerate()
        .filter(|(_, line)| **line == anchor.line_content)
        .map(|(idx, _)| idx)
        .collect();
    let found = match candidates.as_slice() {
        [] => return TextMatch::Gone,
        [only] => *only + 1,
        _ => match best_by_context(anchor, lines, &candidates) {
            Some(idx) => idx + 1,
            None => {
                let near = candidates
                    .iter()
                    .map(|idx| idx + 1)
                    .min_by_key(|line| line.abs_diff(stored))
                    .unwrap_or(stored);
                return TextMatch::Ambiguous { near };
            }
        },
    };
    if found == stored {
        TextMatch::Same
    } else {
        TextMatch::Moved { line: found }
    }
}

fn best_by_context(anchor: &CommentAnchor, lines: &[&str], candidates: &[usize]) -> Option<usize> {
    let context_at = |idx: usize, offset: isize| -> Option<&str> {
        let at = idx.checked_add_signed(offset)?;
        lines.get(at).copied()
    };
    let score = |idx: usize| -> usize {
        let before = anchor
            .context_before
            .iter()
            .rev()
            .zip(1isize..)
            .filter(|(ctx, offset)| {
                !ctx.trim().is_empty() && context_at(idx, -offset) == Some(ctx.as_str())
            })
            .count();
        let after = anchor
            .context_after
            .iter()
            .zip(1isize..)
            .filter(|(ctx, offset)| {
                !ctx.trim().is_empty() && context_at(idx, *offset) == Some(ctx.as_str())
            })
            .count();
        before + after
    };
    let scored: Vec<(usize, usize)> = candidates.iter().map(|&idx| (idx, score(idx))).collect();
    let top = scored.iter().map(|(_, s)| *s).max()?;
    let mut winners = scored.iter().filter(|(_, s)| *s == top);
    let (winner, _) = winners.next()?;
    (top >= 2 && winners.next().is_none()).then_some(*winner)
}

fn side_line(anchor: &CommentAnchor, line: &crate::diff::DiffLine) -> Option<usize> {
    match (anchor.side, line.line_type) {
        (_, LineType::Fold(_)) | (Side::New, LineType::Delete) | (Side::Old, LineType::Add) => None,
        (Side::New, _) => line.new_num,
        (Side::Old, _) => line.old_num,
    }
}

fn moved_to(anchor: &CommentAnchor, hunk_index: usize, line: usize) -> RelocationResult {
    let unchanged_hunk = anchor.hunk_index.is_none_or(|stored| stored == hunk_index);
    if anchor.line_start == Some(line) && unchanged_hunk {
        return RelocationResult::Unchanged;
    }
    relocated(anchor, hunk_index, line)
}

fn relocated(anchor: &CommentAnchor, hunk_index: usize, line: usize) -> RelocationResult {
    RelocationResult::Relocated {
        new_hunk_index: hunk_index,
        new_line_start: line,
        new_line_end: anchor
            .line_start
            .and_then(|start| shifted_end(start, anchor.line_end, line)),
    }
}

pub fn relocate_comment(anchor: &CommentAnchor, diff_file: &DiffFile) -> RelocationResult {
    let Some(target_line) = anchor.line_start else {
        return relocate_hunk_level(anchor, diff_file);
    };

    let candidates = exact_candidates(anchor, diff_file);
    if let [(hunk_idx, line)] = candidates.as_slice() {
        return moved_to(anchor, *hunk_idx, *line);
    }

    let at_stored =
        |found: &[(usize, usize)]| found.iter().find(|(_, line)| *line == target_line).copied();
    match pass2_scored(anchor, diff_file).as_slice() {
        [(hunk_idx, line)] => return moved_to(anchor, *hunk_idx, *line),
        [] => {
            if let Some((hunk_idx, line)) = at_stored(&candidates) {
                return moved_to(anchor, hunk_idx, line);
            }
        }
        tied => {
            if let Some((hunk_idx, line)) = at_stored(tied) {
                return moved_to(anchor, hunk_idx, line);
            }
            if let Some(near) = nearest(tied, target_line) {
                return RelocationResult::Ambiguous { near };
            }
        }
    }

    if let Some(result) = pass3_fuzzy(anchor, diff_file) {
        return result;
    }

    match nearest(&candidates, target_line) {
        Some(near) if candidates.len() > 1 => RelocationResult::Ambiguous { near },
        _ => RelocationResult::Lost,
    }
}

fn nearest(found: &[(usize, usize)], target_line: usize) -> Option<usize> {
    found
        .iter()
        .map(|(_, line)| *line)
        .min_by_key(|line| line.abs_diff(target_line))
}

fn exact_candidates(anchor: &CommentAnchor, diff_file: &DiffFile) -> Vec<(usize, usize)> {
    diff_file
        .hunks
        .iter()
        .enumerate()
        .flat_map(|(hunk_idx, hunk)| {
            hunk.lines.iter().filter_map(move |dl| {
                if dl.content != anchor.line_content {
                    return None;
                }
                side_line(anchor, dl).map(|line| (hunk_idx, line))
            })
        })
        .collect()
}

fn pass2_scored(anchor: &CommentAnchor, diff_file: &DiffFile) -> Vec<(usize, usize)> {
    let Some(target_line) = anchor.line_start else {
        return Vec::new();
    };
    let mut best_score = 3i32;
    let mut best: Vec<(usize, usize)> = Vec::new();

    for (hunk_idx, hunk) in diff_file.hunks.iter().enumerate() {
        for (line_idx, dl) in hunk.lines.iter().enumerate() {
            if dl.content != anchor.line_content {
                continue;
            }
            let Some(line_num) = side_line(anchor, dl) else {
                continue;
            };

            let mut score: i32 = 0;

            for (offset, ctx) in anchor.context_before.iter().rev().enumerate() {
                if line_idx > offset && hunk.lines[line_idx - offset - 1].content == *ctx {
                    score += 1;
                }
            }

            for (offset, ctx) in anchor.context_after.iter().enumerate() {
                let after_idx = line_idx + offset + 1;
                if after_idx < hunk.lines.len() && hunk.lines[after_idx].content == *ctx {
                    score += 1;
                }
            }

            if anchor.side == Side::New {
                if let (Some(anchor_old), Some(dl_old)) = (anchor.old_line_start, dl.old_num) {
                    if anchor_old == dl_old {
                        score += 2;
                    }
                }
            }

            if !anchor.hunk_header.is_empty() && hunk.header == anchor.hunk_header {
                score += 1;
            }

            if line_num.abs_diff(target_line) <= 10 {
                score += 1;
            }

            if score > best_score {
                best_score = score;
                best.clear();
            }
            if score == best_score {
                best.push((hunk_idx, line_num));
            }
        }
    }

    best
}

fn pass3_fuzzy(anchor: &CommentAnchor, diff_file: &DiffFile) -> Option<RelocationResult> {
    let total_context = anchor.context_before.len() + anchor.context_after.len();
    if total_context == 0 {
        return None;
    }

    let min_required = (total_context * 2).div_ceil(3).max(1);
    let mut best_score = min_required.saturating_sub(1);
    let mut best: Option<(usize, usize)> = None;

    for (hunk_idx, hunk) in diff_file.hunks.iter().enumerate() {
        for (line_idx, dl) in hunk.lines.iter().enumerate() {
            let Some(line_num) = side_line(anchor, dl) else {
                continue;
            };

            let mut ctx_matches = 0usize;

            for (offset, ctx) in anchor.context_before.iter().rev().enumerate() {
                if line_idx > offset && hunk.lines[line_idx - offset - 1].content == *ctx {
                    ctx_matches += 1;
                }
            }

            for (offset, ctx) in anchor.context_after.iter().enumerate() {
                let after_idx = line_idx + offset + 1;
                if after_idx < hunk.lines.len() && hunk.lines[after_idx].content == *ctx {
                    ctx_matches += 1;
                }
            }

            if ctx_matches > best_score {
                best_score = ctx_matches;
                best = Some((hunk_idx, line_num));
            }
        }
    }

    let (best_hunk_idx, best_line) = best?;
    if let Some(original_line) = anchor.line_start {
        if best_line.abs_diff(original_line) > 50 && best_score <= min_required {
            return Some(RelocationResult::Lost);
        }
    }
    Some(relocated(anchor, best_hunk_idx, best_line))
}

fn relocate_hunk_level(anchor: &CommentAnchor, diff_file: &DiffFile) -> RelocationResult {
    if anchor.hunk_header.is_empty() {
        let _ = diff_file;
        return RelocationResult::Lost;
    }

    for (hunk_idx, hunk) in diff_file.hunks.iter().enumerate() {
        if hunk.header == anchor.hunk_header {
            let original_idx = anchor.hunk_index.unwrap_or(usize::MAX);
            if hunk_idx == original_idx {
                return RelocationResult::Unchanged;
            }
            return RelocationResult::Relocated {
                new_hunk_index: hunk_idx,
                new_line_start: hunk.new_start,
                new_line_end: None,
            };
        }
    }

    for (hunk_idx, hunk) in diff_file.hunks.iter().enumerate() {
        let anchor_ctx = extract_hunk_context(&anchor.hunk_header);
        let hunk_ctx = extract_hunk_context(&hunk.header);
        if !anchor_ctx.is_empty() && anchor_ctx == hunk_ctx {
            return RelocationResult::Relocated {
                new_hunk_index: hunk_idx,
                new_line_start: hunk.new_start,
                new_line_end: None,
            };
        }
    }

    RelocationResult::Lost
}

fn extract_hunk_context(header: &str) -> &str {
    header.split_once(" @@ ").map_or("", |(_, context)| context)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diff::{DiffFile, DiffHunk, DiffLine, LineType};
    use crate::status::FileStatus;

    fn make_file(hunks: Vec<DiffHunk>) -> DiffFile {
        DiffFile {
            path: "test.rs".to_string(),
            status: FileStatus::Modified,
            hunks,
            adds: 0,
            dels: 0,
            compacted: false,
            raw_hunk_count: 0,
            similarity: None,
        }
    }

    fn make_hunk(header: &str, lines: Vec<DiffLine>) -> DiffHunk {
        DiffHunk {
            header: header.to_string(),
            old_start: 1,
            old_count: lines.len(),
            new_start: 1,
            new_count: lines.len(),
            lines,
        }
    }

    fn ctx_line(content: &str, old: usize, new: usize) -> DiffLine {
        DiffLine {
            line_type: LineType::Context,
            content: content.to_string(),
            old_num: Some(old),
            new_num: Some(new),
        }
    }

    fn add_line(content: &str, new: usize) -> DiffLine {
        DiffLine {
            line_type: LineType::Add,
            content: content.to_string(),
            old_num: None,
            new_num: Some(new),
        }
    }

    fn anchor(
        line_start: Option<usize>,
        content: &str,
        before: Vec<&str>,
        after: Vec<&str>,
    ) -> CommentAnchor {
        CommentAnchor {
            hunk_index: Some(0),
            line_start,
            line_end: None,
            side: Side::New,
            line_content: content.to_string(),
            context_before: before.iter().map(|s| s.to_string()).collect(),
            context_after: after.iter().map(|s| s.to_string()).collect(),
            old_line_start: None,
            hunk_header: String::new(),
        }
    }

    #[test]
    fn exact_match_same_position() {
        let file = make_file(vec![make_hunk(
            "@@ -1,3 +1,3 @@",
            vec![
                ctx_line("fn foo() {", 1, 1),
                ctx_line("    let x = 1;", 2, 2),
                ctx_line("}", 3, 3),
            ],
        )]);
        let a = anchor(Some(2), "    let x = 1;", vec!["fn foo() {"], vec!["}"]);
        let result = relocate_comment(&a, &file);
        assert!(matches!(result, RelocationResult::Unchanged));
    }

    #[test]
    fn exact_match_shifted() {
        let file = make_file(vec![make_hunk(
            "@@ -1,5 +1,5 @@",
            vec![
                add_line("// new comment", 1),
                add_line("// another", 2),
                ctx_line("fn foo() {", 3, 3),
                ctx_line("    let x = 1;", 4, 4),
                ctx_line("}", 5, 5),
            ],
        )]);
        let a = anchor(Some(2), "    let x = 1;", vec!["fn foo() {"], vec!["}"]);
        let result = relocate_comment(&a, &file);
        match result {
            RelocationResult::Relocated { new_line_start, .. } => {
                assert_eq!(new_line_start, 4);
            }
            _ => panic!("Expected Relocated"),
        }
    }

    #[test]
    fn content_match_with_context_disambiguation() {
        let file = make_file(vec![make_hunk(
            "@@ -1,8 +1,8 @@",
            vec![
                ctx_line("fn bar() {", 1, 1),
                ctx_line("    x()", 2, 2),
                ctx_line("}", 3, 3),
                ctx_line("fn foo() {", 4, 4),
                ctx_line("    let x = 1;", 5, 5),
                ctx_line("}", 6, 6),
                ctx_line("fn baz() {", 7, 7),
                ctx_line("}", 8, 8),
            ],
        )]);
        let a = anchor(Some(6), "}", vec!["    let x = 1;"], vec!["fn baz() {"]);
        let result = relocate_comment(&a, &file);
        match result {
            RelocationResult::Unchanged => {}
            RelocationResult::Relocated { new_line_start, .. } => {
                assert_eq!(new_line_start, 6);
            }
            other => panic!("Should not be {other:?}"),
        }
    }

    #[test]
    fn line_deleted() {
        let file = make_file(vec![make_hunk(
            "@@ -1,2 +1,2 @@",
            vec![ctx_line("fn foo() {", 1, 1), ctx_line("}", 2, 2)],
        )]);
        let a = anchor(Some(3), "    let x = 1;", vec!["fn foo() {"], vec!["}"]);
        let result = relocate_comment(&a, &file);
        assert!(matches!(result, RelocationResult::Lost));
    }

    #[test]
    fn fuzzy_context_match() {
        let file = make_file(vec![make_hunk(
            "@@ -1,3 +1,3 @@",
            vec![
                ctx_line("fn foo() {", 1, 1),
                ctx_line("    let x = 2;", 2, 2),
                ctx_line("}", 3, 3),
            ],
        )]);
        let a = anchor(Some(2), "    let x = 1;", vec!["fn foo() {"], vec!["}"]);
        let result = relocate_comment(&a, &file);
        match result {
            RelocationResult::Relocated { new_line_start, .. } => {
                assert_eq!(new_line_start, 2);
            }
            other => panic!("Should have found via fuzzy context, got {other:?}"),
        }
    }

    #[test]
    fn hunk_level_relocated() {
        let file = make_file(vec![
            make_hunk(
                "@@ -1,3 +1,3 @@ fn first()",
                vec![ctx_line("fn first() {", 1, 1), ctx_line("}", 2, 2)],
            ),
            make_hunk(
                "@@ -10,3 +10,3 @@ fn target()",
                vec![ctx_line("fn target() {", 10, 10), ctx_line("}", 11, 11)],
            ),
        ]);

        let a = CommentAnchor {
            hunk_index: Some(0),
            line_start: None,
            line_end: None,
            side: Side::New,
            line_content: String::new(),
            context_before: vec![],
            context_after: vec![],
            old_line_start: None,
            hunk_header: "@@ -10,3 +10,3 @@ fn target()".to_string(),
        };
        let result = relocate_comment(&a, &file);
        match result {
            RelocationResult::Relocated { new_hunk_index, .. } => {
                assert_eq!(new_hunk_index, 1);
            }
            _ => panic!("Expected Relocated to hunk index 1"),
        }
    }

    #[test]
    fn no_context_fallback() {
        let file = make_file(vec![make_hunk(
            "@@ -1,3 +3,3 @@",
            vec![
                ctx_line("fn foo() {", 3, 3),
                ctx_line("    let x = 1;", 4, 4),
                ctx_line("}", 5, 5),
            ],
        )]);
        let a = anchor(Some(4), "    let x = 1;", vec![], vec![]);
        let result = relocate_comment(&a, &file);
        assert!(matches!(result, RelocationResult::Unchanged));
    }

    #[test]
    fn already_relocated_skipped() {
        let file = make_file(vec![make_hunk(
            "@@ -1,3 +1,3 @@",
            vec![
                ctx_line("fn foo() {", 1, 1),
                ctx_line("    let x = 1;", 2, 2),
                ctx_line("}", 3, 3),
            ],
        )]);
        let a = anchor(Some(2), "    let x = 1;", vec!["fn foo() {"], vec!["}"]);
        let r1 = relocate_comment(&a, &file);
        let r2 = relocate_comment(&a, &file);
        assert!(matches!(r1, RelocationResult::Unchanged));
        assert!(matches!(r2, RelocationResult::Unchanged));
    }

    #[test]
    fn pass3_fuzzy_rejects_distant_weak_match() {
        let mut lines = Vec::new();
        for i in 0..100usize {
            let content = if i % 10 == 0 {
                "  item: value".to_string()
            } else {
                format!("  field{}: {}", i, i)
            };
            lines.push(ctx_line(&content, i + 1, i + 1));
        }
        let file = make_file(vec![make_hunk("@@ -1,100 +1,100 @@", lines)]);

        let near_anchor = CommentAnchor {
            hunk_index: Some(0),
            line_start: Some(5),
            line_end: None,
            side: Side::New,
            line_content: "  DELETED_LINE".to_string(),
            context_before: vec!["  item: value".to_string()],
            context_after: vec![],
            old_line_start: Some(5),
            hunk_header: "@@ -1,100 +1,100 @@".to_string(),
        };
        let near_result = relocate_comment(&near_anchor, &file);
        assert!(
            matches!(near_result, RelocationResult::Relocated { .. }),
            "expected Relocated for near match but got Lost"
        );

        let far_anchor = CommentAnchor {
            hunk_index: Some(0),
            line_start: Some(5),
            line_end: None,
            side: Side::New,
            line_content: "  DELETED_LINE".to_string(),
            context_before: vec!["  field90: 90".to_string()],
            context_after: vec![],
            old_line_start: Some(5),
            hunk_header: "@@ -1,100 +1,100 @@".to_string(),
        };
        let far_result = relocate_comment(&far_anchor, &file);
        assert!(
            matches!(far_result, RelocationResult::Lost),
            "expected Lost for distant weak match but got Relocated"
        );
    }

    fn del_line(content: &str, old: usize) -> DiffLine {
        DiffLine {
            line_type: LineType::Delete,
            content: content.to_string(),
            old_num: Some(old),
            new_num: None,
        }
    }

    fn left_anchor(line: usize, content: &str) -> CommentAnchor {
        CommentAnchor {
            hunk_index: Some(0),
            line_start: Some(line),
            line_end: None,
            side: Side::Old,
            line_content: content.to_string(),
            context_before: Vec::new(),
            context_after: Vec::new(),
            old_line_start: Some(line),
            hunk_header: String::new(),
        }
    }

    #[test]
    fn left_anchor_on_an_unchanged_deleted_line_is_unchanged() {
        let file = make_file(vec![make_hunk(
            "@@ -4,3 +4,3 @@",
            vec![
                ctx_line("fn foo() {", 4, 4),
                del_line("    old_body();", 5),
                add_line("    new_body();", 5),
                ctx_line("}", 6, 6),
            ],
        )]);
        let result = relocate_comment(&left_anchor(5, "    old_body();"), &file);
        assert_eq!(result, RelocationResult::Unchanged);
    }

    #[test]
    fn left_anchor_follows_a_shift_on_the_old_side() {
        let file = make_file(vec![make_hunk(
            "@@ -7,3 +4,3 @@",
            vec![
                ctx_line("fn foo() {", 7, 4),
                del_line("    old_body();", 8),
                add_line("    new_body();", 5),
                ctx_line("}", 9, 6),
            ],
        )]);
        let result = relocate_comment(&left_anchor(5, "    old_body();"), &file);
        assert_eq!(
            result,
            RelocationResult::Relocated {
                new_hunk_index: 0,
                new_line_start: 8,
                new_line_end: None,
            }
        );
    }

    #[test]
    fn a_right_anchor_never_matches_a_deleted_line() {
        let file = make_file(vec![make_hunk(
            "@@ -4,2 +4,1 @@",
            vec![ctx_line("fn foo() {", 4, 4), del_line("    gone();", 5)],
        )]);
        let a = anchor(Some(5), "    gone();", vec![], vec![]);
        assert_eq!(relocate_comment(&a, &file), RelocationResult::Lost);
    }

    #[test]
    fn relocation_shifts_line_end_by_the_same_delta() {
        let file = make_file(vec![make_hunk(
            "@@ -1,4 +1,9 @@",
            (1..=5)
                .map(|n| add_line(&format!("// inserted {n}"), n))
                .chain([
                    ctx_line("fn foo() {", 1, 6),
                    ctx_line("    let x = 1;", 2, 7),
                    ctx_line("    let y = 2;", 3, 8),
                    ctx_line("}", 4, 9),
                ])
                .collect(),
        )]);
        let mut a = anchor(Some(2), "    let x = 1;", vec![], vec![]);
        a.line_end = Some(4);
        assert_eq!(
            relocate_comment(&a, &file),
            RelocationResult::Relocated {
                new_hunk_index: 0,
                new_line_start: 7,
                new_line_end: Some(9),
            }
        );
    }

    #[test]
    fn a_repeated_line_without_context_is_ambiguous_with_the_nearest_candidate() {
        let file = make_file(vec![make_hunk(
            "@@ -1,6 +1,6 @@",
            vec![
                ctx_line("fn a() {", 1, 1),
                ctx_line("    return None;", 2, 2),
                ctx_line("}", 3, 3),
                ctx_line("fn b() {", 4, 30),
                ctx_line("    return None;", 5, 31),
                ctx_line("}", 6, 32),
            ],
        )]);
        let a = anchor(Some(40), "    return None;", vec![], vec![]);
        assert_eq!(
            relocate_comment(&a, &file),
            RelocationResult::Ambiguous { near: 31 }
        );
    }

    fn five_lines_inserted_above_a_closing_brace() -> DiffFile {
        make_file(vec![make_hunk(
            "@@ -1,7 +1,12 @@",
            vec![
                ctx_line("fn x() {", 1, 1),
                ctx_line("    x1();", 2, 2),
                ctx_line("}", 3, 3),
                add_line("fn y() {", 4),
                add_line("    y1();", 5),
                add_line("}", 6),
                add_line("fn z() {", 7),
                add_line("}", 8),
                ctx_line("fn f() {", 4, 9),
                ctx_line("    f1();", 5, 10),
                ctx_line("}", 6, 11),
                ctx_line("fn g() {", 7, 12),
            ],
        )])
    }

    #[test]
    fn context_moves_a_repeated_line_off_its_stored_number() {
        let file = five_lines_inserted_above_a_closing_brace();
        let mut a = anchor(
            Some(6),
            "}",
            vec!["fn f() {", "    f1();"],
            vec!["fn g() {"],
        );
        a.old_line_start = Some(6);
        assert_eq!(
            relocate_comment(&a, &file),
            RelocationResult::Relocated {
                new_hunk_index: 0,
                new_line_start: 11,
                new_line_end: None,
            }
        );
    }

    #[test]
    fn a_repeated_line_keeps_its_stored_number_when_context_singles_out_nothing() {
        let file = five_lines_inserted_above_a_closing_brace();
        let bare = anchor(Some(6), "}", vec![], vec![]);
        assert_eq!(relocate_comment(&bare, &file), RelocationResult::Unchanged);

        let tied = make_file(vec![make_hunk(
            "@@ -1,6 +1,6 @@",
            vec![
                ctx_line("    f1();", 1, 1),
                ctx_line("}", 2, 2),
                ctx_line("fn g() {", 3, 3),
                ctx_line("    f1();", 4, 4),
                ctx_line("}", 5, 5),
                ctx_line("fn g() {", 6, 6),
            ],
        )]);
        let a = anchor(Some(5), "}", vec!["    f1();"], vec!["fn g() {"]);
        assert_eq!(relocate_comment(&a, &tied), RelocationResult::Unchanged);
    }

    #[test]
    fn context_is_consulted_before_a_repeated_line_is_called_ambiguous() {
        let file = five_lines_inserted_above_a_closing_brace();
        let scored = anchor(
            Some(40),
            "}",
            vec!["fn f() {", "    f1();"],
            vec!["fn g() {"],
        );
        assert_eq!(
            relocate_comment(&scored, &file),
            RelocationResult::Relocated {
                new_hunk_index: 0,
                new_line_start: 11,
                new_line_end: None,
            }
        );

        let edited = make_file(vec![make_hunk(
            "@@ -1,6 +1,6 @@",
            vec![
                ctx_line("fn a() {", 1, 1),
                ctx_line("}", 2, 2),
                ctx_line("fn f() {", 3, 3),
                ctx_line("    f1();", 4, 4),
                add_line("};", 5),
                ctx_line("fn g() {", 6, 6),
                ctx_line("}", 7, 7),
            ],
        )]);
        let fuzzy = anchor(
            Some(40),
            "}",
            vec!["fn f() {", "    f1();"],
            vec!["fn g() {"],
        );
        assert_eq!(
            relocate_comment(&fuzzy, &edited),
            RelocationResult::Relocated {
                new_hunk_index: 0,
                new_line_start: 5,
                new_line_end: None,
            }
        );
    }

    #[test]
    fn a_header_and_nearness_alone_never_single_out_a_repeated_line() {
        let header = "@@ -30,8 +30,8 @@ fn g()";
        let file = make_file(vec![
            make_hunk("@@ -1,3 +1,3 @@", vec![ctx_line("}", 3, 3)]),
            make_hunk(header, vec![ctx_line("}", 34, 35)]),
        ]);
        let mut a = anchor(Some(40), "}", vec!["unrelated();"], vec![]);
        a.hunk_header = header.to_string();
        assert_eq!(
            relocate_comment(&a, &file),
            RelocationResult::Ambiguous { near: 35 }
        );
    }

    #[test]
    fn context_tied_away_from_the_stored_line_is_ambiguous() {
        let file = make_file(vec![make_hunk(
            "@@ -1,8 +1,8 @@",
            vec![
                ctx_line("    f1();", 1, 1),
                ctx_line("}", 2, 2),
                ctx_line("fn g() {", 3, 3),
                ctx_line("    f1();", 4, 4),
                ctx_line("}", 5, 5),
                ctx_line("fn g() {", 6, 6),
                ctx_line("    other();", 7, 7),
                ctx_line("}", 8, 8),
            ],
        )]);
        let a = anchor(Some(8), "}", vec!["    f1();"], vec!["fn g() {"]);
        assert_eq!(
            relocate_comment(&a, &file),
            RelocationResult::Ambiguous { near: 5 }
        );
    }

    fn text_anchor(line: usize, content: &str, before: &[&str], after: &[&str]) -> CommentAnchor {
        CommentAnchor {
            hunk_index: None,
            line_start: Some(line),
            line_end: None,
            side: Side::New,
            line_content: content.to_string(),
            context_before: before.iter().map(|s| s.to_string()).collect(),
            context_after: after.iter().map(|s| s.to_string()).collect(),
            old_line_start: None,
            hunk_header: String::new(),
        }
    }

    const README: &str =
        "# Title\n\nIntro paragraph.\n\n## Setup\n\nRun the installer.\n\n## Usage\n";

    fn readme_anchor() -> CommentAnchor {
        text_anchor(
            7,
            "Run the installer.",
            &["## Setup", ""],
            &["", "## Usage"],
        )
    }

    fn lines(text: &str) -> Vec<&str> {
        text.lines().collect()
    }

    fn with_lines_above(n: usize, text: &str) -> String {
        let mut out = String::new();
        for i in 1..=n {
            out.push_str(&format!("added {i}\n"));
        }
        out.push_str(text);
        out
    }

    #[test]
    fn document_anchor_on_an_unchanged_text_is_same() {
        assert_eq!(
            relocate_in_text(&readme_anchor(), &lines(README)),
            TextMatch::Same
        );
    }

    #[test]
    fn document_anchor_follows_lines_inserted_above_it_in_the_text() {
        for n in [5, 60] {
            let after = with_lines_above(n, README);
            assert_eq!(
                relocate_in_text(&readme_anchor(), &lines(&after)),
                TextMatch::Moved { line: 7 + n }
            );
        }
    }

    #[test]
    fn document_anchor_whose_line_was_edited_is_gone() {
        let after = README.replace("Run the installer.", "Run the new installer.");
        assert_eq!(
            relocate_in_text(&readme_anchor(), &lines(&after)),
            TextMatch::Gone
        );
    }

    #[test]
    fn document_anchor_whose_line_was_deleted_is_gone() {
        let after = README.replace("Run the installer.\n", "");
        assert_eq!(
            relocate_in_text(&readme_anchor(), &lines(&after)),
            TextMatch::Gone
        );
    }

    const BLOCKS: &str = "fn a() {\n    one();\n}\nfn b() {\n    two();\n}\nfn c() {\n}\n";

    #[test]
    fn document_anchor_on_a_repeated_line_follows_its_context() {
        let a = text_anchor(6, "}", &["}", "fn b() {", "    two();"], &["fn c() {"]);
        let after = with_lines_above(5, BLOCKS);
        assert_eq!(
            relocate_in_text(&a, &lines(&after)),
            TextMatch::Moved { line: 11 }
        );
    }

    #[test]
    fn document_anchor_on_a_repeated_line_with_tied_context_is_ambiguous_with_a_near_hint() {
        let twins = "fn a() {\n    x();\n}\nfn a() {\n    x();\n}\nfn a() {\n";
        let a = text_anchor(3, "}", &["fn a() {", "    x();"], &["fn a() {"]);
        let after = with_lines_above(1, twins);
        assert_eq!(
            relocate_in_text(&a, &lines(&after)),
            TextMatch::Ambiguous { near: 4 }
        );
    }

    #[test]
    fn document_anchor_in_a_list_of_identical_lines_does_not_keep_its_old_number() {
        let list = "- item\n- item\n- item\n- item\n- item\n";
        let a = text_anchor(3, "- item", &["- item", "- item"], &["- item", "- item"]);
        let after = format!("- item\n{list}");
        let found = relocate_in_text(&a, &lines(&after));
        assert_ne!(found, TextMatch::Same);
        assert!(matches!(found, TextMatch::Ambiguous { .. }), "{found:?}");
    }

    #[test]
    fn blank_context_lines_do_not_score() {
        let text = "\nx\n\n\nx\n\n";
        let a = text_anchor(2, "x", &[""], &["", ""]);
        assert_eq!(
            relocate_in_text(&a, &lines(text)),
            TextMatch::Ambiguous { near: 2 }
        );
    }
}
