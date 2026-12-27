use ratatui::{
    layout::{Constraint, Layout, Rect},
    text::{Line, Span},
    widgets::{Block, Borders, Clear, Padding, Paragraph},
    Frame,
};

use super::highlight::Highlighter;
use super::styles;
use super::syntax::{clip_chars, MAX_HIGHLIGHT_CHARS};
use super::utils::word_wrap;
use crate::screen::view::SplitSide;
use crate::screen::watched::{SnapshotDiff, WatchedContent, LARGE_FILE_BYTES};
use crate::screen::{Screen, TabView};
use er_service::front_end::ai::AiState;
use er_service::front_end::ai::{CommentRef, CommentType, Finding, Place, RiskLevel};
use er_service::front_end::config::ErConfig;
use er_service::front_end::git::{DiffFile, DiffHunk, DiffLine, LineType};
use er_service::front_end::tab_identity::DiffMode;

/// Expand tab characters to spaces based on configured tab width.
/// Uses column-aware expansion (tabs align to tab stops, not fixed width).
fn expand_tabs(line: &str, tab_width: u8) -> String {
    if !line.contains('\t') {
        return line.to_string();
    }
    let tw = (tab_width as usize).max(1);
    let mut result = String::with_capacity(line.len() + 16);
    let mut col = 0;
    for ch in line.chars() {
        if ch == '\t' {
            let spaces = tw - (col % tw);
            for _ in 0..spaces {
                result.push(' ');
            }
            col += spaces;
        } else {
            result.push(ch);
            col += 1;
        }
    }
    result
}

fn unwrapped_content(line: &str, tab_width: u8, h_scroll: u16, width: u16) -> String {
    let columns = usize::from(h_scroll) + usize::from(width);
    expand_tabs(
        clip_chars(line, columns.max(MAX_HIGHLIGHT_CHARS)),
        tab_width,
    )
}

const VIRTUALIZE_THRESHOLD: usize = 200;
const VIRTUALIZE_WRAPPED_BYTES: usize = 20_000;

fn needs_viewport(file: &DiffFile, wrap_lines: bool) -> bool {
    let lines = || file.hunks.iter().flat_map(|hunk| &hunk.lines);
    lines().count() > VIRTUALIZE_THRESHOLD
        || (wrap_lines
            && lines().map(|line| line.content.len()).sum::<usize>() > VIRTUALIZE_WRAPPED_BYTES)
}

const LARGE_FILE_WARNING_LINES: usize = 2000;

/// Blank unified gutter matching `format!("{} {} \u{2502}", "    ", "    ")`
const BLANK_UNIFIED_GUTTER: &str = "          \u{2502}";

/// Blank split gutter matching `format!("{} \u{2502}", "    ")`
const BLANK_SPLIT_GUTTER: &str = "     \u{2502}";

/// A paired row in split diff view. Both panes advance `logical_line` by the same
/// `row_height` so they stay vertically aligned regardless of wrap asymmetry.
struct TuiSplitRow<'a> {
    left: Option<SplitCell<'a>>,
    right: Option<SplitCell<'a>>,
}

struct SplitCell<'a> {
    line_idx: usize,
    line: &'a er_service::front_end::git::DiffLine,
}

/// Build aligned split rows from a hunk, pairing consecutive del/add runs by index.
/// Mirrors `splitRows()` in `desktop-ui/src/lib/splitRows.ts`.
fn build_split_rows(hunk: &er_service::front_end::git::DiffHunk) -> Vec<TuiSplitRow<'_>> {
    let mut rows = Vec::new();
    let mut i = 0;
    let lines = &hunk.lines;
    while i < lines.len() {
        match lines[i].line_type {
            LineType::Context | LineType::Fold(_) => {
                rows.push(TuiSplitRow {
                    left: Some(SplitCell {
                        line_idx: i,
                        line: &lines[i],
                    }),
                    right: Some(SplitCell {
                        line_idx: i,
                        line: &lines[i],
                    }),
                });
                i += 1;
            }
            LineType::Delete | LineType::Add => {
                let mut del_idxs: Vec<usize> = Vec::new();
                while i < lines.len() && lines[i].line_type == LineType::Delete {
                    del_idxs.push(i);
                    i += 1;
                }
                let mut add_idxs: Vec<usize> = Vec::new();
                while i < lines.len() && lines[i].line_type == LineType::Add {
                    add_idxs.push(i);
                    i += 1;
                }
                let max_len = del_idxs.len().max(add_idxs.len());
                for k in 0..max_len {
                    rows.push(TuiSplitRow {
                        left: del_idxs.get(k).map(|&idx| SplitCell {
                            line_idx: idx,
                            line: &lines[idx],
                        }),
                        right: add_idxs.get(k).map(|&idx| SplitCell {
                            line_idx: idx,
                            line: &lines[idx],
                        }),
                    });
                }
            }
        }
    }
    rows
}

const fn comment_layer_visible(tab: &TabView, comment: &CommentRef<'_>) -> bool {
    let visible = match comment {
        CommentRef::Question(_) | CommentRef::Note(_) => tab.layers.show_questions,
        CommentRef::GithubComment(_) => tab.layers.show_github_comments,
    };
    visible && !(tab.layers.hide_resolved && comment.is_resolved())
}

/// Resolve comments for a hunk using line-range fallback (matches desktop).
///
/// Uses the @@ header span (`hunk.new_count` / `hunk.old_count`), not the
/// visible Context+Add count. j/k auto-expand refetches tiny files with
/// full-file context; `fold_context_lines` then hides the long runs, so the
/// visible count is much smaller than the header span. A GitHub comment on an
/// add after the fold (still at its real `new_num`) would miss the hunk until
/// the next refresh if we matched on visible lines.
fn comments_for_hunk_resolved<'a>(
    ai: &'a AiState,
    path: &str,
    hunk_idx: usize,
    hunk: &DiffHunk,
) -> Vec<CommentRef<'a>> {
    ai.comments_for_diff_hunk(path, hunk_idx, hunk)
}

fn hunk_level_comments<'a>(ai: &AiState, anchors: &'a [CommentRef<'a>]) -> Vec<&'a CommentRef<'a>> {
    anchors
        .iter()
        .filter(|c| {
            c.in_reply_to().is_none()
                && ai
                    .comment_placed(c)
                    .is_some_and(|at| at.line_start.is_none())
        })
        .collect()
}

fn line_comments_at<'a>(
    ai: &AiState,
    anchors: &'a [CommentRef<'a>],
    line_num: usize,
) -> Vec<&'a CommentRef<'a>> {
    anchors
        .iter()
        .filter(|c| {
            c.in_reply_to().is_none()
                && ai
                    .comment_placed(c)
                    .is_some_and(|at| at.line_start == Some(line_num))
        })
        .collect()
}

#[cfg(test)]
thread_local! {
    static HUNK_LINES_READ: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
fn count_hunk_line() {
    HUNK_LINES_READ.with(|read| read.set(read.get() + 1));
}

/// Matches desktop `findingRendersInline` / `skipDelDuplicate`: when a line was
/// modified (delete + add at the same new-side number), render the comment once
/// on the add/context row, not again on the delete row.
fn should_render_inline_line_comment(
    diff_line: &DiffLine,
    hunk: &DiffHunk,
    line_num: usize,
) -> bool {
    if diff_line.new_num == Some(line_num) {
        return true;
    }
    if diff_line.old_num == Some(line_num)
        && matches!(diff_line.line_type, LineType::Delete)
        && hunk.lines.iter().any(|l| {
            #[cfg(test)]
            count_hunk_line();
            l.new_num == Some(line_num)
        })
    {
        return false;
    }
    diff_line.old_num == Some(line_num)
}

/// Line-anchored findings to render inline for a given diff mode.
///
/// `Branch` matches by `hunk_index` (the review was generated against this exact
/// branch diff, so hunk indices align). Every other diff that a review can be
/// viewed against — a working-tree diff (`Unstaged`/`Staged`) or a PR head-vs-base
/// diff (`PrDiff`, incl. remote `gh pr diff`) — may not share the review's hunk
/// indexing, so those match by line only. This mirrors the desktop's
/// `findingMatchesHunk` rule (`mode !== "branch"` → line-only). Routing all four
/// render sites through this one dispatch keeps them from drifting apart.
fn line_findings_for_mode<'a>(
    ai: &'a er_service::front_end::ai::AiState,
    mode: DiffMode,
    path: &str,
    hunk_idx: usize,
    new_line_num: usize,
    layers: &er_service::front_end::ai::InlineLayers,
) -> Vec<&'a Finding> {
    match mode {
        DiffMode::Branch => ai.findings_for_line(path, hunk_idx, new_line_num, layers),
        DiffMode::Unstaged | DiffMode::Staged | DiffMode::PrDiff => {
            ai.findings_for_line_by_range(path, new_line_num, layers)
        }
        DiffMode::History | DiffMode::Conflicts | DiffMode::Hidden | DiffMode::Tour => vec![],
    }
}

/// Hunk-level findings (no line anchor) to render after a hunk, for a given diff
/// mode. Same `Branch`-exact vs everything-else-by-range dispatch as
/// [`line_findings_for_mode`].
fn hunk_findings_for_mode<'a>(
    ai: &'a er_service::front_end::ai::AiState,
    mode: DiffMode,
    path: &str,
    hunk: &DiffHunk,
    hunk_idx: usize,
    total_hunks: usize,
    layers: &er_service::front_end::ai::InlineLayers,
) -> Vec<&'a Finding> {
    match mode {
        DiffMode::Branch => ai.findings_for_hunk(path, hunk_idx, total_hunks, layers),
        DiffMode::Unstaged | DiffMode::Staged | DiffMode::PrDiff => ai
            .findings_for_hunk_by_line_range(
                path,
                hunk.new_start,
                hunk.new_count,
                hunk_idx,
                total_hunks,
                layers,
            ),
        DiffMode::History | DiffMode::Conflicts | DiffMode::Hidden | DiffMode::Tour => vec![],
    }
}

/// Number of terminal rows this cell will occupy given wrapping settings.
/// Uses the same pipeline as rendering: `expand_tabs` then `word_wrap`.
fn cell_wrap_height(
    cell: Option<&SplitCell<'_>>,
    wrap: bool,
    wrap_width: usize,
    tab_width: u8,
) -> usize {
    match cell {
        None => 1,
        Some(c) => {
            if let LineType::Fold(_) = c.line.line_type {
                return 1;
            }
            if wrap && !c.line.content.is_empty() {
                let expanded = expand_tabs(&c.line.content, tab_width);
                word_wrap(&expanded, wrap_width.max(1)).len().max(1)
            } else {
                1
            }
        }
    }
}

/// Pad `lines` with empty BG-styled rows so the Paragraph fills the entire visible area.
/// Without this, Ratatui's double-buffer reuses the previous frame's cell content for rows
/// below the Paragraph's last text line, causing stale content to bleed through.
fn pad_lines_to_fill(lines: &mut Vec<Line<'_>>, scroll_y: u16, visible_height: u16) {
    let needed = scroll_y as usize + visible_height as usize;
    while lines.len() < needed {
        lines.push(Line::from("").style(ratatui::style::Style::default().bg(styles::BG())));
    }
}

/// Logical rows a pane builds: the whole file when it is small, otherwise a
/// buffer around the viewport (`VIRTUALIZE_THRESHOLD`).
#[derive(Clone, Copy)]
struct RenderWindow {
    start: usize,
    end: usize,
}

impl RenderWindow {
    const fn contains(self, logical_line: usize) -> bool {
        logical_line >= self.start && logical_line < self.end
    }
}

struct BlockEmitter<'t> {
    tab: &'t TabView<'t>,
    ai: &'t AiState,
    window: RenderWindow,
    width: u16,
    side: Option<SplitSide>,
}

impl BlockEmitter<'_> {
    /// Render one block and advance `logical_line` by its height. The rows are kept
    /// only when the block's first row is inside the window. The split Old pane
    /// emits blank rows of the same height instead, so both panes stay aligned.
    /// `render` is told whether focus highlighting applies (never on Old).
    fn push<'a>(
        &self,
        lines: &mut Vec<Line<'a>>,
        logical_line: &mut usize,
        render: impl FnOnce(&mut Vec<Line<'a>>, bool),
    ) {
        if self.side == Some(SplitSide::Old) {
            let mut tmp: Vec<Line<'a>> = Vec::new();
            render(&mut tmp, false);
            let n = tmp.len();
            for k in 0..n {
                if self.window.contains(*logical_line + k) {
                    lines.push(
                        Line::from("").style(ratatui::style::Style::default().bg(styles::BG())),
                    );
                }
            }
            *logical_line += n;
            return;
        }
        let pre_len = lines.len();
        render(lines, true);
        let n = lines.len() - pre_len;
        if !self.window.contains(*logical_line) {
            lines.truncate(pre_len);
        }
        *logical_line += n;
    }

    fn comment_focused(&self, id: &str) -> bool {
        self.tab.focused_comment_id == Some(id)
    }

    fn comment_thread(
        &self,
        lines: &mut Vec<Line<'_>>,
        logical_line: &mut usize,
        comment: &CommentRef<'_>,
        inline: bool,
    ) {
        self.push(lines, logical_line, |l, focus| {
            let focused = focus && self.comment_focused(comment.id());
            let place = self.ai.comment_place(comment);
            let line = self.ai.comment_placed(comment).and_then(|at| at.line_start);
            render_comment_lines(l, comment, (line, place), self.width, (inline, focused));
        });
        for reply in &self.ai.replies_to(comment.id()) {
            self.push(lines, logical_line, |l, focus| {
                let focused = focus && self.comment_focused(reply.id());
                render_reply_lines(l, reply, self.width, inline, focused);
            });
        }
    }

    fn finding(
        &self,
        lines: &mut Vec<Line<'_>>,
        logical_line: &mut usize,
        finding: &Finding,
        file_stale: bool,
    ) {
        self.push(lines, logical_line, |l, focus| {
            let focused = focus && self.tab.focused_finding_id == Some(finding.id.as_str());
            render_finding_banner(l, finding, self.width, file_stale, focused);
        });
    }

    fn finding_responses(
        &self,
        lines: &mut Vec<Line<'_>>,
        logical_line: &mut usize,
        finding: &Finding,
    ) {
        let layers = &self.tab.layers;
        for fc in &self.ai.comments_for_finding(&finding.id) {
            if !layers.show_github_comments || (layers.hide_resolved && fc.is_resolved()) {
                continue;
            }
            self.push(lines, logical_line, |l, focus| {
                let focused = focus && self.comment_focused(fc.id());
                render_reply_lines(l, fc, self.width, false, focused);
            });
        }
    }
}

