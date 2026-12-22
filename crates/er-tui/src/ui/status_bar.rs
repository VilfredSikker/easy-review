use ratatui::{
    layout::Rect,
    text::{Line, Span},
    widgets::Paragraph,
    Frame,
};

use super::styles;
use crate::screen::view::{ConfirmAction, InputMode};
use crate::screen::Screen;
use er_service::front_end::ai::{OpenFindings, PanelContent};
use er_service::front_end::tab_identity::DiffMode;

fn spans_width(spans: &[Span]) -> usize {
    spans.iter().map(|s| s.content.chars().count()).sum()
}

/// `+N -M` for the whole diff, then `· code +a -b` when tests, Storybook,
/// generated files or docs moved the number. Empty for an empty diff.
fn line_stat_spans(stats: &er_service::front_end::git::ProdDiffStats) -> Vec<Span<'static>> {
    let (total, code) = (&stats.total, &stats.production);
    if total.additions == 0 && total.deletions == 0 {
        return Vec::new();
    }
    let add = ratatui::style::Style::default().fg(styles::GREEN());
    let del = ratatui::style::Style::default().fg(styles::RED());
    let mut spans = vec![
        Span::styled(format!("  +{}", total.additions), add),
        Span::styled(format!(" -{}", total.deletions), del),
    ];
    if code.additions != total.additions || code.deletions != total.deletions {
        spans.push(Span::styled(
            " · code",
            ratatui::style::Style::default().fg(styles::DIM()),
        ));
        spans.push(Span::styled(format!(" +{}", code.additions), add));
        spans.push(Span::styled(format!(" -{}", code.deletions), del));
    }
    spans
}

pub fn open_findings_label(open: &OpenFindings, all_answered: bool) -> String {
    if all_answered {
        return "✓ answered".to_string();
    }
    let mut label = format!("{} open", open.must_fix);
    match open.nits {
        0 => {}
        1 => label.push_str(" +1 nit"),
        n => label.push_str(&format!(" +{n} nits")),
    }
    if open.pre_existing > 0 {
        label.push_str(&format!(" +{} pre-existing", open.pre_existing));
    }
    label
}

pub const fn top_bar_height(screen: &Screen, _width: u16) -> u16 {
    if screen.chrome.tab_names.len() > 1 {
        3
    } else {
        2
    }
}

