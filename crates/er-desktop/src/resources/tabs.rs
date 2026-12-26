use er_protocol::{
    Ack, BrowserLayout as WireLayout, BrowserNav, BrowserNavFailure, BrowserView, Command, ErError,
    ErErrorKind, Resource, ResourceChanged, ResourceKey, ResourceVersion, TabView,
};
use er_service::front_end::TabKey;
use er_service::{resolve_tab_key, wire_tab_key, AppCommand};

use super::content_routes;
use super::pr_open_freshness::PrOpenHint;
use super::routed::{Effects, Routed};
use super::tab_open;
use crate::browser_children::PageStep;
use crate::browser_nav::{normalize_address, same_navigation_target, NavState};
use crate::browser_webview::{invalid_address, webview_step, TabWebviews, WebviewStep};
use crate::state::DesktopState;
use crate::view_state::{BrowserLayout, BrowserUpdate, TabBrowserState};

pub fn apply(desktop: &DesktopState, command: Command, effects: &Effects<'_>) -> Routed {
    let applied = match command {
        Command::NewTab => tab_open::service_new_tab(desktop)
            .map_err(refused)
            .map(|()| opened(desktop)),
        Command::CloseTab { key } => close(desktop, key),
        Command::SelectTab { key } => resolve(desktop, key).and_then(|key| {
            content_routes::app_command(desktop, AppCommand::SelectTab { key }).map_err(refused)?;
            Ok(tabs_moved(desktop, None))
        }),
        Command::ReorderTabs { key, to_idx } => resolve(desktop, key).and_then(|key| {
            let to_idx = usize::try_from(to_idx).map_err(|e| refused(e.to_string()))?;
            let command = AppCommand::ReorderTabs { key, to_idx };
            content_routes::app_command(desktop, command).map_err(refused)?;
            Ok(tabs_moved(desktop, None))
        }),
        Command::OpenPrReview {
            project_id,
            pr_number,
            replace,
        } => open(desktop, || {
            tab_open::service_open_pr_review(desktop, project_id, pr_number, Some(replace))
        }),
        Command::OpenRemotePr {
            owner,
            repo,
            number,
            replace,
        } => open(desktop, || {
            tab_open::service_open_remote_pr(desktop, owner, repo, number, Some(replace))
        }),
        Command::OpenPrUrl { url, replace } => open(desktop, || {
            tab_open::service_open_pr_url(desktop, url, Some(replace))
        }),
        Command::OpenLocalBranch {
            project_id,
            name,
            replace,
        } => open(desktop, || {
            let tab = content_routes::branch_tab(&project_id, name)?;
            content_routes::open(desktop, tab, replace)
        }),
        Command::OpenProjectBranch {
            project_id,
            branch,
            replace,
        } => open(desktop, || {
            tab_open::service_open_project_branch(desktop, project_id, branch, replace)
        }),
        Command::OpenWorktree => match (effects.pick_folder)() {
            Some(path) => open(desktop, || tab_open::service_open_folder(desktop, path)),
            None => Ok(Ack::default()),
        },
        Command::SetActiveProject { project_id } => open(desktop, || {
            tab_open::service_set_active_project(desktop, &project_id)
        }),
        Command::PrefetchPrOpen {
            project_id,
            pr_number,
            hint,
        } => {
            let hint = PrOpenHint {
                base_ref: hint.base_ref,
                head_ref: hint.head_ref,
                head_oid: hint.head_oid,
                updated_at: hint.updated_at,
                title: String::new(),
                author: String::new(),
            };
            tab_open::prefetch_pr_open_impl(project_id, pr_number, hint, desktop)
                .map(|()| Ack::default())
                .map_err(refused)
        }
        Command::PrefetchRemotePrOpen {
            owner,
            repo,
            number,
        } => tab_open::prefetch_remote_pr_open_impl(owner, repo, number, desktop)
            .map(|()| Ack::default())
            .map_err(refused),
        Command::UpdateTabBrowser {
            tab,
            layout,
            url,
            navigate,
            annotate,
            tooltips,
            split_ratio,
        } => {
            let update = BrowserUpdate {
                layout: layout.map(|layout| wire_layout_label(layout).to_string()),
                url,
                annotate,
                tooltips,
                split_ratio,
            };
            update_browser(desktop, effects.webviews, tab, update, navigate)
        }
        Command::CycleTabBrowserLayout { tab } => {
            cycle_browser_layout(desktop, effects.webviews, tab)
        }
        Command::BrowserNavigate { tab, input } => {
            navigate_browser(desktop, effects.webviews, tab, &input)
        }
        Command::BrowserBack { tab } => {
            step_browser(desktop, effects.webviews, tab, PageStep::Back)
        }
        Command::BrowserForward { tab } => {
            step_browser(desktop, effects.webviews, tab, PageStep::Forward)
        }
        Command::BrowserStop { tab } => {
            step_browser(desktop, effects.webviews, tab, PageStep::Stop)
        }
        Command::BrowserReload { tab } => {
            step_browser(desktop, effects.webviews, tab, PageStep::Reload)
        }
        other => return Routed::Other(other),
    };
    Routed::Applied(applied)
}

