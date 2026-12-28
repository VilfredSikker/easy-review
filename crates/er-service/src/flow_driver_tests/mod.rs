use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, MutexGuard};
use std::time::{Duration, Instant};

use crate::review_flow::arena::ArenaRunControls;
use crate::review_flow::driver::{ReviewFlowHost, ReviewFlowInputs};
use anyhow::Result;
use er_agent::jobs::{JobSink, LocalJobSink};
use er_core::config::ErConfig;
use er_core::review_flow::{FlowEvent, FlowState, ReviewFlow};
use er_core::task_target::BackgroundTaskTarget;
use er_github::ports::Ports;
use er_protocol::NoticeLevel;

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

    fn with_spawn(mut self, spawn: super::Spawn) -> Self {
        self.runner.spawn = spawn;
        self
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

fn counted_spawns(spawned: bool) -> (Arc<AtomicUsize>, super::Spawn) {
    let tries = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&tries);
    let spawn: super::Spawn = Arc::new(move |_work| {
        counted.fetch_add(1, Ordering::AcqRel);
        if spawned {
            Ok(())
        } else {
            Err(std::io::Error::other("no threads"))
        }
    });
    (tries, spawn)
}

#[test]
fn an_advance_whose_thread_did_not_spawn_lets_the_next_request_through() {
    let (tries, spawn) = counted_spawns(false);
    let harness = Harness::new(Ports::cli()).with_spawn(spawn);
    harness.runner.request_advance();
    harness.runner.request_advance();
    assert_eq!(tries.load(Ordering::Acquire), 2);
    assert!(!harness.runner.advance_pending.load(Ordering::Acquire));
}

#[test]
fn an_advance_still_waiting_to_run_takes_in_the_next_request() {
    let (tries, spawn) = counted_spawns(true);
    let harness = Harness::new(Ports::cli()).with_spawn(spawn);
    harness.runner.request_advance();
    harness.runner.request_advance();
    assert_eq!(tries.load(Ordering::Acquire), 1);
    assert!(harness.runner.advance_pending.load(Ordering::Acquire));
}

fn told_flow_notices(harness: &Harness) -> Vec<(String, bool, NoticeLevel)> {
    std::iter::from_fn(|| harness.actor_message())
        .filter_map(|message| match message {
            ActorMsg::FlowNotice {
                message,
                long,
                level,
            } => Some((message, long, level)),
            _ => None,
        })
        .collect()
}

#[test]
fn a_flow_notice_reaches_the_actor_with_its_length_and_level() {
    let harness = Harness::new(Ports::cli());
    while harness.actor_message().is_some() {}
    {
        let mut guard = harness.flows();
        guard
            .host
            .notify("Review flow started for northwind/ledger");
        guard.host.notify_long("Two proposals were dropped");
        guard
            .host
            .notify_failed("Review flow cleanup is still pending");
    }
    assert_eq!(
        told_flow_notices(&harness),
        vec![
            (
                "Review flow started for northwind/ledger".to_string(),
                false,
                NoticeLevel::Success
            ),
            (
                "Two proposals were dropped".to_string(),
                true,
                NoticeLevel::Success
            ),
            (
                "Review flow cleanup is still pending".to_string(),
                true,
                NoticeLevel::Error
            ),
        ]
    );
}

#[test]
fn a_finished_flow_with_no_candidates_toasts_as_success_and_a_failed_one_as_an_error() {
    let harness = Harness::new(Ports::cli());
    while harness.actor_message().is_some() {}
    let target = BackgroundTaskTarget {
        repo_root: "/northwind/ledger".into(),
        er_dir: "bucket".into(),
        branch_label: "fix-error-handling".into(),
        base_branch: "main".into(),
        scope: "branch".into(),
        pr_number: None,
        remote_repo: None,
        managed_local: true,
    };
    let mut finished = ReviewFlow::new("hash");
    finished.state = FlowState::Verifying;
    let mut failed = ReviewFlow::new("hash");
    {
        let mut guard = harness.flows();
        let host: &mut dyn ReviewFlowHost = &mut guard.host;
        host.apply_flow_event_notifying(
            &mut finished,
            &target,
            "bucket",
            false,
            FlowEvent::VerifyDone {
                kept: 0,
                dropped: 0,
                awaiting_accept: 0,
            },
        );
        host.apply_flow_event_notifying(
            &mut failed,
            &target,
            "bucket",
            false,
            FlowEvent::DriverFailed {
                reason: "no provider".into(),
            },
        );
    }
    let told = told_flow_notices(&harness);
    assert_eq!(
        told.iter().map(|(_, _, level)| *level).collect::<Vec<_>>(),
        vec![NoticeLevel::Success, NoticeLevel::Error]
    );
    assert!(told[0].0.contains("finished with no candidates to verify"));
    assert!(told[1].0.contains("failed: no provider"));
}