pub fn render(f: &mut Frame, area: Rect, screen: &Screen, hl: &mut Highlighter) {
    let tab = &screen.tab;
    let ai = screen.data.ai;

    if tab.mode == DiffMode::History {
        render_history_diff(f, area, screen, hl);
        return;
    }

    if tab.mode == DiffMode::Tour {
        render_tour_diff(f, area, screen, hl);
        return;
    }

    if let Some(watched) = tab.selected_watched {
        render_watched(f, area, screen, &watched.path, watched.size);
        return;
    }

    let file = match tab.selected_diff_file {
        Some(f) => f,
        None => {
            render_empty(f, area);
            return;
        }
    };

    if file.compacted {
        render_compacted(f, area, file);
        return;
    }

    let in_overlay = tab.layers.show_ai_findings;
    let file_stale = ai.is_file_stale(&file.path);

    let total_hunks = file.hunks.len();

    let total_diff_lines: usize = file.hunks.iter().map(|h| h.lines.len()).sum();
    let wrap_lines = screen.chrome.config.display.wrap_lines;
    let use_viewport = needs_viewport(file, wrap_lines);

    let context_suffix = match tab.context_overrides.get(&file.path).copied() {
        Some(99999) => " [full context]".to_string(),
        Some(n) if n != 3 => format!(" [context: {}]", n),
        _ => String::new(),
    };
    let title = if total_diff_lines > LARGE_FILE_WARNING_LINES {
        format!(
            " {} \u{26a0} +{} lines{} ",
            file.path, total_diff_lines, context_suffix
        )
    } else {
        format!(" {}{} ", file.path, context_suffix)
    };

    let viewport_height = area.height as usize;
    let buffer_lines = if use_viewport { 20 } else { 0 };
    let scroll = tab.diff_scroll as usize;
    let render_start = if use_viewport {
        scroll.saturating_sub(buffer_lines)
    } else {
        0
    };
    let render_end = if use_viewport {
        scroll + viewport_height + buffer_lines
    } else {
        usize::MAX
    };

    let mut lines: Vec<Line> = Vec::with_capacity(if use_viewport {
        viewport_height + buffer_lines * 2
    } else {
        total_diff_lines + total_hunks * 2 + 4
    });
    let mut logical_line: usize = 0;
    let blocks = BlockEmitter {
        tab,
        ai,
        window: RenderWindow {
            start: render_start,
            end: render_end,
        },
        width: area.width,
        side: None,
    };

    let mut header_spans = vec![
        Span::styled(
            format!("  {} ", file.status.symbol()),
            styles::status_style(&file.status),
        ),
        Span::styled(
            &file.path,
            ratatui::style::Style::default().fg(styles::BRIGHT()),
        ),
        Span::styled(
            format!("  +{} -{}", file.adds, file.dels),
            ratatui::style::Style::default().fg(styles::DIM()),
        ),
    ];

    let show_ai_header = tab.layers.show_ai_findings || tab.panel.is_some();
    if show_ai_header {
        if let Some(fr) = ai.file_review(&file.path) {
            let risk_style = if file_stale {
                styles::stale_style()
            } else {
                match fr.risk {
                    RiskLevel::High => styles::risk_high(),
                    RiskLevel::Medium => styles::risk_medium(),
                    RiskLevel::Low => styles::risk_low(),
                    RiskLevel::Info => ratatui::style::Style::default().fg(styles::BLUE()),
                }
            };
            let risk_label = match fr.risk {
                RiskLevel::High => "HIGH",
                RiskLevel::Medium => "MED",
                RiskLevel::Low => "LOW",
                RiskLevel::Info => "INFO",
            };
            header_spans.push(Span::styled("  ", ratatui::style::Style::default()));
            header_spans.push(Span::styled(format!("Risk {risk_label}"), risk_style));
            if !fr.risk_reason.is_empty() {
                header_spans.push(Span::styled(
                    format!(" — {}", fr.risk_reason),
                    ratatui::style::Style::default().fg(styles::DIM()),
                ));
            }
        }
    }

    if logical_line >= render_start && logical_line < render_end {
        lines.push(Line::from(header_spans));
    }
    logical_line += 1;

    if in_overlay {
        if let Some(fr) = ai.file_review(&file.path) {
            if !fr.summary.is_empty() {
                if logical_line >= render_start && logical_line < render_end {
                    lines.push(Line::from(vec![Span::styled(
                        format!("  \u{2139} {}", fr.summary),
                        ratatui::style::Style::default().fg(styles::MUTED()),
                    )]));
                }
                logical_line += 1;
            }
        }
    }

    if logical_line >= render_start && logical_line < render_end {
        lines.push(Line::from(""));
    }
    logical_line += 1;

    {
        let unanchored = ai.comments_for_file_unanchored(&file.path);
        for comment in &unanchored {
            let visible = match comment {
                CommentRef::Question(_) | CommentRef::Note(_) => tab.layers.show_questions,
                CommentRef::GithubComment(_) => tab.layers.show_github_comments,
            };
            if !visible {
                continue;
            }
            if tab.layers.hide_resolved && comment.is_resolved() {
                continue;
            }
            blocks.comment_thread(&mut lines, &mut logical_line, comment, false);
        }
    }

    // Unified gutter: "{old_num} {new_num} │" = 4+1+4+1+1=11 chars, plus prefix char = 12 total
    let unified_gutter_width: u16 = 12;
    let unified_wrap_width = (area
        .width
        .saturating_sub(1)
        .saturating_sub(unified_gutter_width)) as usize;

    'hunks: for (hunk_idx, hunk) in file.hunks.iter().enumerate() {
        let is_current = hunk_idx == tab.current_hunk;
        let hunk_anchors = comments_for_hunk_resolved(ai, &file.path, hunk_idx, hunk);

        if use_viewport && logical_line > render_end + buffer_lines {
            break;
        }

        if logical_line >= render_start && logical_line < render_end {
            let marker = if is_current { "\u{25b6}" } else { " " };
            lines.push(
                Line::from(vec![
                    Span::styled(
                        format!(" {} ", marker),
                        if is_current {
                            ratatui::style::Style::default()
                                .fg(styles::CYAN())
                                .bg(styles::HUNK_BG())
                        } else {
                            ratatui::style::Style::default()
                                .fg(styles::DIM())
                                .bg(styles::HUNK_BG())
                        },
                    ),
                    Span::styled(&hunk.header, styles::hunk_header_style()),
                ])
                .style(styles::hunk_header_style()),
            );
        }
        logical_line += 1;

        {
            for comment in hunk_level_comments(ai, &hunk_anchors) {
                if !comment_layer_visible(tab, comment) {
                    continue;
                }
                blocks.comment_thread(&mut lines, &mut logical_line, comment, false);
            }
        }

        for (line_idx, diff_line) in hunk.lines.iter().enumerate() {
            if logical_line >= render_end {
                break 'hunks;
            }
            #[cfg(test)]
            count_hunk_line();
            if let LineType::Fold(hidden) = diff_line.line_type {
                if logical_line >= render_start && logical_line < render_end {
                    let fold_text = format!(" ··· {} lines ···", hidden);
                    let fold_style = ratatui::style::Style::default().fg(styles::MUTED());
                    lines.push(Line::from(vec![Span::styled(fold_text, fold_style)]));
                }
                logical_line += 1;
                continue;
            }

            let is_selected_line = is_current && tab.current_line == Some(line_idx);

            let old_num = diff_line
                .old_num
                .map(|n| format!("{:>4}", n))
                .unwrap_or_else(|| "    ".to_string());
            let new_num = diff_line
                .new_num
                .map(|n| format!("{:>4}", n))
                .unwrap_or_else(|| "    ".to_string());

            let (prefix, base_style) = if is_selected_line {
                match diff_line.line_type {
                    LineType::Add => ("+", styles::line_cursor_add()),
                    LineType::Delete => ("-", styles::line_cursor_del()),
                    LineType::Context => (" ", styles::line_cursor()),
                    LineType::Fold(_) => unreachable!(),
                }
            } else {
                match diff_line.line_type {
                    LineType::Add => ("+", styles::add_style()),
                    LineType::Delete => ("-", styles::del_style()),
                    LineType::Context => (" ", styles::default_style()),
                    LineType::Fold(_) => unreachable!(),
                }
            };

            let gutter_style = if is_selected_line {
                ratatui::style::Style::default()
                    .fg(styles::BRIGHT())
                    .bg(styles::LINE_CURSOR_BG())
            } else {
                match diff_line.line_type {
                    LineType::Add => ratatui::style::Style::default()
                        .fg(styles::DIM())
                        .bg(styles::ADD_BG()),
                    LineType::Delete => ratatui::style::Style::default()
                        .fg(styles::DIM())
                        .bg(styles::DEL_BG()),
                    LineType::Context => ratatui::style::Style::default().fg(styles::DIM()),
                    LineType::Fold(_) => unreachable!(),
                }
            };

            if wrap_lines && !diff_line.content.is_empty() {
                // Wrap the content and emit multiple logical lines.
                // Segments are owned Strings; highlight them and convert to Span<'static>
                // so they can safely outlive the local `segments` Vec.
                let content =
                    expand_tabs(&diff_line.content, screen.chrome.config.display.tab_width);
                let segments = word_wrap(&content, unified_wrap_width.max(1));
                for (seg_idx, segment) in segments.iter().enumerate() {
                    let visible = blocks.window.contains(logical_line);
                    logical_line += 1;
                    if !visible {
                        continue;
                    }
                    let mut spans: Vec<Span<'static>> = if seg_idx == 0 {
                        vec![
                            Span::styled(format!("{} {} \u{2502}", old_num, new_num), gutter_style),
                            Span::styled(prefix, base_style),
                        ]
                    } else {
                        vec![
                            Span::styled(BLANK_UNIFIED_GUTTER, gutter_style),
                            Span::styled(" ", base_style),
                        ]
                    };
                    // highlight_line borrows `segment`, so we eagerly clone span text to 'static
                    let highlighted: Vec<Span<'static>> = hl
                        .highlight_line(segment, &file.path, held_first_line(file), base_style)
                        .into_iter()
                        .map(|s| Span::styled(s.content.into_owned(), s.style))
                        .collect();
                    spans.extend(highlighted);
                    spans.push(Span::styled(" ".repeat(area.width as usize), base_style));
                    lines.push(Line::from(spans).style(base_style));
                }
            } else {
                if logical_line >= render_start && logical_line < render_end {
                    let mut spans = vec![
                        Span::styled(format!("{} {} \u{2502}", old_num, new_num), gutter_style),
                        Span::styled(prefix, base_style),
                    ];

                    if diff_line.content.is_empty() {
                        spans.push(Span::styled("", base_style));
                    } else {
                        let content = unwrapped_content(
                            &diff_line.content,
                            screen.chrome.config.display.tab_width,
                            tab.h_scroll,
                            area.width,
                        );
                        let highlighted: Vec<Span<'static>> = hl
                            .highlight_line(&content, &file.path, held_first_line(file), base_style)
                            .into_iter()
                            .map(|s| Span::styled(s.content.into_owned(), s.style))
                            .collect();
                        spans.extend(highlighted);
                    }

                    spans.push(Span::styled(" ".repeat(area.width as usize), base_style));
                    lines.push(Line::from(spans).style(base_style));
                }
                logical_line += 1;
            }

            if let Some(line_num) = diff_line.new_num.or(diff_line.old_num) {
                for comment in line_comments_at(ai, &hunk_anchors, line_num) {
                    if !comment_layer_visible(tab, comment)
                        || !should_render_inline_line_comment(diff_line, hunk, line_num)
                    {
                        continue;
                    }
                    blocks.comment_thread(&mut lines, &mut logical_line, comment, true);
                }
            }

            if let Some(new_line_num) = diff_line.new_num.filter(|_| in_overlay) {
                let line_findings = line_findings_for_mode(
                    ai,
                    tab.mode,
                    &file.path,
                    hunk_idx,
                    new_line_num,
                    tab.layers,
                );
                for finding in &line_findings {
                    blocks.finding(&mut lines, &mut logical_line, finding, file_stale);
                    blocks.finding_responses(&mut lines, &mut logical_line, finding);
                }
            }
        }

        if in_overlay {
            let total_hunks = file.hunks.len();
            let findings = hunk_findings_for_mode(
                ai,
                tab.mode,
                &file.path,
                hunk,
                hunk_idx,
                total_hunks,
                tab.layers,
            );
            for finding in &findings {
                blocks.finding(&mut lines, &mut logical_line, finding, file_stale);
                blocks.finding_responses(&mut lines, &mut logical_line, finding);
            }
        }

        if logical_line >= render_start && logical_line < render_end {
            let gap = if hunk_idx + 1 < file.hunks.len() {
                let next = &file.hunks[hunk_idx + 1];
                next.old_start
                    .saturating_sub(hunk.old_start + hunk.old_count)
            } else {
                0
            };
            if gap > 0 {
                lines.push(Line::from(Span::styled(
                    format!("  ··· {} lines hidden (+/- to expand) ···", gap),
                    ratatui::style::Style::default().fg(styles::MUTED()),
                )));
            } else {
                lines.push(Line::from(""));
            }
        }
        logical_line += 1;
    }

    let block = Block::default()
        .title(Span::styled(
            title,
            ratatui::style::Style::default().fg(styles::BRIGHT()),
        ))
        .title_alignment(ratatui::layout::Alignment::Left)
        .borders(Borders::NONE)
        .style(ratatui::style::Style::default().bg(styles::BG()))
        .padding(Padding::new(0, 1, 0, 0));

    // Apply scroll: for virtualized rendering, adjust scroll to offset into the rendered window.
    // When wrap_lines is enabled, disable horizontal scroll (lines fit within the viewport).
    let effective_h_scroll = if wrap_lines { 0 } else { tab.h_scroll };
    let visible_scroll = if use_viewport {
        let scroll_into_rendered = scroll.saturating_sub(render_start) as u16;
        (scroll_into_rendered, effective_h_scroll)
    } else {
        (tab.diff_scroll, effective_h_scroll)
    };

    // Pre-slice to visible rows instead of relying on Paragraph::scroll() for vertical
    // dimension. This guarantees every row has explicit Line content — no empty rows left
    // for Block/Clear to fill, preventing stale content bleed-through.
    let inner_height = block.inner(area).height as usize;
    let scroll_y = visible_scroll.0 as usize;
    let visible_end = (scroll_y + inner_height).min(lines.len());
    let mut visible_lines: Vec<Line> = if scroll_y < lines.len() {
        lines.drain(scroll_y..visible_end).collect()
    } else {
        Vec::new()
    };
    let bg_line = Line::from("").style(ratatui::style::Style::default().bg(styles::BG()));
    while visible_lines.len() < inner_height {
        visible_lines.push(bg_line.clone());
    }
    let paragraph = Paragraph::new(visible_lines)
        .block(block)
        .scroll((0, effective_h_scroll));

    f.render_widget(Clear, area);
    f.render_widget(paragraph, area);

    // Sticky file path header: when the user scrolls down far enough that the file header
    // (logical_line=0) leaves the viewport, pin it at the top row of the diff area so
    // context is never lost. Only shown when scroll > 0 (header is off-screen).
    if scroll > 0 {
        let sticky_bg = styles::PANEL();
        let mut sticky_spans: Vec<Span> = vec![
            Span::styled(
                format!("  {} ", file.status.symbol()),
                styles::status_style(&file.status),
            ),
            Span::styled(
                file.path.clone(),
                ratatui::style::Style::default()
                    .fg(styles::BRIGHT())
                    .bg(sticky_bg),
            ),
            Span::styled(
                format!("  +{} -{}", file.adds, file.dels),
                ratatui::style::Style::default()
                    .fg(styles::DIM())
                    .bg(sticky_bg),
            ),
        ];
        let sticky_len: usize = sticky_spans.iter().map(|s| s.content.chars().count()).sum();
        let sticky_remaining = (area.width as usize).saturating_sub(sticky_len);
        sticky_spans.push(Span::styled(
            " ".repeat(sticky_remaining),
            ratatui::style::Style::default().bg(sticky_bg),
        ));
        let sticky_area = Rect {
            x: area.x,
            y: area.y,
            width: area.width,
            height: 1,
        };
        f.render_widget(Paragraph::new(Line::from(sticky_spans)), sticky_area);
    }

    if total_hunks > 0 {
        let indicator_text = format!("Hunk {}/{}", tab.current_hunk + 1, total_hunks);
        let indicator_width = indicator_text.len() + 3;
        let indicator_area = Rect {
            x: area.x + area.width.saturating_sub(indicator_width as u16 + 1),
            y: area.y,
            width: indicator_width as u16,
            height: 1,
        };
        let indicator = Paragraph::new(Line::from(Span::styled(
            indicator_text,
            ratatui::style::Style::default().fg(styles::MUTED()),
        )));
        f.render_widget(indicator, indicator_area);
    }
}

