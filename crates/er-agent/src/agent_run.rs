//! ADR 0078

#[cfg(any(unix, windows))]
use std::process::Stdio;
use std::process::{Child, Command};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

#[derive(Debug)]
pub struct RunCancelled;

impl std::fmt::Display for RunCancelled {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "run cancelled")
    }
}

impl std::error::Error for RunCancelled {}

#[cfg(any(test, feature = "test-support"))]
fn refuse_real_cli(cmd: &Command) -> anyhow::Result<()> {
    let program = cmd.get_program().to_string_lossy();
    let bare = !program.contains(['/', '\\']);
    let stem = program.trim_end_matches(".exe");
    let family = ["claude", "codex", "cursor-agent", "agent", "opencode"].contains(&stem);
    if bare && family {
        REAL_CLI_REFUSALS.fetch_add(1, Ordering::SeqCst);
        anyhow::bail!("a test build refuses the real provider CLI `{program}`");
    }
    Ok(())
}

#[cfg(any(test, feature = "test-support"))]
static REAL_CLI_REFUSALS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

#[cfg(any(test, feature = "test-support"))]
pub fn real_cli_refusals() -> usize {
    REAL_CLI_REFUSALS.load(Ordering::SeqCst)
}

pub fn cancelled() -> anyhow::Error {
    anyhow::Error::new(RunCancelled)
}

pub fn is_run_cancelled(err: &anyhow::Error) -> bool {
    err.downcast_ref::<RunCancelled>().is_some()
}

#[derive(Debug)]
pub struct RunTimedOut {
    limit: Duration,
}

impl std::fmt::Display for RunTimedOut {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let secs = self.limit.as_secs();
        if secs >= 60 {
            write!(f, "agent run exceeded its {} minute limit", secs / 60)
        } else {
            write!(f, "agent run exceeded its {secs} second limit")
        }
    }
}

impl std::error::Error for RunTimedOut {}

pub fn timed_out(limit: Duration) -> anyhow::Error {
    anyhow::Error::new(RunTimedOut { limit })
}

pub fn is_run_timed_out(err: &anyhow::Error) -> bool {
    err.downcast_ref::<RunTimedOut>().is_some()
}

#[derive(Debug)]
pub struct AgentRunHandle {
    cancel: AtomicBool,
    finished: AtomicBool,
    pgid: Mutex<Option<i32>>,
    children: Mutex<Vec<Child>>,
    pid: Mutex<Option<i32>>,
    timed_out: AtomicBool,
    launched: Mutex<bool>,
}

static QUITTING: AtomicBool = AtomicBool::new(false);
static RUNS: Mutex<Vec<Weak<AgentRunHandle>>> = Mutex::new(Vec::new());

// ADR 0145
pub fn stop_all_for_quit() {
    QUITTING.store(true, Ordering::SeqCst);
    let runs: Vec<_> = RUNS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .filter_map(Weak::upgrade)
        .collect();
    for run in &runs {
        if run.pid.lock().unwrap_or_else(|e| e.into_inner()).is_some() {
            run.kill();
        }
    }
}

// ADR 0145
pub(crate) fn hold_while_quitting() {
    while QUITTING.load(Ordering::SeqCst) {
        std::thread::park();
    }
}

fn refuse_while_quitting() -> anyhow::Result<()> {
    anyhow::ensure!(!QUITTING.load(Ordering::SeqCst), "er is quitting");
    Ok(())
}

const TIMEOUT_POLL: Duration = Duration::from_millis(100);

impl AgentRunHandle {
    pub fn new() -> std::sync::Arc<Self> {
        let run = Arc::new(Self {
            cancel: AtomicBool::new(false),
            finished: AtomicBool::new(false),
            pgid: Mutex::new(None),
            children: Mutex::new(Vec::new()),
            pid: Mutex::new(None),
            timed_out: AtomicBool::new(false),
            launched: Mutex::new(false),
        });
        let mut runs = RUNS.lock().unwrap_or_else(|e| e.into_inner());
        runs.retain(|run| run.strong_count() > 0);
        runs.push(Arc::downgrade(&run));
        drop(runs);
        run
    }

