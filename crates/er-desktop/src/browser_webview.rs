//! Per-tab native child webviews for the review browser.
//!
//! Loads real `http://localhost` URLs so WKWebView handles auth redirects and cookies.
//! The main window webview stays on top with a transparent browser pane.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use er_protocol::{ErError, ErErrorKind};
use er_service::front_end::TabKey;
use er_service::resolve_tab_key;

use crate::browser_children::{ChildSurfaces, ChildWebviews, PageStep, PaneBounds, TabChildren};
use crate::browser_messages::{
    annotate_message, current_document, decode_page_world, document_answer, document_token, route,
    PageState, Routed, ANNOTATION_INPUT_ISOLATED, BROWSER_RUNTIME_EVENT,
};
use crate::browser_nav::{
    normalize_address, popup_opens, same_navigation_target, AddressError, NavEvent,
};
use crate::browser_presentation::{Present, Presentation, PresentationOwner};
use crate::browser_registry::{BrowserRegistry, Sender};
use crate::state::DesktopState;
use crate::view_state::{BrowserUpdate, TabBrowserState, ViewStateHandle};
use er_protocol::{HostMessage, PageMessage, ReadyPayload, ENVELOPE_VERSION};
use serde::Deserialize;
use tauri::webview::{NewWindowResponse, PageLoadEvent, WebviewBuilder};
use tauri::{AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, State, WebviewUrl};
use url::Url;

#[derive(Default)]
pub struct BrowserWebviewState {
    annotate_by_tab: Mutex<HashMap<TabKey, bool>>,
    committed: Mutex<HashMap<TabKey, (String, Url)>>,
    popups: Mutex<HashMap<TabKey, std::time::Instant>>,
    placed: Mutex<HashMap<String, std::time::Instant>>,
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

    pub fn page_committed(&self, key: TabKey, label: &str, url: Url) {
        if let Ok(mut committed) = self.committed.lock() {
            committed.insert(key, (label.to_string(), url));
        }
    }

    pub fn committed_page(&self, key: TabKey, label: &str) -> Option<Url> {
        let committed = self.committed.lock().ok()?;
        let (child, url) = committed.get(&key)?;
        (child == label).then(|| url.clone())
    }

    pub fn popup_opens(&self, key: TabKey, url: &Url) -> bool {
        let Ok(mut popups) = self.popups.lock() else {
            return false;
        };
        let now = std::time::Instant::now();
        if !popup_opens(url, popups.get(&key).copied(), now) {
            return false;
        }
        popups.insert(key, now);
        true
    }

    pub fn placed_now(&self, label: &str) {
        if let Ok(mut placed) = self.placed.lock() {
            placed.insert(label.to_string(), std::time::Instant::now());
        }
    }

    pub fn forget_placed(&self, label: &str) {
        if let Ok(mut placed) = self.placed.lock() {
            placed.remove(label);
        }
    }

    pub fn placed_at(&self, label: &str) -> Option<std::time::Instant> {
        self.placed.lock().ok()?.get(label).copied()
    }

    pub fn forget(&self, key: TabKey) {
        if let Ok(mut committed) = self.committed.lock() {
            committed.remove(&key);
        }
        if let Ok(mut popups) = self.popups.lock() {
            popups.remove(&key);
        }
        if let Ok(mut m) = self.annotate_by_tab.lock() {
            m.remove(&key);
        }
    }
}

fn main_tauri_window(app: &AppHandle) -> Result<tauri::Window, String> {
    app.get_window("main")
        .ok_or_else(|| "main window not found".to_string())
}

pub(crate) fn tab_webview(app: &AppHandle, key: TabKey) -> Option<tauri::Webview> {
    let label = app.try_state::<BrowserRegistry>()?.label(key)?;
    app.get_webview(&label)
}

#[cfg(target_os = "macos")]
fn deliver_call(wv: &tauri::Webview, call: String) -> Result<(), String> {
    crate::browser_native::deliver_to_runtime(wv, call).map_err(|e| e.message)
}

#[cfg(not(target_os = "macos"))]
fn deliver_call(wv: &tauri::Webview, call: String) -> Result<(), String> {
    wv.eval(call).map_err(|e| e.to_string())
}

pub fn send_to_runtime(wv: &tauri::Webview, payload: &serde_json::Value) -> Result<(), String> {
    deliver_call(wv, crate::page_runtime::runtime_call(payload))
}

