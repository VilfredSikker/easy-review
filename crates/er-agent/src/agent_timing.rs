//! Timestamps are always recorded — three `Instant::now()` calls per agent run
//! round to nothing beside spawning a subprocess, and keeping the marks
//! unconditional means the numbers cannot silently differ between an
//! instrumented and an uninstrumented build. Only the reporting is gated.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

static ENABLED: AtomicBool = AtomicBool::new(false);
static ENV_READ: OnceLock<()> = OnceLock::new();

pub fn enabled() -> bool {
    ENV_READ.get_or_init(|| {
        // Read the process environment directly: er-agent has no thread-scoped
        // override. The only test that sets this variable is the single-test
        // `arena_timing` binary; a new test must call `set_enabled`, never
        // `set_var`, because other tests share this process.
        if std::env::var("ER_AGENT_TIMING").ok().as_deref() == Some("1") {
            ENABLED.store(true, Ordering::Relaxed);
        }
    });
    ENABLED.load(Ordering::Relaxed)
}

#[cfg(any(test, feature = "test-support"))]
pub fn set_enabled(on: bool) {
    let _ = ENV_READ.set(());
    ENABLED.store(on, Ordering::Relaxed);
}

static SLOT_ACQUIRES: AtomicU64 = AtomicU64::new(0);
static SLOT_BLOCKED: AtomicU64 = AtomicU64::new(0);
static SLOT_WAIT_TOTAL_MS: AtomicU64 = AtomicU64::new(0);
static SLOT_WAIT_MAX_MS: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SlotWaitStats {
    pub acquires: u64,
    pub blocked: u64,
    pub total_wait_ms: u64,
    pub max_wait_ms: u64,
}

pub fn record_slot_wait(waited: Duration) {
    if !enabled() {
        return;
    }
    let ms = waited.as_millis().min(u128::from(u64::MAX)) as u64;
    SLOT_ACQUIRES.fetch_add(1, Ordering::Relaxed);
    SLOT_WAIT_TOTAL_MS.fetch_add(ms, Ordering::Relaxed);
    SLOT_WAIT_MAX_MS.fetch_max(ms, Ordering::Relaxed);
    if ms > 0 {
        SLOT_BLOCKED.fetch_add(1, Ordering::Relaxed);
    }
}

pub fn slot_wait_stats() -> SlotWaitStats {
    SlotWaitStats {
        acquires: SLOT_ACQUIRES.load(Ordering::Relaxed),
        blocked: SLOT_BLOCKED.load(Ordering::Relaxed),
        total_wait_ms: SLOT_WAIT_TOTAL_MS.load(Ordering::Relaxed),
        max_wait_ms: SLOT_WAIT_MAX_MS.load(Ordering::Relaxed),
    }
}

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    static ANNOTATE_PASSES: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

#[cfg(any(test, feature = "test-support"))]
pub fn record_annotate_pass() {
    ANNOTATE_PASSES.with(|c| c.set(c.get() + 1));
}

#[cfg(any(test, feature = "test-support"))]
pub fn annotate_passes() -> u64 {
    ANNOTATE_PASSES.with(|c| c.get())
}

pub fn emit(kind: &str, fields: &[(&str, String)]) {
    if !enabled() {
        return;
    }
    let mut parts = vec![format!("kind={kind}")];
    for (k, v) in fields {
        parts.push(format!("{k}={v}"));
    }
    eprintln!("er-agent {}", parts.join(" "));
}

