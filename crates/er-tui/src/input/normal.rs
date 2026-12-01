use anyhow::Result;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use er_engine::ai::{PanelContent, ReviewFocus};
use er_engine::app::{App, ConfirmAction, DiffMode, InputMode, SplitSide};
use er_engine::watch::{FileWatcher, WatchEvent};
use std::path::Path;
use std::sync::mpsc;

use super::sync_github_comments;

pub fn handle_normal_input(
    app: &mut App,
    key: KeyEvent,
    watch_tx: &mpsc::Sender<WatchEvent>,
    watcher: &mut Option<FileWatcher>,
) -> Result<()> {
    match key.code {
        KeyCode::Char('q') if key.modifiers.contains(KeyModifiers::CONTROL) => {
            app.should_quit = true;
            return Ok(());
        }

        KeyCode::Char('q') => {
            app.start_comment(er_engine::ai::CommentType::Question);
            return Ok(());
        }

        KeyCode::Char(c @ '1'..='9') => {
            let idx = (c as usize) - ('1' as usize);
            let visible = app.tab().visible_modes(&app.config);
            if let Some(&mode) = visible.get(idx) {
                if mode == DiffMode::PrDiff {
                    if app.tab().mode != DiffMode::PrDiff {
                        if let Err(e) = app.tab_mut().enter_pr_diff() {
                            app.notify(&format!("PR diff unavailable: {}", e));
                        }
                    }
                } else {
                    app.tab_mut().set_mode(mode);
                }
            }
            return Ok(());
        }
        KeyCode::Char('m') => {
            let tab = app.tab_mut();
            tab.sort_by_mtime = !tab.sort_by_mtime;
            let _ = tab.refresh_diff();
            let label = if app.tab().sort_by_mtime {
                "Sort: recent first"
            } else {
                "Sort: default"
            };
            app.notify(label);
            return Ok(());
        }

        KeyCode::Char('R') => {
            app.tab_mut().refresh_diff()?;
            app.notify("Refreshed");
            return Ok(());
        }

        KeyCode::Char('w') => {
            if app.tab().is_remote() {
                app.notify("Watch not available in remote mode");
                return Ok(());
            }
            if app.watching {
                *watcher = None;
                app.watching = false;
                app.notify("Watch stopped");
            } else {
                let root_str = app.tab().repo_root.clone();
                let root = Path::new(&root_str);
                match FileWatcher::new(root, 500, watch_tx.clone()) {
                    Ok(w) => {
                        *watcher = Some(w);
                        app.watching = true;
                        app.notify("Watching for changes...");
                    }
                    Err(e) => {
                        app.notify(&format!("Watch error: {}", e));
                    }
                }
            }
            return Ok(());
        }

        KeyCode::Char('e') => {
            if let Some(id) = app.tab().focused_comment_id.clone() {
                if let Some(comment) = app.tab().ai.find_comment(&id) {
                    if comment.author() == "You" && comment.in_reply_to().is_none() {
                        app.start_edit_comment(&id);
                        return Ok(());
                    }
                }
            }
            if app.tab().is_remote() {
                app.notify("Editor not available in remote mode");
            } else {
                app.tab().open_in_editor()?;
            }
            return Ok(());
        }

        KeyCode::Char('J') => {
            app.prev_hint();
            return Ok(());
        }
        KeyCode::Char('K') => {
            app.next_hint();
            return Ok(());
        }
        KeyCode::Char('k') if key.modifiers.contains(KeyModifiers::CONTROL) => {
            app.next_finding();
            return Ok(());
        }
        KeyCode::Char('j') if key.modifiers.contains(KeyModifiers::CONTROL) => {
            app.prev_finding();
            return Ok(());
        }
        KeyCode::Char('x')
            if key.modifiers == KeyModifiers::NONE && app.tab().mode == DiffMode::Hidden =>
        {
            if let Some(idx) = app.tab().selected_watched {
                if let Some(wf) = app.tab().watched_files.get(idx) {
                    let path = wf.path.clone();
                    app.input_mode = InputMode::Confirm(ConfirmAction::DeleteWatchedFile { path });
                }
            }
            return Ok(());
        }
        KeyCode::Char('x')
            if key.modifiers == KeyModifiers::NONE && app.tab().focused_comment_id.is_some() =>
        {
            if let Some(ref id) = app.tab().focused_comment_id.clone() {
                if let Some(comment) = app.tab().ai.find_comment(id) {
                    if comment.can_delete() {
                        app.input_mode = InputMode::Confirm(ConfirmAction::DeleteComment {
                            comment_id: id.clone(),
                        });
                    }
                }
            }
            return Ok(());
        }
        KeyCode::Char('r') => {
            if let Some(id) = app.tab().focused_comment_id.clone() {
                if let Some(comment) = app.tab().ai.find_comment(&id) {
                    if comment.can_reply() {
                        app.start_reply_comment(&id);
                    }
                }
            } else if let Some(id) = app.tab().focused_finding_id.clone() {
                app.start_reply_finding(&id);
            }
            return Ok(());
        }
        KeyCode::Char('z') if key.modifiers == KeyModifiers::NONE => {
            if app.tab().is_remote() {
                return Ok(());
            }
            let count = app.tab().ai.local_draft_count();
            app.input_mode = InputMode::Confirm(ConfirmAction::CleanupQuestions { count });
            return Ok(());
        }
        KeyCode::Char('Z') => {
            if app.tab().is_remote() {
                return Ok(());
            }
            let count = app.tab().ai.review.as_ref().map_or(0, |r| r.files.len());
            app.input_mode = InputMode::Confirm(ConfirmAction::CleanupReviews { count });
            return Ok(());
        }
        KeyCode::Char('x') => {
            app.close_tab();
            return Ok(());
        }
        KeyCode::Char(']') => {
            app.next_tab();
            return Ok(());
        }
        KeyCode::Char('[') => {
            app.prev_tab();
            return Ok(());
        }

        KeyCode::Char('o') => {
            app.open_open_hub();
            return Ok(());
        }

        KeyCode::Char('W') => {
            let tab = app.tab_mut();
            if tab.watched_config.paths.is_empty() {
                app.notify("No watched paths configured — add them in the config hub (,)");
            } else {
                tab.show_watched = !tab.show_watched;
                if tab.show_watched {
                    tab.refresh_watched_files();
                    app.notify("Watched files shown");
                } else {
                    tab.watched_files.clear();
                    tab.selected_watched = None;
                    app.notify("Watched files hidden");
                }
            }
            return Ok(());
        }

        KeyCode::Char('<') => {
            let w = app.last_terminal_width;
            app.tab_mut().resize_file_tree(-2, w);
            return Ok(());
        }
        KeyCode::Char('>') => {
            let w = app.last_terminal_width;
            app.tab_mut().resize_file_tree(2, w);
            return Ok(());
        }

        KeyCode::Char('{') => {
            let w = app.last_terminal_width;
            app.tab_mut().resize_panel(-4, w);
            return Ok(());
        }
        KeyCode::Char('}') => {
            let w = app.last_terminal_width;
            app.tab_mut().resize_panel(4, w);
            return Ok(());
        }

        _ => {}
    }

    if app.tab().panel_focus && app.tab().panel.is_some() {
        if app.tab().panel == Some(PanelContent::AiSummary) {
            return handle_ai_review_input(app, key);
        }
        let has_findings = app.tab().panel == Some(PanelContent::FileDetail)
            && app
                .tab()
                .files
                .get(app.tab().selected_file)
                .and_then(|f| app.tab().ai.file_review(&f.path))
                .is_some_and(|fr| !fr.findings.is_empty());

        match key.code {
            KeyCode::Char('j') | KeyCode::Down if has_findings => {
                app.navigate_panel_finding(true);
                return Ok(());
            }
            KeyCode::Char('k') | KeyCode::Up if has_findings => {
                app.navigate_panel_finding(false);
                return Ok(());
            }
            KeyCode::Enter if app.tab().focused_finding_id.is_some() => {
                app.jump_to_focused_finding();
                return Ok(());
            }
            KeyCode::Char('k') | KeyCode::Down => {
                app.tab_mut().panel_scroll_down(1);
                app.tab_mut().panel_scroll = app.tab().panel_scroll.min(4096);
                return Ok(());
            }
            KeyCode::Char('j') | KeyCode::Up => {
                app.tab_mut().panel_scroll_up(1);
                return Ok(());
            }
            KeyCode::Esc => {
                app.tab_mut().panel_focus = false;
                app.tab_mut().focused_finding_id = None;
                return Ok(());
            }
            _ => {}
        }
    }

    let mode = app.tab().mode;

    match key.code {
        KeyCode::Char('/') => {
            app.input_mode = InputMode::Search;
            let tab = app.tab_mut();
            tab.search_query.clear();
            tab.search_query_lower.clear();
            return Ok(());
        }

        KeyCode::Char('f') => {
            app.input_mode = InputMode::Filter;
            app.tab_mut().filter_input = app.tab().filter_expr.clone();
            return Ok(());
        }

        KeyCode::Char('F') => {
            app.open_filter_history();
            return Ok(());
        }

        KeyCode::Char(',') => {
            app.open_config_hub();
            return Ok(());
        }

        KeyCode::Char('A') => {
            app.tab_mut().toggle_layer_ai();
            let on = app.tab().layers.show_ai_findings;
            app.notify(if on {
                "AI findings: ON"
            } else {
                "AI findings: OFF"
            });
            return Ok(());
        }

        KeyCode::Char('x') if key.modifiers.contains(KeyModifiers::CONTROL) => {
            let runs = app.running_commands();
            let count = runs.len();
            for (_, run) in &runs {
                run.kill();
            }
            app.notify(&match count {
                0 => "No agent commands running".to_string(),
                1 => "Stopping agent command...".to_string(),
                n => format!("Stopping {n} agent commands..."),
            });
            return Ok(());
        }

        KeyCode::Char('p') if key.modifiers.contains(KeyModifiers::CONTROL) => {
            if app.tab().mode == DiffMode::Staged && !app.tab().is_remote() {
                app.input_mode = InputMode::Confirm(ConfirmAction::Push);
            }
            return Ok(());
        }

        KeyCode::Char('p') => {
            app.tab_mut().toggle_panel();
            return Ok(());
        }

        KeyCode::Tab => {
            if app.has_comment_draft() {
                app.resume_comment();
                return Ok(());
            }
            if !matches!(mode, DiffMode::History | DiffMode::Tour)
                && app.split_diff_active(&app.config.clone())
            {
                let tab = app.tab_mut();
                tab.split_focus = match tab.split_focus {
                    SplitSide::Old => SplitSide::New,
                    SplitSide::New => SplitSide::Old,
                };
            } else {
                let tab = app.tab_mut();
                if tab.panel.is_some() {
                    tab.panel_focus = !tab.panel_focus;
                }
            }
            return Ok(());
        }

        KeyCode::Char('c') => {
            if app.tab().mode == DiffMode::Staged {
                app.start_commit();
            } else {
                app.start_comment(er_engine::ai::CommentType::GitHubComment);
            }
            return Ok(());
        }

        KeyCode::Char('C') => {
            app.tab_mut().toggle_layer_comments();
            let on = app.tab().layers.show_github_comments;
            app.notify(if on {
                "Comments: visible"
            } else {
                "Comments: hidden"
            });
            return Ok(());
        }

        KeyCode::Char('Q') => {
            app.tab_mut().toggle_layer_questions();
            let on = app.tab().layers.show_questions;
            app.notify(if on {
                "Questions: visible"
            } else {
                "Questions: hidden"
            });
            return Ok(());
        }

        KeyCode::Char('X') => {
            app.tab_mut().toggle_hide_resolved();
            let on = app.tab().layers.hide_resolved;
            app.notify(if on {
                "Resolved: hidden"
            } else {
                "Resolved: visible"
            });
            return Ok(());
        }

        KeyCode::Char('T') => {
            let graded = app.tab().ai.arbiter_effect.graded();
            let next = app.tab_mut().cycle_min_trust();
            app.notify(&format!(
                "Confidence: {} — {}",
                super::min_trust_label(next),
                if graded {
                    "arbiter-graded"
                } else {
                    "self-reported grades, nothing graded yet"
                }
            ));
            return Ok(());
        }

        KeyCode::Char('G') => {
            sync_github_comments(app)?;
            return Ok(());
        }

        KeyCode::Char('P') => {
            app.tab_mut().toggle_panel_reverse();
            return Ok(());
        }

        KeyCode::Char('a') => {
            app.open_ai_hub();
            return Ok(());
        }

        KeyCode::Char('g') => {
            app.open_git_hub();
            return Ok(());
        }

        KeyCode::Char('v') => {
            app.open_verify_hub();
            return Ok(());
        }

        KeyCode::Char('?') => {
            app.open_help_hub();
            return Ok(());
        }

        KeyCode::Enter => {
            let is_compacted = app.tab().selected_diff_file().is_some_and(|f| f.compacted);
            if is_compacted {
                app.tab_mut().toggle_compacted()?;
            }
            return Ok(());
        }

        KeyCode::Char('+' | '=') => {
            if app.tab().is_remote() {
                app.notify("Context expansion not available in remote mode");
                return Ok(());
            }
            app.tab_mut().expand_context()?;
            return Ok(());
        }
        KeyCode::Char('-') => {
            if app.tab().is_remote() {
                app.notify("Context expansion not available in remote mode");
                return Ok(());
            }
            app.tab_mut().collapse_context()?;
            return Ok(());
        }

        KeyCode::Esc => {
            if !app.tab().search_query.is_empty() {
                let tab = app.tab_mut();
                tab.search_query.clear();
                tab.search_query_lower.clear();
            } else if !app.tab().filter_expr.is_empty() {
                app.tab_mut().clear_filter();
                app.notify("Filter cleared");
            }
            return Ok(());
        }

        KeyCode::Char('s')
            if !matches!(mode, DiffMode::History | DiffMode::Tour)
                && !app.tab().is_remote()
                && key.modifiers == KeyModifiers::NONE =>
        {
            if app.tab().selected_watched.is_some() {
                if app.tab().watched_config.diff_mode == "snapshot" {
                    match app.tab_mut().update_watched_snapshot() {
                        Ok(()) => app.notify("Snapshot updated"),
                        Err(e) => app.notify(&format!("Snapshot error: {}", e)),
                    }
                } else {
                    app.notify("Snapshot mode not enabled (diff_mode = \"content\")");
                }
            } else {
                app.toggle_stage_file()?;
            }
            return Ok(());
        }

        KeyCode::Char('!') if !matches!(mode, DiffMode::History | DiffMode::Tour) => {
            app.toggle_unreviewed_filter();
            return Ok(());
        }

        KeyCode::Char(' ') if !matches!(mode, DiffMode::History | DiffMode::Tour) => {
            app.toggle_reviewed()?;
            return Ok(());
        }

        KeyCode::Char('U')
            if !matches!(mode, DiffMode::History | DiffMode::Tour)
                && key.modifiers == KeyModifiers::NONE =>
        {
            app.next_unreviewed_file();
            return Ok(());
        }

        KeyCode::Char('y')
            if !matches!(mode, DiffMode::History | DiffMode::Tour)
                && key.modifiers == KeyModifiers::NONE =>
        {
            app.open_copy_hub();
            return Ok(());
        }

        KeyCode::Char('E')
            if !matches!(mode, DiffMode::History | DiffMode::Tour)
                && key.modifiers.contains(KeyModifiers::SHIFT) =>
        {
            app.open_export_picker();
            return Ok(());
        }

        _ => {}
    }

    if mode == DiffMode::History {
        return handle_history_input(app, key);
    }

    if mode == DiffMode::Tour {
        return handle_tour_input(app, key);
    }

    match key.code {
        KeyCode::Char('j') => {
            app.tab_mut().prev_file();
            let threshold = app.config.display.auto_context_threshold;
            app.tab_mut().maybe_auto_expand_context(threshold);
        }
        KeyCode::Char('k') => {
            app.tab_mut().next_file();
            let threshold = app.config.display.auto_context_threshold;
            app.tab_mut().maybe_auto_expand_context(threshold);
        }

        KeyCode::Down if key.modifiers.contains(KeyModifiers::SHIFT) => {
            let tab = app.tab_mut();
            if tab.selection_anchor.is_none() {
                tab.selection_anchor = tab.current_line.or(Some(0));
            }
            let total_lines = tab.current_hunk_line_count();
            if total_lines > 0 {
                match tab.current_line {
                    None => {
                        tab.current_line = Some(0);
                        tab.scroll_to_current_hunk();
                    }
                    Some(line) => {
                        if line + 1 < total_lines {
                            tab.current_line = Some(line + 1);
                            tab.scroll_to_current_hunk();
                        }
                    }
                }
            }
        }
        KeyCode::Up if key.modifiers.contains(KeyModifiers::SHIFT) => {
            let tab = app.tab_mut();
            if tab.selection_anchor.is_none() {
                tab.selection_anchor = tab.current_line.or(Some(0));
            }
            match tab.current_line {
                None => {}
                Some(0) => {}
                Some(line) => {
                    tab.current_line = Some(line - 1);
                    tab.scroll_to_current_hunk();
                }
            }
        }
        KeyCode::Down => {
            app.tab_mut().next_line();
        }
        KeyCode::Up => {
            app.tab_mut().prev_line();
        }

        KeyCode::Char('n') => app.tab_mut().next_hunk(),
        KeyCode::Char('N') => app.tab_mut().prev_hunk(),

        KeyCode::Char('l') | KeyCode::Right => {
            if app.split_diff_active(&app.config.clone()) {
                app.tab_mut().scroll_right_split();
            } else {
                app.tab_mut().scroll_right(8);
            }
        }
        KeyCode::Char('h') | KeyCode::Left => {
            if app.split_diff_active(&app.config.clone()) {
                app.tab_mut().scroll_left_split();
            } else {
                app.tab_mut().scroll_left(8);
            }
        }
        KeyCode::Home => {
            if app.split_diff_active(&app.config.clone()) {
                let tab = app.tab_mut();
                match tab.split_focus {
                    SplitSide::Old => tab.h_scroll_old = 0,
                    SplitSide::New => tab.h_scroll_new = 0,
                }
            }
            app.tab_mut().h_scroll = 0;
        }

        KeyCode::Char('d')
            if key.modifiers == KeyModifiers::NONE
                || key.modifiers.contains(KeyModifiers::CONTROL) =>
        {
            if app.tab().panel_focus && app.tab().panel.is_some() {
                app.tab_mut().panel_scroll_down(10);
                app.tab_mut().panel_scroll = app.tab().panel_scroll.min(4096);
            } else {
                app.tab_mut().scroll_down(10);
            }
        }
        KeyCode::Char('u')
            if key.modifiers == KeyModifiers::NONE
                || key.modifiers.contains(KeyModifiers::CONTROL) =>
        {
            if app.tab().panel_focus && app.tab().panel.is_some() {
                app.tab_mut().panel_scroll_up(10);
            } else {
                app.tab_mut().scroll_up(10);
            }
        }
        KeyCode::PageDown => {
            if app.tab().panel_focus && app.tab().panel.is_some() {
                app.tab_mut().panel_scroll_down(20);
                app.tab_mut().panel_scroll = app.tab().panel_scroll.min(4096);
            } else {
                app.tab_mut().scroll_down(20);
            }
        }
        KeyCode::PageUp => {
            if app.tab().panel_focus && app.tab().panel.is_some() {
                app.tab_mut().panel_scroll_up(20);
            } else {
                app.tab_mut().scroll_up(20);
            }
        }

        _ => {}
    }
    Ok(())
}