fn sync_annotate_mode_to_page(wv: &tauri::Webview, active: bool) -> Result<(), String> {
    send_to_runtime(wv, &annotate_message(active))
}

fn on_review_page_loaded(
    app: &AppHandle,
    wv: &tauri::Webview,
    browser_state: &BrowserWebviewState,
    key: TabKey,
    url: &Url,
) {
    announce_ready(app, wv.label(), url.as_str());
    let active = browser_state.tab_annotate_mode(key);
    let _ = sync_annotate_mode_to_page(wv, active);
}

fn sender_of(app: &AppHandle, label: &str) -> Sender {
    app.try_state::<BrowserRegistry>()
        .map_or(Sender::Unknown, |browsers| browsers.sender(label))
}

fn announce_ready(app: &AppHandle, label: &str, href: &str) {
    let sender = sender_of(app, label);
    let page = page_state(app, sender, label);
    let doc = page
        .as_ref()
        .map(|page| document_token(page.generation, page.document))
        .unwrap_or_default();
    if page.is_some() {
        if let Some(wv) = app.get_webview(label) {
            let _ = send_to_runtime(&wv, &document_answer(&doc));
        }
    }
    let ready = PageMessage::Ready {
        version: ENVELOPE_VERSION,
        doc,
        req: None,
        payload: ReadyPayload {
            href: href.to_string(),
        },
    };
    deliver(app, label, sender, page.as_ref(), Ok(ready));
}

fn page_state(app: &AppHandle, sender: Sender, label: &str) -> Option<PageState> {
    let Sender::Current { tab, generation } = sender else {
        return None;
    };
    let desktop = app.try_state::<DesktopState>()?;
    let nav = desktop.view.lock().ok()?.nav(tab);
    let committed = app
        .try_state::<BrowserWebviewState>()
        .and_then(|state| state.committed_page(tab, label));
    Some(PageState {
        generation,
        document: current_document(generation, nav.generation, nav.document),
        committed,
    })
}

pub fn receive(app: &AppHandle, label: &str, inbound: Result<PageMessage, &'static str>) {
    let sender = sender_of(app, label);
    let page = page_state(app, sender, label);
    deliver(app, label, sender, page.as_ref(), inbound);
}

fn deliver(
    app: &AppHandle,
    label: &str,
    sender: Sender,
    page: Option<&PageState>,
    inbound: Result<PageMessage, &'static str>,
) {
    match route(sender, page, inbound) {
        Routed::Drop { reason, tab, kind } => {
            log::info!(
                target: "er.browser",
                "er-desktop browser_message_dropped reason={reason} tab={} kind={}",
                tab.map_or_else(|| "-".to_string(), |tab| tab.get().to_string()),
                kind.unwrap_or("-"),
            );
        }
        Routed::Deliver { message, answer } => {
            if crate::browser_capture_app::answered(app, &message) {
                return;
            }
            if let (Some(token), Some(wv)) = (answer, app.get_webview(label)) {
                let _ = send_to_runtime(&wv, &document_answer(&token));
                if let Sender::Current { tab, .. } = sender {
                    let active = app
                        .try_state::<BrowserWebviewState>()
                        .is_some_and(|state| state.tab_annotate_mode(tab));
                    let _ = sync_annotate_mode_to_page(&wv, active);
                }
            }
            if let Err(error) = app.emit(BROWSER_RUNTIME_EVENT, &message) {
                log::warn!(target: "er.browser", "er-desktop browser_message_emit_failed error={error}");
            }
        }
    }
}

#[cfg(target_os = "macos")]
fn runtime_receiver(
    app: &AppHandle,
    label: &str,
) -> impl Fn(Option<String>, bool) + Send + 'static {
    let app = app.clone();
    let label = label.to_string();
    move |body, is_main_frame| {
        let inbound = crate::browser_messages::decode_runtime_post(body.as_deref(), is_main_frame);
        receive(&app, &label, inbound);
    }
}