    pub fn arm_timeout(self: &Arc<Self>, limit: Duration) {
        if limit.is_zero() {
            return;
        }
        let handle = Arc::clone(self);
        std::thread::spawn(move || {
            let deadline = Instant::now() + limit;
            while Instant::now() < deadline {
                if handle.is_finished() {
                    return;
                }
                std::thread::sleep(TIMEOUT_POLL.min(limit));
            }
            if handle.is_finished() {
                return;
            }
            handle.timed_out.store(true, Ordering::SeqCst);
            handle.kill();
        });
    }

    pub fn is_timed_out(&self) -> bool {
        self.timed_out.load(Ordering::SeqCst)
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancel.load(Ordering::SeqCst)
    }

    pub fn cancel_flag(&self) -> &AtomicBool {
        &self.cancel
    }

    pub fn cancel_before_launch(&self) -> bool {
        let launched = self.launched.lock().unwrap_or_else(|e| e.into_inner());
        if *launched {
            return false;
        }
        self.cancel.store(true, Ordering::SeqCst);
        true
    }

    pub(crate) fn begin_launch(&self) -> bool {
        let mut launched = self.launched.lock().unwrap_or_else(|e| e.into_inner());
        if self.is_cancelled() {
            return false;
        }
        *launched = true;
        true
    }

    pub fn mark_finished(&self) {
        self.finished.store(true, Ordering::SeqCst);
    }

    pub fn is_finished(&self) -> bool {
        self.finished.load(Ordering::SeqCst)
    }

    #[cfg(unix)]
    pub fn spawn(&self, cmd: &mut Command) -> anyhow::Result<Child> {
        use std::os::unix::process::CommandExt;
        #[cfg(any(test, feature = "test-support"))]
        refuse_real_cli(cmd)?;
        refuse_while_quitting()?;
        cmd.process_group(0);
        let child = cmd.spawn()?;
        *self.pgid.lock().unwrap_or_else(|e| e.into_inner()) = Some(child.id() as i32);
        self.record_pid(&child);
        self.keep_unless_quitting(child)
    }

    #[cfg(not(unix))]
    pub fn spawn(&self, cmd: &mut Command) -> anyhow::Result<Child> {
        #[cfg(any(test, feature = "test-support"))]
        refuse_real_cli(cmd)?;
        refuse_while_quitting()?;
        let child = cmd.spawn()?;
        self.record_pid(&child);
        self.keep_unless_quitting(child)
    }

    fn keep_unless_quitting(&self, mut child: Child) -> anyhow::Result<Child> {
        if let Err(quitting) = refuse_while_quitting() {
            self.kill();
            let _ = child.kill();
            let _ = self.wait_for(child);
            return Err(quitting);
        }
        Ok(child)
    }

    pub fn wait_for(&self, mut child: Child) -> std::io::Result<std::process::ExitStatus> {
        let status = child.wait();
        self.mark_finished();
        status
    }

    pub fn wait_for_output(&self, child: Child) -> std::io::Result<std::process::Output> {
        let out = child.wait_with_output();
        self.mark_finished();
        out
    }

    fn record_pid(&self, child: &Child) {
        let mut pid = self.pid.lock().unwrap_or_else(|e| e.into_inner());
        *pid = Some(child.id() as i32);
    }

    pub fn register(&self, child: Child) {
        let id = child.id() as i32;
        let mut pgid = self.pgid.lock().unwrap_or_else(|e| e.into_inner());
        if *pgid != Some(id) {
            *pgid = None;
        }
        drop(pgid);
        self.record_pid(&child);
        let mut kids = self.children.lock().unwrap_or_else(|e| e.into_inner());
        kids.push(child);
    }

    pub fn take_child(&self, id: u32) -> Option<Child> {
        let mut kids = self.children.lock().unwrap_or_else(|e| e.into_inner());
        let idx = kids.iter().position(|c| c.id() == id)?;
        Some(kids.remove(idx))
    }