pub fn handle_ai_review_input(app: &mut App, key: KeyEvent) -> Result<()> {
    match key.code {
        KeyCode::Char('k') | KeyCode::Down => {
            app.tab_mut().review_next();
        }
        KeyCode::Char('j') | KeyCode::Up => {
            app.tab_mut().review_prev();
        }

        KeyCode::Tab
        | KeyCode::Char('l' | 'h')
        | KeyCode::Right
        | KeyCode::BackTab
        | KeyCode::Left => {
            app.tab_mut().review_toggle_focus();
            let (files_offset, checklist_offset) = app.tab().ai_summary_section_offsets();
            app.tab_mut().panel_scroll = match app.tab().review_focus {
                ReviewFocus::Files => files_offset,
                ReviewFocus::Checklist => checklist_offset,
            };
        }

        KeyCode::Char(' ') => {
            app.review_toggle_checklist()?;
        }

        KeyCode::Enter => {
            app.review_jump_to_file();
        }

        KeyCode::Char('d')
            if key.modifiers == KeyModifiers::NONE
                || key.modifiers.contains(KeyModifiers::CONTROL) =>
        {
            ai_review_scroll(app, 10, true);
        }
        KeyCode::Char('u')
            if key.modifiers == KeyModifiers::NONE
                || key.modifiers.contains(KeyModifiers::CONTROL) =>
        {
            ai_review_scroll(app, 10, false);
        }
        KeyCode::PageDown => ai_review_scroll(app, 20, true),
        KeyCode::PageUp => ai_review_scroll(app, 20, false),

        KeyCode::Esc => {
            app.tab_mut().panel_focus = false;
        }

        _ => {}
    }
    Ok(())
}

