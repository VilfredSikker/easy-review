use er_protocol::{RepoSetup, RepoSetupPlan, RepoSetupStatus, RepoSetupSummary};
use ratatui::{
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Clear, Paragraph, Wrap},
    Frame,
};

use super::styles;
use super::utils::centered_rect;
use crate::screen::setup::{agent_calls, reads, SetupPane};

pub fn render(
    f: &mut Frame,
    area: Rect,
    setup: &RepoSetup,
    pane: SetupPane,
    progress: &[String],
    scroll: usize,
    auto: bool,
) {
    let mut lines = body(setup, pane, progress);
    let width = 78u16.min(area.width.saturating_sub(4));
    let room = area.height.saturating_sub(4).max(6);
    let wanted = u16::try_from(lines.len() + 4).unwrap_or(u16::MAX);
    let height = wanted.min(room);
    let popup = centered_rect(width, height, area);
    f.render_widget(Clear, popup);
    let visible = usize::from(height.saturating_sub(4));
    let top = scroll.min(lines.len().saturating_sub(visible));
    lines = lines.split_off(top);
    lines.truncate(visible);
    lines.push(Line::from(""));
    lines.push(hints(setup, pane, auto));
    let title = match pane {
        SetupPane::Summary => " REPO SETUP · RESULT ",
        _ if setup.status == RepoSetupStatus::Stale => " REPO SETUP · FILES CHANGED ",
        _ => " REPO SETUP ",
    };
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(styles::PURPLE()))
        .title(Span::styled(
            title,
            Style::default()
                .fg(styles::PURPLE())
                .add_modifier(Modifier::BOLD),
        ))
        .style(Style::default().bg(styles::PANEL()));
    f.render_widget(
        Paragraph::new(lines)
            .block(block)
            .wrap(Wrap { trim: false }),
        popup,
    );
}

fn text(value: impl Into<String>) -> Span<'static> {
    Span::styled(value.into(), Style::default().fg(styles::TEXT()))
}

fn dim(value: impl Into<String>) -> Span<'static> {
    Span::styled(value.into(), Style::default().fg(styles::DIM()))
}

fn muted(value: impl Into<String>) -> Span<'static> {
    Span::styled(value.into(), Style::default().fg(styles::MUTED()))
}

fn heading(label: &str, note: String) -> Line<'static> {
    Line::from(vec![
        Span::styled(
            format!(" {label} "),
            Style::default()
                .fg(styles::BRIGHT())
                .add_modifier(Modifier::BOLD),
        ),
        muted(note),
    ])
}

fn body(setup: &RepoSetup, pane: SetupPane, progress: &[String]) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    if let Some(plan) = &setup.plan {
        lines.push(Line::from(vec![text(format!(" {}", plan.repo))]));
    }
    match (pane, &setup.plan, &setup.summary) {
        (SetupPane::Offer, Some(plan), _) => offer(&mut lines, plan),
        (SetupPane::Progress, _, _) => {
            lines.push(Line::from(vec![
                Span::styled(" ● ", Style::default().fg(styles::BLUE())),
                text("Running as a setup task; Esc hides this and it keeps going."),
            ]));
            if progress.is_empty() {
                lines.push(Line::from(muted("   Waiting for an agent slot…")));
            }
            let last = progress.len().saturating_sub(1);
            for (at, line) in progress.iter().enumerate() {
                let span = if at == last {
                    text(format!("   {line}"))
                } else {
                    dim(format!("   {line}"))
                };
                lines.push(Line::from(span));
            }
        }
        (SetupPane::Summary, _, Some(summary)) => result(&mut lines, summary),
        (SetupPane::Failed, _, _) => {
            lines.push(Line::from(Span::styled(
                format!(
                    " {}",
                    setup.reason.as_deref().unwrap_or("Repo setup failed.")
                ),
                Style::default().fg(styles::RED_TEXT()),
            )));
            lines.push(Line::from(muted(
                " The profile, risk rules and memory keep what they had before the run.",
            )));
        }
        _ => {
            lines.push(Line::from(muted(format!(
                " {}",
                crate::screen::setup::waiting(setup)
            ))));
            if let Some(detail) = setup.detail.as_deref().filter(|detail| !detail.is_empty()) {
                lines.push(Line::from(dim(format!(" {detail}"))));
            }
        }
    }
    lines
}