    pub fn kill(&self) {
        self.cancel.store(true, Ordering::SeqCst);

        if self.is_finished() {
            return;
        }

        let pid = *self.pid.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(pid) = pid {
            let pgid = *self.pgid.lock().unwrap_or_else(|e| e.into_inner());
            match pgid {
                Some(pgid) => {
                    signal_group(pgid, "TERM");
                    signal_group(pgid, "KILL");
                }
                None => {
                    signal_pid(pid, "TERM");
                    signal_pid(pid, "KILL");
                }
            }
        }

        let mut kids = self.children.lock().unwrap_or_else(|e| e.into_inner());
        for child in kids.iter_mut() {
            let _ = child.kill();
        }
    }
}

impl AgentRunHandle {
    #[cfg(unix)]
    pub(crate) fn kill_leftover_group(&self) {
        let pgid = *self.pgid.lock().unwrap_or_else(|e| e.into_inner());
        let Some(pgid) = pgid.filter(|_| self.is_finished()) else {
            return;
        };
        let group = format!("-{pgid}");
        if !signal(&pgid.to_string(), "0") && signal(&group, "0") {
            signal(&group, "TERM");
            signal(&group, "KILL");
        }
    }

    #[cfg(not(unix))]
    pub(crate) fn kill_leftover_group(&self) {}
}

impl Drop for AgentRunHandle {
    fn drop(&mut self) {
        if !self.is_finished() {
            self.kill();
        }
        let mut kids = self.children.lock().unwrap_or_else(|e| e.into_inner());
        for child in kids.iter_mut() {
            let _ = child.wait();
        }
        kids.clear();
    }
}

#[cfg(unix)]
fn signal_group(pgid: i32, sig: &str) {
    signal(&format!("-{pgid}"), sig);
}

#[cfg(unix)]
fn signal_pid(pid: i32, sig: &str) {
    signal(&pid.to_string(), sig);
}

#[cfg(unix)]
fn signal(target: &str, sig: &str) -> bool {
    for bin in ["/bin/kill", "/usr/bin/kill"] {
        let ran = Command::new(bin)
            .args(["-s", sig, "--", target])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        if let Ok(status) = ran {
            return status.success();
        }
    }
    false
}

#[cfg(windows)]
fn signal_group(_pid: i32, _sig: &str) {}