pub fn emit_slot_summary(context: &str) {
    if !enabled() {
        return;
    }
    let s = slot_wait_stats();
    emit(
        "slot_summary",
        &[
            ("context", context.to_string()),
            ("acquires", s.acquires.to_string()),
            ("blocked", s.blocked.to_string()),
            ("total_wait_ms", s.total_wait_ms.to_string()),
            ("max_wait_ms", s.max_wait_ms.to_string()),
        ],
    );
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RunPhases {
    pub queue_ms: u64,
    pub spawn_ms: u64,
    pub run_ms: u64,
    pub total_ms: u64,
}

impl RunPhases {
    pub fn from_marks(
        started: Instant,
        slot_acquired: Option<Instant>,
        spawned: Option<Instant>,
        finished: Option<Instant>,
    ) -> Self {
        let since = |from: Instant, to: Option<Instant>| -> u64 {
            to.map_or(0, |to| {
                to.saturating_duration_since(from).as_millis() as u64
            })
        };
        Self {
            queue_ms: since(started, slot_acquired),
            spawn_ms: since(slot_acquired.unwrap_or(started), spawned),
            run_ms: since(spawned.unwrap_or(started), finished),
            total_ms: since(started, finished),
        }
    }
}

#[derive(Debug)]
pub struct AgentRunTimer {
    started: Instant,
    slot_acquired: Option<Instant>,
    spawned: Option<Instant>,
    finished: Option<Instant>,
}

impl AgentRunTimer {
    pub fn start() -> Self {
        Self {
            started: Instant::now(),
            slot_acquired: None,
            spawned: None,
            finished: None,
        }
    }

    pub fn mark_slot_acquired(&mut self) {
        self.slot_acquired = Some(Instant::now());
    }

    pub fn mark_spawned(&mut self) {
        self.spawned = Some(Instant::now());
    }

    pub fn mark_finished(&mut self) {
        self.finished = Some(Instant::now());
    }

    pub fn phases(&self) -> RunPhases {
        RunPhases::from_marks(
            self.started,
            self.slot_acquired,
            self.spawned,
            self.finished,
        )
    }

    pub fn emit(self, label: &str, command: &str, ok: bool) {
        if !enabled() {
            return;
        }
        let p = self.phases();
        let mut fields: Vec<(&str, String)> = vec![
            ("site", label.to_string()),
            ("queue_ms", p.queue_ms.to_string()),
            ("spawn_ms", p.spawn_ms.to_string()),
            ("run_ms", p.run_ms.to_string()),
            ("total_ms", p.total_ms.to_string()),
        ];
        fields.push((
            "wait_pct",
            format!("{}", p.queue_ms.saturating_mul(100) / p.run_ms.max(1)),
        ));
        fields.extend(run_fields(command, ok));
        emit("run", &fields);
    }
}

fn run_fields(command: &str, ok: bool) -> [(&'static str, String); 2] {
    [("command", command.to_string()), ("ok", ok.to_string())]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn run_fields_names_the_same_two_fields_every_spawn_reports() {
        let fields = run_fields("review", true);
        assert_eq!(fields[0], ("command", "review".to_string()));
        assert_eq!(fields[1], ("ok", "true".to_string()));

        let failed = run_fields("triage", false);
        assert_eq!(failed[1], ("ok", "false".to_string()));
    }

    #[test]
    fn phases_split_the_run() {
        let t0 = Instant::now();
        let slot = t0 + Duration::from_millis(40);
        let spawned = slot + Duration::from_millis(10);
        let done = spawned + Duration::from_millis(900);
        let p = RunPhases::from_marks(t0, Some(slot), Some(spawned), Some(done));
        assert_eq!(p.queue_ms, 40, "queue is acceptance to slot");
        assert_eq!(p.spawn_ms, 10, "spawn is slot to child live");
        assert_eq!(p.run_ms, 900, "run is the child's own lifetime");
        assert_eq!(p.total_ms, 950, "total spans the whole run");
    }

    #[test]
    fn missing_marks_collapse_instead_of_lying() {
        let t0 = Instant::now();
        let done = t0 + Duration::from_millis(250);
        let p = RunPhases::from_marks(t0, None, None, Some(done));
        assert_eq!(p.queue_ms, 0);
        assert_eq!(p.spawn_ms, 0);
        assert_eq!(p.run_ms, 250);
        assert_eq!(p.total_ms, 250);
    }

    #[test]
    fn unstarted_run_reports_zero() {
        let p = RunPhases::from_marks(Instant::now(), None, None, None);
        assert_eq!(p, RunPhases::default());
    }

    #[test]
    fn timer_records_every_mark() {
        let mut t = AgentRunTimer::start();
        t.mark_slot_acquired();
        t.mark_spawned();
        t.mark_finished();
        let p = t.phases();
        assert!(p.total_ms >= p.run_ms, "total cannot be shorter than run");
    }

    #[test]
    fn a_real_run_attributes_time_to_the_child() {
        let mut t = AgentRunTimer::start();
        t.mark_slot_acquired();
        t.mark_spawned();
        std::thread::sleep(Duration::from_millis(60));
        t.mark_finished();
        let p = t.phases();
        assert!(
            p.run_ms >= 50,
            "child time lands in run_ms, got {}",
            p.run_ms
        );
        let parts = p.queue_ms + p.spawn_ms + p.run_ms;
        assert!(
            parts <= p.total_ms + 2 && parts + 2 >= p.total_ms,
            "phases should tile the run: parts={parts} total={}",
            p.total_ms
        );
    }
}
