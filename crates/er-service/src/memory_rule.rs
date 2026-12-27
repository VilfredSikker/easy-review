use std::sync::mpsc::Sender;
use std::sync::Arc;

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
    if rule_input(&collect_feedback(store, owner, repo, authors)).is_empty() {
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
            let groups = rule_input(&collect_feedback(store, owner, repo, authors));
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
    let git: Arc<dyn Git> = Arc::clone(&deps.ports().git);
    let repo_root = context.repo_root.clone();
    let remote_repo = context.remote_repo.clone();
    let store = er_store::layout::store();
    let _ = std::thread::Builder::new().spawn(move || {
        let Some((owner, repo)) = condense_repo(&*git, &repo_root, remote_repo.as_deref()) else {
            return;
        };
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

#[cfg(test)]
mod tests;
