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

use crate::browser_registry::{webview_label, BrowserRegistry};
use crate::state::DesktopState;
use crate::view_state::{BrowserLayout, BrowserUpdate, TabBrowserState, ViewStateHandle};
use tauri::webview::{PageLoadEvent, WebviewBuilder};
use tauri::{AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, State, Url, WebviewUrl};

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

fn parse_nav_url(url: &str) -> Result<Url, String> {
    let trimmed = url.trim();
    if trimmed.is_empty() || trimmed == "about:blank" {
        return Err("blank URL".to_string());
    }
    let with_scheme = if trimmed.contains("://") {
        trimmed.to_string()
    } else {
        format!("http://{trimmed}")
    };
    Url::parse(&with_scheme).map_err(|e| e.to_string())
}

/// Strip `erp://` / `erps://` proxy schemes (matches desktop `fromProxyUrl`).
fn from_proxy_url(url: &str) -> String {
    if let Some(rest) = url.strip_prefix("erps://") {
        return format!("https://{rest}");
    }
    if let Some(rest) = url.strip_prefix("erp://") {
        return format!("http://{rest}");
    }
    url.to_string()
}

/// Same page identity as desktop `canonicalizeBrowserUrl` (hash excluded).
pub fn browser_urls_equivalent(a: &str, b: &str) -> bool {
    fn canon(raw: &str) -> Option<String> {
        let real = from_proxy_url(raw.trim());
        if real.is_empty() || real == "about:blank" {
            return Some(real);
        }
        let with_scheme = if real.contains("://") {
            real
        } else {
            format!("http://{real}")
        };
        let u = Url::parse(&with_scheme).ok()?;
        let pathname = if u.path().is_empty() {
            "/".to_string()
        } else {
            u.path().to_string()
        };
        let host = u.host_str().unwrap_or("").to_lowercase();
        Some(format!(
            "{}://{}{}{}",
            u.scheme().to_lowercase(),
            host,
            pathname,
            u.query().map(|q| format!("?{q}")).unwrap_or_default()
        ))
    }
    match (canon(a), canon(b)) {
        (Some(x), Some(y)) => x == y,
        _ => a.trim() == b.trim(),
    }
}

