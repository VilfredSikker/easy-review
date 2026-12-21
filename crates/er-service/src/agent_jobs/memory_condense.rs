use anyhow::{Context, Result};
use er_core::memory_condense::{
    condense_groups, merge_learned, proposals_from_reply, validate_proposals, CondenseGroup,
};
use er_git::Git;
use er_store::kinds::memory::update_memory;
use er_store::kinds::memory_feedback::collect_feedback;
use er_store::ArtifactStore;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CondenseCommit {
    pub written: usize,
    pub dropped: usize,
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

pub fn condense_input(store: &ArtifactStore, owner: &str, repo: &str) -> Vec<CondenseGroup> {
    let now = i64::try_from(er_core::clock::now_epoch_secs()).unwrap_or(i64::MAX);
    condense_groups(&collect_feedback(store, owner, repo), now)
}

pub fn commit_from_reply(
    reply: &str,
    git: &dyn Git,
    repo_root: &str,
    remote_repo: Option<&str>,
    store: &ArtifactStore,
) -> Result<CondenseCommit> {
    let (owner, repo) = condense_repo(git, repo_root, remote_repo)
        .context("the repository has no GitHub owner and name")?;
    let proposals =
        proposals_from_reply(reply).context("the agent printed no valid memory proposal block")?;
    commit_proposals(proposals, &owner, &repo, store)
}

pub fn commit_proposals(
    proposals: Vec<er_core::memory_condense::CondenseProposal>,
    owner: &str,
    repo: &str,
    store: &ArtifactStore,
) -> Result<CondenseCommit> {
    let groups = condense_input(store, owner, repo);
    let outcome = validate_proposals(proposals, &groups, &er_core::clock::now_rfc3339());
    let dropped = outcome.dropped;
    if outcome.entries.is_empty() {
        return Ok(CondenseCommit {
            written: 0,
            dropped,
        });
    }
    let mut written = 0;
    update_memory(owner, repo, store, |entries| {
        written = merge_learned(entries, outcome.entries);
    })?;
    Ok(CondenseCommit { written, dropped })
}

#[cfg(test)]
mod tests;
