use er_service::front_end::filter::{read_filter_expr, FILTER_PRESETS};
use er_service::front_end::TabKey;
use er_service::TabContent;

use super::tui_view::{Mode, Overlay, TuiView};
use crate::input::keys::{Edit, NormalAction, OverlayAction};

#[derive(Default)]
pub struct Done {
    pub notice: Option<String>,
    pub selected: Option<usize>,
}

pub fn normal(
    view: &mut TuiView,
    key: TabKey,
    content: &TabContent,
    shown: bool,
    action: NormalAction,
) -> Option<Done> {
    use NormalAction as A;
    let state = view.tab_mut(key, content);
    let mut done = Done::default();
    match action {
        A::StartSearch => {
            state.search_query.clear();
            view.input_mode = Mode::Search;
        }
        A::StartFilter => {
            state.filter_input.clone_from(&state.filter_expr);
            view.input_mode = Mode::Filter;
        }
        A::OpenFilterHistory => {
            let history = state.filter_history.clone();
            view.overlay = Some(Overlay::FilterHistory {
                history,
                selected: 0,
            });
        }
        A::ClearSearch => state.search_query.clear(),
        A::ClearFilter => {
            done.selected = state.clear_filter(content, shown);
            done.notice = Some("Filter cleared".into());
        }
        _ => return None,
    }
    Some(done)
}

pub fn search(
    view: &mut TuiView,
    key: TabKey,
    content: &TabContent,
    shown: bool,
    edit: Edit,
) -> Done {
    let state = view.tab_mut(key, content);
    let mut done = Done::default();
    match edit {
        Edit::Submit => {
            done.selected = state.snap(content, shown);
            view.input_mode = Mode::Normal;
        }
        Edit::Cancel => {
            state.search_query.clear();
            view.input_mode = Mode::Normal;
        }
        Edit::Insert(c) => state.search_query.push(c),
        Edit::Backspace => {
            state.search_query.pop();
        }
        _ => {}
    }
    done
}

pub fn filter(
    view: &mut TuiView,
    key: TabKey,
    content: &TabContent,
    shown: bool,
    edit: Edit,
) -> Done {
    let state = view.tab_mut(key, content);
    let mut done = Done::default();
    match edit {
        Edit::Submit => {
            let expr = state.filter_input.clone();
            done.selected = state.apply_filter(content, &expr, shown);
            let expr = expr.trim();
            done.notice = Some(if expr.is_empty() {
                "Filter cleared".into()
            } else {
                let (visible, total) = (state.visible(content).len(), content.diff.files.len());
                format!("Filter: {expr} ({visible}/{total}){}", unread_note(expr))
            });
            view.input_mode = Mode::Normal;
        }
        Edit::Cancel => {
            state.filter_input.clear();
            view.input_mode = Mode::Normal;
        }
        Edit::Insert(c) => state.filter_input.push(c),
        Edit::Backspace => {
            state.filter_input.pop();
        }
        _ => {}
    }
    done
}

fn unread_note(expr: &str) -> String {
    let unread = read_filter_expr(expr).unread;
    if unread.is_empty() {
        return String::new();
    }
    format!(" · not read: {}", unread.join(", "))
}

pub fn history(
    view: &mut TuiView,
    key: TabKey,
    content: &TabContent,
    shown: bool,
    action: OverlayAction,
) -> Done {
    let mut done = Done::default();
    let Some(Overlay::FilterHistory { history, selected }) = view.overlay.as_mut() else {
        return done;
    };
    match action {
        OverlayAction::Next if *selected + 1 < FILTER_PRESETS.len() + history.len() => {
            *selected += 1;
        }
        OverlayAction::Prev => *selected = selected.saturating_sub(1),
        OverlayAction::Close => view.overlay = None,
        OverlayAction::SelectRow => {
            let expr = match FILTER_PRESETS.get(*selected) {
                Some(preset) => Some(preset.expr.to_string()),
                None => history.get(*selected - FILTER_PRESETS.len()).cloned(),
            };
            view.overlay = None;
            if let Some(expr) = expr {
                let state = view.tab_mut(key, content);
                done.selected = state.apply_filter(content, &expr, shown);
                done.notice = Some(format!("Filter: {expr}{}", unread_note(&expr)));
            }
        }
        _ => {}
    }
    done
}
