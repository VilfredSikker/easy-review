//! The caller's side of the actor: send, subscribe, read the view.
//!
//! A handle is cheap to clone and thread-safe. It carries the command sender,
//! the subscriber list and the published view; it never owns the state itself.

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

/// What an effect hands back: the caller's reply, and what it changed in the
/// tabs' content for the actor to apply first. The patch never reaches the
/// caller, so the public replies keep their shapes.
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
    /// A tab's first load failed. The actor records it for the key before
    /// the failed effect's answer, which publishes it.
    LoadFailed {
        key: TabKey,
        message: String,
    },
    EffectDone {
        result: Result<Effected, WorkspaceError>,
        reply: ReplySender,
    },
    /// An off-actor effect read GitHub; the actor applies what it read (and
    /// writes it, for a sync) before answering.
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
    /// A task on the app's task host moved. A flow whose release waited on
    /// it can now let its lease go.
    TasksChanged,
    Worktree(Box<crate::worktree::Step>),
    Notice(String),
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

    /// Sends a command and waits up to `timeout`. A timeout leaves the command
    /// running; the reply, if it ever arrives, has nowhere to go.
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

    /// Subscribes to events from now on. The returned receiver is removed from
    /// the list after its first failed read, i.e. once the caller drops it.
    pub fn subscribe(&self) -> Receiver<Event> {
        let (tx, rx) = mpsc::channel();
        if let Ok(mut subscribers) = self.subscribers.lock() {
            subscribers.push(tx);
        }
        rx
    }

    /// The last published view. Never blocks on the actor.
    pub fn view(&self) -> Arc<WorkspaceView> {
        match self.view.read() {
            Ok(view) => Arc::clone(&view),
            // A poisoned lock still holds the last complete Arc; a reader
            // that gives up here would blank the UI over a writer panic.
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
