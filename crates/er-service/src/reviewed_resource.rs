use er_core::file_rows::mode_str;
use er_protocol as wire;

use crate::content::TabContent;

pub fn reviewed_version(content: &TabContent) -> u64 {
    content
        .diff
        .revision
        .max(content.reviewed.revision)
        .max(content.mode_revision)
}

pub fn reviewed_resource(content: &TabContent) -> wire::TabReviewed {
    let marks = &content.reviewed.marks;
    let mut paths: Vec<String> = content
        .diff
        .files
        .iter()
        .filter(|file| marks.contains_key(&file.path))
        .map(|file| file.path.clone())
        .collect();
    paths.sort();
    wire::TabReviewed {
        reviewed_count: paths.len() as u64,
        total_count: content.diff.files.len() as u64,
        paths,
        view: content_view(content),
    }
}

pub fn content_view(content: &TabContent) -> wire::PaintedView {
    let tab = &content.tab;
    wire::PaintedView {
        repo_root: tab.repo_root.clone(),
        pr_number: tab.pr_number,
        branch: tab.local_branch_view.clone().unwrap_or_default(),
        mode: mode_str(tab.mode).to_string(),
    }
}

pub fn painted_view_matches(content: &TabContent, view: &wire::PaintedView) -> bool {
    content_view(content) == *view
}
