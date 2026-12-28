use std::collections::HashSet;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, RwLock};
use std::thread;

use crate::tab_key::TabKey;

use crate::content::{ContentPatch, ReloadedAi, TabContent};
use crate::deps::WorkspaceDeps;
use crate::error::WorkspaceError;
use crate::handle::{broadcast, publish, ActorMsg, ReplySender};
use crate::protocol::{Event, Reply};
use crate::workspace::{WorkspaceState, WorkspaceView};

pub(crate) struct Reloaded {
    key: TabKey,
    since: u64,
    ai: Option<ReloadedAi>,
    reply: ReplySender,
}

pub(crate) type Spawn = fn(Box<dyn FnOnce() + Send>) -> std::io::Result<()>;

// ADR 0163
fn spawn_thread(read: Box<dyn FnOnce() + Send>) -> std::io::Result<()> {
    thread::Builder::new().spawn(read).map(drop)
}

pub(crate) struct SidecarReloads {
    running: HashSet<TabKey>,
    spawn: Spawn,
}

impl Default for SidecarReloads {
    fn default() -> Self {
        Self::with_spawn(spawn_thread)
    }
}

impl SidecarReloads {
    pub(crate) fn with_spawn(spawn: Spawn) -> Self {
        Self {
            running: HashSet::new(),
            spawn,
        }
    }

    pub(crate) fn start(
        &mut self,
        deps: &WorkspaceDeps,
        state: &WorkspaceState,
        tx: &Sender<ActorMsg>,
        key: TabKey,
        reply: ReplySender,
    ) {
        let Some(content) = state.view().tabs.get(&key).cloned() else {
            let _ = reply.send(Err(WorkspaceError::Failed(
                "no loaded tab has that key".into(),
            )));
            return;
        };
        if !self.running.insert(key) {
            let _ = reply.send(Ok(Reply::SidecarsReloaded {
                key,
                reloaded: false,
            }));
            return;
        }
        let (deps, tx, failed) = (deps.clone(), tx.clone(), reply.clone());
        let read = Box::new(move || {
            let ai = crate::effect::reload_ai(&deps, &content, false);
            let since = content.ai.revision;
            let _ = tx.send(ActorMsg::Reloaded(Box::new(Reloaded {
                key,
                since,
                ai,
                reply,
            })));
        });
        if let Err(error) = (self.spawn)(read) {
            self.running.remove(&key);
            let message = format!("start the sidecar read: {error}");
            let _ = failed.send(Err(WorkspaceError::Failed(message)));
        }
    }

    pub(crate) fn finish(
        &mut self,
        state: &mut WorkspaceState,
        done: Box<Reloaded>,
        subscribers: &Mutex<Vec<Sender<Event>>>,
        view: &RwLock<Arc<WorkspaceView>>,
    ) {
        let Reloaded {
            key,
            since,
            ai,
            reply,
        } = *done;
        self.running.remove(&key);
        let current = state.view().tabs.get(&key).map(|c| c.ai.revision);
        let reloaded = match ai {
            Some(ai) if current == Some(since) => {
                let patch = ContentPatch::Ai {
                    key,
                    since,
                    ai: Box::new(ai),
                };
                match state.apply_patch(patch) {
                    Ok((revision, _)) => {
                        publish(view, state);
                        broadcast(subscribers, Event::ViewPublished { revision });
                        true
                    }
                    Err(_) => false,
                }
            }
            _ => false,
        };
        let _ = reply.send(Ok(Reply::SidecarsReloaded { key, reloaded }));
    }
}

pub(crate) fn readers(state: &WorkspaceState, er_dir: &str) -> Vec<Arc<TabContent>> {
    state
        .view()
        .tabs
        .values()
        .filter(|content| content.context.er_dir == er_dir)
        .cloned()
        .collect()
}

pub(crate) fn with_reloaded_ai(
    deps: &WorkspaceDeps,
    readers: &[Arc<TabContent>],
    patch: ContentPatch,
) -> ContentPatch {
    let mut patches: Vec<ContentPatch> = readers
        .iter()
        .filter_map(|content| {
            let ai = crate::effect::reload_ai(deps, content, true)?;
            Some(ContentPatch::Ai {
                key: content.key,
                since: content.ai.revision,
                ai: Box::new(ai),
            })
        })
        .collect();
    patches.push(patch);
    ContentPatch::Several(patches)
}
