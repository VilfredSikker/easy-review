use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

use crate::tab_key::TabKey;
use er_agent::job::JobProgress;
use er_agent::jobs::JobId;

use crate::content::ContentPatch;
use crate::error::{WorkspaceError, REPLY_TIMEOUT};
use crate::protocol::{Command, Event, JobOutcome, Reply};
use crate::workspace::{WorkspaceState, WorkspaceView};

pub(crate) type ReplySender = Sender<Result<Reply, WorkspaceError>>;

pub(crate) struct Effected {
    pub reply: Reply,
    pub patch: Option<ContentPatch>,
}

impl From<Reply> for Effected {
    fn from(reply: Reply) -> Self {
        Self { reply, patch: None }
    }
}

impl Effected {
    pub(crate) fn patched(reply: Reply, patch: ContentPatch) -> Self {
        Self {
            reply,
            patch: Some(patch),
        }
    }
}

pub(crate) enum ActorMsg {
    Command {
        command: Command,
        reply: ReplySender,
    },
    LoadFailed {
        key: TabKey,
        message: String,
    },
    EffectDone {
        result: Result<Effected, WorkspaceError>,
        reply: ReplySender,
    },
    Fetched {
        result: Result<crate::github_sync::Fetched, WorkspaceError>,
        reply: ReplySender,
    },
    JobProgress {
        job: JobId,
        line: JobProgress,
    },
    JobFinished {
        job: JobId,
        outcome: JobOutcome,
    },
    ArenaChanged,
    FlowsChanged(crate::flows::FlowsUpdate),
    Reloaded(Box<crate::sidecar_reload::Reloaded>),
    FlowTick,
    TasksChanged,
    Worktree(Box<crate::worktree::Step>),
    Notice(String),
    FlowNotice {
        message: String,
        long: bool,
        level: er_protocol::NoticeLevel,
    },
}

#[derive(Clone)]
pub struct WorkspaceHandle {
    pub(crate) tx: Sender<ActorMsg>,
    pub(crate) subscribers: Arc<Mutex<Vec<Sender<Event>>>>,
    pub(crate) view: Arc<RwLock<Arc<WorkspaceView>>>,
}

impl WorkspaceHandle {
    pub fn send(&self, command: Command) -> Receiver<Result<Reply, WorkspaceError>> {
        let (reply_tx, reply_rx) = mpsc::channel();
        self.send_to(command, reply_tx);
        reply_rx
    }

    pub(crate) fn send_to(&self, command: Command, reply: Sender<Result<Reply, WorkspaceError>>) {
        let _ = self.tx.send(ActorMsg::Command { command, reply });
    }

    pub fn send_and_wait(&self, command: Command) -> Result<Reply, WorkspaceError> {
        self.send_and_wait_with(command, REPLY_TIMEOUT)
    }

    pub fn send_and_wait_with(
        &self,
        command: Command,
        timeout: Duration,
    ) -> Result<Reply, WorkspaceError> {
        let replies = self.send(command);
        match replies.recv_timeout(timeout) {
            Ok(result) => result,
            Err(RecvTimeoutError::Timeout) => Err(WorkspaceError::Timeout(timeout)),
            Err(RecvTimeoutError::Disconnected) => Err(WorkspaceError::Disconnected),
        }
    }

    pub fn subscribe(&self) -> Receiver<Event> {
        let (tx, rx) = mpsc::channel();
        if let Ok(mut subscribers) = self.subscribers.lock() {
            subscribers.push(tx);
        }
        rx
    }

    pub fn view(&self) -> Arc<WorkspaceView> {
        match self.view.read() {
            Ok(view) => Arc::clone(&view),
            Err(poisoned) => Arc::clone(&poisoned.into_inner()),
        }
    }
}

pub(crate) fn refuse_unknown_tab(reply: ReplySender) {
    let _ = reply.send(Err(WorkspaceError::Failed(
        "no loaded tab has that key".into(),
    )));
}

pub(crate) fn publish(view: &RwLock<Arc<WorkspaceView>>, state: &WorkspaceState) {
    let next = Arc::new(state.view().clone());
    match view.write() {
        Ok(mut current) => *current = next,
        Err(poisoned) => *poisoned.into_inner() = next,
    }
}

pub(crate) fn broadcast(subscribers: &Mutex<Vec<Sender<Event>>>, event: Event) {
    if let Ok(mut subscribers) = subscribers.lock() {
        subscribers.retain(|sender| sender.send(event.clone()).is_ok());
    }
}