fn webview_current_url(wv: &tauri::Webview) -> Option<String> {
    wv.url().ok().map(|u| u.to_string())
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

fn ensure_tab_webview(
    app: &AppHandle,
    browsers: &BrowserRegistry,
    key: TabKey,
    url: &str,
) -> Result<(tauri::Webview, bool), String> {
    if let Some(wv) = tab_webview(app, key) {
        return Ok((wv, false));
    }

    let parsed = parse_nav_url(url)?;
    let window = main_tauri_window(app)?;
    let label = browsers.entry(key).label;
    let app_for_load = app.clone();

    let builder = WebviewBuilder::new(label, WebviewUrl::External(parsed))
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
    Ok((wv, true))
}

fn finish_browser_navigate(
    app: &AppHandle,
    browser_state: &BrowserWebviewState,
    browsers: &BrowserRegistry,
    key: TabKey,
    wv: &tauri::Webview,
    url: &str,
    newly_created: bool,
) -> Result<(), String> {
    if !newly_created {
        let should_navigate = webview_current_url(wv)
            .map(|current| !browser_urls_equivalent(&current, url))
            .unwrap_or(true);
        if should_navigate {
            let parsed = parse_nav_url(url)?;
            wv.navigate(parsed).map_err(|e| e.to_string())?;
        }
    }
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

/// What an `update_tab_browser` asks of the webview: a layout change or a
/// navigation shows the page, and a write of only the other fields syncs the
/// chrome (with the annotate flag when that is what changed). A URL saved
/// without navigating drives nothing.
pub fn webview_step(update: &BrowserUpdate, navigate: bool) -> (bool, Option<bool>) {
    if update.layout.is_some() || navigate {
        return (true, None);
    }
    let sync = update.url.is_none().then_some(update.annotate.is_some());
    (false, sync)
}

pub trait TabWebviews {
    fn show(&self, view: &ViewStateHandle, key: TabKey) -> Result<(), String>;
    fn sync_chrome(
        &self,
        view: &ViewStateHandle,
        key: TabKey,
        sync_annotate: bool,
    ) -> Result<(), String>;
}

impl TabWebviews for AppHandle {
    fn show(&self, view: &ViewStateHandle, key: TabKey) -> Result<(), String> {
        let browser_state = self.state::<BrowserWebviewState>();
        let browsers = self.state::<BrowserRegistry>();
        on_tab_selected(self, &browser_state, &browsers, view, key)
    }

    fn sync_chrome(
        &self,
        view: &ViewStateHandle,
        key: TabKey,
        sync_annotate: bool,
    ) -> Result<(), String> {
        let browser_state = self.state::<BrowserWebviewState>();
        let browsers = self.state::<BrowserRegistry>();
        sync_tab_browser_chrome(self, &browser_state, &browsers, view, key, sync_annotate)
    }
}

#[cfg(test)]
pub struct NoWebviews;

#[cfg(test)]
impl TabWebviews for NoWebviews {
    fn show(&self, _: &ViewStateHandle, _: TabKey) -> Result<(), String> {
        Ok(())
    }

    fn sync_chrome(&self, _: &ViewStateHandle, _: TabKey, _: bool) -> Result<(), String> {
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

pub fn on_tab_selected(
    app: &AppHandle,
    browser_state: &BrowserWebviewState,
    browsers: &BrowserRegistry,
    view: &ViewStateHandle,
    key: TabKey,
) -> Result<(), String> {
    hide_all_webviews(app, browsers);
    let browser = tab_browser(view, key)?;
    if browser.layout == BrowserLayout::Hidden {
        return Ok(());
    }
    let url = browser.url.trim();
    if url.is_empty() || url == "about:blank" {
        return Ok(());
    }
    browser_state.set_tab_annotate_mode(key, browser.annotate_mode);
    let (wv, newly_created) = ensure_tab_webview(app, browsers, key, url)?;
    finish_browser_navigate(app, browser_state, browsers, key, &wv, url, newly_created)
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
) -> Result<(), ErError> {
    let key = tab_key(desktop, tab)?;
    let (wv, newly_created) = ensure_tab_webview(app, browsers, key, url).map_err(failed)?;
    still_open(desktop, browsers, browser_state, key, tab, |key| {
        destroy_tab_webview(app, key);
    })?;
    finish_browser_navigate(app, browser_state, browsers, key, &wv, url, newly_created)
        .map_err(failed)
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
    open_tab_page(&app, &desktop, &browser_state, &browsers, &url, tab)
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
    open_tab_page(&app, &desktop, &browser_state, &browsers, &url, tab)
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
    fn parse_nav_url_adds_http_scheme() {
        let u = parse_nav_url("localhost:5173/foo").unwrap();
        assert_eq!(u.scheme(), "http");
        assert_eq!(u.host_str(), Some("localhost"));
        assert_eq!(u.port(), Some(5173));
    }

    #[test]
    fn the_webview_label_is_built_from_the_tab_key() {
        let key = TabKey::next();
        assert_eq!(webview_label(key), format!("review-browser-{}", key.get()));
    }

    #[test]
    fn browser_urls_equivalent_normalizes_host_and_path() {
        assert!(browser_urls_equivalent(
            "http://localhost:5173",
            "http://localhost:5173/"
        ));
        assert!(!browser_urls_equivalent(
            "http://localhost:5173/foo",
            "http://localhost:5173/foo?x=1"
        ));
        assert!(browser_urls_equivalent(
            "http://localhost:5173/foo#bar",
            "http://localhost:5173/foo#baz"
        ));
    }
}
