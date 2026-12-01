mod diff_view;
mod file_tree;
pub mod highlight;
mod overlay;
pub mod panel;
mod settings;
mod status_bar;
mod styles;
pub mod themes;
mod utils;

use er_engine::app::{App, OverlayData};
use highlight::Highlighter;
use ratatui::layout::{Constraint, Direction, Layout};
use ratatui::Frame;

/// Render the entire UI
pub fn draw(f: &mut Frame, app: &App, hl: &mut Highlighter) {
    themes::set_theme_by_name(&app.config.display.theme);
    let top_height = status_bar::top_bar_height(app, f.area().width);

    let bottom_height = status_bar::bottom_bar_height(app, f.area().width);

    let total_height = f.area().height;
    let min_content: u16 = 3;
    let mut top = top_height;
    let mut bottom = bottom_height;
    if top + bottom + min_content > total_height {
        bottom = bottom.min(1);
        if top + bottom + min_content > total_height {
            top = top.min(1);
        }
    }
    let outer = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(top),
            Constraint::Min(1),
            Constraint::Length(bottom),
        ])
        .split(f.area());

    status_bar::render_top_bar(f, outer[0], app);

    let tab = app.tab();

    if tab.panel.is_some() && outer[1].width >= (tab.file_tree_width + tab.panel_width + 20) {
        let main_area = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([
                Constraint::Length(tab.file_tree_width),
                Constraint::Min(20),
                Constraint::Length(tab.panel_width),
            ])
            .split(outer[1]);
        file_tree::render(f, main_area[0], app);
        diff_view::render(f, main_area[1], app, hl);
        panel::render(f, main_area[2], app);
    } else {
        let main_area = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Length(tab.file_tree_width), Constraint::Min(1)])
            .split(outer[1]);
        file_tree::render(f, main_area[0], app);
        if app.split_diff_active(&app.config) {
            diff_view::render_split(f, main_area[1], app, hl, &app.config);
        } else {
            diff_view::render(f, main_area[1], app, hl);
        }
    }

    status_bar::render_bottom_bar(f, outer[2], app);

    if let Some(ref notification) = app.notification {
        status_bar::render_watch_notification(f, f.area(), &notification.message);
    } else if let Some(ref error) = app.config_load_error {
        status_bar::render_config_error_banner(f, f.area(), error);
    }

    if let Some(ref overlay_data) = app.overlay {
        match overlay_data {
            OverlayData::ConfigHub {
                tab,
                items,
                selected,
                editing,
                ..
            } => {
                settings::render_config_hub(
                    f,
                    f.area(),
                    app,
                    *tab,
                    items,
                    *selected,
                    editing.as_ref(),
                );
            }
            _ => {
                overlay::render_overlay(f, f.area(), overlay_data);
            }
        }
    }
}
