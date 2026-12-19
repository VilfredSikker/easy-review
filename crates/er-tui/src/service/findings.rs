//! The findings: Ctrl+j/k across the files, the File panel's j/k and
//! Enter, the AI Summary panel's keys and its checklist toggle, and the reply
//! on a focused finding. All of it reads the published AI state; the
//! checklist toggle and the reply go to the actor of the tab they were
//! pressed on.
//!
//! Both finding steps skip a finding the Gate hides: Ctrl+j/k
//! keeps the findings that pass `Finding::passes`, and the panel's j/k steps
//! through the rows the File panel draws.

use std::collections::HashSet;

use er_service::front_end::ai::{
    detached_items, AiState, AnnotationKind, DetachedItem, DispositionKind, Place, Placement,
    ReviewFocus,
};
use er_service::front_end::git::{shows_whole_file, DiffFile, DEFAULT_CONTEXT_LINES, FULL_CONTEXT};
use er_service::front_end::tab_identity::DiffMode;
use er_service::front_end::TabKey;
use er_service::{Command, TabContent};
use tui_textarea::TextArea;

use super::threads::Focus;
use super::tui_view::{is_stub, TabViewState};
use crate::input::keys::AiSummaryAction;
use crate::ui::panel::{on_file, reason_label};

/// Ctrl+j/k: moves the focus to the next or previous finding in the diff's
/// files that pass the Gate, wrapping, and selects its file and line.
/// Answers the file it newly selected.
pub fn jump(state: &mut TabViewState, content: &TabContent, forward: bool) -> Option<usize> {
    let ai = &content.ai.state;
    let files = &content.diff.files;
    let paths: HashSet<&str> = files.iter().map(|file| file.path.as_str()).collect();
    let all: Vec<_> = ai
        .all_findings_ordered()
        .into_iter()
        .filter(|(path, _, _, id)| paths.contains(path.as_str()) && passes(ai, state, path, id))
        .collect();
    let last = all.len().checked_sub(1)?;
    let current = files
        .get(state.selected_file)
        .map(|file| file.path.as_str());
    let hunk = state.current_hunk;
    let at = state
        .focused_finding_id
        .as_ref()
        .and_then(|id| all.iter().position(|finding| &finding.3 == id))
        .filter(|&at| current == Some(all[at].0.as_str()))
        .or_else(|| {
            let current = current?;
            if forward {
                all.iter().position(|(path, at, _, _)| {
                    path.as_str() > current || (path == current && at.unwrap_or(0) >= hunk)
                })
            } else {
                all.iter().rposition(|(path, at, _, _)| {
                    path.as_str() < current || (path == current && at.unwrap_or(0) <= hunk)
                })
            }
        });
    let next = match (at, forward) {
        (Some(at), true) if at < last => at + 1,
        (Some(_) | None, true) => 0,
        (Some(at), false) if at > 0 => at - 1,
        (Some(_) | None, false) => last,
    };
    let (path, hunk, _, id) = &all[next];
    state.focused_finding_id = Some(id.clone());
    state.focused_comment_id = None;
    let mut newly = None;
    if current != Some(path.as_str()) {
        let idx = files.iter().position(|file| &file.path == path)?;
        state.selected_file = idx;
        state.current_hunk = hunk.unwrap_or(0);
        state.current_line = None;
        state.diff_scroll = 0;
        state.h_scroll = 0;
        newly = Some(idx);
    } else if let Some(hunk) = hunk {
        state.current_hunk = *hunk;
        state.current_line = None;
    }
    let file = files.get(state.selected_file).map(|file| &**file);
    if file.is_some_and(is_stub) {
        state.place_on_parse = Some(state.selected_file);
    } else {
        place(state, ai, file);
    }
    newly
}

fn passes(ai: &AiState, state: &TabViewState, path: &str, id: &str) -> bool {
    ai.file_review(path)
        .and_then(|review| review.findings.iter().find(|finding| finding.id == id))
        .is_some_and(|finding| finding.passes(&state.layers))
}

fn place(state: &mut TabViewState, ai: &AiState, file: Option<&DiffFile>) {
    let finding = file
        .zip(state.focused_finding_id.as_deref())
        .and_then(|(file, id)| {
            let review = ai.file_review(&file.path)?;
            review.findings.iter().find(|finding| finding.id == id)
        });
    let hunk = file.and_then(|file| file.hunks.get(state.current_hunk));
    if let (Some(finding), Some(hunk)) = (finding, hunk) {
        match finding.line_start {
            Some(start) => {
                if let Some(at) = hunk.lines.iter().position(|l| l.new_num == Some(start)) {
                    state.current_line = Some(at);
                }
            }
            None => state.current_line = Some(hunk.lines.len().saturating_sub(1)),
        }
    }
    state.scroll_to_cursor(file);
}