#[cfg(target_os = "macos")]
fn with_runtime(
    app: &AppHandle,
    builder: WebviewBuilder<tauri::Wry>,
    label: &str,
) -> (WebviewBuilder<tauri::Wry>, bool) {
    let source = crate::page_runtime::runtime_source(crate::page_runtime::WEBKIT_TRANSPORT);
    let receiver = runtime_receiver(app, label);
    let handle = app.clone();
    let built = crate::main_thread::on_main_thread(
        crate::browser_native::on_main_thread_now(),
        |work| handle.run_on_main_thread(work).map_err(|e| e.to_string()),
        move || crate::browser_native::runtime_configuration(&source, receiver),
    )
    .and_then(|built| built)
    .and_then(|built| {
        built
            .into_configuration()
            .ok_or_else(|| "the configuration was already taken".to_string())
    });
    match built {
        Ok(configuration) => (builder.with_webview_configuration(configuration), true),
        Err(error) => {
            log::warn!(target: "er.browser", "er-desktop browser_runtime_configuration_failed label={label} error={error}");
            (builder, false)
        }
    }
}

#[cfg(not(target_os = "macos"))]
fn with_runtime(
    _: &AppHandle,
    builder: WebviewBuilder<tauri::Wry>,
    _: &str,
) -> (WebviewBuilder<tauri::Wry>, bool) {
    let source = crate::page_runtime::runtime_source(crate::page_runtime::TAURI_TRANSPORT);
    (builder.initialization_script(source), true)
}

#[cfg(target_os = "macos")]
fn attach_runtime_late(app: &AppHandle, wv: &tauri::Webview) {
    let source = crate::page_runtime::runtime_source(crate::page_runtime::WEBKIT_TRANSPORT);
    let receiver = runtime_receiver(app, wv.label());
    if let Err(error) = crate::browser_native::attach_runtime(wv, source, receiver) {
        log::warn!(target: "er.browser", "er-desktop browser_runtime_attach_failed label={} error={}", wv.label(), error.message);
    }
}

#[cfg(not(target_os = "macos"))]
fn attach_runtime_late(_: &AppHandle, _: &tauri::Webview) {}

fn committed_page(app: &AppHandle, label: &str) -> Option<Url> {
    let (key, _) = app.try_state::<BrowserRegistry>()?.tab_for_label(label)?;
    app.try_state::<BrowserWebviewState>()?
        .committed_page(key, label)
}

fn is_current_child(app: &AppHandle, label: &str) -> bool {
    app.try_state::<BrowserRegistry>()
        .is_some_and(|browsers| browsers.tab_for_label(label).is_some())
}

fn record_nav(app: &AppHandle, label: &str, event: NavEvent) {
    let Some((key, generation)) = app
        .try_state::<BrowserRegistry>()
        .and_then(|browsers| browsers.tab_for_label(label))
    else {
        return;
    };
    let Some(desktop) = app.try_state::<DesktopState>() else {
        return;
    };
    let moved = desktop
        .view
        .lock()
        .ok()
        .and_then(|mut view| view.apply_nav(key, generation, event));
    if moved.is_some() {
        desktop.session.wake();
    }
}

fn open_popup(app: &AppHandle, key: TabKey, label: &str, url: &Url) {
    let opens = app
        .try_state::<BrowserWebviewState>()
        .is_some_and(|state| state.popup_opens(key, url));
    if !opens {
        return;
    }
    if crate::os_launch::open_external_url(url.as_str()).is_ok() {
        record_nav(
            app,
            label,
            NavEvent::OpenedExternally {
                url: url.to_string(),
            },
        );
    }
}

#[cfg(target_os = "macos")]
fn watch_child(app: &AppHandle, wv: &tauri::Webview) {
    let observer = app.clone();
    let label = wv.label().to_string();
    let watched = crate::browser_native::watch(wv, move |key, value| {
        if let Some(event) = crate::browser_nav::observed_event(key, &value) {
            record_nav(&observer, &label, event);
        }
    });
    if let Err(error) = watched {
        log::warn!(target: "er.browser", "er-desktop browser_watch_failed error={}", error.message);
    }
    if let Err(error) = crate::browser_native::refuse_script_popups(wv) {
        log::warn!(target: "er.browser", "er-desktop browser_popup_policy_failed error={}", error.message);
    }
}

#[cfg(not(target_os = "macos"))]
fn watch_child(_: &AppHandle, _: &tauri::Webview) {}

#[cfg(target_os = "macos")]
fn unwatch_child(wv: &tauri::Webview) {
    crate::browser_native::unwatch(wv);
}

#[cfg(not(target_os = "macos"))]
fn unwatch_child(_: &tauri::Webview) {}

