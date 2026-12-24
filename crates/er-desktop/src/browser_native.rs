use er_protocol::{ErError, ErErrorKind};
use tauri::AppHandle;
use tauri::Manager;

const FIXTURE_LABEL: &str = "parking-proof";
const WORLD_LABEL: &str = "content-world-proof";
const WORLD_NAME: &str = "er-annotation";
const HANDLER_NAME: &str = "erAnnotation";
const NAV_LABEL: &str = "navigation-proof";
const INBOX_CAP: usize = 200;
const NAV_CAP: usize = 500;
const SNAPSHOT_WAIT: std::time::Duration = std::time::Duration::from_secs(10);
const OBSERVED_KEYS: [&str; 6] = [
    "URL",
    "title",
    "loading",
    "canGoBack",
    "canGoForward",
    "estimatedProgress",
];

const PROBE_RUNTIME: &str = r#"(() => {
  const post = (message) => window.webkit.messageHandlers.erAnnotation.postMessage(JSON.stringify(message));
  const docId = crypto.randomUUID ? crypto.randomUUID() : String(Math.random()).slice(2);
  let outline = null;
  const draw = (selector) => {
    const target = document.querySelector(selector);
    if (outline) outline.remove();
    outline = null;
    if (!target) return post({type: 'outlined', selector, found: false});
    const rect = target.getBoundingClientRect();
    const box = {left: rect.left - 2, top: rect.top - 2, width: rect.width + 4, height: rect.height + 4};
    outline = document.createElement('div');
    outline.style.cssText = `position:fixed;left:${box.left}px;top:${box.top}px;width:${box.width}px;height:${box.height}px;border:2px solid rgb(255,0,255);box-sizing:border-box;pointer-events:none;z-index:2147483647`;
    document.documentElement.appendChild(outline);
    post({type: 'outlined', selector, found: true, box, innerWidth, innerHeight, devicePixelRatio});
  };
  window.__erRuntime = {
    receive(message) {
      if (message && message.type === 'ping') post({type: 'pong', docId, id: message.id ?? null});
      if (message && message.type === 'outline') draw(String(message.selector));
    },
  };
  document.addEventListener('click', (event) => post({
    type: 'click',
    trusted: event.isTrusted,
    tag: event.target && event.target.tagName ? event.target.tagName.toLowerCase() : null,
    pageGlobal: typeof window.__er_injected,
  }), true);
  post({type: 'hello', href: location.href, docId});
})();"#;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Variant {
    HideOnly,
    HideAndResign,
    Detach,
}

impl std::str::FromStr for Variant {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "HideOnly" => Ok(Self::HideOnly),
            "HideAndResign" => Ok(Self::HideAndResign),
            "Detach" => Ok(Self::Detach),
            _ => Err("variant must be HideOnly, HideAndResign or Detach".into()),
        }
    }
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Observation {
    label: String,
    native_identity: String,
    parked: bool,
    hidden: bool,
    attached: bool,
}

fn error(kind: ErErrorKind, message: impl std::fmt::Display) -> ErError {
    ErError {
        kind,
        message: message.to_string(),
    }
}

fn fixture_url(value: &str) -> Result<tauri::Url, String> {
    let url = tauri::Url::parse(value).map_err(|e| e.to_string())?;
    if url.scheme() != "http"
        || !matches!(url.host_str(), Some("localhost" | "127.0.0.1"))
        || !matches!(url.port(), Some(5173 | 3000))
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err("fixtureUrl must be an http loopback URL on port 5173 or 3000".into());
    }
    Ok(url)
}

fn loopback_url(value: &str) -> Result<tauri::Url, String> {
    let url = tauri::Url::parse(value).map_err(|e| e.to_string())?;
    if url.scheme() != "http"
        || !matches!(url.host_str(), Some("localhost" | "127.0.0.1"))
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err("url must be an http loopback URL on localhost or 127.0.0.1".into());
    }
    Ok(url)
}

async fn native<T: Send + 'static>(
    view: &tauri::Webview,
    work: impl FnOnce(tauri::webview::PlatformWebview) -> Result<T, String> + Send + 'static,
) -> Result<T, ErError> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    view.with_webview(move |platform| {
        let _ = tx.send(work(platform));
    })
    .map_err(|e| error(ErErrorKind::Internal, e))?;
    rx.await
        .map_err(|e| {
            error(
                ErErrorKind::Internal,
                format!("native callback did not complete: {e}"),
            )
        })?
        .map_err(|e| error(ErErrorKind::Internal, e))
}

#[tauri::command]
pub async fn browser_probe_park(
    app: AppHandle,
    caller: tauri::Webview,
    tab_idx: usize,
    variant: String,
    park: bool,
    fixture_url: Option<String>,
    close: Option<bool>,
) -> Result<Observation, ErError> {
    if caller.label() != "main" {
        return Err(error(
            ErErrorKind::Refused,
            "parking probe is available only to the main shell",
        ));
    }
    let variant: Variant = variant
        .parse()
        .map_err(|e| error(ErErrorKind::Invalid, e))?;
    let url = fixture_url
        .as_deref()
        .map(self::fixture_url)
        .transpose()
        .map_err(|e| error(ErErrorKind::Invalid, e))?;
    let (tx, rx) = tokio::sync::oneshot::channel();
    let app_on_main = app.clone();
    app.run_on_main_thread(move || {
        let _ = tx.send(prepare(&app_on_main, tab_idx, url, close.unwrap_or(false)));
    })
    .map_err(|e| error(ErErrorKind::Internal, e))?;
    let Some(view) = rx.await.map_err(|e| error(ErErrorKind::Internal, e))?? else {
        return Ok(Observation {
            label: FIXTURE_LABEL.into(),
            native_identity: String::new(),
            parked: false,
            hidden: true,
            attached: false,
        });
    };
    if park {
        self::park(&view, variant).await
    } else {
        unpark(&view, variant).await
    }
}

pub async fn park(view: &tauri::Webview, variant: Variant) -> Result<Observation, ErError> {
    change(view, variant, true).await
}

pub async fn unpark(view: &tauri::Webview, variant: Variant) -> Result<Observation, ErError> {
    change(view, variant, false).await
}

async fn change(
    view: &tauri::Webview,
    variant: Variant,
    park: bool,
) -> Result<Observation, ErError> {
    let label = view.label().to_string();
    native(view, move |platform| {
        mac::apply(platform, &label, variant, park)
    })
    .await
}

fn tab_label(app: &AppHandle, tab_idx: usize) -> Option<String> {
    let desktop = app.try_state::<crate::state::DesktopState>()?;
    let key = desktop.service.registry().tabs_view().key_at(tab_idx)?;
    app.try_state::<crate::browser_registry::BrowserRegistry>()?
        .label(key)
}