pub fn place_if_parsed(state: &mut TabViewState, content: &TabContent) {
    let Some(at) = state.place_on_parse else {
        return;
    };
    // The selection moved on before the parse: the placement is dropped.
    if at != state.selected_file {
        state.place_on_parse = None;
        return;
    }
    let file = content.diff.files.get(at);
    if file.is_some_and(|file| !is_stub(file)) {
        state.place_on_parse = None;
        place(state, &content.ai.state, file.map(|file| &**file));
    }
}

#[derive(Default)]
pub struct DetachedRows {
    built_for: Option<u64>,
    arrived: bool,
    pub items: Vec<DetachedItem>,
}

impl DetachedRows {
    pub fn follow(&mut self, content: &TabContent) {
        if self.built_for == Some(content.ai.revision) {
            return;
        }
        self.built_for = Some(content.ai.revision);
        let was_empty = self.items.is_empty();
        self.items = detached_items(&content.ai.state);
        self.arrived |= was_empty && !self.items.is_empty();
    }
}

fn focus_item(state: &mut TabViewState, kind: AnnotationKind, id: &str) {
    if kind == AnnotationKind::Finding {
        state.focused_finding_id = Some(id.to_string());
        state.focused_comment_id = None;
    } else {
        state.focused_comment_id = Some(id.to_string());
        state.focused_finding_id = None;
    }
}

fn focus_detached_row(state: &mut TabViewState) {
    if state.review_focus != ReviewFocus::Detached {
        return;
    }
    if let Some(item) = state.detached.items.get(state.review_cursor) {
        let (kind, id) = (item.kind, item.id.clone());
        focus_item(state, kind, &id);
    }
}

pub fn follow(state: &mut TabViewState, content: &TabContent) {
    state.detached.follow(content);
    if state.panel_focus && state.panel == Some(er_service::front_end::ai::PanelContent::AiSummary)
    {
        focus_detached_row(state);
    }
    let revision = content.ai.revision;
    if state.findings_followed == Some(revision) {
        return;
    }
    state.findings_followed = Some(revision);
    let arrived = std::mem::take(&mut state.detached.arrived);
    if state.detached.items.is_empty() && state.review_focus == ReviewFocus::Detached {
        state.review_focus = ReviewFocus::Files;
        state.review_cursor = 0;
        state.focused_comment_id = None;
        state.focused_finding_id = None;
    } else if !state.detached.items.is_empty() && (arrived || !content.ai.state.has_data()) {
        state.review_focus = ReviewFocus::Detached;
        state.review_cursor = 0;
    }
    let ai = &content.ai.state;
    let present = |id: &String| {
        ai.review.as_ref().is_some_and(|review| {
            review
                .files
                .values()
                .any(|file| file.findings.iter().any(|finding| &finding.id == id))
        })
    };
    if !state.focused_finding_id.as_ref().is_some_and(present) {
        state.focused_finding_id = None;
    }
    let count = item_count(state, ai);
    state.review_cursor = state.review_cursor.min(count.saturating_sub(1));
}

pub fn step_panel(state: &mut TabViewState, content: &TabContent, forward: bool) {
    let Some(file) = content.diff.files.get(state.selected_file) else {
        return;
    };
    state.detached.follow(content);
    let ai = &content.ai.state;
    let drawn: Vec<(AnnotationKind, String)> = state
        .detached
        .items
        .iter()
        .filter(|item| on_file(ai, item, &file.path))
        .map(|item| (item.kind, item.id.clone()))
        .chain(
            crate::ui::panel::drawn_file_findings(ai, &state.layers, &file.path)
                .into_iter()
                .map(|finding| (AnnotationKind::Finding, finding.id.clone())),
        )
        .collect();
    let Some(last) = drawn.len().checked_sub(1) else {
        return;
    };
    let at = drawn.iter().position(|(kind, id)| {
        let focused = if *kind == AnnotationKind::Finding {
            &state.focused_finding_id
        } else {
            &state.focused_comment_id
        };
        focused.as_ref() == Some(id)
    });
    let next = match (at, forward) {
        (Some(at), true) if at < last => at + 1,
        (Some(_) | None, true) => 0,
        (Some(at), false) => at.checked_sub(1).unwrap_or(last),
        (None, false) => last,
    };
    let (kind, id) = &drawn[next];
    focus_item(state, *kind, id);
}