fn offer(lines: &mut Vec<Line<'static>>, plan: &RepoSetupPlan) {
    lines.push(Line::from(vec![text(format!(
        " Reads {} and writes the repo profile,",
        reads(plan)
    ))]));
    lines.push(Line::from(text(" risk rules and setup memory entries.")));
    lines.push(Line::from(vec![
        Span::styled(
            format!(" {} ", agent_calls(plan)),
            Style::default()
                .fg(styles::YELLOW())
                .add_modifier(Modifier::BOLD),
        ),
        muted("· nothing runs until you start it"),
    ]));
    let changed = [
        ("+", &plan.added, styles::ADD_TEXT()),
        ("~", &plan.changed, styles::YELLOW()),
        ("-", &plan.removed, styles::DEL_TEXT()),
    ];
    if changed.iter().any(|(_, paths, _)| !paths.is_empty()) {
        for (mark, paths, color) in changed {
            for path in paths {
                lines.push(Line::from(vec![
                    Span::styled(format!("   {mark} "), Style::default().fg(color)),
                    text(path.clone()),
                ]));
            }
        }
    } else {
        for path in &plan.instruction_files {
            lines.push(Line::from(dim(format!("   {path}"))));
        }
    }
    if !plan.left_out.is_empty() {
        lines.push(Line::from(Span::styled(
            format!(" Past the size cap, not read: {}", plan.left_out.join(", ")),
            Style::default().fg(styles::YELLOW()),
        )));
    }
}

fn result(lines: &mut Vec<Line<'static>>, summary: &RepoSetupSummary) {
    let profile = [
        ("Languages", summary.languages.join(", ")),
        ("Frameworks", summary.frameworks.join(", ")),
        ("Build", summary.build_commands.join(" · ")),
        ("Test", summary.test_commands.join(" · ")),
    ];
    for (label, value) in profile {
        if !value.is_empty() {
            lines.push(Line::from(vec![
                muted(format!(" {label:<11}")),
                text(value),
            ]));
        }
    }
    lines.push(heading(
        "Memory",
        format!(
            "{} from {} files · read-only",
            summary.memory.len(),
            summary.instruction_files.len()
        ),
    ));
    if summary.memory.is_empty() {
        lines.push(Line::from(muted("   No memory entries.")));
    }
    for entry in &summary.memory {
        let style = if entry.enabled {
            Style::default().fg(styles::TEXT())
        } else {
            Style::default()
                .fg(styles::MUTED())
                .add_modifier(Modifier::CROSSED_OUT)
        };
        lines.push(Line::from(vec![
            Span::styled(format!("   {}", entry.text), style),
            muted(format!("  {}", entry.file)),
        ]));
    }
    let default = summary
        .risk_default
        .as_deref()
        .map(|tier| format!(" · default {tier}"))
        .unwrap_or_default();
    lines.push(heading(
        "Risk rules",
        format!(
            "{} for {}{default} · read-only",
            summary.risk_rules.len(),
            summary.rules_key
        ),
    ));
    if summary.risk_rules.is_empty() {
        lines.push(Line::from(muted("   No risk rules.")));
    }
    for rule in &summary.risk_rules {
        let tier = match rule.tier.as_str() {
            "high" => styles::risk_high(),
            "med" => styles::risk_medium(),
            "low" => styles::risk_low(),
            _ => Style::default().fg(styles::PURPLE()),
        };
        lines.push(Line::from(vec![
            Span::styled(format!("   {:<5}", rule.tier), tier),
            text(rule.pattern.clone()),
            muted(
                rule.label
                    .as_deref()
                    .map(|label| format!("  {label}"))
                    .unwrap_or_default(),
            ),
        ]));
    }
}

fn hints(setup: &RepoSetup, pane: SetupPane, auto: bool) -> Line<'static> {
    let key = |k: &str| Span::styled(format!(" {k} "), styles::key_hint_style());
    let mut spans = Vec::new();
    let startable = crate::screen::setup::startable(setup);
    match pane {
        SetupPane::Summary => {
            spans.extend([key("Enter"), dim("accept")]);
            if startable && setup.plan.as_ref().is_some_and(|plan| !plan.unchanged) {
                spans.extend([key("r"), dim("run again")]);
            }
            spans.extend([key("Esc"), dim("close")]);
        }
        SetupPane::Progress => spans.extend([key("Esc"), dim("hide")]),
        SetupPane::Offer | SetupPane::Failed => {
            if startable {
                let verb = if pane == SetupPane::Failed {
                    "run again"
                } else {
                    "run setup"
                };
                let start = if auto && pane == SetupPane::Offer {
                    crate::screen::setup::START_KEY.to_string()
                } else {
                    "Enter".to_string()
                };
                spans.extend([key(&start), dim(verb)]);
            }
            spans.extend([
                key("Esc"),
                dim(if setup.offer { "not now" } else { "close" }),
            ]);
        }
        SetupPane::Waiting => spans.extend([key("Esc"), dim("close")]),
    }
    Line::from(spans)
}
