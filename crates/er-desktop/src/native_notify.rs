//! Native OS notifications for inbox events.
//!
//! macOS posts through `UNUserNotificationCenter` so banners still appear while
//! Easy Review is focused. Other platforms use `tauri-plugin-notification`
//! from this module.

use std::sync::{Arc, Mutex};

#[cfg(not(target_os = "macos"))]
use tauri_plugin_notification::NotificationExt;

use er_service::app_records::inbox::InboxItem;
use tauri::AppHandle;

use crate::state::DesktopState;

pub fn initialize(app: &AppHandle) {
    imp::initialize(app);
}

/// Queue a banner. Returns `false` when this process cannot deliver (no app
/// bundle, or the platform backend refused the request).
#[cfg(target_os = "macos")]
pub fn show(title: &str, body: &str) -> bool {
    imp::show(title, body)
}

#[cfg(target_os = "macos")]
mod imp {
    use super::AppHandle;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::OnceLock;

    use block2::RcBlock;
    use objc2::rc::Retained;
    use objc2::runtime::{Bool, NSObject, NSObjectProtocol, ProtocolObject};
    use objc2::{define_class, msg_send, AnyThread};
    use objc2_foundation::{NSBundle, NSError, NSString};
    use objc2_user_notifications::{
        UNAuthorizationOptions, UNMutableNotificationContent, UNNotification,
        UNNotificationPresentationOptions, UNNotificationRequest, UNNotificationResponse,
        UNNotificationSound, UNNotificationTrigger, UNUserNotificationCenter,
        UNUserNotificationCenterDelegate,
    };
    use tauri::Manager;

    static APP_HANDLE: OnceLock<AppHandle> = OnceLock::new();
    static DELEGATE: OnceLock<Retained<ErInboxNotificationDelegate>> = OnceLock::new();
    static NEXT_ID: AtomicU64 = AtomicU64::new(1);

    /// `UNUserNotificationCenter` aborts if `NSBundle` has no identifier, which
    /// is the case for `tauri-dev` and `cargo test` binaries.
    fn is_bundled() -> bool {
        NSBundle::mainBundle().bundleIdentifier().is_some()
    }

    fn current_center() -> Option<Retained<UNUserNotificationCenter>> {
        if !is_bundled() {
            return None;
        }
        Some(UNUserNotificationCenter::currentNotificationCenter())
    }

    define_class!(
        #[unsafe(super(NSObject))]
        #[name = "ErInboxNotificationDelegate"]
        struct ErInboxNotificationDelegate;

        unsafe impl NSObjectProtocol for ErInboxNotificationDelegate {}

        unsafe impl UNUserNotificationCenterDelegate for ErInboxNotificationDelegate {
            #[unsafe(method(userNotificationCenter:willPresentNotification:withCompletionHandler:))]
            fn will_present(
                &self,
                _center: &UNUserNotificationCenter,
                _notification: &UNNotification,
                completion: &block2::DynBlock<dyn Fn(UNNotificationPresentationOptions)>,
            ) {
                let opts = UNNotificationPresentationOptions::Banner
                    | UNNotificationPresentationOptions::List
                    | UNNotificationPresentationOptions::Sound;
                completion.call((opts,));
            }

            #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
            fn did_receive(
                &self,
                _center: &UNUserNotificationCenter,
                _response: &UNNotificationResponse,
                completion: &block2::DynBlock<dyn Fn()>,
            ) {
                if let Some(handle) = APP_HANDLE.get() {
                    if let Some(window) = handle.get_webview_window("main") {
                        let _ = window.show();
                        let _ = window.set_focus();
                    }
                }
                completion.call(());
            }
        }
    );

    impl ErInboxNotificationDelegate {
        fn new() -> Retained<Self> {
            // SAFETY: `init` is NSObject's designated initializer, sent once to a
            // fresh allocation whose ivars are already set.
            unsafe { msg_send![super(Self::alloc().set_ivars(())), init] }
        }
    }

