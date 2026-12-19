use ratatui::{
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Padding, Paragraph},
    Frame,
};

use super::file_tree::shorten_path;
use super::styles;
use super::utils::{horizontal_rule, word_wrap};
use crate::screen::Screen;
use er_service::front_end::ai::{
    AiState, AnnotationKind, CommentRef, CommentType, Confidence, DetachReason, DetachedItem,
    FindingMark, PanelContent, Place, ReviewFocus, RiskLevel,
};
use er_service::front_end::approval::{approval_covers_older_commit, older_approval_note};

fn check_icon(bucket: Option<&str>) -> (&'static str, ratatui::style::Color) {
    match bucket {
        Some("pass" | "success") => ("✓", styles::GREEN()),
        Some("fail" | "failure" | "cancelled" | "timed_out") => ("✗", styles::RED_TEXT()),
        Some("skipped") => ("–", styles::MUTED()),
        _ => ("○", styles::DIM()),
    }
}

fn review_state_style(state: &str) -> (&'static str, ratatui::style::Color) {
    match state {
        "APPROVED" => ("✓ approved", styles::GREEN()),
        "CHANGES_REQUESTED" => ("✗ changes requested", styles::RED_TEXT()),
        "COMMENTED" => ("◆ commented", styles::CYAN()),
        "DISMISSED" => ("– dismissed", styles::MUTED()),
        _ => ("○ pending", styles::DIM()),
    }
}

fn older_approval(
    reviewer: &er_service::front_end::github::ReviewerStatus,
    head_oid: Option<&str>,
) -> Option<String> {
    let commit = reviewer.commit_oid.as_deref();
    approval_covers_older_commit(&reviewer.state, commit, head_oid)
        .then(|| older_approval_note(commit.unwrap_or_default(), head_oid.unwrap_or_default()))
}

pub fn render(f: &mut Frame, area: Rect, screen: &Screen) {
    let panel_content = match &screen.tab.panel {
        Some(c) => *c,
        None => return,
    };

    render_panel(f, area, screen, panel_content);
}

fn render_panel(f: &mut Frame, area: Rect, screen: &Screen, content: PanelContent) {
    let tab = &screen.tab;
    let ai = screen.data.ai;
    let mut lines: Vec<Line> = Vec::new();

    let has_ai = ai.has_data() || !screen.data.detached.is_empty();
    let has_pr = screen.data.pr.is_some();

    let file_style = if content == PanelContent::FileDetail {
        Style::default()
            .fg(styles::PURPLE())
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(styles::DIM())
    };

    let mut tab_spans = vec![
        Span::styled(" [", Style::default().fg(styles::MUTED())),
        Span::styled("File", file_style),
        Span::styled("]", Style::default().fg(styles::MUTED())),
    ];

    if has_ai {
        let ai_style = if content == PanelContent::AiSummary {
            Style::default()
                .fg(styles::PURPLE())
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(styles::DIM())
        };
        tab_spans.push(Span::styled(" [", Style::default().fg(styles::MUTED())));
        tab_spans.push(Span::styled("AI", ai_style));
        tab_spans.push(Span::styled("]", Style::default().fg(styles::MUTED())));
    }

    if has_pr {
        let pr_style = if content == PanelContent::PrOverview {
            Style::default()
                .fg(styles::PURPLE())
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(styles::DIM())
        };
        tab_spans.push(Span::styled(" [", Style::default().fg(styles::MUTED())));
        tab_spans.push(Span::styled("PR", pr_style));
        tab_spans.push(Span::styled("]", Style::default().fg(styles::MUTED())));
    }

    let log_style = if content == PanelContent::AgentLog {
        Style::default()
            .fg(styles::PURPLE())
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(styles::DIM())
    };
    tab_spans.push(Span::styled(" [", Style::default().fg(styles::MUTED())));
    tab_spans.push(Span::styled("Log", log_style));
    tab_spans.push(Span::styled("]", Style::default().fg(styles::MUTED())));

    lines.push(Line::from(tab_spans));
    lines.push(Line::from(vec![Span::styled(
        horizontal_rule(area.width.saturating_sub(2) as usize),
        Style::default().fg(styles::BORDER()),
    )]));

    match content {
        PanelContent::FileDetail => render_file_detail(&mut lines, area, screen),
        PanelContent::PrOverview => render_pr_overview(&mut lines, area, screen),
        PanelContent::AiSummary => render_ai_summary(&mut lines, area, screen, ai),
        PanelContent::AgentLog => render_agent_log(&mut lines, area, screen),
    }

    let border_style = if tab.panel_focus {
        Style::default().fg(styles::PURPLE())
    } else {
        Style::default().fg(styles::BORDER())
    };

    let block = Block::default()
        .borders(Borders::LEFT)
        .border_style(border_style)
        .style(Style::default().bg(styles::SURFACE()))
        .padding(Padding::new(0, 1, 0, 0));

    // `drain_agent_log` tracks auto-scroll in *entries*, but each entry word-wraps into one
    // or more lines — so the stored offset under-shoots the bottom. Recompute here, where
    // the wrapped line count is known. Only borders LEFT + horizontal padding, so the inner
    // height is the full area height.
    let scroll = if content == PanelContent::AgentLog {
        lines
            .len()
            .saturating_sub(area.height as usize)
            .min(u16::MAX as usize) as u16
    } else {
        tab.panel_scroll
    };

    let paragraph = Paragraph::new(lines).block(block).scroll((scroll, 0));

    f.render_widget(paragraph, area);
}

fn render_file_detail<'a>(lines: &mut Vec<Line<'a>>, area: Rect, screen: &'a Screen<'a>) {
    let tab = &screen.tab;
    let ai = screen.data.ai;
    let ai_stale = ai.is_stale;

    let file = tab.selected_diff_file;
    let file_path = file.map(|f| f.path.as_str());
    let file_stale = file_path.map_or(ai_stale, |p| ai.is_file_stale(p));

    let Some(path) = file_path else {
        lines.push(Line::from(""));
        lines.push(Line::from(vec![Span::styled(
            " No file selected",
            Style::default().fg(styles::MUTED()),
        )]));
        return;
    };

    let max_w = area.width.saturating_sub(3) as usize;
    let path_style = Style::default()
        .fg(styles::TEXT())
        .add_modifier(Modifier::BOLD);
    for wrapped in word_wrap(path, max_w) {
        lines.push(Line::from(vec![Span::styled(
            format!(" {}", wrapped),
            path_style,
        )]));
    }
    push_review_rounds(lines, ai.rounds.as_ref());
    lines.push(Line::from(""));

    let detached: Vec<&DetachedItem> = screen
        .data
        .detached
        .iter()
        .filter(|item| on_file(ai, item, path))
        .collect();
    if !detached.is_empty() {
        lines.push(Line::from(vec![Span::styled(
            format!(" Could not reattach ({})", detached.len()),
            Style::default()
                .fg(styles::LOST_INDICATOR())
                .add_modifier(Modifier::BOLD),
        )]));
        let width = area.width.saturating_sub(3) as usize;
        for item in detached {
            let focused = match item.kind {
                AnnotationKind::Finding => tab.focused_finding_id,
                _ => tab.focused_comment_id,
            };
            let selected = focused == Some(item.id.as_str());
            lines.extend(detached_row(item, selected, false, width));
        }
        lines.push(Line::from(""));
    }

    // AI file risk (assessment metadata — distinct from line-anchored findings below)
    if tab.layers.show_ai_findings {
        if let Some(fr) = ai.file_review(path) {
            let risk_label = match fr.risk {
                RiskLevel::High => "HIGH",
                RiskLevel::Medium => "MED",
                RiskLevel::Low => "LOW",
                RiskLevel::Info => "INFO",
            };
            let header_style = if file_stale {
                styles::stale_style().add_modifier(Modifier::BOLD)
            } else {
                Style::default()
                    .fg(styles::CYAN())
                    .add_modifier(Modifier::BOLD)
            };

            lines.push(Line::from(vec![Span::styled(
                format!(" ─── File risk: {risk_label} ───"),
                header_style,
            )]));

            let max_w = area.width.saturating_sub(3) as usize;

            if !fr.risk_reason.is_empty() {
                for wrapped in word_wrap(&fr.risk_reason, max_w) {
                    lines.push(Line::from(vec![Span::styled(
                        format!(" {}", wrapped),
                        Style::default().fg(styles::DIM()),
                    )]));
                }
            }

            if !fr.summary.is_empty() {
                lines.push(Line::from(vec![Span::styled(
                    " Summary",
                    Style::default().fg(styles::DIM()),
                )]));
                for wrapped in word_wrap(&fr.summary, max_w) {
                    lines.push(Line::from(vec![Span::styled(
                        format!(" {}", wrapped),
                        Style::default().fg(styles::TEXT()),
                    )]));
                }
            }

            lines.push(Line::from(""));
        }
    }

    render_file_findings(lines, area, screen, path);

    // Comments section — collect all top-level comments for this file across all hunks
    // hunk_count comes from the current diff model, not the AI sidecar; a stale
    // sidecar may reference hunks beyond it, which the comment lookups tolerate.
    let selected_file = screen.data.file(tab.selected_file);
    let hunk_count = selected_file.map(|f| f.hunks.len()).unwrap_or(0);

    let mut file_comments: Vec<CommentRef> = ai.comments_for_file_unanchored(path);
    for hi in 0..hunk_count {
        for cr in ai.comments_for_hunk(path, hi) {
            if cr.in_reply_to().is_none() {
                file_comments.push(cr);
            }
        }
    }

    if file_comments.is_empty() {
        lines.push(Line::from(vec![Span::styled(
            " No comments for this file",
            Style::default().fg(styles::MUTED()),
        )]));
        return;
    }

    let q_count = file_comments
        .iter()
        .filter(|c| c.comment_type() == CommentType::Question)
        .count();
    let note_count = file_comments
        .iter()
        .filter(|c| c.comment_type() == CommentType::Note)
        .count();
    let gh_count = file_comments
        .iter()
        .filter(|c| c.comment_type() == CommentType::GitHubComment)
        .count();

    let mut parts: Vec<String> = Vec::new();
    if note_count > 0 {
        parts.push(format!("Notes ({note_count})"));
    }
    if q_count > 0 {
        parts.push(format!("Questions ({q_count})"));
    }
    if gh_count > 0 {
        parts.push(format!("Comments ({gh_count})"));
    }
    let header = format!(" {}", parts.join(" + "));

    lines.push(Line::from(vec![Span::styled(
        header,
        Style::default()
            .fg(styles::CYAN())
            .add_modifier(Modifier::BOLD),
    )]));
    lines.push(Line::from(""));

    let max_w = area.width.saturating_sub(5) as usize;

    for comment in &file_comments {
        let ctype = comment.comment_type();
        let is_question = ctype == CommentType::Question;
        let is_note = ctype == CommentType::Note;
        let accent = if comment.is_stale() {
            styles::STALE()
        } else if is_question || is_note {
            styles::YELLOW()
        } else {
            styles::CYAN()
        };
        // Notes get a distinct bullet so they read apart from questions/comments.
        let bullet = if is_note { "▪" } else { "◆" };

        let at = ai.comment_placed(comment);
        let target = match at.map_or((None, None), |at| (at.hunk_index, at.line_start)) {
            (Some(hi), Some(l)) => format!("h{}:L{}", hi + 1, l),
            (Some(hi), None) => format!("h{}", hi + 1),
            (None, Some(l)) => format!("L{l}"),
            (None, None) => "file".to_string(),
        };

        let unplaced = comment.anchor_status() == "lost" || ai.comment_place(comment).is_detached();
        let author = comment.author();

        let mut header_spans = vec![
            Span::styled(format!(" {} ", bullet), Style::default().fg(accent)),
            Span::styled(
                author.to_string(),
                Style::default().fg(accent).add_modifier(Modifier::BOLD),
            ),
            if unplaced {
                Span::styled(
                    "  ? could not reattach",
                    Style::default().fg(styles::LOST_INDICATOR()),
                )
            } else {
                Span::styled(format!("  {}", target), Style::default().fg(styles::DIM()))
            },
        ];

        if comment.is_stale() {
            header_spans.push(Span::styled(
                "  ⚠ stale",
                Style::default().fg(styles::STALE()),
            ));
        }

        if ai.comment_place(comment) == Place::Unverified {
            header_spans.push(Span::styled(
                "  may have moved",
                Style::default().fg(styles::STALE()),
            ));
        }

        if comment.is_on_github() {
            header_spans.push(Span::styled(
                "  ↑ synced",
                Style::default().fg(styles::GREEN()),
            ));
        }

        let replies = ai.replies_to(comment.id());
        if !replies.is_empty() {
            header_spans.push(Span::styled(
                format!("  ↳ {}", replies.len()),
                Style::default().fg(styles::DIM()),
            ));
        }

        lines.push(Line::from(header_spans));

        let text_fg = if comment.is_stale() {
            styles::DIM()
        } else {
            styles::TEXT()
        };
        for wrapped in word_wrap(comment.text(), max_w) {
            lines.push(Line::from(vec![Span::styled(
                format!("   {}", wrapped),
                Style::default().fg(text_fg),
            )]));
        }

        for reply in &replies {
            let reply_author = reply.author();
            lines.push(Line::from(vec![
                Span::styled("   ↳ ", Style::default().fg(styles::DIM())),
                Span::styled(
                    reply_author.to_string(),
                    Style::default()
                        .fg(styles::CYAN())
                        .add_modifier(Modifier::BOLD),
                ),
            ]));
            for wrapped in word_wrap(reply.text(), max_w.saturating_sub(4)) {
                lines.push(Line::from(vec![Span::styled(
                    format!("       {}", wrapped),
                    Style::default().fg(styles::TEXT()),
                )]));
            }
        }

        lines.push(Line::from(""));
    }
}