#[cfg(target_os = "macos")]
fn step_child(wv: &tauri::Webview, step: PageStep) -> Result<(), String> {
    let stepped = match step {
        PageStep::Back => crate::browser_native::go_back_now(wv),
        PageStep::Forward => crate::browser_native::go_forward_now(wv),
        PageStep::Stop => crate::browser_native::stop_now(wv),
        PageStep::Reload => return wv.reload().map_err(|e| e.to_string()),
    };
    stepped.map_err(|e| e.message)
}

#[cfg(not(target_os = "macos"))]
fn step_child(wv: &tauri::Webview, step: PageStep) -> Result<(), String> {
    let script = match step {
        PageStep::Back => "history.back()",
        PageStep::Forward => "history.forward()",
        PageStep::Stop => "window.stop()",
        PageStep::Reload => return wv.reload().map_err(|e| e.to_string()),
    };
    wv.eval(script).map_err(|e| e.to_string())
}

#[cfg(target_os = "macos")]
fn history_unobserved(_: &AppHandle, _: &str) {}

#[cfg(not(target_os = "macos"))]
fn history_unobserved(app: &AppHandle, label: &str) {
    record_nav(app, label, NavEvent::CanGoBack { can: true });
}

#[cfg(target_os = "macos")]
fn stepped_unobserved(_: &AppHandle, _: &str, _: PageStep) {}

#[cfg(not(target_os = "macos"))]
fn stepped_unobserved(app: &AppHandle, label: &str, step: PageStep) {
    if step == PageStep::Back {
        record_nav(app, label, NavEvent::CanGoForward { can: true });
    }
}

#[cfg(target_os = "macos")]
fn navigated_unobserved(_: &AppHandle, _: &str) {}

#[cfg(not(target_os = "macos"))]
fn navigated_unobserved(app: &AppHandle, label: &str) {
    record_nav(app, label, NavEvent::CanGoForward { can: false });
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

const SAFARI_WEBKIT: &str = "605.1.15";
const FALLBACK_SAFARI_VERSION: &str = "26.0";

pub fn safari_version(macos_version: Option<&str>) -> Option<String> {
    let mut parts = macos_version
        .unwrap_or_default()
        .trim()
        .split('.')
        .map(str::parse::<u32>);
    let (Some(Ok(major)), minor) = (parts.next(), parts.next()) else {
        return Some(FALLBACK_SAFARI_VERSION.to_string());
    };
    let minor = minor.and_then(Result::ok).unwrap_or(0);
    match major {
        ..=10 => None,
        11..=15 => Some(format!("{}.{minor}", major + 3)),
        26.. => Some(format!("{major}.{minor}")),
        _ => Some(FALLBACK_SAFARI_VERSION.to_string()),
    }
}

pub fn child_user_agent(macos: bool, macos_version: Option<&str>) -> Option<String> {
    if !macos {
        return None;
    }
    let version = safari_version(macos_version)?;
    Some(format!(
        "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/{SAFARI_WEBKIT} (KHTML, like Gecko) Version/{version} Safari/{SAFARI_WEBKIT}"
    ))
}

pub fn macos_product_version(system_version_plist: &str) -> Option<String> {
    let after = system_version_plist
        .split("<key>ProductVersion</key>")
        .nth(1)?;
    let value = after.split("<string>").nth(1)?.split("</string>").next()?;
    Some(value.trim().to_string())
}

fn host_user_agent() -> Option<String> {
    static AGENT: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    AGENT
        .get_or_init(|| {
            let macos = cfg!(target_os = "macos");
            if !macos {
                return None;
            }
            let plist = crate::direct::os::macos_system_version_plist();
            let version = plist.as_deref().and_then(macos_product_version);
            child_user_agent(macos, version.as_deref())
        })
        .clone()
}

pub(crate) fn child_may_navigate(url: &Url) -> bool {
    matches!(url.scheme(), "http" | "https")
}

struct AppChildren<'a>(&'a AppHandle);