    pub fn initialize(app: &AppHandle) {
        let _ = APP_HANDLE.set(app.clone());
        let Some(center) = current_center() else {
            log::info!(
                "macOS notifications: skipped (not a bundled app). \
                 Launch Easy Review.app for banners."
            );
            return;
        };

        let delegate = ErInboxNotificationDelegate::new();
        let proto = ProtocolObject::from_ref(&*delegate);
        center.setDelegate(Some(proto));
        let _ = DELEGATE.set(delegate);

        let options = UNAuthorizationOptions::Alert | UNAuthorizationOptions::Sound;
        let handler = RcBlock::new(|granted: Bool, err: *mut NSError| {
            // SAFETY: the completion handler receives either null or an NSError
            // that stays alive for the duration of the call.
            if let Some(err) = unsafe { err.as_ref() } {
                log::error!(
                    "macOS notifications: authorization failed: {}",
                    err.localizedDescription()
                );
                return;
            }
            if granted.as_bool() {
                log::info!("macOS notifications: authorization granted");
            } else {
                log::warn!(
                    "macOS notifications: authorization denied. \
                     Enable Easy Review in System Settings → Notifications."
                );
            }
        });
        center.requestAuthorizationWithOptions_completionHandler(options, &handler);
    }

    pub fn show(title: &str, body: &str) -> bool {
        let Some(center) = current_center() else {
            log::debug!("macOS notifications: skipped (not a bundled app)");
            return false;
        };

        let content = UNMutableNotificationContent::new();
        content.setTitle(&NSString::from_str(title));
        content.setBody(&NSString::from_str(body));
        content.setSound(Some(&UNNotificationSound::defaultSound()));

        let id = format!("er-inbox-{}", NEXT_ID.fetch_add(1, Ordering::Relaxed));
        let request = UNNotificationRequest::requestWithIdentifier_content_trigger(
            &NSString::from_str(&id),
            &content,
            None::<&UNNotificationTrigger>,
        );

        let handler = RcBlock::new(|err: *mut NSError| {
            // SAFETY: the completion handler receives either null or an NSError
            // that stays alive for the duration of the call.
            if let Some(err) = unsafe { err.as_ref() } {
                log::error!(
                    "macOS notifications: could not deliver banner: {}",
                    err.localizedDescription()
                );
            }
        });
        center.addNotificationRequest_withCompletionHandler(&request, Some(&handler));
        true
    }
}

#[cfg(not(target_os = "macos"))]
mod imp {
    use super::AppHandle;

    pub fn initialize(_app: &AppHandle) {}
}

fn show_native_notification(app: Option<&tauri::AppHandle>, title: &str, body: &str) -> bool {
    #[cfg(target_os = "macos")]
    {
        let _ = app;
        crate::native_notify::show(title, body)
    }
    #[cfg(not(target_os = "macos"))]
    {
        match app {
            Some(app) => app
                .notification()
                .builder()
                .title(title)
                .body(body)
                .show()
                .is_ok(),
            None => {
                log::debug!("native notification skipped (no AppHandle yet)");
                false
            }
        }
    }
}

/// The owner's notifier: shows an item the owner decided to notify, through
/// the app handle once setup has stored it.
pub fn native_notifier(
    app_handle_state: Arc<Mutex<Option<tauri::AppHandle>>>,
) -> impl Fn(&InboxItem) -> bool + Send + Sync + 'static {
    move |item| maybe_send_native_notification(&app_handle_state, item)
}

/// Shows `item`, and answers whether it was shown.
fn maybe_send_native_notification(
    app_handle_state: &Arc<Mutex<Option<tauri::AppHandle>>>,
    item: &InboxItem,
) -> bool {
    let handle = app_handle_state.lock().ok().and_then(|g| g.clone());
    show_native_notification(handle.as_ref(), &item.title, &item.body)
}

/// Shows a test banner, or says how to get one when the system would not.
pub(crate) fn show_test_notification(state: &DesktopState) -> Result<(), String> {
    let handle = state.tauri_app_handle.lock().ok().and_then(|g| g.clone());
    if show_native_notification(handle.as_ref(), "Easy Review", "Test notification") {
        Ok(())
    } else {
        Err(
            "Could not send a native notification. Launch the installed Easy Review.app \
             and enable notifications in System Settings."
                .into(),
        )
    }
}