fn render_file_findings(lines: &mut Vec<Line<'_>>, area: Rect, screen: &Screen, path: &str) {
    let tab = &screen.tab;
    let ai = screen.data.ai;
    if !tab.layers.show_ai_findings {
        return;
    }
    let Some(fr) = ai.file_review(path) else {
        return;
    };
    if fr.findings.is_empty() {
        return;
    }
    let file_stale = ai.is_file_stale(path);
    let max_w = area.width.saturating_sub(5) as usize;

    let sorted_findings = sorted_file_findings(fr);

    // The count describes what the list is about to draw, and names
    // what it is not drawing. A number that counts hidden rows is
    // how a filter stops being trusted.
    let passing = sorted_findings
        .iter()
        .filter(|f| f.passes(tab.layers))
        .count();
    let groups = file_finding_rows(ai, tab.layers, path, fr);
    let resolved_count = sorted_findings.iter().filter(|f| f.resolved).count();
    let dropped_count = sorted_findings
        .iter()
        .filter(|f| matches!(f.confidence, Confidence::Dropped))
        .count();
    let below_gate = sorted_findings
        .len()
        .saturating_sub(passing + resolved_count + dropped_count);
    let header = findings_header(
        groups.len(),
        groups.pre_existing_count(),
        below_gate,
        resolved_count,
    );
    lines.push(Line::from(vec![Span::styled(
        header,
        Style::default()
            .fg(styles::PURPLE())
            .add_modifier(Modifier::BOLD),
    )]));
    push_arbiter_effect(lines, screen, &fr.findings);
    lines.push(Line::from(""));
    let FindingGroups {
        security,
        own,
        pre_existing,
    } = groups;
    let has_security = !security.is_empty();
    if !security.is_empty() {
        lines.push(Line::from(vec![Span::styled(
            format!(" Security ({})", security.len()),
            Style::default()
                .fg(styles::YELLOW())
                .add_modifier(Modifier::BOLD),
        )]));
        for finding in security {
            push_finding(lines, screen, finding, file_stale, max_w);
        }
    }
    if !own.is_empty() {
        if has_security {
            lines.push(Line::from(vec![Span::styled(
                format!(" Findings ({})", own.len()),
                Style::default()
                    .fg(styles::PURPLE())
                    .add_modifier(Modifier::BOLD),
            )]));
        }
        for finding in own {
            push_finding(lines, screen, finding, file_stale, max_w);
        }
    }
    if !pre_existing.is_empty() {
        lines.push(Line::from(vec![Span::styled(
            format!(" Pre-existing ({})", pre_existing.len()),
            Style::default().fg(styles::DIM()),
        )]));
        for finding in pre_existing {
            push_finding(lines, screen, finding, file_stale, max_w);
        }
    }
}

fn findings_header(
    visible: usize,
    pre_existing: usize,
    below_gate: usize,
    resolved: usize,
) -> String {
    let mut header = format!(" Findings ({visible})");
    if pre_existing > 0 {
        header.push_str(&format!(" · {pre_existing} pre-existing"));
    }
    if below_gate > 0 {
        header.push_str(&format!(" · {below_gate} below gate"));
    }
    if resolved > 0 {
        header.push_str(&format!(" · {resolved} resolved"));
    }
    header
}

/// A file's findings in the File panel's order: resolved last, then by how
/// much the grade can be trusted, the place and the severity.
fn sorted_file_findings(
    fr: &er_service::front_end::ai::ErFileReview,
) -> Vec<&er_service::front_end::ai::Finding> {
    let mut sorted_findings: Vec<&er_service::front_end::ai::Finding> =
        fr.findings.iter().collect();
    sorted_findings.sort_by(|a, b| {
        let sev_ord = |r: &RiskLevel| match r {
            RiskLevel::High => 0,
            RiskLevel::Medium => 1,
            RiskLevel::Low => 2,
            RiskLevel::Info => 3,
        };
        // Resolved findings sink to the bottom; active ones sort by
        // how much the grade can be trusted, then severity. The
        // direction lives on the type (`trust_rank`), not here.
        a.resolved
            .cmp(&b.resolved)
            .then_with(|| a.confidence.trust_rank().cmp(&b.confidence.trust_rank()))
            .then_with(|| a.hunk_index.cmp(&b.hunk_index))
            .then_with(|| a.line_start.cmp(&b.line_start))
            .then_with(|| sev_ord(&a.severity).cmp(&sev_ord(&b.severity)))
    });
    sorted_findings
}

pub fn drawn_file_findings<'a>(
    ai: &'a er_service::front_end::ai::AiState,
    layers: &er_service::front_end::ai::InlineLayers,
    path: &'a str,
) -> Vec<&'a er_service::front_end::ai::Finding> {
    let Some(fr) = ai.file_review(path).filter(|_| layers.show_ai_findings) else {
        return Vec::new();
    };
    file_finding_rows(ai, layers, path, fr).drawn()
}

fn file_finding_rows<'a>(
    ai: &'a er_service::front_end::ai::AiState,
    layers: &er_service::front_end::ai::InlineLayers,
    path: &'a str,
    fr: &'a er_service::front_end::ai::ErFileReview,
) -> FindingGroups<'a> {
    let passing = sorted_file_findings(fr)
        .into_iter()
        .filter(|f| f.passes(layers) && !f.place.is_detached());
    let visible = project_file_findings(path, passing, &ai.arbiter_graded_keys);
    FindingGroups::of(&visible)
}

struct FindingGroups<'a> {
    security: Vec<&'a er_service::front_end::ai::Finding>,
    own: Vec<&'a er_service::front_end::ai::Finding>,
    pre_existing: Vec<&'a er_service::front_end::ai::Finding>,
}

