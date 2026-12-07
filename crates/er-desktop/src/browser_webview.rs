//! Per-tab native child webviews for the review browser.
//!
//! Loads real `http://localhost` URLs so WKWebView handles auth redirects and cookies.
//! The main window webview stays on top with a transparent browser pane; annotation
//! UI receives messages via `browser://message` events.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use er_protocol::{ErError, ErErrorKind};
use er_service::front_end::TabKey;
use er_service::resolve_tab_key;

use crate::browser_nav::{normalize_address, same_navigation_target, AddressError};
use crate::browser_registry::{webview_label, BrowserRegistry};
use crate::state::DesktopState;
use crate::view_state::{BrowserLayout, BrowserUpdate, TabBrowserState, ViewStateHandle};
use tauri::webview::{PageLoadEvent, WebviewBuilder};
use tauri::{AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, State, WebviewUrl};
use url::Url;

use crate::frame_script::{BROWSER_MESSAGE_EVENT, FRAME_SCRIPT};

#[derive(Default)]
pub struct BrowserWebviewState {
    annotate_by_tab: Mutex<HashMap<TabKey, bool>>,
}

impl BrowserWebviewState {
    pub fn set_tab_annotate_mode(&self, key: TabKey, active: bool) {
        if let Ok(mut m) = self.annotate_by_tab.lock() {
            m.insert(key, active);
        }
    }

    pub fn tab_annotate_mode(&self, key: TabKey) -> bool {
        self.annotate_by_tab
            .lock()
            .ok()
            .and_then(|m| m.get(&key).copied())
            .unwrap_or(false)
    }

    pub fn forget(&self, key: TabKey) {
        if let Ok(mut m) = self.annotate_by_tab.lock() {
            m.remove(&key);
        }
    }
}

fn main_tauri_window(app: &AppHandle) -> Result<tauri::Window, String> {
    app.get_window("main")
        .ok_or_else(|| "main window not found".to_string())
}

fn tab_webview(app: &AppHandle, key: TabKey) -> Option<tauri::Webview> {
    app.get_webview(&webview_label(key))
}

/// Push a host payload into a review page (direct API with MessageEvent fallback).
pub fn post_message_to_webview(
    wv: &tauri::Webview,
    payload: &serde_json::Value,
) -> Result<(), String> {
    let json = serde_json::to_string(payload).map_err(|e| e.to_string())?;
    let js = format!(
        "(function(){{var d={json};try{{if(typeof window.__er_receiveHostMessage==='function'){{window.__er_receiveHostMessage(d);}}else{{window.dispatchEvent(new MessageEvent('message',{{data:d}}));}}}}catch(e){{console.error('[er] host message failed',e);}}}})();"
    );
    wv.eval(js).map_err(|e| e.to_string())
}

fn sync_annotate_mode_to_page(wv: &tauri::Webview, active: bool) -> Result<(), String> {
    post_message_to_webview(wv, &serde_json::json!({ "__er_set_annotate_mode": active }))
}

/// (Re)inject the annotation frame script. `initialization_script` only runs when the
/// child webview is first created — not on later `navigate()` — so we eval on each load.
fn inject_frame_script(wv: &tauri::Webview) -> Result<(), String> {
    wv.eval(FRAME_SCRIPT).map_err(|e| e.to_string())
}