#[cfg(windows)]
fn signal_pid(pid: i32, _sig: &str) {
    let _ = Command::new("taskkill")
        .args(["/T", "/F", "/PID", &pid.to_string()])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

#[cfg(not(any(unix, windows)))]
fn signal_group(_pid: i32, _sig: &str) {}

#[cfg(not(any(unix, windows)))]
fn signal_pid(_pid: i32, _sig: &str) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_handle_is_not_cancelled() {
        assert!(!AgentRunHandle::new().is_cancelled());
    }

    #[test]
    fn a_stop_before_launch_and_the_launch_exclude_each_other() {
        let waiting = AgentRunHandle::new();
        assert!(waiting.cancel_before_launch());
        assert!(!waiting.begin_launch());

        let launched = AgentRunHandle::new();
        assert!(launched.begin_launch());
        assert!(!launched.cancel_before_launch());
        assert!(!launched.is_cancelled());
    }

    #[cfg(unix)]
    #[test]
    fn kill_sets_the_flag_and_is_idempotent() {
        let handle = AgentRunHandle::new();
        let mut cmd = Command::new("sleep");
        cmd.arg("30").stdout(Stdio::null()).stderr(Stdio::null());
        let child = handle.spawn(&mut cmd).expect("spawn");
        let id = child.id();
        handle.register(child);

        handle.kill();
        handle.kill();

        assert!(handle.is_cancelled());
        let child = handle.take_child(id).expect("registered");
        assert!(
            handle.wait_for(child).is_ok(),
            "wait_for must not fail on a killed child"
        );
        assert!(handle.is_finished());
    }

    #[test]
    fn kill_sets_the_flag_without_a_child() {
        let handle = AgentRunHandle::new();
        handle.kill();
        handle.kill();
        assert!(handle.is_cancelled());
    }

    #[test]
    fn run_cancelled_round_trips_through_anyhow_context() {
        let err = cancelled().context("while reviewing");
        assert!(is_run_cancelled(&err));
        assert!(!is_run_cancelled(&anyhow::anyhow!("boom")));
    }

    #[test]
    fn run_timed_out_is_distinguishable_from_cancelled() {
        let err = timed_out(Duration::from_mins(15)).context("while reviewing");
        assert!(is_run_timed_out(&err));
        assert!(
            !is_run_cancelled(&err),
            "a timeout is not something the user did"
        );

        let stopped = cancelled();
        assert!(!is_run_timed_out(&stopped));
        assert!(!is_run_timed_out(&anyhow::anyhow!("boom")));
    }

    #[test]
    fn the_timeout_message_reads_in_the_unit_it_was_given() {
        assert_eq!(
            timed_out(Duration::from_mins(15)).to_string(),
            "agent run exceeded its 15 minute limit"
        );
        assert_eq!(
            timed_out(Duration::from_secs(45)).to_string(),
            "agent run exceeded its 45 second limit"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_run_past_its_deadline_is_killed_and_reported_as_timed_out() {
        let handle = AgentRunHandle::new();
        let mut cmd = Command::new("sleep");
        cmd.arg("30").stdout(Stdio::null()).stderr(Stdio::null());
        let child = handle.spawn(&mut cmd).expect("spawn");
        let id = child.id();
        handle.register(child);
        handle.arm_timeout(Duration::from_millis(150));

        let child = handle.take_child(id).expect("registered");
        let status = handle.wait_for(child).expect("wait_for returns on a kill");

        assert!(handle.is_timed_out(), "the watchdog must set the flag");
        assert!(handle.is_cancelled(), "and the kill path still sets cancel");
        assert!(
            !status.success(),
            "sleep 30 must not have been allowed to finish"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_child_holding_its_stdout_open_is_still_stopped() {
        let handle = AgentRunHandle::new();
        let mut cmd = Command::new("sh");
        cmd.args(["-c", "sleep 30"])
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let mut child = handle.spawn(&mut cmd).expect("spawn");
        let id = child.id();
        let mut stdout = child.stdout.take().expect("piped stdout");
        handle.register(child);
        handle.arm_timeout(Duration::from_millis(150));

        let mut buf = String::new();
        use std::io::Read;
        let read = stdout.read_to_string(&mut buf);

        assert!(
            read.is_ok(),
            "the pipe must close when the group is killed, not error"
        );
        assert!(buf.is_empty(), "the child wrote nothing: {buf:?}");
        assert!(handle.is_timed_out());

        let child = handle.take_child(id).expect("registered");
        handle.wait_for(child).expect("reap");
    }

    #[cfg(unix)]
    #[test]
    fn a_run_inside_its_deadline_is_not_marked_timed_out() {
        let handle = AgentRunHandle::new();
        let mut cmd = Command::new("true");
        cmd.stdout(Stdio::null()).stderr(Stdio::null());
        let child = handle.spawn(&mut cmd).expect("spawn");
        let id = child.id();
        handle.register(child);
        handle.arm_timeout(Duration::from_secs(30));

        let child = handle.take_child(id).expect("registered");
        assert!(handle.wait_for(child).expect("wait").success());

        std::thread::sleep(Duration::from_millis(250));
        assert!(
            !handle.is_timed_out(),
            "a finished run must not be marked timed out by a late watchdog"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_zero_deadline_arms_no_watchdog() {
        let handle = AgentRunHandle::new();
        let mut cmd = Command::new("sleep");
        cmd.arg("1").stdout(Stdio::null()).stderr(Stdio::null());
        let child = handle.spawn(&mut cmd).expect("spawn");
        let id = child.id();
        handle.register(child);
        handle.arm_timeout(Duration::ZERO);

        let child = handle.take_child(id).expect("registered");
        let status = handle.wait_for(child).expect("wait");
        assert!(status.success(), "sleep 1 must have been left alone");
        assert!(!handle.is_timed_out());
    }

    #[cfg(unix)]
    #[test]
    fn kill_after_finish_sets_the_flag_without_signalling() {
        let handle = AgentRunHandle::new();
        let mut cmd = Command::new("sleep");
        cmd.arg("30").stdout(Stdio::null()).stderr(Stdio::null());
        let child = handle.spawn(&mut cmd).expect("spawn");
        let id = child.id();
        handle.register(child);

        assert!(!handle.is_finished());
        handle.mark_finished();
        handle.kill();

        assert!(handle.is_cancelled(), "the flag must still be set");

        let mut child = handle.take_child(id).expect("still registered");
        std::thread::sleep(std::time::Duration::from_millis(300));
        assert!(
            child.try_wait().expect("try_wait").is_none(),
            "kill signalled a pid belonging to a finished run"
        );

        let _ = child.kill();
        let _ = child.wait();
    }

    #[test]
    fn finished_defaults_to_false_and_sticks() {
        let h = AgentRunHandle::new();
        assert!(!h.is_finished());
        h.mark_finished();
        assert!(h.is_finished());
    }

    #[cfg(unix)]
    #[test]
    fn kill_takes_down_grandchildren_in_the_group() {
        let dir = tempfile::tempdir().unwrap();
        let pid_file = dir.path().join("grandchild.pid");

        let handle = AgentRunHandle::new();
        let mut cmd = Command::new("sh");
        cmd.arg("-c")
            .arg(format!("sleep 30 & echo $! > {}; wait", pid_file.display()))
            .stdout(Stdio::null())
            .stderr(Stdio::null());

        let child = handle.spawn(&mut cmd).expect("spawn");
        let leader = child.id();
        handle.register(child);

        let grandchild = wait_for_pid_file(&pid_file).expect("grandchild pid written");
        let mut guard = GrandchildGuard(Some(grandchild));

        let child = handle.take_child(leader).expect("registered");
        handle.kill();
        let status = handle.wait_for(child).expect("wait");

        assert!(
            wait_until_gone(grandchild),
            "grandchild {grandchild} survived the group kill"
        );
        assert!(
            !status.success(),
            "leader exited cleanly instead of being killed"
        );
        guard.disarm();
    }

    #[cfg(unix)]
    struct GrandchildGuard(Option<i32>);

    #[cfg(unix)]
    impl GrandchildGuard {
        fn disarm(&mut self) {
            self.0 = None;
        }
    }

    #[cfg(unix)]
    impl Drop for GrandchildGuard {
        fn drop(&mut self) {
            if let Some(pid) = self.0 {
                let _ = Command::new("/bin/kill")
                    .args(["-KILL", &pid.to_string()])
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status();
            }
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_pid_only_kill_leaves_the_grandchild() {
        let dir = tempfile::tempdir().unwrap();
        let pid_file = dir.path().join("grandchild.pid");

        let handle = AgentRunHandle::new();
        let mut cmd = Command::new("sh");
        cmd.arg("-c")
            .arg(format!("sleep 30 & echo $! > {}; wait", pid_file.display()))
            .stdout(Stdio::null())
            .stderr(Stdio::null());

        let child = handle.spawn(&mut cmd).expect("spawn");
        let leader = child.id();
        handle.register(child);

        let grandchild = wait_for_pid_file(&pid_file).expect("grandchild pid written");
        let mut guard = GrandchildGuard(Some(grandchild));

        let mut child = handle.take_child(leader).expect("registered");
        child.kill().expect("kill leader");
        let _ = child.wait();

        assert!(
            proc_alive(grandchild),
            "the pid-only kill should have left the grandchild running"
        );

        let _ = Command::new("/bin/kill")
            .args(["-TERM", &grandchild.to_string()])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        assert!(
            wait_until_gone(grandchild),
            "cleanup did not stop the grandchild"
        );
        guard.disarm();
    }

    #[cfg(unix)]
    fn wait_for_pid_file(path: &std::path::Path) -> Option<i32> {
        for _ in 0..100 {
            if let Ok(text) = std::fs::read_to_string(path) {
                if let Ok(pid) = text.trim().parse::<i32>() {
                    return Some(pid);
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        None
    }

    #[cfg(unix)]
    fn wait_until_gone(pid: i32) -> bool {
        for _ in 0..100 {
            if !proc_alive(pid) {
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        false
    }

    #[cfg(unix)]
    fn proc_alive(pid: i32) -> bool {
        Command::new("/bin/kill")
            .args(["-0", &pid.to_string()])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    }

    #[cfg(unix)]
    #[test]
    fn take_child_returns_it_exactly_once() {
        let handle = AgentRunHandle::new();
        let mut cmd = Command::new("sleep");
        cmd.arg("30").stdout(Stdio::null()).stderr(Stdio::null());
        let child = handle.spawn(&mut cmd).expect("spawn");
        let id = child.id();
        handle.register(child);

        let taken = handle.take_child(id).expect("first take");
        assert!(handle.take_child(id).is_none(), "second take must be None");

        handle.kill();
        let _ = handle.wait_for(taken);
    }

    #[cfg(unix)]
    #[test]
    fn register_makes_a_plain_child_killable_by_pid() {
        let handle = AgentRunHandle::new();
        let mut cmd = Command::new("sleep");
        cmd.arg("30").stdout(Stdio::null()).stderr(Stdio::null());
        let child = cmd.spawn().expect("spawn");
        let id = child.id();
        assert!(handle.pid.lock().unwrap().is_none());

        handle.register(child);
        assert!(
            handle.pgid.lock().unwrap().is_none(),
            "a registered child must not be treated as a group leader"
        );
        assert_eq!(*handle.pid.lock().unwrap(), Some(id as i32));

        handle.kill();
        let taken = handle.take_child(id).expect("registered");
        let status = handle.wait_for(taken).expect("wait");
        assert!(!status.success(), "kill did not stop the registered child");
    }

    #[cfg(unix)]
    #[test]
    fn register_of_a_foreign_child_clears_the_group() {
        let handle = AgentRunHandle::new();

        let mut first = Command::new("sleep");
        first.arg("30").stdout(Stdio::null()).stderr(Stdio::null());
        let leader = handle.spawn(&mut first).expect("spawn");
        let leader_id = leader.id();
        handle.register(leader);
        assert_eq!(*handle.pgid.lock().unwrap(), Some(leader_id as i32));

        let mut second = Command::new("sleep");
        second.arg("30").stdout(Stdio::null()).stderr(Stdio::null());
        let other = second.spawn().expect("spawn");
        let other_id = other.id();
        handle.register(other);

        assert!(
            handle.pgid.lock().unwrap().is_none(),
            "a foreign child must not inherit the recorded group"
        );
        assert_eq!(*handle.pid.lock().unwrap(), Some(other_id as i32));

        handle.kill();
        drop(handle);
    }

    #[cfg(unix)]
    #[test]
    fn drop_of_a_live_handle_kills_the_child() {
        let dir = tempfile::tempdir().unwrap();
        let marker = dir.path().join("completed");

        {
            let handle = AgentRunHandle::new();
            let mut cmd = Command::new("sh");
            cmd.arg("-c")
                .arg(format!("sleep 30; echo done > {}", marker.display()))
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            let child = handle.spawn(&mut cmd).expect("spawn");
            handle.register(child);
        }

        assert!(
            !marker.exists(),
            "dropping a live handle let the run finish instead of stopping it"
        );
    }

    #[cfg(unix)]
    #[test]
    fn drop_of_a_finished_handle_signals_nothing() {
        let handle = AgentRunHandle::new();
        let mut cmd = Command::new("true");
        cmd.stdout(Stdio::null()).stderr(Stdio::null());
        let child = handle.spawn(&mut cmd).expect("spawn");
        assert!(handle.wait_for(child).expect("wait").success());

        handle.kill();
        assert!(handle.is_finished());
        drop(handle);
    }
}
