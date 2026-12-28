use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use er_protocol::{ErError, ErErrorKind};
use er_service::front_end::TabKey;
use tauri::{AppHandle, Manager, State};

use crate::browser_children::PaneBounds;
use crate::browser_webview::{schedule_apply, tab_key, with_children};
use crate::state::DesktopState;

pub trait Surfaces {
    fn park(&self, label: &str) -> Result<(), String>;
    fn unpark(&self, label: &str, bounds: PaneBounds) -> Result<(), String>;
    fn set_bounds(&self, label: &str, bounds: PaneBounds) -> Result<(), String>;
    fn close(&self, label: &str);
    fn recreate(&self, key: TabKey, label: &str, bounds: PaneBounds) -> Result<String, String>;
    fn refocus(&self);
}

pub trait Present {
    fn change(&self, change: &mut dyn FnMut(&mut Presentation));
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Placement {
    Fresh,
    Parked,
    Shown(PaneBounds),
    Closed,
}

#[derive(Debug, Clone)]
struct Surface {
    label: String,
    placement: Placement,
}

#[derive(Debug, Clone, Default)]
struct Tab {
    desired: Option<PaneBounds>,
    surface: Option<Surface>,
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
#[serde(transparent)]
pub struct LeaseId(pub u64);

#[derive(Debug)]
pub struct Presentation {
    preserves_pages: bool,
    tabs: BTreeMap<TabKey, Tab>,
    selected: Option<TabKey>,
    pane: Option<PaneBounds>,
    last_seq: u64,
    leases: BTreeSet<LeaseId>,
    next_lease: u64,
    closing: Vec<String>,
}

fn usable(bounds: PaneBounds) -> bool {
    [bounds.x, bounds.y, bounds.width, bounds.height]
        .iter()
        .all(|value| value.is_finite())
        && bounds.width >= 1.0
        && bounds.height >= 1.0
}

impl Presentation {
    pub fn new(preserves_pages: bool) -> Self {
        Self {
            preserves_pages,
            tabs: BTreeMap::new(),
            selected: None,
            pane: None,
            last_seq: 0,
            leases: BTreeSet::new(),
            next_lease: 0,
            closing: Vec::new(),
        }
    }

    pub fn preserves_pages(&self) -> bool {
        self.preserves_pages
    }

    pub fn leased(&self) -> bool {
        !self.leases.is_empty()
    }

    pub fn selected(&self) -> Option<TabKey> {
        self.selected
    }

    pub fn label(&self, key: TabKey) -> Option<&str> {
        self.tabs
            .get(&key)?
            .surface
            .as_ref()
            .map(|surface| surface.label.as_str())
    }

    pub fn attach(&mut self, key: TabKey, label: &str) {
        let tab = self.tabs.entry(key).or_default();
        if tab.surface.as_ref().is_some_and(|s| s.label == label) {
            return;
        }
        if let Some(old) = tab.surface.take() {
            if old.placement != Placement::Closed {
                self.closing.push(old.label);
            }
        }
        tab.surface = Some(Surface {
            label: label.to_string(),
            placement: Placement::Fresh,
        });
    }

    pub fn select(&mut self, key: TabKey) {
        if self.selected == Some(key) {
            return;
        }
        self.selected = Some(key);
        self.tabs.entry(key).or_default().desired = self.pane;
    }

    pub fn present(&mut self, key: TabKey, bounds: Option<PaneBounds>, seq: u64) -> bool {
        if seq != 0 {
            if seq <= self.last_seq {
                return false;
            }
            self.last_seq = seq;
        }
        if self.selected == Some(key) {
            self.pane = bounds;
        }
        self.tabs.entry(key).or_default().desired = bounds;
        true
    }

    pub fn conceal(&mut self, key: TabKey) {
        if self.selected == Some(key) {
            self.pane = None;
        }
        if let Some(tab) = self.tabs.get_mut(&key) {
            tab.desired = None;
        }
    }

