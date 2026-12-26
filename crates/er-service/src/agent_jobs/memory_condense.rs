use anyhow::{Context, Result};
use er_core::activity::ActivityResult;
use er_core::github_feedback::Authors;
use er_core::memory_condense::{
    apply_rule, cap_groups, proposals_from_reply, reword, rule_groups, validate_proposals,
    CondenseGroup, CondenseProposal,
};
use er_core::memory_feedback::FeedbackEvent;
use er_git::Git;
use er_store::kinds::memory_feedback::collect_feedback;
use er_store::ArtifactStore;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CondenseCommit {
    pub written: usize,
    pub dropped: usize,
    pub missed: Option<String>,
}

pub fn condense_repo(
    git: &dyn Git,
    repo_root: &str,
    remote_repo: Option<&str>,
) -> Option<(String, String)> {
    let remote = remote_repo
        .map(str::trim)
        .filter(|remote| !remote.is_empty())
        .and_then(er_github::RepoSlug::parse)
        .map(|slug| (slug.owner, slug.repo));
    remote.or_else(|| er_github::parse_origin_remote(git, repo_root))
}

pub fn rule_input(events: &[FeedbackEvent]) -> Vec<CondenseGroup> {
    let now = i64::try_from(er_core::clock::now_epoch_secs()).unwrap_or(i64::MAX);
    rule_groups(events, now)
}

pub(crate) fn feedback_authors() -> Authors {
    Authors {
        bot_logins: crate::config::load_global_config().pr_bot.logins,
        viewer: Some(er_core::annotations::LOCAL_AUTHOR.to_string()),
    }
}

pub fn condense_input(
    store: &ArtifactStore,
    owner: &str,
    repo: &str,
    authors: &Authors,
) -> Vec<CondenseGroup> {
    cap_groups(rule_input(&collect_feedback(store, owner, repo, authors)))
}

pub fn commit_from_reply(
    reply: &str,
    git: &dyn Git,
    repo_root: &str,
    remote_repo: Option<&str>,
    store: &ArtifactStore,
    authors: &Authors,
) -> Result<CondenseCommit> {
    let (owner, repo) = condense_repo(git, repo_root, remote_repo)
        .context("the repository has no GitHub owner and name")?;
    let proposals = proposals_from_reply(reply)?;
    commit_proposals(proposals, &owner, &repo, store, authors)
}

pub fn commit_proposals(
    proposals: Vec<CondenseProposal>,
    owner: &str,
    repo: &str,
    store: &ArtifactStore,
    authors: &Authors,
) -> Result<CondenseCommit> {
    let groups = rule_input(&collect_feedback(store, owner, repo, authors));
    let outcome = validate_proposals(proposals, &cap_groups(groups));
    let dropped = outcome.dropped;
    if outcome.rewordings.is_empty() {
        return Ok(CondenseCommit {
            written: 0,
            dropped,
            missed: None,
        });
    }
    let stamp = er_core::clock::now_rfc3339();
    let mut written = 0;
    let journaled = crate::activity::update_memory_journaled(
        store,
        owner,
        repo,
        crate::activity::user("condense_memory"),
        ActivityResult::Applied,
        |entries| {
            let groups = rule_input(&collect_feedback(store, owner, repo, authors));
            apply_rule(entries, &groups, &stamp);
            written = reword(entries, &outcome.rewordings);
            Ok(())
        },
    )?;
    Ok(CondenseCommit {
        written,
        dropped,
        missed: journaled.missed,
    })
}

#[cfg(test)]
pub(crate) mod tests;