/// Render the diff view in split (side-by-side) mode.
/// Falls back to `render()` when the area is too narrow or when conditions
/// (compacted file, watched file, empty, etc.) make split inapplicable.
pub fn render_split(
    f: &mut Frame,
    area: Rect,
    screen: &Screen,
    hl: &mut Highlighter,
    config: &ErConfig,
) {
    let tab = &screen.tab;

    if area.width < 60 {
        render(f, area, screen, hl);
        return;
    }

    if tab.selected_watched.is_some() {
        render(f, area, screen, hl);
        return;
    }
    let file = match tab.selected_diff_file {
        Some(f) => f,
        None => {
            render(f, area, screen, hl);
            return;
        }
    };
    if file.compacted {
        render(f, area, screen, hl);
        return;
    }
    let _ = config; // used by caller for guard; flag already checked before calling

    let halves =
        Layout::horizontal([Constraint::Percentage(50), Constraint::Percentage(50)]).split(area);

    // Render Old side first (borrows hl mutably), then New side
    render_split_side(f, halves[0], screen, hl, SplitSide::Old);
    render_split_side(f, halves[1], screen, hl, SplitSide::New);
}

fn render_split_side(
    f: &mut Frame,
    area: Rect,
    screen: &Screen,
    hl: &mut Highlighter,
    side: SplitSide,
) {
    let tab = &screen.tab;
    let ai = screen.data.ai;

    let border_style = if tab.split_focus == side {
        styles::split_border_focused()
    } else {
        styles::split_border_inactive()
    };
    let title = match side {
        SplitSide::Old => " Old ",
        SplitSide::New => " New ",
    };
    let block = Block::default()
        .title(Span::styled(title, border_style))
        .borders(Borders::ALL)
        .border_style(border_style)
        .style(ratatui::style::Style::default().bg(styles::BG()));

    let inner = block.inner(area);
    f.render_widget(Clear, area);
    f.render_widget(block, area);

    let file = match tab.selected_diff_file {
        Some(f) => f,
        None => return,
    };

    // Viewport parameters — shared vertical scroll between both sides
    let total_diff_lines: usize = file.hunks.iter().map(|h| h.lines.len()).sum();
    let wrap_lines = screen.chrome.config.display.wrap_lines;
    let use_viewport = needs_viewport(file, wrap_lines);
    let viewport_height = inner.height as usize;
    let buffer_lines = if use_viewport { 20 } else { 0 };
    let scroll = tab.diff_scroll as usize;
    let render_start = if use_viewport {
        scroll.saturating_sub(buffer_lines)
    } else {
        0
    };
    let render_end = if use_viewport {
        scroll + viewport_height + buffer_lines
    } else {
        usize::MAX
    };

    // In History mode there is a single h_scroll shared across both sides
    let h_scroll = if tab.mode == DiffMode::History {
        screen.data.history.as_ref().map_or(0, |h| h.h_scroll)
    } else {
        match side {
            SplitSide::Old => tab.h_scroll_old,
            SplitSide::New => tab.h_scroll_new,
        }
    };

    let mut lines: Vec<Line> = Vec::with_capacity(if use_viewport {
        viewport_height + buffer_lines * 2
    } else {
        total_diff_lines + file.hunks.len() + 4
    });
    let mut logical_line: usize = 0;
    let window = RenderWindow {
        start: render_start,
        end: render_end,
    };
    let blocks = BlockEmitter {
        tab,
        ai,
        window,
        width: inner.width,
        side: Some(side),
    };

    // File header (only on New side to avoid duplication; Old side gets a blank line instead)
    if side == SplitSide::New {
        if logical_line >= render_start && logical_line < render_end {
            let header_spans = vec![
                Span::styled(
                    format!("  {} ", file.status.symbol()),
                    styles::status_style(&file.status),
                ),
                Span::styled(
                    &file.path,
                    ratatui::style::Style::default().fg(styles::BRIGHT()),
                ),
                Span::styled(
                    format!("  +{} -{}", file.adds, file.dels),
                    ratatui::style::Style::default().fg(styles::DIM()),
                ),
            ];
            lines.push(Line::from(header_spans));
        }
    } else if logical_line >= render_start && logical_line < render_end {
        lines.push(Line::from(""));
    }
    logical_line += 1;

    if logical_line >= render_start && logical_line < render_end {
        lines.push(Line::from(""));
    }
    logical_line += 1;

    // File-level (unanchored) comments — New side renders, Old side pads with blanks.
    {
        let unanchored = ai.comments_for_file_unanchored(&file.path);
        for comment in &unanchored {
            let visible = match comment {
                CommentRef::Question(_) | CommentRef::Note(_) => tab.layers.show_questions,
                CommentRef::GithubComment(_) => tab.layers.show_github_comments,
            };
            if !visible {
                continue;
            }
            if tab.layers.hide_resolved && comment.is_resolved() {
                continue;
            }
            blocks.comment_thread(&mut lines, &mut logical_line, comment, false);
        }
    }

    // Split gutter: "{num} │" = 4+1+1=6 chars, plus prefix char = 7 total
    let split_gutter_width: u16 = 7;
    let split_wrap_width = (inner.width.saturating_sub(split_gutter_width)) as usize;
    let pane = SplitPane {
        path: &file.path,
        first_line: held_first_line(file),
        side,
        window,
        wrap_lines,
        wrap_width: split_wrap_width,
        tab_width: screen.chrome.config.display.tab_width,
        h_scroll,
        width: inner.width,
    };

    'hunks: for (hunk_idx, hunk) in file.hunks.iter().enumerate() {
        let is_current = hunk_idx == tab.current_hunk;
        let hunk_anchors = comments_for_hunk_resolved(ai, &file.path, hunk_idx, hunk);

        if use_viewport && logical_line > render_end + buffer_lines {
            break;
        }

        if logical_line >= render_start && logical_line < render_end {
            let marker = if is_current { "\u{25b6}" } else { " " };
            lines.push(
                Line::from(vec![
                    Span::styled(
                        format!(" {} ", marker),
                        if is_current {
                            ratatui::style::Style::default()
                                .fg(styles::CYAN())
                                .bg(styles::HUNK_BG())
                        } else {
                            ratatui::style::Style::default()
                                .fg(styles::DIM())
                                .bg(styles::HUNK_BG())
                        },
                    ),
                    Span::styled(&hunk.header, styles::hunk_header_style()),
                ])
                .style(styles::hunk_header_style()),
            );
        }
        logical_line += 1;

        // Hunk-level comments — New side renders, Old side pads with blanks.
        {
            for comment in hunk_level_comments(ai, &hunk_anchors) {
                if !comment_layer_visible(tab, comment) {
                    continue;
                }
                blocks.comment_thread(&mut lines, &mut logical_line, comment, false);
            }
        }

        // Hunk lines — build aligned split rows so both panes advance logical_line identically.
        let split_rows = build_split_rows(hunk);
        for row in &split_rows {
            if logical_line >= render_end {
                break 'hunks;
            }
            #[cfg(test)]
            count_hunk_line();
            let cell = match side {
                SplitSide::Old => row.left.as_ref(),
                SplitSide::New => row.right.as_ref(),
            };
            let other_cell = match side {
                SplitSide::Old => row.right.as_ref(),
                SplitSide::New => row.left.as_ref(),
            };

            let is_fold = cell
                .or(other_cell)
                .is_some_and(|c| matches!(c.line.line_type, LineType::Fold(_)));
            if is_fold {
                let visible = window.contains(logical_line);
                let fold = cell.map(|c| c.line.line_type);
                if visible && side == SplitSide::New {
                    if let Some(LineType::Fold(hidden)) = fold {
                        let fold_text = format!(" ··· {} lines ···", hidden);
                        lines.push(Line::from(vec![Span::styled(
                            fold_text,
                            ratatui::style::Style::default().fg(styles::MUTED()),
                        )]));
                    }
                } else if visible {
                    lines.push(
                        Line::from("").style(ratatui::style::Style::default().bg(styles::BG())),
                    );
                }
                logical_line += 1;
                continue;
            }

            let left_h = cell_wrap_height(
                row.left.as_ref(),
                wrap_lines,
                split_wrap_width,
                screen.chrome.config.display.tab_width,
            );
            let right_h = cell_wrap_height(
                row.right.as_ref(),
                wrap_lines,
                split_wrap_width,
                screen.chrome.config.display.tab_width,
            );
            let row_height = left_h.max(right_h);
            let this_h = match side {
                SplitSide::Old => left_h,
                SplitSide::New => right_h,
            };

            let blank_bg = match cell {
                Some(c) => match c.line.line_type {
                    LineType::Add => styles::ADD_BG(),
                    LineType::Delete => styles::DEL_BG(),
                    LineType::Context | LineType::Fold(_) => styles::BG(),
                },
                None => match other_cell {
                    Some(oc) => match oc.line.line_type {
                        LineType::Add => styles::ADD_BG(),
                        LineType::Delete => styles::DEL_BG(),
                        _ => styles::BG(),
                    },
                    None => styles::BG(),
                },
            };

            if let Some(c) = cell {
                let is_selected_line = is_current && tab.current_line == Some(c.line_idx);
                push_split_cell(
                    &mut lines,
                    hl,
                    &pane,
                    c.line,
                    is_selected_line,
                    logical_line,
                );
            } else {
                // Blank placeholder — other side has content here.
                if logical_line >= render_start && logical_line < render_end {
                    lines.push(
                        Line::from(Span::styled(
                            "",
                            ratatui::style::Style::default().bg(blank_bg),
                        ))
                        .style(ratatui::style::Style::default().bg(blank_bg)),
                    );
                }
            }

            for extra in this_h..row_height {
                let ll = logical_line + extra;
                if ll >= render_start && ll < render_end {
                    lines.push(Line::from("").style(ratatui::style::Style::default().bg(blank_bg)));
                }
            }
            logical_line += row_height;

            // ── Inline line comments — anchored to the focused side's line number ──
            // New side renders; Old side emits matching blank padding.
            let comment_line_num = match side {
                SplitSide::New => row
                    .right
                    .as_ref()
                    .and_then(|c| c.line.new_num)
                    .or_else(|| row.left.as_ref().and_then(|c| c.line.old_num)),
                SplitSide::Old => row
                    .right
                    .as_ref()
                    .and_then(|c| c.line.new_num)
                    .or_else(|| row.left.as_ref().and_then(|c| c.line.old_num)),
            };
            if let Some(line_num) = comment_line_num {
                for comment in line_comments_at(ai, &hunk_anchors, line_num) {
                    if !comment_layer_visible(tab, comment) {
                        continue;
                    }
                    blocks.comment_thread(&mut lines, &mut logical_line, comment, true);
                }
            }

            let finding_new_num = row.right.as_ref().and_then(|c| c.line.new_num);
            if let Some(new_line_num) = finding_new_num.filter(|_| tab.layers.show_ai_findings) {
                let line_findings = line_findings_for_mode(
                    ai,
                    tab.mode,
                    &file.path,
                    hunk_idx,
                    new_line_num,
                    tab.layers,
                );
                let file_stale = ai.is_file_stale(&file.path);
                for finding in &line_findings {
                    blocks.finding(&mut lines, &mut logical_line, finding, file_stale);
                }
            }
        }

        // AI finding banners — hunk-level; New side renders, Old side pads.
        if tab.layers.show_ai_findings {
            let file_stale = ai.is_file_stale(&file.path);
            let total_hunks = file.hunks.len();
            let findings = hunk_findings_for_mode(
                ai,
                tab.mode,
                &file.path,
                hunk,
                hunk_idx,
                total_hunks,
                tab.layers,
            );
            for finding in &findings {
                blocks.finding(&mut lines, &mut logical_line, finding, file_stale);
            }
        }

        if logical_line >= render_start && logical_line < render_end {
            let gap = if hunk_idx + 1 < file.hunks.len() {
                let next = &file.hunks[hunk_idx + 1];
                next.old_start
                    .saturating_sub(hunk.old_start + hunk.old_count)
            } else {
                0
            };
            if gap > 0 {
                lines.push(Line::from(Span::styled(
                    format!("  ··· {} lines hidden (+/- to expand) ···", gap),
                    ratatui::style::Style::default().fg(styles::MUTED()),
                )));
            } else {
                lines.push(Line::from(""));
            }
        }
        logical_line += 1;
    }

    // Apply scroll: adjust into the rendered viewport window.
    // When wrap_lines is enabled, disable horizontal scroll (lines fit within the viewport).
    let effective_h_scroll = if wrap_lines { 0 } else { h_scroll };
    let visible_scroll = if use_viewport {
        let scroll_into_rendered = scroll.saturating_sub(render_start) as u16;
        (scroll_into_rendered, effective_h_scroll)
    } else {
        (tab.diff_scroll, effective_h_scroll)
    };

    // Pre-slice to visible rows — same fix as unified render path.
    let inner_height = inner.height as usize;
    let scroll_y = visible_scroll.0 as usize;
    let visible_end = (scroll_y + inner_height).min(lines.len());
    let mut visible_lines: Vec<Line> = if scroll_y < lines.len() {
        lines.drain(scroll_y..visible_end).collect()
    } else {
        Vec::new()
    };
    let bg_line = Line::from("").style(ratatui::style::Style::default().bg(styles::BG()));
    while visible_lines.len() < inner_height {
        visible_lines.push(bg_line.clone());
    }
    let paragraph = Paragraph::new(visible_lines).scroll((0, effective_h_scroll));

    f.render_widget(paragraph, inner);

    // Sticky file path header for the New side: when the file header at logical_line=0 has
    // scrolled off the top of the inner viewport, overlay a 1-row sticky header so the user
    // always knows which file they're reviewing. Old side shows a blank line at logical_line=0
    // so no sticky header is needed there.
    if side == SplitSide::New && scroll > 0 {
        let sticky_bg = styles::PANEL();
        let mut sticky_spans: Vec<Span> = vec![
            Span::styled(
                format!("  {} ", file.status.symbol()),
                styles::status_style(&file.status),
            ),
            Span::styled(
                file.path.clone(),
                ratatui::style::Style::default()
                    .fg(styles::BRIGHT())
                    .bg(sticky_bg),
            ),
            Span::styled(
                format!("  +{} -{}", file.adds, file.dels),
                ratatui::style::Style::default()
                    .fg(styles::DIM())
                    .bg(sticky_bg),
            ),
        ];
        let sticky_len: usize = sticky_spans.iter().map(|s| s.content.chars().count()).sum();
        let sticky_remaining = (inner.width as usize).saturating_sub(sticky_len);
        sticky_spans.push(Span::styled(
            " ".repeat(sticky_remaining),
            ratatui::style::Style::default().bg(sticky_bg),
        ));
        let sticky_area = Rect {
            x: inner.x,
            y: inner.y,
            width: inner.width,
            height: 1,
        };
        f.render_widget(Paragraph::new(Line::from(sticky_spans)), sticky_area);
    }
}

fn held_first_line(file: &DiffFile) -> Option<&str> {
    let line = file.hunks.first()?.lines.first()?;
    if matches!(line.line_type, LineType::Fold(_)) {
        return None;
    }
    (line.new_num == Some(1) || line.old_num == Some(1))
        .then(|| clip_chars(&line.content, MAX_HIGHLIGHT_CHARS))
}

struct SplitPane<'p> {
    path: &'p str,
    first_line: Option<&'p str>,
    side: SplitSide,
    window: RenderWindow,
    wrap_lines: bool,
    wrap_width: usize,
    tab_width: u8,
    h_scroll: u16,
    width: u16,
}