/// Render the top status bar
///
/// Multi-tab layout (3 rows):
///   Row 1: Tab 1 │ Tab 2 │ Tab 3
///   Row 2: repo · branch (vs base)
///   Row 3: 1 BRANCH  2 UNSTAGED  3 STAGED          x/y reviewed
///
/// Single-tab layout (2 rows):
///   Row 1: repo · branch (vs base)
///   Row 2: 1 BRANCH  2 UNSTAGED  3 STAGED          x/y reviewed
pub fn render_top_bar(f: &mut Frame, area: Rect, screen: &Screen) {
    let tab = &screen.tab;
    let data = &screen.data;
    let ai = data.ai;
    let bar_width = area.width as usize;

    let mode_style = |mode: DiffMode, current: DiffMode| {
        if mode == current {
            ratatui::style::Style::default()
                .fg(styles::BG())
                .bg(styles::BLUE())
                .add_modifier(ratatui::style::Modifier::BOLD)
        } else {
            ratatui::style::Style::default().fg(styles::MUTED())
        }
    };

    let panel_bg = ratatui::style::Style::default().bg(styles::PANEL());
    let tab_names = &screen.chrome.tab_names;
    let has_tabs = tab_names.len() > 1;

    let row_count = if has_tabs { 3u16 } else { 2u16 };
    let constraints: Vec<ratatui::layout::Constraint> = (0..row_count)
        .map(|_| ratatui::layout::Constraint::Length(1))
        .collect();
    let rows = ratatui::layout::Layout::default()
        .direction(ratatui::layout::Direction::Vertical)
        .constraints(constraints)
        .split(area);

    let mut row_idx: usize = 0;

    if has_tabs {
        let mut tab_spans: Vec<Span> = Vec::new();
        for (i, name) in tab_names.iter().enumerate() {
            let label = format!(" {} ", name);
            if i == screen.chrome.active_tab {
                tab_spans.push(Span::styled(
                    label,
                    ratatui::style::Style::default()
                        .fg(styles::BRIGHT())
                        .bg(styles::BLUE())
                        .add_modifier(ratatui::style::Modifier::BOLD),
                ));
            } else {
                tab_spans.push(Span::styled(
                    label,
                    ratatui::style::Style::default().fg(styles::DIM()),
                ));
            }
            if i < tab_names.len() - 1 {
                tab_spans.push(Span::styled(
                    " │ ",
                    ratatui::style::Style::default().fg(styles::BORDER()),
                ));
            }
        }
        let tab_bar = Paragraph::new(Line::from(tab_spans)).style(panel_bg);
        f.render_widget(tab_bar, rows[row_idx]);
        row_idx += 1;
    }

    // For remote tabs, show full owner/repo slug; tab_name() is compact for the tab bar
    let repo_label = tab.remote_repo.unwrap_or(&tab.name).to_string();
    let mut info_spans: Vec<Span> = vec![
        Span::styled(
            format!(" {}", repo_label),
            ratatui::style::Style::default()
                .fg(styles::CYAN())
                .add_modifier(ratatui::style::Modifier::BOLD),
        ),
        Span::styled(" · ", ratatui::style::Style::default().fg(styles::BORDER())),
        Span::styled(
            tab.current_branch,
            ratatui::style::Style::default().fg(styles::GREEN()),
        ),
    ];
    if let Some(pr_num) = tab.pr_number {
        info_spans.push(Span::styled(
            format!(" [PR #{}]", pr_num),
            ratatui::style::Style::default()
                .fg(styles::CYAN())
                .add_modifier(ratatui::style::Modifier::BOLD),
        ));
    }
    if tab.is_remote {
        info_spans.push(Span::styled(
            " [remote]",
            ratatui::style::Style::default().fg(styles::ORANGE()),
        ));
    }
    if matches!(
        tab.mode,
        DiffMode::Branch | DiffMode::History | DiffMode::Tour
    ) {
        let base = if er_service::front_end::github::is_pinned_pr_base(tab.base_branch) {
            data.pr.map_or("PR base", |pr| pr.base_branch.as_str())
        } else {
            tab.base_branch
        };
        info_spans.push(Span::styled(
            format!(" (vs {base})"),
            ratatui::style::Style::default().fg(styles::DIM()),
        ));
    }
    if tab.mode == DiffMode::Conflicts && tab.merge_active {
        info_spans.push(Span::styled(
            " [merge in progress]",
            ratatui::style::Style::default().fg(styles::ORANGE()),
        ));
    }
    if tab.mode == DiffMode::History {
        if let Some(history) = data.history.as_ref() {
            if let Some(commit) = history.commits.get(history.selected_commit) {
                info_spans.push(Span::styled(
                    format!(" · {} · {}", commit.short_hash, commit.relative_date),
                    ratatui::style::Style::default().fg(styles::DIM()),
                ));
            }
        }
    }
    // Last, so a narrow terminal truncates the counts before the merge warning
    // or the selected commit.
    info_spans.extend(line_stat_spans(&tab.line_stats));
    let info_bar = Paragraph::new(Line::from(info_spans)).style(panel_bg);
    f.render_widget(info_bar, rows[row_idx]);
    row_idx += 1;

    let mut modes: Vec<Span> = vec![Span::raw(" ")];
    let visible = &tab.modes;
    for (i, &vmode) in visible.iter().enumerate() {
        let num = format!(" {} ", i + 1);
        let label = match vmode {
            DiffMode::Branch => " BRANCH ",
            DiffMode::Unstaged => " UNSTAGED ",
            DiffMode::Staged => {
                if tab.mode == DiffMode::Staged && tab.committed_unpushed {
                    " COMMITTED "
                } else {
                    " STAGED "
                }
            }
            DiffMode::History => " HISTORY ",
            DiffMode::Conflicts => " CONFLICTS ",
            DiffMode::Hidden => " HIDDEN ",
            DiffMode::PrDiff => " PR DIFF ",
            DiffMode::Tour => " TOUR ",
        };
        modes.push(Span::styled(num, mode_style(vmode, tab.mode)));
        modes.push(Span::styled(label, mode_style(vmode, tab.mode)));
        modes.push(Span::raw(" "));
    }
    if tab.sort_by_mtime {
        modes.push(Span::raw(" "));
        modes.push(Span::styled(
            " m RECENT ",
            ratatui::style::Style::default()
                .fg(styles::BG())
                .bg(styles::YELLOW())
                .add_modifier(ratatui::style::Modifier::BOLD),
        ));
    }

    let mut right: Vec<Span> = Vec::new();

    if let Some(version) = screen.chrome.available_update {
        right.push(Span::styled(
            format!("↑ v{version} · er update"),
            ratatui::style::Style::default().fg(styles::GREEN()),
        ));
        right.push(Span::raw("  "));
    }

    // Agent command status badges (persistent while running)
    for &name in &data.running_commands {
        let display_name = match name {
            "review" => "Review",
            "questions" => "Questions",
            _ => name,
        };
        right.push(Span::styled(
            format!(" ◐ {} running… ", display_name),
            ratatui::style::Style::default()
                .fg(styles::BG())
                .bg(styles::CYAN())
                .add_modifier(ratatui::style::Modifier::BOLD),
        ));
        right.push(Span::raw("  "));
    }

    if ai.has_data() {
        if ai.is_stale {
            let stale_count = ai.stale_files.len();
            let stale_label = if stale_count > 0 {
                format!(
                    "⚠ {} file{} changed",
                    stale_count,
                    if stale_count == 1 { "" } else { "s" }
                )
            } else {
                "⚠ AI stale".to_string()
            };
            right.push(Span::styled(stale_label, styles::stale_style()));
            right.push(Span::raw("  "));
        }
        if tab.layers.show_ai_findings {
            right.push(Span::styled(
                " AI ON ",
                ratatui::style::Style::default()
                    .fg(styles::BG())
                    .bg(styles::ORANGE())
                    .add_modifier(ratatui::style::Modifier::BOLD),
            ));
        } else {
            right.push(Span::styled(
                " AI OFF ",
                ratatui::style::Style::default()
                    .fg(styles::MUTED())
                    .add_modifier(ratatui::style::Modifier::BOLD),
            ));
        }
        right.push(Span::raw("  "));
    }
    if let Some((open, all_answered)) = tab.open_findings {
        let style = if all_answered {
            ratatui::style::Style::default().fg(styles::GREEN())
        } else if open.must_fix > 0 {
            styles::risk_medium()
        } else {
            ratatui::style::Style::default().fg(styles::DIM())
        };
        right.push(Span::styled(
            open_findings_label(&open, all_answered),
            style,
        ));
        right.push(Span::raw("  "));
    }
    if screen.chrome.config.ai_hub.has_presets() {
        right.push(Span::styled(
            format!(" {} ", screen.chrome.ai_selection_label),
            ratatui::style::Style::default()
                .fg(styles::BG())
                .bg(styles::PURPLE())
                .add_modifier(ratatui::style::Modifier::BOLD),
        ));
        right.push(Span::raw("  "));
    }
    if let Some(panel) = tab.panel {
        let panel_label = match panel {
            PanelContent::FileDetail => " File Detail ",
            PanelContent::AiSummary => " AI Summary ",
            PanelContent::PrOverview => " PR Overview ",
            PanelContent::AgentLog => " Agent Log ",
        };
        let panel_style = if tab.panel_focus {
            ratatui::style::Style::default()
                .fg(styles::BG())
                .bg(styles::BLUE())
                .add_modifier(ratatui::style::Modifier::BOLD)
        } else {
            ratatui::style::Style::default()
                .fg(styles::BLUE())
                .add_modifier(ratatui::style::Modifier::BOLD)
        };
        right.push(Span::styled(panel_label, panel_style));
        right.push(Span::raw("  "));
    }

    if tab.mode == DiffMode::Conflicts {
        let total = data.files.len();
        let unresolved = tab.unresolved_count;
        if unresolved > 0 {
            let unresolved_label = format!(" {} unresolved ", unresolved);
            right.push(Span::styled(
                unresolved_label,
                ratatui::style::Style::default()
                    .fg(styles::BG())
                    .bg(styles::ORANGE())
                    .add_modifier(ratatui::style::Modifier::BOLD),
            ));
            if total > unresolved {
                right.push(Span::styled(
                    format!(" / {} ", total),
                    ratatui::style::Style::default().fg(styles::MUTED()),
                ));
            }
        } else {
            right.push(Span::styled(
                " MERGE ",
                ratatui::style::Style::default()
                    .fg(styles::BG())
                    .bg(styles::GREEN())
                    .add_modifier(ratatui::style::Modifier::BOLD),
            ));
            if total > 0 {
                right.push(Span::styled(
                    format!(" {} files ", total),
                    ratatui::style::Style::default().fg(styles::MUTED()),
                ));
            }
        }
        right.push(Span::raw("  "));
    }

    if let Some((f_reviewed, f_total)) = data.filtered_reviewed_count {
        right.push(Span::styled(
            format!("{}/{}", f_reviewed, f_total),
            ratatui::style::Style::default().fg(styles::YELLOW()),
        ));
        right.push(Span::styled(
            " · ",
            ratatui::style::Style::default().fg(styles::MUTED()),
        ));
    }
    let (reviewed, total) = data.reviewed_count;
    if total > 0 {
        right.push(Span::styled(
            format!("{}/{} reviewed", reviewed, total),
            ratatui::style::Style::default().fg(styles::BLUE()),
        ));
    }
    if screen.chrome.watching {
        if !right.is_empty() {
            right.push(Span::raw("  "));
        }
        right.push(Span::styled(
            "\u{25cf} WATCHING",
            ratatui::style::Style::default()
                .fg(styles::GREEN())
                .add_modifier(ratatui::style::Modifier::BOLD),
        ));
    }

    if !right.is_empty() {
        right.push(Span::raw(" "));
    }

    let modes_w = spans_width(&modes);
    let right_w = spans_width(&right);
    let gap = bar_width.saturating_sub(modes_w + right_w);
    modes.push(Span::raw(" ".repeat(gap)));
    modes.extend(right);

    let modes_bar = Paragraph::new(Line::from(modes)).style(panel_bg);
    f.render_widget(modes_bar, rows[row_idx]);
}

