use er_protocol::{ErError, ErErrorKind};
use er_service::front_end::TabKey;
use url::Url;

use crate::browser_nav::normalize_address;
use crate::browser_registry::BrowserRegistry;
use crate::browser_webview::{
    invalid_address, open_step, tab_browser, tab_key, BrowserWebviewState, OpenStep, TabWebviews,
};
use crate::state::DesktopState;
use crate::view_state::{BrowserLayout, TabBrowserState, ViewStateHandle};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PaneBounds {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageStep {
    Back,
    Forward,
    Stop,
    Reload,
}

pub trait ChildWebviews {
    fn url(&self, label: &str) -> Option<Option<Url>>;
    fn create(&self, key: TabKey, label: &str, target: Url) -> Result<(), String>;
    fn load(&self, label: &str, target: Url) -> Result<(), String>;
    fn place(&self, label: &str, bounds: PaneBounds) -> Result<(), String>;
    fn show(&self, label: &str, annotate: bool) -> Result<(), String>;
    fn park(&self, label: &str);
    fn close(&self, label: &str);
    fn refocus(&self);
    fn announce(&self, label: &str);
    fn step(&self, label: &str, step: PageStep) -> Result<(), String>;
}

struct Opened {
    label: String,
    shown: bool,
}

pub struct TabChildren<'a> {
    pub children: &'a dyn ChildWebviews,
    pub browsers: &'a BrowserRegistry,
    pub state: &'a BrowserWebviewState,
}

fn failed(message: impl std::fmt::Display) -> ErError {
    ErError {
        kind: ErErrorKind::Internal,
        message: message.to_string(),
    }
}

fn blank(url: &str) -> bool {
    url.is_empty() || url == "about:blank"
}

fn saved(view: &ViewStateHandle, key: TabKey) -> Result<TabBrowserState, ErError> {
    tab_browser(view, key).map_err(failed)
}

fn is_active(desktop: &DesktopState, key: TabKey) -> bool {
    desktop.service.registry().tabs_view().active == Some(key)
}

pub fn speaks_for_active_tab(
    browsers: &BrowserRegistry,
    desktop: &DesktopState,
    label: &str,
) -> bool {
    browsers
        .tab_for_label(label)
        .is_some_and(|(key, _)| is_active(desktop, key))
}

