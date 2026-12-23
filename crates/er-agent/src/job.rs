use std::fmt;
use std::io::{BufRead, BufReader, Read};
use std::process::ExitStatus;
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, TrySendError};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::agent_run::AgentRunHandle;
use crate::agent_slots::{self, Workload};
use crate::agent_timing::AgentRunTimer;
use crate::decode::{decode_final_text, is_final_result_line, OutputProtocol};
use crate::provider::{self, ProviderSpec};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JobKind {
    Review,
    Expert(String),
    Professor,
    Triage,
    Tour { filename: String },
    Questions,
    Summary,
    ValidateReview,
    ValidateAccepted,
    ValidateComments,
    CardReply,
    ArenaRound,
    Shell(String),
    Other(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputContract {
    Stdout,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JobSpec {
    pub kind: JobKind,
    pub provider: ProviderSpec,
    pub prompt: String,
    pub work_dir: String,
    pub workload: Workload,
    pub output: OutputContract,
}

#[derive(Debug)]
pub struct JobOutput {
    pub text: String,
    pub stdout: String,
    pub stderr: String,
    pub status: ExitStatus,
}

#[derive(Debug)]
pub enum JobError {
    Spawn(anyhow::Error),
    TimedOut(Duration),
    Cancelled,
}

impl fmt::Display for JobError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Spawn(error) => write!(f, "job failed to spawn: {error}"),
            Self::TimedOut(limit) => write!(f, "job timed out after {limit:?}"),
            Self::Cancelled => write!(f, "job was cancelled"),
        }
    }
}

impl std::error::Error for JobError {}

