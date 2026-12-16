use std::sync::mpsc::{self, Sender};

use er_protocol::{Command, ErError};
use er_service::{wire_tab_key, TabsView};
use tauri::menu::{MenuItem, MenuItemBuilder};
use tauri::{AppHandle, Manager, Wry};

use crate::state::DesktopState;

const ID_PREFIX: &str = "er.tab_menu.";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TabMenuAction {
    NextTab,
    PreviousTab,
    CloseTab,
    CloseWindow,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TabMenuItem {
    pub action: TabMenuAction,
    pub id: &'static str,
    pub label: &'static str,
    pub accelerator: &'static str,
}

pub const ITEMS: [TabMenuItem; 4] = [
    TabMenuItem {
        action: TabMenuAction::NextTab,
        id: "er.tab_menu.next_tab",
        label: "Next Tab",
        accelerator: "Ctrl+Tab",
    },
    TabMenuItem {
        action: TabMenuAction::PreviousTab,
        id: "er.tab_menu.previous_tab",
        label: "Previous Tab",
        accelerator: "Ctrl+Shift+Tab",
    },
    TabMenuItem {
        action: TabMenuAction::CloseTab,
        id: "er.tab_menu.close_tab",
        label: "Close Tab",
        accelerator: "CmdOrCtrl+W",
    },
    TabMenuItem {
        action: TabMenuAction::CloseWindow,
        id: "er.tab_menu.close_window",
        label: "Close Window",
        accelerator: "CmdOrCtrl+Shift+W",
    },
];

pub fn item(action: TabMenuAction) -> TabMenuItem {
    match action {
        TabMenuAction::NextTab => ITEMS[0],
        TabMenuAction::PreviousTab => ITEMS[1],
        TabMenuAction::CloseTab => ITEMS[2],
        TabMenuAction::CloseWindow => ITEMS[3],
    }
}

pub fn action_of(id: &str) -> Option<TabMenuAction> {
    if !id.starts_with(ID_PREFIX) {
        return None;
    }
    ITEMS
        .iter()
        .find(|item| item.id == id)
        .map(|item| item.action)
}

pub fn menu_item(app: &AppHandle, action: TabMenuAction) -> tauri::Result<MenuItem<Wry>> {
    let item = item(action);
    MenuItemBuilder::with_id(item.id, item.label)
        .accelerator(item.accelerator)
        .build(app)
}

pub fn target<K: Copy + PartialEq>(
    keys: &[K],
    active: Option<K>,
    action: TabMenuAction,
) -> Option<K> {
    let at = active.and_then(|active| keys.iter().position(|key| *key == active));
    let len = keys.len();
    match action {
        TabMenuAction::CloseTab => at.and_then(|idx| keys.get(idx).copied()),
        TabMenuAction::NextTab | TabMenuAction::PreviousTab if len > 1 => {
            let idx = at.unwrap_or(0);
            let step = if action == TabMenuAction::NextTab {
                1
            } else {
                len - 1
            };
            keys.get((idx + step) % len).copied()
        }
        TabMenuAction::NextTab | TabMenuAction::PreviousTab | TabMenuAction::CloseWindow => None,
    }
}

pub fn command_for(view: &TabsView, action: TabMenuAction) -> Option<Command> {
    let keys: Vec<_> = view.tabs.iter().map(|tab| tab.key).collect();
    let key = wire_tab_key(target(&keys, view.active, action)?);
    match action {
        TabMenuAction::CloseTab => Some(Command::CloseTab { key }),
        TabMenuAction::NextTab | TabMenuAction::PreviousTab => Some(Command::SelectTab { key }),
        TabMenuAction::CloseWindow => None,
    }
}

pub fn run(
    desktop: &DesktopState,
    action: TabMenuAction,
    send: &dyn Fn(Command) -> Result<(), ErError>,
) {
    let view = desktop.service.registry().tabs_view();
    let Some(command) = command_for(&view, action) else {
        return;
    };
    if let Err(error) = send(command) {
        log::info!("tab menu {action:?} refused: {}", error.message);
    }
}

pub struct TabMenuQueue(Sender<TabMenuAction>);

pub fn spawn_queue(desktop: DesktopState, app: AppHandle) -> TabMenuQueue {
    let (sender, actions) = mpsc::channel::<TabMenuAction>();
    std::thread::spawn(move || {
        for action in actions {
            run(&desktop, action, &|command| {
                crate::resources::commands::apply_from_app(&desktop, &app, command).map(|_| ())
            });
        }
    });
    TabMenuQueue(sender)
}

pub fn handle_menu_event(app: &AppHandle, id: &str) -> bool {
    let Some(action) = action_of(id) else {
        return false;
    };
    if action == TabMenuAction::CloseWindow {
        if let Some(window) = app.get_window(crate::select_all::MAIN_LABEL) {
            if let Err(e) = window.close() {
                log::warn!("close window from the menu failed: {e}");
            }
        }
    } else if let Some(queue) = app.try_state::<TabMenuQueue>() {
        let _ = queue.0.send(action);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [TabMenuAction; 4] = [
        TabMenuAction::NextTab,
        TabMenuAction::PreviousTab,
        TabMenuAction::CloseTab,
        TabMenuAction::CloseWindow,
    ];

    #[test]
    fn each_action_has_its_label_and_accelerator() {
        let rows: Vec<_> = ALL
            .iter()
            .map(|action| (item(*action).label, item(*action).accelerator))
            .collect();
        assert_eq!(
            rows,
            [
                ("Next Tab", "Ctrl+Tab"),
                ("Previous Tab", "Ctrl+Shift+Tab"),
                ("Close Tab", "CmdOrCtrl+W"),
                ("Close Window", "CmdOrCtrl+Shift+W"),
            ]
        );
        for action in ALL {
            assert_eq!(item(action).action, action);
        }
    }

    #[test]
    fn ids_are_ours_and_never_another_menus() {
        for action in ALL {
            let id = item(action).id;
            assert!(id.starts_with(ID_PREFIX), "{id}");
            assert_ne!(id, "er.select_all");
            assert_eq!(crate::browser_menu::action_of(id), None, "{id}");
            assert_eq!(action_of(id), Some(action));
        }
        let mut ids: Vec<_> = ITEMS.iter().map(|item| item.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), ITEMS.len());
        assert_eq!(action_of("er.select_all"), None);
        assert_eq!(action_of(&crate::browser_menu::menu_id("clear_all")), None);
        assert_eq!(action_of("er.tab_menu.unknown"), None);
    }

    #[test]
    fn accelerators_are_unique_and_none_is_select_alls() {
        let mut keys: Vec<_> = ITEMS.iter().map(|item| item.accelerator).collect();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), ITEMS.len());
        assert!(!keys.contains(&"CmdOrCtrl+A"));
    }

    #[test]
    fn next_and_previous_wrap_around() {
        let keys = [10, 20, 30];
        let next = |active| target(&keys, Some(active), TabMenuAction::NextTab);
        let prev = |active| target(&keys, Some(active), TabMenuAction::PreviousTab);
        assert_eq!(next(10), Some(20));
        assert_eq!(next(30), Some(10));
        assert_eq!(prev(20), Some(10));
        assert_eq!(prev(10), Some(30));
    }

    #[test]
    fn a_lone_tab_or_none_moves_nowhere() {
        for action in [TabMenuAction::NextTab, TabMenuAction::PreviousTab] {
            assert_eq!(target(&[7], Some(7), action), None);
            assert_eq!(target::<u64>(&[], None, action), None);
        }
    }

    #[test]
    fn without_a_known_active_tab_the_step_starts_from_the_first() {
        assert_eq!(target(&[1, 2, 3], None, TabMenuAction::NextTab), Some(2));
        assert_eq!(
            target(&[1, 2, 3], Some(9), TabMenuAction::PreviousTab),
            Some(3)
        );
    }

    #[test]
    fn close_names_the_active_tab_even_when_it_is_the_last() {
        assert_eq!(target(&[1, 2], Some(2), TabMenuAction::CloseTab), Some(2));
        assert_eq!(target(&[1], Some(1), TabMenuAction::CloseTab), Some(1));
        assert_eq!(target(&[1, 2], None, TabMenuAction::CloseTab), None);
        assert_eq!(target(&[1, 2], Some(1), TabMenuAction::CloseWindow), None);
    }

    #[test]
    fn nothing_is_emitted_on_the_event_bus() {
        let source = include_str!("tab_menu.rs");
        let production = source.split("#[cfg(test)]").next().unwrap_or_default();
        assert!(!production.contains(".emit("));
        assert!(!production.contains("Emitter"));
        assert!(!production.contains("Channel"));
    }
}