impl<'a> FindingGroups<'a> {
    fn of(findings: &[&'a er_service::front_end::ai::Finding]) -> Self {
        let (security, rest) = security_first(findings);
        let (pre_existing, own) = rest.into_iter().partition(|finding| finding.pre_existing);
        Self {
            security,
            own,
            pre_existing,
        }
    }

    fn len(&self) -> usize {
        self.security.len() + self.own.len() + self.pre_existing.len()
    }

    fn pre_existing_count(&self) -> usize {
        self.security.iter().filter(|f| f.pre_existing).count() + self.pre_existing.len()
    }

    fn drawn(self) -> Vec<&'a er_service::front_end::ai::Finding> {
        self.security
            .into_iter()
            .chain(self.own)
            .chain(self.pre_existing)
            .collect()
    }
}

fn project_file_findings<'a>(
    path: &'a str,
    findings: impl IntoIterator<Item = &'a er_service::front_end::ai::Finding>,
    graded_keys: &std::collections::HashSet<String>,
) -> Vec<&'a er_service::front_end::ai::Finding> {
    er_service::front_end::ai::project_visible_findings(
        findings.into_iter().map(|finding| (path, finding)),
        graded_keys,
    )
    .into_iter()
    .map(|(_, finding)| finding)
    .collect()
}

fn security_first<'a>(
    findings: &[&'a er_service::front_end::ai::Finding],
) -> (
    Vec<&'a er_service::front_end::ai::Finding>,
    Vec<&'a er_service::front_end::ai::Finding>,
) {
    findings
        .iter()
        .copied()
        .partition(|finding| finding.is_security_stage())
}

pub fn finding_mark_style(mark: FindingMark, severity: Style) -> Style {
    match mark {
        FindingMark::Important => severity,
        FindingMark::Nit => severity.fg(styles::DIM()),
        FindingMark::PreExisting => severity.fg(styles::PURPLE()),
    }
}

fn finding_title_text(finding: &er_service::front_end::ai::Finding) -> String {
    let tag = finding_display_tag(finding);
    finding
        .mark()
        .map(|mark| format!("[{}]", mark.label()))
        .into_iter()
        .chain((!tag.is_empty()).then(|| format!("[{tag}]")))
        .chain(
            finding
                .earlier_review
                .then(|| "[from an earlier review]".to_string()),
        )
        .chain(std::iter::once(finding.title.clone()))
        .collect::<Vec<_>>()
        .join(" ")
}

fn finding_display_tag(finding: &er_service::front_end::ai::Finding) -> String {
    let mut tag = finding.lens_category_tag();
    if finding.providers.len() >= 2 {
        let provider_tag = format!("{} providers", finding.providers.len());
        if tag.is_empty() {
            tag = provider_tag;
        } else {
            tag.push_str(" · ");
            tag.push_str(&provider_tag);
        }
    }
    tag
}

fn push_arbiter_effect(
    lines: &mut Vec<Line<'_>>,
    screen: &Screen,
    findings: &[er_service::front_end::ai::Finding],
) {
    let tab = &screen.tab;
    let ai = screen.data.ai;
    // A filter that hides things without saying so is how people
    // stop trusting it, so the arbiter's rulings are counted here
    // rather than the list just being shorter.
    let effect = ai.arbiter_effect;
    let mut parts = Vec::new();
    if effect.dropped > 0 {
        parts.push(format!("{} dropped", effect.dropped));
    }
    if effect.merged > 0 {
        parts.push(format!("{} merged", effect.merged));
    }
    if effect.regraded > 0 {
        parts.push(format!("{} regraded", effect.regraded));
    }
    if !parts.is_empty() {
        lines.push(Line::from(vec![Span::styled(
            format!(" {} by arbiter", parts.join(", ")),
            Style::default().fg(styles::DIM()),
        )]));
    }
    let not_posted = not_posted_line(ai.repeat_effect);
    if let Some(line) = &not_posted {
        lines.push(Line::from(vec![Span::styled(
            format!(" {line}"),
            Style::default().fg(styles::DIM()),
        )]));
    }
    if !parts.is_empty() || not_posted.is_some() {
        // The claims the arbiter removed, on request. The count is
        // the signal; the rows are what you read when it surprises
        // you, and without them a drop is indistinguishable from a
        // finding that was never raised.
        if tab.layers.show_dropped {
            for finding in findings
                .iter()
                .filter(|f| matches!(f.confidence, Confidence::Dropped))
            {
                let anchor = finding
                    .line_start
                    .map_or_else(|| "file".to_string(), |l| format!("line {l}"));
                lines.push(Line::from(vec![Span::styled(
                    format!("   ⊘ {} · {}", anchor, finding.title),
                    Style::default().fg(styles::DIM()),
                )]));
            }
        }
    }
    // Verdicts that matched nothing mean the arbiter's grades exist
    // but no longer describe this review — worth saying, because the
    // pass did nothing and that reads as a clean result otherwise.
    if effect.unmatched > 0 {
        lines.push(Line::from(vec![Span::styled(
            format!(
                " {} arbiter {} no longer apply — re-run validation",
                effect.unmatched,
                if effect.unmatched == 1 {
                    "verdict"
                } else {
                    "verdicts"
                }
            ),
            Style::default().fg(styles::YELLOW()),
        )]));
    }
}

fn push_review_rounds(
    lines: &mut Vec<Line<'_>>,
    rounds: Option<&er_service::front_end::ai::ReviewRounds>,
) {
    let Some(rounds) = rounds else {
        return;
    };
    if let Some(round) = rounds.last_round() {
        lines.push(Line::from(vec![Span::styled(
            format!(" {}", round_line(round)),
            Style::default().fg(styles::DIM()),
        )]));
    }
    if let Some(step_back) = &rounds.step_back {
        for (index, text) in step_back_block(step_back).into_iter().enumerate() {
            let style = if index == 0 {
                Style::default()
                    .fg(styles::YELLOW())
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(styles::YELLOW())
            };
            lines.push(Line::from(vec![Span::styled(format!(" {text}"), style)]));
        }
    }
}

fn round_line(round: &er_service::front_end::ai::ReviewRound) -> String {
    let mut parts = vec![format!("Round {}", round.n), round.kind.label().to_string()];
    parts.push(if round.passed {
        "passed".to_string()
    } else {
        format!("{} important open", round.blocking_open)
    });
    if round.not_posted > 0 {
        parts.push(format!("{} found and not posted", round.not_posted));
    }
    parts.join(" · ")
}

fn step_back_block(step_back: &er_service::front_end::ai::StepBack) -> Vec<String> {
    let mut block = vec![
        "Step back".to_string(),
        format!(
            "Review stopped after round {}: each of the last rounds left an Important finding open.",
            step_back.after_round
        ),
    ];
    if !step_back.patterns.is_empty() {
        block.push("Patterns that keep coming back:".to_string());
        block.extend(
            step_back
                .patterns
                .iter()
                .map(|pattern| format!("  · {pattern}")),
        );
    }
    block.push("Fix the pattern at its root, or use Review everything again.".to_string());
    block
}

fn not_posted_line(effect: er_service::front_end::ai::RepeatEffect) -> Option<String> {
    let mut parts = Vec::new();
    if effect.not_posted > 0 {
        parts.push(format!("{} found and not posted", effect.not_posted));
    }
    if effect.recurring > 0 {
        parts.push(format!("{} recurring", effect.recurring));
    }
    (!parts.is_empty()).then(|| parts.join(", "))
}

