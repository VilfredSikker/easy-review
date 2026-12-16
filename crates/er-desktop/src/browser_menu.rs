use er_protocol::{ErError, ErErrorKind};
use serde::Deserialize;
use std::sync::Mutex;
use tauri::menu::{CheckMenuItemBuilder, Menu, MenuBuilder, MenuItemBuilder, PredefinedMenuItem};

use tauri::ipc::Channel;
use tauri::{AppHandle, LogicalPosition, Manager, State, Window};

const ID_PREFIX: &str = "er.browser_menu.";

#[derive(Debug, Clone, Copy, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BrowserMenuState {
    pub tips_on: bool,
    pub can_clear_page: bool,
    pub can_clear_all: bool,
    pub can_copy_page: bool,
    pub can_copy_all: bool,
    pub can_copy_link: bool,
    pub confirm_clear_page: bool,
    pub confirm_clear_all: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Entry {
    Check {
        action: &'static str,
        label: &'static str,
        checked: bool,
    },
    Item {
        action: &'static str,
        label: &'static str,
        enabled: bool,
    },
    Separator,
}

pub fn entries(state: BrowserMenuState) -> Vec<Entry> {
    let item = |action, label, enabled| Entry::Item {
        action,
        label,
        enabled,
    };
    vec![
        Entry::Check {
            action: "tips",
            label: "Show note bubbles (Tips)",
            checked: state.tips_on,
        },
        Entry::Separator,
        item(
            "clear_page",
            if state.confirm_clear_page {
                "Confirm clear page"
            } else {
                "Clear page"
            },
            state.can_clear_page,
        ),
        item(
            "clear_all",
            if state.confirm_clear_all {
                "Confirm clear all"
            } else {
                "Clear all"
            },
            state.can_clear_all,
        ),
        Entry::Separator,
        item(
            "copy_page",
            "Copy annotations (this page)",
            state.can_copy_page,
        ),
        item("copy_all", "Copy all annotations", state.can_copy_all),
        Entry::Separator,
        item("copy_link", "Copy link", state.can_copy_link),
    ]
}

pub fn menu_id(action: &str) -> String {
    format!("{ID_PREFIX}{action}")
}

pub fn action_of(id: &str) -> Option<&str> {
    id.strip_prefix(ID_PREFIX)
}

pub struct MenuPicks<T>(Mutex<Option<T>>);

impl<T> Default for MenuPicks<T> {
    fn default() -> Self {
        Self(Mutex::new(None))
    }
}

impl<T> MenuPicks<T> {
    pub fn arm(&self, channel: T) {
        if let Ok(mut slot) = self.0.lock() {
            *slot = Some(channel);
        }
    }

    pub fn deliver(&self, id: &str, send: impl FnOnce(&T, &str)) {
        let Some(action) = action_of(id) else {
            return;
        };
        let channel = self.0.lock().ok().and_then(|mut slot| slot.take());
        if let Some(channel) = channel {
            send(&channel, action);
        }
    }
}

pub type BrowserMenuPicks = MenuPicks<Channel<String>>;

pub fn relay_menu_event(app: &AppHandle, id: &str) {
    if let Some(picks) = app.try_state::<BrowserMenuPicks>() {
        picks.deliver(id, |channel, action| {
            let _ = channel.send(action.to_string());
        });
    }
}

fn build(app: &AppHandle, state: BrowserMenuState) -> tauri::Result<Menu<tauri::Wry>> {
    let mut builder = MenuBuilder::new(app);
    for entry in entries(state) {
        builder = match entry {
            Entry::Check {
                action,
                label,
                checked,
            } => builder.item(
                &CheckMenuItemBuilder::with_id(menu_id(action), label)
                    .checked(checked)
                    .build(app)?,
            ),
            Entry::Item {
                action,
                label,
                enabled,
            } => builder.item(
                &MenuItemBuilder::with_id(menu_id(action), label)
                    .enabled(enabled)
                    .build(app)?,
            ),
            Entry::Separator => builder.item(&PredefinedMenuItem::separator(app)?),
        };
    }
    builder.build()
}

fn failed(message: impl std::fmt::Display) -> ErError {
    ErError {
        kind: ErErrorKind::Internal,
        message: message.to_string(),
    }
}