pub enum Focused {
    Done,
    Notice(String),
    Widen {
        command: Box<Command>,
        notice: String,
    },
}

fn outside_notice(line: Option<usize>) -> String {
    let line = line.map_or_else(|| "?".to_string(), |line| line.to_string());
    format!("Line {line} is outside the diff — open in editor to view")
}

pub fn jump_to_focused(key: TabKey, state: &mut TabViewState, content: &TabContent) -> Focused {
    let Some(id) = state.focused_finding_id.as_deref() else {
        return detached_comment_notice(state);
    };
    let Some(file) = content.diff.files.get(state.selected_file) else {
        return Focused::Done;
    };
    let finding = content
        .ai
        .state
        .file_review(&file.path)
        .and_then(|review| review.findings.iter().find(|finding| finding.id == id));
    let Some(finding) = finding else {
        return Focused::Done;
    };
    state.panel_focus = false;
    let at = match finding.place {
        Place::Detached { reason } => {
            return Focused::Notice(format!(
                "Could not reattach: {} — x to resolve or dismiss",
                reason_label(reason)
            ))
        }
        Place::OutsideHunks { line_start } => Some(Placement {
            hunk_index: None,
            line_start: Some(line_start),
            line_end: None,
        }),
        _ => finding.placed(),
    };
    let (hunk, start) = at.map_or((None, None), |at| (at.hunk_index, at.line_start));
    let found = start.and_then(|start| {
        let holds = |idx: &usize| {
            file.hunks[*idx]
                .lines
                .iter()
                .position(|line| line.new_num == Some(start))
                .map(|line| (*idx, line))
        };
        hunk.filter(|hunk| *hunk < file.hunks.len())
            .and_then(|hunk| holds(&hunk))
            .or_else(|| (0..file.hunks.len()).find_map(|idx| holds(&idx)))
    });
    match (start, found, hunk) {
        (Some(_), Some((hunk, line)), _) => {
            state.current_hunk = hunk;
            state.current_line = Some(line);
        }
        (None, _, Some(hunk)) if hunk < file.hunks.len() => {
            state.current_hunk = hunk;
            state.current_line = Some(file.hunks[hunk].lines.len().saturating_sub(1));
        }
        (None, _, None) => {
            state.current_line = file
                .hunks
                .first()
                .map(|hunk| hunk.lines.len().saturating_sub(1));
        }
        (Some(line), None, _) if matches!(finding.place, Place::OutsideHunks { .. }) => {
            return widen(key, state, content, file, line)
        }
        _ => return Focused::Notice(outside_notice(start)),
    }
    state.scroll_to_cursor(Some(file));
    Focused::Done
}

fn detached_comment_notice(state: &mut TabViewState) -> Focused {
    let Some(id) = state.focused_comment_id.as_deref() else {
        return Focused::Done;
    };
    let item = state
        .detached
        .items
        .iter()
        .find(|item| item.kind != AnnotationKind::Finding && item.id == id);
    let Some(reason) = item.map(|item| item.reason) else {
        return Focused::Done;
    };
    Focused::Notice(format!(
        "Could not reattach: {} — x to close or delete",
        reason_label(reason)
    ))
}

fn widen(
    key: TabKey,
    state: &mut TabViewState,
    content: &TabContent,
    file: &DiffFile,
    line: usize,
) -> Focused {
    if content.tab.identity().is_remote()
        || content.tab.mode == DiffMode::History
        || file.compacted
        || shows_whole_file(file)
    {
        return Focused::Notice(outside_notice(Some(line)));
    }
    let distance = file
        .hunks
        .iter()
        .map(|hunk| {
            let end = hunk.new_start + hunk.new_count.saturating_sub(1);
            hunk.new_start
                .saturating_sub(line)
                .max(line.saturating_sub(end))
        })
        .min();
    let Some(distance) = distance else {
        return Focused::Notice(outside_notice(Some(line)));
    };
    let shown = state
        .context_sent
        .get(&file.path)
        .or_else(|| content.diff.context.get(&file.path))
        .copied()
        .unwrap_or(DEFAULT_CONTEXT_LINES);
    let lines = distance.max(shown + 1).min(FULL_CONTEXT);
    if lines <= shown {
        return Focused::Notice(outside_notice(Some(line)));
    }
    let command = super::context::widen(key, state, &file.path, lines);
    Focused::Widen {
        command: Box::new(command),
        notice: format!("Line {line} is outside the hunks — showing {lines} lines of context"),
    }
}