fn push_finding(
    lines: &mut Vec<Line<'_>>,
    screen: &Screen,
    finding: &er_service::front_end::ai::Finding,
    file_stale: bool,
    max_w: usize,
) {
    let tab = &screen.tab;
    let is_focused = tab.focused_finding_id == Some(finding.id.as_str());
    let bg = if is_focused {
        styles::FINDING_FOCUS_BG()
    } else {
        styles::SURFACE()
    };
    let prefix = if is_focused { "▸" } else { " " };

    let sev_style = if finding.resolved {
        // Resolved findings render dimmed + strikethrough regardless of severity.
        Style::default()
            .fg(styles::MUTED())
            .add_modifier(Modifier::CROSSED_OUT)
            .bg(bg)
    } else if file_stale {
        styles::stale_style().bg(bg)
    } else {
        match finding.severity {
            RiskLevel::High => styles::risk_high().bg(bg),
            RiskLevel::Medium => styles::risk_medium().bg(bg),
            RiskLevel::Low => styles::risk_low().bg(bg),
            RiskLevel::Info => Style::default().fg(styles::BLUE()).bg(bg),
        }
    };

    // Confidence badge: a one-glyph tag rendered before the title.
    // Resolved findings always show green ✓, overriding the confidence badge.
    let (conf_glyph, conf_style) = if finding.resolved {
        ("✓ ", Style::default().fg(styles::GREEN()).bg(bg))
    } else {
        match finding.confidence {
            Confidence::Confirmed => ("✓ ", Style::default().fg(styles::GREEN()).bg(bg)),
            Confidence::Tentative => ("? ", Style::default().fg(styles::DIM()).bg(bg)),
            Confidence::Informational => ("i ", Style::default().fg(styles::BLUE()).bg(bg)),
            Confidence::Dropped => (
                "✗ ",
                Style::default()
                    .fg(styles::MUTED())
                    .add_modifier(Modifier::CROSSED_OUT)
                    .bg(bg),
            ),
        }
    };
    let mark_style = finding.mark().map(|mark| {
        let style = if finding.resolved || file_stale {
            sev_style
        } else {
            finding_mark_style(mark, sev_style)
        };
        (format!("[{}]", mark.label()), style)
    });
    let title_lines = word_wrap(&finding_title_text(finding), max_w);
    for (i, wrapped) in title_lines.iter().enumerate() {
        if i == 0 {
            let mut spans = vec![
                Span::styled(
                    format!("{}{} ", prefix, finding.severity.symbol()),
                    sev_style,
                ),
                Span::styled(conf_glyph, conf_style),
            ];
            match mark_style
                .as_ref()
                .and_then(|(mark, style)| Some((wrapped.strip_prefix(mark.as_str())?, mark, style)))
            {
                Some((rest, mark, style)) => {
                    spans.push(Span::styled(mark.clone(), *style));
                    spans.push(Span::styled(rest.to_string(), sev_style));
                }
                None => spans.push(Span::styled(wrapped.clone(), sev_style)),
            }
            lines.push(Line::from(spans));
        } else {
            lines.push(Line::from(vec![Span::styled(
                format!("     {}", wrapped),
                sev_style,
            )]));
        }
    }

    let (hunk_index, line_start) = finding
        .placed()
        .map_or((None, None), |at| (at.hunk_index, at.line_start));
    if hunk_index.is_some() || line_start.is_some() {
        let diff_hunks = screen.data.file(tab.selected_file).map(|f| &f.hunks);
        let hunk_exists = hunk_index.is_none_or(|h| diff_hunks.is_some_and(|hs| h < hs.len()));
        let line_in_diff = line_start.is_none_or(|ls| {
            diff_hunks.is_some_and(|hs| {
                hs.iter()
                    .any(|hunk| hunk.lines.iter().any(|l| l.new_num == Some(ls)))
            })
        });
        let in_diff = hunk_exists && line_in_diff;

        let (loc, loc_style) = match (hunk_index, line_start) {
            (Some(h), Some(l)) if in_diff => (
                format!("   hunk {}, line {}", h + 1, l),
                Style::default().fg(styles::DIM()).bg(bg),
            ),
            (Some(_h), Some(l)) => (
                format!("   line {} (outside diff)", l),
                Style::default().fg(styles::MUTED()).bg(bg),
            ),
            (Some(h), None) if in_diff => (
                format!("   hunk {}", h + 1),
                Style::default().fg(styles::DIM()).bg(bg),
            ),
            (Some(_h), None) => (
                "   outside diff".to_string(),
                Style::default().fg(styles::MUTED()).bg(bg),
            ),
            (None, Some(l)) if in_diff => (
                format!("   line {}", l),
                Style::default().fg(styles::DIM()).bg(bg),
            ),
            (None, Some(l)) => (
                format!("   line {} (outside diff)", l),
                Style::default().fg(styles::MUTED()).bg(bg),
            ),
            (None, None) => unreachable!(),
        };
        let mut spans = vec![Span::styled(loc, loc_style)];
        if finding.place == Place::Unverified {
            spans.push(Span::styled(
                " · may have moved",
                Style::default().fg(styles::STALE()).bg(bg),
            ));
        }
        lines.push(Line::from(spans));
    }

    if finding.resolved && !finding.resolved_note.is_empty() {
        let note_style = Style::default().fg(styles::GREEN()).bg(bg);
        for wrapped in word_wrap(&finding.resolved_note, max_w) {
            lines.push(Line::from(vec![Span::styled(
                format!("   resolved: {}", wrapped),
                note_style,
            )]));
        }
    }

    lines.push(Line::from(""));
}

fn render_ai_summary<'a>(
    lines: &mut Vec<Line<'a>>,
    area: Rect,
    screen: &'a Screen<'a>,
    ai: &'a er_service::front_end::ai::AiState,
) {
    let tab = &screen.tab;
    push_detached_section(lines, area, screen);
    if !ai.has_data() && !screen.data.detached.is_empty() {
        return;
    }
    let ai_stale = ai.is_stale;
    let stale_tag = if ai_stale { " [stale]" } else { "" };

    lines.push(Line::from(vec![Span::styled(
        format!(" AI Review Summary{}", stale_tag),
        Style::default()
            .fg(styles::PURPLE())
            .add_modifier(Modifier::BOLD),
    )]));
    push_review_rounds(lines, ai.rounds.as_ref());
    lines.push(Line::from(""));

    if let Some(ref triage) = ai.triage {
        let triage_stale =
            !er_service::front_end::ai::triage_is_fresh(triage, tab.review_diff_hash);
        let tag = if triage_stale { " [stale]" } else { "" };
        lines.push(Line::from(vec![Span::styled(
            format!(" Triage verdict{tag}"),
            Style::default()
                .fg(styles::CYAN())
                .add_modifier(Modifier::BOLD),
        )]));
        let primary = er_service::front_end::ai::verdict_primary_str(&triage.verdict.primary);
        lines.push(Line::from(vec![Span::styled(
            format!(" Next: {primary} ({})", triage.verdict.confidence),
            Style::default().fg(styles::BRIGHT()),
        )]));
        if !triage.verdict.rationale.is_empty() {
            let max_w = area.width.saturating_sub(4) as usize;
            for wrapped in word_wrap(&triage.verdict.rationale, max_w) {
                lines.push(Line::from(vec![Span::styled(
                    format!(" {wrapped}"),
                    Style::default().fg(styles::TEXT()),
                )]));
            }
        }
        if let Some(line) = people_line(Some(triage), !triage_stale, screen.data.people) {
            lines.push(line);
        }
        if let Some(line) = reach_line(&triage.reach) {
            lines.push(line);
        }
        if !triage.priority_files.is_empty() {
            lines.push(Line::from(""));
            lines.push(Line::from(vec![Span::styled(
                " Priority files:",
                Style::default().fg(styles::BORDER()),
            )]));
            for pf in triage.priority_files.iter().take(5) {
                lines.push(Line::from(vec![Span::styled(
                    format!("  • {}", pf.path),
                    Style::default().fg(styles::TEXT()),
                )]));
            }
        }
        lines.push(Line::from(""));
    }

    if let Some(ref summary) = ai.summary {
        let max_w = area.width.saturating_sub(4) as usize;
        for line in summary.lines() {
            if line.is_empty() {
                lines.push(Line::from(""));
            } else if line.starts_with('#') {
                let text = line.trim_start_matches('#').trim();
                lines.push(Line::from(vec![Span::styled(
                    format!(" {}", text),
                    Style::default()
                        .fg(styles::BRIGHT())
                        .add_modifier(Modifier::BOLD),
                )]));
            } else {
                for wrapped in word_wrap(line, max_w) {
                    lines.push(Line::from(vec![Span::styled(
                        format!(" {}", wrapped),
                        Style::default().fg(styles::TEXT()),
                    )]));
                }
            }
        }
    } else {
        lines.push(Line::from(vec![Span::styled(
            " No .er/summary.md found",
            Style::default().fg(styles::MUTED()),
        )]));
    }

    lines.push(Line::from(""));

    let is_files_focused = tab.review_focus == ReviewFocus::Files;
    let files_header_style = if is_files_focused {
        Style::default()
            .fg(styles::BRIGHT())
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(styles::BORDER())
    };
    lines.push(Line::from(vec![Span::styled(
        " ─── File Risk Overview ───",
        files_header_style,
    )]));
    lines.push(Line::from(""));

    if let Some(ref review) = ai.review {
        let mut file_entries: Vec<_> = review.files.iter().collect();
        file_entries.sort_by(|a, b| {
            let risk_ord = |r: &RiskLevel| match r {
                RiskLevel::High => 0,
                RiskLevel::Medium => 1,
                RiskLevel::Low => 2,
                RiskLevel::Info => 3,
            };
            risk_ord(&a.1.risk)
                .cmp(&risk_ord(&b.1.risk))
                .then_with(|| a.0.cmp(b.0))
        });

        let cursor = tab.review_cursor;
        for (idx, (path, fr)) in file_entries.iter().enumerate() {
            let is_selected = is_files_focused && idx == cursor;
            let per_file_stale = ai.is_file_stale(path);

            let risk_style = if per_file_stale {
                styles::stale_style()
            } else {
                match fr.risk {
                    RiskLevel::High => styles::risk_high(),
                    RiskLevel::Medium => styles::risk_medium(),
                    RiskLevel::Low => styles::risk_low(),
                    RiskLevel::Info => Style::default().fg(styles::BLUE()),
                }
            };

            let bg = if is_selected {
                styles::LINE_CURSOR_BG()
            } else {
                styles::BG()
            };
            let path_style = if is_selected {
                Style::default()
                    .fg(styles::BRIGHT())
                    .bg(bg)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(styles::BRIGHT())
            };

            let risk_label = match fr.risk {
                RiskLevel::High => "HIGH",
                RiskLevel::Medium => "MED",
                RiskLevel::Low => "LOW",
                RiskLevel::Info => "INFO",
            };

            let prefix = if is_selected { "▸" } else { " " };

            let max_path_w = area.width.saturating_sub(5) as usize;
            let display_path = shorten_path(path, max_path_w);
            lines.push(Line::from(vec![
                Span::styled(format!("{prefix} "), Style::default()),
                Span::styled(
                    format!("{risk_label} "),
                    if is_selected {
                        risk_style.bg(bg)
                    } else {
                        risk_style
                    },
                ),
                Span::styled(display_path, path_style),
            ]));
        }

        let total = ai.total_findings();
        if total > 0 {
            lines.push(Line::from(""));
            lines.push(Line::from(vec![Span::styled(
                format!(" {} total findings across all files", total),
                Style::default().fg(styles::MUTED()),
            )]));
        }
    } else {
        lines.push(Line::from(vec![Span::styled(
            " No .er/review.json found",
            Style::default().fg(styles::MUTED()),
        )]));
    }

    lines.push(Line::from(""));

    let is_checklist_focused = tab.review_focus == ReviewFocus::Checklist;
    let checklist_header_style = if is_checklist_focused {
        Style::default()
            .fg(styles::CYAN())
            .add_modifier(Modifier::BOLD | Modifier::UNDERLINED)
    } else {
        Style::default()
            .fg(styles::CYAN())
            .add_modifier(Modifier::BOLD)
    };
    lines.push(Line::from(vec![Span::styled(
        " ─── Review Checklist ───",
        checklist_header_style,
    )]));
    lines.push(Line::from(""));

    if let Some(ref checklist) = ai.checklist {
        let cursor = tab.review_cursor;
        for (idx, item) in checklist.items.iter().enumerate() {
            let is_selected = is_checklist_focused && idx == cursor;
            let bg = if is_selected {
                styles::LINE_CURSOR_BG()
            } else {
                styles::SURFACE()
            };

            let check = if item.checked { "✓" } else { "○" };
            let check_style = if item.checked {
                Style::default().fg(styles::GREEN()).bg(bg)
            } else {
                Style::default().fg(styles::DIM()).bg(bg)
            };

            let prefix = if is_selected { "▸" } else { " " };
            let text_style = if is_selected {
                Style::default()
                    .fg(styles::BRIGHT())
                    .bg(bg)
                    .add_modifier(Modifier::BOLD)
            } else if item.checked {
                Style::default().fg(styles::MUTED())
            } else {
                Style::default().fg(styles::TEXT())
            };

            lines.push(Line::from(vec![
                Span::styled(format!("{}{} ", prefix, check), check_style),
                Span::styled(&item.text, text_style),
            ]));

            let mut meta_parts: Vec<String> = Vec::new();
            if !item.category.is_empty() {
                meta_parts.push(item.category.clone());
            }
            if !item.related_files.is_empty() {
                let files: Vec<&str> = item
                    .related_files
                    .iter()
                    .map(|f| f.rsplit('/').next().unwrap_or(f.as_str()))
                    .collect();
                meta_parts.push(files.join(", "));
            }
            if !meta_parts.is_empty() {
                lines.push(Line::from(vec![Span::styled(
                    format!("   {}", meta_parts.join(" · ")),
                    Style::default().fg(styles::MUTED()).bg(bg),
                )]));
            }

            lines.push(Line::from(""));
        }
    } else {
        lines.push(Line::from(vec![Span::styled(
            " No .er/checklist.json found",
            Style::default().fg(styles::MUTED()),
        )]));
    }
}

