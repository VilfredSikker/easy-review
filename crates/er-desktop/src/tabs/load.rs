use std::sync::Arc;
use std::time::Duration;

use er_service::{TabEntry, TabsView};

use er_service::ServiceHost;

pub fn load_active(service: &ServiceHost) -> bool {
    let view = service.registry().tabs_view();
    let Some(entry) = view.active_entry() else {
        return false;
    };
    !service.has_published(entry.key, &entry.descriptor)
        && service.request_load(entry.key, &entry.descriptor)
}

// ADR 0181
pub fn warm_targets(view: &TabsView) -> Vec<TabEntry> {
    let Some(active) = view.active_entry() else {
        return Vec::new();
    };
    let root = &active.descriptor.repo_root;
    if root.is_empty() {
        return Vec::new();
    }
    view.tabs
        .iter()
        .filter(|entry| entry.key != active.key && entry.descriptor.repo_root == *root)
        .cloned()
        .collect()
}

pub fn warm(service: &ServiceHost, pause: Duration) -> usize {
    let mut loaded = 0;
    for target in warm_targets(&service.registry().tabs_view()) {
        let view = service.registry().tabs_view();
        let listed = view.tabs.iter().any(|entry| entry.key == target.key);
        if !listed || view.active == Some(target.key) {
            continue;
        }
        if service.has_published(target.key, &target.descriptor) {
            continue;
        }
        if service.load_and_wait(target.key, &target.descriptor) {
            loaded += 1;
        }
        std::thread::sleep(pause);
    }
    loaded
}

pub fn spawn_warmer(service: Arc<ServiceHost>, grace: Duration) {
    let _ = std::thread::Builder::new()
        .name("er-tab-warmer".into())
        .spawn(move || {
            std::thread::sleep(grace);
            let loaded = warm(&service, Duration::from_millis(150));
            log::debug!("er-desktop: the warmer loaded {loaded} tab(s)");
        });
}