fn prepare(
    app: &AppHandle,
    tab_idx: usize,
    url: Option<tauri::Url>,
    close: bool,
) -> Result<Option<tauri::Webview>, ErError> {
    if close {
        if let Some(view) = app.get_webview(FIXTURE_LABEL) {
            view.close().map_err(|e| error(ErErrorKind::Internal, e))?;
        }
        mac::forget(FIXTURE_LABEL);
        return Ok(None);
    }
    let Some(url) = url else {
        let label = tab_label(app, tab_idx).ok_or_else(|| {
            error(
                ErErrorKind::NotFound,
                "browser child not found; parked metadata discarded",
            )
        })?;
        return app.get_webview(&label).map(Some).ok_or_else(|| {
            mac::forget(&label);
            error(
                ErErrorKind::NotFound,
                "browser child not found; parked metadata discarded",
            )
        });
    };
    if let Some(view) = app.get_webview(FIXTURE_LABEL) {
        return Ok(Some(view));
    }
    mac::forget(FIXTURE_LABEL);
    let window = app
        .get_window("main")
        .ok_or_else(|| error(ErErrorKind::NotFound, "main window not found"))?;
    let builder =
        tauri::webview::WebviewBuilder::new(FIXTURE_LABEL, tauri::WebviewUrl::External(url))
            .devtools(true);
    window
        .add_child(
            builder,
            tauri::LogicalPosition::new(240.0, 120.0),
            tauri::LogicalSize::new(600.0, 400.0),
        )
        .map(Some)
        .map_err(|e| error(ErErrorKind::Internal, e))
}

pub async fn focus_shell(shell: &tauri::Webview) -> Result<(), ErError> {
    native(shell, mac::focus).await
}

#[tauri::command]
pub async fn browser_probe_focus(
    app: AppHandle,
    caller: tauri::Webview,
    tab_idx: usize,
    delay_ms: Option<u64>,
) -> Result<(), ErError> {
    if caller.label() != "main" {
        return Err(error(
            ErErrorKind::Refused,
            "focus probe is available only to the main shell",
        ));
    }
    let Some(label) = tab_label(&app, tab_idx) else {
        return Err(error(ErErrorKind::NotFound, "browser child not found"));
    };
    if app.get_webview(&label).is_none() {
        return Err(error(ErErrorKind::NotFound, "browser child not found"));
    }
    if let Some(delay) = delay_ms {
        tokio::time::sleep(std::time::Duration::from_millis(delay.min(10_000))).await;
    }
    focus_shell(&caller).await
}

#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeMessage {
    label: String,
    body: serde_json::Value,
    is_main_frame: bool,
    frame_url: Option<String>,
    world_name: Option<String>,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorldReport {
    label: String,
    open: bool,
    installed_now: bool,
    messages: Vec<RuntimeMessage>,
    dropped: usize,
}

struct Inbox<T> {
    messages: std::collections::VecDeque<T>,
    dropped: usize,
}

impl<T> Inbox<T> {
    const fn new() -> Self {
        Self {
            messages: std::collections::VecDeque::new(),
            dropped: 0,
        }
    }
}

static INBOX: std::sync::Mutex<Inbox<RuntimeMessage>> = std::sync::Mutex::new(Inbox::new());
static NAV_EVENTS: std::sync::Mutex<Inbox<NavEvent>> = std::sync::Mutex::new(Inbox::new());

fn lock<T>(inbox: &'static std::sync::Mutex<Inbox<T>>) -> std::sync::MutexGuard<'static, Inbox<T>> {
    inbox
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn push<T>(inbox: &'static std::sync::Mutex<Inbox<T>>, cap: usize, item: T) {
    let mut inbox = lock(inbox);
    if inbox.messages.len() >= cap {
        inbox.messages.pop_front();
        inbox.dropped += 1;
    }
    inbox.messages.push_back(item);
}

fn drain<T>(inbox: &'static std::sync::Mutex<Inbox<T>>) -> (Vec<T>, usize) {
    let mut inbox = lock(inbox);
    let dropped = std::mem::take(&mut inbox.dropped);
    (inbox.messages.drain(..).collect(), dropped)
}

fn on_runtime_message(
    label: &str,
    body_json: Option<&str>,
    is_main_frame: bool,
    frame_url: Option<&str>,
    world_name: Option<&str>,
) {
    if crate::dev_log::enabled(crate::dev_log::GROUP_APP) {
        log::info!(
            target: "er.browser",
            "er-desktop runtime_message label={label} main_frame={is_main_frame} frame_url={} world={} body={}",
            frame_url.unwrap_or("-"),
            world_name.unwrap_or("-"),
            body_json.unwrap_or("<not a string>"),
        );
    }
    let body = match body_json {
        Some(text) => {
            serde_json::from_str(text).unwrap_or_else(|_| serde_json::Value::String(text.into()))
        }
        None => serde_json::Value::Null,
    };
    push(
        &INBOX,
        INBOX_CAP,
        RuntimeMessage {
            label: label.into(),
            body,
            is_main_frame,
            frame_url: frame_url.map(Into::into),
            world_name: world_name.map(Into::into),
        },
    );
}

fn drain_inbox() -> (Vec<RuntimeMessage>, usize) {
    drain(&INBOX)
}

fn runtime_call(json: &str) -> Result<String, String> {
    let value: serde_json::Value =
        serde_json::from_str(json).map_err(|e| format!("message is not JSON: {e}"))?;
    let encoded = serde_json::to_string(&value).map_err(|e| e.to_string())?;
    Ok(format!("window.__erRuntime.receive({encoded});"))
}

pub async fn install_runtime(view: &tauri::Webview, script: &str) -> Result<bool, ErError> {
    let label = view.label().to_string();
    let script = script.to_string();
    native(view, move |platform| {
        mac::install(platform, &label, &script)
    })
    .await
}

pub async fn post_to_runtime(view: &tauri::Webview, json: &str) -> Result<(), ErError> {
    let call = runtime_call(json).map_err(|e| error(ErErrorKind::Invalid, e))?;
    native(view, move |platform| mac::post(platform, &call)).await
}

fn world_child(
    app: &AppHandle,
    create: bool,
    close: bool,
) -> Result<Option<tauri::Webview>, ErError> {
    if close {
        if let Some(view) = app.get_webview(WORLD_LABEL) {
            view.close().map_err(|e| error(ErErrorKind::Internal, e))?;
        }
        mac::forget_runtime(WORLD_LABEL);
        return Ok(None);
    }
    if let Some(view) = app.get_webview(WORLD_LABEL) {
        return Ok(Some(view));
    }
    mac::forget_runtime(WORLD_LABEL);
    if !create {
        return Err(error(
            ErErrorKind::NotFound,
            "content world child not open; pass fixtureUrl to create it",
        ));
    }
    let window = app
        .get_window("main")
        .ok_or_else(|| error(ErErrorKind::NotFound, "main window not found"))?;
    let blank = tauri::Url::parse("about:blank").map_err(|e| error(ErErrorKind::Internal, e))?;
    let builder =
        tauri::webview::WebviewBuilder::new(WORLD_LABEL, tauri::WebviewUrl::External(blank))
            .devtools(true);
    window
        .add_child(
            builder,
            tauri::LogicalPosition::new(240.0, 120.0),
            tauri::LogicalSize::new(600.0, 400.0),
        )
        .map(Some)
        .map_err(|e| error(ErErrorKind::Internal, e))
}

#[tauri::command]
pub async fn browser_probe_world(
    app: AppHandle,
    caller: tauri::Webview,
    fixture_url: Option<String>,
    post: Option<String>,
    close: Option<bool>,
) -> Result<WorldReport, ErError> {
    if caller.label() != "main" {
        return Err(error(
            ErErrorKind::Refused,
            "content world probe is available only to the main shell",
        ));
    }
    let url = fixture_url
        .as_deref()
        .map(self::fixture_url)
        .transpose()
        .map_err(|e| error(ErErrorKind::Invalid, e))?;
    let close = close.unwrap_or(false);
    let create = url.is_some();
    let (tx, rx) = tokio::sync::oneshot::channel();
    let app_on_main = app.clone();
    app.run_on_main_thread(move || {
        let _ = tx.send(world_child(&app_on_main, create, close));
    })
    .map_err(|e| error(ErErrorKind::Internal, e))?;
    let view = rx.await.map_err(|e| error(ErErrorKind::Internal, e))??;
    let mut installed_now = false;
    if let Some(view) = view.as_ref() {
        installed_now = install_runtime(view, PROBE_RUNTIME).await?;
        if let Some(url) = url {
            view.navigate(url)
                .map_err(|e| error(ErErrorKind::Internal, e))?;
        }
        if let Some(json) = post.as_deref() {
            post_to_runtime(view, json).await?;
        }
    }
    let (messages, dropped) = drain_inbox();
    Ok(WorldReport {
        label: WORLD_LABEL.into(),
        open: view.is_some(),
        installed_now,
        messages,
        dropped,
    })
}

#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NavEvent {
    at_ms: u64,
    label: String,
    source: &'static str,
    name: String,
    value: serde_json::Value,
}

#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NavState {
    url: Option<String>,
    title: Option<String>,
    loading: bool,
    can_go_back: bool,
    can_go_forward: bool,
    estimated_progress: f64,
    back_count: usize,
    forward_count: usize,
    current_item: Option<String>,
    persistent_store: bool,
    default_store: bool,
    store_identity: String,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NavReport {
    label: String,
    open: bool,
    observed_now: bool,
    went: Option<bool>,
    state: Option<NavState>,
    events: Vec<NavEvent>,
    dropped: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NavAction {
    Back,
    Forward,
    Stop,
}

impl std::str::FromStr for NavAction {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "back" => Ok(Self::Back),
            "forward" => Ok(Self::Forward),
            "stop" => Ok(Self::Stop),
            _ => Err("action must be back, forward or stop".into()),
        }
    }
}

