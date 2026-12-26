//! The render seam: one read model each frame draws from, filled from the
//! tab content the workspace publishes.

pub mod findings;
pub mod setup;
pub mod view;
pub mod watched;

use er_service::front_end::ai::{
    AiState, CommentType, DetachedItem, InlineLayers, OpenFindings, PanelContent, ReviewFocus,
};
use er_service::front_end::config::ErConfig;
use er_service::front_end::git::{CommitInfo, DiffFile, ProdDiffStats, WatchedFile};
use er_service::front_end::github::PrOverviewData;
use er_service::front_end::tab_identity::DiffMode;
use std::collections::HashMap;
use tui_textarea::TextArea;
use watched::{SnapshotDiff, WatchedContent};

pub struct Screen<'a> {
    pub chrome: Chrome<'a>,
    pub tab: TabView<'a>,
    pub data: SectionData<'a>,
}

pub struct Chrome<'a> {
    pub tab_names: Vec<String>,
    pub active_tab: usize,
    pub theme: &'a str,
    pub config: &'a ErConfig,
    pub available_update: Option<&'a str>,
    pub notification: Option<&'a str>,
    pub config_load_error: Option<&'a str>,
    pub watching: bool,
    pub input_mode: view::InputMode<'a>,
    pub overlay: Option<view::OverlayData<'a>>,
    pub remote_url_input: &'a str,
    pub ai_selection_label: String,
    pub has_comment_draft: bool,
    pub can_toggle_comment_type: bool,
    pub split_diff: bool,
}

pub struct TabView<'a> {
    pub mode: DiffMode,
    pub name: String,
    pub remote_repo: Option<&'a str>,
    pub is_remote: bool,
    pub current_branch: &'a str,
    pub base_branch: &'a str,
    pub pr_number: Option<u64>,
    pub merge_active: bool,
    pub unresolved_count: usize,
    pub committed_unpushed: bool,
    pub open_findings: Option<(OpenFindings, bool)>,
    pub sort_by_mtime: bool,
    pub modes: Vec<DiffMode>,
    pub line_stats: ProdDiffStats,
    pub layers: &'a InlineLayers,
    pub panel: Option<PanelContent>,
    pub panel_focus: bool,
    pub file_tree_width: u16,
    pub panel_width: u16,
    pub review_focus: ReviewFocus,
    pub selected_file: usize,
    pub focused_comment_id: Option<&'a str>,
    pub focused_finding_id: Option<&'a str>,
    pub focused_fix: Option<(&'a str, usize)>,
    pub filter_expr: &'a str,
    pub search_query: &'a str,
    pub show_unreviewed_only: bool,
    pub show_watched: bool,
    pub watched_count: usize,
    pub comment_type: CommentType,
    /// The comment joins the pending review.
    pub comment_review: bool,
    pub comment_reply_to: Option<&'a str>,
    pub comment_finding_ref: Option<&'a str>,
    pub comment_file: &'a str,
    pub comment_line_num: Option<usize>,
    pub comment_hunk: usize,
    pub comment_textarea: &'a TextArea<'static>,
    pub filter_input: &'a str,
    pub commit_input: &'a str,
    /// The files the tree lists, after the filter, the search and the
    /// unreviewed toggle, with their index in the tab's files.
    pub visible_files: Vec<(usize, &'a DiffFile)>,
    /// The file the diff view shows; History mode's is the commit's.
    pub selected_diff_file: Option<&'a DiffFile>,
    /// Scroll and cursor of the diff view, History mode's when in History.
    pub diff_scroll: u16,
    pub current_hunk: usize,
    pub current_line: Option<usize>,
    pub h_scroll: u16,
    pub h_scroll_old: u16,
    pub h_scroll_new: u16,
    pub split_focus: view::SplitSide,
    pub context_overrides: &'a HashMap<String, usize>,
    pub mtime_cache: &'a HashMap<String, std::time::SystemTime>,
    pub panel_scroll: u16,
    pub review_cursor: usize,
    pub review_diff_hash: &'a str,
    pub visible_watched: Vec<(usize, &'a WatchedFile)>,
    pub selected_watched: Option<&'a WatchedFile>,
    pub selected_watched_index: Option<usize>,
    pub watched_not_ignored: &'a [String],
    /// The selected watched file's snapshot diff; `None` in content mode.
    pub watched_snapshot: Option<&'a SnapshotDiff>,
    /// The selected watched file's text, once the reader has read it.
    pub watched_content: Option<&'a WatchedContent>,
}

pub struct HistoryView<'a> {
    pub commits: &'a [CommitInfo],
    /// The commits the search leaves, with their index in `commits`.
    pub visible_commits: Vec<(usize, &'a CommitInfo)>,
    pub selected_commit: usize,
    pub commit_files: Vec<&'a DiffFile>,
    pub selected_file: usize,
    pub current_hunk: usize,
    pub current_line: Option<usize>,
    pub diff_scroll: u16,
    pub h_scroll: u16,
}

pub struct TourView<'a> {
    pub pillars: &'a [view::TourPillar],
    pub selected_pillar: usize,
    pub files: Vec<&'a DiffFile>,
    pub file_is_related: &'a [bool],
    pub pillar_file_ranges: &'a [(usize, usize)],
    pub selected_file: usize,
    pub current_hunk: usize,
    pub current_line: Option<usize>,
    pub diff_scroll: u16,
    pub h_scroll: u16,
}

/// The service's published sections, and what the builders computed from
/// them.
pub struct SectionData<'a> {
    pub files: &'a [std::sync::Arc<DiffFile>],
    pub reviewed: &'a HashMap<String, String>,
    pub pr: Option<&'a PrOverviewData>,
    pub pr_head_oid: Option<&'a str>,
    pub people: er_service::front_end::people_needed::PeopleFacts<'a>,
    /// The published AI section's state: the threads, their order and counts
    /// come from its engine methods.
    pub ai: &'a AiState,
    pub detached: &'a [DetachedItem],
    /// Reviewed and total files, from the reviewed builder.
    pub reviewed_count: (usize, usize),
    /// The same among the files the filter keeps; `None` with no filter.
    pub filtered_reviewed_count: Option<(usize, usize)>,
    /// History's commits and the selected commit's files, in History only.
    pub history: Option<HistoryView<'a>>,
    /// The tour's pillars and files, from the service's tour builder, in
    /// Tour only.
    pub tour: Option<TourView<'a>>,
    pub agent_log: &'a [view::AgentLogEntry],
    pub running_commands: Vec<&'a str>,
}

