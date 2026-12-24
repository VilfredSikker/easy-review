use er_protocol::{ErError, ErErrorKind};
use er_service::front_end::TabKey;
use url::Url;

use crate::browser_nav::normalize_address;
use crate::browser_presentation::{Present, Presentation, Surfaces};
use crate::browser_registry::BrowserRegistry;
use crate::browser_webview::{
    invalid_address, open_step, tab_browser, tab_key, BrowserWebviewState, OpenStep, TabWebviews,
};
use crate::state::DesktopState;
use crate::view_state::{BrowserLayout, TabBrowserState, ViewStateHandle};

#[derive(Debug, Clone, Copy, PartialEq, serde::Deserialize)]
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
    pub presenter: &'a dyn Present,
}

pub struct ChildSurfaces<'a> {
    pub children: &'a dyn ChildWebviews,
    pub browsers: &'a BrowserRegistry,
    pub state: &'a BrowserWebviewState,
    pub view: Option<&'a ViewStateHandle>,
}

impl ChildSurfaces<'_> {
    fn exists(&self, label: &str) -> Result<(), String> {
        match self.children.url(label) {
            Some(_) => Ok(()),
            None => Err(format!("the review browser {label} is gone")),
        }
    }

    fn annotate(&self, label: &str) -> bool {
        self.browsers
            .tab_for_label(label)
            .is_some_and(|(key, _)| self.state.tab_annotate_mode(key))
    }
}

impl Surfaces for ChildSurfaces<'_> {
    fn park(&self, label: &str) -> Result<(), String> {
        self.exists(label)?;
        self.children.park(label);
        Ok(())
    }

    fn unpark(&self, label: &str, bounds: PaneBounds) -> Result<(), String> {
        self.exists(label)?;
        self.children.place(label, bounds)?;
        self.children.show(label, self.annotate(label))
    }

    fn set_bounds(&self, label: &str, bounds: PaneBounds) -> Result<(), String> {
        self.exists(label)?;
        self.children.place(label, bounds)
    }

    fn close(&self, label: &str) {
        if let (Some((key, _)), Some(Some(url))) =
            (self.browsers.tab_for_label(label), self.children.url(label))
        {
            self.state.page_committed(key, label, url);
        }
        self.children.close(label);
    }

    fn recreate(&self, key: TabKey, label: &str, bounds: PaneBounds) -> Result<String, String> {
        if self.browsers.label(key).as_deref() != Some(label) {
            return Err(format!("the review browser {label} is gone"));
        }
        let saved = || {
            let browser = tab_browser(self.view?, key).ok()?;
            normalize_address(browser.url.trim()).ok()
        };
        let url = self
            .state
            .committed_page(key, label)
            .or_else(saved)
            .ok_or_else(|| format!("no page to reopen for {label}"))?;
        let entry = self.browsers.bump(key);
        self.children.create(key, &entry.label, url)?;
        self.children.place(&entry.label, bounds)?;
        self.children
            .show(&entry.label, self.state.tab_annotate_mode(key))?;
        Ok(entry.label)
    }

    fn refocus(&self) {
        self.children.refocus();
    }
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

    fn present_change(&self, change: impl FnOnce(&mut Presentation)) {
        let mut change = Some(change);
        self.presenter.change(&mut |presentation| {
            if let Some(change) = change.take() {
                change(presentation);
            }
        });
    }

    pub fn present(
        &self,
        desktop: &DesktopState,
        key: TabKey,
        bounds: Option<PaneBounds>,
        seq: u64,
    ) -> Result<(), ErError> {
        let active = is_active(desktop, key);
        let browser = saved(&desktop.view, key)?;
        let bounds = bounds.filter(|_| {
            active && browser.layout != BrowserLayout::Hidden && !blank(browser.url.trim())
        });
        self.present_change(|presentation| {
            if active {
                presentation.select(key);
            }
            presentation.present(key, bounds, seq);
        });
        Ok(())
    }

    pub fn conceal(&self, key: TabKey) {
        self.present_change(|presentation| presentation.conceal(key));
    }

    fn reveal(&self, key: TabKey) {
        self.present_change(|presentation| presentation.select(key));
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
                let mut leased = false;
                self.present_change(|presentation| {
                    leased = presentation.leased();
                    presentation.attach(key, &entry.label);
                });
                if leased {
                    self.children.park(&entry.label);
                }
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
        let browser = saved(view, key)?;
        if browser.layout == BrowserLayout::Hidden {
            self.conceal(key);
            return if navigate {
                self.navigate_hidden(view, key)
            } else {
                Ok(())
            };
        }
        let url = browser.url.trim();
        if blank(url) {
            self.conceal(key);
            return Ok(());
        }
        self.state.set_tab_annotate_mode(key, browser.annotate_mode);
        self.open(key, url, navigate)?;
        self.reveal(key);
        Ok(())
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
        self.reveal(key);
        Ok(())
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
        self.reveal(key);
        let opened = self
            .open(key, url, navigate)
            .inspect_err(|_| self.conceal(key))?;
        tab_key(desktop, tab).inspect_err(|_| self.forget(key))?;
        if is_active(desktop, key) {
            self.reveal(key);
            if opened.shown {
                self.children.announce(&opened.label);
            }
        } else {
            self.conceal(key);
        }
        Ok(())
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
        let entry = self.browsers.remove(key);
        let mut known = false;
        self.present_change(|presentation| known = presentation.close(key));
        if let (Some(entry), false) = (entry, known) {
            self.children.close(&entry.label);
        }
        self.state.forget(key);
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