fn since_start() -> u64 {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    let elapsed = START.get_or_init(std::time::Instant::now).elapsed();
    u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX)
}

fn record(label: &str, source: &'static str, name: &str, value: serde_json::Value) {
    let at_ms = since_start();
    if crate::dev_log::enabled(crate::dev_log::GROUP_APP) {
        log::info!(
            target: "er.browser",
            "er-desktop nav_event at_ms={at_ms} label={label} source={source} name={name} value={value}",
        );
    }
    push(
        &NAV_EVENTS,
        NAV_CAP,
        NavEvent {
            at_ms,
            label: label.into(),
            source,
            name: name.into(),
            value,
        },
    );
}

pub async fn observe(
    view: &tauri::Webview,
    callback: impl Fn(&str, serde_json::Value) + Send + 'static,
) -> Result<bool, ErError> {
    let label = view.label().to_string();
    native(view, move |platform| {
        mac::observe(platform, &label, Box::new(callback))
    })
    .await
}

pub fn watch(
    view: &tauri::Webview,
    callback: impl Fn(&str, serde_json::Value) + Send + 'static,
) -> Result<(), ErError> {
    let label = view.label().to_string();
    view.with_webview(move |platform| {
        if let Err(message) = mac::observe(platform, &label, Box::new(callback)) {
            log::warn!(target: "er.browser", "er-desktop browser_watch_failed label={label} error={message}");
        }
    })
    .map_err(|e| error(ErErrorKind::Internal, e))
}

pub fn refuse_script_popups(view: &tauri::Webview) -> Result<(), ErError> {
    let label = view.label().to_string();
    view.with_webview(move |platform| {
        if let Err(message) = mac::refuse_script_popups(&platform) {
            log::warn!(target: "er.browser", "er-desktop browser_popup_policy_failed label={label} error={message}");
        }
    })
    .map_err(|e| error(ErErrorKind::Internal, e))
}

pub fn unwatch(view: &tauri::Webview) {
    let label = view.label().to_string();
    let _ = view.with_webview(move |_| mac::forget_observer(&label));
}

fn travel_now(view: &tauri::Webview, action: NavAction) -> Result<(), ErError> {
    let label = view.label().to_string();
    view.with_webview(move |platform| {
        if let Err(message) = mac::travel(platform, action) {
            log::warn!(target: "er.browser", "er-desktop browser_step_failed label={label} error={message}");
        }
    })
    .map_err(|e| error(ErErrorKind::Internal, e))
}

pub fn go_back_now(view: &tauri::Webview) -> Result<(), ErError> {
    travel_now(view, NavAction::Back)
}

pub fn go_forward_now(view: &tauri::Webview) -> Result<(), ErError> {
    travel_now(view, NavAction::Forward)
}

pub fn stop_now(view: &tauri::Webview) -> Result<(), ErError> {
    travel_now(view, NavAction::Stop)
}

pub async fn go_back(view: &tauri::Webview) -> Result<bool, ErError> {
    native(view, |platform| mac::travel(platform, NavAction::Back)).await
}

pub async fn go_forward(view: &tauri::Webview) -> Result<bool, ErError> {
    native(view, |platform| mac::travel(platform, NavAction::Forward)).await
}

pub async fn stop(view: &tauri::Webview) -> Result<(), ErError> {
    native(view, |platform| mac::travel(platform, NavAction::Stop))
        .await
        .map(|_| ())
}

pub async fn can_go_back(view: &tauri::Webview) -> Result<bool, ErError> {
    native(view, |platform| mac::can_go(platform, NavAction::Back)).await
}

pub async fn can_go_forward(view: &tauri::Webview) -> Result<bool, ErError> {
    native(view, |platform| mac::can_go(platform, NavAction::Forward)).await
}

pub async fn snapshot(view: &tauri::Webview) -> Result<Vec<u8>, ErError> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    native(view, move |platform| mac::snapshot(platform, tx)).await?;
    match tokio::time::timeout(SNAPSHOT_WAIT, rx).await {
        Err(_) => Err(error(
            ErErrorKind::Timeout,
            "WebKit did not finish the snapshot within 10 seconds",
        )),
        Ok(Err(_)) => Err(error(
            ErErrorKind::Internal,
            "WebKit dropped the snapshot completion handler",
        )),
        Ok(Ok(result)) => result.map_err(|e| error(ErErrorKind::Internal, e)),
    }
}