fn push_split_cell(
    lines: &mut Vec<Line<'_>>,
    hl: &mut Highlighter,
    pane: &SplitPane<'_>,
    diff_line: &DiffLine,
    is_selected_line: bool,
    logical_line: usize,
) {
    let line_num = match pane.side {
        SplitSide::Old => diff_line.old_num,
        SplitSide::New => diff_line.new_num,
    };
    let num_str = line_num
        .map(|n| format!("{:>4}", n))
        .unwrap_or_else(|| "    ".to_string());

    let (prefix, base_style) = if is_selected_line {
        match diff_line.line_type {
            LineType::Add => ("+", styles::line_cursor_add()),
            LineType::Delete => ("-", styles::line_cursor_del()),
            LineType::Context => (" ", styles::line_cursor()),
            LineType::Fold(_) => unreachable!(),
        }
    } else {
        match diff_line.line_type {
            LineType::Add => ("+", styles::add_style()),
            LineType::Delete => ("-", styles::del_style()),
            LineType::Context => (" ", styles::default_style()),
            LineType::Fold(_) => unreachable!(),
        }
    };

    let gutter_style = if is_selected_line {
        ratatui::style::Style::default()
            .fg(styles::BRIGHT())
            .bg(styles::LINE_CURSOR_BG())
    } else {
        match diff_line.line_type {
            LineType::Add => ratatui::style::Style::default()
                .fg(styles::DIM())
                .bg(styles::ADD_BG()),
            LineType::Delete => ratatui::style::Style::default()
                .fg(styles::DIM())
                .bg(styles::DEL_BG()),
            LineType::Context => ratatui::style::Style::default().fg(styles::DIM()),
            LineType::Fold(_) => unreachable!(),
        }
    };

    if pane.wrap_lines && !diff_line.content.is_empty() {
        let content = expand_tabs(&diff_line.content, pane.tab_width);
        let segments = word_wrap(&content, pane.wrap_width.max(1));
        for (seg_idx, segment) in segments.iter().enumerate() {
            if !pane.window.contains(logical_line + seg_idx) {
                continue;
            }
            let mut spans: Vec<Span<'static>> = if seg_idx == 0 {
                vec![
                    Span::styled(format!("{} \u{2502}", num_str), gutter_style),
                    Span::styled(prefix, base_style),
                ]
            } else {
                vec![
                    Span::styled(BLANK_SPLIT_GUTTER, gutter_style),
                    Span::styled(" ", base_style),
                ]
            };
            let highlighted: Vec<Span<'static>> = hl
                .highlight_line(segment, pane.path, pane.first_line, base_style)
                .into_iter()
                .map(|s| Span::styled(s.content.into_owned(), s.style))
                .collect();
            spans.extend(highlighted);
            lines.push(Line::from(spans).style(base_style));
        }
    } else if pane.window.contains(logical_line) {
        let mut spans = vec![
            Span::styled(format!("{} \u{2502}", num_str), gutter_style),
            Span::styled(prefix, base_style),
        ];
        if diff_line.content.is_empty() {
            spans.push(Span::styled("", base_style));
        } else {
            let content = unwrapped_content(
                &diff_line.content,
                pane.tab_width,
                pane.h_scroll,
                pane.width,
            );
            let highlighted: Vec<Span<'static>> = hl
                .highlight_line(&content, pane.path, pane.first_line, base_style)
                .into_iter()
                .map(|s| Span::styled(s.content.into_owned(), s.style))
                .collect();
            spans.extend(highlighted);
        }
        lines.push(Line::from(spans).style(base_style));
    }
}

/// Render multi-file commit diff (History mode)
fn render_history_diff(f: &mut Frame, area: Rect, screen: &Screen, hl: &mut Highlighter) {
    let history = match screen.data.history.as_ref() {
        Some(h) => h,
        None => {
            render_history_empty(f, area, "No history available");
            return;
        }
    };

    if history.commits.is_empty() {
        render_history_empty(f, area, "No commits ahead of base branch");
        return;
    }

    if history.commit_files.is_empty() {
        let commit = match history.commits.get(history.selected_commit) {
            Some(c) => c,
            None => {
                render_history_empty(f, area, "No commit selected");
                return;
            }
        };
        render_history_empty(f, area, &format!("Empty commit: {}", commit.short_hash));
        return;
    }

    let commit = match history.commits.get(history.selected_commit) {
        Some(c) => c,
        None => {
            render_history_empty(f, area, "No commit selected");
            return;
        }
    };
    let title = format!(" {} · {} ", commit.short_hash, commit.subject);
    let total_files = history.commit_files.len();

    let block = Block::default()
        .title(Span::styled(
            title,
            ratatui::style::Style::default().fg(styles::BRIGHT()),
        ))
        .title_alignment(ratatui::layout::Alignment::Left)
        .borders(Borders::NONE)
        .style(ratatui::style::Style::default().bg(styles::BG()))
        .padding(Padding::new(0, 1, 0, 0));

    // Viewport-based rendering, same idea as the unified render path: line
    // positions are computed arithmetically and only the visible window is
    // materialized, so a commit touching hundreds of files doesn't allocate
    // (or syntax-highlight) thousands of Lines per frame.
    let inner_height = block.inner(area).height as usize;
    let scroll_y = history.diff_scroll as usize;
    let render_end = scroll_y + inner_height;

    let mut visible_lines: Vec<Line> = Vec::with_capacity(inner_height);
    // Absolute index of the next logical line; only lines whose index falls
    // inside [scroll_y, render_end) are built.
    let mut cursor: usize = 0;
    // Track the absolute line index where each file header starts (for the
    // sticky header below).
    let mut file_header_line_indices: Vec<usize> = Vec::new();

    macro_rules! emit {
        ($line:expr $(,)?) => {{
            if cursor >= scroll_y && cursor < render_end {
                visible_lines.push($line);
            }
            cursor += 1;
        }};
    }

    for (file_idx, file) in history.commit_files.iter().enumerate() {
        let is_current_file = file_idx == history.selected_file;

        // Each file occupies: header + blank, then per hunk: header + lines + gap/blank.
        let file_line_count: usize =
            2 + file.hunks.iter().map(|h| 2 + h.lines.len()).sum::<usize>();
        if cursor + file_line_count <= scroll_y || cursor >= render_end {
            file_header_line_indices.push(cursor);
            cursor += file_line_count;
            continue;
        }

        let file_header_bg = if is_current_file {
            styles::HUNK_BG()
        } else {
            styles::BG()
        };

        let mut header_spans = vec![
            Span::styled(
                if is_current_file { " ▶ " } else { "   " },
                ratatui::style::Style::default()
                    .fg(if is_current_file {
                        styles::CYAN()
                    } else {
                        styles::DIM()
                    })
                    .bg(file_header_bg),
            ),
            Span::styled(
                format!("{} ", file.status.symbol()),
                match &file.status {
                    er_service::front_end::git::FileStatus::Added => {
                        ratatui::style::Style::default()
                            .fg(styles::GREEN())
                            .bg(file_header_bg)
                    }
                    er_service::front_end::git::FileStatus::Deleted => {
                        ratatui::style::Style::default()
                            .fg(styles::RED())
                            .bg(file_header_bg)
                    }
                    _ => ratatui::style::Style::default()
                        .fg(styles::YELLOW())
                        .bg(file_header_bg),
                },
            ),
            Span::styled(
                &file.path,
                ratatui::style::Style::default()
                    .fg(if is_current_file {
                        styles::BRIGHT()
                    } else {
                        styles::TEXT()
                    })
                    .bg(file_header_bg),
            ),
            Span::styled(
                format!("  +{} -{}", file.adds, file.dels),
                ratatui::style::Style::default()
                    .fg(styles::DIM())
                    .bg(file_header_bg),
            ),
        ];

        let header_len: usize = header_spans.iter().map(|s| s.content.chars().count()).sum();
        let remaining = (area.width as usize).saturating_sub(header_len);
        header_spans.push(Span::styled(
            " ".repeat(remaining),
            ratatui::style::Style::default().bg(file_header_bg),
        ));

        file_header_line_indices.push(cursor);
        emit!(Line::from(header_spans));
        emit!(Line::from(""));

        for (hunk_idx, hunk) in file.hunks.iter().enumerate() {
            let hunk_line_count = 2 + hunk.lines.len();
            if cursor + hunk_line_count <= scroll_y || cursor >= render_end {
                cursor += hunk_line_count;
                continue;
            }
            let is_current_hunk = is_current_file && hunk_idx == history.current_hunk;

            let marker = if is_current_hunk { "▶" } else { " " };
            emit!(Line::from(vec![
                Span::styled(
                    format!(" {} ", marker),
                    if is_current_hunk {
                        ratatui::style::Style::default()
                            .fg(styles::CYAN())
                            .bg(styles::HUNK_BG())
                    } else {
                        ratatui::style::Style::default()
                            .fg(styles::DIM())
                            .bg(styles::HUNK_BG())
                    },
                ),
                Span::styled(&hunk.header, styles::hunk_header_style()),
            ])
            .style(styles::hunk_header_style()),);

            for (line_idx, diff_line) in hunk.lines.iter().enumerate() {
                // Skip per-line formatting and highlighting outside the window.
                if cursor < scroll_y || cursor >= render_end {
                    cursor += 1;
                    continue;
                }
                if let LineType::Fold(hidden) = diff_line.line_type {
                    let fold_text = format!(" ··· {} lines ···", hidden);
                    let fold_style = ratatui::style::Style::default().fg(styles::MUTED());
                    emit!(Line::from(vec![Span::styled(fold_text, fold_style)]));
                    continue;
                }

                let is_selected_line = is_current_hunk && history.current_line == Some(line_idx);

                let old_num = diff_line
                    .old_num
                    .map(|n| format!("{:>4}", n))
                    .unwrap_or_else(|| "    ".to_string());
                let new_num = diff_line
                    .new_num
                    .map(|n| format!("{:>4}", n))
                    .unwrap_or_else(|| "    ".to_string());

                let (prefix, base_style) = if is_selected_line {
                    match diff_line.line_type {
                        LineType::Add => ("+", styles::line_cursor_add()),
                        LineType::Delete => ("-", styles::line_cursor_del()),
                        LineType::Context => (" ", styles::line_cursor()),
                        LineType::Fold(_) => unreachable!(),
                    }
                } else {
                    match diff_line.line_type {
                        LineType::Add => ("+", styles::add_style()),
                        LineType::Delete => ("-", styles::del_style()),
                        LineType::Context => (" ", styles::default_style()),
                        LineType::Fold(_) => unreachable!(),
                    }
                };

                let gutter_style = if is_selected_line {
                    ratatui::style::Style::default()
                        .fg(styles::BRIGHT())
                        .bg(styles::LINE_CURSOR_BG())
                } else {
                    match diff_line.line_type {
                        LineType::Add => ratatui::style::Style::default()
                            .fg(styles::DIM())
                            .bg(styles::ADD_BG()),
                        LineType::Delete => ratatui::style::Style::default()
                            .fg(styles::DIM())
                            .bg(styles::DEL_BG()),
                        LineType::Context => ratatui::style::Style::default().fg(styles::DIM()),
                        LineType::Fold(_) => unreachable!(),
                    }
                };

                let mut spans = vec![
                    Span::styled(format!("{} {} │", old_num, new_num), gutter_style),
                    Span::styled(prefix, base_style),
                ];

                if diff_line.content.is_empty() {
                    spans.push(Span::styled("", base_style));
                } else {
                    let content = unwrapped_content(
                        &diff_line.content,
                        screen.chrome.config.display.tab_width,
                        history.h_scroll,
                        area.width,
                    );
                    let highlighted: Vec<Span<'static>> = hl
                        .highlight_line(&content, &file.path, held_first_line(file), base_style)
                        .into_iter()
                        .map(|s| Span::styled(s.content.into_owned(), s.style))
                        .collect();
                    spans.extend(highlighted);
                }

                emit!(Line::from(spans).style(base_style));
            }

            let gap = if hunk_idx + 1 < file.hunks.len() {
                let next = &file.hunks[hunk_idx + 1];
                next.old_start
                    .saturating_sub(hunk.old_start + hunk.old_count)
            } else {
                0
            };
            if gap > 0 {
                emit!(Line::from(Span::styled(
                    format!("  ··· {} lines hidden ···", gap),
                    ratatui::style::Style::default().fg(styles::MUTED()),
                )));
            } else {
                emit!(Line::from(""));
            }
        }
    }

    let bg_line = Line::from("").style(ratatui::style::Style::default().bg(styles::BG()));
    while visible_lines.len() < inner_height {
        visible_lines.push(bg_line.clone());
    }
    let paragraph = Paragraph::new(visible_lines)
        .block(block)
        .scroll((0, history.h_scroll));

    f.render_widget(Clear, area);
    f.render_widget(paragraph, area);

    // Sticky filename header: when a file's header scrolls above the viewport,
    // pin it at the top so the user always knows which file they're looking at.
    // The block title occupies the first row of `area`, so content starts at area.y + 1.
    let scroll = history.diff_scroll as usize;
    if scroll > 0 && !file_header_line_indices.is_empty() {
        // Find which file's section is at the top of the viewport:
        // the last file whose header line index <= scroll position.
        let topmost_file_idx = file_header_line_indices
            .iter()
            .rposition(|&line_idx| line_idx <= scroll)
            .unwrap_or(0);

        // Only show the sticky header if the file's header has scrolled off-screen
        // (i.e., the scroll position is past the header line itself). The bounds
        // check guards against commit_files changing length between the header
        // index build and this read.
        let header_line = file_header_line_indices[topmost_file_idx];
        if let Some(file) = history
            .commit_files
            .get(topmost_file_idx)
            .filter(|_| scroll > header_line)
        {
            let sticky_bg = styles::PANEL();

            let mut sticky_spans = vec![
                Span::styled(
                    format!("{} ", file.status.symbol()),
                    match &file.status {
                        er_service::front_end::git::FileStatus::Added => {
                            ratatui::style::Style::default()
                                .fg(styles::GREEN())
                                .bg(sticky_bg)
                        }
                        er_service::front_end::git::FileStatus::Deleted => {
                            ratatui::style::Style::default()
                                .fg(styles::RED())
                                .bg(sticky_bg)
                        }
                        _ => ratatui::style::Style::default()
                            .fg(styles::YELLOW())
                            .bg(sticky_bg),
                    },
                ),
                Span::styled(
                    &file.path,
                    ratatui::style::Style::default()
                        .fg(styles::BRIGHT())
                        .bg(sticky_bg),
                ),
                Span::styled(
                    format!("  +{} -{}", file.adds, file.dels),
                    ratatui::style::Style::default()
                        .fg(styles::DIM())
                        .bg(sticky_bg),
                ),
            ];

            let sticky_len: usize = sticky_spans.iter().map(|s| s.content.chars().count()).sum();
            let sticky_remaining = (area.width as usize).saturating_sub(sticky_len);
            sticky_spans.push(Span::styled(
                " ".repeat(sticky_remaining),
                ratatui::style::Style::default().bg(sticky_bg),
            ));

            let sticky_area = Rect {
                x: area.x,
                y: area.y + 1,
                width: area.width,
                height: 1,
            };
            f.render_widget(Paragraph::new(Line::from(sticky_spans)), sticky_area);
        }
    }

    if total_files > 0 {
        let indicator_text = format!("File {}/{}", history.selected_file + 1, total_files);
        let indicator_width = indicator_text.len() + 3;
        let indicator_area = Rect {
            x: area.x + area.width.saturating_sub(indicator_width as u16 + 1),
            y: area.y,
            width: indicator_width as u16,
            height: 1,
        };
        let indicator = Paragraph::new(Line::from(Span::styled(
            indicator_text,
            ratatui::style::Style::default().fg(styles::MUTED()),
        )));
        f.render_widget(indicator, indicator_area);
    }
}

