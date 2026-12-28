use std::collections::HashMap;
use std::sync::mpsc::Sender;
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError};

use er_core::activity::ActivityResult;
use er_core::dispositions::DispositionKind;
use er_core::github_feedback::Authors;
use er_core::memory_condense::{apply_rule, RuleOutcome};
use er_git::Git;
use er_store::kinds::memory_feedback::collect_feedback;
use er_store::ArtifactStore;

use crate::agent_jobs::memory_condense::{condense_repo, feedback_authors, rule_input};
use crate::deps::WorkspaceDeps;
use crate::handle::ActorMsg;
use crate::protocol::TabContext;

pub(crate) fn learns_from(kind: DispositionKind) -> bool {
    matches!(
        kind,
        DispositionKind::Wrong | DispositionKind::DoesNotMatter
    )
}

#[cfg(test)]
pub(crate) fn run(store: &ArtifactStore, owner: &str, repo: &str) -> anyhow::Result<RuleOutcome> {
    Ok(learn(store, owner, repo, &Authors::default())?.value)
}

fn learn(
    store: &ArtifactStore,
    owner: &str,
    repo: &str,
    authors: &Authors,
) -> anyhow::Result<crate::activity::Journaled<RuleOutcome>> {
    let groups = rule_input(&collect_feedback(store, owner, repo, authors));
    if groups.is_empty() {
        return Ok(crate::activity::Journaled::default());
    }
    let now = er_core::clock::now_rfc3339();
    let mut outcome = RuleOutcome::default();
    let written = crate::activity::update_memory_journaled(
        store,
        owner,
        repo,
        crate::activity::user("dismiss_finding"),
        ActivityResult::Waiting,
        |entries| {
            outcome = apply_rule(entries, &groups, &now);
            Ok(())
        },
    )?;
    Ok(crate::activity::Journaled {
        value: outcome,
        missed: written.missed,
    })
}

pub(crate) fn notice(outcome: &RuleOutcome) -> Option<String> {
    match outcome.created.as_slice() {
        [] => None,
        [title] => Some(format!(
            "Memory learned a rule from your dismissals of \"{title}\"; it stays off until you enable it"
        )),
        many => Some(format!(
            "Memory learned {} rules from your dismissals; they stay off until you enable them",
            many.len()
        )),
    }
}

pub(crate) fn after_dismissal(deps: &WorkspaceDeps, context: &TabContext, tx: Sender<ActorMsg>) {
    static LEARNING: LazyLock<Learning> = LazyLock::new(Learning::default);
    let git: Arc<dyn Git> = Arc::clone(&deps.ports().git);
    let repo_root = context.repo_root.clone();
    let remote_repo = context.remote_repo.clone();
    let key = format!(
        "{repo_root}\n{}",
        remote_repo.as_deref().unwrap_or_default()
    );
    LEARNING.run(key, tx, move |tx| {
        let Some((owner, repo)) = condense_repo(&*git, &repo_root, remote_repo.as_deref()) else {
            return;
        };
        let store = er_store::layout::store();
        let messages = match learn(&store, &owner, &repo, &feedback_authors()) {
            Ok(outcome) => vec![notice(&outcome.value), outcome.missed],
            Err(error) => vec![Some(format!(
                "Memory could not learn from the dismissal: {error:#}"
            ))],
        };
        for message in messages.into_iter().flatten() {
            let _ = tx.send(ActorMsg::Notice(message));
        }
    });
}

#[derive(Default)]
struct Learning {
    held: Mutex<HashMap<String, Option<Sender<ActorMsg>>>>,
}

struct LearningRelease<'a> {
    learning: &'a Learning,
    key: &'a str,
}

impl Drop for LearningRelease<'_> {
    fn drop(&mut self) {
        if std::thread::panicking() {
            self.learning.lock().remove(self.key);
        }
    }
}

impl Learning {
    fn lock(&self) -> MutexGuard<'_, HashMap<String, Option<Sender<ActorMsg>>>> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn run(
        &'static self,
        key: String,
        tx: Sender<ActorMsg>,
        pass: impl Fn(&Sender<ActorMsg>) + Send + 'static,
    ) {
        {
            let mut held = self.lock();
            if let Some(again) = held.get_mut(&key) {
                *again = Some(tx);
                return;
            }
            held.insert(key.clone(), None);
        }
        let owned = key.clone();
        let spawned =
            std::thread::Builder::new().spawn(move || self.until_settled(&owned, tx, pass));
        if spawned.is_err() {
            self.lock().remove(&key);
        }
    }

    fn until_settled(&self, key: &str, mut tx: Sender<ActorMsg>, pass: impl Fn(&Sender<ActorMsg>)) {
        let _released = LearningRelease {
            learning: self,
            key,
        };
        loop {
            pass(&tx);
            let mut held = self.lock();
            match held.get_mut(key).and_then(Option::take) {
                Some(next) => tx = next,
                None => {
                    held.remove(key);
                    return;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;