pub fn on_file(ai: &AiState, item: &DetachedItem, path: &str) -> bool {
    item.file == path || ai.renamed_from.get(path) == Some(&item.file)
}

pub fn reason_label(reason: DetachReason) -> String {
    match reason {
        DetachReason::FileLeftDiff => "file left the diff".to_string(),
        DetachReason::LineGone => "line gone".to_string(),
        DetachReason::Ambiguous { near: Some(near) } => format!("ambiguous, near line {near}"),
        DetachReason::Ambiguous { near: None } => "ambiguous".to_string(),
        DetachReason::HunkGone => "hunk gone".to_string(),
    }
}

const fn kind_label(kind: AnnotationKind) -> &'static str {
    match kind {
        AnnotationKind::Finding => "finding",
        AnnotationKind::Question => "question",
        AnnotationKind::Note => "note",
        AnnotationKind::Comment => "comment",
    }
}

fn push_detached_section(lines: &mut Vec<Line<'_>>, area: Rect, screen: &Screen) {
    let detached = screen.data.detached;
    if detached.is_empty() {
        return;
    }
    let tab = &screen.tab;
    let focused = tab.review_focus == ReviewFocus::Detached;
    let header_style = if focused {
        Style::default()
            .fg(styles::BRIGHT())
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(styles::LOST_INDICATOR())
    };
    lines.push(Line::from(vec![Span::styled(
        format!(" ─── Could not reattach ({}) ───", detached.len()),
        header_style,
    )]));
    lines.push(Line::from(""));
    let width = area.width.saturating_sub(3) as usize;
    for (idx, item) in detached.iter().enumerate() {
        let selected = focused && idx == tab.review_cursor;
        lines.extend(detached_row(item, selected, true, width));
    }
    lines.push(Line::from(""));
}

