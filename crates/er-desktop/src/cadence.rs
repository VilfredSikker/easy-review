use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Condvar, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Window {
    Focused,
    Unfocused,
    Hidden,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Budget {
    Ample,
    Low,
    Floor,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cadence {
    pub status: Duration,
    pub head_probe: Duration,
    pub comments: Duration,
    pub active_list: Duration,
    pub lists: Duration,
    pub regain: Option<Duration>,
}

pub const TICK: Duration = Duration::from_secs(10);
pub const REGAIN_FRESH: Duration = Duration::from_secs(30);
const LOW_PERCENT: u64 = 30;
const FLOOR_PERCENT: u64 = 10;

pub const TODAY: Cadence = Cadence {
    status: Duration::from_secs(90),
    head_probe: Duration::from_secs(60),
    comments: Duration::from_secs(90),
    active_list: Duration::from_mins(10),
    lists: Duration::from_mins(10),
    regain: None,
};

pub const FOCUSED: Cadence = Cadence {
    status: Duration::from_secs(30),
    head_probe: Duration::from_secs(30),
    comments: Duration::from_secs(30),
    active_list: Duration::from_mins(2),
    lists: Duration::from_mins(10),
    regain: Some(REGAIN_FRESH),
};

pub const HIDDEN: Cadence = Cadence {
    status: Duration::from_mins(5),
    head_probe: Duration::from_mins(5),
    comments: Duration::from_mins(5),
    active_list: Duration::from_mins(10),
    lists: Duration::from_mins(10),
    regain: None,
};

pub fn cadence(window: Window, budget: Budget) -> Option<Cadence> {
    let shown = match window {
        Window::Focused => FOCUSED,
        Window::Unfocused => TODAY,
        Window::Hidden => HIDDEN,
    };
    match budget {
        Budget::Ample => Some(shown),
        Budget::Low => Some(slower(shown, TODAY)),
        Budget::Floor => None,
    }
}

fn slower(a: Cadence, b: Cadence) -> Cadence {
    Cadence {
        status: a.status.max(b.status),
        head_probe: a.head_probe.max(b.head_probe),
        comments: a.comments.max(b.comments),
        active_list: a.active_list.max(b.active_list),
        lists: a.lists.max(b.lists),
        regain: a.regain.and(b.regain),
    }
}

pub fn budget(left: Option<(u64, u64)>) -> Budget {
    match left {
        Some((remaining, limit)) if limit > 0 => {
            if remaining * 100 < limit * FLOOR_PERCENT {
                Budget::Floor
            } else if remaining * 100 < limit * LOW_PERCENT {
                Budget::Low
            } else {
                Budget::Ample
            }
        }
        _ => Budget::Ample,
    }
}

pub fn derive(focused: bool, minimized: bool, visible: bool) -> Window {
    if minimized || !visible {
        Window::Hidden
    } else if focused {
        Window::Focused
    } else {
        Window::Unfocused
    }
}

pub fn list_due(
    age: Option<Duration>,
    regained: bool,
    since_regain_refresh: Option<Duration>,
    cadence: &Cadence,
) -> bool {
    let by_regain = regained
        && since_regain_refresh.is_none_or(|since| since >= cadence.active_list)
        && due(age, cadence.active_list, true, cadence);
    due(age, cadence.active_list, false, cadence) || by_regain
}

pub struct Pace {
    backoff: er_service::backoff::Backoff,
    launched: bool,
    interval: Duration,
}

impl Pace {
    pub fn new(base: Duration) -> Self {
        Self {
            backoff: er_service::backoff::Backoff::new(base, Duration::from_mins(5)),
            launched: false,
            interval: base,
        }
    }

    pub fn follow(&mut self, interval: Duration) {
        self.interval = interval;
    }

    pub fn failed(&mut self) {
        self.backoff.failed();
    }

    pub fn succeeded(&mut self) {
        self.backoff.succeeded();
    }

    pub fn wait(&mut self) -> (Duration, bool) {
        if !std::mem::replace(&mut self.launched, true) {
            return (self.backoff.wait(), false);
        }
        if self.backoff.failures() > 0 {
            return (self.backoff.wait().max(self.interval), false);
        }
        (TICK, true)
    }
}

pub fn due(age: Option<Duration>, interval: Duration, regained: bool, cadence: &Cadence) -> bool {
    let Some(age) = age else {
        return true;
    };
    age >= interval || (regained && cadence.regain.is_some_and(|fresh| age >= fresh))
}

pub struct ActivePr {
    pub remote: Option<String>,
}

pub fn fast_list_target(
    cadence: &Cadence,
    active_pr: Option<ActivePr>,
    project_remote: Option<String>,
) -> Option<String> {
    if cadence.active_list >= cadence.lists {
        return None;
    }
    active_pr?
        .remote
        .or(project_remote)
        .filter(|r| !r.is_empty())
}

pub fn youngest(ages: impl IntoIterator<Item = Option<Duration>>) -> Option<Duration> {
    ages.into_iter().flatten().min()
}

pub fn since(at: Option<Instant>, now: Instant) -> Option<Duration> {
    at.map(|at| now.saturating_duration_since(at))
}

type BudgetSource = Box<dyn Fn() -> Option<(u64, u64)> + Send + Sync>;
type WindowSource = Box<dyn Fn() -> Option<Window> + Send + Sync>;

pub struct Signals {
    window: AtomicU8,
    focused_once: AtomicBool,
    tier: AtomicU8,
    regains: Mutex<u64>,
    woken: Condvar,
    left: BudgetSource,
    reader: OnceLock<WindowSource>,
}

impl Signals {
    pub fn new(left: impl Fn() -> Option<(u64, u64)> + Send + Sync + 'static) -> Self {
        Self {
            window: AtomicU8::new(UNSEEN),
            focused_once: AtomicBool::new(false),
            tier: AtomicU8::new(budget_code(Budget::Ample)),
            regains: Mutex::new(0),
            woken: Condvar::new(),
            left: Box::new(left),
            reader: OnceLock::new(),
        }
    }

    pub fn set_reader(&self, read: impl Fn() -> Option<Window> + Send + Sync + 'static) {
        let _ = self.reader.set(Box::new(read));
    }

    fn observe(&self, window: Window) {
        if window == Window::Focused {
            self.focused_once.store(true, Ordering::Release);
        }
        self.window.store(window_code(window), Ordering::Release);
    }

    pub fn window(&self) -> Window {
        match self.window.load(Ordering::Acquire) {
            0 => Window::Focused,
            2 => Window::Hidden,
            _ => Window::Unfocused,
        }
    }

    pub fn set_window(&self, window: Window) -> bool {
        let before = self.window.swap(window_code(window), Ordering::AcqRel);
        let focused = window == Window::Focused;
        let seen_focus = focused && self.focused_once.swap(true, Ordering::AcqRel);
        let regained = seen_focus && before != window_code(Window::Focused);
        if regained {
            *self.regains.lock().unwrap_or_else(PoisonError::into_inner) += 1;
            self.woken.notify_all();
        }
        regained
    }

    pub fn regains(&self) -> u64 {
        *self.regains.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn sleep(&self, seen: &mut u64, wait: Duration, wake_on_regain: bool) -> bool {
        let guard = self.regains.lock().unwrap_or_else(PoisonError::into_inner);
        let start = *seen;
        let (guard, _) = self
            .woken
            .wait_timeout_while(guard, wait, |regains| !wake_on_regain || *regains == start)
            .unwrap_or_else(PoisonError::into_inner);
        *seen = *guard;
        *guard != start
    }

    pub fn sleep_paced(&self, seen: &mut u64, pace: &mut Pace) -> bool {
        let (wait, wake_on_regain) = pace.wait();
        self.sleep(seen, wait, wake_on_regain)
    }

    pub fn current(&self) -> Option<Cadence> {
        if let Some(window) = self.reader.get().and_then(|read| read()) {
            self.observe(window);
        }
        let left = (self.left)();
        let tier = budget(left);
        let before = self.tier.swap(budget_code(tier), Ordering::AcqRel);
        if before != budget_code(tier) {
            log::info!("[er-github] {}", tier_line(tier, left));
        }
        cadence(self.window(), tier)
    }
}

fn tier_line(tier: Budget, left: Option<(u64, u64)>) -> String {
    let left = left.map_or_else(String::new, |(remaining, limit)| {
        format!(" (graphql {remaining}/{limit} left)")
    });
    match tier {
        Budget::Ample => format!("background refresh back to its adaptive cadence{left}"),
        Budget::Low => format!("background refresh slowed to the base cadence{left}"),
        Budget::Floor => format!("background refresh paused until the GraphQL reset{left}"),
    }
}

const UNSEEN: u8 = u8::MAX;

const fn window_code(window: Window) -> u8 {
    match window {
        Window::Focused => 0,
        Window::Unfocused => 1,
        Window::Hidden => 2,
    }
}

const fn budget_code(tier: Budget) -> u8 {
    match tier {
        Budget::Ample => 0,
        Budget::Low => 1,
        Budget::Floor => 2,
    }
}

pub fn shared() -> &'static Signals {
    static SIGNALS: std::sync::LazyLock<Signals> =
        std::sync::LazyLock::new(|| Signals::new(er_service::front_end::github::graphql_left));
    &SIGNALS
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECS: fn(u64) -> Duration = Duration::from_secs;

    #[test]
    fn a_focused_window_with_budget_refreshes_the_active_pr_every_30_seconds() {
        let focused = cadence(Window::Focused, Budget::Ample).unwrap();
        assert_eq!(focused.status, SECS(30));
        assert_eq!(focused.head_probe, SECS(30));
        assert_eq!(focused.comments, SECS(30));
        assert_eq!(focused.active_list, SECS(120));
        assert_eq!(focused.lists, SECS(600));
        assert_eq!(focused.regain, Some(REGAIN_FRESH));
    }

    #[test]
    fn an_unfocused_window_keeps_the_base_cadence_and_a_hidden_one_slows_further() {
        assert_eq!(cadence(Window::Unfocused, Budget::Ample), Some(TODAY));
        let hidden = cadence(Window::Hidden, Budget::Ample).unwrap();
        assert_eq!(hidden, HIDDEN);
        assert!(hidden.status >= TODAY.status);
        assert!(hidden.head_probe >= TODAY.head_probe);
        assert!(hidden.comments >= TODAY.comments);
        assert!(hidden.lists >= TODAY.lists);
    }

    #[test]
    fn a_low_budget_falls_back_to_the_base_cadence_and_the_floor_pauses() {
        assert_eq!(cadence(Window::Focused, Budget::Low), Some(TODAY));
        assert_eq!(cadence(Window::Unfocused, Budget::Low), Some(TODAY));
        assert_eq!(cadence(Window::Hidden, Budget::Low), Some(HIDDEN));
        for window in [Window::Focused, Window::Unfocused, Window::Hidden] {
            assert_eq!(cadence(window, Budget::Floor), None);
        }
    }

    #[test]
    fn the_tier_follows_the_share_of_graphql_points_left() {
        assert_eq!(budget(None), Budget::Ample);
        assert_eq!(budget(Some((5_000, 5_000))), Budget::Ample);
        assert_eq!(budget(Some((1_500, 5_000))), Budget::Ample);
        assert_eq!(budget(Some((1_499, 5_000))), Budget::Low);
        assert_eq!(budget(Some((500, 5_000))), Budget::Low);
        assert_eq!(budget(Some((499, 5_000))), Budget::Floor);
        assert_eq!(budget(Some((0, 5_000))), Budget::Floor);
        assert_eq!(budget(Some((0, 0))), Budget::Ample);
    }

    #[test]
    fn signals_read_the_window_and_the_budget_together() {
        let left = std::sync::Arc::new(Mutex::new(None));
        let source = std::sync::Arc::clone(&left);
        let signals = Signals::new(move || *source.lock().unwrap());
        assert_eq!(signals.current(), Some(TODAY));
        signals.set_window(Window::Focused);
        assert_eq!(signals.current(), Some(FOCUSED));
        *left.lock().unwrap() = Some((1_000, 5_000));
        assert_eq!(signals.current(), Some(TODAY));
        *left.lock().unwrap() = Some((100, 5_000));
        assert_eq!(signals.current(), None);
        *left.lock().unwrap() = None;
        assert_eq!(signals.current(), Some(FOCUSED));
    }

    #[test]
    fn only_a_change_of_focus_counts_as_a_regain() {
        let signals = Signals::new(|| None);
        assert_eq!(signals.window(), Window::Unfocused);
        assert!(
            !signals.set_window(Window::Focused),
            "the launch focus is not a regain"
        );
        assert!(!signals.set_window(Window::Unfocused));
        assert!(signals.set_window(Window::Focused));
        assert!(!signals.set_window(Window::Focused));
        assert!(!signals.set_window(Window::Unfocused));
        assert!(!signals.set_window(Window::Hidden));
        assert!(signals.set_window(Window::Focused));
        assert_eq!(signals.regains(), 2);
    }

    #[test]
    fn a_regain_wakes_a_sleeping_loop_at_once() {
        let signals = std::sync::Arc::new(Signals::new(|| None));
        signals.set_window(Window::Unfocused);
        let sleeper = std::sync::Arc::clone(&signals);
        let started = Instant::now();
        let handle = std::thread::spawn(move || {
            let mut seen = 0;
            sleeper.sleep(&mut seen, SECS(30), true)
        });
        while signals.regains() == 0 && started.elapsed() < SECS(5) {
            std::thread::sleep(Duration::from_millis(20));
            signals.set_window(Window::Focused);
            signals.set_window(Window::Unfocused);
        }
        assert!(handle.join().unwrap());
        assert!(started.elapsed() < SECS(10));
    }

    #[test]
    fn a_backing_off_loop_sleeps_out_its_wait_through_a_regain() {
        let signals = Signals::new(|| None);
        signals.set_window(Window::Focused);
        signals.set_window(Window::Unfocused);
        signals.set_window(Window::Focused);
        let mut seen = 0;
        let started = Instant::now();
        assert!(signals.sleep(&mut seen, Duration::from_millis(50), false));
        assert!(started.elapsed() >= Duration::from_millis(50));
        assert_eq!(seen, 1);
        assert!(!signals.sleep(&mut seen, Duration::from_millis(20), true));
    }

    #[test]
    fn a_regain_refreshes_stale_data_once_and_a_second_regain_finds_it_fresh() {
        let signals = Signals::new(|| None);
        signals.set_window(Window::Focused);
        let mut refreshes = 0;
        let mut age = Some(SECS(100));
        let mut since_regain = None;
        for _ in 0..5 {
            signals.set_window(Window::Unfocused);
            let regained = signals.set_window(Window::Focused);
            let now = signals.current().unwrap();
            if list_due(age, regained, since_regain, &now) {
                refreshes += 1;
                age = Some(SECS(0));
                since_regain = Some(SECS(0));
            }
        }
        assert_eq!(refreshes, 1);
        assert!(!due(Some(SECS(29)), SECS(120), true, &FOCUSED));
        assert!(due(Some(SECS(30)), SECS(120), true, &FOCUSED));
        assert!(!due(Some(SECS(30)), SECS(120), false, &FOCUSED));
        assert!(!due(Some(SECS(300)), SECS(600), true, &TODAY));
        assert!(due(None, SECS(600), false, &TODAY));
    }

    #[test]
    fn alt_tabbing_refreshes_the_list_by_regain_at_most_once_per_interval() {
        assert!(list_due(Some(SECS(40)), true, None, &FOCUSED));
        assert!(!list_due(Some(SECS(40)), true, Some(SECS(40)), &FOCUSED));
        assert!(list_due(Some(SECS(40)), true, Some(SECS(120)), &FOCUSED));
        assert!(list_due(Some(SECS(120)), false, Some(SECS(10)), &FOCUSED));
        assert!(!list_due(Some(SECS(40)), true, None, &TODAY));
    }

    #[test]
    fn the_launch_focus_is_not_a_regain_after_restore_events() {
        for before in [Window::Hidden, Window::Unfocused] {
            let signals = Signals::new(|| None);
            assert!(!signals.set_window(before));
            assert!(!signals.set_window(Window::Focused));
            assert_eq!(signals.regains(), 0);
            assert!(!signals.set_window(Window::Unfocused));
            assert!(signals.set_window(Window::Focused));
            assert_eq!(signals.regains(), 1);
        }
    }

    #[test]
    fn the_reader_corrects_a_stale_event_snapshot_on_each_tick() {
        let state = std::sync::Arc::new(Mutex::new(Window::Unfocused));
        let source = std::sync::Arc::clone(&state);
        let signals = Signals::new(|| None);
        signals.set_reader(move || Some(*source.lock().unwrap()));
        signals.set_window(Window::Unfocused);
        *state.lock().unwrap() = Window::Hidden;
        assert_eq!(signals.current(), Some(HIDDEN));
        signals.set_window(Window::Hidden);
        *state.lock().unwrap() = Window::Focused;
        assert_eq!(signals.current(), Some(FOCUSED));
        assert_eq!(signals.regains(), 0);
        assert_eq!(derive(true, true, true), Window::Hidden);
        assert_eq!(derive(false, false, false), Window::Hidden);
        assert_eq!(derive(true, false, true), Window::Focused);
        assert_eq!(derive(false, false, true), Window::Unfocused);
    }

    #[test]
    fn a_loop_stays_quiet_for_its_old_first_delay_after_launch() {
        let mut pace = Pace::new(SECS(30));
        assert_eq!(pace.wait(), (SECS(30), false));
        assert_eq!(pace.wait(), (TICK, true));
        let mut comments = Pace::new(SECS(45));
        assert_eq!(comments.wait(), (SECS(45), false));
    }

    #[test]
    fn a_failing_fetch_while_hidden_retries_no_sooner_than_the_hidden_cadence() {
        let mut pace = Pace::new(SECS(30));
        pace.wait();
        pace.follow(HIDDEN.status);
        pace.failed();
        let (wait, wakes) = pace.wait();
        assert!(wait >= HIDDEN.status, "{wait:?}");
        assert!(!wakes);
        let mut low = Pace::new(SECS(30));
        low.wait();
        low.follow(TODAY.status);
        low.failed();
        assert!(low.wait().0 >= TODAY.status);
        let mut focused = Pace::new(SECS(30));
        focused.wait();
        focused.follow(FOCUSED.status);
        focused.failed();
        assert!(focused.wait().0 >= SECS(45));
        focused.succeeded();
        assert_eq!(focused.wait(), (TICK, true));
    }

    #[test]
    fn the_fast_list_targets_only_the_active_remote() {
        let pr = |remote: Option<&str>| {
            Some(ActivePr {
                remote: remote.map(str::to_string),
            })
        };
        let project = || Some("o/project".to_string());
        let target = fast_list_target(&FOCUSED, pr(Some("o/tab")), project());
        assert_eq!(target.as_deref(), Some("o/tab"));
        let target = fast_list_target(&FOCUSED, pr(None), project());
        assert_eq!(target.as_deref(), Some("o/project"));
        assert_eq!(fast_list_target(&FOCUSED, pr(None), None), None);
        assert_eq!(fast_list_target(&TODAY, pr(Some("o/tab")), project()), None);
        assert_eq!(fast_list_target(&HIDDEN, pr(Some("o/tab")), None), None);
    }

    #[test]
    fn no_pr_tab_means_no_fast_list_refresh() {
        assert_eq!(
            fast_list_target(&FOCUSED, None, Some("o/project".into())),
            None
        );
    }

    #[test]
    fn the_youngest_age_wins_and_none_is_never_run() {
        assert_eq!(youngest([None, None]), None);
        assert_eq!(
            youngest([Some(SECS(50)), None, Some(SECS(10))]),
            Some(SECS(10))
        );
        let now = Instant::now();
        assert_eq!(since(None, now), None);
        assert_eq!(since(Some(now), now), Some(SECS(0)));
    }
}