/// Render the Tour walkthrough diff: the branch diff reordered/grouped by
/// pillar. Files are concatenated like History mode; the current pillar's title
/// and description are pinned at the top of the viewport as a sticky header.
fn render_tour_diff(f: &mut Frame, area: Rect, screen: &Screen, hl: &mut Highlighter) {
    let tour = match screen.data.tour.as_ref() {
        Some(t) => t,
        None => {
            render_history_empty(
                f,
                area,
                "No tour yet — press a (AI) then Generate guided tour",
            );
            return;
        }
    };
    if tour.files.is_empty() {
        render_history_empty(f, area, "Tour has no files in this diff");
        return;
    }

    let current_pillar = tour.pillars.get(tour.selected_pillar);
    let pillar_title = current_pillar.map(|p| p.title.clone()).unwrap_or_default();
    let pillar_desc = current_pillar
        .map(|p| p.description.clone())
        .unwrap_or_default();

    // Sticky pillar header: title row + wrapped description (capped height).
    let desc_width = (area.width as usize).saturating_sub(2).max(10);
    let desc_lines = word_wrap(&pillar_desc, desc_width);
    let max_desc_rows = 4usize;
    let shown_desc = desc_lines.len().min(max_desc_rows);
    // header rows = title (1) + desc rows + separator (1)
    let header_rows = 1 + shown_desc + 1;

    let title = format!(
        " TOUR · pillar {}/{} ",
        tour.selected_pillar + 1,
        tour.pillars.len().max(1)
    );

    let block = Block::default()
        .title(Span::styled(
            title,
            ratatui::style::Style::default().fg(styles::BRIGHT()),
        ))
        .title_alignment(ratatui::layout::Alignment::Left)
        .borders(Borders::NONE)
        .style(ratatui::style::Style::default().bg(styles::BG()))
        .padding(Padding::new(0, 1, 0, 0));

    let inner_height = block.inner(area).height as usize;
    let diff_height = inner_height.saturating_sub(header_rows);
    let scroll_y = tour.diff_scroll as usize;
    let render_end = scroll_y + diff_height;

    let mut visible_lines: Vec<Line> = Vec::with_capacity(diff_height);
    let mut cursor: usize = 0;

    macro_rules! emit {
        ($line:expr $(,)?) => {{
            if cursor >= scroll_y && cursor < render_end {
                visible_lines.push($line);
            }
            cursor += 1;
        }};
    }

    for (file_idx, file) in tour.files.iter().enumerate() {
        let is_current_file = file_idx == tour.selected_file;
        let file_line_count: usize =
            2 + file.hunks.iter().map(|h| 2 + h.lines.len()).sum::<usize>();
        if cursor + file_line_count <= scroll_y || cursor >= render_end {
            cursor += file_line_count;
            continue;
        }

        let file_header_bg = if is_current_file {
            styles::HUNK_BG()
        } else {
            styles::BG()
        };
        let reviewed = screen.data.reviewed.contains_key(&file.path);
        let mut header_spans = vec![
            Span::styled(
                if is_current_file { " ▶ " } else { "   " },
                ratatui::style::Style::default()
                    .fg(if is_current_file {
                        styles::CYAN()
                    } else {
                        styles::DIM()
                    })
                    .bg(file_header_bg),
            ),
            Span::styled(
                format!("{} ", file.status.symbol()),
                match &file.status {
                    er_service::front_end::git::FileStatus::Added => {
                        ratatui::style::Style::default()
                            .fg(styles::GREEN())
                            .bg(file_header_bg)
                    }
                    er_service::front_end::git::FileStatus::Deleted => {
                        ratatui::style::Style::default()
                            .fg(styles::RED())
                            .bg(file_header_bg)
                    }
                    _ => ratatui::style::Style::default()
                        .fg(styles::YELLOW())
                        .bg(file_header_bg),
                },
            ),
            Span::styled(
                &file.path,
                ratatui::style::Style::default()
                    .fg(if is_current_file {
                        styles::BRIGHT()
                    } else {
                        styles::TEXT()
                    })
                    .bg(file_header_bg),
            ),
            Span::styled(
                format!("  +{} -{}", file.adds, file.dels),
                ratatui::style::Style::default()
                    .fg(styles::DIM())
                    .bg(file_header_bg),
            ),
        ];
        // Mark co-located related files (tests/styles/…) with a "↳" so the
        // nesting shown in the pillar list is also visible in the diff body.
        if tour.file_is_related.get(file_idx).copied().unwrap_or(false) {
            header_spans.insert(
                1,
                Span::styled(
                    "↳ ",
                    ratatui::style::Style::default()
                        .fg(styles::DIM())
                        .bg(file_header_bg),
                ),
            );
        }
        if reviewed {
            header_spans.push(Span::styled(
                "  ✓ reviewed",
                ratatui::style::Style::default()
                    .fg(styles::GREEN())
                    .bg(file_header_bg),
            ));
        }
        let header_len: usize = header_spans.iter().map(|s| s.content.chars().count()).sum();
        let remaining = (area.width as usize).saturating_sub(header_len);
        header_spans.push(Span::styled(
            " ".repeat(remaining),
            ratatui::style::Style::default().bg(file_header_bg),
        ));
        emit!(Line::from(header_spans));
        emit!(Line::from(""));

        for (hunk_idx, hunk) in file.hunks.iter().enumerate() {
            let hunk_line_count = 2 + hunk.lines.len();
            if cursor + hunk_line_count <= scroll_y || cursor >= render_end {
                cursor += hunk_line_count;
                continue;
            }
            let is_current_hunk = is_current_file && hunk_idx == tour.current_hunk;
            let marker = if is_current_hunk { "▶" } else { " " };
            emit!(Line::from(vec![
                Span::styled(
                    format!(" {} ", marker),
                    if is_current_hunk {
                        ratatui::style::Style::default()
                            .fg(styles::CYAN())
                            .bg(styles::HUNK_BG())
                    } else {
                        ratatui::style::Style::default()
                            .fg(styles::DIM())
                            .bg(styles::HUNK_BG())
                    },
                ),
                Span::styled(&hunk.header, styles::hunk_header_style()),
            ])
            .style(styles::hunk_header_style()));

            for (line_idx, diff_line) in hunk.lines.iter().enumerate() {
                if cursor < scroll_y || cursor >= render_end {
                    cursor += 1;
                    continue;
                }
                if let LineType::Fold(hidden) = diff_line.line_type {
                    let fold_text = format!(" ··· {} lines ···", hidden);
                    let fold_style = ratatui::style::Style::default().fg(styles::MUTED());
                    emit!(Line::from(vec![Span::styled(fold_text, fold_style)]));
                    continue;
                }
                let is_selected_line = is_current_hunk && tour.current_line == Some(line_idx);
                let old_num = diff_line
                    .old_num
                    .map(|n| format!("{:>4}", n))
                    .unwrap_or_else(|| "    ".to_string());
                let new_num = diff_line
                    .new_num
                    .map(|n| format!("{:>4}", n))
                    .unwrap_or_else(|| "    ".to_string());
                let (prefix, base_style) = if is_selected_line {
                    match diff_line.line_type {
                        LineType::Add => ("+", styles::line_cursor_add()),
                        LineType::Delete => ("-", styles::line_cursor_del()),
                        LineType::Context => (" ", styles::line_cursor()),
                        LineType::Fold(_) => unreachable!(),
                    }
                } else {
                    match diff_line.line_type {
                        LineType::Add => ("+", styles::add_style()),
                        LineType::Delete => ("-", styles::del_style()),
                        LineType::Context => (" ", styles::default_style()),
                        LineType::Fold(_) => unreachable!(),
                    }
                };
                let gutter_style = if is_selected_line {
                    ratatui::style::Style::default()
                        .fg(styles::BRIGHT())
                        .bg(styles::LINE_CURSOR_BG())
                } else {
                    match diff_line.line_type {
                        LineType::Add => ratatui::style::Style::default()
                            .fg(styles::DIM())
                            .bg(styles::ADD_BG()),
                        LineType::Delete => ratatui::style::Style::default()
                            .fg(styles::DIM())
                            .bg(styles::DEL_BG()),
                        LineType::Context => ratatui::style::Style::default().fg(styles::DIM()),
                        LineType::Fold(_) => unreachable!(),
                    }
                };
                let mut spans = vec![
                    Span::styled(format!("{} {} │", old_num, new_num), gutter_style),
                    Span::styled(prefix, base_style),
                ];
                if diff_line.content.is_empty() {
                    spans.push(Span::styled("", base_style));
                } else {
                    let content = unwrapped_content(
                        &diff_line.content,
                        screen.chrome.config.display.tab_width,
                        tour.h_scroll,
                        area.width,
                    );
                    let highlighted: Vec<Span<'static>> = hl
                        .highlight_line(&content, &file.path, held_first_line(file), base_style)
                        .into_iter()
                        .map(|s| Span::styled(s.content.into_owned(), s.style))
                        .collect();
                    spans.extend(highlighted);
                }
                emit!(Line::from(spans).style(base_style));
            }

            let gap = if hunk_idx + 1 < file.hunks.len() {
                let next = &file.hunks[hunk_idx + 1];
                next.old_start
                    .saturating_sub(hunk.old_start + hunk.old_count)
            } else {
                0
            };
            if gap > 0 {
                emit!(Line::from(Span::styled(
                    format!("  ··· {} lines hidden ···", gap),
                    ratatui::style::Style::default().fg(styles::MUTED()),
                )));
            } else {
                emit!(Line::from(""));
            }
        }
    }

    let bg_line = Line::from("").style(ratatui::style::Style::default().bg(styles::BG()));
    while visible_lines.len() < diff_height {
        visible_lines.push(bg_line.clone());
    }

    let diff_area = Rect {
        x: area.x,
        y: area.y + header_rows as u16,
        width: area.width,
        height: area.height.saturating_sub(header_rows as u16),
    };
    let paragraph = Paragraph::new(visible_lines)
        .block(
            Block::default()
                .borders(Borders::NONE)
                .style(ratatui::style::Style::default().bg(styles::BG()))
                .padding(Padding::new(0, 1, 0, 0)),
        )
        .scroll((0, tour.h_scroll));
    f.render_widget(Clear, area);
    f.render_widget(paragraph, diff_area);

    let header_bg = styles::PANEL();
    let mut header_lines: Vec<Line> = Vec::with_capacity(header_rows);
    header_lines.push(Line::from(Span::styled(
        format!(" {} ", pillar_title),
        ratatui::style::Style::default()
            .fg(styles::BRIGHT())
            .bg(header_bg),
    )));
    for d in desc_lines.iter().take(max_desc_rows) {
        header_lines.push(Line::from(Span::styled(
            format!(" {}", d),
            ratatui::style::Style::default()
                .fg(styles::TEXT())
                .bg(header_bg),
        )));
    }
    header_lines.push(Line::from(Span::styled(
        "─".repeat(area.width as usize),
        ratatui::style::Style::default().fg(styles::BORDER()),
    )));
    let header_area = Rect {
        x: area.x,
        y: area.y,
        width: area.width,
        height: header_rows as u16,
    };
    f.render_widget(
        Paragraph::new(header_lines).style(ratatui::style::Style::default().bg(header_bg)),
        header_area,
    );

    let indicator_text = format!("File {}/{}", tour.selected_file + 1, tour.files.len());
    let indicator_width = indicator_text.len() + 3;
    let indicator_area = Rect {
        x: area.x + area.width.saturating_sub(indicator_width as u16 + 1),
        y: area.y,
        width: indicator_width as u16,
        height: 1,
    };
    f.render_widget(
        Paragraph::new(Line::from(Span::styled(
            indicator_text,
            ratatui::style::Style::default()
                .fg(styles::MUTED())
                .bg(styles::PANEL()),
        ))),
        indicator_area,
    );
}

fn render_history_empty(f: &mut Frame, area: Rect, message: &str) {
    let block = Block::default()
        .borders(Borders::NONE)
        .style(ratatui::style::Style::default().bg(styles::BG()));

    let mut empty_lines = vec![
        Line::from(""),
        Line::from(""),
        Line::from(Span::styled(
            format!("  {}", message),
            ratatui::style::Style::default().fg(styles::MUTED()),
        )),
        Line::from(""),
        Line::from(Span::styled(
            "  Switch modes with [1] [2] [3]",
            ratatui::style::Style::default().fg(styles::DIM()),
        )),
    ];
    pad_lines_to_fill(&mut empty_lines, 0, area.height);
    let text = Paragraph::new(empty_lines).block(block);

    f.render_widget(Clear, area);
    f.render_widget(text, area);
}

fn render_compacted(f: &mut Frame, area: Rect, file: &er_service::front_end::git::DiffFile) {
    let block = Block::default()
        .title(Span::styled(
            format!(" {} ", file.path),
            ratatui::style::Style::default().fg(styles::BRIGHT()),
        ))
        .borders(Borders::NONE)
        .style(ratatui::style::Style::default().bg(styles::BG()))
        .padding(Padding::new(0, 1, 0, 0));

    let hunks_label = if file.raw_hunk_count > 0 {
        format!("  {} hunks", file.raw_hunk_count)
    } else {
        String::new()
    };

    let mut compacted_lines = vec![
        Line::from(""),
        Line::from(vec![
            Span::styled(
                "  \u{1f4e6} ",
                ratatui::style::Style::default().fg(styles::MUTED()),
            ),
            Span::styled(
                &file.path,
                ratatui::style::Style::default().fg(styles::TEXT()),
            ),
            Span::styled(
                format!("  +{} \u{2212}{}{}", file.adds, file.dels, hunks_label),
                ratatui::style::Style::default().fg(styles::DIM()),
            ),
        ]),
        Line::from(""),
        Line::from(Span::styled(
            "  (compacted \u{2014} press Enter to expand)",
            ratatui::style::Style::default().fg(styles::MUTED()),
        )),
        Line::from(""),
        Line::from(Span::styled(
            "  Lock files, generated code, and large diffs are",
            ratatui::style::Style::default().fg(styles::DIM()),
        )),
        Line::from(Span::styled(
            "  compacted automatically to save memory.",
            ratatui::style::Style::default().fg(styles::DIM()),
        )),
    ];
    pad_lines_to_fill(&mut compacted_lines, 0, area.height);
    let text = Paragraph::new(compacted_lines).block(block);

    f.render_widget(Clear, area);
    f.render_widget(text, area);
}

