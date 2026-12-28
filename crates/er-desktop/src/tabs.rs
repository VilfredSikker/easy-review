pub use er_service::front_end::tabs_record::TabDescriptor;
#[cfg(test)]
use er_service::test_support::er_store;
#[cfg(test)]
pub use er_store::kinds::tabs_record::{load_tabs, save_tabs, TabsFile};

use crate::view_state::{BrowserLayout, DesktopViewState};

mod follow;
mod load;
#[cfg(test)]
pub(crate) use follow::follow_tabs;
pub use follow::{follow_browsers, follow_service, follow_terminals, prune, restore};
pub use load::{load_active, spawn_warmer, warm};

const BROWSER_URL_KEY: &str = "browser_url";
const BROWSER_LAYOUT_KEY: &str = "browser_layout";

// ADR 0181
pub fn apply_descriptor_browser(
    view: &mut DesktopViewState,
    key: er_service::front_end::TabKey,
    d: &TabDescriptor,
) {
    let browser = view.browser_mut(key);
    let saved = |key: &str| d.extra.get(key).and_then(serde_json::Value::as_str);
    if let Some(url) = saved(BROWSER_URL_KEY) {
        browser.url = url.to_string();
    }
    if let Some(layout) = saved(BROWSER_LAYOUT_KEY) {
        browser.layout = BrowserLayout::from_label(layout);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use er_service::test_support::er_store;

    #[test]
    fn the_browser_keys_restore_under_their_saved_names() {
        let saved: TabDescriptor = serde_json::from_value(serde_json::json!({
            "kind": "remote_pr",
            "repo_root": "",
            "pr_owner": "octo",
            "pr_repo": "cat",
            "pr_number": 42,
            "browser_url": "http://localhost:5173/review",
            "browser_layout": "split"
        }))
        .expect("descriptor");
        let key = er_service::front_end::TabKey::next();
        let mut view = DesktopViewState::default();
        apply_descriptor_browser(&mut view, key, &saved);
        let browser = view.browser(key);
        assert_eq!(browser.url, "http://localhost:5173/review");
        assert_eq!(browser.layout, BrowserLayout::Split);
    }

    #[test]
    fn a_tabs_file_from_before_the_view_state_restores_url_and_layout() {
        let storage = tempfile::tempdir().expect("tempdir");
        er_store::root::with_test_storage_root(storage.path(), || {
            let path = er_store::layout::app_path::<TabsFile>().expect("tabs path");
            std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
            std::fs::write(
                &path,
                include_str!("../tests/fixtures/tabs-before-view-state.json"),
            )
            .expect("write fixture");

            let file = load_tabs().expect("the old file still loads");
            assert_eq!(file.tabs[0].pr_number, Some(42));
            let key = er_service::front_end::TabKey::next();
            let mut view = DesktopViewState::default();
            apply_descriptor_browser(&mut view, key, &file.tabs[0]);
            let browser = view.browser(key);
            assert_eq!(browser.url, "http://localhost:5173/review");
            assert_eq!(browser.layout, BrowserLayout::Split);
        });
    }
}