impl From<provider::ProviderError> for JobError {
    fn from(error: provider::ProviderError) -> Self {
        match error {
            provider::ProviderError::Spawn(error) => Self::Spawn(error),
            provider::ProviderError::TimedOut(limit) => Self::TimedOut(limit),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JobProgress {
    StdoutLine(String),
    StderrLine(String),
}

pub struct JobRun<'a> {
    pub handle: Arc<AgentRunHandle>,
    pub progress: Option<SyncSender<JobProgress>>,
    pub timer: Option<&'a mut AgentRunTimer>,
}

#[derive(Debug)]
pub enum JobReply {
    Reply(String),
    Exited(JobOutput),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RetryPolicy {
    pub retries: u32,
    pub backoff: Duration,
}

impl RetryPolicy {
    pub const fn none() -> Self {
        Self {
            retries: 0,
            backoff: Duration::ZERO,
        }
    }

    pub fn wait_after(self, attempt: u32) -> Duration {
        self.backoff * (attempt.saturating_add(1))
    }
}

pub struct JobRunner {
    slot_cap: usize,
    ceiling: usize,
    retry: RetryPolicy,
}

impl JobRunner {
    pub fn new(slot_cap: usize, ceiling: usize) -> Self {
        Self {
            slot_cap,
            ceiling,
            retry: RetryPolicy::none(),
        }
    }

    pub fn with_retry(slot_cap: usize, ceiling: usize, retry: RetryPolicy) -> Self {
        Self {
            slot_cap,
            ceiling,
            retry,
        }
    }

    pub fn run(&self, spec: &JobSpec) -> Result<JobOutput, JobError> {
        let _slot = agent_slots::acquire_blocking(spec.workload, self.slot_cap, self.ceiling);
        let provider = Self::provider_for(spec);
        let output = provider::run(&provider, &spec.work_dir)?;
        let text = decode_final_text(&output.stdout, provider.protocol);
        Ok(JobOutput {
            text,
            stdout: output.stdout,
            stderr: output.stderr,
            status: output.status,
        })
    }

    pub fn run_controlled(&self, spec: &JobSpec, run: JobRun<'_>) -> Result<JobOutput, JobError> {
        let JobRun {
            handle,
            progress,
            mut timer,
        } = run;
        let mut attempt = 0;
        loop {
            if handle.is_cancelled() {
                return Err(JobError::Cancelled);
            }
            let attempt_handle = AgentRunHandle::new();
            let watch = CancelWatch::start(&handle, &attempt_handle);
            let result = self.run_controlled_once(
                spec,
                JobRun {
                    handle: Arc::clone(&attempt_handle),
                    progress: progress.clone(),
                    timer: timer.as_deref_mut(),
                },
                &handle,
            );
            drop(watch);
            if attempt >= self.retry.retries || !Self::retryable(&result) {
                return result;
            }
            if !Self::wait_backoff(self.retry, &handle, attempt) {
                return Err(JobError::Cancelled);
            }
            attempt += 1;
        }
    }

    fn run_controlled_once(
        &self,
        spec: &JobSpec,
        run: JobRun<'_>,
        control: &AgentRunHandle,
    ) -> Result<JobOutput, JobError> {
        let JobRun {
            handle,
            progress,
            mut timer,
        } = run;
        let _slot = agent_slots::acquire(
            spec.workload,
            self.slot_cap,
            self.ceiling,
            control.cancel_flag(),
        )
        .ok_or(JobError::Cancelled)?;
        if !control.begin_launch() {
            return Err(JobError::Cancelled);
        }
        if let Some(timer) = timer.as_mut() {
            timer.mark_slot_acquired();
        }

        let provider = Self::provider_for(spec);
        let mut child = provider::spawn_with(Arc::clone(&handle), &provider, &spec.work_dir)?;
        if let Some(timer) = timer.as_mut() {
            timer.mark_spawned();
        }
        let id = child.id();
        let stdout = child.stdout.take();
        let stderr = child.stderr.take();
        handle.register(child);

        let Some(stdout) = stdout else {
            Self::stop_and_reap(&handle, id);
            return Err(JobError::Spawn(anyhow::anyhow!(
                "provider stdout was not piped"
            )));
        };
        let (events_tx, events) = std::sync::mpsc::sync_channel(PIPE_QUEUE);
        let mut output = RunOutput::new(progress);
        output.read(stdout, &events_tx, PipeEvent::Stdout);
        if let Some(stderr) = stderr {
            output.read(stderr, &events_tx, PipeEvent::Stderr);
        }

        let Some(child) = handle.take_child(id) else {
            handle.kill();
            return Err(JobError::Spawn(anyhow::anyhow!(
                "provider: lost its own child"
            )));
        };
        let waiter = Arc::clone(&handle);
        std::thread::spawn(move || {
            let _ = events_tx.send(PipeEvent::Exited(waiter.wait_for(child)));
        });
        let status = output
            .collect(&events, &handle)
            .map_err(|error| JobError::Spawn(error.into()))?;
        let (stdout, stderr) = output.finish(&handle);
        if let Some(timer) = timer.as_mut() {
            timer.mark_finished();
        }

        if handle.is_timed_out() {
            return Err(JobError::TimedOut(provider.timeout));
        }
        if handle.is_cancelled() {
            return Err(JobError::Cancelled);
        }
        let text = decode_final_text(&stdout, provider.protocol);
        Ok(JobOutput {
            text,
            stdout,
            stderr,
            status,
        })
    }

    pub fn run_until_result(
        &self,
        spec: &JobSpec,
        progress: Option<SyncSender<JobProgress>>,
    ) -> Result<JobReply, JobError> {
        let slot = agent_slots::acquire_blocking(spec.workload, self.slot_cap, self.ceiling);
        let provider = Self::provider_for(spec);
        let (run, mut child) = provider::spawn(&provider, &spec.work_dir)?;
        let id = child.id();
        let stdout = child.stdout.take();
        let stderr = child.stderr.take();
        run.register(child);

        let Some(stdout) = stdout else {
            return Err(JobError::Spawn(anyhow::anyhow!(
                "provider stdout was not piped"
            )));
        };
        let stderr_reader = std::thread::spawn(move || {
            let mut buf = Vec::new();
            if let Some(mut stderr) = stderr {
                let _ = stderr.read_to_end(&mut buf);
            }
            buf
        });

        let mut reader = BufReader::new(stdout);
        let mut seen = String::new();
        let mut line = Vec::new();
        loop {
            line.clear();
            match reader.read_until(b'\n', &mut line) {
                Ok(0) | Err(_) => break,
                Ok(_) => {}
            }
            let text = String::from_utf8_lossy(&line).to_string();
            seen.push_str(&text);
            let is_final = provider.protocol == OutputProtocol::ClaudeStreamJson
                && is_final_result_line(&text);
            if !send_progress(progress.as_ref(), JobProgress::StdoutLine(text), &run) {
                return Err(JobError::TimedOut(provider.timeout));
            }
            if is_final {
                let reply = decode_final_text(&seen, provider.protocol);
                drop(progress);
                let run = Arc::clone(&run);
                std::thread::spawn(move || {
                    let _slot = slot;
                    let _ = std::io::copy(&mut reader, &mut std::io::sink());
                    let _ = stderr_reader.join();
                    if let Some(child) = run.take_child(id) {
                        let _ = run.wait_for(child);
                    }
                });
                return Ok(JobReply::Reply(reply));
            }
        }

        let stderr = stderr_reader.join().unwrap_or_default();
        let Some(child) = run.take_child(id) else {
            return Err(JobError::Spawn(anyhow::anyhow!(
                "provider: lost its own child"
            )));
        };
        let status = run
            .wait_for(child)
            .map_err(|error| JobError::Spawn(error.into()))?;
        if run.is_timed_out() {
            return Err(JobError::TimedOut(provider.timeout));
        }
        let stdout = seen;
        let text = decode_final_text(&stdout, provider.protocol);
        Ok(JobReply::Exited(JobOutput {
            text,
            stdout,
            stderr: String::from_utf8_lossy(&stderr).to_string(),
            status,
        }))
    }

    fn stop_and_reap(handle: &AgentRunHandle, id: u32) {
        handle.kill();
        if let Some(child) = handle.take_child(id) {
            let _ = handle.wait_for(child);
        }
    }

    fn provider_for(spec: &JobSpec) -> ProviderSpec {
        let mut provider = spec.provider.clone();
        provider.args = substituted_args(&spec.provider.args, &spec.prompt);
        provider
    }

    fn retryable(result: &Result<JobOutput, JobError>) -> bool {
        match result {
            Err(JobError::TimedOut(_)) => true,
            Err(JobError::Cancelled | JobError::Spawn(_)) => false,
            Ok(output) => !output.status.success() && stderr_looks_transient(&output.stderr),
        }
    }

    fn wait_backoff(retry: RetryPolicy, handle: &AgentRunHandle, attempt: u32) -> bool {
        #[cfg(any(test, feature = "test-support"))]
        retry_probe::entered();
        let wait = retry.wait_after(attempt);
        let step = Duration::from_millis(25);
        let started = std::time::Instant::now();
        while started.elapsed() < wait {
            if handle.is_cancelled() {
                return false;
            }
            let left = wait.saturating_sub(started.elapsed());
            std::thread::sleep(step.min(left));
        }
        !handle.is_cancelled()
    }
}

fn stderr_looks_transient(stderr: &str) -> bool {
    let text = stderr.to_lowercase();
    ["rate limit", "429", "timed out", "temporar"]
        .iter()
        .any(|marker| text.contains(marker))
}

#[cfg(any(test, feature = "test-support"))]
pub mod retry_probe {
    use std::sync::mpsc::{Receiver, Sender};
    use std::sync::Mutex;

    static ENTERED: Mutex<Option<Sender<()>>> = Mutex::new(None);

    pub fn watch() -> Receiver<()> {
        let (tx, rx) = std::sync::mpsc::channel();
        *ENTERED.lock().unwrap_or_else(|error| error.into_inner()) = Some(tx);
        rx
    }

    pub(crate) fn entered() {
        if let Some(tx) = ENTERED
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .take()
        {
            let _ = tx.send(());
        }
    }
}

struct CancelWatch {
    stop: Arc<std::sync::atomic::AtomicBool>,
    join: Option<std::thread::JoinHandle<()>>,
}

impl CancelWatch {
    fn start(control: &Arc<AgentRunHandle>, attempt: &Arc<AgentRunHandle>) -> Self {
        use std::sync::atomic::{AtomicBool, Ordering};
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = Arc::clone(&stop);
        let control = Arc::clone(control);
        let attempt = Arc::clone(attempt);
        let join = std::thread::spawn(move || {
            while !stopped.load(Ordering::SeqCst) {
                if control.is_cancelled() {
                    attempt.kill();
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        });
        Self {
            stop,
            join: Some(join),
        }
    }
}

impl Drop for CancelWatch {
    fn drop(&mut self) {
        use std::sync::atomic::Ordering;
        self.stop.store(true, Ordering::SeqCst);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

fn send_progress(
    progress: Option<&SyncSender<JobProgress>>,
    event: JobProgress,
    run: &AgentRunHandle,
) -> bool {
    let Some(tx) = progress else {
        return true;
    };
    let mut event = event;
    loop {
        match tx.try_send(event) {
            Ok(()) | Err(TrySendError::Disconnected(_)) => return true,
            Err(TrySendError::Full(returned)) => {
                if run.is_timed_out() || run.is_cancelled() {
                    return false;
                }
                event = returned;
                std::thread::sleep(Duration::from_millis(1));
            }
        }
    }
}

const PIPE_QUEUE: usize = 64;
const PIPE_POLL: Duration = Duration::from_millis(50);
const LEFTOVER_QUIET: Duration = Duration::from_secs(2);
const LEFTOVER_LIMIT: Duration = Duration::from_secs(10);
const LEFTOVER_KILLED: Duration = Duration::from_secs(1);

enum PipeEvent {
    Stdout(Vec<u8>),
    Stderr(Vec<u8>),
    Closed,
    Exited(std::io::Result<ExitStatus>),
}

#[derive(Default)]
struct Lines {
    seen: Vec<u8>,
    sent: usize,
}

impl Lines {
    fn push(&mut self, chunk: &[u8]) -> Vec<String> {
        let mut scanned = self.seen.len();
        self.seen.extend_from_slice(chunk);
        let mut lines = Vec::new();
        while let Some(at) = self.seen[scanned..].iter().position(|byte| *byte == b'\n') {
            scanned += at + 1;
            lines.push(self.take_to(scanned));
        }
        lines
    }

    fn take_to(&mut self, end: usize) -> String {
        let line = String::from_utf8_lossy(&self.seen[self.sent..end]).into_owned();
        self.sent = end;
        line
    }

    fn unended(&mut self) -> Option<String> {
        (self.sent < self.seen.len()).then(|| self.take_to(self.seen.len()))
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.seen).into_owned()
    }
}

struct RunOutput {
    progress: Option<SyncSender<JobProgress>>,
    open: usize,
    stdout: Lines,
    stderr: Lines,
}

impl RunOutput {
    fn new(progress: Option<SyncSender<JobProgress>>) -> Self {
        Self {
            progress,
            open: 0,
            stdout: Lines::default(),
            stderr: Lines::default(),
        }
    }

    fn read(
        &mut self,
        pipe: impl Read + Send + 'static,
        events: &SyncSender<PipeEvent>,
        event: fn(Vec<u8>) -> PipeEvent,
    ) {
        self.open += 1;
        let events = events.clone();
        std::thread::spawn(move || forward_pipe(pipe, &events, event));
    }

    // ADR 0078
    fn collect(
        &mut self,
        events: &Receiver<PipeEvent>,
        run: &AgentRunHandle,
    ) -> std::io::Result<ExitStatus> {
        let status = loop {
            match events.recv() {
                Ok(PipeEvent::Exited(status)) => break status?,
                Ok(event) => self.take(event, run),
                Err(_) => return Err(std::io::Error::other("the run's waiter ended early")),
            }
        };
        if !run.is_cancelled() {
            self.drain(events, run, LEFTOVER_QUIET, LEFTOVER_LIMIT);
        }
        if self.open > 0 {
            run.kill_leftover_group();
            self.drain(events, run, LEFTOVER_KILLED, LEFTOVER_KILLED);
        }
        Ok(status)
    }

    fn drain(
        &mut self,
        events: &Receiver<PipeEvent>,
        run: &AgentRunHandle,
        quiet: Duration,
        limit: Duration,
    ) {
        let cancelled = run.is_cancelled();
        let started = Instant::now();
        let mut last = started;
        while self.open > 0 && last.elapsed() < quiet && started.elapsed() < limit {
            match events.recv_timeout(PIPE_POLL) {
                Ok(event) => {
                    self.take(event, run);
                    last = Instant::now();
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            if run.is_cancelled() && !cancelled {
                return;
            }
        }
    }

    fn take(&mut self, event: PipeEvent, run: &AgentRunHandle) {
        match event {
            PipeEvent::Stdout(chunk) => {
                let lines = self.stdout.push(&chunk);
                self.tell(lines, JobProgress::StdoutLine, run);
            }
            PipeEvent::Stderr(chunk) => {
                let lines = self.stderr.push(&chunk);
                self.tell(lines, JobProgress::StderrLine, run);
            }
            PipeEvent::Closed => self.open = self.open.saturating_sub(1),
            PipeEvent::Exited(_) => {}
        }
    }

    fn tell(
        &mut self,
        lines: impl IntoIterator<Item = String>,
        event: fn(String) -> JobProgress,
        run: &AgentRunHandle,
    ) {
        for line in lines {
            if !send_progress(self.progress.as_ref(), event(line), run) {
                self.progress = None;
            }
        }
    }

    fn finish(mut self, run: &AgentRunHandle) -> (String, String) {
        let rest = self.stdout.unended();
        self.tell(rest, JobProgress::StdoutLine, run);
        let rest = self.stderr.unended();
        self.tell(rest, JobProgress::StderrLine, run);
        (self.stdout.text(), self.stderr.text())
    }
}

fn forward_pipe(
    mut pipe: impl Read,
    events: &SyncSender<PipeEvent>,
    event: fn(Vec<u8>) -> PipeEvent,
) {
    let mut buffer = [0; 8192];
    loop {
        match pipe.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => {
                if events.send(event(buffer[..read].to_vec())).is_err() {
                    let _ = std::io::copy(&mut pipe, &mut std::io::sink());
                    return;
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => break,
        }
    }
    let _ = events.send(PipeEvent::Closed);
}

fn substituted_args(args: &[String], prompt: &str) -> Vec<String> {
    let has_placeholder = args.iter().any(|arg| arg.contains("{prompt}"));
    let mut out: Vec<String> = args
        .iter()
        .map(|arg| arg.replace("{prompt}", prompt))
        .collect();
    if !has_placeholder && !prompt.is_empty() {
        out.push(prompt.to_string());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::{Command, Stdio};

    fn prompt_spec(program: &str, args: Vec<String>, dir: &std::path::Path) -> JobSpec {
        JobSpec {
            kind: JobKind::CardReply,
            provider: ProviderSpec::new(
                program,
                args,
                OutputProtocol::Plain,
                Duration::from_secs(10),
            ),
            prompt: String::new(),
            work_dir: dir.to_string_lossy().into_owned(),
            workload: Workload::Background,
            output: OutputContract::Stdout,
        }
    }

    #[test]
    fn prompt_substitution_replaces_a_placeholder_or_appends() {
        let replaced = substituted_args(&["run".into(), "{prompt}".into()], "hello");
        assert_eq!(replaced, ["run", "hello"]);
        let appended = substituted_args(&["run".into()], "hello");
        assert_eq!(appended, ["run", "hello"]);
        let empty = substituted_args(&["run".into()], "");
        assert_eq!(empty, ["run"]);
    }

    #[cfg(unix)]
    #[test]
    fn a_job_strips_github_and_actions_tokens_unless_it_opts_out() {
        let _serial = agent_slots::test_serial();
        let dir = tempfile::tempdir().unwrap();
        let script = concat!(
            "printf '%s\\n' \"${GH_TOKEN-unset}\" \"${GITHUB_TOKEN-unset}\" ",
            "\"${GH_ENTERPRISE_TOKEN-unset}\" \"${GITHUB_ENTERPRISE_TOKEN-unset}\" ",
            "\"${ACTIONS_RUNTIME_TOKEN-unset}\" \"${ACTIONS_ID_TOKEN_REQUEST_TOKEN-unset}\""
        );
        let tokens = [
            ("GH_TOKEN", "gh-token"),
            ("GITHUB_TOKEN", "github-token"),
            ("GH_ENTERPRISE_TOKEN", "gh-enterprise"),
            ("GITHUB_ENTERPRISE_TOKEN", "github-enterprise"),
            ("ACTIONS_RUNTIME_TOKEN", "runtime"),
            ("ACTIONS_ID_TOKEN_REQUEST_TOKEN", "id-request"),
        ];
        let mut stripped = prompt_spec("sh", vec!["-c".into(), script.into()], dir.path());
        stripped.provider.env = tokens
            .iter()
            .map(|(name, value)| ((*name).to_string(), (*value).to_string()))
            .collect();
        let runner = JobRunner::new(1, 1);
        let hidden = runner.run(&stripped).expect("the stripped job runs");
        assert_eq!(
            hidden.text.lines().collect::<Vec<_>>(),
            ["unset"; 6],
            "a token reached the agent: {}",
            hidden.text
        );

        let mut kept = stripped.clone();
        kept.provider = kept.provider.inheriting_github_token();
        let visible = runner.run(&kept).expect("the kept job runs");
        assert_eq!(
            visible.text.lines().collect::<Vec<_>>(),
            tokens.iter().map(|(_, value)| *value).collect::<Vec<_>>(),
            "a local run lost a token: {}",
            visible.text
        );
    }

    #[cfg(unix)]
    #[test]
    fn an_inherited_github_token_reaches_only_an_opted_out_job() {
        let _serial = agent_slots::test_serial();
        let dir = tempfile::tempdir().unwrap();
        let spec = prompt_spec(
            "sh",
            vec!["-c".into(), "printf '%s' \"${GH_TOKEN-unset}\"".into()],
            dir.path(),
        );
        let mut kept = spec.clone();
        kept.provider = kept.provider.inheriting_github_token();
        let runner = JobRunner::new(1, 1);
        let previous = std::env::var_os("GH_TOKEN");
        std::env::set_var("GH_TOKEN", "inherited");
        let hidden = runner.run(&spec).map(|output| output.text);
        let visible = runner.run(&kept).map(|output| output.text);
        match previous {
            Some(value) => std::env::set_var("GH_TOKEN", value),
            None => std::env::remove_var("GH_TOKEN"),
        }
        assert_eq!(hidden.expect("the stripped job runs"), "unset");
        assert_eq!(visible.expect("the kept job runs"), "inherited");
    }

    #[test]
    fn the_runner_waits_for_a_slot() {
        let _serial = agent_slots::test_serial();
        let dir = tempfile::tempdir().unwrap();
        let marker = dir.path().join("ran");
        let runner = JobRunner::new(1, 1);
        let spec = prompt_spec(
            "sh",
            vec![
                "-c".into(),
                format!("printf x >> '{}'; printf done", marker.display()),
            ],
            dir.path(),
        );

        let held = agent_slots::acquire_blocking(Workload::Background, 1, 1);
        let handle = std::thread::spawn(move || runner.run(&spec));

        std::thread::sleep(Duration::from_millis(250));
        assert!(
            !marker.exists(),
            "the job ran while the process-wide pool was held"
        );

        drop(held);
        let out = handle.join().unwrap().expect("job runs");
        assert!(marker.exists(), "the job did not run after the slot freed");
        assert_eq!(out.text, "done");
    }

    #[cfg(unix)]
    #[test]
    fn a_retry_waits_without_holding_the_slot() {
        let _serial = agent_slots::test_serial();
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("order.log");
        let counter = dir.path().join("attempts");
        let retrying = prompt_spec(
            "sh",
            vec![
                "-c".into(),
                format!(
                    "n=$(cat '{counter}' 2>/dev/null || echo 0); n=$((n+1)); echo $n > '{counter}'; \
                     echo a$n >> '{log}'; \
                     if [ $n -eq 1 ]; then echo 'rate limit' >&2; exit 1; fi; echo ok",
                    counter = counter.display(),
                    log = log.display()
                ),
            ],
            dir.path(),
        );
        let other = prompt_spec(
            "sh",
            vec![
                "-c".into(),
                format!("echo b >> '{}'; echo ok", log.display()),
            ],
            dir.path(),
        );
        let runner = JobRunner::with_retry(
            1,
            1,
            RetryPolicy {
                retries: 1,
                backoff: Duration::from_millis(400),
            },
        );
        let other_runner = JobRunner::new(1, 1);

        let handle = std::thread::spawn(move || {
            let mut timer = AgentRunTimer::start();
            runner.run_controlled(
                &retrying,
                JobRun {
                    handle: AgentRunHandle::new(),
                    progress: None,
                    timer: Some(&mut timer),
                },
            )
        });
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while !log.exists() {
            assert!(
                std::time::Instant::now() < deadline,
                "first attempt never ran"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        other_runner.run(&other).expect("the second job runs");
        handle.join().unwrap().expect("the retry succeeds");

        let order = std::fs::read_to_string(&log).unwrap();
        let lines: Vec<&str> = order.lines().collect();
        assert_eq!(
            lines,
            ["a1", "b", "a2"],
            "the backoff held the slot: {order}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_cancel_ends_a_retry_backoff_at_once() {
        let _serial = agent_slots::test_serial();
        let dir = tempfile::tempdir().unwrap();
        let counter = dir.path().join("attempts");
        let spec = prompt_spec(
            "sh",
            vec![
                "-c".into(),
                format!(
                    "n=$(cat '{counter}' 2>/dev/null || echo 0); n=$((n+1)); echo $n > '{counter}'; \
                     echo 'rate limit' >&2; exit 1",
                    counter = counter.display()
                ),
            ],
            dir.path(),
        );
        let runner = JobRunner::with_retry(
            1,
            1,
            RetryPolicy {
                retries: 3,
                backoff: Duration::from_secs(2),
            },
        );
        let entered = retry_probe::watch();
        let run = AgentRunHandle::new();
        let cancel = Arc::clone(&run);
        let handle = std::thread::spawn(move || {
            let mut timer = AgentRunTimer::start();
            runner.run_controlled(
                &spec,
                JobRun {
                    handle: run,
                    progress: None,
                    timer: Some(&mut timer),
                },
            )
        });
        entered
            .recv_timeout(Duration::from_secs(5))
            .expect("the runner never entered the backoff");

        let cancelling = std::time::Instant::now();
        cancel
            .cancel_flag()
            .store(true, std::sync::atomic::Ordering::SeqCst);
        let result = handle.join().unwrap();
        let elapsed = cancelling.elapsed();

        assert!(matches!(result, Err(JobError::Cancelled)), "{result:?}");
        assert!(
            elapsed < Duration::from_millis(300),
            "the backoff ignored the cancel: {elapsed:?}"
        );
        assert_eq!(
            std::fs::read_to_string(&counter).unwrap().trim(),
            "1",
            "a cancelled backoff ran another attempt"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_retried_attempt_has_its_own_timeout() {
        let _serial = agent_slots::test_serial();
        let dir = tempfile::tempdir().unwrap();
        let counter = dir.path().join("attempts");
        let mut spec = prompt_spec(
            "sh",
            vec![
                "-c".into(),
                format!(
                    "n=$(cat '{counter}' 2>/dev/null || echo 0); n=$((n+1)); echo $n > '{counter}'; \
                     if [ $n -eq 1 ]; then echo 'rate limit' >&2; exit 1; fi; sleep 5; echo ok",
                    counter = counter.display()
                ),
            ],
            dir.path(),
        );
        spec.provider.timeout = Duration::from_millis(300);
        let runner = JobRunner::with_retry(
            1,
            1,
            RetryPolicy {
                retries: 1,
                backoff: Duration::from_millis(50),
            },
        );

        let started = std::time::Instant::now();
        let result = runner.run_controlled(
            &spec,
            JobRun {
                handle: AgentRunHandle::new(),
                progress: None,
                timer: None,
            },
        );

        assert!(matches!(result, Err(JobError::TimedOut(_))), "{result:?}");
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "the retried attempt had no deadline: {:?}",
            started.elapsed()
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_cancel_during_a_retried_attempt_kills_it_at_once() {
        let _serial = agent_slots::test_serial();
        let dir = tempfile::tempdir().unwrap();
        let counter = dir.path().join("attempts");
        let pid_file = dir.path().join("pid");
        let mut spec = prompt_spec(
            "sh",
            vec![
                "-c".into(),
                format!(
                    "n=$(cat '{counter}' 2>/dev/null || echo 0); n=$((n+1)); echo $n > '{counter}'; \
                     if [ $n -eq 1 ]; then echo 'rate limit' >&2; exit 1; fi; \
                     echo $$ > '{pid}'; sleep 5; echo ok",
                    counter = counter.display(),
                    pid = pid_file.display()
                ),
            ],
            dir.path(),
        );
        spec.provider.timeout = Duration::from_secs(30);
        let runner = JobRunner::with_retry(
            1,
            1,
            RetryPolicy {
                retries: 1,
                backoff: Duration::from_millis(50),
            },
        );
        let control = AgentRunHandle::new();
        let cancel = Arc::clone(&control);
        let handle = std::thread::spawn(move || {
            runner.run_controlled(
                &spec,
                JobRun {
                    handle: control,
                    progress: None,
                    timer: None,
                },
            )
        });
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while !pid_file.exists() {
            assert!(
                std::time::Instant::now() < deadline,
                "the retried attempt never started"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        let pid = std::fs::read_to_string(&pid_file)
            .unwrap()
            .trim()
            .to_string();

        let cancelling = std::time::Instant::now();
        cancel
            .cancel_flag()
            .store(true, std::sync::atomic::Ordering::SeqCst);
        let result = handle.join().unwrap();
        let elapsed = cancelling.elapsed();

        assert!(matches!(result, Err(JobError::Cancelled)), "{result:?}");
        assert!(
            elapsed < Duration::from_millis(500),
            "the cancel did not reach the retried attempt: {elapsed:?}"
        );
        assert!(
            !pid_alive(&pid),
            "the retried attempt's child survived the cancel"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_retry_that_succeeds_is_not_reported_timed_out() {
        let _serial = agent_slots::test_serial();
        let dir = tempfile::tempdir().unwrap();
        let counter = dir.path().join("attempts");
        let mut spec = prompt_spec(
            "sh",
            vec![
                "-c".into(),
                format!(
                    "n=$(cat '{counter}' 2>/dev/null || echo 0); n=$((n+1)); echo $n > '{counter}'; \
                     if [ $n -eq 1 ]; then sleep 5; exit 0; fi; echo ok",
                    counter = counter.display()
                ),
            ],
            dir.path(),
        );
        spec.provider.timeout = Duration::from_millis(300);
        let runner = JobRunner::with_retry(
            1,
            1,
            RetryPolicy {
                retries: 1,
                backoff: Duration::from_millis(50),
            },
        );

        let started = std::time::Instant::now();
        let result = runner.run_controlled(
            &spec,
            JobRun {
                handle: AgentRunHandle::new(),
                progress: None,
                timer: None,
            },
        );

        let output = result.expect("the retry succeeds");
        assert_eq!(output.text.trim(), "ok");
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "the retry did not settle promptly: {:?}",
            started.elapsed()
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_reply_returns_on_the_result_line_and_the_slot_waits_for_exit() {
        let _serial = agent_slots::test_serial();
        let dir = tempfile::tempdir().unwrap();
        let pid_file = dir.path().join("pid");
        let script = format!(
            "echo $$ > {pid}; \
             head -c 131072 /dev/zero >&2; \
             echo '{{\"type\":\"assistant\",\"message\":{{\"content\":[{{\"type\":\"text\",\"text\":\"working\"}}]}}}}'; \
             echo '{{\"type\":\"result\",\"subtype\":\"success\",\"result\":\"fast reply\"}}'; \
             sleep 3",
            pid = pid_file.display()
        );
        let mut spec = prompt_spec("sh", vec!["-c".into(), script], dir.path());
        spec.provider.protocol = OutputProtocol::ClaudeStreamJson;
        let runner = JobRunner::new(1, 1);

        let started = std::time::Instant::now();
        let reply = runner.run_until_result(&spec, None).expect("a reply");
        let elapsed = started.elapsed();

        let JobReply::Reply(text) = reply else {
            panic!("expected a reply, got {reply:?}");
        };
        assert_eq!(text, "fast reply");
        assert!(
            elapsed < Duration::from_secs(2),
            "the reply waited for the child to exit: {elapsed:?}"
        );
        let pid = std::fs::read_to_string(&pid_file).expect("child wrote its pid");
        let pid = pid.trim().to_string();
        assert!(pid_alive(&pid), "the child should still be sleeping");
        assert_eq!(
            agent_slots::active_count(),
            1,
            "the slot was released while the child was still running"
        );

        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        while agent_slots::active_count() > 0 && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(50));
        }
        assert_eq!(
            agent_slots::active_count(),
            0,
            "the slot was never released"
        );
        assert!(
            !pid_alive(&pid),
            "the slot was released before the child was reaped"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_child_exiting_without_a_result_line_reports_its_exit() {
        let _serial = agent_slots::test_serial();
        let dir = tempfile::tempdir().unwrap();
        let mut spec = prompt_spec(
            "sh",
            vec![
                "-c".into(),
                "echo '{\"type\":\"assistant\",\"message\":{\"content\":[]}}'; echo boom >&2; exit 3"
                    .into(),
            ],
            dir.path(),
        );
        spec.provider.protocol = OutputProtocol::ClaudeStreamJson;
        let runner = JobRunner::new(1, 1);

        let reply = runner.run_until_result(&spec, None).expect("the exit path");
        let JobReply::Exited(output) = reply else {
            panic!("expected an exit, got {reply:?}");
        };
        assert_eq!(output.status.code(), Some(3));
        assert_eq!(output.stderr.trim(), "boom");
        assert_eq!(agent_slots::active_count(), 0);
    }

    #[test]
    fn a_controlled_job_waits_for_a_slot() {
        let _serial = agent_slots::test_serial();
        let dir = tempfile::tempdir().unwrap();
        let marker = dir.path().join("ran");
        let runner = JobRunner::new(1, 1);
        let spec = prompt_spec(
            "sh",
            vec![
                "-c".into(),
                format!("printf x >> '{}'; printf done", marker.display()),
            ],
            dir.path(),
        );

        let held = agent_slots::acquire_blocking(Workload::Background, 1, 1);
        let handle = std::thread::spawn(move || {
            runner.run_controlled(
                &spec,
                JobRun {
                    handle: AgentRunHandle::new(),
                    progress: None,
                    timer: None,
                },
            )
        });

        std::thread::sleep(Duration::from_millis(250));
        assert!(
            !marker.exists(),
            "the job ran while the process-wide pool was held"
        );

        drop(held);
        let out = handle.join().unwrap().expect("job runs");
        assert!(marker.exists(), "the job did not run after the slot freed");
        assert_eq!(out.text, "done");
    }

    #[test]
    fn a_run_past_its_deadline_times_out_and_frees_its_slot() {
        let _serial = agent_slots::test_serial();
        let dir = tempfile::tempdir().unwrap();
        let mut spec = prompt_spec("sh", vec!["-c".into(), "sleep 5".into()], dir.path());
        spec.provider.timeout = Duration::from_millis(200);
        let runner = JobRunner::new(1, 1);

        let started = std::time::Instant::now();
        let result = runner.run_controlled(
            &spec,
            JobRun {
                handle: AgentRunHandle::new(),
                progress: None,
                timer: None,
            },
        );
        let elapsed = started.elapsed();
        assert!(
            matches!(result, Err(JobError::TimedOut(limit)) if limit == spec.provider.timeout),
            "{result:?}"
        );
        assert!(
            elapsed < Duration::from_secs(3),
            "the deadline took {elapsed:?}"
        );
        assert_eq!(agent_slots::active_count(), 0, "the slot leaked");
        drop(agent_slots::acquire_blocking(Workload::Background, 1, 1));
    }

    #[test]
    fn a_stop_while_waiting_for_a_slot_reports_cancelled() {
        let _serial = agent_slots::test_serial();
        let dir = tempfile::tempdir().unwrap();
        let marker = dir.path().join("ran");
        let runner = JobRunner::new(1, 1);
        let spec = prompt_spec(
            "sh",
            vec!["-c".into(), format!("printf x >> '{}'", marker.display())],
            dir.path(),
        );

        let held = agent_slots::acquire_blocking(Workload::Background, 1, 1);
        let run = AgentRunHandle::new();
        let stop = Arc::clone(&run);
        let handle = std::thread::spawn(move || {
            runner.run_controlled(
                &spec,
                JobRun {
                    handle: run,
                    progress: None,
                    timer: None,
                },
            )
        });
        std::thread::sleep(Duration::from_millis(200));
        stop.kill();
        drop(held);

        let result = handle.join().expect("the waiter returns");
        assert!(matches!(result, Err(JobError::Cancelled)), "{result:?}");
        assert!(!marker.exists(), "a stopped waiter still ran its job");
    }

    #[cfg(unix)]
    struct Leftover {
        pid: String,
        stop: Arc<AgentRunHandle>,
        done: std::sync::mpsc::Receiver<Result<JobOutput, JobError>>,
        progress: std::sync::mpsc::Receiver<JobProgress>,
        _guard: GrandchildGuard,
    }

    #[cfg(unix)]
    fn run_leaving_a_child(dir: &std::path::Path, setup: &str) -> Leftover {
        let pid_file = dir.join("pid");
        let script = format!(
            "{setup} sleep 30 & echo $! > '{pid}.tmp'; mv '{pid}.tmp' '{pid}'; printf ready",
            pid = pid_file.display()
        );
        let mut spec = prompt_spec("bash", vec!["-c".into(), script], dir);
        spec.provider.timeout = Duration::from_secs(20);
        let stop = AgentRunHandle::new();
        let handle = Arc::clone(&stop);
        let (progress_tx, progress) = std::sync::mpsc::sync_channel(16);
        let (done_tx, done) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let result = JobRunner::new(1, 1).run_controlled(
                &spec,
                JobRun {
                    handle,
                    progress: Some(progress_tx),
                    timer: None,
                },
            );
            let _ = done_tx.send(result);
        });
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while !pid_file.exists() {
            assert!(
                std::time::Instant::now() < deadline,
                "the child never started"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        let pid = std::fs::read_to_string(&pid_file)
            .unwrap()
            .trim()
            .to_string();
        Leftover {
            _guard: GrandchildGuard(pid.parse().ok()),
            pid,
            stop,
            done,
            progress,
        }
    }

    #[cfg(unix)]
    fn assert_progress_closed(progress: &std::sync::mpsc::Receiver<JobProgress>) {
        let mut lines = Vec::new();
        loop {
            match progress.recv_timeout(Duration::from_secs(1)) {
                Ok(line) => lines.push(line),
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                    panic!("a leftover reader still holds the progress sender")
                }
            }
        }
        assert_eq!(lines, [JobProgress::StdoutLine("ready".into())]);
    }

    #[cfg(unix)]
    #[test]
    fn a_job_ends_when_a_leftover_child_holds_its_stdout() {
        let _serial = agent_slots::test_serial();
        let dir = tempfile::tempdir().unwrap();
        let run = run_leaving_a_child(dir.path(), "");

        let output = run
            .done
            .recv_timeout(Duration::from_secs(10))
            .expect("the job waits for the leftover child")
            .expect("the job succeeded");

        assert_eq!(output.text, "ready");
        assert_eq!(agent_slots::active_count(), 0, "the slot leaked");
        assert_progress_closed(&run.progress);
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while pid_alive(&run.pid) && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(!pid_alive(&run.pid), "the leftover child was not killed");
    }

    #[cfg(unix)]
    #[test]
    fn a_job_ends_when_the_leftover_child_left_its_group() {
        let _serial = agent_slots::test_serial();
        let dir = tempfile::tempdir().unwrap();
        let run = run_leaving_a_child(dir.path(), "set -m;");

        let output = run
            .done
            .recv_timeout(Duration::from_secs(10))
            .expect("the job waits for a child outside its group")
            .expect("the job succeeded");

        assert_eq!(output.text, "ready");
        assert_eq!(agent_slots::active_count(), 0, "the slot leaked");
        assert_progress_closed(&run.progress);
        assert!(pid_alive(&run.pid), "the child never left the group");
    }

    #[cfg(unix)]
    #[test]
    fn a_stop_reaches_a_job_whose_leader_already_exited() {
        let _serial = agent_slots::test_serial();
        let dir = tempfile::tempdir().unwrap();
        let run = run_leaving_a_child(dir.path(), "");
        std::thread::sleep(Duration::from_millis(400));

        let stopped = std::time::Instant::now();
        run.stop.kill();
        let result = run
            .done
            .recv_timeout(Duration::from_secs(5))
            .expect("the stop did nothing");

        assert!(matches!(result, Err(JobError::Cancelled)), "{result:?}");
        assert!(
            stopped.elapsed() < Duration::from_secs(1),
            "the stop waited out the grace: {:?}",
            stopped.elapsed()
        );
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while pid_alive(&run.pid) && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(!pid_alive(&run.pid), "the leftover child survived the stop");
    }

    #[cfg(unix)]
    #[test]
    fn a_stopped_run_reports_cancelled() {
        let _serial = agent_slots::test_serial();
        let dir = tempfile::tempdir().unwrap();
        let pid_file = dir.path().join("pid");
        let spec = prompt_spec(
            "sh",
            vec![
                "-c".into(),
                format!("sleep 30 & echo $! > {}; wait", pid_file.display()),
            ],
            dir.path(),
        );
        let runner = JobRunner::new(1, 1);
        let run = AgentRunHandle::new();
        let stop = Arc::clone(&run);
        let handle = std::thread::spawn(move || {
            runner.run_controlled(
                &spec,
                JobRun {
                    handle: run,
                    progress: None,
                    timer: None,
                },
            )
        });

        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while !pid_file.exists() {
            assert!(
                std::time::Instant::now() < deadline,
                "the child never started"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        stop.kill();

        let result = handle.join().expect("the run returns");
        assert!(matches!(result, Err(JobError::Cancelled)), "{result:?}");
        let pid = std::fs::read_to_string(&pid_file).unwrap();
        let pid = pid.trim();
        let mut guard = GrandchildGuard(pid.parse().ok());
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while pid_alive(pid) && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(!pid_alive(pid), "the child survived its stop");
        guard.disarm();
    }

    #[test]
    fn a_cancelled_run_stops_a_stalled_progress_sink() {
        let _serial = agent_slots::test_serial();
        let dir = tempfile::tempdir().unwrap();
        let mut spec = prompt_spec(
            "sh",
            vec![
                "-c".into(),
                "i=0; while [ $i -lt 1000 ]; do echo line; i=$((i+1)); done; sleep 5".into(),
            ],
            dir.path(),
        );
        spec.provider.timeout = Duration::from_secs(2);
        let runner = JobRunner::new(1, 1);
        let run = AgentRunHandle::new();
        let stop = Arc::clone(&run);
        let (tx, _rx) = std::sync::mpsc::sync_channel(1);
        let (done_tx, done_rx) = std::sync::mpsc::channel();
        let handle = std::thread::spawn(move || {
            let result = runner.run_controlled(
                &spec,
                JobRun {
                    handle: run,
                    progress: Some(tx),
                    timer: None,
                },
            );
            let _ = done_tx.send(result);
        });
        std::thread::sleep(Duration::from_millis(300));
        let stopped = std::time::Instant::now();
        stop.kill();
        let result = done_rx
            .recv_timeout(Duration::from_secs(2))
            .expect("a cancelled run with a stalled sink stayed alive");
        assert!(matches!(result, Err(JobError::Cancelled)), "{result:?}");
        assert!(
            stopped.elapsed() < Duration::from_secs(1),
            "the stop waited for the provider timeout: {:?}",
            stopped.elapsed()
        );
        drop(handle);
    }

    #[test]
    fn a_controlled_run_streams_stdout_and_stderr() {
        let _serial = agent_slots::test_serial();
        let dir = tempfile::tempdir().unwrap();
        let spec = prompt_spec(
            "sh",
            vec!["-c".into(), "printf 'out\\n'; printf 'err\\n' >&2".into()],
            dir.path(),
        );
        let runner = JobRunner::new(1, 1);
        let (tx, rx) = std::sync::mpsc::sync_channel(16);

        let out = runner
            .run_controlled(
                &spec,
                JobRun {
                    handle: AgentRunHandle::new(),
                    progress: Some(tx),
                    timer: None,
                },
            )
            .expect("the run completes");

        let events: Vec<JobProgress> = rx.try_iter().collect();
        assert!(
            events.contains(&JobProgress::StdoutLine("out\n".into())),
            "{events:?}"
        );
        assert!(
            events.contains(&JobProgress::StderrLine("err\n".into())),
            "{events:?}"
        );
        assert_eq!(out.stdout, "out\n");
        assert_eq!(out.stderr, "err\n");
        assert_eq!(out.text, "out\n");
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
    fn pid_alive(pid: &str) -> bool {
        Command::new("/bin/kill")
            .args(["-0", pid])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|status| status.success())
            .unwrap_or(false)
    }
}