struct Hint {
    key: String,
    label: String,
}

impl Hint {
    fn new(key: &str, label: &str) -> Self {
        Self {
            key: key.to_string(),
            label: label.to_string(),
        }
    }
    const fn width(&self) -> usize {
        self.key.len() + self.label.len()
    }
}

fn build_ai_panel_hints(screen: &Screen) -> Vec<Hint> {
    let tab = &screen.tab;
    let mut hints = vec![
        Hint::new("j/k", " navigate "),
        Hint::new("Tab", " focus "),
        Hint::new("␣", " toggle "),
        Hint::new("Enter", " jump "),
    ];

    let focus_label = match tab.review_focus {
        er_service::front_end::ai::ReviewFocus::Detached => " [Could not reattach] ",
        er_service::front_end::ai::ReviewFocus::Files => " [Files] ",
        er_service::front_end::ai::ReviewFocus::Checklist => " [Checklist] ",
    };
    hints.push(Hint {
        key: String::new(),
        label: focus_label.to_string(),
    });

    hints
}

fn build_tour_hints(screen: &Screen) -> Vec<Hint> {
    let h = &screen.chrome.config.hints;
    let mut hints = Vec::new();
    if h.navigation {
        hints.push(Hint::new("j/k", " pillars "));
        hints.push(Hint::new("n/N", " files "));
        hints.push(Hint::new("u/d", " scroll "));
        hints.push(Hint::new("↑↓", " lines "));
    }
    hints.push(Hint::new("␣", " reviewed "));
    hints.push(Hint::new("b", " review pillar "));
    hints.push(Hint::new("g", " git "));
    hints
}

fn build_history_hints(screen: &Screen) -> Vec<Hint> {
    let tab = &screen.tab;
    let ai = screen.data.ai;
    let h = &screen.chrome.config.hints;
    let mut hints = Vec::new();

    if h.navigation {
        hints.push(Hint::new("j/k", " commits "));
        hints.push(Hint::new("n/N", " files "));
        hints.push(Hint::new("↑↓", " lines "));
        hints.push(Hint::new("/", " search "));
    }

    if h.comments {
        if let Some(fid) = tab.focused_comment_id {
            if let Some(comment) = ai.find_comment(fid) {
                if comment.can_reply() {
                    hints.push(Hint::new("r", " reply "));
                }
                if comment.can_delete() {
                    hints.push(Hint::new("x", " delete "));
                }
            }
        } else if tab.focused_finding_id.is_some() {
            hints.push(Hint::new("r", " reply "));
            hints.push(Hint::new("x", " dismiss "));
            if tab.focused_fix.is_some() {
                hints.push(Hint::new("I", " apply fix "));
            }
        }
    }

    hints.push(Hint::new("g", " git "));
    hints.push(Hint::new("a", " ai "));
    hints.push(Hint::new("?", " help "));
    hints.push(Hint::new("^q", " quit "));

    if h.verbose {
        hints.push(Hint::new("e", " edit "));
        hints.push(Hint::new("p", " panel "));
        hints.push(Hint::new("f", " filter "));
    }

    if let Some(history) = screen.data.history.as_ref() {
        if !history.commit_files.is_empty() {
            let file_name = history
                .commit_files
                .get(history.selected_file)
                .map(|f| f.path.rsplit('/').next().unwrap_or(&f.path))
                .unwrap_or("");
            if !file_name.is_empty() {
                hints.push(Hint {
                    key: String::new(),
                    label: format!(" {} ", file_name),
                });
            }
        }
    }

    if !tab.filter_expr.is_empty() {
        hints.push(Hint {
            key: "F:".to_string(),
            label: format!(" {} ", tab.filter_expr),
        });
    }

    if !tab.search_query.is_empty() {
        hints.push(Hint {
            key: String::new(),
            label: format!(" search: \"{}\" ", tab.search_query),
        });
    }

    hints
}