fn render_comment_lines(
    lines: &mut Vec<Line<'_>>,
    comment: &CommentRef,
    (line, place): (Option<usize>, Place),
    width: u16,
    (inline, focused): (bool, bool),
) {
    let unverified = place == Place::Unverified;
    let ctype = comment.comment_type();
    let is_question = ctype == CommentType::Question;
    let is_note = ctype == CommentType::Note;
    let is_stale = comment.is_stale();
    let anchor = comment.anchor_status();
    let is_lost = anchor == "lost" || place.is_detached();

    let bg = if focused {
        styles::COMMENT_FOCUS_BG()
    } else if inline {
        styles::INLINE_COMMENT_BG()
    } else {
        styles::COMMENT_BG()
    };

    let accent = if is_stale {
        styles::STALE()
    } else if is_question || is_note {
        styles::YELLOW()
    } else {
        styles::CYAN()
    };

    let icon = if is_note {
        "📝"
    } else if is_question {
        "❓"
    } else {
        "💬"
    };
    let author = comment.author();

    if inline {
        let line_label = if let Some(ln) = line {
            format!("  \u{256d}\u{2500} {} R{}  ", icon, ln)
        } else {
            format!("  \u{256d}\u{2500} {}  ", icon)
        };
        let label_cols = Span::raw(&line_label).width();
        let fill_len = (width as usize).saturating_sub(label_cols);
        lines.push(
            Line::from(vec![
                Span::styled(
                    line_label,
                    ratatui::style::Style::default().fg(accent).bg(bg),
                ),
                Span::styled(
                    "\u{2500}".repeat(fill_len),
                    ratatui::style::Style::default().fg(styles::BORDER()).bg(bg),
                ),
            ])
            .style(ratatui::style::Style::default().bg(bg)),
        );

        let bar = if focused {
            "  \u{25b8}\u{2502}  "
        } else {
            "  \u{2502}  "
        };
        let mut author_spans = vec![
            Span::styled(
                bar,
                ratatui::style::Style::default()
                    .fg(if focused { styles::PURPLE() } else { accent })
                    .bg(bg),
            ),
            Span::styled(
                author.to_string(),
                ratatui::style::Style::default()
                    .fg(accent)
                    .bg(bg)
                    .add_modifier(ratatui::style::Modifier::BOLD),
            ),
        ];
        let ts = comment.timestamp();
        if !ts.is_empty() {
            let time_part = ts.split('T').nth(1).unwrap_or("").trim_end_matches('Z');
            author_spans.push(Span::styled(
                format!("  {}", time_part),
                ratatui::style::Style::default().fg(styles::DIM()).bg(bg),
            ));
        }
        if anchor == "relocated" && !is_lost {
            author_spans.push(Span::styled(
                "  \u{21aa} moved",
                ratatui::style::Style::default()
                    .fg(styles::RELOCATED_INDICATOR())
                    .bg(bg),
            ));
        } else if is_lost {
            author_spans.push(Span::styled(
                "  ? could not reattach",
                ratatui::style::Style::default()
                    .fg(styles::LOST_INDICATOR())
                    .bg(bg),
            ));
        }
        if is_stale {
            author_spans.push(Span::styled(
                "  \u{26a0} stale",
                ratatui::style::Style::default().fg(styles::STALE()).bg(bg),
            ));
        }
        if unverified {
            author_spans.push(Span::styled(
                "  may have moved",
                ratatui::style::Style::default().fg(styles::STALE()).bg(bg),
            ));
        }
        if comment.is_resolved() {
            author_spans.push(Span::styled(
                "  \u{2713} resolved",
                ratatui::style::Style::default().fg(styles::GREEN()).bg(bg),
            ));
        }
        if comment.is_on_github() {
            author_spans.push(Span::styled(
                "  \u{2191} synced",
                ratatui::style::Style::default().fg(styles::GREEN()).bg(bg),
            ));
        }
        if focused {
            author_spans.push(Span::styled(
                "  \u{25c6}",
                ratatui::style::Style::default()
                    .fg(styles::PURPLE())
                    .bg(bg)
                    .add_modifier(ratatui::style::Modifier::BOLD),
            ));
        }
        lines.push(Line::from(author_spans).style(ratatui::style::Style::default().bg(bg)));

        let bar_style = ratatui::style::Style::default().fg(accent).bg(bg);
        let indent_str = "  \u{2502}  ";
        let max_len = (width as usize).saturating_sub(indent_str.len() + 2);
        let text = comment.text();
        let text_fg = if is_stale || is_lost {
            styles::DIM()
        } else {
            styles::TEXT()
        };
        for wrapped in word_wrap(text, max_len) {
            lines.push(
                Line::from(vec![
                    Span::styled(indent_str, bar_style),
                    Span::styled(
                        format!("  {}", wrapped),
                        ratatui::style::Style::default().fg(text_fg).bg(bg),
                    ),
                ])
                .style(ratatui::style::Style::default().bg(bg)),
            );
        }

        let bottom_fill = (width as usize).saturating_sub(3);
        lines.push(
            Line::from(vec![
                Span::styled(
                    "  \u{2570}",
                    ratatui::style::Style::default().fg(accent).bg(bg),
                ),
                Span::styled(
                    "\u{2500}".repeat(bottom_fill),
                    ratatui::style::Style::default().fg(styles::BORDER()).bg(bg),
                ),
            ])
            .style(ratatui::style::Style::default().bg(bg)),
        );
        return;
    }

    let mut header_spans = vec![
        Span::styled(
            if focused {
                format!("\u{25b8} {} ", icon)
            } else {
                format!("  {} ", icon)
            },
            ratatui::style::Style::default()
                .fg(if focused { styles::PURPLE() } else { accent })
                .bg(bg),
        ),
        Span::styled(
            author.to_string(),
            ratatui::style::Style::default()
                .fg(accent)
                .bg(bg)
                .add_modifier(ratatui::style::Modifier::BOLD),
        ),
    ];

    let ts = comment.timestamp();
    if !ts.is_empty() {
        let time_part = ts.split('T').nth(1).unwrap_or("").trim_end_matches('Z');
        header_spans.push(Span::styled(
            format!("  {}", time_part),
            ratatui::style::Style::default().fg(styles::DIM()).bg(bg),
        ));
    }

    if anchor == "relocated" && !is_lost {
        header_spans.push(Span::styled(
            "  \u{21aa} moved",
            ratatui::style::Style::default()
                .fg(styles::RELOCATED_INDICATOR())
                .bg(bg),
        ));
    } else if is_lost {
        header_spans.push(Span::styled(
            "  ? could not reattach",
            ratatui::style::Style::default()
                .fg(styles::LOST_INDICATOR())
                .bg(bg),
        ));
    }

    if is_stale {
        header_spans.push(Span::styled(
            "  \u{26a0} stale",
            ratatui::style::Style::default().fg(styles::STALE()).bg(bg),
        ));
    }

    if let Some(line) = line {
        header_spans.push(Span::styled(
            format!("  L{line}"),
            ratatui::style::Style::default().fg(styles::DIM()).bg(bg),
        ));
    }

    if unverified {
        header_spans.push(Span::styled(
            "  may have moved",
            ratatui::style::Style::default().fg(styles::STALE()).bg(bg),
        ));
    }

    if comment.is_resolved() {
        header_spans.push(Span::styled(
            "  \u{2713} resolved",
            ratatui::style::Style::default().fg(styles::GREEN()).bg(bg),
        ));
    }

    if comment.is_on_github() {
        header_spans.push(Span::styled(
            "  \u{2191} synced",
            ratatui::style::Style::default().fg(styles::GREEN()).bg(bg),
        ));
    }

    if focused {
        header_spans.push(Span::styled(
            "  \u{25c6} focused",
            ratatui::style::Style::default()
                .fg(styles::PURPLE())
                .bg(bg)
                .add_modifier(ratatui::style::Modifier::BOLD),
        ));
    }

    lines.push(Line::from(header_spans).style(ratatui::style::Style::default().bg(bg)));

    let max_len = width.saturating_sub(8) as usize;
    let text = comment.text();
    let text_fg = if is_stale || is_lost {
        styles::DIM()
    } else {
        styles::TEXT()
    };
    for wrapped in word_wrap(text, max_len) {
        lines.push(
            Line::from(vec![Span::styled(
                format!("      {}", wrapped),
                ratatui::style::Style::default().fg(text_fg).bg(bg),
            )])
            .style(ratatui::style::Style::default().bg(bg)),
        );
    }
}

fn render_reply_lines(
    lines: &mut Vec<Line<'_>>,
    reply: &CommentRef,
    width: u16,
    inline: bool,
    focused: bool,
) {
    let bg = if focused {
        styles::COMMENT_FOCUS_BG()
    } else if inline {
        styles::INLINE_COMMENT_BG()
    } else {
        styles::COMMENT_BG()
    };

    let is_question = reply.comment_type() == CommentType::Question;
    let accent = if is_question {
        styles::YELLOW()
    } else {
        styles::CYAN()
    };
    let icon = if is_question { "❓" } else { "💬" };
    let author = reply.author();

    let prefix = if inline {
        format!("       ↳ {} ", icon)
    } else {
        format!("    ↳ {} ", icon)
    };
    let mut header_spans = vec![
        Span::styled(
            prefix,
            ratatui::style::Style::default().fg(styles::DIM()).bg(bg),
        ),
        Span::styled(
            author.to_string(),
            ratatui::style::Style::default()
                .fg(accent)
                .bg(bg)
                .add_modifier(ratatui::style::Modifier::BOLD),
        ),
    ];

    let ts = reply.timestamp();
    if !ts.is_empty() {
        let time_part = ts.split('T').nth(1).unwrap_or("").trim_end_matches('Z');
        header_spans.push(Span::styled(
            format!("  {}", time_part),
            ratatui::style::Style::default().fg(styles::DIM()).bg(bg),
        ));
    }

    if reply.is_on_github() {
        header_spans.push(Span::styled(
            "  ↑ synced",
            ratatui::style::Style::default().fg(styles::GREEN()).bg(bg),
        ));
    }

    if focused {
        header_spans.push(Span::styled(
            "  ◆",
            ratatui::style::Style::default().fg(styles::PURPLE()).bg(bg),
        ));
    }

    lines.push(Line::from(header_spans).style(ratatui::style::Style::default().bg(bg)));

    // Reply text — split by lines first so paragraph breaks and bullet points are preserved
    let indent: usize = if inline { 12 } else { 10 };
    let max_len = width.saturating_sub(indent as u16) as usize;
    let text = reply.text();
    let padding = " ".repeat(indent.saturating_sub(2));
    for wrapped in word_wrap(text, max_len) {
        lines.push(
            Line::from(vec![Span::styled(
                format!("  {}{}", padding, wrapped),
                ratatui::style::Style::default().fg(styles::TEXT()).bg(bg),
            )])
            .style(ratatui::style::Style::default().bg(bg)),
        );
    }
}

fn render_finding_banner(
    lines: &mut Vec<Line<'_>>,
    finding: &Finding,
    width: u16,
    file_stale: bool,
    focused: bool,
) {
    let bg = if focused {
        styles::FINDING_FOCUS_BG()
    } else {
        styles::FINDING_BG()
    };

    let severity_style = if file_stale {
        styles::stale_style()
    } else {
        match finding.severity {
            RiskLevel::High => styles::risk_high(),
            RiskLevel::Medium => styles::risk_medium(),
            RiskLevel::Low => styles::risk_low(),
            RiskLevel::Info => ratatui::style::Style::default().fg(styles::BLUE()),
        }
    };

    let stale_tag = if file_stale { " [stale]" } else { "" };
    let place_tags: String = [
        (finding.place == Place::Unverified, " [may have moved]"),
        (
            finding.outside_diff || matches!(finding.place, Place::OutsideHunks { .. }),
            " [outside diff]",
        ),
        (finding.earlier_review, " [from an earlier review]"),
    ]
    .into_iter()
    .filter_map(|(shown, tag)| shown.then_some(tag))
    .collect();

    let mut title_spans = vec![Span::styled(
        format!("  {} ", finding.severity.symbol()),
        severity_style,
    )];
    let mark = finding.mark();
    if let Some(mark) = mark {
        let style = if file_stale {
            severity_style
        } else {
            super::panel::finding_mark_style(mark, severity_style)
        };
        title_spans.push(Span::styled(format!("[{}]", mark.label()), style.bg(bg)));
    }
    // A finding can carry neither a lens worth naming nor a defect kind, and an
    // empty `[]` reads as a rendering fault.
    let tag = finding.lens_category_tag();
    if !tag.is_empty() {
        let gap = if mark.is_some() { " " } else { "" };
        title_spans.push(Span::styled(
            format!("{gap}[{tag}]"),
            ratatui::style::Style::default().fg(styles::DIM()).bg(bg),
        ));
    }
    title_spans.push(Span::styled(
        format!(" {}{}{}", finding.title, stale_tag, place_tags),
        ratatui::style::Style::default().fg(styles::ORANGE()).bg(bg),
    ));
    if focused {
        title_spans.push(Span::styled(
            "  ◆ focused",
            ratatui::style::Style::default()
                .fg(styles::PURPLE())
                .bg(bg)
                .add_modifier(ratatui::style::Modifier::BOLD),
        ));
    }

    lines.push(Line::from(title_spans).style(ratatui::style::Style::default().bg(bg)));

    if !finding.description.is_empty() {
        let desc = finding.description.lines().next().unwrap_or("");
        let max_len = width.saturating_sub(6) as usize;
        let truncated = if desc.chars().count() > max_len {
            format!(
                "{}\u{2026}",
                desc.chars()
                    .take(max_len.saturating_sub(1))
                    .collect::<String>()
            )
        } else {
            desc.to_string()
        };
        lines.push(
            Line::from(vec![Span::styled(
                format!("    {}", truncated),
                ratatui::style::Style::default().fg(styles::MUTED()).bg(bg),
            )])
            .style(ratatui::style::Style::default().bg(bg)),
        );
    }

    if !finding.suggestion.is_empty() {
        let sug = finding.suggestion.lines().next().unwrap_or("");
        let max_len = width.saturating_sub(8) as usize;
        let truncated = if sug.chars().count() > max_len {
            format!(
                "{}\u{2026}",
                sug.chars()
                    .take(max_len.saturating_sub(1))
                    .collect::<String>()
            )
        } else {
            sug.to_string()
        };
        lines.push(
            Line::from(vec![Span::styled(
                format!("    \u{2192} {}", truncated),
                ratatui::style::Style::default().fg(styles::GREEN()).bg(bg),
            )])
            .style(ratatui::style::Style::default().bg(bg)),
        );
    }

    render_fix_lines(lines, finding, width, bg);
}

const FIX_PREVIEW_LINES: usize = 10;

fn render_fix_lines(
    lines: &mut Vec<Line<'_>>,
    finding: &Finding,
    width: u16,
    bg: ratatui::style::Color,
) {
    let Some((existing, improved)) = er_service::finding_fix::matching_fix(finding) else {
        return;
    };
    let code = |text: &str| -> Vec<String> {
        let text = text.strip_suffix('\n').unwrap_or(text);
        text.split('\n')
            .map(|line| line.strip_suffix('\r').unwrap_or(line).to_string())
            .collect()
    };
    let max_len = usize::from(width.saturating_sub(8));
    let clip = |line: &str| {
        if line.chars().count() > max_len {
            let kept: String = line.chars().take(max_len.saturating_sub(1)).collect();
            format!("{kept}\u{2026}")
        } else {
            line.to_string()
        }
    };
    let row = |sign: &str, line: &str, style: ratatui::style::Style| {
        Line::from(vec![
            Span::styled("    ", ratatui::style::Style::default().bg(bg)),
            Span::styled(format!("{sign} {}", clip(line)), style),
        ])
        .style(ratatui::style::Style::default().bg(bg))
    };
    for line in code(existing) {
        lines.push(row("-", &line, styles::del_style()));
    }
    let added = if improved.is_empty() {
        Vec::new()
    } else {
        code(improved)
    };
    for line in added.iter().take(FIX_PREVIEW_LINES) {
        lines.push(row("+", line, styles::add_style()));
    }
    let more = added.len().saturating_sub(FIX_PREVIEW_LINES);
    if more > 0 {
        lines.push(
            Line::from(vec![Span::styled(
                format!("    \u{2026} {more} more lines"),
                ratatui::style::Style::default().fg(styles::DIM()).bg(bg),
            )])
            .style(ratatui::style::Style::default().bg(bg)),
        );
    }
}

fn render_empty(f: &mut Frame, area: Rect) {
    let block = Block::default()
        .borders(Borders::NONE)
        .style(ratatui::style::Style::default().bg(styles::BG()));

    let mut empty_lines = vec![
        Line::from(""),
        Line::from(""),
        Line::from(Span::styled(
            "  No files changed",
            ratatui::style::Style::default().fg(styles::MUTED()),
        )),
        Line::from(""),
        Line::from(Span::styled(
            "  Switch modes with [1] [2] [3]",
            ratatui::style::Style::default().fg(styles::DIM()),
        )),
    ];
    pad_lines_to_fill(&mut empty_lines, 0, area.height);
    let text = Paragraph::new(empty_lines).block(block);

    f.render_widget(Clear, area);
    f.render_widget(text, area);
}