fn nav_child(
    app: &AppHandle,
    tab_idx: Option<usize>,
    create: bool,
    close: bool,
) -> Result<Option<tauri::Webview>, ErError> {
    if let Some(tab_idx) = tab_idx {
        let label = tab_label(app, tab_idx)
            .ok_or_else(|| error(ErErrorKind::NotFound, "browser child not found"))?;
        return app
            .get_webview(&label)
            .map(Some)
            .ok_or_else(|| error(ErErrorKind::NotFound, "browser child not found"));
    }
    if close {
        mac::forget_observer(NAV_LABEL);
        if let Some(view) = app.get_webview(NAV_LABEL) {
            view.close().map_err(|e| error(ErErrorKind::Internal, e))?;
        }
        return Ok(None);
    }
    if let Some(view) = app.get_webview(NAV_LABEL) {
        return Ok(Some(view));
    }
    mac::forget_observer(NAV_LABEL);
    if !create {
        return Err(error(
            ErErrorKind::NotFound,
            "navigation child not open; pass url to create it",
        ));
    }
    let window = app
        .get_window("main")
        .ok_or_else(|| error(ErErrorKind::NotFound, "main window not found"))?;
    let blank = tauri::Url::parse("about:blank").map_err(|e| error(ErErrorKind::Internal, e))?;
    let builder =
        tauri::webview::WebviewBuilder::new(NAV_LABEL, tauri::WebviewUrl::External(blank))
            .devtools(true)
            .on_page_load(|_view, payload| {
                let name = match payload.event() {
                    tauri::webview::PageLoadEvent::Started => "started",
                    tauri::webview::PageLoadEvent::Finished => "finished",
                };
                record(NAV_LABEL, "pageLoad", name, payload.url().as_str().into());
            })
            .on_navigation(|url| {
                record(NAV_LABEL, "navigation", "request", url.as_str().into());
                true
            })
            .on_new_window(|url, _features| {
                record(NAV_LABEL, "newWindow", "denied", url.as_str().into());
                tauri::webview::NewWindowResponse::Deny
            })
            .on_document_title_changed(|_view, title| {
                record(NAV_LABEL, "title", "changed", title.into());
            });
    window
        .add_child(
            builder,
            tauri::LogicalPosition::new(240.0, 120.0),
            tauri::LogicalSize::new(600.0, 400.0),
        )
        .map(Some)
        .map_err(|e| error(ErErrorKind::Internal, e))
}