impl TabChildren<'_> {
    fn child(&self, key: TabKey) -> Option<(String, Option<Url>)> {
        let label = self.browsers.label(key)?;
        let url = self.children.url(&label)?;
        Some((label, url))
    }

    pub fn hide_all(&self) {
        self.state.clear_awaiting();
        for label in self.browsers.labels() {
            self.children.park(&label);
        }
        self.children.refocus();
    }

    pub fn park(&self, key: TabKey) {
        self.state.clear_awaiting();
        if let Some(label) = self.browsers.label(key) {
            self.children.park(&label);
        }
        self.children.refocus();
    }

    pub fn place(
        &self,
        desktop: &DesktopState,
        key: TabKey,
        bounds: PaneBounds,
    ) -> Result<(), ErError> {
        self.state.set_pane_bounds(bounds);
        if !is_active(desktop, key) {
            return Ok(());
        }
        let browser = saved(&desktop.view, key)?;
        if browser.layout == BrowserLayout::Hidden || blank(browser.url.trim()) {
            return Ok(());
        }
        let Some((label, _)) = self.child(key) else {
            return Ok(());
        };
        self.children.place(&label, bounds).map_err(failed)?;
        self.show_awaiting(key, &label)
    }

    fn show_awaiting(&self, key: TabKey, label: &str) -> Result<(), ErError> {
        if !self.state.take_awaiting(label) {
            return Ok(());
        }
        let annotate = self.state.tab_annotate_mode(key);
        self.children.show(label, annotate).map_err(failed)
    }

    fn reveal(&self, key: TabKey) -> Result<(), ErError> {
        let shown = self.browsers.label(key);
        for label in self.browsers.labels() {
            if shown.as_ref() != Some(&label) {
                self.children.park(&label);
            }
        }
        self.children.refocus();
        let Some(label) = shown else {
            return Ok(());
        };
        self.state.clear_awaiting();
        let placed = self.state.pane_bounds();
        match placed {
            Some(bounds) => {
                self.children.place(&label, bounds).map_err(failed)?;
                let annotate = self.state.tab_annotate_mode(key);
                self.children.show(&label, annotate).map_err(failed)?;
            }
            None => {
                self.children.park(&label);
                self.state.await_bounds(&label);
            }
        }
        match self.state.pane_bounds() {
            Some(latest) if placed != Some(latest) => {
                self.children.place(&label, latest).map_err(failed)?;
                self.show_awaiting(key, &label)
            }
            _ => Ok(()),
        }
    }

    fn open(&self, key: TabKey, url: &str, navigate: bool) -> Result<Opened, ErError> {
        let child = self.child(key);
        let current = child.as_ref().map(|(_, url)| url.as_ref());
        let step = open_step(current, url, navigate).map_err(|e| invalid_address(&e))?;
        match (step, child) {
            (OpenStep::Show, Some((label, _))) => Ok(Opened { label, shown: true }),
            (OpenStep::Navigate(target), Some((label, _))) => {
                self.children.load(&label, target).map_err(failed)?;
                Ok(Opened {
                    label,
                    shown: false,
                })
            }
            (OpenStep::Create(target) | OpenStep::Navigate(target), _) => {
                let entry = self.browsers.bump(key);
                self.children
                    .create(key, &entry.label, target)
                    .map_err(failed)?;
                Ok(Opened {
                    label: entry.label,
                    shown: false,
                })
            }
            (OpenStep::Show, None) => Err(failed("the tab has no review browser to show")),
        }
    }

    fn load_hidden(&self, key: TabKey, url: &str) -> Result<(), ErError> {
        let Some((label, current)) = self.child(key) else {
            return Ok(());
        };
        let step = open_step(Some(current.as_ref()), url, true).map_err(|e| invalid_address(&e))?;
        if let OpenStep::Navigate(target) = step {
            self.children.load(&label, target).map_err(failed)?;
        }
        Ok(())
    }

    pub fn open_tab_browser(
        &self,
        view: &ViewStateHandle,
        key: TabKey,
        navigate: bool,
    ) -> Result<(), ErError> {
        self.hide_all();
        let browser = saved(view, key)?;
        if browser.layout == BrowserLayout::Hidden && navigate {
            return self.navigate_hidden(view, key);
        }
        if browser.layout == BrowserLayout::Hidden {
            return Ok(());
        }
        let url = browser.url.trim();
        if blank(url) {
            return Ok(());
        }
        self.state.set_tab_annotate_mode(key, browser.annotate_mode);
        self.open(key, url, navigate)?;
        self.reveal(key)
    }

    pub fn navigate_hidden(&self, view: &ViewStateHandle, key: TabKey) -> Result<(), ErError> {
        let browser = saved(view, key)?;
        let url = browser.url.trim();
        if blank(url) {
            return Ok(());
        }
        self.load_hidden(key, url)
    }

    pub fn sync_chrome(&self, view: &ViewStateHandle, key: TabKey) -> Result<(), ErError> {
        let browser = saved(view, key)?;
        if browser.layout == BrowserLayout::Hidden {
            return Ok(());
        }
        self.state.set_tab_annotate_mode(key, browser.annotate_mode);
        if blank(browser.url.trim()) {
            return Ok(());
        }
        self.reveal(key)
    }

    pub fn open_page(
        &self,
        desktop: &DesktopState,
        url: &str,
        tab: er_protocol::TabKey,
        navigate: bool,
    ) -> Result<(), ErError> {
        let key = tab_key(desktop, tab)?;
        if navigate {
            normalize_address(url).map_err(|e| invalid_address(&e))?;
        }
        if !is_active(desktop, key) {
            return if navigate {
                self.load_hidden(key, url)
            } else {
                Ok(())
            };
        }
        let opened = self
            .open(key, url, navigate)
            .inspect_err(|_| self.hide_all())?;
        tab_key(desktop, tab).inspect_err(|_| {
            self.children.park(&opened.label);
            self.children.close(&opened.label);
            self.forget(key);
        })?;
        if is_active(desktop, key) {
            self.reveal(key)?;
            if opened.shown {
                self.children.announce(&opened.label);
            }
            Ok(())
        } else {
            self.park(key);
            Ok(())
        }
    }

    pub fn step_history(
        &self,
        desktop: &DesktopState,
        tab: er_protocol::TabKey,
        step: PageStep,
    ) -> Result<(), ErError> {
        self.step(desktop, tab_key(desktop, tab)?, step).map(|_| ())
    }

    pub fn step(
        &self,
        desktop: &DesktopState,
        key: TabKey,
        step: PageStep,
    ) -> Result<bool, ErError> {
        if !is_active(desktop, key) {
            return Ok(false);
        }
        let Some((label, _)) = self.child(key) else {
            return Ok(false);
        };
        self.children.step(&label, step).map_err(failed)?;
        Ok(true)
    }

    pub fn forget(&self, key: TabKey) {
        self.state.clear_awaiting();
        if let Some(entry) = self.browsers.remove(key) {
            self.children.park(&entry.label);
            self.children.close(&entry.label);
        }
        self.state.forget(key);
    }

    pub fn suspend(&self) {
        self.state.clear_awaiting();
        for key in self.browsers.keys() {
            if let Some(label) = self.browsers.label(key) {
                self.children.park(&label);
                self.children.close(&label);
            }
            self.browsers.bump(key);
        }
        self.children.refocus();
    }

    pub fn current(&self, label: &str) -> Option<TabKey> {
        self.browsers.tab_for_label(label).map(|(key, _)| key)
    }
}

impl TabWebviews for TabChildren<'_> {
    fn show(&self, view: &ViewStateHandle, key: TabKey) -> Result<(), ErError> {
        self.open_tab_browser(view, key, false)
    }

    fn navigate(&self, view: &ViewStateHandle, key: TabKey) -> Result<(), ErError> {
        self.open_tab_browser(view, key, true)
    }

    fn navigate_hidden(&self, view: &ViewStateHandle, key: TabKey) -> Result<(), ErError> {
        TabChildren::navigate_hidden(self, view, key)
    }

    fn sync_chrome(&self, view: &ViewStateHandle, key: TabKey, _: bool) -> Result<(), ErError> {
        TabChildren::sync_chrome(self, view, key)
    }

    fn step(&self, desktop: &DesktopState, key: TabKey, step: PageStep) -> Result<bool, ErError> {
        TabChildren::step(self, desktop, key, step)
    }
}