fn render_watched(f: &mut Frame, area: Rect, screen: &Screen, path: &str, size: u64) {
    let tab = &screen.tab;
    let content = tab.watched_content;
    let not_ignored = tab.watched_not_ignored.iter().any(|p| p == path);

    let mut lines: Vec<Line> = Vec::new();

    let status_label = if not_ignored {
        "watched · ⚠ not in .gitignore"
    } else {
        "watched · not tracked by git"
    };

    lines.push(Line::from(vec![
        Span::styled(
            format!("  ◉ {}", path),
            ratatui::style::Style::default().fg(styles::WATCHED_TEXT()),
        ),
        Span::styled(
            format!("  ({})", status_label),
            ratatui::style::Style::default().fg(styles::WATCHED_MUTED()),
        ),
    ]));

    let size_str = format_size(size);
    lines.push(Line::from(Span::styled(
        format!("  Size: {}", size_str),
        ratatui::style::Style::default().fg(styles::WATCHED_MUTED()),
    )));

    lines.push(Line::from(""));

    // Snapshot mode: the loop has read the diff against the snapshot
    if let Some(snapshot) = tab.watched_snapshot {
        match snapshot {
            SnapshotDiff::Unchanged => {
                lines.push(Line::from(Span::styled(
                    "  No changes since snapshot",
                    ratatui::style::Style::default().fg(styles::MUTED()),
                )));
                lines.push(Line::from(""));
                lines.push(Line::from(Span::styled(
                    "  Press s to update snapshot",
                    ratatui::style::Style::default().fg(styles::DIM()),
                )));
            }
            SnapshotDiff::Changed(diff_file) => {
                if let Some(diff_file) = diff_file {
                    push_snapshot_diff(
                        &mut lines,
                        diff_file,
                        screen.chrome.config.display.tab_width,
                    );
                }
                lines.push(Line::from(Span::styled(
                    "  Press s to update snapshot",
                    ratatui::style::Style::default().fg(styles::DIM()),
                )));
            }
            SnapshotDiff::Created => {
                lines.push(Line::from(Span::styled(
                    "  Snapshot saved (first view)",
                    ratatui::style::Style::default().fg(styles::GREEN()),
                )));
                render_watched_content_lines(&mut lines, content, size);
            }
            SnapshotDiff::Unreadable => {
                render_watched_content_lines(&mut lines, content, size);
            }
        }
    } else {
        render_watched_content_lines(&mut lines, content, size);
    }

    let title = format!(" {} ", path);
    let block = Block::default()
        .title(Span::styled(
            title,
            ratatui::style::Style::default().fg(styles::WATCHED_TEXT()),
        ))
        .title_alignment(ratatui::layout::Alignment::Left)
        .borders(Borders::NONE)
        .style(ratatui::style::Style::default().bg(styles::BG()))
        .padding(Padding::new(0, 1, 0, 0));

    // Pre-slice to visible rows — same fix as unified render path.
    let inner_height = block.inner(area).height as usize;
    let scroll_y = tab.diff_scroll as usize;
    let visible_end = (scroll_y + inner_height).min(lines.len());
    let mut visible_lines: Vec<Line> = if scroll_y < lines.len() {
        lines.drain(scroll_y..visible_end).collect()
    } else {
        Vec::new()
    };
    let bg_line = Line::from("").style(ratatui::style::Style::default().bg(styles::BG()));
    while visible_lines.len() < inner_height {
        visible_lines.push(bg_line.clone());
    }
    let paragraph = Paragraph::new(visible_lines)
        .block(block)
        .scroll((0, tab.h_scroll));

    f.render_widget(Clear, area);
    f.render_widget(paragraph, area);
}

/// The snapshot diff of a watched file: each hunk header and its lines, unvirtualized.
fn push_snapshot_diff(
    lines: &mut Vec<Line<'_>>,
    diff_file: &er_service::front_end::git::DiffFile,
    tab_width: u8,
) {
    lines.push(Line::from(Span::styled(
        "  diff vs snapshot",
        ratatui::style::Style::default().fg(styles::WATCHED_MUTED()),
    )));
    lines.push(Line::from(""));

    // Render hunk data — use owned strings to avoid lifetime issues
    for hunk in &diff_file.hunks {
        lines.push(
            Line::from(Span::styled(
                format!("  {}", hunk.header),
                styles::hunk_header_style(),
            ))
            .style(styles::hunk_header_style()),
        );

        for diff_line in &hunk.lines {
            if let LineType::Fold(hidden) = diff_line.line_type {
                let fold_text = format!(" ··· {} lines ···", hidden);
                let fold_style = ratatui::style::Style::default().fg(styles::MUTED());
                lines.push(Line::from(vec![Span::styled(fold_text, fold_style)]));
                continue;
            }

            let (prefix, base_style) = match diff_line.line_type {
                LineType::Add => ("+", styles::add_style()),
                LineType::Delete => ("-", styles::del_style()),
                LineType::Context => (" ", styles::default_style()),
                LineType::Fold(_) => unreachable!(),
            };
            let gutter_style = match diff_line.line_type {
                LineType::Add => ratatui::style::Style::default()
                    .fg(styles::DIM())
                    .bg(styles::ADD_BG()),
                LineType::Delete => ratatui::style::Style::default()
                    .fg(styles::DIM())
                    .bg(styles::DEL_BG()),
                LineType::Context => ratatui::style::Style::default().fg(styles::DIM()),
                LineType::Fold(_) => unreachable!(),
            };
            let old_num = diff_line
                .old_num
                .map(|n| format!("{:>4}", n))
                .unwrap_or_else(|| "    ".to_string());
            let new_num = diff_line
                .new_num
                .map(|n| format!("{:>4}", n))
                .unwrap_or_else(|| "    ".to_string());

            let spans = vec![
                Span::styled(format!("{} {} │", old_num, new_num), gutter_style),
                Span::styled(prefix, base_style),
                Span::styled(expand_tabs(&diff_line.content, tab_width), base_style),
            ];
            lines.push(Line::from(spans).style(base_style));
        }
        lines.push(Line::from(""));
    }
}

/// Render watched file content lines (content mode). The text is what the
/// reader thread read; a draw never reads the file (ADR 0073).
fn render_watched_content_lines(
    lines: &mut Vec<Line>,
    content: Option<&WatchedContent>,
    size: u64,
) {
    if size > LARGE_FILE_BYTES {
        lines.push(Line::from(Span::styled(
            format!(
                "  Binary or large file ({:.1} MB)",
                size as f64 / (1024.0 * 1024.0)
            ),
            ratatui::style::Style::default().fg(styles::MUTED()),
        )));
        return;
    }

    match content {
        None => {}
        Some(WatchedContent::Text(content)) => {
            let total_lines = content.lines().count();
            if total_lines > 10_000 {
                lines.push(Line::from(Span::styled(
                    format!("  Large file ({} lines) — content truncated", total_lines),
                    ratatui::style::Style::default().fg(styles::MUTED()),
                )));
                lines.push(Line::from(""));
            }

            let max_lines = total_lines.min(10_000);
            // Use owned strings to avoid lifetime issues with Span
            for (i, line_content) in content.lines().take(max_lines).enumerate() {
                let line_num = i + 1;
                let base_style = styles::watched_line_style();
                let gutter_style = styles::watched_gutter_style();

                let spans = vec![
                    Span::styled(format!("{:>5} │", line_num), gutter_style),
                    Span::styled(line_content.to_string(), base_style),
                ];
                lines.push(Line::from(spans).style(base_style));
            }

            if total_lines > max_lines {
                lines.push(Line::from(""));
                lines.push(Line::from(Span::styled(
                    format!("  ... {} more lines", total_lines - max_lines),
                    ratatui::style::Style::default().fg(styles::MUTED()),
                )));
            }
        }
        Some(WatchedContent::Binary) => {
            lines.push(Line::from(Span::styled(
                format!("  Binary file ({:.1} KB)", size as f64 / 1024.0),
                ratatui::style::Style::default().fg(styles::MUTED()),
            )));
        }
        Some(WatchedContent::Unreadable(e)) => {
            lines.push(Line::from(Span::styled(
                format!("  Error reading file: {}", e),
                ratatui::style::Style::default().fg(styles::RED()),
            )));
        }
    }
}

fn format_size(size: u64) -> String {
    if size < 1024 {
        format!("{} B", size)
    } else if size < 1024 * 1024 {
        format!("{:.1} KB", size as f64 / 1024.0)
    } else {
        format!("{:.1} MB", size as f64 / (1024.0 * 1024.0))
    }
}

#[cfg(test)]
mod finding_dispatch_tests {
    use super::*;
    use er_core::ai_state::AiState;
    use er_service::test_support::er_core;

    /// The open gate: these tests are about mode dispatch, not grading.
    fn layers() -> er_core::review::InlineLayers {
        er_core::review::InlineLayers::default()
    }

    fn hunk_at(new_start: usize, new_count: usize) -> DiffHunk {
        DiffHunk {
            header: String::new(),
            old_start: new_start,
            old_count: new_count,
            new_start,
            new_count,
            lines: Vec::new(),
        }
    }

    fn ai_with_findings() -> AiState {
        let json = r#"{
            "version": 1,
            "diff_hash": "h",
            "files": {
                "src/a.rs": {
                    "risk": "medium",
                    "findings": [
                        {"id":"f-line","severity":"medium","title":"line finding","hunk_index":1,"line_start":30},
                        {"id":"f-hunk","severity":"low","title":"hunk finding","hunk_index":2}
                    ]
                }
            }
        }"#;
        let mut ai = AiState::default();
        ai.review = Some(serde_json::from_str(json).expect("fixture parses"));
        ai
    }

    fn ids(findings: &[&Finding]) -> Vec<String> {
        findings.iter().map(|f| f.id.clone()).collect()
    }

    // Regression: before the fix, PrDiff returned `vec![]` for every finding, so
    // PR-review findings never rendered inline in the TUI (local `--pr` or remote
    // `--remote`) even though the file-tree count showed them. PrDiff must surface
    // line-anchored findings by line — ignoring hunk_index, since a PR / remote
    // `gh pr diff` may not share the review's hunk indexing.
    #[test]
    fn prdiff_surfaces_line_finding_ignoring_hunk_index() {
        let ai = ai_with_findings();
        // Query the WRONG hunk (0) for the finding anchored to hunk 1.
        let found = line_findings_for_mode(&ai, DiffMode::PrDiff, "src/a.rs", 0, 30, &layers());
        assert_eq!(ids(&found), vec!["f-line".to_string()]);
    }

    // Branch mode keeps exact hunk matching — the review was generated against
    // this same branch diff, so hunk indices align. A mismatched hunk must NOT
    // surface the finding; this is what makes the PrDiff branch a real difference.
    #[test]
    fn branch_requires_matching_hunk_for_line_finding() {
        let ai = ai_with_findings();
        let wrong_hunk =
            line_findings_for_mode(&ai, DiffMode::Branch, "src/a.rs", 0, 30, &layers());
        assert!(wrong_hunk.is_empty(), "branch must not match across hunks");
        let right_hunk =
            line_findings_for_mode(&ai, DiffMode::Branch, "src/a.rs", 1, 30, &layers());
        assert_eq!(ids(&right_hunk), vec!["f-line".to_string()]);
    }

    #[test]
    fn prdiff_surfaces_hunk_level_finding() {
        let ai = ai_with_findings();
        let found = hunk_findings_for_mode(
            &ai,
            DiffMode::PrDiff,
            "src/a.rs",
            &hunk_at(100, 5),
            2,
            3,
            &layers(),
        );
        assert_eq!(ids(&found), vec!["f-hunk".to_string()]);
    }

    #[test]
    fn non_review_modes_hide_findings() {
        let ai = ai_with_findings();
        for mode in [
            DiffMode::History,
            DiffMode::Conflicts,
            DiffMode::Hidden,
            DiffMode::Tour,
        ] {
            assert!(line_findings_for_mode(&ai, mode, "src/a.rs", 1, 30, &layers()).is_empty());
            assert!(hunk_findings_for_mode(
                &ai,
                mode,
                "src/a.rs",
                &hunk_at(100, 5),
                2,
                3,
                &layers()
            )
            .is_empty());
        }
    }
}

/// j/k auto-expands tiny files to full-file context, then `fold_context_lines`
/// hides the long context runs. Line-range matching must use the @@ header
/// span (`hunk.new_count`), not the visible Context+Add count, or a GitHub
/// comment on an add after the fold disappears until the next refresh.
#[cfg(test)]
mod github_comment_fold_tests {
    use super::*;
    use er_core::annotations::{ErGithubComments, GithubComment};
    use er_core::diff::{DiffFile, DiffHunk, DiffLine};
    use er_core::status::FileStatus;
    use er_service::test_support::er_core;

    fn line(lt: LineType, content: &str, old: Option<usize>, new: Option<usize>) -> DiffLine {
        DiffLine {
            line_type: lt,
            content: content.to_string(),
            old_num: old,
            new_num: new,
        }
    }

    fn visible_new_count(hunk: &DiffHunk) -> usize {
        hunk.lines
            .iter()
            .filter(|l| matches!(l.line_type, LineType::Context | LineType::Add))
            .count()
    }

    fn folded_full_file_hunk() -> DiffHunk {
        DiffHunk {
            header: "@@ -1,300 +1,310 @@".to_string(),
            old_start: 1,
            old_count: 300,
            new_start: 1,
            new_count: 310,
            lines: vec![
                line(LineType::Context, "keep-start-1", Some(1), Some(1)),
                line(LineType::Context, "keep-start-2", Some(2), Some(2)),
                line(LineType::Context, "keep-start-3", Some(3), Some(3)),
                line(LineType::Fold(280), "", None, None),
                line(LineType::Context, "near-1", Some(284), Some(284)),
                line(LineType::Context, "near-2", Some(285), Some(285)),
                line(LineType::Context, "near-3", Some(286), Some(286)),
                line(LineType::Add, "<Banner type=\"warning\">", None, Some(287)),
                line(LineType::Add, "deprecated now", None, Some(288)),
            ],
        }
    }

    fn gh_comment_on_banner() -> GithubComment {
        GithubComment {
            votes_up: None,
            votes_down: None,
            viewer_vote: None,
            author_association: None,
            id: "gh-1".to_string(),
            timestamp: String::new(),
            file: "page.svelte".to_string(),
            hunk_index: Some(0),
            line_start: Some(288),
            line_end: None,
            line_content: "deprecated now".to_string(),
            commit: None,
            line_text: Vec::new(),
            comment: "technically it's being removed in 30 days".to_string(),
            in_reply_to: None,
            resolved: false,
            source: "github".to_string(),
            github_id: Some(1),
            author: "martin-kr".to_string(),
            outdated: false,
            stale: false,
            context_before: vec![],
            context_after: vec![],
            old_line_start: None,
            hunk_header: "@@ -180,20 +180,36 @@".to_string(),
            anchor_status: "original".to_string(),
            relocated_at_hash: String::new(),
            finding_ref: None,
            side: "RIGHT".to_string(),
        }
    }

    #[test]
    fn visible_new_count_excludes_folded_span_containing_the_comment_line() {
        let hunk = folded_full_file_hunk();
        let visible = visible_new_count(&hunk);
        assert_eq!(visible, 8);
        assert_eq!(hunk.new_start + visible, 9);
    }

    #[test]
    fn comments_for_hunk_resolved_keeps_comment_after_context_fold() {
        let hunk = folded_full_file_hunk();
        let file = DiffFile {
            path: "page.svelte".to_string(),
            status: FileStatus::Modified,
            hunks: vec![hunk],
            adds: 2,
            dels: 0,
            compacted: false,
            raw_hunk_count: 1,
            similarity: None,
        };
        let mut ai = er_core::ai_state::AiState::default();
        ai.github_comments = Some(ErGithubComments {
            version: 1,
            diff_hash: "h".to_string(),
            github: None,
            comments: vec![gh_comment_on_banner()],
        });

        let found = comments_for_hunk_resolved(&ai, &file.path, 0, &file.hunks[0]);
        assert_eq!(
            found.len(),
            1,
            "GitHub comment on an add after a folded context run must still attach"
        );
        assert_eq!(found[0].id(), "gh-1");
        assert_eq!(found[0].line_start(), Some(288));
    }
}

