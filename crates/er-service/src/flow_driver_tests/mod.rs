use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, MutexGuard};
use std::time::{Duration, Instant};

use crate::review_flow::arena::ArenaRunControls;
use crate::review_flow::driver::ReviewFlowInputs;
use anyhow::Result;
use er_agent::jobs::{JobSink, LocalJobSink};
use er_core::config::ErConfig;
use er_core::review_flow::ReviewFlow;
use er_github::ports::Ports;

use super::{FlowRunner, SharedFlows};
use crate::deps::WorkspaceDeps;
use crate::handle::ActorMsg;
use crate::protocol::FlowContext;

mod driver;
mod producers;
mod proposals;
mod record;
mod results;
mod views;

pub(super) struct Harness {
    runner: FlowRunner,
    actor: Receiver<ActorMsg>,
}

impl Harness {
    pub(super) fn new(ports: Ports) -> Self {
        Self::with_deps(WorkspaceDeps::new(ports))
    }

    pub(super) fn with_tasks(ports: Ports, tasks: crate::tasks::TaskHost) -> Self {
        Self::with_deps(WorkspaceDeps::new(ports).with_tasks(tasks))
    }

    fn with_deps(deps: WorkspaceDeps) -> Self {
        let (tx, actor) = mpsc::channel();
        let sink: Arc<dyn JobSink> = Arc::new(LocalJobSink);
        let arena = ArenaRunControls::with_jobs(Arc::clone(&sink));
        let runner = FlowRunner::new(&deps, sink, arena, &tx);
        Self { runner, actor }
    }

    pub(super) fn actor_message(&self) -> Option<ActorMsg> {
        self.actor.try_recv().ok()
    }

    pub(super) fn flows(&self) -> MutexGuard<'_, SharedFlows> {
        self.runner.lock()
    }

    pub(super) fn reconcile(&self, buckets: &[String]) -> crate::protocol::Reply {
        self.runner.reconcile(buckets)
    }

    pub(super) fn set_context(&self, config: &ErConfig, view: ReviewFlowInputs) {
        self.flows().host.take_context(FlowContext {
            config: Arc::new(config.clone()),
            effort: None,
            view: Ok(view),
        });
    }

    pub(super) fn start(&self, scope: &str) -> Result<()> {
        let mut guard = self.flows();
        let SharedFlows { flows, host, .. } = &mut *guard;
        flows.start_review_flow(host, scope)
    }

    pub(super) fn start_full(&self, scope: &str) -> Result<()> {
        let mut guard = self.flows();
        let SharedFlows { flows, host, .. } = &mut *guard;
        flows.start_full_review_flow(host, scope)
    }

    pub(super) fn confirm(&self, er_dir: &str) -> Result<()> {
        let mut guard = self.flows();
        let SharedFlows { flows, host, .. } = &mut *guard;
        flows.confirm_review_flow(host, er_dir)
    }

    pub(super) fn rerun(&self, er_dir: &str) -> Result<()> {
        let mut guard = self.flows();
        let SharedFlows { flows, host, .. } = &mut *guard;
        flows.rerun_review_flow(host, er_dir, "branch")
    }

    pub(super) fn cancel(&self, er_dir: &str) -> bool {
        let mut guard = self.flows();
        let SharedFlows { flows, host, .. } = &mut *guard;
        flows.cancel_review_flow(host, er_dir)
    }

    pub(super) fn advance(&self) {
        let mut guard = self.flows();
        let SharedFlows { flows, host, .. } = &mut *guard;
        flows.advance_review_flows(host);
    }

    pub(super) fn flow(&self, er_dir: &str) -> ReviewFlow {
        self.flows()
            .flows
            .review_flow_for(er_dir)
            .cloned()
            .expect("the flow is shown")
    }

    pub(super) fn is_draining(&self, er_dir: &str) -> bool {
        self.flows().flows.review_flow_is_draining(er_dir)
    }

    pub(super) fn advance_until(
        &self,
        er_dir: &str,
        limit: Duration,
        what: &str,
        done: impl Fn(&ReviewFlow) -> bool,
    ) {
        let deadline = Instant::now() + limit;
        loop {
            self.advance();
            if done(&self.flow(er_dir)) {
                return;
            }
            assert!(Instant::now() < deadline, "{what}: {:?}", self.flow(er_dir));
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    pub(super) fn drain(&self, er_dir: &str) {
        let deadline = Instant::now() + Duration::from_secs(15);
        while self.is_draining(er_dir) {
            self.advance();
            assert!(Instant::now() < deadline, "cancelled writer did not drain");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    pub(super) fn run_until_terminal(&self, er_dir: &str) {
        self.advance_until(
            er_dir,
            Duration::from_secs(30),
            "review flow did not reach a terminal state",
            |flow| !flow.is_running(),
        );
    }
}

#[test]
fn an_advance_whose_thread_did_not_spawn_lets_the_next_request_through() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let pending = AtomicBool::new(true);
    super::release_if_not_spawned(&pending, Ok(()));
    assert!(pending.load(Ordering::Acquire));
    super::release_if_not_spawned::<()>(&pending, Err(std::io::Error::other("no threads")));
    assert!(!pending.load(Ordering::Acquire));
}