fn detached_row(
    item: &DetachedItem,
    selected: bool,
    with_file: bool,
    width: usize,
) -> [Line<'static>; 3] {
    let bg = if selected {
        styles::LINE_CURSOR_BG()
    } else {
        styles::SURFACE()
    };
    let prefix = if selected { "▸" } else { " " };
    let line = item.original_line.map(|line| line.to_string());
    let place = match (with_file, line) {
        (true, Some(line)) => format!(
            "{}:{line}",
            shorten_path(&item.file, width.saturating_sub(24))
        ),
        (true, None) => shorten_path(&item.file, width.saturating_sub(20)),
        (false, Some(line)) => format!("line {line}"),
        (false, None) => "file".to_string(),
    };
    let head = Line::from(vec![
        Span::styled(
            format!("{prefix} {} ", kind_label(item.kind)),
            Style::default()
                .fg(styles::LOST_INDICATOR())
                .bg(bg)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(place, Style::default().fg(styles::BRIGHT()).bg(bg)),
    ]);
    let reason = Line::from(vec![Span::styled(
        format!(
            "   {}",
            clip(&reason_label(item.reason), width.saturating_sub(3))
        ),
        Style::default().fg(styles::DIM()).bg(bg),
    )]);
    let title = Line::from(vec![Span::styled(
        format!("   {}", clip(&item.title, width.saturating_sub(3))),
        Style::default().fg(styles::TEXT()).bg(bg),
    )]);
    [head, reason, title]
}

fn clip(text: &str, width: usize) -> String {
    if text.chars().count() <= width {
        return text.to_string();
    }
    let kept: String = text.chars().take(width.saturating_sub(1)).collect();
    format!("{kept}…")
}

fn render_pr_overview<'a>(lines: &mut Vec<Line<'a>>, area: Rect, screen: &'a Screen<'a>) {
    let ai = screen.data.ai;
    lines.push(Line::from(vec![Span::styled(
        " PR Overview",
        Style::default()
            .fg(styles::PURPLE())
            .add_modifier(Modifier::BOLD),
    )]));
    lines.push(Line::from(""));

    let Some(pr) = screen.data.pr else {
        lines.push(Line::from(vec![Span::styled(
            " No PR data loaded",
            Style::default().fg(styles::DIM()),
        )]));
        lines.push(Line::from(""));
        lines.push(Line::from(vec![Span::styled(
            " Open a branch with an active PR",
            Style::default().fg(styles::MUTED()),
        )]));
        return;
    };

    let state_color = match pr.state.as_str() {
        "OPEN" => styles::GREEN(),
        "CLOSED" => styles::RED_TEXT(),
        "MERGED" => styles::PURPLE(),
        _ => styles::MUTED(),
    };
    lines.push(Line::from(vec![
        Span::styled(
            format!(" #{} ", pr.number),
            Style::default()
                .fg(styles::CYAN())
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            pr.state.to_lowercase(),
            Style::default()
                .fg(state_color)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            format!("  @{}", pr.author),
            Style::default().fg(styles::DIM()),
        ),
    ]));
    let max_w = area.width.saturating_sub(3) as usize;
    if !pr.url.is_empty() {
        // Short display that fits narrow panels: "owner/repo#N"
        let display = er_service::front_end::github::parse_github_pr_url(&pr.url)
            .map(|pr_ref| format!("{}/{}#{}", pr_ref.owner, pr_ref.repo, pr_ref.number))
            .unwrap_or_else(|| pr.url.clone());
        let url_style = Style::default()
            .fg(styles::DIM())
            .add_modifier(Modifier::UNDERLINED);
        let wrapped_url = word_wrap(&display, max_w.saturating_sub(13));
        for (i, wrapped) in wrapped_url.iter().enumerate() {
            if i == 0 {
                lines.push(Line::from(vec![
                    Span::styled(format!(" {}", wrapped), url_style),
                    Span::styled("  (o to open)", Style::default().fg(styles::MUTED())),
                ]));
            } else {
                lines.push(Line::from(vec![Span::styled(
                    format!(" {}", wrapped),
                    url_style,
                )]));
            }
        }
    }
    lines.push(Line::from(""));

    for wrapped in word_wrap(&pr.title, max_w) {
        lines.push(Line::from(vec![Span::styled(
            format!(" {}", wrapped),
            Style::default()
                .fg(styles::BRIGHT())
                .add_modifier(Modifier::BOLD),
        )]));
    }
    lines.push(Line::from(""));

    let branch_text = format!("{} → {}", pr.head_branch, pr.base_branch);
    let wrapped_branch = word_wrap(&branch_text, max_w);
    for wrapped in &wrapped_branch {
        // Re-split on " → " to preserve per-segment styling on the first line
        if let Some((head, base)) = wrapped.split_once(" → ") {
            lines.push(Line::from(vec![
                Span::styled(" ", Style::default()),
                Span::styled(head.to_string(), Style::default().fg(styles::CYAN())),
                Span::styled(" → ", Style::default().fg(styles::DIM())),
                Span::styled(base.to_string(), Style::default().fg(styles::TEXT())),
            ]));
        } else {
            lines.push(Line::from(vec![Span::styled(
                format!(" {}", wrapped),
                Style::default().fg(styles::TEXT()),
            )]));
        }
    }
    lines.push(Line::from(""));

    if !pr.body.is_empty() {
        lines.push(Line::from(vec![Span::styled(
            " ─── Description ───",
            Style::default().fg(styles::BORDER()),
        )]));
        lines.push(Line::from(""));
        for line in pr.body.lines() {
            if line.is_empty() {
                lines.push(Line::from(""));
            } else {
                for wrapped in word_wrap(line, max_w) {
                    lines.push(Line::from(vec![Span::styled(
                        format!(" {}", wrapped),
                        Style::default().fg(styles::TEXT()),
                    )]));
                }
            }
        }
        lines.push(Line::from(""));
    }

    if !pr.checks.is_empty() {
        lines.push(Line::from(vec![Span::styled(
            " ─── CI Checks ───",
            Style::default().fg(styles::BORDER()),
        )]));
        lines.push(Line::from(""));
        for check in &pr.checks {
            let (icon, color) = check_icon(check.conclusion.as_deref());
            let status_text = check
                .conclusion
                .as_deref()
                .unwrap_or(&check.status)
                .to_lowercase();
            let check_name = if check.name.chars().count() > max_w.saturating_sub(12) {
                format!(
                    "{}…",
                    check
                        .name
                        .chars()
                        .take(max_w.saturating_sub(13))
                        .collect::<String>()
                )
            } else {
                check.name.clone()
            };
            lines.push(Line::from(vec![
                Span::styled(format!(" {} ", icon), Style::default().fg(color)),
                Span::styled(check_name, Style::default().fg(styles::TEXT())),
                Span::styled(
                    format!("  {}", status_text),
                    Style::default().fg(styles::MUTED()),
                ),
            ]));
        }
        lines.push(Line::from(""));
    }

    if !pr.reviewers.is_empty() {
        lines.push(Line::from(vec![Span::styled(
            " ─── Reviewers ───",
            Style::default().fg(styles::BORDER()),
        )]));
        lines.push(Line::from(""));
        // Deduplicate: keep latest review state per reviewer
        let mut seen: std::collections::HashMap<
            &str,
            &er_service::front_end::github::ReviewerStatus,
        > = std::collections::HashMap::new();
        for r in &pr.reviewers {
            seen.insert(&r.login, r);
        }
        let mut sorted_reviewers: Vec<&er_service::front_end::github::ReviewerStatus> =
            seen.values().copied().collect();
        sorted_reviewers.sort_by(|a, b| a.login.cmp(&b.login));
        for reviewer in sorted_reviewers {
            let (label, color) = review_state_style(&reviewer.state);
            lines.push(Line::from(vec![
                Span::styled(
                    format!(" @{}  ", reviewer.login),
                    Style::default()
                        .fg(styles::TEXT())
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(label, Style::default().fg(color)),
            ]));
            if let Some(note) = older_approval(reviewer, screen.data.pr_head_oid) {
                for wrapped in word_wrap(&note, max_w.saturating_sub(1)) {
                    lines.push(Line::from(vec![Span::styled(
                        format!("  {wrapped}"),
                        Style::default().fg(styles::YELLOW()),
                    )]));
                }
            }
        }
        lines.push(Line::from(""));
    }

    let general_comments: Vec<_> = ai
        .github_comments
        .as_ref()
        .map(|gc| {
            gc.comments
                .iter()
                .filter(|c| c.file.is_empty() && c.in_reply_to.is_none())
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    if !general_comments.is_empty() {
        lines.push(Line::from(vec![Span::styled(
            " ─── Comments ───",
            Style::default().fg(styles::BORDER()),
        )]));
        lines.push(Line::from(""));
        for c in &general_comments {
            let author_style = if c.source == "local" {
                Style::default().fg(styles::CYAN())
            } else {
                Style::default().fg(styles::DIM())
            };
            lines.push(Line::from(vec![Span::styled(
                format!(" @{}:", c.author),
                author_style,
            )]));
            for wrapped in word_wrap(&c.comment, max_w.saturating_sub(2)) {
                let text_style = if c.stale {
                    Style::default().fg(styles::STALE())
                } else {
                    Style::default().fg(styles::TEXT())
                };
                lines.push(Line::from(vec![Span::styled(
                    format!("   {}", wrapped),
                    text_style,
                )]));
            }
            lines.push(Line::from(""));
        }
    }
}

fn render_agent_log<'a>(lines: &mut Vec<Line<'a>>, area: Rect, screen: &Screen<'a>) {
    use crate::screen::view::AgentLogSource;

    let max_w = area.width.saturating_sub(4) as usize;
    let (agent_log, running_count) = (screen.data.agent_log, screen.data.running_commands.len());

    let mut header_spans = vec![Span::styled(
        "Agent Log",
        Style::default()
            .fg(styles::BRIGHT())
            .add_modifier(Modifier::BOLD),
    )];
    if running_count > 0 {
        header_spans.push(Span::raw(" "));
        header_spans.push(Span::styled(
            format!("{} running", running_count),
            Style::default().fg(styles::CYAN()),
        ));
    }
    lines.push(Line::from(header_spans));
    lines.push(Line::from(""));

    if agent_log.is_empty() {
        lines.push(Line::from(Span::styled(
            "No agent output yet",
            Style::default().fg(styles::MUTED()),
        )));
        lines.push(Line::from(""));
        for wrapped in word_wrap(
            "Run a command from the AI hub (a) to see live output here",
            max_w,
        ) {
            lines.push(Line::from(Span::styled(
                format!(" {}", wrapped),
                Style::default().fg(styles::DIM()),
            )));
        }
        return;
    }

    let first_ts = agent_log.first().map(|e| e.timestamp);

    for entry in agent_log {
        let elapsed = first_ts
            .map(|first| entry.timestamp.duration_since(first))
            .unwrap_or_default();
        let secs = elapsed.as_secs();
        let time_str = if secs < 60 {
            format!("+{}s", secs)
        } else {
            format!("+{}m{}s", secs / 60, secs % 60)
        };

        let time_style = Style::default().fg(styles::MUTED());
        let name_style = match entry.command_name.as_ref() {
            "review" => Style::default().fg(styles::ORANGE()),
            "questions" => Style::default().fg(styles::YELLOW()),
            _ => Style::default().fg(styles::BLUE()),
        };
        let text_style = match entry.source {
            AgentLogSource::Stdout => Style::default().fg(styles::TEXT()),
            AgentLogSource::Stderr => Style::default().fg(styles::DIM()),
            AgentLogSource::Status => Style::default().fg(styles::CYAN()),
        };

        let prefix = format!("[{:>6}] [{}] ", time_str, entry.command_name);
        let prefix_len = prefix.len();
        let text_width = max_w.saturating_sub(prefix_len);

        if text_width == 0 || entry.text.len() <= text_width {
            lines.push(Line::from(vec![
                Span::styled(format!("[{:>6}] ", time_str), time_style),
                Span::styled(format!("[{}] ", entry.command_name), name_style),
                Span::styled(entry.text.clone(), text_style),
            ]));
        } else {
            let wrapped = word_wrap(&entry.text, text_width);
            for (i, segment) in wrapped.iter().enumerate() {
                if i == 0 {
                    lines.push(Line::from(vec![
                        Span::styled(format!("[{:>6}] ", time_str), time_style),
                        Span::styled(format!("[{}] ", entry.command_name), name_style),
                        Span::styled(segment.clone(), text_style),
                    ]));
                } else {
                    lines.push(Line::from(vec![
                        Span::styled(" ".repeat(prefix_len), Style::default()),
                        Span::styled(segment.clone(), text_style),
                    ]));
                }
            }
        }
    }
}

fn people_line(
    triage: Option<&er_service::front_end::ai::TriageReview>,
    fresh: bool,
    facts: er_service::front_end::people_needed::PeopleFacts<'_>,
) -> Option<Line<'static>> {
    use er_service::front_end::people_needed::PeopleNeeded;
    let label = facts.label(triage?, fresh);
    let color = match label.level {
        Some(PeopleNeeded::TwoPeople) => styles::YELLOW(),
        Some(PeopleNeeded::OnePerson) => styles::TEXT(),
        Some(PeopleNeeded::NoPerson) => styles::GREEN(),
        None => styles::DIM(),
    };
    let mut spans = vec![
        Span::styled(" People: ", Style::default().fg(styles::BORDER())),
        Span::styled(
            label.level.map_or("unknown", PeopleNeeded::label),
            Style::default().fg(color),
        ),
    ];
    if let Some(first) = label.reasons.first() {
        let more = match label.reasons.len().saturating_sub(1) {
            0 => String::new(),
            n => format!(" (+{n})"),
        };
        spans.push(Span::styled(
            format!(" · {first}{more}"),
            Style::default().fg(styles::DIM()),
        ));
    }
    Some(Line::from(spans))
}

/// ` Reach: broad · guarded: feature_flag plates.move (src/x.ts:8)`, or
/// nothing for triage from before reach existed. An unevidenced guard claim
/// is left off, same as on the desktop.
fn reach_line(reach: &er_service::front_end::ai::TriageReach) -> Option<Line<'static>> {
    use er_service::front_end::ai::ReachLevel;
    let color = match reach.level {
        ReachLevel::Unknown => return None,
        ReachLevel::Broad => styles::YELLOW(),
        ReachLevel::Contained => styles::TEXT(),
        ReachLevel::Isolated => styles::GREEN(),
    };
    let mut spans = vec![
        Span::styled(" Reach: ", Style::default().fg(styles::BORDER())),
        Span::styled(reach.level.as_str(), Style::default().fg(color)),
    ];
    if let Some(guard) = reach.guard.as_ref().filter(|g| g.is_evidenced()) {
        let name = if guard.name.is_empty() {
            String::new()
        } else {
            format!(" {}", guard.name)
        };
        spans.push(Span::styled(
            format!(" · guarded: {}{name} ({})", guard.kind, guard.evidence),
            Style::default().fg(styles::DIM()),
        ));
    }
    Some(Line::from(spans))
}

#[cfg(test)]
mod tests {
    use super::*;
    use er_service::test_support::er_core;
    use std::collections::HashSet;

    #[test]
    fn the_round_line_and_step_back_show_without_findings_in_the_selected_file() {
        use ratatui::{backend::TestBackend, Terminal};
        let mut scene = crate::service::golden_tests::section_scene();
        let mut ai = scene.content.ai.state.clone();
        ai.review = None;
        ai.rounds = Some(
            serde_json::from_value(serde_json::json!({
                "rounds": [{"n": 3, "kind": "full", "started_at": "t", "blocking_open": 1}],
                "step_back": {"after_round": 3, "patterns": ["unchecked index"]}
            }))
            .unwrap(),
        );
        scene.ai(|state| *state = ai);
        for panel in [PanelContent::FileDetail, PanelContent::AiSummary] {
            scene.state.panel = Some(panel);
            let screen = crate::service::golden_tests::screen_of(&scene);
            let mut terminal = Terminal::new(TestBackend::new(100, 40)).unwrap();
            terminal.draw(|f| render(f, f.area(), &screen)).unwrap();
            let drawn: String = terminal
                .backend()
                .buffer()
                .content
                .chunks(100)
                .map(|row| row.iter().map(|cell| cell.symbol()).collect::<String>() + "\n")
                .collect();
            assert!(
                drawn.contains("Round 3 · full · 1 important open"),
                "{panel:?}: {drawn}"
            );
            assert!(drawn.contains("Step back"), "{panel:?}: {drawn}");
            assert!(drawn.contains("· unchecked index"), "{panel:?}: {drawn}");
        }
    }