fn build_hints(screen: &Screen) -> Vec<Hint> {
    let tab = &screen.tab;
    let ai = screen.data.ai;
    let h = &screen.chrome.config.hints;

    if tab.panel_focus && tab.panel == Some(PanelContent::AiSummary) {
        return build_ai_panel_hints(screen);
    }

    if tab.mode == DiffMode::History {
        return build_history_hints(screen);
    }

    if tab.mode == DiffMode::Tour {
        return build_tour_hints(screen);
    }

    // Conflicts mode uses same hint structure as normal mode (staging not applicable)
    // — fall through to normal hint building below

    let mut hints: Vec<Hint> = Vec::new();

    if screen.chrome.has_comment_draft {
        hints.insert(0, Hint::new("Tab", " resume draft "));
    }

    if tab.panel.is_some() {
        if h.navigation {
            hints.push(Hint::new("j/k", " nav "));
            hints.push(Hint::new("n/N", " hunks "));
        }
        if tab.panel_focus {
            hints.push(Hint::new("Esc", " unfocus "));
        } else {
            hints.push(Hint::new("Tab", " focus panel "));
        }
        hints.push(Hint::new("p", " close panel "));

        if h.comments {
            if let Some(fid) = tab.focused_comment_id {
                if let Some(comment) = ai.find_comment(fid) {
                    if comment.can_reply() {
                        hints.push(Hint::new("r", " reply "));
                    }
                    if comment.can_delete() {
                        hints.push(Hint::new("x", " delete "));
                    }
                }
            } else if tab.focused_finding_id.is_some() {
                hints.push(Hint::new("r", " reply "));
                hints.push(Hint::new("x", " dismiss "));
                if tab.focused_fix.is_some() {
                    hints.push(Hint::new("I", " apply fix "));
                }
            }
        }

        hints.push(Hint::new("g", " git "));
        hints.push(Hint::new("a", " ai "));
        hints.push(Hint::new("o", " open "));
        hints.push(Hint::new("v", " verify "));
        hints.push(Hint::new("?", " help "));
        hints.push(Hint::new("^q", " quit "));

        if h.verbose {
            if tab.mode != DiffMode::Staged {
                hints.push(Hint::new("q", " question "));
                hints.push(Hint::new("c", " comment "));
            }
            hints.push(Hint::new("f", " filter "));
            hints.push(Hint::new("!", " unreviewed "));
            hints.push(Hint::new("</>", " tree w "));
            hints.push(Hint::new("{/}", " panel w "));
        }
    } else {
        if h.navigation {
            hints.push(Hint::new("j/k", " nav "));
            hints.push(Hint::new("n/N", " hunks "));
            hints.push(Hint::new("+/-", " context "));
            hints.push(Hint::new("␣", " review "));
            hints.push(Hint::new("/", " search "));
        }

        // Staging: the most common workflow keys stay visible
        if h.staging && (tab.mode == DiffMode::Unstaged || tab.mode == DiffMode::Staged) {
            hints.push(Hint::new("s", " stage "));
        }
        if h.staging && tab.mode == DiffMode::Staged {
            hints.push(Hint::new("c", " commit "));
        }

        if h.comments {
            if let Some(fid) = tab.focused_comment_id {
                if let Some(comment) = ai.find_comment(fid) {
                    if comment.can_reply() {
                        hints.push(Hint::new("r", " reply "));
                    }
                    if comment.can_delete() {
                        hints.push(Hint::new("x", " delete "));
                    }
                }
            } else if tab.focused_finding_id.is_some() {
                hints.push(Hint::new("r", " reply "));
                hints.push(Hint::new("x", " dismiss "));
                if tab.focused_fix.is_some() {
                    hints.push(Hint::new("I", " apply fix "));
                }
            }
        }

        hints.push(Hint::new("g", " git "));
        hints.push(Hint::new("a", " ai "));
        hints.push(Hint::new("o", " open "));
        hints.push(Hint::new("v", " verify "));
        hints.push(Hint::new("?", " help "));
        hints.push(Hint::new("^q", " quit "));

        if h.verbose {
            if tab.mode != DiffMode::Staged {
                hints.push(Hint::new("q", " question "));
                hints.push(Hint::new("c", " comment "));
            }
            hints.push(Hint::new("e", " edit "));
            hints.push(Hint::new("p", " panel "));
            hints.push(Hint::new("f", " filter "));
            hints.push(Hint::new("!", " unreviewed "));
            hints.push(Hint::new("U", " next unreviewed "));
            hints.push(Hint::new("m", " recent "));
            if ai.has_data() {
                hints.push(Hint::new("A", " AI toggle "));
            }
            if let Some(file) = screen.data.file(tab.selected_file) {
                let has_comments = ai.file_question_count(&file.path) > 0
                    || ai.file_note_count(&file.path) > 0
                    || ai.file_github_comment_count(&file.path) > 0;
                if has_comments {
                    hints.push(Hint::new("J/K", " comments "));
                }
            }
            if ai.has_questions() || ai.has_notes() {
                hints.push(Hint::new("z", " clear questions & notes "));
            }
            if ai.has_data() {
                hints.push(Hint::new("Z", " clear reviews "));
            }
            hints.push(Hint::new(",", " settings "));
        }
    }

    if !tab.filter_expr.is_empty() {
        hints.push(Hint {
            key: "F:".to_string(),
            label: format!(" {} ", tab.filter_expr),
        });
    }
    if !tab.search_query.is_empty() {
        hints.push(Hint {
            key: String::new(),
            label: format!(" search: \"{}\" ", tab.search_query),
        });
    }
    if tab.show_unreviewed_only {
        hints.push(Hint {
            key: String::new(),
            label: " [unreviewed] ".to_string(),
        });
    }
    if tab.show_watched && tab.watched_count > 0 {
        hints.push(Hint {
            key: String::new(),
            label: format!(" [watched: {}] ", tab.watched_count),
        });
    }

    hints
}

