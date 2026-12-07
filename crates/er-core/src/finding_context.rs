use crate::annotations::line_anchor_at;
use crate::diff::parse::parse_diff;
use crate::diff::{DiffFile, LineType};
use crate::review::Finding;

pub fn stamp_findings<'a>(
    files: impl IntoIterator<Item = (&'a String, &'a mut Vec<Finding>)>,
    raw_diff: &str,
) {
    let diff = parse_diff(raw_diff);
    for (path, findings) in files {
        let Some(file) = diff.iter().find(|file| file.path == *path) else {
            continue;
        };
        for finding in findings {
            stamp_finding(finding, file);
        }
    }
}

pub fn stamp_finding(finding: &mut Finding, file: &DiffFile) {
    let Some(line) = finding.line_start else {
        return;
    };
    let Some(hunk) = hunk_holding(file, finding.hunk_index, line) else {
        return;
    };
    let anchor = line_anchor_at(Some(file), hunk, Some(line), Some("RIGHT"));
    if finding.line_content.is_empty() {
        finding.line_content.clone_from(&anchor.line_content);
    }
    if finding.line_content != anchor.line_content {
        return;
    }
    finding.context_before = anchor.context_before;
    finding.context_after = anchor.context_after;
}

fn hunk_holding(file: &DiffFile, preferred: Option<usize>, line: usize) -> Option<usize> {
    let holds = |idx: usize| {
        file.hunks.get(idx).is_some_and(|hunk| {
            hunk.lines.iter().any(|dl| {
                matches!(dl.line_type, LineType::Add | LineType::Context)
                    && dl.new_num == Some(line)
            })
        })
    };
    preferred
        .filter(|&idx| holds(idx))
        .or_else(|| (0..file.hunks.len()).find(|&idx| holds(idx)))
}

#[cfg(test)]
mod tests;