fn close(desktop: &DesktopState, wire: er_protocol::TabKey) -> Result<Ack, ErError> {
    let key = resolve(desktop, wire)?;
    content_routes::close_key(desktop, key).map_err(refused)?;
    Ok(tabs_moved(desktop, None))
}

fn open(desktop: &DesktopState, run: impl FnOnce() -> Result<(), String>) -> Result<Ack, ErError> {
    run().map_err(refused)?;
    Ok(opened(desktop))
}

pub(super) fn opened(desktop: &DesktopState) -> Ack {
    let active = desktop.service.registry().tabs_view().active;
    tabs_moved(desktop, active.map(|key| wire_tab_key(key).0.to_string()))
}

pub(super) fn tabs(desktop: &DesktopState) -> (u64, Resource) {
    let view = desktop.service.registry().tabs_view();
    let rows: Vec<_> = view
        .tabs
        .iter()
        .map(|entry| {
            let content = desktop.service.tab_content(entry.key, &entry.descriptor);
            er_service::live_tab_row(entry, content.as_deref(), |root| {
                super::github_status_key::repo_slug(desktop, root)
            })
        })
        .collect();
    let plain = er_service::tabs_resource(&view);
    let added: Vec<_> = rows
        .iter()
        .zip(&plain.tabs)
        .filter(|(row, plain)| row != plain)
        .map(|(row, _)| row.clone())
        .collect();
    let version = view.revision + desktop.live_tabs.observe(&added);
    let tabs = er_protocol::Tabs {
        tabs: rows,
        active: plain.active,
    };
    (version, Resource::Tabs(tabs))
}

pub(super) fn tabs_version(desktop: &DesktopState) -> u64 {
    tabs(desktop).0
}

fn tabs_moved(desktop: &DesktopState, created: Option<String>) -> Ack {
    Ack {
        changed: vec![ResourceChanged {
            key: ResourceKey::Tabs,
            version: ResourceVersion(tabs_version(desktop)),
        }],
        created,
    }
}

fn resolve(desktop: &DesktopState, wire: er_protocol::TabKey) -> Result<TabKey, ErError> {
    resolve_tab_key(&desktop.service.registry().tabs_view(), wire)
}

fn refused(message: String) -> ErError {
    ErError {
        kind: ErErrorKind::Refused,
        message,
    }
}

fn is_active(desktop: &DesktopState, key: TabKey) -> bool {
    desktop.service.registry().tabs_view().active == Some(key)
}

pub fn update_browser(
    desktop: &DesktopState,
    webviews: &dyn TabWebviews,
    tab: er_protocol::TabKey,
    mut update: BrowserUpdate,
    navigate: bool,
) -> Result<Ack, ErError> {
    let key = resolve(desktop, tab)?;
    if navigate {
        update.url = Some(navigation_target(desktop, key, update.url.as_deref())?);
    }
    let step = webview_step(&update, navigate);
    let version = write_browser(desktop, key, |browser| browser.apply(update))?;
    if is_active(desktop, key) {
        drive(desktop, webviews, key, step)?;
    } else if step == WebviewStep::Navigate {
        webviews.navigate_hidden(&desktop.view, key)?;
    }
    Ok(view_moved(key, version))
}

fn navigation_target(
    desktop: &DesktopState,
    key: TabKey,
    url: Option<&str>,
) -> Result<String, ErError> {
    let url = match url {
        Some(url) => url.to_string(),
        None => {
            let view = desktop.view.lock().map_err(|e| refused(e.to_string()))?;
            view.browser(key).url
        }
    };
    normalize_address(&url)
        .map(String::from)
        .map_err(|e| invalid_address(&e))
}

fn drive(
    desktop: &DesktopState,
    webviews: &dyn TabWebviews,
    key: TabKey,
    step: WebviewStep,
) -> Result<(), ErError> {
    match step {
        WebviewStep::Navigate => webviews.navigate(&desktop.view, key),
        WebviewStep::Show => webviews.show(&desktop.view, key),
        WebviewStep::SyncChrome { annotate } => webviews.sync_chrome(&desktop.view, key, annotate),
        WebviewStep::Nothing => Ok(()),
    }
}

pub fn navigate_browser(
    desktop: &DesktopState,
    webviews: &dyn TabWebviews,
    tab: er_protocol::TabKey,
    input: &str,
) -> Result<Ack, ErError> {
    let key = resolve(desktop, tab)?;
    let target = normalize_address(input).map_err(|e| invalid_address(&e))?;
    let committed = {
        let view = desktop.view.lock().map_err(|e| refused(e.to_string()))?;
        view.nav(key).committed_url
    };
    let reloads = committed
        .and_then(|url| url::Url::parse(&url).ok())
        .is_some_and(|url| same_navigation_target(&url, &target));
    if reloads && webviews.step(desktop, key, PageStep::Reload)? {
        return Ok(view_moved(key, current_version(desktop, key)?));
    }
    let update = BrowserUpdate {
        url: Some(target.into()),
        ..BrowserUpdate::default()
    };
    update_browser(desktop, webviews, tab, update, true)
}