fn pack_hint_lines(hints: &[Hint], width: usize) -> Vec<Line<'static>> {
    let mut lines: Vec<Line<'static>> = Vec::new();
    let mut current_spans: Vec<Span<'static>> = Vec::new();
    let mut current_w: usize = 1;

    for hint in hints {
        let hw = hint.width();
        if current_w + hw > width && !current_spans.is_empty() {
            lines.push(Line::from(current_spans));
            current_spans = Vec::new();
            current_w = 1;
        }
        if current_spans.is_empty() {
            current_spans.push(Span::raw(" "));
        }
        if !hint.key.is_empty() {
            current_spans.push(Span::styled(hint.key.clone(), styles::key_hint_style()));
        }
        current_spans.push(Span::styled(
            hint.label.clone(),
            if hint.key.is_empty() {
                if hint.label.contains("search") {
                    ratatui::style::Style::default().fg(styles::YELLOW())
                } else {
                    ratatui::style::Style::default().fg(styles::PURPLE())
                }
            } else if hint.key == "F:" {
                ratatui::style::Style::default().fg(styles::YELLOW())
            } else {
                ratatui::style::Style::default().fg(styles::DIM())
            },
        ));
        current_w += hw;
    }
    if !current_spans.is_empty() {
        lines.push(Line::from(current_spans));
    }
    if lines.is_empty() {
        lines.push(Line::from(vec![Span::raw(" ")]));
    }
    lines
}

pub fn bottom_bar_height(screen: &Screen, width: u16) -> u16 {
    match screen.chrome.input_mode {
        InputMode::Comment => 5,
        InputMode::Search
        | InputMode::Confirm(_)
        | InputMode::Filter
        | InputMode::Commit
        | InputMode::RemoteUrl
        | InputMode::BaseBranch
        | InputMode::DismissReason { .. }
        | InputMode::ReviewSummary
        | InputMode::MemoryText => 1,
        InputMode::Normal => {
            let hints = build_hints(screen);
            let lines = pack_hint_lines(&hints, width as usize);
            (lines.len() as u16).max(1)
        }
    }
}