pub fn handle_history_input(app: &mut App, key: KeyEvent) -> Result<()> {
    match key.code {
        KeyCode::Char('k') => {
            let at_end = app
                .tab()
                .history
                .as_ref()
                .map(|h| h.selected_commit + 1 >= h.commits.len())
                .unwrap_or(false);
            if at_end {
                app.tab_mut().history_load_more();
            }
            app.tab_mut().history_next_commit();
        }
        KeyCode::Char('j') => {
            app.tab_mut().history_prev_commit();
        }

        KeyCode::Char('n') => app.tab_mut().history_next_file(),
        KeyCode::Char('N') => app.tab_mut().history_prev_file(),

        KeyCode::Down => app.tab_mut().history_next_line(),
        KeyCode::Up => app.tab_mut().history_prev_line(),

        KeyCode::Char('l') | KeyCode::Right => app.tab_mut().history_scroll_right(8),
        KeyCode::Char('h') | KeyCode::Left => app.tab_mut().history_scroll_left(8),
        KeyCode::Home => {
            if let Some(ref mut h) = app.tab_mut().history {
                h.h_scroll = 0;
            }
        }

        KeyCode::Char('d')
            if key.modifiers == KeyModifiers::NONE
                || key.modifiers.contains(KeyModifiers::CONTROL) =>
        {
            app.tab_mut().history_scroll_down(10);
        }
        KeyCode::Char('u')
            if key.modifiers == KeyModifiers::NONE
                || key.modifiers.contains(KeyModifiers::CONTROL) =>
        {
            app.tab_mut().history_scroll_up(10);
        }
        KeyCode::PageDown => app.tab_mut().history_scroll_down(20),
        KeyCode::PageUp => app.tab_mut().history_scroll_up(20),

        _ => {}
    }
    Ok(())
}

