use crate::diff::{DiffFile, LineType};

pub struct CommentAnchor {
    pub hunk_index: Option<usize>,
    pub line_start: Option<usize>,
    pub line_content: String,
    pub context_before: Vec<String>,
    pub context_after: Vec<String>,
    pub old_line_start: Option<usize>,
    pub hunk_header: String,
}

pub enum RelocationResult {
    Unchanged,
    Relocated {
        new_hunk_index: usize,
        new_line_start: usize,
    },
    Lost,
}

pub fn relocate_comment(anchor: &CommentAnchor, diff_file: &DiffFile) -> RelocationResult {
    if anchor.line_start.is_none() {
        return relocate_hunk_level(anchor, diff_file);
    }

    if let Some(result) = pass1_exact(anchor, diff_file) {
        return result;
    }

    if let Some(result) = pass2_scored(anchor, diff_file) {
        return result;
    }

    if let Some(result) = pass3_fuzzy(anchor, diff_file) {
        return result;
    }

    RelocationResult::Lost
}

fn pass1_exact(anchor: &CommentAnchor, diff_file: &DiffFile) -> Option<RelocationResult> {
    let target_line = anchor.line_start?;

    let mut matches: Vec<(usize, usize)> = Vec::new();

    for (hunk_idx, hunk) in diff_file.hunks.iter().enumerate() {
        for dl in &hunk.lines {
            if dl.line_type == LineType::Delete {
                continue;
            }
            if dl.content != anchor.line_content {
                continue;
            }
            if let Some(new_num) = dl.new_num {
                if new_num == target_line {
                    return Some(RelocationResult::Unchanged);
                }
                matches.push((hunk_idx, new_num));
            }
        }
    }

    // Only return Relocated from pass1 if the content is unique
    if matches.len() == 1 {
        Some(RelocationResult::Relocated {
            new_hunk_index: matches[0].0,
            new_line_start: matches[0].1,
        })
    } else {
        None
    }
}

fn pass2_scored(anchor: &CommentAnchor, diff_file: &DiffFile) -> Option<RelocationResult> {
    let target_line = anchor.line_start?;
    let mut best_score = 2i32;
    let mut best: Option<(usize, usize)> = None;

    for (hunk_idx, hunk) in diff_file.hunks.iter().enumerate() {
        for (line_idx, dl) in hunk.lines.iter().enumerate() {
            if dl.line_type == LineType::Delete {
                continue;
            }
            if dl.content != anchor.line_content {
                continue;
            }
            let new_num = match dl.new_num {
                Some(n) => n,
                None => continue,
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

            if let (Some(anchor_old), Some(dl_old)) = (anchor.old_line_start, dl.old_num) {
                if anchor_old == dl_old {
                    score += 2;
                }
            }

            if !anchor.hunk_header.is_empty() && hunk.header == anchor.hunk_header {
                score += 1;
            }

            let dist = (new_num as i64 - target_line as i64).unsigned_abs() as usize;
            if dist <= 10 {
                score += 1;
            }

            if score > best_score {
                best_score = score;
                best = Some((hunk_idx, new_num));
            }
        }
    }

    best.map(|(hunk_idx, new_line_start)| RelocationResult::Relocated {
        new_hunk_index: hunk_idx,
        new_line_start,
    })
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
            if dl.line_type == LineType::Delete {
                continue;
            }
            let new_num = match dl.new_num {
                Some(n) => n,
                None => continue,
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
                best = Some((hunk_idx, new_num));
            }
        }
    }

    if let Some((best_hunk_idx, best_line)) = best {
        // Proximity guard: a match that only barely meets the threshold is likely a false
        // positive in files with repetitive structure (JSON, YAML, protobuf). If the best
        // candidate is more than 50 lines away and only matched the minimum required context
        // lines, treat it as Lost rather than silently attaching to the wrong location.
        if let Some(original_line) = anchor.line_start {
            let distance = (best_line as isize - original_line as isize).unsigned_abs();
            if distance > 50 && best_score <= min_required {
                return Some(RelocationResult::Lost);
            }
        }

        Some(RelocationResult::Relocated {
            new_hunk_index: best_hunk_idx,
            new_line_start: best_line,
        })
    } else {
        None
    }
}

fn relocate_hunk_level(anchor: &CommentAnchor, diff_file: &DiffFile) -> RelocationResult {
    if anchor.hunk_header.is_empty() {
        // No header to verify identity — can't confirm the hunk at the same index is the same one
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
            RelocationResult::Lost => panic!("Should not be Lost"),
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
            RelocationResult::Lost => panic!("Should have found via fuzzy context"),
            RelocationResult::Unchanged => panic!("Content differs, cannot be Unchanged"),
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
}
