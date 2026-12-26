use std::borrow::Borrow;

use crate::attach::{DiffIndex, DiffLookup};
use crate::diff::{DiffFile, DiffHunk, LineType};
use crate::review::{ErReview, Finding, FixAnchor};

pub const MAX_EXISTING_LINES: usize = 10;
pub const MAX_IMPROVED_LINES: usize = 40;
pub const MAX_FIX_BYTES: usize = 4096;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FixEdit {
    pub path: String,
    pub line_start: usize,
    pub before: Vec<String>,
    pub expected: String,
    pub after: Vec<String>,
    pub replacement: String,
}

pub(crate) fn code_lines(code: &str) -> Vec<&str> {
    code.strip_suffix('\n')
        .unwrap_or(code)
        .split('\n')
        .map(without_cr)
        .collect()
}

fn without_cr(line: &str) -> &str {
    line.strip_suffix('\r').unwrap_or(line)
}

fn offered_lines(finding: &Finding) -> Option<Vec<&str>> {
    let (Some(existing), Some(improved), Some(_)) = (
        finding.existing_code.as_deref(),
        finding.improved_code.as_deref(),
        finding.line_start,
    ) else {
        return None;
    };
    let improved_lines = if improved.is_empty() {
        0
    } else {
        code_lines(improved).len()
    };
    let lines = code_lines(existing);
    let offered = !existing.is_empty()
        && existing.len() <= MAX_FIX_BYTES
        && lines.len() <= MAX_EXISTING_LINES
        && improved.len() <= MAX_FIX_BYTES
        && improved_lines <= MAX_IMPROVED_LINES;
    offered.then_some(lines)
}

pub fn fix_anchor(finding: &Finding, diff: DiffLookup<'_>) -> FixAnchor {
    let Some(existing) = offered_lines(finding) else {
        return FixAnchor::NoFix;
    };
    let Some(start) = finding.placed().and_then(|placed| placed.line_start) else {
        return FixAnchor::Unchecked;
    };
    match diff {
        DiffLookup::NotParsed => FixAnchor::Unchecked,
        DiffLookup::Absent => FixAnchor::Mismatch,
        DiffLookup::Parsed(file) => file
            .hunks
            .iter()
            .find_map(|hunk| compare_in(hunk, start, &existing))
            .unwrap_or(FixAnchor::Unchecked),
    }
}

fn compare_in(hunk: &DiffHunk, start: usize, existing: &[&str]) -> Option<FixAnchor> {
    let mut new_side = hunk
        .lines
        .iter()
        .filter(|line| line.line_type != LineType::Delete)
        .skip_while(|line| line.new_num != Some(start))
        .peekable();
    new_side.peek()?;
    for (number, wanted) in (start..).zip(existing) {
        let Some(line) = new_side.next() else {
            return Some(FixAnchor::Unchecked);
        };
        if line.new_num != Some(number) {
            return Some(FixAnchor::Unchecked);
        }
        if without_cr(&line.content) != *wanted {
            return Some(FixAnchor::Mismatch);
        }
    }
    Some(FixAnchor::Matches)
}

pub fn check_fixes<F: Borrow<DiffFile>>(review: &mut ErReview, files: &[F], lazy: bool) {
    let diff = DiffIndex::new(files, lazy);
    for (path, file_review) in &mut review.files {
        let lookup = diff
            .candidates(path)
            .into_iter()
            .map(|(lookup, _)| lookup)
            .find(|lookup| !matches!(lookup, DiffLookup::Absent))
            .unwrap_or(DiffLookup::Absent);
        for finding in &mut file_review.findings {
            let checked = finding.fix_anchor != FixAnchor::NoFix;
            if checked && matches!(lookup, DiffLookup::NotParsed) {
                continue;
            }
            finding.fix_anchor = fix_anchor(finding, lookup);
        }
    }
}

#[cfg(test)]
mod tests;