fn on_review_page_loaded(
    app: &AppHandle,
    wv: &tauri::Webview,
    browser_state: &BrowserWebviewState,
    key: TabKey,
) {
    if inject_frame_script(wv).is_err() {
        return;
    }
    let active = browser_state.tab_annotate_mode(key);
    let _ = sync_annotate_mode_to_page(wv, active);
    // Frame script reports __er_ready via IPC; emit from host too so the UI
    // becomes ready even when invoke is slow or the page is still settling.
    let _ = app.emit(
        BROWSER_MESSAGE_EVENT,
        serde_json::json!({ "__er_ready": true, "__er_host_inject": true }),
    );
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpenStep {
    Create(Url),
    Navigate(Url),
    Show,
}

pub fn open_step(
    child: Option<Option<&Url>>,
    url: &str,
    navigate: bool,
) -> Result<OpenStep, AddressError> {
    if child.is_some() && !navigate {
        return Ok(OpenStep::Show);
    }
    let target = normalize_address(url)?;
    Ok(match child {
        None => OpenStep::Create(target),
        Some(Some(current)) if same_navigation_target(current, &target) => OpenStep::Show,
        Some(_) => OpenStep::Navigate(target),
    })
}

pub(crate) fn invalid_address(error: &AddressError) -> ErError {
    ErError {
        kind: ErErrorKind::Invalid,
        message: error.to_string(),
    }
}

fn create_tab_webview(
    app: &AppHandle,
    browsers: &BrowserRegistry,
    key: TabKey,
    target: Url,
) -> Result<tauri::Webview, String> {
    let window = main_tauri_window(app)?;
    let label = browsers.entry(key).label;
    let app_for_load = app.clone();

    let builder = WebviewBuilder::new(label, WebviewUrl::External(target))
        .initialization_script(FRAME_SCRIPT)
        .devtools(cfg!(debug_assertions))
        .on_page_load(move |wv, payload| {
            if payload.event() != PageLoadEvent::Finished {
                return;
            }
            if let Some(state) = app_for_load.try_state::<BrowserWebviewState>() {
                on_review_page_loaded(&app_for_load, &wv, &state, key);
            }
        });

    let wv = window
        .add_child(
            builder,
            LogicalPosition::new(0.0, 0.0),
            LogicalSize::new(800.0, 600.0),
        )
        .map_err(|e| e.to_string())?;

    browsers.bump(key);
    Ok(wv)
}

fn open_tab_webview(
    app: &AppHandle,
    browsers: &BrowserRegistry,
    key: TabKey,
    url: &str,
    navigate: bool,
) -> Result<tauri::Webview, ErError> {
    let child = tab_webview(app, key);
    let current = child.as_ref().and_then(|wv| wv.url().ok());
    let step = open_step(child.as_ref().map(|_| current.as_ref()), url, navigate)
        .map_err(|e| invalid_address(&e))?;
    match (step, child) {
        (OpenStep::Show, Some(wv)) => Ok(wv),
        (OpenStep::Navigate(target), Some(wv)) => {
            wv.navigate(target).map_err(failed)?;
            Ok(wv)
        }
        (OpenStep::Create(target) | OpenStep::Navigate(target), _) => {
            create_tab_webview(app, browsers, key, target).map_err(failed)
        }
        (OpenStep::Show, None) => Err(failed("the tab has no review browser to show")),
    }
}

fn navigate_hidden_webview(
    app: &AppHandle,
    view: &ViewStateHandle,
    key: TabKey,
) -> Result<(), ErError> {
    let Some(wv) = tab_webview(app, key) else {
        return Ok(());
    };
    let browser = tab_browser(view, key).map_err(failed)?;
    let url = browser.url.trim();
    if url.is_empty() || url == "about:blank" {
        return Ok(());
    }
    let current = wv.url().ok();
    let step = open_step(Some(current.as_ref()), url, true).map_err(|e| invalid_address(&e))?;
    if let OpenStep::Navigate(target) = step {
        wv.navigate(target).map_err(failed)?;
    }
    Ok(())
}

fn reveal_tab_webview(
    app: &AppHandle,
    browser_state: &BrowserWebviewState,
    browsers: &BrowserRegistry,
    key: TabKey,
    wv: &tauri::Webview,
) -> Result<(), String> {
    show_tab_webview(app, browsers, key)?;
    let active = browser_state.tab_annotate_mode(key);
    sync_annotate_mode_to_page(wv, active)?;
    Ok(())
}

/// The browser state of the tab `key` names, copied out so no lock is held
/// while the webview is driven. Takes the view lock; the caller must not hold
/// it.
pub fn tab_browser(view: &ViewStateHandle, key: TabKey) -> Result<TabBrowserState, String> {
    let view = view.lock().map_err(|e| e.to_string())?;
    Ok(view.browser(key))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WebviewStep {
    Navigate,
    Show,
    SyncChrome { annotate: bool },
    Nothing,
}

pub fn webview_step(update: &BrowserUpdate, navigate: bool) -> WebviewStep {
    if navigate {
        return WebviewStep::Navigate;
    }
    if update.layout.is_some() {
        return WebviewStep::Show;
    }
    if update.url.is_some() {
        return WebviewStep::Nothing;
    }
    WebviewStep::SyncChrome {
        annotate: update.annotate.is_some(),
    }
}

pub trait TabWebviews {
    fn show(&self, view: &ViewStateHandle, key: TabKey) -> Result<(), ErError>;
    fn navigate(&self, view: &ViewStateHandle, key: TabKey) -> Result<(), ErError>;
    fn navigate_hidden(&self, view: &ViewStateHandle, key: TabKey) -> Result<(), ErError>;
    fn sync_chrome(
        &self,
        view: &ViewStateHandle,
        key: TabKey,
        sync_annotate: bool,
    ) -> Result<(), ErError>;
}

impl TabWebviews for AppHandle {
    fn show(&self, view: &ViewStateHandle, key: TabKey) -> Result<(), ErError> {
        let browser_state = self.state::<BrowserWebviewState>();
        let browsers = self.state::<BrowserRegistry>();
        open_tab_browser(self, &browser_state, &browsers, view, key, false)
    }

    fn navigate(&self, view: &ViewStateHandle, key: TabKey) -> Result<(), ErError> {
        let browser_state = self.state::<BrowserWebviewState>();
        let browsers = self.state::<BrowserRegistry>();
        open_tab_browser(self, &browser_state, &browsers, view, key, true)
    }

    fn navigate_hidden(&self, view: &ViewStateHandle, key: TabKey) -> Result<(), ErError> {
        navigate_hidden_webview(self, view, key)
    }

    fn sync_chrome(
        &self,
        view: &ViewStateHandle,
        key: TabKey,
        sync_annotate: bool,
    ) -> Result<(), ErError> {
        let browser_state = self.state::<BrowserWebviewState>();
        let browsers = self.state::<BrowserRegistry>();
        sync_tab_browser_chrome(self, &browser_state, &browsers, view, key, sync_annotate)
            .map_err(failed)
    }
}

#[cfg(test)]
pub struct NoWebviews;

#[cfg(test)]
impl TabWebviews for NoWebviews {
    fn show(&self, _: &ViewStateHandle, _: TabKey) -> Result<(), ErError> {
        Ok(())
    }

    fn navigate(&self, _: &ViewStateHandle, _: TabKey) -> Result<(), ErError> {
        Ok(())
    }

    fn navigate_hidden(&self, _: &ViewStateHandle, _: TabKey) -> Result<(), ErError> {
        Ok(())
    }

    fn sync_chrome(&self, _: &ViewStateHandle, _: TabKey, _: bool) -> Result<(), ErError> {
        Ok(())
    }
}

/// Annotate / tooltips / split-ratio updates — never reload the page.
pub fn sync_tab_browser_chrome(
    app: &AppHandle,
    browser_state: &BrowserWebviewState,
    browsers: &BrowserRegistry,
    view: &ViewStateHandle,
    key: TabKey,
    sync_annotate: bool,
) -> Result<(), String> {
    let browser = tab_browser(view, key)?;
    if browser.layout == BrowserLayout::Hidden {
        return Ok(());
    }
    browser_state.set_tab_annotate_mode(key, browser.annotate_mode);
    let url = browser.url.trim();
    if url.is_empty() || url == "about:blank" {
        return Ok(());
    }
    show_tab_webview(app, browsers, key)?;
    if sync_annotate {
        if let Some(wv) = tab_webview(app, key) {
            sync_annotate_mode_to_page(&wv, browser.annotate_mode)?;
        }
    }
    Ok(())
}

/// Move a child webview off-screen and shrink it so a stale `hide()` cannot keep
/// intercepting clicks or keyboard focus over the main UI.
fn park_tab_webview(wv: &tauri::Webview) {
    let _ = wv.set_position(LogicalPosition::new(-10_000.0, -10_000.0));
    let _ = wv.set_size(LogicalSize::new(1.0, 1.0));
    let _ = wv.hide();
}

fn refocus_main_window(app: &AppHandle) {
    if let Ok(window) = main_tauri_window(app) {
        let _ = window.set_focus();
    }
}

pub fn hide_all_webviews(app: &AppHandle, browsers: &BrowserRegistry) {
    for key in browsers.keys() {
        if let Some(wv) = tab_webview(app, key) {
            park_tab_webview(&wv);
        }
    }
    refocus_main_window(app);
}

pub fn reset_all_tab_webviews(app: &AppHandle, browsers: &BrowserRegistry) {
    for key in browsers.keys() {
        destroy_tab_webview(app, key);
    }
}

pub fn show_tab_webview(
    app: &AppHandle,
    browsers: &BrowserRegistry,
    key: TabKey,
) -> Result<(), String> {
    hide_all_webviews(app, browsers);
    if let Some(wv) = tab_webview(app, key) {
        wv.show().map_err(|e| e.to_string())?;
    }
    Ok(())
}

pub fn destroy_tab_webview(app: &AppHandle, key: TabKey) {
    if let Some(wv) = tab_webview(app, key) {
        let _ = wv.close();
    }
}

pub fn child_closer(app: Arc<Mutex<Option<AppHandle>>>) -> impl Fn(TabKey, &str) + Send + 'static {
    move |key, label| {
        let Some(app) = app.lock().ok().and_then(|handle| handle.clone()) else {
            return;
        };
        if let Some(state) = app.try_state::<BrowserWebviewState>() {
            state.forget(key);
        }
        if let Some(wv) = app.get_webview(label) {
            let _ = wv.close();
        }
    }
}

pub fn open_tab_browser(
    app: &AppHandle,
    browser_state: &BrowserWebviewState,
    browsers: &BrowserRegistry,
    view: &ViewStateHandle,
    key: TabKey,
    navigate: bool,
) -> Result<(), ErError> {
    hide_all_webviews(app, browsers);
    let browser = tab_browser(view, key).map_err(failed)?;
    if browser.layout == BrowserLayout::Hidden {
        return Ok(());
    }
    let url = browser.url.trim();
    if url.is_empty() || url == "about:blank" {
        return Ok(());
    }
    browser_state.set_tab_annotate_mode(key, browser.annotate_mode);
    let wv = open_tab_webview(app, browsers, key, url, navigate)?;
    reveal_tab_webview(app, browser_state, browsers, key, &wv).map_err(failed)
}

fn failed(message: impl std::fmt::Display) -> ErError {
    ErError {
        kind: ErErrorKind::Internal,
        message: message.to_string(),
    }
}

pub(crate) fn tab_key(desktop: &DesktopState, tab: er_protocol::TabKey) -> Result<TabKey, ErError> {
    resolve_tab_key(&desktop.service.registry().tabs_view(), tab)
}

pub(crate) fn still_open(
    desktop: &DesktopState,
    browsers: &BrowserRegistry,
    browser_state: &BrowserWebviewState,
    key: TabKey,
    tab: er_protocol::TabKey,
    destroy: impl FnOnce(TabKey),
) -> Result<TabKey, ErError> {
    tab_key(desktop, tab).inspect_err(|_| {
        destroy(key);
        browsers.remove(key);
        browser_state.forget(key);
    })
}

fn open_tab_page(
    app: &AppHandle,
    desktop: &DesktopState,
    browser_state: &BrowserWebviewState,
    browsers: &BrowserRegistry,
    url: &str,
    tab: er_protocol::TabKey,
    navigate: bool,
) -> Result<(), ErError> {
    let key = tab_key(desktop, tab)?;
    let wv = open_tab_webview(app, browsers, key, url, navigate)?;
    still_open(desktop, browsers, browser_state, key, tab, |key| {
        destroy_tab_webview(app, key);
    })?;
    reveal_tab_webview(app, browser_state, browsers, key, &wv).map_err(failed)
}

#[tauri::command]
pub fn browser_ensure(
    app: AppHandle,
    desktop: State<'_, DesktopState>,
    browser_state: State<'_, BrowserWebviewState>,
    browsers: State<'_, BrowserRegistry>,
    url: String,
    tab: er_protocol::TabKey,
) -> Result<(), ErError> {
    open_tab_page(&app, &desktop, &browser_state, &browsers, &url, tab, false)
}

/// Tear down all review child webviews before showing a Svelte modal. `hide()` alone
/// is not always enough on macOS — destroyed webviews cannot intercept clicks.
#[tauri::command]
pub fn browser_suspend_for_overlay(
    app: AppHandle,
    browsers: State<'_, BrowserRegistry>,
) -> Result<(), ErError> {
    reset_all_tab_webviews(&app, &browsers);
    refocus_main_window(&app);
    Ok(())
}

#[tauri::command]
pub fn browser_hide(
    app: AppHandle,
    desktop: State<'_, DesktopState>,
    browsers: State<'_, BrowserRegistry>,
    tab: Option<er_protocol::TabKey>,
) -> Result<(), ErError> {
    let Some(tab) = tab else {
        hide_all_webviews(&app, &browsers);
        return Ok(());
    };
    if let Some(wv) = tab_webview(&app, tab_key(&desktop, tab)?) {
        park_tab_webview(&wv);
    }
    refocus_main_window(&app);
    Ok(())
}

#[tauri::command]
pub fn browser_set_bounds(
    app: AppHandle,
    desktop: State<'_, DesktopState>,
    tab: er_protocol::TabKey,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
) -> Result<(), ErError> {
    let Some(wv) = tab_webview(&app, tab_key(&desktop, tab)?) else {
        return Ok(());
    };
    wv.set_position(LogicalPosition::new(x, y))
        .map_err(failed)?;
    wv.set_size(LogicalSize::new(width.max(1.0), height.max(1.0)))
        .map_err(failed)?;
    Ok(())
}

#[tauri::command]
pub fn browser_navigate(
    app: AppHandle,
    desktop: State<'_, DesktopState>,
    browser_state: State<'_, BrowserWebviewState>,
    browsers: State<'_, BrowserRegistry>,
    url: String,
    tab: er_protocol::TabKey,
) -> Result<(), ErError> {
    open_tab_page(&app, &desktop, &browser_state, &browsers, &url, tab, true)
}

#[tauri::command]
pub fn browser_set_annotate_mode(
    app: AppHandle,
    desktop: State<'_, DesktopState>,
    browser_state: State<'_, BrowserWebviewState>,
    active: bool,
    tab: er_protocol::TabKey,
) -> Result<(), ErError> {
    let key = tab_key(&desktop, tab)?;
    browser_state.set_tab_annotate_mode(key, active);
    let Some(wv) = tab_webview(&app, key) else {
        return Ok(());
    };
    sync_annotate_mode_to_page(&wv, active).map_err(failed)
}

/// Called from the injected content script on a review browser page.
#[tauri::command]
pub fn browser_host_message(app: AppHandle, payload: serde_json::Value) -> Result<(), ErError> {
    app.emit(BROWSER_MESSAGE_EVENT, payload).map_err(failed)
}

#[tauri::command]
pub fn browser_reload(
    app: AppHandle,
    desktop: State<'_, DesktopState>,
    tab: er_protocol::TabKey,
) -> Result<(), ErError> {
    let Some(wv) = tab_webview(&app, tab_key(&desktop, tab)?) else {
        return Ok(());
    };
    wv.reload().map_err(failed)
}

#[tauri::command]
pub fn browser_send_to_page(
    app: AppHandle,
    desktop: State<'_, DesktopState>,
    payload: serde_json::Value,
    tab: er_protocol::TabKey,
) -> Result<(), ErError> {
    let Some(wv) = tab_webview(&app, tab_key(&desktop, tab)?) else {
        return Ok(());
    };
    post_message_to_webview(&wv, &payload).map_err(failed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn browser_webview_uses_the_view_state() {
        let (first, second) = (TabKey::next(), TabKey::next());
        let view = ViewStateHandle::default();
        {
            let mut v = view.lock().unwrap();
            let browser = v.browser_mut(second);
            browser.url = "http://localhost:5173/".to_string();
            browser.layout = BrowserLayout::Split;
        }

        let selected = tab_browser(&view, second).unwrap();
        assert_eq!(selected.url, "http://localhost:5173/");
        assert_eq!(selected.layout, BrowserLayout::Split);
        assert_eq!(
            tab_browser(&view, first).unwrap(),
            TabBrowserState::default()
        );
    }

    #[test]
    fn the_webview_label_is_built_from_the_tab_key() {
        let key = TabKey::next();
        assert_eq!(webview_label(key), format!("review-browser-{}", key.get()));
    }

    fn at(raw: &str) -> Url {
        normalize_address(raw).unwrap_or_else(|e| panic!("{raw}: {e}"))
    }

    #[test]
    fn a_tab_switch_shows_its_existing_child_and_never_navigates() {
        let current = at("localhost:5173/a");
        for saved in [
            "localhost:5173/a",
            "localhost:3000/b",
            "localhost:5173/a#x",
            "javascript:alert(1)",
            "not a url",
        ] {
            assert_eq!(
                open_step(Some(Some(&current)), saved, false),
                Ok(OpenStep::Show),
                "{saved}"
            );
        }
        assert_eq!(
            open_step(Some(None), "localhost:5173/a", false),
            Ok(OpenStep::Show)
        );
    }

    #[test]
    fn a_tab_with_no_child_creates_one_at_its_url() {
        let target = at("localhost:5173/a");
        for navigate in [false, true] {
            assert_eq!(
                open_step(None, "localhost:5173/a", navigate),
                Ok(OpenStep::Create(target.clone()))
            );
        }
        assert_eq!(
            open_step(None, "ftp://x", false),
            Err(AddressError::UnsupportedScheme("ftp".into()))
        );
    }

    #[test]
    fn a_navigation_moves_an_existing_child_only_to_another_target() {
        let current = at("localhost:5173/a");
        assert_eq!(
            open_step(Some(Some(&current)), "http://LOCALHOST:5173/a", true),
            Ok(OpenStep::Show)
        );
        for target in [
            "localhost:3000/a",
            "localhost:5173/a#x",
            "localhost:5173/a?q",
        ] {
            assert_eq!(
                open_step(Some(Some(&current)), target, true),
                Ok(OpenStep::Navigate(at(target))),
                "{target}"
            );
        }
        assert_eq!(
            open_step(Some(None), "localhost:5173/a", true),
            Ok(OpenStep::Navigate(current.clone()))
        );
        assert_eq!(
            open_step(Some(Some(&current)), "how do I center a div", true),
            Err(AddressError::Invalid("how do I center a div".into()))
        );
    }

    #[test]
    fn a_bad_address_answers_invalid() {
        let error = invalid_address(&AddressError::UnsupportedScheme("ftp".into()));
        assert_eq!(error.kind, ErErrorKind::Invalid);
    }

    #[test]
    fn only_a_navigate_asks_the_webview_to_navigate() {
        let layout = BrowserUpdate {
            layout: Some("split".into()),
            ..BrowserUpdate::default()
        };
        assert_eq!(webview_step(&layout, false), WebviewStep::Show);
        assert_eq!(webview_step(&layout, true), WebviewStep::Navigate);
        let url = BrowserUpdate {
            url: Some("http://localhost:5173/".into()),
            ..BrowserUpdate::default()
        };
        assert_eq!(webview_step(&url, false), WebviewStep::Nothing);
        let annotate = BrowserUpdate {
            annotate: Some(true),
            ..BrowserUpdate::default()
        };
        assert_eq!(
            webview_step(&annotate, false),
            WebviewStep::SyncChrome { annotate: true }
        );
    }
}