impl ChildWebviews for AppChildren<'_> {
    fn url(&self, label: &str) -> Option<Option<Url>> {
        self.0.get_webview(label).map(|wv| wv.url().ok())
    }

    fn create(&self, key: TabKey, label: &str, target: Url) -> Result<(), String> {
        let window = main_tauri_window(self.0)?;
        let app_for_load = self.0.clone();
        let app_for_title = self.0.clone();
        let app_for_popup = self.0.clone();
        let popup_label = label.to_string();
        record_nav(
            self.0,
            label,
            NavEvent::Requested {
                url: target.to_string(),
            },
        );
        let builder = WebviewBuilder::new(label, WebviewUrl::External(target))
            .devtools(cfg!(debug_assertions))
            .on_navigation(child_may_navigate)
            .on_page_load(move |wv, payload| {
                if !is_current_child(&app_for_load, wv.label()) {
                    return;
                }
                let Some(state) = app_for_load.try_state::<BrowserWebviewState>() else {
                    return;
                };
                let url = payload.url().to_string();
                match payload.event() {
                    PageLoadEvent::Started => {
                        state.page_committed(key, wv.label(), payload.url().clone());
                        record_nav(&app_for_load, wv.label(), NavEvent::Committed { url });
                        history_unobserved(&app_for_load, wv.label());
                    }
                    PageLoadEvent::Finished => {
                        record_nav(&app_for_load, wv.label(), NavEvent::Finished { url });
                        on_review_page_loaded(&app_for_load, &wv, &state, key, payload.url());
                    }
                }
            })
            .on_document_title_changed(move |wv, title| {
                record_nav(
                    &app_for_title,
                    wv.label(),
                    NavEvent::Title { title: Some(title) },
                );
            })
            .on_new_window(move |url, _| {
                open_popup(&app_for_popup, key, &popup_label, &url);
                NewWindowResponse::Deny
            });
        let (mut builder, installed) = with_runtime(self.0, builder, label);
        if let Some(agent) = host_user_agent() {
            builder = builder.user_agent(&agent);
        }
        let wv = window
            .add_child(
                builder,
                LogicalPosition::new(0.0, 0.0),
                LogicalSize::new(800.0, 600.0),
            )
            .map_err(|e| e.to_string())?;
        if !installed {
            attach_runtime_late(self.0, &wv);
        }
        watch_child(self.0, &wv);
        Ok(())
    }

    fn load(&self, label: &str, target: Url) -> Result<(), String> {
        let wv = self
            .0
            .get_webview(label)
            .ok_or_else(|| "the review browser closed".to_string())?;
        record_nav(
            self.0,
            label,
            NavEvent::Requested {
                url: target.to_string(),
            },
        );
        navigated_unobserved(self.0, label);
        wv.navigate(target).map_err(|e| e.to_string())
    }

    fn place(&self, label: &str, bounds: PaneBounds) -> Result<(), String> {
        let Some(wv) = self.0.get_webview(label) else {
            return Ok(());
        };
        if let Some(state) = self.0.try_state::<BrowserWebviewState>() {
            state.placed_now(label);
        }
        wv.set_position(LogicalPosition::new(bounds.x, bounds.y))
            .map_err(|e| e.to_string())?;
        wv.set_size(LogicalSize::new(
            bounds.width.max(1.0),
            bounds.height.max(1.0),
        ))
        .map_err(|e| e.to_string())
    }

    fn show(&self, label: &str, annotate: bool) -> Result<(), String> {
        let Some(wv) = self.0.get_webview(label) else {
            return Ok(());
        };
        wv.show().map_err(|e| e.to_string())?;
        sync_annotate_mode_to_page(&wv, annotate)
    }

    fn park(&self, label: &str) {
        if let Some(wv) = self.0.get_webview(label) {
            park_native(&wv);
        }
    }

    fn close(&self, label: &str) {
        if let Some(state) = self.0.try_state::<BrowserWebviewState>() {
            state.forget_placed(label);
        }
        if let Some(wv) = self.0.get_webview(label) {
            unwatch_child(&wv);
            let _ = wv.close();
        }
    }

    fn refocus(&self) {
        refocus_main_window(self.0);
    }

    fn step(&self, label: &str, step: PageStep) -> Result<(), String> {
        let Some(wv) = self.0.get_webview(label) else {
            return Ok(());
        };
        match step {
            PageStep::Stop => record_nav(self.0, label, NavEvent::Stopped),
            PageStep::Reload => {
                if let Ok(url) = wv.url() {
                    let url = url.to_string();
                    record_nav(self.0, label, NavEvent::Requested { url });
                }
            }
            PageStep::Back | PageStep::Forward => {}
        }
        step_child(&wv, step)?;
        stepped_unobserved(self.0, label, step);
        Ok(())
    }

    fn announce(&self, label: &str) {
        let Some(wv) = self.0.get_webview(label) else {
            return;
        };
        let href = wv.url().map(String::from).unwrap_or_default();
        announce_ready(self.0, label, &href);
    }
}