pub fn step_browser(
    desktop: &DesktopState,
    webviews: &dyn TabWebviews,
    tab: er_protocol::TabKey,
    step: PageStep,
) -> Result<Ack, ErError> {
    let key = resolve(desktop, tab)?;
    if !webviews.step(desktop, key, step)? && step == PageStep::Reload && has_page(desktop, key)? {
        return update_browser(desktop, webviews, tab, BrowserUpdate::default(), true);
    }
    Ok(view_moved(key, current_version(desktop, key)?))
}

fn has_page(desktop: &DesktopState, key: TabKey) -> Result<bool, ErError> {
    let view = desktop.view.lock().map_err(|e| refused(e.to_string()))?;
    let url = view.browser(key).url;
    let url = url.trim();
    Ok(!url.is_empty() && url != crate::browser_nav::BLANK_ADDRESS)
}

fn current_version(desktop: &DesktopState, key: TabKey) -> Result<u64, ErError> {
    let view = desktop.view.lock().map_err(|e| refused(e.to_string()))?;
    Ok(view.browser_revision(key))
}

pub fn cycle_browser_layout(
    desktop: &DesktopState,
    webviews: &dyn TabWebviews,
    tab: er_protocol::TabKey,
) -> Result<Ack, ErError> {
    let key = resolve(desktop, tab)?;
    let version = write_browser(desktop, key, |browser| {
        browser.layout = browser.layout.cycle();
    })?;
    if is_active(desktop, key) {
        drive(desktop, webviews, key, WebviewStep::Show)?;
    }
    Ok(view_moved(key, version))
}

/// Applies `write` to `key`'s browser state and wakes the relay, which
/// pushes the tab's new `view` version.
fn write_browser(
    desktop: &DesktopState,
    key: TabKey,
    write: impl FnOnce(&mut TabBrowserState),
) -> Result<u64, ErError> {
    let version = {
        let mut view = desktop.view.lock().map_err(|e| refused(e.to_string()))?;
        write(view.browser_mut(key));
        view.browser_revision(key)
    };
    desktop.session.wake();
    Ok(version)
}

fn view_moved(key: TabKey, version: u64) -> Ack {
    Ack {
        changed: vec![ResourceChanged {
            key: ResourceKey::View {
                tab: wire_tab_key(key),
            },
            version: ResourceVersion(version),
        }],
        created: None,
    }
}

pub fn view(desktop: &DesktopState, wire: er_protocol::TabKey) -> Result<(u64, Resource), ErError> {
    let key = resolve(desktop, wire)?;
    let view = desktop.view.lock().map_err(|e| refused(e.to_string()))?;
    let browser = view.browser(key);
    let nav = wire_nav(view.nav(key));
    let value = TabView {
        browser: BrowserView {
            url: browser.url,
            layout: match browser.layout {
                BrowserLayout::Hidden => WireLayout::Hidden,
                BrowserLayout::Split => WireLayout::Split,
                BrowserLayout::Fullscreen => WireLayout::Fullscreen,
            },
            split_ratio: browser.split_ratio,
            annotate_mode: browser.annotate_mode,
            show_tooltips: browser.show_tooltips,
            nav,
            annotation_input_isolated: crate::browser_messages::ANNOTATION_INPUT_ISOLATED,
            draft: view.draft(key).map(Box::new),
        },
    };
    Ok((view.browser_revision(key), Resource::View(value)))
}

/// `key`'s view version, read without building it.
pub fn view_version(desktop: &DesktopState, wire: er_protocol::TabKey) -> Result<u64, ErError> {
    let key = resolve(desktop, wire)?;
    let view = desktop.view.lock().map_err(|e| refused(e.to_string()))?;
    Ok(view.browser_revision(key))
}

fn wire_nav(nav: NavState) -> BrowserNav {
    BrowserNav {
        generation: nav.generation,
        navigation: nav.navigation,
        document: nav.document,
        requested_url: nav.requested_url,
        committed_url: nav.committed_url,
        title: nav.title,
        loading: nav.loading,
        can_go_back: nav.can_go_back,
        can_go_forward: nav.can_go_forward,
        failure: nav.failure.map(|failure| BrowserNavFailure {
            url: failure.url,
            message: failure.message,
        }),
        opened_externally: nav.opened_externally,
        popups_opened: nav.popups_opened,
    }
}

fn wire_layout_label(layout: WireLayout) -> &'static str {
    match layout {
        WireLayout::Hidden => BrowserLayout::Hidden.as_str(),
        WireLayout::Split => BrowserLayout::Split.as_str(),
        WireLayout::Fullscreen => BrowserLayout::Fullscreen.as_str(),
    }
}
