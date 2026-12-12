//! The mode keys, `R`, the mtime sort and the base change (P71.1);
//! History, Conflicts and Hidden through the same keys (P71.2).

use er_service::front_end::ai::MAX_DISPOSITION_REASON_CHARS;
use er_service::front_end::tab_identity::DiffMode;
use er_service::front_end::TabKey;
use er_service::{Command, TabContent};

use super::tui_view::TabViewState;
use crate::input::keys::Edit;

#[derive(Clone)]
pub struct Follow {
    path: Option<String>,
    /// The file by place, for a session restored in History, whose diff the
    /// TUI holds no files of.
    index: Option<usize>,
    hunk: usize,
    line: Option<usize>,
    scroll: u16,
}

impl Follow {
    pub fn of(state: &TabViewState, content: &TabContent) -> Self {
        if content.tab.mode == DiffMode::History {
            if let Some(left) = &state.history.left {
                return left.clone();
            }
        }
        let path = content.diff.files.get(state.selected_file);
        let in_history = content.tab.mode == DiffMode::History;
        Self {
            path: path.map(|file| file.path.clone()).filter(|_| !in_history),
            index: in_history.then_some(state.selected_file),
            hunk: state.current_hunk,
            line: state.current_line,
            scroll: state.diff_scroll,
        }
    }
}

pub fn switch(key: TabKey, content: &TabContent, mode: DiffMode) -> Option<Command> {
    let tab = &content.tab;
    (mode != tab.mode).then(|| Command::SetDiffMode {
        key,
        mode,
        pr_number: (mode == DiffMode::PrDiff)
            .then_some(tab.pr_number)
            .flatten(),
    })
}

fn hunks(content: &TabContent, index: usize) -> usize {
    content
        .diff
        .files
        .get(index)
        .map_or(0, |file| file.hunks.len())
}

pub fn switched(
    state: &mut TabViewState,
    follow: Follow,
    content: &TabContent,
    shown: bool,
) -> Option<usize> {
    let mode = content.tab.mode;
    if mode != DiffMode::History {
        state.history.left = None;
        state.current_hunk = 0;
        state.current_line = None;
        state.watched.selected = None;
        state.diff_scroll = 0;
    }
    match mode {
        DiffMode::History => {}
        DiffMode::Conflicts => {
            state.selected_file = 0;
            state.h_scroll = 0;
        }
        DiffMode::Hidden => state.watched.shown = Some(true),
        // The tour keeps its own place; the diff view's file stays selected.
        DiffMode::Tour => {}
        _ => follow_file(state, content, follow, shown),
    }
    if let Some(saved) = state.restore.take_if(|saved| saved.mode == mode) {
        super::session::restore_in_mode(state, saved.session, content);
    }
    (!matches!(mode, DiffMode::History | DiffMode::Hidden)).then_some(state.selected_file)
}

fn follow_file(state: &mut TabViewState, content: &TabContent, follow: Follow, shown: bool) {
    let files = &content.diff.files;
    let at = match follow.path {
        Some(path) => files.iter().position(|file| file.path == path),
        None => follow.index.filter(|index| *index < files.len()),
    };
    state.selected_file = at.unwrap_or(0);
    if at.is_some() && follow.hunk < hunks(content, state.selected_file) {
        state.current_hunk = follow.hunk;
        state.current_line = follow.line;
    }
    state.snap(content, shown);
    state.scroll_to_cursor(files.get(state.selected_file).map(|file| &**file));
}

pub fn refreshed(state: &mut TabViewState, follow: Follow, content: &TabContent) -> Option<usize> {
    if content.tab.mode == DiffMode::History {
        return None;
    }
    let files = &content.diff.files;
    let had_file = follow.path.is_some();
    let at = follow
        .path
        .and_then(|path| files.iter().position(|file| file.path == path));
    state.selected_file = match at {
        Some(at) => at,
        None if had_file => state.selected_file.min(files.len().saturating_sub(1)),
        None => 0,
    };
    let total = hunks(content, state.selected_file);
    if at.is_some() && follow.hunk < total {
        state.current_hunk = follow.hunk;
        state.current_line = follow.line;
    } else if total == 0 {
        state.current_hunk = 0;
        state.current_line = None;
    } else {
        state.current_hunk = state.current_hunk.min(total - 1);
    }
    if at.is_some() {
        state.diff_scroll = follow.scroll;
    } else {
        state.scroll_to_cursor(files.get(state.selected_file).map(|file| &**file));
    }
    Some(state.selected_file)
}

pub enum BaseStep {
    Stay,
    Close,
    Send(String),
}

pub fn base_key(text: &mut String, edit: Edit) -> BaseStep {
    match edit {
        Edit::Submit => {
            let base = std::mem::take(text).trim().to_string();
            if base.is_empty() {
                BaseStep::Close
            } else {
                BaseStep::Send(base)
            }
        }
        Edit::Cancel => {
            text.clear();
            BaseStep::Close
        }
        Edit::Insert(c) => {
            text.push(c);
            BaseStep::Stay
        }
        Edit::Backspace => {
            text.pop();
            BaseStep::Stay
        }
        Edit::Left | Edit::Right => BaseStep::Stay,
    }
}

pub fn reason_key(text: &mut String, edit: Edit) -> BaseStep {
    match edit {
        Edit::Submit => BaseStep::Send(std::mem::take(text).trim().to_string()),
        Edit::Insert(_) if text.chars().count() >= MAX_DISPOSITION_REASON_CHARS => BaseStep::Stay,
        _ => base_key(text, edit),
    }
}

pub fn watch_notice(cleared: usize, files: usize) -> Option<String> {
    let plural = |n: usize| if n == 1 { "" } else { "s" };
    if cleared > 0 {
        Some(format!(
            "{cleared} reviewed file{} auto-unmarked (diff changed)",
            plural(cleared)
        ))
    } else {
        (files > 0).then(|| format!("{files} file{} changed", plural(files)))
    }
}