    fn drawn_summary(scene: &crate::service::golden_tests::Scene) -> String {
        use ratatui::{backend::TestBackend, Terminal};
        let screen = crate::service::golden_tests::screen_of(scene);
        let mut terminal = Terminal::new(TestBackend::new(100, 40)).unwrap();
        terminal.draw(|f| render(f, f.area(), &screen)).unwrap();
        terminal
            .backend()
            .buffer()
            .content
            .chunks(100)
            .map(|row| row.iter().map(|cell| cell.symbol()).collect::<String>() + "\n")
            .collect()
    }

    #[test]
    fn a_staged_or_unstaged_triage_is_stale_against_that_views_own_diff() {
        use er_core::tab_identity::DiffMode;
        for mode in [DiffMode::Staged, DiffMode::Unstaged] {
            let mut scene = crate::service::golden_tests::section_scene();
            scene.content.tab.mode = mode;
            scene.content.context.diff_hash = "view-hash".to_string();
            scene.content.context.branch_diff_hash = "branch-hash".to_string();
            let triage = serde_json::from_value(serde_json::json!({
                "version": 1, "diff_hash": "view-hash",
                "verdict": {"primary": "general", "confidence": "high"},
            }))
            .unwrap();
            scene.ai(|state| state.triage = Some(triage));
            scene.state.panel = Some(PanelContent::AiSummary);

            let fresh = drawn_summary(&scene);
            assert!(fresh.contains("Triage verdict"), "{mode:?}: {fresh}");
            assert!(
                !fresh.contains("Triage verdict [stale]"),
                "{mode:?} fresh: {fresh}"
            );

            scene.content.context.diff_hash = "edited-view-hash".to_string();
            let edited = drawn_summary(&scene);
            assert!(
                edited.contains("Triage verdict [stale]"),
                "{mode:?} edited: {edited}"
            );
        }
    }

    #[test]
    fn a_branch_triage_is_judged_against_the_branch_diff_not_the_view_diff() {
        use er_core::tab_identity::DiffMode;
        let mut scene = crate::service::golden_tests::section_scene();
        scene.content.tab.mode = DiffMode::Branch;
        scene.content.context.diff_hash = "view-hash".to_string();
        scene.content.context.branch_diff_hash = "branch-hash".to_string();
        let triage = serde_json::from_value(serde_json::json!({
            "version": 1, "diff_hash": "branch-hash",
            "verdict": {"primary": "general", "confidence": "high"},
        }))
        .unwrap();
        scene.ai(|state| state.triage = Some(triage));
        scene.state.panel = Some(PanelContent::AiSummary);

        let fresh = drawn_summary(&scene);
        assert!(fresh.contains("Triage verdict"), "{fresh}");
        assert!(!fresh.contains("Triage verdict [stale]"), "fresh: {fresh}");

        scene.content.context.branch_diff_hash = "edited-branch-hash".to_string();
        let edited = drawn_summary(&scene);
        assert!(
            edited.contains("Triage verdict [stale]"),
            "edited: {edited}"
        );
    }

    #[test]
    fn round_line_shows_kind_and_not_posted() {
        use er_service::front_end::ai::ReviewRound;
        let mut round: ReviewRound = serde_json::from_value(serde_json::json!({
            "n": 2, "kind": "full_by_hand", "blocking_open": 1, "not_posted": 3
        }))
        .unwrap();
        assert_eq!(
            round_line(&round),
            "Round 2 · full, by hand · 1 important open · 3 found and not posted"
        );
        round.passed = true;
        round.not_posted = 0;
        round.n = 3;
        assert_eq!(round_line(&round), "Round 3 · full, by hand · passed");
    }

    #[test]
    fn step_back_block_lists_patterns() {
        let block = step_back_block(&er_service::front_end::ai::StepBack {
            created_at: "2026-12-04T00:00:00Z".to_string(),
            after_round: 3,
            patterns: vec!["unchecked index".to_string(), "leaked handle".to_string()],
        });
        assert_eq!(block[0], "Step back");
        assert!(block[1].contains("after round 3"));
        assert!(block.contains(&"  · unchecked index".to_string()));
        assert!(block.contains(&"  · leaked handle".to_string()));
        assert!(block
            .last()
            .is_some_and(|line| line.contains("Review everything again")));
    }

    #[test]
    fn not_posted_line_counts_hidden_and_recurring_findings() {
        let line = |not_posted, recurring| {
            not_posted_line(er_service::front_end::ai::RepeatEffect {
                not_posted,
                recurring,
            })
        };
        assert_eq!(line(0, 0), None);
        assert_eq!(line(3, 0).as_deref(), Some("3 found and not posted"));
        assert_eq!(
            line(2, 1).as_deref(),
            Some("2 found and not posted, 1 recurring")
        );
        assert_eq!(line(0, 1).as_deref(), Some("1 recurring"));
    }

    fn finding(
        id: &str,
        lens: &str,
        title: &str,
        line: usize,
        raised_by: &[&str],
        providers: &[&str],
        confidence: &str,
    ) -> er_core::review::Finding {
        serde_json::from_value(serde_json::json!({
            "id": id,
            "severity": "high",
            "lens": lens,
            "category": "correctness",
            "title": title,
            "line_start": line,
            "raised_by": raised_by,
            "providers": providers,
            "confidence": confidence,
        }))
        .unwrap()
    }

    /// The rows the File panel draws for a file, top to bottom, are the list
    /// the panel's j/k steps through: the Gate, the order, the collapsed
    /// duplicate and the security group come from one place.
    #[test]
    fn the_drawn_finding_rows_are_the_step_list() {
        use ratatui::{backend::TestBackend, Terminal};
        let mut scene = crate::service::golden_tests::section_scene();
        let row = |id: &str, lens: &str, title: &str, line: usize, confidence: &str| {
            let raised_by = if lens == "security" || title == "Shared claim" {
                vec!["general", "security"]
            } else {
                vec!["general"]
            };
            serde_json::json!({
                "id": id, "severity": "high", "lens": lens, "category": "correctness",
                "title": title, "hunk_index": 0, "line_start": line,
                "raised_by": raised_by, "confidence": confidence,
                "resolved": id == "done-row"
            })
        };
        // The ordinary row sorts first, and the security group draws first.
        let findings = [
            row("general-row", "general", "Shared claim", 2, "confirmed"),
            row("security-row", "security", "Shared claim", 2, "confirmed"),
            row("ordinary-row", "general", "Other claim", 1, "confirmed"),
            row("plain-row", "general", "Plain claim", 3, "informational"),
            row("done-row", "general", "Closed claim", 4, "confirmed"),
            row("dropped-row", "security", "Dropped claim", 5, "dropped"),
        ];
        let mut ai = scene.content.ai.state.clone();
        ai.review = Some(
            serde_json::from_value(serde_json::json!({
                "version": 1, "diff_hash": "hash",
                "files": {"src/auth.rs": {"risk": "high", "findings": findings}}
            }))
            .unwrap(),
        );
        ai.arbiter_graded_keys = HashSet::from([er_core::identity::finding_key(
            "src/auth.rs",
            Some(2),
            None,
            "Shared claim",
        )]);
        scene.ai(|state| *state = ai);
        scene.state.layers.min_trust = Confidence::Tentative;
        scene.state.panel = Some(PanelContent::FileDetail);
        let screen = crate::service::golden_tests::screen_of(&scene);
        let mut terminal = Terminal::new(TestBackend::new(80, 40)).unwrap();
        terminal.draw(|f| render(f, f.area(), &screen)).unwrap();
        let titles = [
            "Shared claim",
            "Other claim",
            "Plain claim",
            "Closed claim",
            "Dropped claim",
        ];
        let drawn: Vec<&str> = terminal
            .backend()
            .buffer()
            .content
            .chunks(80)
            .map(|row| row.iter().map(|cell| cell.symbol()).collect::<String>())
            .filter_map(|row| titles.into_iter().find(|title| row.contains(title)))
            .collect();
        let ai = &scene.content.ai.state;
        let steps: Vec<&str> = drawn_file_findings(ai, &scene.state.layers, "src/auth.rs")
            .iter()
            .map(|finding| finding.title.as_str())
            .collect();
        assert_eq!(drawn, steps);
        assert_eq!(steps, ["Shared claim", "Other claim"]);
    }

