use crate::annotations::line_anchor_at;
use crate::diff::parse::parse_diff;
use crate::diff::{DiffFile, LineType};
use crate::review::Finding;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct AnchorText {
    pub line_start: usize,
    pub line_content: String,
    #[serde(default)]
    pub context_before: Vec<String>,
    #[serde(default)]
    pub context_after: Vec<String>,
}

// ADR 0142
pub fn anchor_at(file: &DiffFile, line: usize) -> Option<AnchorText> {
    let hunk = hunk_holding(file, line)?;
    let anchor = line_anchor_at(Some(file), hunk, Some(line), None, Some("RIGHT"));
    (!anchor.line_content.is_empty()).then_some(AnchorText {
        line_start: line,
        line_content: anchor.line_content,
        context_before: anchor.context_before,
        context_after: anchor.context_after,
    })
}

pub fn stamp_findings<'a>(
    files: impl IntoIterator<Item = (&'a String, &'a mut Vec<Finding>)>,
    raw_diff: &str,
) {
    let diff = parse_diff(raw_diff);
    for (path, findings) in files {
        let file = diff.iter().find(|file| file.path == *path);
        for finding in findings {
            match file {
                Some(file) => stamp_finding(finding, file),
                None => clear_context(finding),
            }
        }
    }
}

pub fn stamp_finding(finding: &mut Finding, file: &DiffFile) {
    clear_context(finding);
    let Some(line) = finding.line_start else {
        return;
    };
    let Some(hunk) = hunk_holding(file, line) else {
        return;
    };
    let anchor = line_anchor_at(Some(file), hunk, Some(line), None, Some("RIGHT"));
    if finding.line_content.is_empty() {
        finding.line_content.clone_from(&anchor.line_content);
    }
    if finding.line_content != anchor.line_content {
        return;
    }
    finding.context_before = anchor.context_before;
    finding.context_after = anchor.context_after;
}

fn clear_context(finding: &mut Finding) {
    finding.context_before.clear();
    finding.context_after.clear();
}

pub(crate) fn hunk_holding(file: &DiffFile, line: usize) -> Option<usize> {
    file.hunks.iter().position(|hunk| {
        hunk.lines.iter().any(|dl| {
            matches!(dl.line_type, LineType::Add | LineType::Context) && dl.new_num == Some(line)
        })
    })
}

#[cfg(test)]
mod tests;
