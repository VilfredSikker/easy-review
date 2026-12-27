use std::collections::HashMap;
use std::sync::{atomic::AtomicU64, Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;

use er_service::front_end::checkout::{resolve_head_checkout, watched_branch};
use er_service::front_end::tab_identity::DiffMode;
use er_service::front_end::tabs_record::TabDescriptor;
use er_service::front_end::Git;
use er_service::front_end::TabKey;
use er_service::{refused_as_moved, Command, RemoteTips, ReplyReceiver};

use crate::cadence::{self, Window};
use crate::profile_log;
use crate::service::actor_key;
use crate::state::SessionClock;
use er_service::app_records::pr_cache;
use er_service::app_records::sidebar::PrInfo;
use er_service::ServiceHost;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Watched {
    pub key: TabKey,
    pub tab: TabDescriptor,
    pub branch: Option<String>,
    pub root: Option<String>,
    pub loaded_root: Option<String>,
}

impl Watched {
    pub fn target(&self) -> Option<(String, String)> {
        Some((self.branch.clone()?, self.root.clone()?))
    }

    pub fn root_moved(&self) -> bool {
        self.root != self.loaded_root
    }
}

fn watched(
    service: &ServiceHost,
    checkout_of: impl FnOnce(TabKey, &str, &str) -> Option<String>,
) -> Option<Watched> {
    let view = service.registry().tabs_view();
    let entry = view.active_entry()?;
    let content = service.tab_content(entry.key, &entry.descriptor)?;
    let tab = &content.tab;
    let branch = watched_branch(
        tab.identity().is_remote(),
        tab.local_branch_view.as_deref(),
        &tab.current_branch,
    );
    let root = branch
        .as_deref()
        .and_then(|branch| checkout_of(entry.key, &tab.repo_root, branch));
    Some(Watched {
        key: entry.key,
        tab: entry.descriptor.clone(),
        branch,
        root,
        loaded_root: tab.checkout_root.clone(),
    })
}

#[derive(Debug, Default)]
pub struct Follower {
    watched: Option<Watched>,
    reloaded_for: Option<(TabKey, Option<String>)>,
    checkout: Option<Checkout>,
    hidden: bool,
}

#[derive(Debug)]
struct Checkout {
    asked: (TabKey, String, String),
    root: Option<String>,
    at: Instant,
}

const RECHECK: Duration = Duration::from_secs(2);
const RECHECK_HIDDEN: Duration = Duration::from_secs(10);

impl Follower {
    pub fn pace(&mut self, window: Window) {
        self.hidden = window == Window::Hidden;
    }

    pub fn checkout_may_have_moved(&mut self) {
        self.checkout = None;
    }

    fn checkout(&mut self, git: &dyn Git, asked: (TabKey, String, String)) -> Option<String> {
        let recheck = if self.hidden { RECHECK_HIDDEN } else { RECHECK };
        if let Some(held) = &self.checkout {
            if held.asked == asked && held.at.elapsed() < recheck {
                return held.root.clone();
            }
        }
        let root = resolve_head_checkout(git, &asked.1, &asked.2);
        self.checkout = Some(Checkout {
            asked,
            root: root.clone(),
            at: Instant::now(),
        });
        root
    }

    pub fn next(&mut self, service: &ServiceHost, git: &dyn Git) -> Option<Watched> {
        self.watched = watched(service, |key, repo_root, branch| {
            self.checkout(git, (key, repo_root.to_string(), branch.to_string()))
        });
        if let Some(moved) = self.watched.as_ref().filter(|w| w.root_moved()) {
            let asked = (moved.key, moved.root.clone());
            if self.reloaded_for.as_ref() != Some(&asked) {
                refresh(service, moved.key, &moved.tab, false);
                self.reloaded_for = Some(asked);
            }
        }
        self.watched.clone()
    }

    pub fn on_change(&self, service: &ServiceHost) -> bool {
        self.watched
            .as_ref()
            .is_some_and(|w| refresh(service, w.key, &w.tab, true))
    }
}

pub fn refresh(service: &ServiceHost, key: TabKey, tab: &TabDescriptor, background: bool) -> bool {
    let Some(handle) = service.started(&actor_key(tab)) else {
        return false;
    };
    let refresh = Command::RefreshDiff {
        key,
        force: false,
        adopt_head_oid: None,
        background,
    };
    let send: SendRefresh = Arc::new(move || handle.send(refresh.clone()));
    if REFRESHES.post(key, send) {
        let waiter = std::thread::Builder::new()
            .name("er-watch-refresh".into())
            .spawn(move || REFRESHES.wait(key));
        if waiter.is_err() {
            REFRESHES.keys().remove(&key);
        }
    }
    true
}

pub type SendRefresh = Arc<dyn Fn() -> ReplyReceiver + Send + Sync>;

const REFRESH_TRIES: u8 = 3;

static REFRESHES: std::sync::LazyLock<Refreshes> = std::sync::LazyLock::new(Refreshes::default);

// ADR 0050
#[derive(Default)]
pub struct Refreshes {
    keys: Mutex<HashMap<TabKey, Newest>>,
}

struct Newest {
    send: SendRefresh,
    reply: Option<(ReplyReceiver, u8)>,
    pending: bool,
}

impl Refreshes {
    fn keys(&self) -> std::sync::MutexGuard<'_, HashMap<TabKey, Newest>> {
        self.keys
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub fn post(&self, key: TabKey, send: SendRefresh) -> bool {
        let mut keys = self.keys();
        if let Some(newest) = keys.get_mut(&key) {
            newest.send = send;
            newest.pending = true;
            return false;
        }
        let reply = Some((send(), 0));
        let newest = Newest {
            send,
            reply,
            pending: false,
        };
        keys.insert(key, newest);
        true
    }

    #[cfg(test)]
    pub fn awaiting(&self, key: TabKey) -> bool {
        self.keys()
            .get(&key)
            .is_some_and(|newest| newest.reply.is_none())
    }

    pub fn wait(&self, key: TabKey) -> u8 {
        let mut resent = 0;
        loop {
            let taken = self
                .keys()
                .get_mut(&key)
                .and_then(|newest| newest.reply.take());
            let Some((reply, tries)) = taken else {
                return resent;
            };
            let moved =
                matches!(reply.recv(), Ok(Err(error)) if refused_as_moved(&error.to_string()));
            let mut keys = self.keys();
            let Some(newest) = keys.get_mut(&key) else {
                return resent;
            };
            if std::mem::take(&mut newest.pending) {
                newest.reply = Some(((newest.send)(), 0));
            } else if moved && tries < REFRESH_TRIES {
                newest.reply = Some(((newest.send)(), tries + 1));
                resent += 1;
            } else {
                keys.remove(&key);
                return resent;
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProbeTarget {
    pub key: TabKey,
    pub tab: TabDescriptor,
    pub repo_root: String,
    pub base: Option<String>,
    pub remote: Option<String>,
    pub pr_number: Option<u64>,
    pub branch: Option<String>,
    pub tips: RemoteTips,
}

pub fn probe_target(service: &ServiceHost) -> Option<ProbeTarget> {
    let view = service.registry().tabs_view();
    let entry = view.active_entry()?;
    let content = service.tab_content(entry.key, &entry.descriptor)?;
    let tab = &content.tab;
    let is_remote = tab.identity().is_remote();
    let base = (!is_remote && tab.pr_number.is_none() && tab.mode == DiffMode::Branch)
        .then(|| tab.base_branch.trim_start_matches("origin/").to_string())
        .filter(|base| !base.is_empty());
    let slug = entry
        .descriptor
        .pr_owner
        .as_ref()
        .zip(entry.descriptor.pr_repo.as_ref());
    let remote = slug
        .map(|(owner, repo)| format!("{owner}/{repo}"))
        .or_else(|| {
            er_service::app_records::projects::load()
                .projects
                .into_iter()
                .find(|project| project.root_path == tab.repo_root)
                .and_then(|project| project.remote)
        });
    Some(ProbeTarget {
        key: entry.key,
        tab: entry.descriptor.clone(),
        repo_root: tab.repo_root.clone(),
        base,
        remote: remote.filter(|_| !is_remote),
        pr_number: tab.pr_number,
        branch: watched_branch(
            is_remote,
            tab.local_branch_view.as_deref(),
            &tab.current_branch,
        ),
        tips: content.freshness.value.tips.clone(),
    })
}

pub fn pr_head(lists: &HashMap<String, Vec<PrInfo>>, target: &ProbeTarget) -> Option<String> {
    let list = lists.get(target.remote.as_deref()?)?;
    let pr = match (target.pr_number, target.branch.as_deref()) {
        (Some(number), _) => list.iter().find(|pr| pr.number == number),
        (None, Some(branch)) => list.iter().find(|pr| pr.head_ref == branch),
        (None, None) => None,
    };
    pr.map(|pr| pr.head_oid.clone())
        .filter(|oid| !oid.is_empty())
}

pub fn remote_tip(git: &dyn Git, repo_root: &str, base: &str) -> Option<String> {
    let stdout = git.ls_remote(repo_root, "origin", base).ok()?;
    let line = stdout.lines().next()?;
    line.split_whitespace()
        .next()
        .map(str::to_string)
        .filter(|oid| !oid.is_empty())
}

pub fn post_tips(service: &ServiceHost, target: &ProbeTarget, tips: RemoteTips) -> bool {
    let command = Command::SetRemoteTips {
        key: target.key,
        tips,
    };
    service.post_if_started(&actor_key(&target.tab), command)
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct WatchStatusRecord {
    pub active: bool,
    pub branch: Option<String>,
    pub root_path: Option<String>,
}

pub type WatchStatusState = Arc<Mutex<WatchStatusRecord>>;

pub fn run_active_branch_watcher(
    watcher_status: WatchStatusState,
    watcher_session: SessionClock,
    watcher_desktop_rev: Arc<AtomicU64>,
    watcher_service: Arc<ServiceHost>,
    watcher_git: Arc<dyn Git>,
) {
    use er_service::front_end::watch::{FileWatcher, WatchEvent};
    use std::path::Path;
    use std::sync::mpsc;

    let (tx, rx) = mpsc::channel::<WatchEvent>();
    let mut _watcher: Option<FileWatcher> = None;
    let mut current_key: Option<(String, String)> = None;
    let mut follower = Follower::default();

    loop {
        let window = cadence::shared().window();
        follower.pace(window);
        let desired = follower
            .next(&watcher_service, &*watcher_git)
            .and_then(|w| w.target());

        if desired != current_key {
            _watcher = None;
            if let Some((ref branch, ref root_path)) = desired {
                match FileWatcher::new(Path::new(root_path), 250, tx.clone()) {
                    Ok(w) => {
                        _watcher = Some(w);
                        watcher_session.set_watch_status(
                            &watcher_status,
                            WatchStatusRecord {
                                active: true,
                                branch: Some(branch.clone()),
                                root_path: Some(root_path.clone()),
                            },
                        );
                    }
                    Err(e) => {
                        log::error!(
                            "er-desktop: active-branch watcher failed for {root_path}: {e}"
                        );
                        watcher_session
                            .set_watch_status(&watcher_status, WatchStatusRecord::default());
                    }
                }
            } else {
                watcher_session.set_watch_status(&watcher_status, WatchStatusRecord::default());
            }

            current_key = desired;
            profile_log::bump_desktop_revision(&watcher_desktop_rev, "watcher_status");
        }

        let mut got_event = false;
        let mut next = rx.recv_timeout(poll_interval(window)).ok();
        while let Some(WatchEvent::FilesChanged(paths)) = next {
            got_event = true;
            if paths.iter().any(|path| path.contains("/.git/")) {
                follower.checkout_may_have_moved();
            }
            next = rx.try_recv().ok();
        }

        if got_event && current_key.is_some() {
            follower.on_change(&watcher_service);
        }
    }
}

fn poll_interval(window: Window) -> Duration {
    match window {
        Window::Hidden => Duration::from_secs(2),
        Window::Focused | Window::Unfocused => Duration::from_millis(400),
    }
}

pub fn spawn_base_probe(
    service: Arc<ServiceHost>,
    git: Arc<dyn Git>,
    pr_cache: pr_cache::PrCacheMap,
) {
    std::thread::spawn(move || {
        let mut interval = PROBE_INTERVAL_SECS;
        loop {
            let probed = probe_target(&service).map(|target| {
                let read = target
                    .base
                    .as_deref()
                    .map(|base| remote_tip(&*git, &target.repo_root, base));
                let base_tip = match &read {
                    Some(Some(tip)) => Some(tip.clone()),
                    Some(None) => target.tips.base_tip.clone(),
                    None => None,
                };
                let pr_head = pr_cache
                    .lock()
                    .ok()
                    .and_then(|lists| pr_head(&lists, &target));
                let tips = RemoteTips { base_tip, pr_head };
                let moved = tips != target.tips && read != Some(None);
                post_tips(&service, &target, tips);
                interval = next_probe_interval_secs(interval, moved);
                target.key
            });
            if probed.is_none() {
                interval = PROBE_INTERVAL_SECS;
            }
            for _ in 0..interval {
                std::thread::sleep(std::time::Duration::from_secs(1));
                if service.registry().tabs_view().active != probed {
                    break;
                }
            }
        }
    });
}

const PROBE_INTERVAL_SECS: u64 = 60;

const PROBE_MAX_INTERVAL_SECS: u64 = 300;

// ADR 0127
fn next_probe_interval_secs(current: u64, changed: bool) -> u64 {
    if changed {
        PROBE_INTERVAL_SECS
    } else {
        current.saturating_mul(2).min(PROBE_MAX_INTERVAL_SECS)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn probe_interval_backs_off_while_the_base_tip_is_unchanged() {
        let mut interval = PROBE_INTERVAL_SECS;
        interval = next_probe_interval_secs(interval, false);
        assert_eq!(interval, 120, "backs off while nothing moves");
        interval = next_probe_interval_secs(interval, false);
        assert_eq!(interval, 240);
        interval = next_probe_interval_secs(interval, false);
        assert_eq!(
            interval, PROBE_MAX_INTERVAL_SECS,
            "capped rather than growing without bound"
        );
        interval = next_probe_interval_secs(interval, false);
        assert_eq!(interval, PROBE_MAX_INTERVAL_SECS, "stays at the cap");

        assert_eq!(
            next_probe_interval_secs(interval, true),
            PROBE_INTERVAL_SECS,
            "a tip that moved snaps back to the fast cadence"
        );
    }
}
