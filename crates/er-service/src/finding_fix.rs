use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex, PoisonError};

use er_core::diff::LineType;
use er_core::dispositions::DispositionKind;
use er_core::review::{Finding, FixAnchor};
use er_core::tab_identity::DiffMode;
use er_protocol::TaskJob;

use crate::content::TabContent;
use crate::handle::WorkspaceError;
use crate::protocol::{Command, TabContext};
use crate::runs::note::{checked_out, send_note_blocked, tree_busy};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FixEdit {
    pub path: String,
    pub line_start: usize,
    pub before: Vec<String>,
    pub expected: String,
    pub after: Vec<String>,
    pub replacement: String,
}

const NOT_THE_WORKING_TREE: &str =
    "Apply fix works on the unstaged view, whose new side is the working tree.";

pub fn fix_applies(content: &TabContent) -> bool {
    shows_the_working_tree(content)
        && !content.context.is_remote
        && checked_out(content) == Some(content.tab.repo_root.as_str())
}

fn shows_the_working_tree(content: &TabContent) -> bool {
    content.tab.mode == DiffMode::Unstaged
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
    Some((working_path(content, path), line))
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

fn shown_file<'a>(content: &'a TabContent, path: &str) -> Option<&'a er_core::diff::DiffFile> {
    content.diff.files.iter().map(|file| &**file).find(|file| {
        file.path == path
            || matches!(&file.status, er_core::status::FileStatus::Renamed(old) if old == path)
    })
}

pub(crate) fn working_path<'a>(content: &'a TabContent, path: &'a str) -> &'a str {
    shown_file(content, path).map_or(path, |file| file.path.as_str())
}

fn hunk_context(
    content: &TabContent,
    path: &str,
    line_start: usize,
    lines: usize,
) -> Option<(Vec<String>, Vec<String>)> {
    let end = line_start.checked_add(lines)?;
    shown_file(content, path)?.hunks.iter().find_map(|hunk| {
        let new_side: Vec<(usize, &str)> = hunk
            .lines
            .iter()
            .filter(|line| line.line_type != LineType::Delete)
            .filter_map(|line| Some((line.new_num?, line.content.as_str())))
            .collect();
        let at = new_side
            .iter()
            .position(|(number, _)| *number == line_start)?;
        let body = |line: &str| line.strip_suffix('\r').unwrap_or(line).to_string();
        let before = new_side[..at]
            .iter()
            .rev()
            .zip((1..line_start).rev())
            .take_while(|((number, _), wanted)| number == wanted)
            .map(|((_, line), _)| body(line))
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        let after = new_side
            .iter()
            .skip_while(|(number, _)| *number < end)
            .zip(end..)
            .take_while(|((number, _), wanted)| number == wanted)
            .map(|((_, line), _)| body(line))
            .collect();
        Some((before, after))
    })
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
    if !shows_the_working_tree(content) {
        return Err(NOT_THE_WORKING_TREE.to_string());
    }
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
    let (before, after) = hunk_context(
        content,
        path,
        line_start,
        expected
            .strip_suffix('\n')
            .unwrap_or(expected)
            .split('\n')
            .count(),
    )
    .ok_or("This finding's fix is not in the diff, so it cannot be applied.")?;
    Ok(Command::ApplyFindingFix {
        context: content.context.clone(),
        finding_id,
        edit: FixEdit {
            path: working_path(content, path).to_string(),
            line_start,
            before,
            expected: expected.to_string(),
            after,
            replacement: replacement.to_string(),
        },
    })
}

static REPO_LOCKS: LazyLock<Mutex<HashMap<String, Arc<Mutex<()>>>>> = LazyLock::new(Mutex::default);

fn holding_repo<T>(repo_root: &str, f: impl FnOnce() -> T) -> T {
    let lock = {
        let mut locks = REPO_LOCKS.lock().unwrap_or_else(PoisonError::into_inner);
        Arc::clone(locks.entry(repo_root.to_string()).or_default())
    };
    let _held = lock.lock().unwrap_or_else(PoisonError::into_inner);
    f()
}

pub(crate) fn apply(
    ctx: &TabContext,
    finding_id: &str,
    edit: &FixEdit,
    live_rows: impl FnOnce() -> Vec<TaskJob>,
) -> Result<(), WorkspaceError> {
    holding_repo(&ctx.repo_root, || {
        if let Some(busy) = tree_busy(&live_rows(), &ctx.er_dir) {
            return Err(WorkspaceError::Failed(busy));
        }
        er_git::replace_worktree_lines(
            &ctx.repo_root,
            &edit.path,
            &er_git::LineEdit {
                line_start: edit.line_start,
                before: &edit.before,
                expected: &edit.expected,
                after: &edit.after,
                replacement: &edit.replacement,
            },
        )
        .map_err(|error| WorkspaceError::Failed(format!("{error:#}")))
    })?;
    crate::finding_writes::dismiss_finding(ctx, finding_id, DispositionKind::Fixed, None).map_err(
        |error| WorkspaceError::Failed(format!("The fix was applied, but not recorded: {error}")),
    )
}
