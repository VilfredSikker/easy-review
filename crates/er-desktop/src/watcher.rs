//! The active-branch watcher and branch-base probe: what they watch and what
//! they ask for, read from the app registry's active tab and that tab's
//! content.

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

/// The registry's active tab, as its content was loaded and as its checkout
/// is now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Watched {
    pub key: TabKey,
    pub tab: TabDescriptor,
    /// The branch the tab shows, when it has a checkout.
    pub branch: Option<String>,
    /// Where that branch is checked out now.
    pub root: Option<String>,
    /// The checkout root the content was loaded with.
    pub loaded_root: Option<String>,
}

impl Watched {
    /// The branch and checkout root to watch, when the branch is checked out.
    pub fn target(&self) -> Option<(String, String)> {
        Some((self.branch.clone()?, self.root.clone()?))
    }

    /// Whether the checkout moved since the content loaded, so a reload
    /// would read another working tree.
    pub fn root_moved(&self) -> bool {
        self.root != self.loaded_root
    }
}

/// The registry's active tab once its content has loaded, with the checkout
/// root the load's own rule finds now.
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

/// What the watcher follows, turn by turn. A checkout that moved since the
/// load asks for one reload per move, so a branch checked out after the load
/// is followed, and a reload still on its way is not asked for again.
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

    /// This turn's watched tab, with a reload posted when its checkout moved.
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

    /// A file changed in the watched checkout: refreshes the tab this turn
    /// watched, whichever tab is active by now. Answers whether it posted.
    pub fn on_change(&self, service: &ServiceHost) -> bool {
        self.watched
            .as_ref()
            .is_some_and(|w| refresh(service, w.key, &w.tab, true))
    }
}

/// Posts a refresh of `key`'s content that clears the reviewed marks of files
/// whose diff changed. Never waits: the
/// push brings the new diff and marks. Answers whether it posted.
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

/// What the branch-base probe asks about for the registry's active tab:
/// origin's tip of the base its branch-vs-base view diffs against, and the
/// PR list's head for the PR its checkout has.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProbeTarget {
    pub key: TabKey,
    pub tab: TabDescriptor,
    pub repo_root: String,
    /// The base's short name, for a branch-vs-base view.
    pub base: Option<String>,
    /// The `owner/repo` whose PR list names the tab's PR; none for a remote
    /// tab, whose divergence nothing shows.
    pub remote: Option<String>,
    pub pr_number: Option<u64>,
    /// The branch the checkout follows, which finds a PR by its head when
    /// the tab has no number.
    pub branch: Option<String>,
    /// The tips the content holds now.
    pub tips: RemoteTips,
}

/// The registry's active tab once its content has loaded, as the probe sees
/// it.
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

/// The PR list's head for `target`'s PR: by its number, else the PR whose
/// head is the checkout's branch.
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

/// Origin's tip of `base`, read with `git ls-remote`. None when the read
/// fails or names nothing.
pub fn remote_tip(git: &dyn Git, repo_root: &str, base: &str) -> Option<String> {
    let stdout = git.ls_remote(repo_root, "origin", base).ok()?;
    let line = stdout.lines().next()?;
    line.split_whitespace()
        .next()
        .map(str::to_string)
        .filter(|oid| !oid.is_empty())
}

/// Posts `tips` to the target's actor, which measures the tab against them
/// again even when they held still: a local commit or fetch moves the counts
/// too. Never waits: the push brings the stale mark and the divergence.
/// Answers whether it posted.
pub fn post_tips(service: &ServiceHost, target: &ProbeTarget, tips: RemoteTips) -> bool {
    let command = Command::SetRemoteTips {
        key: target.key,
        tips,
    };
    service.post_if_started(&actor_key(&target.tab), command)
}

/// Active-branch watcher status. Set by the desktop background thread that
/// watches the working tree of the currently active local-branch tab.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct WatchStatusRecord {
    pub active: bool,
    pub branch: Option<String>,
    pub root_path: Option<String>,
}

pub type WatchStatusState = Arc<Mutex<WatchStatusRecord>>;

/// The desktop active-branch watcher thread. Follows the currently active tab's
/// local-branch checkout (project root or linked worktree) and refreshes the
/// diff when tracked files in that checkout change.
///
/// The target comes from the registry's active tab and its content
/// (`watcher::Follower`), and a file change refreshes that tab's content with
/// auto-unmark.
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
    // Held only for its Drop side effect: dropping stops the watcher.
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
            _watcher = None; // drop old watcher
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

        // Drain any pending watch events. Coalesce — we only need to
        // know "something changed" to trigger one refresh.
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

/// The branch-base probe, on the same cadence. It reads its target from the
/// registry and the content (`watcher::probe_target`), and posts origin's tip
/// of a branch view's base and the PR list's head for the checkout to the
/// tab's actor, whose content then carries the stale mark and the divergence.
pub fn spawn_base_probe(
    service: Arc<ServiceHost>,
    git: Arc<dyn Git>,
    pr_cache: pr_cache::PrCacheMap,
) {
    std::thread::spawn(move || {
        let mut interval = PROBE_INTERVAL_SECS;
        loop {
            let probed = probe_target(&service).map(|target| {
                // A failed read keeps the tip the content holds and backs
                // off; the PR head still posts.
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
            // Sleeps the interval, and probes again within a second when
            // another tab becomes active, or while the active one has not
            // loaded yet.
            for _ in 0..interval {
                std::thread::sleep(std::time::Duration::from_secs(1));
                if service.registry().tabs_view().active != probed {
                    break;
                }
            }
        }
    });
}

/// Base cadence for the branch-base staleness probe: one `git ls-remote` a
/// minute while origin's tip is moving.
const PROBE_INTERVAL_SECS: u64 = 60;

/// Ceiling the probe backs off to while that tip stays put.
const PROBE_MAX_INTERVAL_SECS: u64 = 300;

/// Next probe interval in seconds.
///
/// The probe is a network call on a loop that runs for the whole session, and a
/// review can sit on one branch for hours. Backing off while the tip is
/// unchanged bounds that steady-state traffic to a probe every five minutes.
///
/// The cost of that: once backed off, a change is only *noticed* at the next
/// probe, so a branch that starts moving after a long idle wait is up to
/// `PROBE_MAX_INTERVAL_SECS` away from being seen. The snap back to the base
/// cadence happens on detection, not on the change itself.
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