#[tauri::command]
#[expect(
    clippy::unused_async,
    reason = "async keeps the blocking popup off the main thread that it waits on"
)]
pub async fn browser_menu(
    app: AppHandle,
    window: Window,
    x: f64,
    y: f64,
    state: BrowserMenuState,
    on_pick: Channel<String>,
    picks: State<'_, BrowserMenuPicks>,
) -> Result<(), ErError> {
    let menu = build(&app, state).map_err(failed)?;
    picks.arm(on_pick);
    window
        .popup_menu_at(&menu, LogicalPosition::new(x, y))
        .map_err(failed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actions(entries: &[Entry]) -> Vec<&'static str> {
        entries
            .iter()
            .filter_map(|e| match e {
                Entry::Check { action, .. } | Entry::Item { action, .. } => Some(*action),
                Entry::Separator => None,
            })
            .collect()
    }

    #[test]
    fn the_menu_has_the_same_items_and_separators_in_order() {
        let all = entries(BrowserMenuState::default());
        assert_eq!(
            actions(&all),
            [
                "tips",
                "clear_page",
                "clear_all",
                "copy_page",
                "copy_all",
                "copy_link"
            ]
        );
        let seps: Vec<usize> = all
            .iter()
            .enumerate()
            .filter(|(_, e)| **e == Entry::Separator)
            .map(|(i, _)| i)
            .collect();
        assert_eq!(seps, [1, 4, 7]);
    }

    #[test]
    fn enabled_states_follow_the_arguments() {
        let none = entries(BrowserMenuState::default());
        assert!(none
            .iter()
            .all(|e| !matches!(e, Entry::Item { enabled: true, .. })));
        let some = entries(BrowserMenuState {
            can_clear_page: true,
            can_copy_link: true,
            tips_on: true,
            ..BrowserMenuState::default()
        });
        let on: Vec<_> = some
            .iter()
            .filter_map(|e| match e {
                Entry::Item {
                    action,
                    enabled: true,
                    ..
                } => Some(*action),
                _ => None,
            })
            .collect();
        assert_eq!(on, ["clear_page", "copy_link"]);
        assert!(matches!(some[0], Entry::Check { checked: true, .. }));
    }

    #[test]
    fn a_pending_clear_changes_the_label() {
        let all = entries(BrowserMenuState {
            can_clear_page: true,
            can_clear_all: true,
            confirm_clear_page: true,
            ..BrowserMenuState::default()
        });
        let label = |want: &str| {
            all.iter().find_map(|e| match e {
                Entry::Item { action, label, .. } if *action == want => Some(*label),
                _ => None,
            })
        };
        assert_eq!(label("clear_page"), Some("Confirm clear page"));
        assert_eq!(label("clear_all"), Some("Clear all"));
    }

    #[test]
    fn a_pick_goes_only_to_the_armed_channel_and_only_once() {
        let picks = MenuPicks::<&str>::default();
        let mut sent: Vec<(String, String)> = Vec::new();
        let mut record =
            |channel: &&str, action: &str| sent.push((channel.to_string(), action.to_string()));

        picks.deliver(&menu_id("clear_all"), &mut record);
        picks.arm("main");
        picks.deliver("er.select_all", &mut record);
        picks.deliver("some.other.item", &mut record);
        picks.deliver(&menu_id("clear_all"), &mut record);
        picks.deliver(&menu_id("tips"), &mut record);

        assert_eq!(sent, [("main".to_string(), "clear_all".to_string())]);
    }

    #[test]
    fn nothing_is_emitted_on_the_event_bus() {
        let source = include_str!("browser_menu.rs");
        let production = source.split("#[cfg(test)]").next().unwrap_or_default();
        assert!(!production.contains(".emit("));
        assert!(!production.contains("Emitter"));
    }

    #[test]
    fn ids_are_ours_and_never_the_select_all_item() {
        for action in actions(&entries(BrowserMenuState::default())) {
            let id = menu_id(action);
            assert_ne!(id, "er.select_all");
            assert_eq!(action_of(&id), Some(action));
        }
        assert_eq!(action_of("er.select_all"), None);
    }
}
