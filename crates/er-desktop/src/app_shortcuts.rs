use std::sync::Mutex;

use er_protocol::{ErError, ErErrorKind};
use tauri::ipc::Channel;
use tauri::menu::{MenuItem, MenuItemBuilder};
use tauri::{AppHandle, Manager, State, Wry};

const ID_PREFIX: &str = "er.app_shortcut.";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppShortcut {
    BrowserCycle,
    BrowserFullscreen,
    ExportReview,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AppShortcutItem {
    pub shortcut: AppShortcut,
    pub id: &'static str,
    pub action: &'static str,
    pub label: &'static str,
    pub accelerator: &'static str,
}

pub const ITEMS: [AppShortcutItem; 3] = [
    AppShortcutItem {
        shortcut: AppShortcut::BrowserCycle,
        id: "er.app_shortcut.browser_cycle",
        action: "browser-cycle",
        label: "Cycle Browser Layout",
        accelerator: "Cmd+B",
    },
    AppShortcutItem {
        shortcut: AppShortcut::BrowserFullscreen,
        id: "er.app_shortcut.browser_fullscreen",
        action: "browser-fullscreen",
        label: "Toggle Full-Screen Browser",
        accelerator: "Cmd+Shift+B",
    },
    AppShortcutItem {
        shortcut: AppShortcut::ExportReview,
        id: "er.app_shortcut.export_review",
        action: "export-review",
        label: "Export Review…",
        accelerator: "Cmd+Shift+E",
    },
];

pub fn item(shortcut: AppShortcut) -> AppShortcutItem {
    match shortcut {
        AppShortcut::BrowserCycle => ITEMS[0],
        AppShortcut::BrowserFullscreen => ITEMS[1],
        AppShortcut::ExportReview => ITEMS[2],
    }
}

pub fn action_of(id: &str) -> Option<&'static str> {
    if !id.starts_with(ID_PREFIX) {
        return None;
    }
    ITEMS
        .iter()
        .find(|item| item.id == id)
        .map(|item| item.action)
}

// ADR 0152
pub fn menu_item(app: &AppHandle, shortcut: AppShortcut) -> tauri::Result<MenuItem<Wry>> {
    let item = item(shortcut);
    let builder = MenuItemBuilder::with_id(item.id, item.label);
    let builder = if cfg!(target_os = "macos") {
        builder.accelerator(item.accelerator)
    } else {
        builder
    };
    builder.build(app)
}

pub struct ShortcutRelay<T>(Mutex<Option<T>>);

impl<T> Default for ShortcutRelay<T> {
    fn default() -> Self {
        Self(Mutex::new(None))
    }
}

impl<T> ShortcutRelay<T> {
    pub fn listen(&self, channel: T) {
        if let Ok(mut slot) = self.0.lock() {
            *slot = Some(channel);
        }
    }

    pub fn deliver(&self, id: &str, send: impl FnOnce(&T, &str)) -> bool {
        let Some(action) = action_of(id) else {
            return false;
        };
        if let Ok(slot) = self.0.lock() {
            if let Some(channel) = slot.as_ref() {
                send(channel, action);
            }
        }
        true
    }
}

pub type AppShortcutRelay = ShortcutRelay<Channel<String>>;

pub fn handle_menu_event(app: &AppHandle, id: &str) -> bool {
    let Some(relay) = app.try_state::<AppShortcutRelay>() else {
        return action_of(id).is_some();
    };
    relay.deliver(id, |channel, action| {
        if let Err(e) = channel.send(action.to_string()) {
            log::warn!("app shortcut {action} did not reach the shell: {e}");
        }
    })
}

#[tauri::command]
pub fn app_shortcuts_listen(
    webview: tauri::Webview,
    on_pick: Channel<String>,
    relay: State<'_, AppShortcutRelay>,
) -> Result<(), ErError> {
    if webview.label() != crate::select_all::MAIN_LABEL {
        return Err(ErError {
            kind: ErErrorKind::Refused,
            message: "only the main shell runs the app shortcuts".into(),
        });
    }
    relay.listen(on_pick);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [AppShortcut; 3] = [
        AppShortcut::BrowserCycle,
        AppShortcut::BrowserFullscreen,
        AppShortcut::ExportReview,
    ];

    #[test]
    fn each_shortcut_names_the_shells_action_and_its_key() {
        let rows: Vec<_> = ALL
            .iter()
            .map(|shortcut| (item(*shortcut).action, item(*shortcut).accelerator))
            .collect();
        assert_eq!(
            rows,
            [
                ("browser-cycle", "Cmd+B"),
                ("browser-fullscreen", "Cmd+Shift+B"),
                ("export-review", "Cmd+Shift+E"),
            ]
        );
        for shortcut in ALL {
            assert_eq!(item(shortcut).shortcut, shortcut);
            assert_eq!(action_of(item(shortcut).id), Some(item(shortcut).action));
        }
    }

    #[test]
    fn ids_and_keys_are_their_own() {
        for item in ITEMS {
            assert!(item.id.starts_with(ID_PREFIX), "{}", item.id);
            assert_eq!(crate::tab_menu::action_of(item.id), None);
            assert_eq!(crate::browser_menu::action_of(item.id), None);
            for tab in crate::tab_menu::ITEMS {
                assert_ne!(tab.accelerator, item.accelerator);
            }
            assert_ne!(item.accelerator, "Cmd+A");
        }
        assert_eq!(action_of("er.select_all"), None);
        assert_eq!(action_of("er.tab_menu.close_tab"), None);
        assert_eq!(action_of("er.app_shortcut.unknown"), None);
    }

    #[test]
    fn a_pick_reaches_the_listening_shell_every_time_and_is_ours_without_one() {
        let relay = ShortcutRelay::<&str>::default();
        let mut sent: Vec<(String, String)> = Vec::new();
        let mut record =
            |channel: &&str, action: &str| sent.push((channel.to_string(), action.to_string()));
        assert!(relay.deliver("er.app_shortcut.browser_cycle", &mut record));
        relay.listen("main");
        assert!(!relay.deliver("er.tab_menu.next_tab", &mut record));
        assert!(relay.deliver("er.app_shortcut.browser_cycle", &mut record));
        assert!(relay.deliver("er.app_shortcut.export_review", &mut record));
        assert_eq!(
            sent,
            [
                ("main".to_string(), "browser-cycle".to_string()),
                ("main".to_string(), "export-review".to_string()),
            ]
        );
    }

    #[test]
    fn nothing_is_emitted_on_the_event_bus() {
        let source = include_str!("app_shortcuts.rs");
        let production = source.split("#[cfg(test)]").next().unwrap_or_default();
        assert!(!production.contains(".emit("));
        assert!(!production.contains("Emitter"));
    }
}