pub enum Summary {
    Done,
    Notice(String),
    /// Enter selected a file; it may need a parse.
    Jumped {
        index: usize,
        notice: String,
    },
    /// Space on a checklist row: the toggle to send, and whether the row is
    /// checked after it, read from the row at the press.
    Toggle {
        command: Box<Command>,
        checked: bool,
    },
}

pub fn summary_key(
    state: &mut TabViewState,
    content: &TabContent,
    action: AiSummaryAction,
) -> Summary {
    let ai = &content.ai.state;
    state.detached.follow(content);
    match action {
        AiSummaryAction::Next => {
            if state.review_cursor + 1 < item_count(state, ai) {
                state.review_cursor += 1;
            }
            focus_detached_row(state);
        }
        AiSummaryAction::Prev => {
            state.review_cursor = state.review_cursor.saturating_sub(1);
            focus_detached_row(state);
        }
        AiSummaryAction::ToggleFocus => {
            let detached = !state.detached.items.is_empty();
            if state.review_focus == ReviewFocus::Detached {
                state.focused_finding_id = None;
                state.focused_comment_id = None;
            }
            state.review_focus = match state.review_focus {
                ReviewFocus::Detached => ReviewFocus::Files,
                ReviewFocus::Files => ReviewFocus::Checklist,
                ReviewFocus::Checklist if detached => ReviewFocus::Detached,
                ReviewFocus::Checklist => ReviewFocus::Files,
            };
            state.review_cursor = 0;
            let (files, checklist) = section_offsets(ai, state.detached.items.len());
            state.panel_scroll = match state.review_focus {
                ReviewFocus::Detached => 0,
                ReviewFocus::Files => files,
                ReviewFocus::Checklist => checklist,
            };
            focus_detached_row(state);
        }
        AiSummaryAction::ToggleChecklistItem => {
            if state.review_focus != ReviewFocus::Checklist {
                return Summary::Done;
            }
            let index = state.review_cursor;
            let Some(item) = ai.checklist.as_ref().and_then(|list| list.items.get(index)) else {
                return Summary::Done;
            };
            let context = content.context.clone();
            return Summary::Toggle {
                command: Box::new(Command::ToggleChecklistItem { context, index }),
                checked: !item.checked,
            };
        }
        AiSummaryAction::JumpToFile => return jump_to_file(state, content),
        AiSummaryAction::ScrollDown(rows) => {
            state.panel_scroll = state.panel_scroll.saturating_add(rows).min(4096);
        }
        AiSummaryAction::ScrollUp(rows) => {
            state.panel_scroll = state.panel_scroll.saturating_sub(rows);
        }
        AiSummaryAction::Unfocus => state.panel_focus = false,
    }
    Summary::Done
}

pub const fn checklist_notice(checked: bool) -> &'static str {
    if checked {
        "✓ Item checked"
    } else {
        "○ Item unchecked"
    }
}

pub const fn dismissed_notice(kept: bool) -> &'static str {
    if kept {
        "✓ Finding marked fixed"
    } else {
        "Finding dismissed"
    }
}

pub const fn disposition_label(kind: DispositionKind) -> &'static str {
    match kind {
        DispositionKind::Fixed => "fixed",
        DispositionKind::Wrong => "wrong",
        DispositionKind::Intentional => "intentional",
        DispositionKind::DoesNotMatter => "doesn't matter",
        DispositionKind::Unknown => "unknown",
    }
}

fn item_count(state: &TabViewState, ai: &AiState) -> usize {
    match state.review_focus {
        ReviewFocus::Detached => state.detached.items.len(),
        ReviewFocus::Files => ai.review_file_count(),
        ReviewFocus::Checklist => ai.review_checklist_count(),
    }
}

/// Where the AI Summary panel's files and checklist sections start,
/// estimated from what the panel draws.
fn section_offsets(ai: &AiState, detached: usize) -> (u16, u16) {
    let section = if detached == 0 { 0 } else { 3 + 3 * detached };
    // The tab bar and rule, then the summary's header and a blank.
    let mut line: usize = 4 + section;
    match &ai.summary {
        Some(summary) => {
            for text in summary.lines() {
                line += if text.is_empty() || text.starts_with('#') {
                    1
                } else {
                    text.len() / 70 + 1
                };
            }
        }
        None => line += 1,
    }
    line += 1;
    let files = line;
    line += 2;
    match &ai.review {
        Some(review) => {
            line += review.files.len();
            if ai.total_findings() > 0 {
                line += 2;
            }
        }
        None => line += 1,
    }
    line += 1;
    let row = |line: usize| u16::try_from(line).unwrap_or(u16::MAX);
    (row(files), row(line))
}