    #[test]
    fn drawn_file_findings_draws_pre_existing_last() {
        use ratatui::{backend::TestBackend, Terminal};
        let mut scene = crate::service::golden_tests::section_scene();
        let row = |id: &str, title: &str, line: usize, security: bool, pre_existing: bool| {
            let raised_by = if security {
                vec!["security"]
            } else {
                vec!["general"]
            };
            serde_json::json!({
                "id": id, "severity": "high", "lens": raised_by[0], "category": "correctness",
                "title": title, "hunk_index": 0, "line_start": line,
                "raised_by": raised_by, "confidence": "confirmed",
                "pre_existing": pre_existing
            })
        };
        let findings = [
            row("old-row", "Old claim", 1, false, true),
            row("own-row", "Own claim", 2, false, false),
            row("old-security-row", "Old security claim", 3, true, true),
        ];
        let mut ai = scene.content.ai.state.clone();
        ai.review = Some(
            serde_json::from_value(serde_json::json!({
                "version": 1, "diff_hash": "hash",
                "files": {"src/auth.rs": {"risk": "high", "findings": findings}}
            }))
            .unwrap(),
        );
        scene.ai(|state| *state = ai);
        scene.state.panel = Some(PanelContent::FileDetail);
        let screen = crate::service::golden_tests::screen_of(&scene);
        let mut terminal = Terminal::new(TestBackend::new(80, 40)).unwrap();
        terminal.draw(|f| render(f, f.area(), &screen)).unwrap();
        let rows: Vec<String> = terminal
            .backend()
            .buffer()
            .content
            .chunks(80)
            .map(|row| row.iter().map(|cell| cell.symbol()).collect::<String>())
            .collect();
        let titles = ["Old security claim", "Own claim", "Old claim"];
        let drawn: Vec<&str> = rows
            .iter()
            .filter_map(|row| titles.into_iter().find(|title| row.contains(title)))
            .collect();
        let ai = &scene.content.ai.state;
        let steps: Vec<&str> = drawn_file_findings(ai, &scene.state.layers, "src/auth.rs")
            .iter()
            .map(|finding| finding.title.as_str())
            .collect();
        assert_eq!(drawn, steps);
        assert_eq!(steps, titles);
        let text = rows.join("\n");
        assert!(text.contains("Findings (3) · 2 pre-existing"), "{text}");
        assert!(text.contains(" Pre-existing (1)"), "{text}");
        let marked = rows
            .iter()
            .filter(|row| row.contains("[Pre-existing]"))
            .count();
        assert_eq!(marked, 2, "the security row keeps its marker:\n{text}");
    }

    fn titled(value: serde_json::Value) -> er_service::front_end::ai::Finding {
        let mut row = serde_json::json!({"id": "f", "severity": "high", "title": "Null deref"});
        row.as_object_mut()
            .unwrap()
            .extend(value.as_object().unwrap().clone());
        serde_json::from_value(row).unwrap()
    }

    #[test]
    fn finding_title_text_starts_with_the_mark() {
        let important = titled(serde_json::json!({"lens": "security", "category": "correctness"}));
        assert_eq!(
            finding_title_text(&important),
            "[Important] [security · correctness] Null deref"
        );
        let old = titled(serde_json::json!({"lens": "security", "pre_existing": true}));
        assert_eq!(
            finding_title_text(&old),
            "[Pre-existing] [security] Null deref"
        );
    }

    #[test]
    fn finding_title_text_without_lens_tag() {
        let nit = titled(serde_json::json!({"lens": "general", "severity": "info"}));
        assert_eq!(finding_title_text(&nit), "[Nit] Null deref");
        let insight = titled(serde_json::json!({"lens": "professor", "category": "professor"}));
        assert_eq!(finding_title_text(&insight), "[professor] Null deref");
    }

    #[test]
    fn findings_header_counts_pre_existing_apart() {
        assert_eq!(
            findings_header(3, 2, 1, 0),
            " Findings (3) · 2 pre-existing · 1 below gate"
        );
    }

    #[test]
    fn findings_header_unchanged_without_pre_existing() {
        assert_eq!(
            findings_header(3, 0, 1, 2),
            " Findings (3) · 1 below gate · 2 resolved"
        );
    }

    fn reach_text(reach: &er_core::triage::TriageReach) -> Option<String> {
        reach_line(reach).map(|l| l.spans.iter().map(|s| s.content.as_ref()).collect())
    }

    fn people_text(triage: Option<&er_core::triage::TriageReview>) -> Option<String> {
        people_line(triage, true, Default::default())
            .map(|l| l.spans.iter().map(|s| s.content.as_ref()).collect())
    }

    #[test]
    fn people_line_hidden_without_triage() {
        assert!(people_text(None).is_none());
    }

    #[test]
    fn people_line_names_the_first_reason() {
        let triage: er_core::triage::TriageReview = serde_json::from_value(serde_json::json!({
            "version": 1,
            "diff_hash": "h",
            "diff_stats": {"approx_risk": "low"},
            "reach": {"level": "isolated"},
        }))
        .unwrap();
        assert_eq!(
            people_text(Some(&triage)).unwrap(),
            " People: 1 person · low risk, isolated reach (+1)"
        );
        let info: er_core::triage::TriageReview = serde_json::from_value(serde_json::json!({
            "version": 1,
            "diff_hash": "h",
            "diff_stats": {"approx_risk": "info"},
        }))
        .unwrap();
        assert_eq!(
            people_text(Some(&info)).unwrap(),
            " People: unknown · triage gave no risk"
        );
    }

    #[test]
    fn reach_line_hidden_for_triage_without_reach() {
        assert!(reach_text(&er_core::triage::TriageReach::default()).is_none());
    }

    #[test]
    fn security_group_projects_after_the_confidence_filter_and_uses_all_raisers() {
        let general = finding(
            "general-row",
            "general",
            "Shared claim",
            42,
            &["general", "security"],
            &["provider-a", "provider-b"],
            "confirmed",
        );
        let security = finding(
            "security-row",
            "security",
            "Shared claim",
            42,
            &["general", "security"],
            &["provider-a", "provider-b"],
            "confirmed",
        );
        let ordinary = finding(
            "ordinary-row",
            "general",
            "Other claim",
            50,
            &["general"],
            &[],
            "confirmed",
        );
        let hidden = finding(
            "hidden-row",
            "security",
            "Dropped claim",
            51,
            &["security"],
            &[],
            "dropped",
        );
        let layers = er_core::review::InlineLayers::default();
        let graded = HashSet::from([er_core::identity::finding_key(
            "src/lib.rs",
            Some(42),
            None,
            "Shared claim",
        )]);
        let filtered: Vec<&er_core::review::Finding> = [&general, &security, &ordinary, &hidden]
            .into_iter()
            .filter(|finding| finding.passes(&layers))
            .collect();
        let visible = project_file_findings("src/lib.rs", filtered, &graded);
        let (security_rows, ordinary_rows) = security_first(&visible);

        assert_eq!(
            visible.len(),
            2,
            "the graded duplicate collapses after filtering"
        );
        assert_eq!(security_rows.len(), 1);
        assert_eq!(ordinary_rows.len(), 1);
        assert_eq!(security_rows[0].id, "general-row");
        assert!(security_rows[0].is_security_stage());
        let tag = finding_display_tag(security_rows[0]);
        assert!(tag.contains("security"), "all raisers appear in {tag:?}");
        assert!(
            tag.contains("2 providers"),
            "provider count appears in {tag:?}"
        );
        assert!(!visible.iter().any(|finding| finding.id == "hidden-row"));
    }

    #[test]
    fn reach_line_shows_only_evidenced_guards() {
        let mut reach = er_core::triage::TriageReach {
            level: er_core::triage::ReachLevel::Isolated,
            guard: Some(er_core::triage::TriageGuard {
                kind: "feature_flag".into(),
                name: "plates.move".into(),
                evidence: "src/plates/routes.ts:8".into(),
            }),
            ..Default::default()
        };
        assert_eq!(
            reach_text(&reach).unwrap(),
            " Reach: isolated · guarded: feature_flag plates.move (src/plates/routes.ts:8)"
        );
        reach.guard.as_mut().unwrap().evidence.clear();
        assert_eq!(reach_text(&reach).unwrap(), " Reach: isolated");
    }

    #[test]
    fn check_icon_success() {
        let (icon, color) = check_icon(Some("success"));
        assert_eq!(icon, "✓");
        assert_eq!(color, styles::GREEN());
    }

    #[test]
    fn check_icon_failure() {
        let (icon, color) = check_icon(Some("failure"));
        assert_eq!(icon, "✗");
        assert_eq!(color, styles::RED_TEXT());
    }

    #[test]
    fn check_icon_cancelled() {
        let (icon, _) = check_icon(Some("cancelled"));
        assert_eq!(icon, "✗");
    }

    #[test]
    fn check_icon_timed_out() {
        let (icon, _) = check_icon(Some("timed_out"));
        assert_eq!(icon, "✗");
    }

    #[test]
    fn check_icon_skipped() {
        let (icon, color) = check_icon(Some("skipped"));
        assert_eq!(icon, "–");
        assert_eq!(color, styles::MUTED());
    }

    #[test]
    fn check_icon_unknown() {
        let (icon, color) = check_icon(Some("unknown"));
        assert_eq!(icon, "○");
        assert_eq!(color, styles::DIM());
    }

    #[test]
    fn check_icon_none() {
        let (icon, color) = check_icon(None);
        assert_eq!(icon, "○");
        assert_eq!(color, styles::DIM());
    }

    #[test]
    fn review_state_style_approved() {
        let (label, color) = review_state_style("APPROVED");
        assert_eq!(label, "✓ approved");
        assert_eq!(color, styles::GREEN());
    }

    #[test]
    fn review_state_style_changes_requested() {
        let (label, color) = review_state_style("CHANGES_REQUESTED");
        assert_eq!(label, "✗ changes requested");
        assert_eq!(color, styles::RED_TEXT());
    }

    #[test]
    fn review_state_style_commented() {
        let (label, color) = review_state_style("COMMENTED");
        assert_eq!(label, "◆ commented");
        assert_eq!(color, styles::CYAN());
    }

    #[test]
    fn review_state_style_unknown_falls_to_default() {
        let (label, color) = review_state_style("UNKNOWN");
        assert_eq!(label, "○ pending");
        assert_eq!(color, styles::DIM());
    }

    #[test]
    fn review_state_style_dismissed_exact() {
        let (label, color) = review_state_style("DISMISSED");
        assert_eq!(label, "– dismissed");
        assert_eq!(color, styles::MUTED());
    }

    #[test]
    fn review_state_style_pending_unknown() {
        let (label, color) = review_state_style("PENDING");
        assert_eq!(label, "○ pending");
        assert_eq!(color, styles::DIM());
    }
}