pub fn handle_tour_input(app: &mut App, key: KeyEvent) -> Result<()> {
    match key.code {
        KeyCode::Char('k') => app.tab_mut().tour_next_pillar(),
        KeyCode::Char('j') => app.tab_mut().tour_prev_pillar(),

        KeyCode::Char('n') => app.tab_mut().tour_next_file(),
        KeyCode::Char('N') => app.tab_mut().tour_prev_file(),

        KeyCode::Down => app.tab_mut().tour_next_line(),
        KeyCode::Up => app.tab_mut().tour_prev_line(),

        KeyCode::Char('l') | KeyCode::Right => app.tab_mut().tour_scroll_right(8),
        KeyCode::Char('h') | KeyCode::Left => app.tab_mut().tour_scroll_left(8),
        KeyCode::Home => {
            if let Some(ref mut t) = app.tab_mut().tour {
                t.h_scroll = 0;
            }
        }

        KeyCode::Char('d')
            if key.modifiers == KeyModifiers::NONE
                || key.modifiers.contains(KeyModifiers::CONTROL) =>
        {
            app.tab_mut().tour_scroll_down(10);
        }
        KeyCode::Char('u')
            if key.modifiers == KeyModifiers::NONE
                || key.modifiers.contains(KeyModifiers::CONTROL) =>
        {
            app.tab_mut().tour_scroll_up(10);
        }
        KeyCode::PageDown => app.tab_mut().tour_scroll_down(20),
        KeyCode::PageUp => app.tab_mut().tour_scroll_up(20),

        KeyCode::Char(' ') => app.tab_mut().tour_toggle_reviewed(),

        KeyCode::Char('b') => {
            app.tab_mut().tour_bulk_review_pillar();
            app.notify("Reviewed all files in pillar");
        }

        _ => {}
    }
    Ok(())
}

pub(super) fn ai_review_scroll(app: &mut App, amount: u16, down: bool) {
    let tab = app.tab_mut();
    if down {
        tab.panel_scroll = tab.panel_scroll.saturating_add(amount).min(4096);
    } else {
        tab.panel_scroll = tab.panel_scroll.saturating_sub(amount);
    }
}