pub fn render_bottom_bar(f: &mut Frame, area: Rect, screen: &Screen) {
    let tab = &screen.tab;
    let panel_bg = ratatui::style::Style::default().bg(styles::PANEL());

    match &screen.chrome.input_mode {
        InputMode::Confirm(action) => {
            let prompt = match action {
                ConfirmAction::DeleteComment { delete: true, close: true } => {
                    "Delete comment? (y) delete (c) close (n/Esc) cancel".to_string()
                }
                ConfirmAction::DeleteComment { delete: true, close: false } => {
                    "Delete comment? (y/n)".to_string()
                }
                ConfirmAction::DeleteComment { delete: false, .. } => {
                    "Close comment? (c) close (n/Esc) cancel".to_string()
                }
                ConfirmAction::DismissFinding => "Dismiss finding: (f) fixed (w) wrong (i) intentional (m) doesn't matter (W/I/M) and remember why (n/Esc) cancel".to_string(),
                ConfirmAction::ApplyFix { file, line } => {
                    format!("apply fix to {file}:{line}  y apply  Esc cancel")
                }
                ConfirmAction::DeleteWatchedFile { path } => {
                    format!("Delete {}? (y/n)", path)
                }
                ConfirmAction::Push => "Push branch to remote? (y/n)".to_string(),
                ConfirmAction::CleanupQuestions { count } => {
                    format!("Clear {} item(s) (questions & notes)? (y/n)", count)
                }
                ConfirmAction::CleanupReviews { count } => {
                    format!("Clear {} review file(s)? (y/n)", count)
                }
                ConfirmAction::RunAgentReview { .. } => {
                    "Clear previous review before running? (y=clear k=keep Esc=cancel)".to_string()
                }
                ConfirmAction::RunAgentQuestions { .. } => {
                    "Clear previous AI answers before running? (y=clear k=keep Esc=cancel)"
                        .to_string()
                }
                ConfirmAction::RunAgentNotes { .. } => {
                    "Clear previous note replies before running? (y=clear k=keep Esc=cancel)"
                        .to_string()
                }
                ConfirmAction::ApprovePR => "Approve this PR on GitHub? (y/n)".to_string(),
                ConfirmAction::RemoveReviewComment => {
                    "Remove this comment from your pending review? (y/n)".to_string()
                }
                ConfirmAction::DeleteMemory => "Delete this memory entry? (y/n)".to_string(),
            };
            let spans = vec![
                Span::styled(
                    " ⚠ ",
                    ratatui::style::Style::default()
                        .fg(styles::BG())
                        .bg(styles::YELLOW())
                        .add_modifier(ratatui::style::Modifier::BOLD),
                ),
                Span::styled(
                    format!(" {} ", prompt),
                    ratatui::style::Style::default().fg(styles::YELLOW()),
                ),
            ];
            let bar = Paragraph::new(Line::from(spans)).style(panel_bg);
            f.render_widget(bar, area);
        }
        InputMode::Comment => {
            let is_question = tab.comment_type == er_service::front_end::ai::CommentType::Question;
            let is_note = tab.comment_type == er_service::front_end::ai::CommentType::Note;
            // Questions and notes share the yellow accent; GitHub comments are cyan.
            let yellow_kind = is_question || is_note;
            let is_reply = tab.comment_reply_to.is_some();
            let is_finding_reply = tab.comment_finding_ref.is_some();
            let (label, accent) = if is_reply {
                (
                    "reply",
                    if yellow_kind {
                        styles::YELLOW()
                    } else {
                        styles::CYAN()
                    },
                )
            } else if is_finding_reply {
                ("response", styles::CYAN())
            } else if tab.comment_review {
                ("review comment", styles::CYAN())
            } else if is_note {
                ("note", styles::YELLOW())
            } else if is_question {
                ("question", styles::YELLOW())
            } else {
                ("comment", styles::CYAN())
            };
            let file_short = tab
                .comment_file
                .rsplit('/')
                .next()
                .unwrap_or(tab.comment_file);
            let target_label = if let Some(ln) = tab.comment_line_num {
                format!("{}:L{}", file_short, ln)
            } else {
                format!("{}:h{}", file_short, tab.comment_hunk + 1)
            };

            let rows = ratatui::layout::Layout::default()
                .direction(ratatui::layout::Direction::Vertical)
                .constraints([
                    ratatui::layout::Constraint::Length(1),
                    ratatui::layout::Constraint::Min(1),
                ])
                .split(area);

            let dim = ratatui::style::Style::default().fg(styles::DIM());
            let mut header_spans = vec![
                Span::styled(
                    format!(" {} ", label),
                    ratatui::style::Style::default()
                        .fg(styles::BG())
                        .bg(accent)
                        .add_modifier(ratatui::style::Modifier::BOLD),
                ),
                Span::styled(
                    format!(" {} ", target_label),
                    ratatui::style::Style::default().fg(styles::DIM()),
                ),
                Span::styled("  ", ratatui::style::Style::default()),
                Span::styled("Enter", styles::key_hint_style()),
                Span::styled(" send  ", dim),
                Span::styled("S+Enter", styles::key_hint_style()),
                Span::styled(" newline  ", dim),
                Span::styled("Tab", styles::key_hint_style()),
                Span::styled(" pause  ", dim),
            ];
            if screen.chrome.can_toggle_comment_type {
                header_spans.push(Span::styled("Ctrl+t", styles::key_hint_style()));
                header_spans.push(Span::styled(" type  ", dim));
            }
            header_spans.push(Span::styled("Esc", styles::key_hint_style()));
            header_spans.push(Span::styled(" cancel", dim));
            let header = Paragraph::new(Line::from(header_spans)).style(panel_bg);
            f.render_widget(header, rows[0]);

            f.render_widget(tab.comment_textarea, rows[1]);
        }
        InputMode::Filter => {
            let spans = vec![
                Span::styled(
                    " filter ",
                    ratatui::style::Style::default()
                        .fg(styles::BG())
                        .bg(styles::YELLOW())
                        .add_modifier(ratatui::style::Modifier::BOLD),
                ),
                Span::styled(
                    format!(" {}", tab.filter_input),
                    ratatui::style::Style::default().fg(styles::TEXT()),
                ),
                Span::styled("█", ratatui::style::Style::default().fg(styles::YELLOW())),
                Span::styled("  ", ratatui::style::Style::default()),
                Span::styled("Enter", styles::key_hint_style()),
                Span::styled(
                    " apply  ",
                    ratatui::style::Style::default().fg(styles::DIM()),
                ),
                Span::styled("Esc", styles::key_hint_style()),
                Span::styled(
                    " cancel",
                    ratatui::style::Style::default().fg(styles::DIM()),
                ),
            ];
            let bar = Paragraph::new(Line::from(spans)).style(panel_bg);
            f.render_widget(bar, area);
        }
        InputMode::MemoryText => {
            let dim = ratatui::style::Style::default().fg(styles::DIM());
            let spans = vec![
                Span::styled(
                    " memory ",
                    ratatui::style::Style::default()
                        .fg(styles::BG())
                        .bg(styles::PURPLE())
                        .add_modifier(ratatui::style::Modifier::BOLD),
                ),
                Span::styled(
                    format!(" {}", screen.chrome.remote_url_input),
                    ratatui::style::Style::default().fg(styles::TEXT()),
                ),
                Span::styled("█", ratatui::style::Style::default().fg(styles::PURPLE())),
                Span::styled("  ", ratatui::style::Style::default()),
                Span::styled("Enter", styles::key_hint_style()),
                Span::styled(" save  ", dim),
                Span::styled("Esc", styles::key_hint_style()),
                Span::styled(" cancel", dim),
            ];
            let bar = Paragraph::new(Line::from(spans)).style(panel_bg);
            f.render_widget(bar, area);
        }
        InputMode::ReviewSummary => {
            let dim = ratatui::style::Style::default().fg(styles::DIM());
            let spans = vec![
                Span::styled(
                    " summary ",
                    ratatui::style::Style::default()
                        .fg(styles::BG())
                        .bg(styles::CYAN())
                        .add_modifier(ratatui::style::Modifier::BOLD),
                ),
                Span::styled(
                    format!(" {}", screen.chrome.remote_url_input),
                    ratatui::style::Style::default().fg(styles::TEXT()),
                ),
                Span::styled("█", ratatui::style::Style::default().fg(styles::CYAN())),
                Span::styled("  ", ratatui::style::Style::default()),
                Span::styled("Enter", styles::key_hint_style()),
                Span::styled(" done  ", dim),
                Span::styled("Esc", styles::key_hint_style()),
                Span::styled(" cancel", dim),
            ];
            let bar = Paragraph::new(Line::from(spans)).style(panel_bg);
            f.render_widget(bar, area);
        }
        InputMode::RemoteUrl => {
            let spans = vec![
                Span::styled(
                    " remote ",
                    ratatui::style::Style::default()
                        .fg(styles::BG())
                        .bg(styles::CYAN())
                        .add_modifier(ratatui::style::Modifier::BOLD),
                ),
                Span::styled(
                    format!(" {}", screen.chrome.remote_url_input),
                    ratatui::style::Style::default().fg(styles::TEXT()),
                ),
                Span::styled("█", ratatui::style::Style::default().fg(styles::CYAN())),
                Span::styled("  ", ratatui::style::Style::default()),
                Span::styled("Enter", styles::key_hint_style()),
                Span::styled(
                    " open  ",
                    ratatui::style::Style::default().fg(styles::DIM()),
                ),
                Span::styled("Esc", styles::key_hint_style()),
                Span::styled(
                    " cancel",
                    ratatui::style::Style::default().fg(styles::DIM()),
                ),
            ];
            let bar = Paragraph::new(Line::from(spans)).style(panel_bg);
            f.render_widget(bar, area);
        }
        InputMode::BaseBranch => {
            let current = tab.base_branch;
            let spans = vec![
                Span::styled(
                    " compare-base ",
                    ratatui::style::Style::default()
                        .fg(styles::BG())
                        .bg(styles::PURPLE())
                        .add_modifier(ratatui::style::Modifier::BOLD),
                ),
                Span::styled(
                    format!(" {} ", screen.chrome.remote_url_input),
                    ratatui::style::Style::default().fg(styles::TEXT()),
                ),
                Span::styled("█", ratatui::style::Style::default().fg(styles::PURPLE())),
                Span::styled("  ", ratatui::style::Style::default()),
                Span::styled(
                    format!("(current: {})", current),
                    ratatui::style::Style::default().fg(styles::DIM()),
                ),
                Span::styled("  ", ratatui::style::Style::default()),
                Span::styled("Enter", styles::key_hint_style()),
                Span::styled(" set  ", ratatui::style::Style::default().fg(styles::DIM())),
                Span::styled("Esc", styles::key_hint_style()),
                Span::styled(
                    " cancel",
                    ratatui::style::Style::default().fg(styles::DIM()),
                ),
            ];
            let bar = Paragraph::new(Line::from(spans)).style(panel_bg);
            f.render_widget(bar, area);
        }
        InputMode::DismissReason {
            kind_label,
            remember,
        } => {
            let verb = if *remember { "remember why" } else { "dismiss" };
            let spans = vec![
                Span::styled(
                    format!(" {verb}: {kind_label} "),
                    ratatui::style::Style::default()
                        .fg(styles::BG())
                        .bg(styles::PURPLE())
                        .add_modifier(ratatui::style::Modifier::BOLD),
                ),
                Span::styled(
                    format!(" {} ", screen.chrome.remote_url_input),
                    ratatui::style::Style::default().fg(styles::TEXT()),
                ),
                Span::styled("█", ratatui::style::Style::default().fg(styles::PURPLE())),
                Span::styled("  ", ratatui::style::Style::default()),
                Span::styled(
                    "reason (optional)",
                    ratatui::style::Style::default().fg(styles::DIM()),
                ),
                Span::styled("  ", ratatui::style::Style::default()),
                Span::styled("Enter", styles::key_hint_style()),
                Span::styled(
                    " dismiss  ",
                    ratatui::style::Style::default().fg(styles::DIM()),
                ),
                Span::styled("Esc", styles::key_hint_style()),
                Span::styled(
                    " cancel",
                    ratatui::style::Style::default().fg(styles::DIM()),
                ),
            ];
            let bar = Paragraph::new(Line::from(spans)).style(panel_bg);
            f.render_widget(bar, area);
        }
        InputMode::Search => {
            let spans = vec![
                Span::styled(" /", styles::key_hint_style()),
                Span::styled(
                    format!(" {}", tab.search_query),
                    ratatui::style::Style::default().fg(styles::TEXT()),
                ),
                Span::styled("█", ratatui::style::Style::default().fg(styles::BLUE())),
                Span::styled("  ", ratatui::style::Style::default()),
                Span::styled("Enter", styles::key_hint_style()),
                Span::styled(
                    " confirm  ",
                    ratatui::style::Style::default().fg(styles::DIM()),
                ),
                Span::styled("Esc", styles::key_hint_style()),
                Span::styled(
                    " cancel",
                    ratatui::style::Style::default().fg(styles::DIM()),
                ),
            ];
            let bar = Paragraph::new(Line::from(spans)).style(panel_bg);
            f.render_widget(bar, area);
        }
        InputMode::Commit => {
            let spans = vec![
                Span::styled(
                    " commit ",
                    ratatui::style::Style::default()
                        .fg(styles::BG())
                        .bg(styles::GREEN())
                        .add_modifier(ratatui::style::Modifier::BOLD),
                ),
                Span::styled(
                    format!(" {}", tab.commit_input),
                    ratatui::style::Style::default().fg(styles::TEXT()),
                ),
                Span::styled("█", ratatui::style::Style::default().fg(styles::GREEN())),
                Span::styled("  ", ratatui::style::Style::default()),
                Span::styled("Enter", styles::key_hint_style()),
                Span::styled(
                    " commit  ",
                    ratatui::style::Style::default().fg(styles::DIM()),
                ),
                Span::styled("Esc", styles::key_hint_style()),
                Span::styled(
                    " cancel",
                    ratatui::style::Style::default().fg(styles::DIM()),
                ),
            ];
            let bar = Paragraph::new(Line::from(spans)).style(panel_bg);
            f.render_widget(bar, area);
        }
        InputMode::Normal => {
            let hints = build_hints(screen);
            let lines = pack_hint_lines(&hints, area.width as usize);

            let row_count = lines.len() as u16;
            let constraints: Vec<ratatui::layout::Constraint> = (0..row_count)
                .map(|_| ratatui::layout::Constraint::Length(1))
                .collect();
            let rows = ratatui::layout::Layout::default()
                .direction(ratatui::layout::Direction::Vertical)
                .constraints(constraints)
                .split(area);

            // rows has exactly row_count slots; the break below guards against
            // pack_hint_lines producing more lines than were budgeted at layout time.
            for (i, line) in lines.into_iter().enumerate() {
                if i >= rows.len() {
                    break;
                }
                let bar = Paragraph::new(line).style(panel_bg);
                f.render_widget(bar, rows[i]);
            }
        }
    }
}