struct AppPresenter<'a>(&'a AppHandle);

impl Present for AppPresenter<'_> {
    fn change(&self, change: &mut dyn FnMut(&mut Presentation)) {
        if let Some(owner) = self.0.try_state::<PresentationOwner>() {
            owner.change(change);
        }
        schedule_apply(self.0);
    }
}

pub fn schedule_apply(app: &AppHandle) {
    let Some(owner) = app.try_state::<PresentationOwner>() else {
        return;
    };
    if !owner.begin() {
        return;
    }
    let on_main = app.clone();
    if app
        .run_on_main_thread(move || apply_presentation(&on_main))
        .is_err()
    {
        owner.abandon();
    }
}

pub fn shell_page_started(app: &AppHandle) {
    if let Some(owner) = app.try_state::<PresentationOwner>() {
        owner.reset_shell();
        schedule_apply(app);
    }
}

fn apply_presentation(app: &AppHandle) {
    let Some(owner) = app.try_state::<PresentationOwner>() else {
        return;
    };
    let (Some(browsers), Some(state)) = (
        app.try_state::<BrowserRegistry>(),
        app.try_state::<BrowserWebviewState>(),
    ) else {
        owner.abandon();
        return;
    };
    let children = AppChildren(app);
    let view = app
        .try_state::<DesktopState>()
        .map(|desktop| desktop.view.clone());
    let surfaces = ChildSurfaces {
        children: &children,
        browsers: &browsers,
        state: &state,
        view: view.as_ref(),
    };
    for error in owner.apply(&surfaces) {
        eprintln!("er-desktop browser presentation: {error}");
    }
}

