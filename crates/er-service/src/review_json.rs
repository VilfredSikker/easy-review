//! `review_json(tab)`: the tab's review as the reviewer sees it, from the AI
//! section its workspace loaded, so the copy matches the display and no
//! front end reads the bucket itself.

use er_core::ai_state::project_visible_findings;
use er_core::review::{ErFileReview, Finding};

use crate::content::TabContent;

/// The loaded review as pretty JSON with the rows the display hides
/// collapsed; active, resolved and dropped rows all stay. None when the tab's
/// bucket holds no review.
pub fn review_json_resource(content: &TabContent) -> Result<Option<String>, String> {
    let ai = &content.ai.state;
    let Some(review) = ai.review.as_ref() else {
        return Ok(None);
    };
    let mut visible = review.clone();
    visible.files = review
        .files
        .iter()
        .map(|(path, file)| {
            let rows = project_visible_findings(
                file.findings.iter().map(|finding| (path.as_str(), finding)),
                &ai.arbiter_graded_keys,
            );
            let file = ErFileReview {
                risk: file.risk,
                risk_reason: file.risk_reason.clone(),
                summary: file.summary.clone(),
                findings: rows
                    .into_iter()
                    .map(|(_, row)| at_checked_line(row))
                    .collect(),
            };
            (path.clone(), file)
        })
        .collect();
    serde_json::to_string_pretty(&visible)
        .map(Some)
        .map_err(|e| e.to_string())
}

// ADR 0142
fn at_checked_line(row: &Finding) -> Finding {
    let mut row = row.clone();
    if row.checked_line.is_some() {
        let hunk_index = row.current_hunk();
        (row.line_start, row.line_end) = row.current_lines();
        row.hunk_index = hunk_index;
    }
    row
}