/// Enter in the AI Summary panel: selects the file under the cursor and
/// focuses its first anchored finding among the findings the Gate shows.
fn jump_to_file(state: &mut TabViewState, content: &TabContent) -> Summary {
    let ai = &content.ai.state;
    if state.review_focus == ReviewFocus::Detached {
        return jump_to_detached_file(state, content);
    }
    let path = match state.review_focus {
        ReviewFocus::Detached => None,
        ReviewFocus::Files => ai.review_file_at(state.review_cursor),
        ReviewFocus::Checklist => ai.checklist_file_at(state.review_cursor),
    };
    let Some(path) = path else {
        return Summary::Notice("No file associated with this item".into());
    };
    let files = &content.diff.files;
    let Some(index) = files.iter().position(|file| file.path == path) else {
        return Summary::Notice(format!("File not in diff: {path}"));
    };
    let first = ai.file_review(&path).and_then(|review| {
        review
            .findings
            .iter()
            .filter(|finding| finding.passes(&state.layers))
            .filter_map(|finding| Some((finding.hunk_index?, finding)))
            .min_by_key(|(hunk, finding)| (*hunk, finding.line_start))
    });
    state.selected_file = index;
    state.current_hunk = first.map_or(0, |(hunk, _)| hunk);
    state.focused_finding_id = first.map(|(_, finding)| finding.id.clone());
    state.current_line = None;
    state.diff_scroll = 0;
    state.h_scroll = 0;
    if state.panel.is_none() {
        state.panel = Some(er_service::front_end::ai::PanelContent::FileDetail);
    }
    let file = &files[index];
    if is_stub(file) {
        state.scroll_on_parse = true;
    } else {
        state.scroll_to_cursor(Some(file));
    }
    Summary::Jumped {
        index,
        notice: format!("Jumped to: {path}"),
    }
}

fn jump_to_detached_file(state: &mut TabViewState, content: &TabContent) -> Summary {
    let Some(item) = state.detached.items.get(state.review_cursor) else {
        return Summary::Done;
    };
    let ai = &content.ai.state;
    let files = &content.diff.files;
    let Some(index) = files.iter().position(|file| on_file(ai, item, &file.path)) else {
        return Summary::Notice(format!("File not in diff: {}", item.file));
    };
    let (kind, id) = (item.kind, item.id.clone());
    focus_item(state, kind, &id);
    state.selected_file = index;
    state.current_hunk = 0;
    state.current_line = None;
    state.diff_scroll = 0;
    state.h_scroll = 0;
    state.panel = Some(er_service::front_end::ai::PanelContent::FileDetail);
    let path = files[index].path.clone();
    if is_stub(&files[index]) {
        state.scroll_on_parse = true;
    }
    Summary::Jumped {
        index,
        notice: format!("Jumped to: {path}"),
    }
}

/// `r` with no comment focused: a reply draft on the focused finding. Submit sends it as the
/// service's finding reply.
pub fn start_reply(state: &mut TabViewState, content: &TabContent) -> Focus {
    let Some(id) = state.focused_finding_id.clone() else {
        return Focus::Nothing;
    };
    if state.sent.is_some() {
        return Focus::Nothing;
    }
    let Some(review) = content.ai.state.review.as_ref() else {
        return Focus::Refused("No AI review loaded — cannot reply to finding");
    };
    let found = review.files.iter().find_map(|(path, file)| {
        let finding = file.findings.iter().find(|finding| finding.id == id)?;
        Some((path, finding))
    });
    let Some((path, finding)) = found else {
        return Focus::Refused("Finding not found — review may be stale");
    };
    let draft = &mut state.draft;
    draft.textarea = TextArea::default();
    draft.file.clone_from(path);
    draft.hunk = finding.hunk_index.unwrap_or(0);
    draft.line = finding.line_start;
    draft.reply_to = None;
    draft.finding_ref = Some(id);
    draft.kind = er_service::front_end::ai::CommentType::GitHubComment;
    draft.edit_id = None;
    draft.client_id = None;
    Focus::Opened
}
