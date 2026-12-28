use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, SyncSender};
use std::sync::Arc;

pub use crate::agent_run::AgentRunHandle;
use crate::agent_timing::AgentRunTimer;
use crate::job::{JobError, JobOutput, JobRun, JobRunner, JobSpec};
pub use crate::job::{JobProgress, RetryPolicy};

pub fn active_agent_slots() -> usize {
    crate::agent_slots::active_count()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct JobId(pub u64);

impl JobId {
    pub fn next() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Self(NEXT.fetch_add(1, Ordering::Relaxed))
    }
}

impl fmt::Display for JobId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "job-{}", self.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct JobLimits {
    pub slot_cap: usize,
    pub ceiling: usize,
    pub retry: RetryPolicy,
}

impl JobLimits {
    pub fn runner(&self) -> JobRunner {
        JobRunner::with_retry(self.slot_cap, self.ceiling, self.retry)
    }
}

#[derive(Clone, Debug)]
pub struct JobSubmission {
    pub spec: JobSpec,
    pub limits: JobLimits,
    pub handle: Arc<AgentRunHandle>,
    pub progress: Option<SyncSender<JobProgress>>,
    pub label: String,
}

pub type JobResult = Result<JobOutput, JobError>;

pub struct JobTicket {
    pub id: JobId,
    result: Receiver<JobResult>,
}

impl JobTicket {
    pub fn new(id: JobId, result: Receiver<JobResult>) -> Self {
        Self { id, result }
    }

    // ADR 0021
    pub fn wait(self) -> JobResult {
        self.result.recv().unwrap_or_else(|_| {
            Err(JobError::Spawn(anyhow::anyhow!(
                "{} ended without a result",
                self.id
            )))
        })
    }
}

// ADR 0021
pub trait JobSink: Send + Sync {
    fn submit(&self, job: JobSubmission) -> JobTicket;
}

pub fn run_job(job: JobSubmission) -> JobResult {
    let JobSubmission {
        spec,
        limits,
        handle,
        progress,
        label,
    } = job;
    let mut timer = AgentRunTimer::start();
    let output = limits.runner().run_controlled(
        &spec,
        JobRun {
            handle,
            progress,
            timer: Some(&mut timer),
        },
    );
    timer.emit(
        &label,
        &spec.provider.program,
        output.as_ref().is_ok_and(|output| output.status.success()),
    );
    output
}

#[derive(Clone, Copy, Debug, Default)]
pub struct LocalJobSink;

impl JobSink for LocalJobSink {
    fn submit(&self, job: JobSubmission) -> JobTicket {
        let id = JobId::next();
        let (tx, rx) = std::sync::mpsc::channel();
        let _ = tx.send(run_job(job));
        JobTicket::new(id, rx)
    }
}