    pub fn acquire(&mut self) -> LeaseId {
        self.next_lease += 1;
        let lease = LeaseId(self.next_lease);
        self.leases.insert(lease);
        lease
    }

    pub fn release(&mut self, lease: LeaseId) -> bool {
        self.leases.remove(&lease)
    }

    pub fn reset_shell(&mut self) {
        self.leases.clear();
        self.last_seq = 0;
    }

    pub fn close(&mut self, key: TabKey) -> bool {
        if self.selected == Some(key) {
            self.selected = None;
        }
        let Some(surface) = self.tabs.remove(&key).and_then(|tab| tab.surface) else {
            return false;
        };
        if surface.placement != Placement::Closed {
            self.closing.push(surface.label);
        }
        true
    }

    fn target(&self, key: TabKey, tab: &Tab, leased: bool) -> Placement {
        if leased {
            return if self.preserves_pages {
                Placement::Parked
            } else {
                Placement::Closed
            };
        }
        match tab.desired {
            Some(bounds) if self.selected == Some(key) && usable(bounds) => {
                Placement::Shown(bounds)
            }
            _ => Placement::Parked,
        }
    }

    pub fn apply(&mut self, surfaces: &dyn Surfaces) -> Vec<String> {
        let mut errors = Vec::new();
        for label in std::mem::take(&mut self.closing) {
            surfaces.close(&label);
        }
        let leased = self.leased();
        let targets: Vec<(TabKey, Placement)> = self
            .tabs
            .iter()
            .filter(|(_, tab)| tab.surface.is_some())
            .map(|(key, tab)| (*key, self.target(*key, tab, leased)))
            .collect();
        let mut hid = false;
        for (key, target) in &targets {
            let Some(tab) = self.tabs.get_mut(key) else {
                continue;
            };
            let Some(surface) = tab.surface.as_mut() else {
                continue;
            };
            match (surface.placement, *target) {
                (Placement::Fresh | Placement::Shown(_), Placement::Parked) => {
                    hid = true;
                    match surfaces.park(&surface.label) {
                        Ok(()) => surface.placement = Placement::Parked,
                        Err(error) => {
                            errors.push(error);
                            tab.surface = None;
                        }
                    }
                }
                (Placement::Fresh | Placement::Parked | Placement::Shown(_), Placement::Closed) => {
                    hid = true;
                    surfaces.close(&surface.label);
                    surface.placement = Placement::Closed;
                }
                _ => {}
            }
        }
        for (key, target) in targets {
            let Placement::Shown(bounds) = target else {
                continue;
            };
            let Some(tab) = self.tabs.get_mut(&key) else {
                continue;
            };
            let Some(surface) = tab.surface.as_mut() else {
                continue;
            };
            let shown = match surface.placement {
                Placement::Shown(current) if current == bounds => Ok(()),
                Placement::Shown(_) => surfaces.set_bounds(&surface.label, bounds),
                Placement::Fresh | Placement::Parked => surfaces.unpark(&surface.label, bounds),
                Placement::Closed => surfaces
                    .recreate(key, &surface.label, bounds)
                    .map(|label| surface.label = label),
            };
            match shown {
                Ok(()) => surface.placement = Placement::Shown(bounds),
                Err(error) => {
                    errors.push(error);
                    if surface.placement != Placement::Closed {
                        tab.surface = None;
                    }
                }
            }
        }
        if hid {
            surfaces.refocus();
        }
        errors
    }
}

struct Owned {
    model: Presentation,
    scheduled: bool,
    waiters: Vec<tokio::sync::oneshot::Sender<()>>,
}

#[derive(Clone)]
pub struct PresentationOwner {
    inner: Arc<Mutex<Owned>>,
}

impl PresentationOwner {
    pub fn new(preserves_pages: bool) -> Self {
        Self {
            inner: Arc::new(Mutex::new(Owned {
                model: Presentation::new(preserves_pages),
                scheduled: false,
                waiters: Vec::new(),
            })),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Owned> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn change<T>(&self, change: impl FnOnce(&mut Presentation) -> T) -> T {
        change(&mut self.lock().model)
    }

    pub fn acquire(&self) -> (LeaseId, bool, tokio::sync::oneshot::Receiver<()>) {
        let (done, applied) = tokio::sync::oneshot::channel();
        let mut owned = self.lock();
        let lease = owned.model.acquire();
        owned.waiters.push(done);
        (lease, owned.model.preserves_pages(), applied)
    }

    pub fn begin(&self) -> bool {
        let mut owned = self.lock();
        !std::mem::replace(&mut owned.scheduled, true)
    }

    pub fn abandon(&self) {
        let mut owned = self.lock();
        owned.scheduled = false;
        owned.waiters.clear();
    }

    pub fn reset_shell(&self) {
        let mut owned = self.lock();
        owned.model.reset_shell();
        owned.waiters.clear();
    }

    pub fn apply(&self, surfaces: &dyn Surfaces) -> Vec<String> {
        let (errors, waiters) = {
            let mut owned = self.lock();
            owned.scheduled = false;
            let errors = owned.model.apply(surfaces);
            (errors, std::mem::take(&mut owned.waiters))
        };
        for waiter in waiters {
            let _ = waiter.send(());
        }
        errors
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Presented {
    pub pages_preserved: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LeaseGrant {
    pub lease: LeaseId,
    pub pages_preserved: bool,
}

fn owner(app: &AppHandle) -> Result<PresentationOwner, ErError> {
    app.try_state::<PresentationOwner>()
        .map(|owner| owner.inner().clone())
        .ok_or_else(|| ErError {
            kind: ErErrorKind::Internal,
            message: "the browser presentation owner is not running".into(),
        })
}

#[tauri::command]
#[expect(
    clippy::unused_async,
    reason = "an async command runs off the main thread, so a burst of presents coalesces into one apply"
)]
pub async fn browser_present(
    app: AppHandle,
    desktop: State<'_, DesktopState>,
    tab: er_protocol::TabKey,
    bounds: Option<PaneBounds>,
    seq: u64,
) -> Result<Presented, ErError> {
    let owner = owner(&app)?;
    let key = tab_key(&desktop, tab)?;
    with_children(&app, |children| {
        children.present(&desktop, key, bounds, seq)
    })?;
    Ok(Presented {
        pages_preserved: owner.change(|presentation| presentation.preserves_pages()),
    })
}

#[tauri::command]
pub async fn browser_lease_acquire(app: AppHandle) -> Result<LeaseGrant, ErError> {
    let (lease, pages_preserved, applied) = owner(&app)?.acquire();
    schedule_apply(&app);
    applied.await.map_err(|e| ErError {
        kind: ErErrorKind::Internal,
        message: format!("the browser pages were not parked: {e}"),
    })?;
    Ok(LeaseGrant {
        lease,
        pages_preserved,
    })
}

#[tauri::command]
#[expect(
    clippy::unused_async,
    reason = "an async command runs off the main thread, so a release and the next acquire coalesce into one apply"
)]
pub async fn browser_lease_release(app: AppHandle, lease: LeaseId) -> Result<(), ErError> {
    if owner(&app)?.change(|presentation| presentation.release(lease)) {
        schedule_apply(&app);
    }
    Ok(())
}

#[tauri::command]
pub fn browser_close(
    app: AppHandle,
    desktop: State<'_, DesktopState>,
    tab: er_protocol::TabKey,
) -> Result<(), ErError> {
    match tab_key(&desktop, tab) {
        Ok(key) => {
            with_children(&app, |children| children.forget(key));
            Ok(())
        }
        Err(error) if error.kind == ErErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

#[cfg(target_os = "macos")]
pub mod native {
    use objc2::MainThreadMarker;
    use objc2_app_kit::NSResponder;
    use objc2_foundation::{NSPoint, NSRect, NSSize};
    use objc2_web_kit::WKWebView;

    fn webview(platform: &tauri::webview::PlatformWebview) -> Result<&WKWebView, String> {
        let ptr = platform.inner().cast::<WKWebView>();
        // SAFETY: Tauri's macOS PlatformWebview::inner is the live WKWebView pointer, borrowed only inside its main-thread with_webview callback.
        unsafe { ptr.as_ref() }.ok_or_else(|| "null WKWebView".into())
    }

    pub fn park(platform: tauri::webview::PlatformWebview) -> Result<(), String> {
        let _main = MainThreadMarker::new().ok_or("native callback is not on main thread")?;
        let view = webview(&platform)?;
        view.setHidden(true);
        // SAFETY: view is live in this main-thread callback; the parent is retained before it is read.
        if let Some(parent) = unsafe { view.superview() } {
            let bounds = parent.bounds();
            view.setFrame(NSRect::new(
                NSPoint::new(bounds.origin.x + bounds.size.width - 1.0, bounds.origin.y),
                NSSize::new(1.0, 1.0),
            ));
        }
        if let Some(window) = view.window() {
            if let Some(content) = window.contentView() {
                if !window.makeFirstResponder(Some(&content)) {
                    return Err("window refused focus resignation; the page is hidden".into());
                }
            }
        }
        Ok(())
    }

    pub fn focus(platform: tauri::webview::PlatformWebview) -> Result<(), String> {
        let _main = MainThreadMarker::new().ok_or("native callback is not on main thread")?;
        let view = webview(&platform)?;
        let window = view.window().ok_or("shell webview has no window")?;
        let responder: &NSResponder = view;
        if window.makeFirstResponder(Some(responder)) {
            Ok(())
        } else {
            Err("window refused the shell as first responder".into())
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;

    const PANE: PaneBounds = PaneBounds {
        x: 240.0,
        y: 120.0,
        width: 600.0,
        height: 400.0,
    };

    #[derive(Debug, Clone, PartialEq)]
    enum Call {
        Park(String),
        Unpark(String, PaneBounds),
        SetBounds(String, PaneBounds),
        Close(String),
        Recreate(String, String, PaneBounds),
        Refocus,
    }

    #[derive(Default)]
    struct Fake {
        calls: RefCell<Vec<Call>>,
        gone: RefCell<BTreeSet<String>>,
        recreated: RefCell<u64>,
    }

    impl Fake {
        fn take(&self) -> Vec<Call> {
            std::mem::take(&mut *self.calls.borrow_mut())
        }

        fn push(&self, call: Call) {
            self.calls.borrow_mut().push(call);
        }

        fn exists(&self, label: &str) -> Result<(), String> {
            if self.gone.borrow().contains(label) {
                Err(format!("{label} is gone"))
            } else {
                Ok(())
            }
        }
    }

    impl Surfaces for Fake {
        fn park(&self, label: &str) -> Result<(), String> {
            self.exists(label)?;
            self.push(Call::Park(label.into()));
            Ok(())
        }

        fn unpark(&self, label: &str, bounds: PaneBounds) -> Result<(), String> {
            self.exists(label)?;
            self.push(Call::Unpark(label.into(), bounds));
            Ok(())
        }

        fn set_bounds(&self, label: &str, bounds: PaneBounds) -> Result<(), String> {
            self.exists(label)?;
            self.push(Call::SetBounds(label.into(), bounds));
            Ok(())
        }

        fn close(&self, label: &str) {
            self.push(Call::Close(label.into()));
        }

        fn recreate(&self, _: TabKey, label: &str, bounds: PaneBounds) -> Result<String, String> {
            let mut count = self.recreated.borrow_mut();
            *count += 1;
            let new = format!("{label}-again-{count}");
            self.push(Call::Recreate(label.into(), new.clone(), bounds));
            Ok(new)
        }

        fn refocus(&self) {
            self.push(Call::Refocus);
        }
    }

    fn shown_tab(preserves: bool) -> (Presentation, Fake, TabKey) {
        let mut presentation = Presentation::new(preserves);
        let fake = Fake::default();
        let key = TabKey::next();
        presentation.attach(key, "ledger");
        presentation.select(key);
        presentation.present(key, Some(PANE), 1);
        presentation.apply(&fake);
        assert_eq!(fake.take(), vec![Call::Unpark("ledger".into(), PANE)]);
        (presentation, fake, key)
    }

    #[test]
    fn a_lease_parks_every_page() {
        let (mut presentation, fake, shown) = shown_tab(true);
        let background = TabKey::next();
        presentation.attach(background, "invoices");
        presentation.apply(&fake);
        assert_eq!(
            fake.take(),
            vec![Call::Park("invoices".into()), Call::Refocus]
        );

        presentation.acquire();
        presentation.apply(&fake);
        assert_eq!(
            fake.take(),
            vec![Call::Park("ledger".into()), Call::Refocus]
        );
        assert_eq!(presentation.label(shown), Some("ledger"));
        assert!(presentation.leased());
    }

    #[test]
    fn the_last_release_shows_only_the_selected_tab() {
        let (mut presentation, fake, shown) = shown_tab(true);
        let other = TabKey::next();
        presentation.attach(other, "invoices");
        let outer = presentation.acquire();
        let inner = presentation.acquire();
        presentation.apply(&fake);
        fake.take();

        assert!(presentation.release(inner));
        presentation.apply(&fake);
        assert_eq!(fake.take(), vec![]);

        assert!(presentation.release(outer));
        presentation.apply(&fake);
        assert_eq!(fake.take(), vec![Call::Unpark("ledger".into(), PANE)]);
        assert_eq!(presentation.selected(), Some(shown));
    }

    #[test]
    fn a_page_comes_back_at_the_bounds_presented_while_it_was_parked() {
        let (mut presentation, fake, shown) = shown_tab(true);
        let lease = presentation.acquire();
        presentation.apply(&fake);
        fake.take();
        let moved = PaneBounds {
            width: 480.0,
            ..PANE
        };
        presentation.present(shown, Some(moved), 2);
        presentation.apply(&fake);
        assert_eq!(fake.take(), vec![]);

        presentation.release(lease);
        presentation.apply(&fake);
        assert_eq!(fake.take(), vec![Call::Unpark("ledger".into(), moved)]);
    }

    #[test]
    fn a_late_release_after_the_tab_closed_shows_nothing_for_it() {
        let (mut presentation, fake, shown) = shown_tab(true);
        let lease = presentation.acquire();
        presentation.apply(&fake);
        fake.take();

        assert!(presentation.close(shown));
        presentation.apply(&fake);
        assert_eq!(fake.take(), vec![Call::Close("ledger".into())]);

        presentation.release(lease);
        presentation.apply(&fake);
        assert_eq!(fake.take(), vec![]);
        assert_eq!(presentation.label(shown), None);
        assert_eq!(presentation.selected(), None);
    }

    #[test]
    fn zero_bounds_never_unpark() {
        let mut presentation = Presentation::new(true);
        let fake = Fake::default();
        let key = TabKey::next();
        presentation.attach(key, "ledger");
        presentation.select(key);
        for bounds in [
            PaneBounds { width: 0.0, ..PANE },
            PaneBounds {
                height: 0.5,
                ..PANE
            },
            PaneBounds {
                width: f64::NAN,
                ..PANE
            },
        ] {
            presentation.present(key, Some(bounds), 0);
            presentation.apply(&fake);
            let calls = fake.take();
            assert!(
                calls.iter().all(|call| !matches!(call, Call::Unpark(..))),
                "{bounds:?}: {calls:?}"
            );
        }
    }

    #[test]
    fn a_duplicate_or_unknown_release_is_a_no_op() {
        let (mut presentation, fake, _) = shown_tab(true);
        let first = presentation.acquire();
        let second = presentation.acquire();
        presentation.apply(&fake);
        fake.take();

        assert!(presentation.release(first));
        assert!(!presentation.release(first));
        assert!(!presentation.release(LeaseId(9_999)));
        presentation.apply(&fake);
        assert_eq!(fake.take(), vec![]);
        assert!(presentation.leased());

        assert!(presentation.release(second));
        presentation.apply(&fake);
        assert_eq!(fake.take(), vec![Call::Unpark("ledger".into(), PANE)]);
    }

    #[test]
    fn without_preserved_pages_a_lease_closes_and_the_release_recreates_the_selected_page() {
        let (mut presentation, fake, shown) = shown_tab(false);
        let background = TabKey::next();
        presentation.attach(background, "invoices");
        presentation.apply(&fake);
        fake.take();

        let lease = presentation.acquire();
        presentation.apply(&fake);
        let mut closed = fake.take();
        closed.sort_by_key(|call| format!("{call:?}"));
        assert_eq!(
            closed,
            vec![
                Call::Close("invoices".into()),
                Call::Close("ledger".into()),
                Call::Refocus
            ]
        );

        presentation.release(lease);
        presentation.apply(&fake);
        assert_eq!(
            fake.take(),
            vec![Call::Recreate(
                "ledger".into(),
                "ledger-again-1".into(),
                PANE
            )]
        );
        assert_eq!(presentation.label(shown), Some("ledger-again-1"));

        presentation.select(background);
        presentation.present(background, Some(PANE), 2);
        presentation.apply(&fake);
        assert_eq!(
            fake.take(),
            vec![
                Call::Park("ledger-again-1".into()),
                Call::Recreate("invoices".into(), "invoices-again-2".into(), PANE),
                Call::Refocus
            ]
        );
    }

    #[test]
    fn a_closed_page_is_not_closed_again_when_its_tab_goes() {
        let (mut presentation, fake, shown) = shown_tab(false);
        presentation.acquire();
        presentation.apply(&fake);
        fake.take();
        presentation.close(shown);
        presentation.apply(&fake);
        assert_eq!(fake.take(), vec![]);
    }

    #[test]
    fn ten_quick_tab_switches_end_with_only_the_selected_page_shown() {
        let mut presentation = Presentation::new(true);
        let fake = Fake::default();
        let tabs: Vec<TabKey> = (0..3).map(|_| TabKey::next()).collect();
        for (index, key) in tabs.iter().enumerate() {
            presentation.attach(*key, &format!("page-{index}"));
        }
        let mut seq = 0;
        for round in 0..10 {
            let key = tabs[round % tabs.len()];
            presentation.select(key);
            seq += 1;
            presentation.present(key, Some(PANE), seq);
            if round % 3 == 0 {
                presentation.apply(&fake);
            }
        }
        presentation.apply(&fake);
        let mut visible = BTreeSet::new();
        for call in fake.take() {
            match call {
                Call::Unpark(label, _) => {
                    visible.insert(label);
                }
                Call::Park(label) => {
                    visible.remove(&label);
                }
                _ => {}
            }
        }
        let selected = tabs[9 % tabs.len()];
        assert_eq!(presentation.selected(), Some(selected));
        assert_eq!(
            visible.into_iter().collect::<Vec<_>>(),
            vec![presentation.label(selected).unwrap_or_default().to_string()]
        );
    }

    #[test]
    fn a_newly_selected_tab_takes_the_panes_bounds_and_the_old_one_parks_first() {
        let (mut presentation, fake, _) = shown_tab(true);
        let next = TabKey::next();
        presentation.attach(next, "invoices");
        presentation.select(next);
        presentation.apply(&fake);
        assert_eq!(
            fake.take(),
            vec![
                Call::Park("ledger".into()),
                Call::Unpark("invoices".into(), PANE),
                Call::Refocus
            ]
        );
    }

    #[test]
    fn a_stale_present_is_ignored() {
        let (mut presentation, fake, shown) = shown_tab(true);
        assert!(presentation.present(shown, None, 3));
        assert!(!presentation.present(shown, Some(PANE), 2));
        presentation.apply(&fake);
        assert_eq!(
            fake.take(),
            vec![Call::Park("ledger".into()), Call::Refocus]
        );
    }

    #[test]
    fn moving_the_pane_moves_only_the_shown_page() {
        let (mut presentation, fake, shown) = shown_tab(true);
        let moved = PaneBounds { x: 300.0, ..PANE };
        presentation.present(shown, Some(moved), 2);
        presentation.apply(&fake);
        assert_eq!(fake.take(), vec![Call::SetBounds("ledger".into(), moved)]);
        presentation.present(shown, Some(moved), 3);
        presentation.apply(&fake);
        assert_eq!(fake.take(), vec![]);
    }

    #[test]
    fn a_page_that_vanished_is_forgotten_and_not_retried() {
        let (mut presentation, fake, shown) = shown_tab(true);
        fake.gone.borrow_mut().insert("ledger".into());
        presentation.acquire();
        let errors = presentation.apply(&fake);
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert_eq!(presentation.label(shown), None);
        fake.take();
        presentation.apply(&fake);
        assert_eq!(fake.take(), vec![]);
    }

    #[test]
    fn a_new_child_for_a_tab_closes_the_old_one() {
        let (mut presentation, fake, shown) = shown_tab(true);
        presentation.attach(shown, "ledger-2");
        presentation.apply(&fake);
        assert_eq!(
            fake.take(),
            vec![
                Call::Close("ledger".into()),
                Call::Unpark("ledger-2".into(), PANE)
            ]
        );
    }

    #[test]
    fn a_shell_reload_drops_its_leases_and_accepts_presents_from_one_again() {
        let (mut presentation, fake, shown) = shown_tab(true);
        presentation.acquire();
        presentation.present(shown, Some(PANE), 40);
        presentation.apply(&fake);
        fake.take();

        presentation.reset_shell();
        assert!(!presentation.leased());
        let moved = PaneBounds {
            height: 300.0,
            ..PANE
        };
        assert!(presentation.present(shown, Some(moved), 1));
        presentation.apply(&fake);
        assert_eq!(fake.take(), vec![Call::Unpark("ledger".into(), moved)]);
    }

    #[test]
    fn a_reload_or_an_abandoned_apply_lets_waiting_leases_go() {
        let owner = PresentationOwner::new(true);
        let (_, _, mut first) = owner.acquire();
        assert!(owner.begin());
        owner.abandon();
        assert!(first
            .try_recv()
            .is_err_and(|e| e == tokio::sync::oneshot::error::TryRecvError::Closed));
        assert!(owner.begin());

        let (_, _, mut second) = owner.acquire();
        owner.reset_shell();
        assert!(second
            .try_recv()
            .is_err_and(|e| e == tokio::sync::oneshot::error::TryRecvError::Closed));
        assert!(!owner.change(|presentation| presentation.leased()));
    }

    #[test]
    fn the_owner_answers_a_lease_only_after_it_applied() {
        let owner = PresentationOwner::new(true);
        let fake = Fake::default();
        let key = TabKey::next();
        owner.change(|p| {
            p.attach(key, "ledger");
            p.select(key);
            p.present(key, Some(PANE), 1);
        });
        assert!(owner.begin());
        assert!(!owner.begin());
        owner.apply(&fake);
        fake.take();

        let (_, preserved, mut applied) = owner.acquire();
        assert!(preserved);
        assert!(applied.try_recv().is_err());
        assert!(owner.begin());
        owner.apply(&fake);
        assert_eq!(
            fake.take(),
            vec![Call::Park("ledger".into()), Call::Refocus]
        );
        assert_eq!(applied.try_recv(), Ok(()));
        assert!(owner.begin());
    }
}