#[cfg(test)]
mod build_split_rows_tests {
    use super::*;
    use er_core::diff::{DiffHunk, DiffLine};
    use er_service::test_support::er_core;

    fn make_line(lt: LineType, content: &str, old: Option<usize>, new: Option<usize>) -> DiffLine {
        DiffLine {
            line_type: lt,
            content: content.to_string(),
            old_num: old,
            new_num: new,
        }
    }

    fn make_hunk(lines: Vec<DiffLine>) -> DiffHunk {
        DiffHunk {
            header: String::new(),
            old_start: 1,
            old_count: 1,
            new_start: 1,
            new_count: 1,
            lines,
        }
    }

    #[test]
    fn build_split_rows_context_both_sides() {
        let hunk = make_hunk(vec![make_line(LineType::Context, "ctx", Some(1), Some(1))]);
        let rows = build_split_rows(&hunk);
        assert_eq!(rows.len(), 1);
        assert!(rows[0].left.is_some());
        assert!(rows[0].right.is_some());
        assert_eq!(rows[0].left.as_ref().unwrap().line_idx, 0);
        assert_eq!(rows[0].right.as_ref().unwrap().line_idx, 0);
    }

    #[test]
    fn build_split_rows_equal_del_add_pair_by_index() {
        let hunk = make_hunk(vec![
            make_line(LineType::Delete, "del0", Some(1), None),
            make_line(LineType::Delete, "del1", Some(2), None),
            make_line(LineType::Add, "add0", None, Some(1)),
            make_line(LineType::Add, "add1", None, Some(2)),
        ]);
        let rows = build_split_rows(&hunk);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].left.as_ref().unwrap().line_idx, 0); // del0
        assert_eq!(rows[0].right.as_ref().unwrap().line_idx, 2); // add0
        assert_eq!(rows[1].left.as_ref().unwrap().line_idx, 1); // del1
        assert_eq!(rows[1].right.as_ref().unwrap().line_idx, 3); // add1
    }

    fn file_with(hunk: DiffHunk) -> er_core::diff::DiffFile {
        er_core::diff::DiffFile {
            path: "script".to_string(),
            status: er_core::status::FileStatus::Modified,
            hunks: vec![hunk],
            adds: 0,
            dels: 0,
            compacted: false,
            raw_hunk_count: 1,
            similarity: None,
        }
    }

    #[test]
    fn held_first_line_only_when_hunk_starts_at_line_one() {
        let first = file_with(make_hunk(vec![make_line(
            LineType::Context,
            "#!/usr/bin/env python",
            Some(1),
            Some(1),
        )]));
        assert_eq!(held_first_line(&first), Some("#!/usr/bin/env python"));

        let later = file_with(make_hunk(vec![make_line(
            LineType::Context,
            "print(1)",
            Some(40),
            Some(40),
        )]));
        assert_eq!(held_first_line(&later), None);
    }

    #[test]
    fn build_split_rows_extra_adds_become_right_only() {
        let hunk = make_hunk(vec![
            make_line(LineType::Delete, "del0", Some(1), None),
            make_line(LineType::Add, "add0", None, Some(1)),
            make_line(LineType::Add, "add1", None, Some(2)),
        ]);
        let rows = build_split_rows(&hunk);
        assert_eq!(rows.len(), 2);
        assert!(rows[0].left.is_some());
        assert!(rows[0].right.is_some());
        assert!(rows[1].left.is_none());
        assert!(rows[1].right.is_some());
    }

    #[test]
    fn build_split_rows_extra_dels_become_left_only() {
        let hunk = make_hunk(vec![
            make_line(LineType::Delete, "del0", Some(1), None),
            make_line(LineType::Delete, "del1", Some(2), None),
            make_line(LineType::Add, "add0", None, Some(1)),
        ]);
        let rows = build_split_rows(&hunk);
        assert_eq!(rows.len(), 2);
        assert!(rows[0].left.is_some());
        assert!(rows[0].right.is_some());
        assert!(rows[1].left.is_some());
        assert!(rows[1].right.is_none());
    }

    #[test]
    fn build_split_rows_standalone_add_right_only() {
        let hunk = make_hunk(vec![
            make_line(LineType::Context, "ctx", Some(1), Some(1)),
            make_line(LineType::Add, "add0", None, Some(2)),
        ]);
        let rows = build_split_rows(&hunk);
        assert_eq!(rows.len(), 2);
        assert!(rows[0].left.is_some());
        assert!(rows[0].right.is_some());
        assert!(rows[1].left.is_none());
        assert!(rows[1].right.is_some());
    }

    #[test]
    fn build_split_rows_standalone_del_left_only() {
        let hunk = make_hunk(vec![
            make_line(LineType::Delete, "del0", Some(1), None),
            make_line(LineType::Context, "ctx", Some(2), Some(1)),
        ]);
        let rows = build_split_rows(&hunk);
        assert_eq!(rows.len(), 2);
        assert!(rows[0].left.is_some());
        assert!(rows[0].right.is_none());
        assert!(rows[1].left.is_some());
        assert!(rows[1].right.is_some());
    }

    #[test]
    fn build_split_rows_fold_both_sides() {
        let hunk = make_hunk(vec![make_line(LineType::Fold(5), "", None, None)]);
        let rows = build_split_rows(&hunk);
        assert_eq!(rows.len(), 1);
        assert!(rows[0].left.is_some());
        assert!(rows[0].right.is_some());
        assert_eq!(rows[0].left.as_ref().unwrap().line_idx, 0);
        assert_eq!(rows[0].right.as_ref().unwrap().line_idx, 0);
    }

    #[test]
    fn inline_comment_skips_delete_when_add_has_same_new_num() {
        let hunk = make_hunk(vec![
            make_line(LineType::Delete, "old", Some(5), None),
            make_line(LineType::Add, "new", None, Some(5)),
        ]);
        assert!(!should_render_inline_line_comment(&hunk.lines[0], &hunk, 5));
        assert!(should_render_inline_line_comment(&hunk.lines[1], &hunk, 5));
    }

    #[test]
    fn inline_comment_renders_on_delete_when_no_matching_new_num() {
        let hunk = make_hunk(vec![make_line(LineType::Delete, "gone", Some(10), None)]);
        assert!(should_render_inline_line_comment(&hunk.lines[0], &hunk, 10));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixed(improved: &str, anchor: er_service::front_end::ai::FixAnchor) -> Finding {
        let mut finding: Finding = serde_json::from_value(serde_json::json!({
            "id": "f", "severity": "medium", "title": "Index can panic",
            "suggestion": "Use get", "line_start": 4,
            "existing_code": "let a = b[i];\nlet c = a;", "improved_code": improved
        }))
        .unwrap_or_else(|e| panic!("{e}"));
        finding.fix_anchor = anchor;
        finding
    }

    fn banner(finding: &Finding) -> Vec<Line<'static>> {
        let mut lines = Vec::new();
        render_finding_banner(&mut lines, finding, 80, false, false);
        lines
    }

    fn text(lines: &[Line<'_>]) -> Vec<String> {
        lines.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn banner_draws_the_fix_lines() {
        use er_service::front_end::ai::FixAnchor;
        let lines = banner(&fixed("let a = b.get(i);\n", FixAnchor::Matches));
        assert_eq!(
            text(&lines)[2..],
            [
                "    - let a = b[i];",
                "    - let c = a;",
                "    + let a = b.get(i);",
            ]
        );
        assert_eq!(lines[2].spans[1].style, styles::del_style());
        assert_eq!(lines[4].spans[1].style, styles::add_style());

        let long = (0..12)
            .map(|n| format!("line {n}"))
            .collect::<Vec<_>>()
            .join("\n");
        let drawn = text(&banner(&fixed(&long, FixAnchor::Matches)));
        assert_eq!(drawn.len(), 2 + 2 + 10 + 1);
        assert_eq!(drawn[13], "    + line 9");
        assert_eq!(drawn[14], "    \u{2026} 2 more lines");

        let deleted = text(&banner(&fixed("", FixAnchor::Matches)));
        assert_eq!(deleted.len(), 4);

        for anchor in [FixAnchor::Mismatch, FixAnchor::Unchecked, FixAnchor::NoFix] {
            assert_eq!(banner(&fixed("x", anchor)).len(), 2, "{anchor:?}");
        }
    }

    #[test]
    fn format_size_bytes_range() {
        assert_eq!(format_size(0), "0 B");
        assert_eq!(format_size(512), "512 B");
        assert_eq!(format_size(1023), "1023 B");
    }

    #[test]
    fn format_size_kb_range() {
        assert_eq!(format_size(1024), "1.0 KB");
        assert_eq!(format_size(2048), "2.0 KB");
        assert_eq!(format_size(1536), "1.5 KB");
    }

    #[test]
    fn format_size_mb_range() {
        assert_eq!(format_size(1048576), "1.0 MB");
        assert_eq!(format_size(2 * 1024 * 1024), "2.0 MB");
    }
}

#[cfg(test)]
mod snapshot_diff_tests {
    use super::*;
    use er_service::test_support::er_core;

    #[test]
    fn push_snapshot_diff_renders_each_hunk_with_gutter_and_expanded_tabs() {
        let raw = "diff --git a/w.txt b/w.txt\n--- a/w.txt\n+++ b/w.txt\n@@ -1,2 +1,2 @@\n keep\n-old\tx\n+new\tx\n";
        let file = er_core::diff::parse_diff(raw).remove(0);
        let mut lines = Vec::new();
        push_snapshot_diff(&mut lines, &file, 2);
        let text: Vec<String> = lines.iter().map(ToString::to_string).collect();
        assert_eq!(
            text,
            vec![
                "  diff vs snapshot",
                "",
                "  @@ -1,2 +1,2 @@",
                "   1    1 │ keep",
                "   2      │-old x",
                "        2 │+new x",
                "",
            ]
        );
    }
}

#[cfg(test)]
mod bounded_draw_tests {
    use super::*;
    use crate::service::golden_tests::{screen_of, section_scene, Scene};
    use er_core::diff::{DiffHunk, DiffLine};
    use er_service::test_support::er_core;
    use ratatui::backend::TestBackend;
    use ratatui::buffer::Buffer;
    use ratatui::Terminal;

    fn line(lt: LineType, content: &str, old: Option<usize>, new: Option<usize>) -> DiffLine {
        DiffLine {
            line_type: lt,
            content: content.to_string(),
            old_num: old,
            new_num: new,
        }
    }

    fn file(path: &str, lines: Vec<DiffLine>) -> er_core::diff::DiffFile {
        let count = |lt| lines.iter().filter(|l| l.line_type == lt).count();
        let (adds, dels) = (count(LineType::Add), count(LineType::Delete));
        er_core::diff::DiffFile {
            path: path.to_string(),
            status: er_core::status::FileStatus::Modified,
            adds,
            dels,
            compacted: false,
            raw_hunk_count: 1,
            similarity: None,
            hunks: vec![DiffHunk {
                header: format!("@@ -1,{dels} +1,{adds} @@"),
                old_start: 1,
                old_count: dels,
                new_start: 1,
                new_count: adds,
                lines,
            }],
        }
    }

    fn draw(scene: &Scene, split: bool, hl: &mut Highlighter) -> Buffer {
        let screen = screen_of(scene);
        let mut terminal = Terminal::new(TestBackend::new(120, 40)).unwrap();
        terminal
            .draw(|f| {
                if split {
                    render_split(f, f.area(), &screen, hl, &scene.config);
                } else {
                    render(f, f.area(), &screen, hl);
                }
            })
            .unwrap();
        terminal.backend().buffer().clone()
    }

    fn text(buffer: &Buffer) -> String {
        buffer
            .content
            .chunks(usize::from(buffer.area.width))
            .map(|row| row.iter().map(|cell| cell.symbol()).collect::<String>() + "\n")
            .collect()
    }

    fn minified() -> Scene {
        let content = "a.b(c,\"d\");".repeat(100_000);
        let mut scene = section_scene();
        scene.files(vec![file(
            "x.js",
            vec![
                line(LineType::Delete, &content, Some(1), None),
                line(LineType::Add, &content, None, Some(1)),
            ],
        )]);
        scene
    }

    #[test]
    fn a_minified_line_is_not_highlighted_whole() {
        for split in [false, true] {
            let scene = minified();
            let mut hl = Highlighter::new();

            let drawn = text(&draw(&scene, split, &mut hl));

            assert!(drawn.contains("a.b(c,\"d\");a.b("), "{drawn}");
            assert!(
                hl.longest_parsed() < 10_000,
                "split {split}: syntect read a line of {} bytes",
                hl.longest_parsed()
            );
        }
    }

    fn wrapped_bundle() -> (Scene, String) {
        let content = (0..10_000).fold(String::new(), |mut text, n| {
            let _ = std::fmt::Write::write_fmt(&mut text, format_args!("v{n}=f({n}); "));
            text
        });
        let mut scene = section_scene();
        scene.config.display.wrap_lines = true;
        scene.files(vec![file(
            "x.js",
            vec![
                line(LineType::Delete, &content, Some(1), None),
                line(LineType::Add, &content, None, Some(1)),
            ],
        )]);
        (scene, content)
    }

    fn check_wrapped_bundle(split: bool, wrap_width: usize) {
        let (mut scene, content) = wrapped_bundle();
        let rows = word_wrap(&content, wrap_width);
        for scroll in [0_u16, 700] {
            scene.state.diff_scroll = scroll;
            let mut hl = Highlighter::new();

            let drawn = text(&draw(&scene, split, &mut hl));

            let shown = &rows[usize::from(scroll) + 10];
            assert!(drawn.contains(shown.as_str()), "{scroll}: {shown}\n{drawn}");
            assert!(
                hl.bytes_parsed() < 20_000,
                "split {split} at {scroll}: syntect read {} bytes",
                hl.bytes_parsed()
            );
        }
    }

    #[test]
    fn a_wrapped_minified_line_is_highlighted_only_where_it_shows() {
        check_wrapped_bundle(false, 107);
    }

    #[test]
    fn a_split_wrapped_minified_line_is_highlighted_only_where_it_shows() {
        check_wrapped_bundle(true, 51);
    }

    #[test]
    fn a_minified_line_still_scrolls_sideways() {
        let mut scene = minified();
        for (h_scroll, shown) in [(1100, "a.b(c,"), (22_001, ".b(c,\"d\");a.b(")] {
            scene.state.h_scroll = h_scroll;
            let drawn = text(&draw(&scene, false, &mut Highlighter::new()));
            let row = drawn.lines().find(|row| row.contains(shown));
            let row = row.unwrap_or_else(|| panic!("no code at {h_scroll}\n{drawn}"));
            assert!(
                row.trim_end().len() > 100,
                "{h_scroll}: a short row {row:?}"
            );
        }
    }

    fn rewritten() -> Scene {
        const LINES: usize = 3_000;
        let deleted =
            (1..=LINES).map(|n| line(LineType::Delete, &format!("old {n}"), Some(n), None));
        let added = (1..=LINES).map(|n| line(LineType::Add, &format!("new {n}"), None, Some(n)));
        let mut scene = section_scene();
        scene.files(vec![file("list.lock", deleted.chain(added).collect())]);
        scene
    }

    #[test]
    fn a_rewritten_file_reads_no_hunk_line_past_the_viewport() {
        let mut hl = Highlighter::new();
        for (split, scroll, first, most) in [
            (false, 0, "old 1 ", 200),
            (false, 2_000, "old 2010 ", 3_000),
            (true, 0, "old 1 ", 400),
        ] {
            let mut scene = rewritten();
            scene.state.diff_scroll = scroll;
            HUNK_LINES_READ.with(|read| read.set(0));

            let drawn = text(&draw(&scene, split, &mut hl));

            let read = HUNK_LINES_READ.with(std::cell::Cell::get);
            assert!(drawn.contains(first), "{drawn}");
            assert!(read < most, "split {split} at {scroll}: {read} lines read");
        }
    }
}
