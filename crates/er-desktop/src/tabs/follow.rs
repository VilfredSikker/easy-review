//! The app registry's tab list at startup and after each change (ADR 0070).
//!
//! The registry loads `tabs.json` and issues every tab key. The desktop hands
//! each restored tab its saved browser state, drops the view state of tabs
//! that leave, and loads the active tab when nothing has.

use std::sync::Arc;

use crate::browser_registry::BrowserRegistry;
use crate::terminal::Terminals;
use crate::view_state::ViewStateHandle;
use er_service::front_end::Ports;
use er_service::front_end::TabKey;
use er_service::{AppCommand, AppRegistry, Event, ServiceHost, TabsView};

/// The keys whose descriptor no longer resolves, such as a repo that was
/// moved or deleted.
fn broken(view: &TabsView, ports: &Ports) -> Vec<TabKey> {
    view.tabs
        .iter()
        .filter(|entry| {
            let resolved = er_service::front_end::tab_identity::resolve_descriptor(
                &*ports.git,
                &entry.descriptor,
            );
            if let Err(e) = &resolved {
                log::warn!(
                    "er-desktop: closing tab {:?} ({}): {e}",
                    entry.descriptor.kind,
                    entry.descriptor.repo_root
                );
            }
            resolved.is_err()
        })
        .map(|entry| entry.key)
        .collect()
}

/// Hands each listed tab the browser URL and layout its descriptor saved.
fn apply_browser(view_state: &ViewStateHandle, view: &TabsView) {
    let Ok(mut desktop) = view_state.lock() else {
        return;
    };
    for entry in &view.tabs {
        super::apply_descriptor_browser(&mut desktop, entry.key, &entry.descriptor);
    }
}

fn live_keys(registry: &AppRegistry) -> Vec<TabKey> {
    registry
        .tabs_view()
        .tabs
        .iter()
        .map(|tab| tab.key)
        .collect()
}

/// Drops the view state of every tab the registry no longer lists.
pub fn prune(view_state: &ViewStateHandle, registry: &AppRegistry) {
    let live = live_keys(registry);
    if let Ok(mut view) = view_state.lock() {
        view.retain_tabs(&live);
    }
}

pub fn close_browsers(browsers: &BrowserRegistry, live: &[TabKey], close: &dyn Fn(TabKey, &str)) {
    for key in browsers.keys() {
        if live.contains(&key) {
            continue;
        }
        if let Some(entry) = browsers.remove(key) {
            close(key, &entry.label);
        }
    }
}

pub fn follow_browsers(
    service: &Arc<ServiceHost>,
    browsers: BrowserRegistry,
    close: impl Fn(TabKey, &str) + Send + 'static,
) {
    let registry = Arc::clone(service.registry());
    follow_tabs(service.registry(), move || {
        close_browsers(&browsers, &live_keys(&registry), &close);
    });
}

pub fn follow_terminals(service: &Arc<ServiceHost>, terminals: Terminals) {
    let registry = Arc::clone(service.registry());
    follow_tabs(service.registry(), move || {
        crate::terminal::close_unlisted(&terminals, || {
            live_keys(&registry).into_iter().map(TabKey::get).collect()
        });
    });
}

/// From now on, after each tab-list change: the view state drops the tabs
/// that left and the active tab loads when nothing has. The active tab also
/// loads now, since the restore that runs first sends no change.
pub fn follow_service(service: &Arc<ServiceHost>, view_state: ViewStateHandle) {
    let registry = Arc::clone(service.registry());
    follow_tabs(service.registry(), move || prune(&view_state, &registry));
    let loader = Arc::clone(service);
    follow_tabs(service.registry(), move || {
        super::load_active(&loader);
    });
    super::load_active(service);
}

/// Runs `follow` on its own thread after each tab-list change, so the
/// desktop follows the registry without a tab command waiting on it.
pub(crate) fn follow_tabs(registry: &AppRegistry, follow: impl Fn() + Send + 'static) {
    let events = registry.subscribe();
    let _ = std::thread::Builder::new()
        .name("er-tab-follower".into())
        .spawn(move || {
            for event in events {
                if matches!(event, Event::TabsChanged { .. }) {
                    follow();
                }
            }
        });
}

/// The startup restore, run once the service is built. Saved tabs whose
/// descriptor no longer resolves are closed. When no saved tab is left, a
/// Working tab on `fallback_root` (the launch directory's repo, else the
/// active project's root) opens first, since the registry keeps its last
/// tab; with no fallback either, the last broken tab stays.
pub fn restore(
    view_state: &ViewStateHandle,
    registry: &Arc<AppRegistry>,
    ports: &Ports,
    fallback_root: Option<&str>,
) {
    let view = registry.tabs_view();
    let failed = broken(&view, ports);
    if failed.len() == view.tabs.len() {
        if let Some(root) = fallback_root.filter(|root| !root.is_empty()) {
            let tab = crate::resources::content_routes::working_tab(root.to_string());
            let _ = registry.send(AppCommand::NewTab { tab });
        }
    }
    for key in &failed {
        let _ = registry.send(AppCommand::CloseTab { key: *key });
    }
    apply_browser(view_state, &registry.tabs_view());
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;

    fn closed_by(browsers: &BrowserRegistry, live: &[TabKey]) -> Vec<(TabKey, String)> {
        let closed = RefCell::new(Vec::new());
        close_browsers(browsers, live, &|key, label| {
            closed.borrow_mut().push((key, label.to_string()));
        });
        closed.into_inner()
    }

    #[test]
    fn a_closed_keys_child_closes_and_the_others_stay() {
        let browsers = BrowserRegistry::default();
        let keys = [TabKey::next(), TabKey::next(), TabKey::next()];
        for key in keys {
            browsers.entry(key);
        }
        let label = browsers.entry(keys[1]).label;

        let closed = closed_by(&browsers, &[keys[2], keys[0]]);

        assert_eq!(closed, vec![(keys[1], label.clone())]);
        assert_eq!(browsers.tab_for_label(&label), None);
        let mut kept = browsers.keys();
        kept.sort();
        assert_eq!(kept, vec![keys[0], keys[2]]);
    }

    #[test]
    fn a_reorder_closes_nothing() {
        let browsers = BrowserRegistry::default();
        let keys = [TabKey::next(), TabKey::next(), TabKey::next()];
        for key in keys {
            browsers.bump(key);
        }

        let closed = closed_by(&browsers, &[keys[2], keys[0], keys[1]]);

        assert!(closed.is_empty(), "{closed:?}");
        assert_eq!(browsers.keys().len(), 3);
    }
}
