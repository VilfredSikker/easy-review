use er_core::dispositions::DispositionKind;
use er_core::review::{Finding, FixAnchor};
use er_protocol::TaskJob;

use crate::content::TabContent;
use crate::handle::WorkspaceError;
use crate::protocol::{Command, TabContext};
use crate::runs::note::{checked_out, send_note_blocked, tree_busy};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FixEdit {
    pub path: String,
    pub line_start: usize,
    pub expected: String,
    pub replacement: String,
}

pub fn fix_applies(content: &TabContent) -> bool {
    !content.context.is_remote && checked_out(content) == Some(content.tab.repo_root.as_str())
}

pub fn matching_fix(finding: &Finding) -> Option<(&str, &str)> {
    (finding.fix_anchor == FixAnchor::Matches)
        .then(|| {
            finding
                .existing_code
                .as_deref()
                .zip(finding.improved_code.as_deref())
        })
        .flatten()
}

pub fn applicable_fix<'a>(content: &'a TabContent, finding_id: &str) -> Option<(&'a str, usize)> {
    if !fix_applies(content) {
        return None;
    }
    let (path, finding) = find(content, finding_id)?;
    matching_fix(finding)?;
    let line = finding.placed()?.line_start?;
    Some((path, line))
}

fn find<'a>(content: &'a TabContent, finding_id: &str) -> Option<(&'a str, &'a Finding)> {
    content
        .ai
        .state
        .review
        .as_ref()?
        .files
        .iter()
        .find_map(|(path, file)| {
            file.findings
                .iter()
                .find(|finding| finding.id == finding_id)
                .map(|finding| (path.as_str(), finding))
        })
}

fn working_path(content: &TabContent, path: &str) -> String {
    let shown = content.diff.files.iter().find(|file| {
        file.path == path
            || matches!(&file.status, er_core::status::FileStatus::Renamed(old) if old == path)
    });
    shown.map_or(path, |file| file.path.as_str()).to_string()
}

pub fn apply_command(
    content: &TabContent,
    rows: &[TaskJob],
    finding_id: String,
) -> Result<Command, String> {
    let (path, finding) =
        find(content, &finding_id).ok_or_else(|| format!("Finding not found: {finding_id}"))?;
    let (expected, replacement) = matching_fix(finding)
        .ok_or("This finding's fix does not match the code, so it cannot be applied.")?;
    send_note_blocked(
        "Apply fix",
        content.context.is_remote,
        checked_out(content),
        &content.tab.repo_root,
    )?;
    if let Some(busy) = tree_busy(rows, &content.context.er_dir) {
        return Err(busy);
    }
    let line_start = finding
        .placed()
        .and_then(|placed| placed.line_start)
        .ok_or("This finding has no line to apply its fix at.")?;
    Ok(Command::ApplyFindingFix {
        context: content.context.clone(),
        finding_id,
        edit: FixEdit {
            path: working_path(content, path),
            line_start,
            expected: expected.to_string(),
            replacement: replacement.to_string(),
        },
    })
}

pub(crate) fn apply(
    ctx: &TabContext,
    finding_id: &str,
    edit: &FixEdit,
) -> Result<(), WorkspaceError> {
    er_git::replace_worktree_lines(
        &ctx.repo_root,
        &edit.path,
        edit.line_start,
        &edit.expected,
        &edit.replacement,
    )
    .map_err(|error| WorkspaceError::Failed(format!("{error:#}")))?;
    crate::finding_writes::dismiss_finding(ctx, finding_id, DispositionKind::Fixed, None)
}