pub fn render_watch_notification(f: &mut Frame, area: Rect, message: &str) {
    let char_count = message.chars().count().min(u16::MAX as usize - 4);
    let notif_width = char_count as u16 + 4;
    let notif_x = area.x + area.width.saturating_sub(notif_width + 2);
    let notif_y = area.y + 2;

    let notif_area = Rect {
        x: notif_x,
        y: notif_y,
        width: notif_width.min(area.width),
        height: 1,
    };

    let notif = Paragraph::new(Line::from(vec![
        Span::styled(" ● ", ratatui::style::Style::default().fg(styles::GREEN())),
        Span::styled(message, ratatui::style::Style::default().fg(styles::TEXT())),
        Span::raw(" "),
    ]))
    .style(
        ratatui::style::Style::default()
            .bg(styles::PANEL())
            .fg(styles::TEXT()),
    );

    f.render_widget(notif, notif_area);
}

/// Persistent banner for a config file that failed to load. Unlike the watch
/// toast, it stays on screen until a reload clears the error.
pub fn render_config_error_banner(f: &mut Frame, area: Rect, message: &str) {
    let char_count = message.chars().count().min(u16::MAX as usize - 4);
    let width = (char_count as u16 + 4).min(area.width);
    let x = area.x + area.width.saturating_sub(width + 2);
    let banner_area = Rect {
        x,
        y: area.y + 2,
        width,
        height: 1,
    };
    let banner = Paragraph::new(Line::from(vec![
        Span::styled(" ! ", ratatui::style::Style::default().fg(styles::RED())),
        Span::styled(message, ratatui::style::Style::default().fg(styles::TEXT())),
        Span::raw(" "),
    ]))
    .style(
        ratatui::style::Style::default()
            .bg(styles::PANEL())
            .fg(styles::TEXT()),
    );

    f.render_widget(banner, banner_area);
}