impl<'a> SectionData<'a> {
    pub fn file(&self, index: usize) -> Option<&'a DiffFile> {
        self.files.get(index).map(|file| &**file)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::{backend::TestBackend, Terminal};

    #[test]
    fn sections_draw_their_reviewed_count() {
        let scene = crate::service::golden_tests::section_scene();
        let files = scene.content.diff.files.clone();
        let mut screen = crate::service::golden_tests::screen_of(&scene);
        let reviewed = std::collections::HashMap::new();
        screen.data = SectionData {
            files: &files,
            reviewed: &reviewed,
            pr: None,
            pr_head_oid: None,
            people: Default::default(),
            ai: &scene.content.ai.state,
            detached: &[],
            reviewed_count: (1, 2),
            filtered_reviewed_count: None,
            history: None,
            tour: None,
            agent_log: &[],
            running_commands: Vec::new(),
        };
        let mut terminal = Terminal::new(TestBackend::new(120, 12)).unwrap();
        let mut hl = crate::ui::highlight::Highlighter::new();
        terminal
            .draw(|f| crate::ui::draw(f, &screen, &mut hl))
            .unwrap();
        let top: String = terminal.backend().buffer().content[120..240]
            .iter()
            .map(|cell| cell.symbol())
            .collect();
        assert!(top.contains("1/2 reviewed"), "{top}");
    }

    #[test]
    fn sections_draw_the_ai_summary_panel() {
        let mut scene = crate::service::golden_tests::section_scene();
        scene.ai(|ai| ai.summary = Some("Reads the audience early.".into()));
        scene.state.panel = Some(PanelContent::AiSummary);
        let files = scene.content.diff.files.clone();
        let reviewed = std::collections::HashMap::new();
        let mut screen = crate::service::golden_tests::screen_of(&scene);
        screen.data = SectionData {
            files: &files,
            reviewed: &reviewed,
            pr: None,
            pr_head_oid: None,
            people: Default::default(),
            ai: &scene.content.ai.state,
            detached: &[],
            reviewed_count: (0, 0),
            filtered_reviewed_count: None,
            history: None,
            tour: None,
            agent_log: &[],
            running_commands: Vec::new(),
        };
        let mut terminal = Terminal::new(TestBackend::new(140, 12)).unwrap();
        let mut hl = crate::ui::highlight::Highlighter::new();
        terminal
            .draw(|f| crate::ui::draw(f, &screen, &mut hl))
            .unwrap();
        let drawn: String = terminal
            .backend()
            .buffer()
            .content
            .iter()
            .map(|cell| cell.symbol())
            .collect();
        assert!(drawn.contains("audience early"), "{drawn}");
    }

    #[test]
    fn reviewers_mark_an_approval_on_an_older_commit() {
        let head = "def5678".repeat(5);
        let old = "abc1234".repeat(5);
        let mut scene = crate::service::golden_tests::section_scene();
        scene.state.panel = Some(PanelContent::PrOverview);
        let overview: PrOverviewData = serde_json::from_value(serde_json::json!({
            "number": 7, "title": "Validate the token audience", "body": "",
            "state": "OPEN", "author": "octo", "url": "", "base_branch": "main",
            "head_branch": "feature", "checks": [],
            "reviewers": [
                {"login": "hubot", "state": "APPROVED", "commit_oid": old},
                {"login": "mona", "state": "APPROVED", "commit_oid": head},
                {"login": "nell", "state": "DISMISSED", "commit_oid": old}
            ]
        }))
        .unwrap();
        let files = scene.content.diff.files.clone();
        let reviewed = std::collections::HashMap::new();
        let mut screen = crate::service::golden_tests::screen_of(&scene);
        screen.data = SectionData {
            files: &files,
            reviewed: &reviewed,
            pr: Some(&overview),
            pr_head_oid: Some(&head),
            people: Default::default(),
            ai: &scene.content.ai.state,
            detached: &[],
            reviewed_count: (0, 0),
            filtered_reviewed_count: None,
            history: None,
            tour: None,
            agent_log: &[],
            running_commands: Vec::new(),
        };
        let mut terminal = Terminal::new(TestBackend::new(160, 40)).unwrap();
        let mut hl = crate::ui::highlight::Highlighter::new();
        terminal
            .draw(|f| crate::ui::draw(f, &screen, &mut hl))
            .unwrap();
        let buffer = terminal.backend().buffer();
        let rows: Vec<String> = buffer
            .content
            .chunks(buffer.area.width as usize)
            .map(|row| row.iter().map(|cell| cell.symbol()).collect())
            .collect();
        let notes = rows
            .iter()
            .filter(|row| row.contains("approved abc1234 · PR now at def5678"))
            .count();
        assert_eq!(notes, 1, "{rows:#?}");
    }
}