pub(crate) fn with_children<T>(app: &AppHandle, run: impl FnOnce(&TabChildren<'_>) -> T) -> T {
    let browser_state = app.state::<BrowserWebviewState>();
    let browsers = app.state::<BrowserRegistry>();
    let children = AppChildren(app);
    let presenter = AppPresenter(app);
    run(&TabChildren {
        children: &children,
        browsers: &browsers,
        state: &browser_state,
        presenter: &presenter,
    })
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
    fn step(&self, desktop: &DesktopState, key: TabKey, step: PageStep) -> Result<bool, ErError>;
}

impl TabWebviews for AppHandle {
    fn show(&self, view: &ViewStateHandle, key: TabKey) -> Result<(), ErError> {
        with_children(self, |children| children.show(view, key))
    }

    fn navigate(&self, view: &ViewStateHandle, key: TabKey) -> Result<(), ErError> {
        with_children(self, |children| TabWebviews::navigate(children, view, key))
    }

    fn navigate_hidden(&self, view: &ViewStateHandle, key: TabKey) -> Result<(), ErError> {
        with_children(self, |children| children.navigate_hidden(view, key))
    }

    fn sync_chrome(
        &self,
        view: &ViewStateHandle,
        key: TabKey,
        sync_annotate: bool,
    ) -> Result<(), ErError> {
        with_children(self, |children| {
            TabWebviews::sync_chrome(children, view, key, sync_annotate)
        })
    }

    fn step(&self, desktop: &DesktopState, key: TabKey, step: PageStep) -> Result<bool, ErError> {
        with_children(self, |children| children.step(desktop, key, step))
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

    fn step(&self, _: &DesktopState, _: TabKey, _: PageStep) -> Result<bool, ErError> {
        Ok(false)
    }
}

#[cfg(target_os = "macos")]
fn park_native(wv: &tauri::Webview) {
    let label = wv.label().to_string();
    let parked = wv.with_webview(move |platform| {
        if let Err(error) = crate::browser_presentation::native::park(platform) {
            eprintln!("er-desktop browser presentation: park {label}: {error}");
        }
    });
    if parked.is_err() {
        let _ = wv.hide();
    }
}

#[cfg(not(target_os = "macos"))]
fn park_native(wv: &tauri::Webview) {
    let _ = wv.set_position(LogicalPosition::new(-10_000.0, -10_000.0));
    let _ = wv.set_size(LogicalSize::new(1.0, 1.0));
    let _ = wv.hide();
}

fn refocus_main_window(app: &AppHandle) {
    if let Ok(window) = main_tauri_window(app) {
        let _ = window.set_focus();
    }
    #[cfg(target_os = "macos")]
    if let Some(shell) = app.get_webview("main") {
        let _ = shell.with_webview(|platform| {
            if let Err(error) = crate::browser_presentation::native::focus(platform) {
                eprintln!("er-desktop browser presentation: focus the shell: {error}");
            }
        });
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
        let known = app
            .try_state::<PresentationOwner>()
            .is_some_and(|owner| owner.change(|presentation| presentation.close(key)));
        if known {
            schedule_apply(&app);
        } else if let Some(wv) = app.get_webview(label) {
            unwatch_child(&wv);
            let _ = wv.close();
        }
    }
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

#[tauri::command]
pub fn browser_attach(
    app: AppHandle,
    desktop: State<'_, DesktopState>,
    url: String,
    tab: er_protocol::TabKey,
) -> Result<(), ErError> {
    with_children(&app, |children| {
        children.open_page(&desktop, &url, tab, false)
    })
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

#[tauri::command]
#[cfg_attr(
    not(target_os = "macos"),
    expect(
        clippy::unused_async,
        reason = "only macOS awaits the native focus call"
    )
)]
pub async fn browser_focus_shell(webview: tauri::Webview) -> Result<(), ErError> {
    if webview.label() != "main" {
        return Err(ErError {
            kind: ErErrorKind::Refused,
            message: "only the main shell takes the keyboard back".into(),
        });
    }
    #[cfg(target_os = "macos")]
    crate::browser_native::focus_shell(&webview).await?;
    Ok(())
}

pub fn host_message(payload: &serde_json::Value) -> Option<HostMessage> {
    let message = HostMessage::deserialize(payload).ok()?;
    message.validate().ok()?;
    Some(message)
}

pub fn shell_message(payload: &serde_json::Value) -> Option<HostMessage> {
    host_message(payload).filter(|message| !message.drives_capture())
}

// ADR 0136
pub fn reaches_page(
    message: &HostMessage,
    filtered_for: Option<&str>,
    committed: Option<&Url>,
) -> bool {
    if !message.names_page_content() {
        return true;
    }
    let filtered_for = filtered_for.and_then(|page| normalize_address(page).ok());
    match (filtered_for, committed) {
        (Some(page), Some(committed)) => page.origin() == committed.origin(),
        _ => false,
    }
}

pub fn addressed_to(message: &HostMessage, current: Option<&str>) -> bool {
    message
        .document()
        .is_none_or(|doc| current.is_some_and(|current| current == doc))
}

fn current_document_token(app: &AppHandle, label: &str) -> Option<String> {
    page_state(app, sender_of(app, label), label)
        .map(|page| document_token(page.generation, page.document))
}

// ADR 0149
#[tauri::command]
pub fn browser_host_message(
    app: AppHandle,
    webview: tauri::Webview,
    message: Option<String>,
) -> Result<(), ErError> {
    let inbound = decode_page_world(message.as_deref(), ANNOTATION_INPUT_ISOLATED);
    receive(&app, webview.label(), inbound);
    Ok(())
}

#[tauri::command]
pub fn browser_send_to_page(
    app: AppHandle,
    desktop: State<'_, DesktopState>,
    payload: serde_json::Value,
    tab: er_protocol::TabKey,
    page: Option<String>,
) -> Result<bool, ErError> {
    let Some(wv) = tab_webview(&app, tab_key(&desktop, tab)?) else {
        return Ok(false);
    };
    let Some(message) = shell_message(&payload) else {
        return Ok(false);
    };
    let committed = committed_page(&app, wv.label());
    if !reaches_page(&message, page.as_deref(), committed.as_ref())
        || !addressed_to(
            &message,
            current_document_token(&app, wv.label()).as_deref(),
        )
    {
        return Ok(false);
    }
    let payload = serde_json::to_value(&message).map_err(failed)?;
    send_to_runtime(&wv, &payload).map_err(failed)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view_state::BrowserLayout;

    #[test]
    fn markers_reach_only_the_site_they_were_saved_for() {
        let markers = HostMessage::markers("4.2", Vec::new());
        let evil = at("https://evil.test/");
        let local = at("http://localhost:5173/other");
        assert!(!reaches_page(
            &markers,
            Some("http://localhost:5173/"),
            Some(&evil)
        ));
        assert!(!reaches_page(
            &markers,
            Some("http://localhost:5173/"),
            None
        ));
        assert!(!reaches_page(&markers, None, Some(&local)));
        for saved in ["http://localhost:5173/", "localhost:5173/a"] {
            assert!(reaches_page(&markers, Some(saved), Some(&local)), "{saved}");
        }
        for message in [HostMessage::reanchor(), HostMessage::selection_cleared()] {
            assert!(reaches_page(&message, None, Some(&evil)));
        }
    }

    #[test]
    fn only_a_valid_host_message_is_sent_to_a_page() {
        for legacy in [
            serde_json::json!({ "__er_sync_pins": true, "items": [{ "text": "private" }] }),
            serde_json::json!({ "__er_show_popover": true, "text": "private" }),
            serde_json::json!({ "__er_show_composer": true }),
            serde_json::json!({ "__er_clear_pins": true }),
            serde_json::json!({ "v": 1, "kind": "markers", "doc": "4.2", "payload": { "items": [{ "id": "a", "number": 0, "locator": { "selector": "a", "frame_chain": [], "shadow_chain": [], "fingerprint": "" } }] } }),
        ] {
            assert_eq!(host_message(&legacy), None, "{legacy}");
        }
        assert_eq!(
            host_message(
                &serde_json::json!({ "v": 1, "kind": "selection_cleared", "payload": {} })
            ),
            Some(HostMessage::selection_cleared())
        );
        for capture in [
            HostMessage::prepare_capture(
                "4.2",
                "cap-1",
                3,
                None,
                er_protocol::BrowserRect {
                    left: 1.0,
                    top: 2.0,
                    width: 3.0,
                    height: 4.0,
                },
                Some(er_protocol::BrowserPoint { x: 0.0, y: 640.0 }),
            ),
            HostMessage::clear_capture("cap-1"),
        ] {
            let payload = serde_json::to_value(&capture).unwrap();
            assert_eq!(host_message(&payload), Some(capture.clone()));
            assert_eq!(
                shell_message(&payload),
                None,
                "only the host drives a capture"
            );
        }
        assert_eq!(
            shell_message(&serde_json::to_value(HostMessage::reanchor()).unwrap()),
            Some(HostMessage::reanchor())
        );
    }

    #[test]
    fn markers_reach_only_the_document_they_were_sent_for() {
        let markers = HostMessage::markers("4.2", Vec::new());
        assert!(addressed_to(&markers, Some("4.2")));
        assert!(!addressed_to(&markers, Some("4.3")));
        assert!(!addressed_to(&markers, None));
        assert!(addressed_to(&HostMessage::reanchor(), None));
        let scroll = HostMessage::scroll_to_marker("4.2", "ui-1");
        assert!(addressed_to(&scroll, Some("4.2")));
        assert!(!addressed_to(&scroll, Some("4.3")));
        assert!(reaches_page(&scroll, None, Some(&at("https://evil.test/"))));
    }

    #[test]
    fn a_new_child_inherits_no_committed_page() {
        let state = BrowserWebviewState::default();
        let key = TabKey::next();
        let url = at("http://localhost:5173/");
        state.page_committed(key, "old", url.clone());
        assert_eq!(state.committed_page(key, "old"), Some(url));
        assert_eq!(state.committed_page(key, "new"), None);
        state.forget(key);
        assert_eq!(state.committed_page(key, "old"), None);
    }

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
    fn the_child_claims_safari_on_macos_only() {
        let agent = child_user_agent(true, Some("26.1"));
        assert_eq!(
            agent.as_deref(),
            Some("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.1 Safari/605.1.15")
        );
        assert_eq!(child_user_agent(false, Some("26.1")), None);
    }

    #[test]
    fn the_safari_version_follows_the_macos_release() {
        for (macos, safari) in [
            (Some("27.0"), Some("27.0")),
            (Some("26.2.1"), Some("26.2")),
            (Some("15.6"), Some("18.6")),
            (Some("14"), Some("17.0")),
            (Some("10.15.7"), None),
            (Some("not a version"), Some("26.0")),
            (None, Some("26.0")),
        ] {
            assert_eq!(safari_version(macos).as_deref(), safari, "{macos:?}");
        }
        assert_eq!(child_user_agent(true, Some("10.15.7")), None);
    }

    #[test]
    fn the_macos_version_is_read_from_the_system_plist() {
        let plist = "<dict>\n\t<key>ProductName</key>\n\t<string>macOS</string>\n\t<key>ProductVersion</key>\n\t<string>26.1</string>\n</dict>";
        assert_eq!(macos_product_version(plist).as_deref(), Some("26.1"));
        assert_eq!(macos_product_version("<dict></dict>"), None);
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
