use er_protocol::{ErError, ErErrorKind};
use tauri::AppHandle;
use tauri::Manager;

const FIXTURE_LABEL: &str = "parking-proof";
const WORLD_LABEL: &str = "content-world-proof";
const WORLD_NAME: &str = "er-annotation";
const HANDLER_NAME: &str = "erAnnotation";
const INBOX_CAP: usize = 200;

const PROBE_RUNTIME: &str = r#"(() => {
  const post = (message) => window.webkit.messageHandlers.erAnnotation.postMessage(JSON.stringify(message));
  const docId = crypto.randomUUID ? crypto.randomUUID() : String(Math.random()).slice(2);
  window.__erRuntime = {
    receive(message) {
      if (message && message.type === 'ping') post({type: 'pong', docId, id: message.id ?? null});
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
    let (tx, rx) = tokio::sync::oneshot::channel();
    view.with_webview(move |platform| {
        let _ = tx.send(mac::apply(platform, &label, variant, park));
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
        let label = crate::browser_webview::webview_label(tab_idx);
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
    let (tx, rx) = tokio::sync::oneshot::channel();
    shell
        .with_webview(move |platform| {
            let _ = tx.send(mac::focus(platform));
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
    if app
        .get_webview(&crate::browser_webview::webview_label(tab_idx))
        .is_none()
    {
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

struct Inbox {
    messages: std::collections::VecDeque<RuntimeMessage>,
    dropped: usize,
}

static INBOX: std::sync::Mutex<Inbox> = std::sync::Mutex::new(Inbox {
    messages: std::collections::VecDeque::new(),
    dropped: 0,
});

fn inbox() -> std::sync::MutexGuard<'static, Inbox> {
    INBOX
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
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
    let mut inbox = inbox();
    if inbox.messages.len() >= INBOX_CAP {
        inbox.messages.pop_front();
        inbox.dropped += 1;
    }
    inbox.messages.push_back(RuntimeMessage {
        label: label.into(),
        body,
        is_main_frame,
        frame_url: frame_url.map(Into::into),
        world_name: world_name.map(Into::into),
    });
}

fn drain_inbox() -> (Vec<RuntimeMessage>, usize) {
    let mut inbox = inbox();
    let dropped = std::mem::take(&mut inbox.dropped);
    (inbox.messages.drain(..).collect(), dropped)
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
    let (tx, rx) = tokio::sync::oneshot::channel();
    view.with_webview(move |platform| {
        let _ = tx.send(mac::install(platform, &label, &script));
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

pub async fn post_to_runtime(view: &tauri::Webview, json: &str) -> Result<(), ErError> {
    let call = runtime_call(json).map_err(|e| error(ErErrorKind::Invalid, e))?;
    let (tx, rx) = tokio::sync::oneshot::channel();
    view.with_webview(move |platform| {
        let _ = tx.send(mac::post(platform, &call));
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

pub fn clear() {
    mac::clear();
}

mod mac {
    use std::cell::RefCell;

    use objc2::rc::Retained;
    use objc2::runtime::{NSObject, NSObjectProtocol, ProtocolObject};
    use objc2::{define_class, msg_send, DefinedClass, MainThreadMarker, MainThreadOnly, Message};
    use objc2_app_kit::{NSResponder, NSView, NSWindow, NSWindowOrderingMode};
    use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};
    use objc2_web_kit::{
        WKContentWorld, WKScriptMessage, WKScriptMessageHandler, WKUserContentController,
        WKUserScript, WKUserScriptInjectionTime, WKWebView,
    };

    use super::{Observation, Variant, HANDLER_NAME, WORLD_NAME};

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
}