#[tauri::command]
pub async fn browser_probe_nav(
    app: AppHandle,
    caller: tauri::Webview,
    tab_idx: Option<usize>,
    url: Option<String>,
    action: Option<String>,
    close: Option<bool>,
) -> Result<NavReport, ErError> {
    if caller.label() != "main" {
        return Err(error(
            ErErrorKind::Refused,
            "navigation probe is available only to the main shell",
        ));
    }
    let url = url
        .as_deref()
        .map(loopback_url)
        .transpose()
        .map_err(|e| error(ErErrorKind::Invalid, e))?;
    let action: Option<NavAction> = action
        .as_deref()
        .map(str::parse)
        .transpose()
        .map_err(|e: String| error(ErErrorKind::Invalid, e))?;
    let close = close.unwrap_or(false);
    if tab_idx.is_some() && (url.is_some() || action.is_some() || close) {
        return Err(error(
            ErErrorKind::Invalid,
            "a review tab's child is only read; url, action and close apply to the navigation child",
        ));
    }
    let create = url.is_some();
    let (tx, rx) = tokio::sync::oneshot::channel();
    let app_on_main = app.clone();
    app.run_on_main_thread(move || {
        let _ = tx.send(nav_child(&app_on_main, tab_idx, create, close));
    })
    .map_err(|e| error(ErErrorKind::Internal, e))?;
    let view = rx.await.map_err(|e| error(ErErrorKind::Internal, e))??;
    let mut observed_now = false;
    let mut went = None;
    let mut state = None;
    if let Some(view) = view.as_ref() {
        if tab_idx.is_none() {
            observed_now = observe(view, |key, value| record(NAV_LABEL, "kvo", key, value)).await?;
        }
        if let Some(url) = url {
            view.navigate(url)
                .map_err(|e| error(ErErrorKind::Internal, e))?;
        }
        went = match action {
            Some(NavAction::Back) => Some(go_back(view).await?),
            Some(NavAction::Forward) => Some(go_forward(view).await?),
            Some(NavAction::Stop) => {
                stop(view).await?;
                None
            }
            None => None,
        };
        state = Some(native(view, mac::state).await?);
    }
    let (events, dropped) = drain(&NAV_EVENTS);
    Ok(NavReport {
        label: view
            .as_ref()
            .map_or_else(|| NAV_LABEL.to_string(), |view| view.label().to_string()),
        open: view.is_some(),
        observed_now,
        went,
        state,
        events,
        dropped,
    })
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SnapshotImage {
    width: u32,
    height: u32,
    bounds_width: f64,
    bounds_height: f64,
    backing_scale: f64,
    bytes: usize,
    path: String,
    png_base64: String,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SnapshotReport {
    label: String,
    zoom: Option<f64>,
    image: Option<SnapshotImage>,
}

fn png_size(png: &[u8]) -> Option<(u32, u32)> {
    const SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";
    if png.get(..8)? != SIGNATURE || png.get(12..16)? != b"IHDR" {
        return None;
    }
    let width = u32::from_be_bytes(png.get(16..20)?.try_into().ok()?);
    let height = u32::from_be_bytes(png.get(20..24)?.try_into().ok()?);
    Some((width, height))
}

fn snapshot_target(label: &str) -> Result<(), String> {
    let review = label
        .strip_prefix(crate::browser_registry::REVIEW_BROWSER_LABEL_PREFIX)
        .and_then(|rest| rest.strip_prefix('-'))
        .is_some_and(|rest| {
            let mut parts = rest.split('-');
            let (key, generation) = (parts.next(), parts.next());
            parts.next().is_none()
                && key.is_some_and(|key| {
                    !key.is_empty() && key.bytes().all(|byte| byte.is_ascii_digit())
                })
                && generation.is_some_and(|generation| {
                    !generation.is_empty() && generation.bytes().all(|byte| byte.is_ascii_digit())
                })
        });
    if review || [WORLD_LABEL, FIXTURE_LABEL, NAV_LABEL].contains(&label) {
        Ok(())
    } else {
        Err(format!(
            "label must be {WORLD_LABEL}, {FIXTURE_LABEL}, {NAV_LABEL} or review-browser-<key>-<generation>"
        ))
    }
}

#[tauri::command]
pub async fn browser_probe_snapshot(
    app: AppHandle,
    caller: tauri::Webview,
    label: String,
    zoom: Option<f64>,
) -> Result<SnapshotReport, ErError> {
    if caller.label() != "main" {
        return Err(error(
            ErErrorKind::Refused,
            "snapshot probe is available only to the main shell",
        ));
    }
    snapshot_target(&label).map_err(|e| error(ErErrorKind::Invalid, e))?;
    let view = app
        .get_webview(&label)
        .ok_or_else(|| error(ErErrorKind::NotFound, format!("{label} is not open")))?;
    if let Some(zoom) = zoom {
        if !(0.5..=3.0).contains(&zoom) {
            return Err(error(ErErrorKind::Invalid, "zoom must be from 0.5 to 3"));
        }
        view.set_zoom(zoom)
            .map_err(|e| error(ErErrorKind::Internal, e))?;
        return Ok(SnapshotReport {
            label,
            zoom: Some(zoom),
            image: None,
        });
    }
    let (bounds_width, bounds_height, backing_scale) = native(&view, mac::geometry).await?;
    let png = snapshot(&view).await?;
    let (width, height) =
        png_size(&png).ok_or_else(|| error(ErErrorKind::Internal, "snapshot is not a PNG"))?;
    let path = std::env::temp_dir().join(format!("er-snapshot-{label}-{}.png", since_start()));
    tokio::fs::write(&path, &png)
        .await
        .map_err(|e| error(ErErrorKind::Internal, e))?;
    use base64::Engine as _;
    Ok(SnapshotReport {
        label,
        zoom: None,
        image: Some(SnapshotImage {
            width,
            height,
            bounds_width,
            bounds_height,
            backing_scale,
            bytes: png.len(),
            path: path.display().to_string(),
            png_base64: base64::engine::general_purpose::STANDARD.encode(&png),
        }),
    })
}

pub fn clear() {
    mac::clear();
}

mod mac {
    use std::cell::RefCell;

    use std::ffi::c_void;

    use block2::RcBlock;
    use objc2::rc::Retained;
    use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject};
    use objc2::{define_class, msg_send, DefinedClass, MainThreadMarker, MainThreadOnly, Message};
    use objc2_app_kit::{
        NSBitmapImageFileType, NSBitmapImageRep, NSImage, NSResponder, NSView, NSWindow,
        NSWindowOrderingMode,
    };
    use objc2_foundation::{
        NSDictionary, NSError, NSKeyValueObservingOptions, NSObjectNSKeyValueObserverRegistration,
        NSPoint, NSRect, NSSize, NSString, NSURL,
    };
    use objc2_web_kit::{
        WKContentWorld, WKScriptMessage, WKScriptMessageHandler, WKSnapshotConfiguration,
        WKUserContentController, WKUserScript, WKUserScriptInjectionTime, WKWebView,
        WKWebsiteDataStore,
    };

    use super::{
        NavAction, NavState, Observation, Variant, HANDLER_NAME, OBSERVED_KEYS, WORLD_NAME,
    };

    type Callback = Box<dyn Fn(&str, serde_json::Value)>;

    struct ObserverIvars {
        callback: Callback,
    }

    define_class!(
        // SAFETY: NSObject has no subclassing requirements and the class adds no Drop impl.
        #[unsafe(super(NSObject))]
        #[thread_kind = MainThreadOnly]
        #[ivars = ObserverIvars]
        struct NavObserver;

        impl NavObserver {
            // SAFETY: the signature matches NSObject's observeValueForKeyPath:ofObject:change:context:.
            #[unsafe(method(observeValueForKeyPath:ofObject:change:context:))]
            fn observe_value(
                &self,
                key_path: Option<&NSString>,
                object: Option<&AnyObject>,
                _change: Option<&AnyObject>,
                _context: *mut c_void,
            ) {
                let view = object.and_then(AnyObject::downcast_ref::<WKWebView>);
                if let (Some(key), Some(view)) = (key_path, view) {
                    let key = key.to_string();
                    (self.ivars().callback)(&key, value_of(view, &key));
                }
            }
        }
    );

    impl NavObserver {
        fn new(mtm: MainThreadMarker, callback: Callback) -> Retained<Self> {
            let this = Self::alloc(mtm).set_ivars(ObserverIvars { callback });
            // SAFETY: NSObject's init takes no arguments and returns the initialized receiver.
            unsafe { msg_send![super(this), init] }
        }
    }

    struct Observed {
        label: String,
        view: Retained<WKWebView>,
        observer: Retained<NavObserver>,
    }

    impl Drop for Observed {
        fn drop(&mut self) {
            for key in OBSERVED_KEYS {
                // SAFETY: observe() registered this observer for every key in OBSERVED_KEYS on this view, once.
                unsafe {
                    self.view
                        .removeObserver_forKeyPath(&self.observer, &NSString::from_str(key));
                }
            }
        }
    }

    thread_local! {
        static OBSERVED: RefCell<Vec<Observed>> = const { RefCell::new(Vec::new()) };
    }

    fn url_string(url: Option<Retained<NSURL>>) -> Option<String> {
        url.and_then(|url| url.absoluteString())
            .map(|url| url.to_string())
    }

    fn value_of(view: &WKWebView, key: &str) -> serde_json::Value {
        // SAFETY: view is live on the main thread and these getters only read it.
        unsafe {
            match key {
                "URL" => url_string(view.URL()).into(),
                "title" => view.title().map(|title| title.to_string()).into(),
                "loading" => view.isLoading().into(),
                "canGoBack" => view.canGoBack().into(),
                "canGoForward" => view.canGoForward().into(),
                "estimatedProgress" => view.estimatedProgress().into(),
                _ => serde_json::Value::Null,
            }
        }
    }

    pub(super) fn observe(
        platform: tauri::webview::PlatformWebview,
        label: &str,
        callback: Callback,
    ) -> Result<bool, String> {
        let mtm = MainThreadMarker::new().ok_or("native callback is not on main thread")?;
        let view = webview(&platform)?;
        let ptr = std::ptr::from_ref(view);
        let current = OBSERVED.with_borrow(|observed| {
            observed
                .iter()
                .any(|entry| entry.label == label && Retained::as_ptr(&entry.view) == ptr)
        });
        if current {
            return Ok(false);
        }
        forget_observer(label);
        let observer = NavObserver::new(mtm, callback);
        for key in OBSERVED_KEYS {
            // SAFETY: the observer stays retained in OBSERVED until Observed::drop removes it from every key.
            unsafe {
                view.addObserver_forKeyPath_options_context(
                    &observer,
                    &NSString::from_str(key),
                    NSKeyValueObservingOptions::Initial | NSKeyValueObservingOptions::New,
                    std::ptr::null_mut(),
                );
            }
        }
        OBSERVED.with_borrow_mut(|observed| {
            observed.push(Observed {
                label: label.into(),
                view: view.retain(),
                observer,
            });
        });
        Ok(true)
    }

    pub(super) fn refuse_script_popups(
        platform: &tauri::webview::PlatformWebview,
    ) -> Result<(), String> {
        let _main = MainThreadMarker::new().ok_or("native callback is not on main thread")?;
        let view = webview(platform)?;
        // SAFETY: view is live on the main thread; the configuration's preferences object is shared with the view.
        unsafe {
            view.configuration()
                .preferences()
                .setJavaScriptCanOpenWindowsAutomatically(false);
        }
        Ok(())
    }

    pub(super) fn forget_observer(label: &str) {
        if MainThreadMarker::new().is_some() {
            let gone: Vec<Observed> = OBSERVED.with_borrow_mut(|observed| {
                let (gone, kept) = std::mem::take(observed)
                    .into_iter()
                    .partition(|entry| entry.label == label);
                *observed = kept;
                gone
            });
            drop(gone);
        }
    }

    pub(super) fn travel(
        platform: tauri::webview::PlatformWebview,
        action: NavAction,
    ) -> Result<bool, String> {
        let _main = MainThreadMarker::new().ok_or("native callback is not on main thread")?;
        let view = webview(&platform)?;
        // SAFETY: view is live on the main thread; WebKit ignores a step with no history entry.
        let went = unsafe {
            match action {
                NavAction::Back => view.goBack().is_some(),
                NavAction::Forward => view.goForward().is_some(),
                NavAction::Stop => {
                    view.stopLoading();
                    true
                }
            }
        };
        Ok(went)
    }

    pub(super) fn can_go(
        platform: tauri::webview::PlatformWebview,
        action: NavAction,
    ) -> Result<bool, String> {
        let _main = MainThreadMarker::new().ok_or("native callback is not on main thread")?;
        let view = webview(&platform)?;
        // SAFETY: view is live on the main thread and these getters only read it.
        Ok(unsafe {
            match action {
                NavAction::Back => view.canGoBack(),
                NavAction::Forward => view.canGoForward(),
                NavAction::Stop => view.isLoading(),
            }
        })
    }

    pub(super) fn state(platform: tauri::webview::PlatformWebview) -> Result<NavState, String> {
        let mtm = MainThreadMarker::new().ok_or("native callback is not on main thread")?;
        let view = webview(&platform)?;
        // SAFETY: view is live on the main thread; these getters return retained objects and only read.
        unsafe {
            let list = view.backForwardList();
            let store = view.configuration().websiteDataStore();
            let default_store = WKWebsiteDataStore::defaultDataStore(mtm);
            Ok(NavState {
                url: url_string(view.URL()),
                title: view.title().map(|title| title.to_string()),
                loading: view.isLoading(),
                can_go_back: view.canGoBack(),
                can_go_forward: view.canGoForward(),
                estimated_progress: view.estimatedProgress(),
                back_count: list.backList().count(),
                forward_count: list.forwardList().count(),
                current_item: list
                    .currentItem()
                    .and_then(|item| url_string(Some(item.URL()))),
                persistent_store: store.isPersistent(),
                default_store: Retained::as_ptr(&store) == Retained::as_ptr(&default_store),
                store_identity: format!("{:p}", Retained::as_ptr(&store)),
            })
        }
    }

    pub(super) fn geometry(
        platform: tauri::webview::PlatformWebview,
    ) -> Result<(f64, f64, f64), String> {
        let _main = MainThreadMarker::new().ok_or("native callback is not on main thread")?;
        let view = webview(&platform)?;
        let bounds = view.bounds();
        let scale = view
            .window()
            .map_or(0.0, |window| window.backingScaleFactor());
        Ok((bounds.size.width, bounds.size.height, scale))
    }

    pub(super) fn snapshot(
        platform: tauri::webview::PlatformWebview,
        done: tokio::sync::oneshot::Sender<Result<Vec<u8>, String>>,
    ) -> Result<(), String> {
        let mtm = MainThreadMarker::new().ok_or("native callback is not on main thread")?;
        let view = webview(&platform)?;
        // SAFETY: a fresh configuration on the main thread; its default rect is the view's bounds.
        let configuration = unsafe { WKSnapshotConfiguration::new(mtm) };
        let done = std::cell::Cell::new(Some(done));
        let handler = RcBlock::new(move |image: *mut NSImage, failure: *mut NSError| {
            if let Some(done) = done.take() {
                let _ = done.send(png_of(image, failure));
            }
        });
        // SAFETY: view and configuration are live on the main thread; WebKit retains the block until it calls it.
        unsafe {
            view.takeSnapshotWithConfiguration_completionHandler(Some(&configuration), &handler);
        }
        Ok(())
    }

    fn png_of(image: *mut NSImage, failure: *mut NSError) -> Result<Vec<u8>, String> {
        // SAFETY: WebKit passes the completion handler a live image or null, on the main thread.
        let Some(image) = (unsafe { image.as_ref() }) else {
            // SAFETY: WebKit passes a live error or null alongside a null image.
            let reason = unsafe { failure.as_ref() }.map_or_else(
                || "no image and no error".into(),
                |e| e.localizedDescription().to_string(),
            );
            return Err(format!("snapshot failed: {reason}"));
        };
        let tiff = image
            .TIFFRepresentation()
            .ok_or("snapshot has no TIFF representation")?;
        let bitmap =
            NSBitmapImageRep::imageRepWithData(&tiff).ok_or("snapshot TIFF did not decode")?;
        // SAFETY: an empty properties dictionary is valid for PNG encoding.
        let png = unsafe {
            bitmap.representationUsingType_properties(
                NSBitmapImageFileType::PNG,
                &NSDictionary::new(),
            )
        }
        .ok_or("PNG encoding failed")?;
        Ok(png.to_vec())
    }

    struct HandlerIvars {
        label: String,
    }

    define_class!(
        // SAFETY: NSObject has no subclassing requirements and the class adds no Drop impl.
        #[unsafe(super(NSObject))]
        #[thread_kind = MainThreadOnly]
        #[ivars = HandlerIvars]
        struct RuntimeHandler;

        // SAFETY: NSObjectProtocol adds no requirements beyond NSObject's.
        unsafe impl NSObjectProtocol for RuntimeHandler {}

        // SAFETY: the method matches the protocol's selector and argument types.
        unsafe impl WKScriptMessageHandler for RuntimeHandler {
            #[unsafe(method(userContentController:didReceiveScriptMessage:))]
            fn did_receive(
                &self,
                _controller: &WKUserContentController,
                message: &WKScriptMessage,
            ) {
                receive(&self.ivars().label, message);
            }
        }
    );

    impl RuntimeHandler {
        fn new(mtm: MainThreadMarker, label: &str) -> Retained<Self> {
            let this = Self::alloc(mtm).set_ivars(HandlerIvars {
                label: label.into(),
            });
            // SAFETY: NSObject's init takes no arguments and returns the initialized receiver.
            unsafe { msg_send![super(this), init] }
        }
    }

    struct Runtime {
        label: String,
        controller: Retained<WKUserContentController>,
        _world: Retained<WKContentWorld>,
        _handler: Retained<RuntimeHandler>,
    }

    thread_local! {
        static RUNTIMES: RefCell<Vec<Runtime>> = const { RefCell::new(Vec::new()) };
    }

    fn receive(label: &str, message: &WKScriptMessage) {
        // SAFETY: WebKit passes a live message to this main-thread delegate call; these getters only read it.
        let (body, frame, world) =
            unsafe { (message.body(), message.frameInfo(), message.world()) };
        // SAFETY: frame is retained above and read on the main thread.
        let (is_main_frame, request) = unsafe { (frame.isMainFrame(), frame.request()) };
        let frame_url = request
            .URL()
            .and_then(|url| url.absoluteString())
            .map(|url| url.to_string());
        // SAFETY: world is retained above and read on the main thread.
        let world_name = unsafe { world.name() }.map(|name| name.to_string());
        let body_json = body
            .downcast::<NSString>()
            .ok()
            .map(|text| text.to_string());
        super::on_runtime_message(
            label,
            body_json.as_deref(),
            is_main_frame,
            frame_url.as_deref(),
            world_name.as_deref(),
        );
    }

    fn webview(platform: &tauri::webview::PlatformWebview) -> Result<&WKWebView, String> {
        let ptr = platform.inner().cast::<WKWebView>();
        // SAFETY: Tauri's macOS PlatformWebview::inner is the live WKWebView pointer, borrowed only inside its main-thread with_webview callback.
        unsafe { ptr.as_ref() }.ok_or_else(|| "null WKWebView".into())
    }

    fn controller_of(view: &WKWebView) -> Retained<WKUserContentController> {
        // SAFETY: view is live on the main thread; both getters return retained objects.
        unsafe { view.configuration().userContentController() }
    }

    fn installed(controller: &WKUserContentController) -> bool {
        RUNTIMES.with_borrow(|runtimes| {
            runtimes.iter().any(|runtime| {
                Retained::as_ptr(&runtime.controller) == std::ptr::from_ref(controller)
            })
        })
    }

    pub(super) fn install(
        platform: tauri::webview::PlatformWebview,
        label: &str,
        script: &str,
    ) -> Result<bool, String> {
        let mtm = MainThreadMarker::new().ok_or("native callback is not on main thread")?;
        let view = webview(&platform)?;
        let controller = controller_of(view);
        if installed(&controller) {
            return Ok(false);
        }
        // SAFETY: called on the main thread with a valid name.
        let world = unsafe { WKContentWorld::worldWithName(&NSString::from_str(WORLD_NAME), mtm) };
        // SAFETY: a fresh allocation is initialized once with valid arguments on the main thread.
        let user_script = unsafe {
            WKUserScript::initWithSource_injectionTime_forMainFrameOnly_inContentWorld(
                WKUserScript::alloc(mtm),
                &NSString::from_str(script),
                WKUserScriptInjectionTime::AtDocumentStart,
                true,
                &world,
            )
        };
        let handler = RuntimeHandler::new(mtm, label);
        // SAFETY: installed() showed this controller has no erAnnotation handler yet, so adding one cannot raise.
        unsafe {
            controller.addUserScript(&user_script);
            controller.addScriptMessageHandler_contentWorld_name(
                ProtocolObject::from_ref(&*handler),
                &world,
                &NSString::from_str(HANDLER_NAME),
            );
        }
        RUNTIMES.with_borrow_mut(|runtimes| {
            runtimes.retain(|runtime| runtime.label != label);
            runtimes.push(Runtime {
                label: label.into(),
                controller,
                _world: world,
                _handler: handler,
            });
        });
        Ok(true)
    }

    pub(super) fn post(
        platform: tauri::webview::PlatformWebview,
        call: &str,
    ) -> Result<(), String> {
        let mtm = MainThreadMarker::new().ok_or("native callback is not on main thread")?;
        let view = webview(&platform)?;
        if !installed(&controller_of(view)) {
            return Err("runtime is not installed in this webview".into());
        }
        // SAFETY: called on the main thread with a valid name.
        let world = unsafe { WKContentWorld::worldWithName(&NSString::from_str(WORLD_NAME), mtm) };
        // SAFETY: view is live on the main thread; a nil frame targets the main frame and no completion block is passed.
        unsafe {
            view.evaluateJavaScript_inFrame_inContentWorld_completionHandler(
                &NSString::from_str(call),
                None,
                &world,
                None,
            );
        }
        Ok(())
    }

    pub(super) fn forget_runtime(label: &str) {
        if MainThreadMarker::new().is_some() {
            RUNTIMES.with_borrow_mut(|runtimes| runtimes.retain(|runtime| runtime.label != label));
        }
    }

    struct Parked {
        label: String,
        view: Retained<WKWebView>,
        parent: Retained<NSView>,
        window: Retained<NSWindow>,
        above: Option<Retained<NSView>>,
        responder: Option<Retained<NSResponder>>,
        frame: NSRect,
        variant: Variant,
    }

    thread_local! {
        static PARKED: RefCell<Option<Parked>> = const { RefCell::new(None) };
    }

    pub(super) fn forget(label: &str) {
        if MainThreadMarker::new().is_some() {
            PARKED.with_borrow_mut(|state| {
                if state.as_ref().is_some_and(|state| state.label == label) {
                    *state = None;
                }
            });
        }
    }

    pub(super) fn clear() {
        if MainThreadMarker::new().is_some() {
            PARKED.with_borrow_mut(|state| *state = None);
            RUNTIMES.with_borrow_mut(Vec::clear);
            let observed = OBSERVED.with_borrow_mut(std::mem::take);
            drop(observed);
        }
    }

    pub(super) fn focus(platform: tauri::webview::PlatformWebview) -> Result<(), String> {
        let _main = MainThreadMarker::new().ok_or("native callback is not on main thread")?;
        let ptr = platform.inner().cast::<WKWebView>();
        // SAFETY: Tauri's macOS PlatformWebview::inner is the live WKWebView
        // pointer, borrowed only inside its main-thread with_webview callback.
        let view = unsafe { ptr.as_ref() }.ok_or("null WKWebView")?;
        let window = view.window().ok_or("shell webview has no window")?;
        let responder: &NSResponder = view;
        if window.makeFirstResponder(Some(responder)) {
            Ok(())
        } else {
            Err("window refused the shell as first responder".into())
        }
    }

    pub(super) fn apply(
        platform: tauri::webview::PlatformWebview,
        label: &str,
        variant: Variant,
        park: bool,
    ) -> Result<Observation, String> {
        let _main = MainThreadMarker::new().ok_or("native callback is not on main thread")?;
        let ptr = platform.inner().cast::<WKWebView>();
        // SAFETY: Tauri's macOS PlatformWebview::inner is the live WKWebView
        // pointer, borrowed only inside its main-thread with_webview callback.
        let view = unsafe { ptr.as_ref() }.ok_or("null WKWebView")?;
        PARKED.with_borrow_mut(|state| {
            if let Some(saved) = state.as_ref() {
                if saved.label != label {
                    return Err("unpark the outstanding probe before parking another child".into());
                }
                if Retained::as_ptr(&saved.view) != ptr {
                    *state = None;
                    return Err("native identity changed; stale metadata discarded".into());
                }
                if saved.variant != variant {
                    return Err("unpark with the variant used to park".into());
                }
                if park {
                    return Err("already parked; unpark before another park".into());
                }
                let focused = restore(saved)?;
                *state = None;
                if !focused {
                    return Err("window refused saved focus responder; record failed proof".into());
                }
            } else if park {
                *state = Some(hide(view, label, variant)?);
            }
            // SAFETY: view is live in this callback and hierarchy reads are on
            // the main thread, with no asynchronous work between reads and retain.
            let attached = unsafe { view.superview() }.is_some();
            Ok(Observation {
                label: label.into(),
                native_identity: format!("{ptr:p}"),
                parked: state.is_some(),
                hidden: view.isHidden(),
                attached,
            })
        })
    }

    fn hide(view: &WKWebView, label: &str, variant: Variant) -> Result<Parked, String> {
        // SAFETY: the callback retains a live view; this synchronous main-thread
        // hierarchy read retains its parent before any detachment occurs.
        let parent = unsafe { view.superview() }.ok_or("child has no superview")?;
        let window = view.window().ok_or("child has no window")?;
        if view.isHidden() {
            return Err("show the child before starting the probe".into());
        }
        let siblings = parent.subviews().to_vec();
        let above = siblings
            .iter()
            .position(|sibling| std::ptr::eq::<NSView>(&raw const **sibling, &raw const **view))
            .and_then(|index| siblings.get(index + 1))
            .cloned();
        let saved = Parked {
            label: label.into(),
            view: view.retain(),
            parent,
            window,
            above,
            responder: view.window().and_then(|window| window.firstResponder()),
            frame: view.frame(),
            variant,
        };
        if variant != Variant::HideOnly {
            let content = saved
                .window
                .contentView()
                .ok_or("window has no content view")?;
            if !saved.window.makeFirstResponder(Some(&content)) {
                return Err("window refused focus resignation".into());
            }
        }
        view.setHidden(true);
        if variant != Variant::HideOnly {
            let bounds = saved.parent.bounds();
            view.setFrame(NSRect::new(
                NSPoint::new(bounds.origin.x + bounds.size.width - 1.0, bounds.origin.y),
                NSSize::new(1.0, 1.0),
            ));
        }
        if variant == Variant::Detach {
            view.removeFromSuperview();
        }
        Ok(saved)
    }

    fn restore(saved: &Parked) -> Result<bool, String> {
        if !saved.view.isHidden() {
            return Err("parked child was shown externally; record failed proof".into());
        }
        // SAFETY: saved retains view, parent and window throughout this
        // synchronous main-thread restore. No borrowed hierarchy pointer escapes.
        let parent = unsafe { saved.view.superview() };
        if saved.variant == Variant::Detach {
            if parent.is_some() {
                return Err("detached child was reattached externally; record failed proof".into());
            }
            if saved.parent.window().as_deref() != Some(&*saved.window) {
                return Err("saved parent left its window; close the probe".into());
            }
            if let Some(above) = saved.above.as_deref() {
                // SAFETY: the saved sibling is retained and inspected on the
                // main thread immediately before using it as a stacking anchor.
                if unsafe { above.superview() }.as_deref() != Some(&*saved.parent) {
                    return Err("saved stacking sibling moved; close the probe".into());
                }
            }
            saved.view.setFrame(saved.frame);
            saved.parent.addSubview_positioned_relativeTo(
                &saved.view,
                if saved.above.is_some() {
                    NSWindowOrderingMode::Below
                } else {
                    NSWindowOrderingMode::Above
                },
                saved.above.as_deref(),
            );
        } else {
            if parent.as_deref() != Some(&*saved.parent) {
                return Err("child superview changed; close the probe".into());
            }
            saved.view.setFrame(saved.frame);
        }
        saved.view.setHidden(false);
        Ok(saved.window.makeFirstResponder(saved.responder.as_deref()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn variants_are_explicit() {
        assert_eq!("Detach".parse::<Variant>(), Ok(Variant::Detach));
        assert!("detach".parse::<Variant>().is_err());
        assert!("".parse::<Variant>().is_err());
    }

    #[test]
    fn fixture_urls_are_limited_to_the_fixture_server() {
        for url in [
            "http://localhost:5173/form.html",
            "http://127.0.0.1:3000/dialog.html",
        ] {
            assert!(fixture_url(url).is_ok(), "{url}");
        }
        for url in [
            "https://localhost:5173/",
            "http://localhost:5174/",
            "http://evil.test:3000/",
            "http://user@localhost:5173/",
            "http://:secret@localhost:5173/",
            "http://localhost/",
        ] {
            assert!(fixture_url(url).is_err(), "{url}");
        }
    }

    #[test]
    fn runtime_calls_embed_only_parsed_json() {
        assert_eq!(
            runtime_call(r#"{"type":"ping","id":1}"#).as_deref(),
            Ok(r#"window.__erRuntime.receive({"id":1,"type":"ping"});"#)
        );
        assert!(runtime_call("1); alert(1").is_err());
        assert!(runtime_call("").is_err());
    }

    #[test]
    fn inbox_keeps_the_newest_messages_and_counts_the_dropped() {
        drain_inbox();
        for index in 0..INBOX_CAP + 3 {
            on_runtime_message(
                WORLD_LABEL,
                Some(&format!(r#"{{"index":{index}}}"#)),
                true,
                Some("http://localhost:5173/landing.html"),
                Some(WORLD_NAME),
            );
        }
        on_runtime_message(WORLD_LABEL, None, false, None, None);
        let (messages, dropped) = drain_inbox();
        assert_eq!(messages.len(), INBOX_CAP);
        assert_eq!(dropped, 4);
        assert_eq!(messages[0].body, serde_json::json!({"index": 4}));
        assert_eq!(messages[INBOX_CAP - 1].body, serde_json::Value::Null);
        assert!(!messages[INBOX_CAP - 1].is_main_frame);
        assert_eq!(drain_inbox().0.len(), 0);
    }

    #[test]
    fn navigation_urls_take_any_loopback_port() {
        for url in [
            "http://localhost:5999/",
            "http://127.0.0.1:3000/redirect/origin",
            "http://localhost/status/404",
        ] {
            assert!(loopback_url(url).is_ok(), "{url}");
        }
        for url in [
            "https://localhost:5173/",
            "http://evil.test:5173/",
            "http://user@localhost:5173/",
            "file:///etc/hosts",
        ] {
            assert!(loopback_url(url).is_err(), "{url}");
        }
    }

    #[test]
    fn navigation_actions_are_explicit() {
        assert_eq!("back".parse::<NavAction>(), Ok(NavAction::Back));
        assert_eq!("stop".parse::<NavAction>(), Ok(NavAction::Stop));
        assert!("Back".parse::<NavAction>().is_err());
        assert!("reload".parse::<NavAction>().is_err());
    }

    #[test]
    fn navigation_events_keep_their_order_and_drain_once() {
        drain(&NAV_EVENTS);
        record(
            NAV_LABEL,
            "navigation",
            "request",
            "http://localhost:5173/".into(),
        );
        record(NAV_LABEL, "kvo", "loading", true.into());
        let (events, dropped) = drain(&NAV_EVENTS);
        assert_eq!(dropped, 0);
        assert_eq!(
            events.iter().map(|e| e.source).collect::<Vec<_>>(),
            ["navigation", "kvo"]
        );
        assert!(events[0].at_ms <= events[1].at_ms);
        assert!(drain(&NAV_EVENTS).0.is_empty());
    }

    #[test]
    fn png_size_reads_the_header() {
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
        png.extend_from_slice(&1200u32.to_be_bytes());
        png.extend_from_slice(&800u32.to_be_bytes());
        assert_eq!(png_size(&png), Some((1200, 800)));
        assert_eq!(png_size(&png[..20]), None);
        png[1] = b'J';
        assert_eq!(png_size(&png), None);
    }

    #[test]
    fn snapshot_targets_are_the_probe_and_review_children() {
        for label in [
            WORLD_LABEL,
            FIXTURE_LABEL,
            NAV_LABEL,
            "review-browser-1-1",
            "review-browser-12-3",
        ] {
            assert!(snapshot_target(label).is_ok(), "{label}");
        }
        for label in [
            "main",
            "review-browser-",
            "review-browser-1",
            "review-browser-x-1",
            "review-browser-1-x",
            "review-browser-1-2-3",
            "review-browser0",
        ] {
            assert!(snapshot_target(label).is_err(), "{label}");
        }
    }
}
