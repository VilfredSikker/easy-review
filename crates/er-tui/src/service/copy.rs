//! The flag-on copy actions: the Copy hub (`y`), the AI hub's "Copy context"
//! and the config hub's two sidecar rows. Each reads the active tab's
//! content and view state at the key press; the text comes from the
//! engine's `copy_text`, the App's own builders.

use er_service::front_end::copy_text::{self, Built, Cursor};
use er_service::TabContent;

use super::tui_view::{is_stub, TabViewState};
use crate::input::keys::OverlayAction;
use crate::screen::view::HubItem;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    FullFile,
    Path,
    Hunk,
    Line,
    Context,
    ReviewJson,
    QuestionsJson,
}

pub enum CopyStep {
    Stay,
    Close,
    Notify(String),
    Copy(Pick),
}

pub struct CopyHub {
    pub rows: Vec<HubItem>,
    picks: Vec<Pick>,
    pub selected: usize,
}

const ROWS: [(&str, &str, Pick); 4] = [
    (
        "Full file diff",
        "Copy all hunks for selected file",
        Pick::FullFile,
    ),
    ("File path", "Copy file path to clipboard", Pick::Path),
    ("Hunk", "Copy current hunk", Pick::Hunk),
    ("Line", "Copy current line content", Pick::Line),
];

impl CopyHub {
    /// The App's rows: each needs a file, and Line a cursor line.
    pub fn open(state: &TabViewState, content: &TabContent) -> Self {
        let has_file = !content.diff.files.is_empty();
        let has_line = has_file && state.current_line.is_some();
        let (rows, picks) = ROWS
            .iter()
            .map(|&(label, description, pick)| {
                let row = HubItem {
                    label: label.into(),
                    hint: String::new(),
                    description: description.into(),
                    is_header: false,
                    enabled: if pick == Pick::Line {
                        has_line
                    } else {
                        has_file
                    },
                    opens_stack_pr: false,
                };
                (row, pick)
            })
            .unzip();
        Self {
            rows,
            picks,
            selected: 0,
        }
    }

    pub fn act(&mut self, action: OverlayAction) -> CopyStep {
        match action {
            OverlayAction::Next if self.selected + 1 < self.rows.len() => self.selected += 1,
            OverlayAction::Prev => self.selected = self.selected.saturating_sub(1),
            OverlayAction::Close => return CopyStep::Close,
            OverlayAction::SelectRow => {
                let (Some(row), Some(&pick)) =
                    (self.rows.get(self.selected), self.picks.get(self.selected))
                else {
                    return CopyStep::Close;
                };
                return if row.enabled {
                    CopyStep::Copy(pick)
                } else {
                    CopyStep::Notify(row.description.clone())
                };
            }
            _ => {}
        }
        CopyStep::Stay
    }
}

/// The text `pick` copies from the tab as it stands. A file whose parse has
/// not landed has no hunks to copy yet.
pub fn build(pick: Pick, state: &TabViewState, content: &TabContent) -> Built {
    let files = &content.diff.files;
    // The App's hunk copy reads the selected index even on a watched file.
    let file = match pick {
        Pick::Hunk => files.get(state.selected_file).map(|file| &**file),
        _ => state.shown_file(content),
    };
    if pick != Pick::Path && file.is_some_and(is_stub) {
        return Err("File is still loading".into());
    }
    let at = Cursor {
        hunk: state.current_hunk,
        line: state.current_line,
        range: state.selected_range(file),
    };
    let er_dir = &content.context.er_dir;
    match pick {
        Pick::FullFile => copy_text::full_file(file),
        Pick::Path => copy_text::path(file),
        Pick::Hunk => copy_text::hunk(file, state.current_hunk),
        Pick::Line => copy_text::line(file, &at),
        Pick::Context => {
            let branches = (&*content.tab.current_branch, &*content.tab.base_branch);
            copy_text::context(file, &at, branches, &content.ai.state, &state.layers)
        }
        Pick::ReviewJson => copy_text::review_json(er_dir),
        Pick::QuestionsJson => copy_text::questions_json(er_dir),
    }
}
