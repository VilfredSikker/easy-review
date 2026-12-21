use std::sync::mpsc::Sender;
use std::sync::Arc;

use er_core::dispositions::DispositionKind;
use er_core::memory_condense::{apply_rule, RuleOutcome};
use er_git::Git;
use er_store::kinds::memory::update_memory;
use er_store::kinds::memory_feedback::collect_feedback;
use er_store::ArtifactStore;

use crate::actor::WorkspaceDeps;
use crate::agent_jobs::memory_condense::{condense_repo, rule_input};
use crate::handle::ActorMsg;
use crate::protocol::TabContext;

pub(crate) fn learns_from(kind: DispositionKind) -> bool {
    matches!(
        kind,
        DispositionKind::Wrong | DispositionKind::DoesNotMatter
    )
}

pub(crate) fn run(store: &ArtifactStore, owner: &str, repo: &str) -> anyhow::Result<RuleOutcome> {
    if rule_input(&collect_feedback(store, owner, repo)).is_empty() {
        return Ok(RuleOutcome::default());
    }
    let now = er_core::clock::now_rfc3339();
    let mut outcome = RuleOutcome::default();
    update_memory(owner, repo, store, |entries| {
        let groups = rule_input(&collect_feedback(store, owner, repo));
        outcome = apply_rule(entries, &groups, &now);
    })?;
    Ok(outcome)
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
    let git: Arc<dyn Git> = Arc::clone(&deps.ports().git);
    let repo_root = context.repo_root.clone();
    let remote_repo = context.remote_repo.clone();
    let store = er_store::layout::store();
    let _ = std::thread::Builder::new().spawn(move || {
        let Some((owner, repo)) = condense_repo(&*git, &repo_root, remote_repo.as_deref()) else {
            return;
        };
        let message = match run(&store, &owner, &repo) {
            Ok(outcome) => notice(&outcome),
            Err(error) => Some(format!(
                "Memory could not learn from the dismissal: {error:#}"
            )),
        };
        if let Some(message) = message {
            let _ = tx.send(ActorMsg::Notice(message));
        }
    });
}

#[cfg(test)]
mod tests;