#[cfg(test)]
mod tests {
    use super::*;
    use er_service::test_support::er_core;

    #[test]
    fn spans_width_correct_counting() {
        let spans = vec![Span::raw("hello"), Span::raw(" "), Span::raw("world")];
        assert_eq!(spans_width(&spans), 11);
    }

    #[test]
    fn open_findings_label_cases() {
        let open = |must_fix, nits, pre_existing| OpenFindings {
            must_fix,
            nits,
            pre_existing,
        };
        assert_eq!(open_findings_label(&open(0, 0, 0), true), "✓ answered");
        assert_eq!(open_findings_label(&open(2, 0, 0), false), "2 open");
        assert_eq!(open_findings_label(&open(2, 1, 0), false), "2 open +1 nit");
        assert_eq!(open_findings_label(&open(0, 3, 0), false), "0 open +3 nits");
        assert_eq!(
            open_findings_label(&open(1, 2, 1), false),
            "1 open +2 nits +1 pre-existing"
        );
        assert_eq!(open_findings_label(&open(0, 0, 0), false), "0 open");
    }

    #[test]
    fn spans_width_empty() {
        let spans: Vec<Span> = vec![];
        assert_eq!(spans_width(&spans), 0);
    }

    /// The counts render last on the branch row, so a narrow terminal cuts
    /// them before the merge warning.
    #[test]
    fn top_bar_puts_line_counts_after_the_merge_warning() {
        use er_core::diff::DiffFile;
        use er_core::status::FileStatus;
        let file = |path: &str, adds| DiffFile {
            path: path.to_string(),
            status: FileStatus::Modified,
            hunks: vec![],
            adds,
            dels: 0,
            compacted: false,
            raw_hunk_count: 0,
            similarity: None,
        };
        let mut scene = crate::service::golden_tests::section_scene();
        scene.files(vec![file("src/lib.rs", 10), file("src/lib.test.ts", 30)]);
        scene.content.tab.mode = DiffMode::Conflicts;
        scene.merge(true, 0);

        let backend = ratatui::backend::TestBackend::new(200, 2);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal
            .draw(|f| {
                let screen = crate::service::golden_tests::screen_of(&scene);
                render_top_bar(f, f.area(), &screen);
            })
            .unwrap();
        let buffer = terminal.backend().buffer();
        let row: String = (0..200)
            .map(|x| buffer[(x, 0)].symbol().to_string())
            .collect();

        let merge = row.find("[merge in progress]").expect(&row);
        let counts = row.find("+40 -0").expect(&row);
        assert!(merge < counts, "{row}");
        assert!(row.contains("code +10 -0"), "{row}");
    }

    fn stats_of(files: &[(&'static str, usize, usize)]) -> er_core::diff::ProdDiffStats {
        er_core::diff::ProdDiffStats::summarize(files.iter().copied(), er_core::diff::classify_path)
    }

    fn text_of(spans: &[Span]) -> String {
        spans.iter().map(|s| s.content.as_ref()).collect()
    }

    #[test]
    fn line_stats_show_code_pair_when_tests_moved_the_number() {
        let stats = stats_of(&[("src/lib.rs", 10, 2), ("src/lib.test.ts", 30, 0)]);
        assert_eq!(text_of(&line_stat_spans(&stats)), "  +40 -2 · code +10 -2");
    }

    #[test]
    fn line_stats_skip_code_pair_when_everything_is_code() {
        let stats = stats_of(&[("src/lib.rs", 10, 2)]);
        assert_eq!(text_of(&line_stat_spans(&stats)), "  +10 -2");
    }

    #[test]
    fn line_stats_empty_for_empty_diff() {
        assert!(line_stat_spans(&stats_of(&[])).is_empty());
    }

    #[test]
    fn pack_hint_lines_fits_in_one_line() {
        let hints = vec![Hint::new("j/k", " nav "), Hint::new("n/N", " hunks ")];
        let lines = pack_hint_lines(&hints, 80);
        assert_eq!(lines.len(), 1);
    }

    #[test]
    fn pack_hint_lines_wraps_to_multiple_lines() {
        let hints = vec![
            Hint::new("j/k", " navigate "),
            Hint::new("n/N", " hunks "),
            Hint::new("^q", " quit "),
            Hint::new("f", " filter "),
            Hint::new("!", " unreviewed "),
            Hint::new(",", " settings "),
        ];
        let lines = pack_hint_lines(&hints, 20);
        assert!(lines.len() > 1);
    }

    #[test]
    fn pack_hint_lines_empty_returns_one_line() {
        let hints: Vec<Hint> = vec![];
        let lines = pack_hint_lines(&hints, 80);
        assert_eq!(lines.len(), 1);
    }

    #[test]
    fn hint_width_includes_key_and_label() {
        let hint = Hint::new("j/k", " nav ");
        assert_eq!(hint.width(), 8);
    }
}
