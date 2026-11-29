//! The PR card's branch actions: merge, update branch, close and reopen,
//! ready and draft, and delete and restore branch. Each runs as an actor
//! effect through the workspace's GitHub port, so the actor never waits on
//! `gh`. Every call names the repository, a merge pins the head the page
//! showed, and fork PRs keep their branch (ADR 0040).

use er_engine::gh_pr_actions::{MergeMethod, PrAction};
use er_engine::github::{GhError, GitHub};
use serde::Deserialize;

use crate::actor::WorkspaceDeps;
use crate::app_records::sidebar::GithubStatusSnapshot;
use crate::handle::WorkspaceError;
use crate::protocol::{PrRef, Reply};

/// A branch action as the merge box sends it.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PrActionRequest {
    Merge {
        method: MergeMethod,
        #[serde(default)]
        auto: bool,
        /// Merge now past unmet requirements; offered only to a viewer GitHub
        /// lets bypass the base branch's rules.
        #[serde(default)]
        admin: bool,
        /// The head commit the card showed; GitHub refuses the merge if the
        /// branch moved since.
        expected_head: String,
        #[serde(default)]
        delete_branch: bool,
    },
    DisableAutoMerge,
    UpdateBranch {
        #[serde(default)]
        rebase: bool,
    },
    Close,
    Reopen,
    MarkReady,
    ConvertToDraft,
    DeleteBranch,
    RestoreBranch,
}

impl PrActionRequest {
    /// The wire action, which keeps the merge box's field names.
    pub fn from_wire(action: &er_protocol::PrAction) -> Result<Self, String> {
        serde_json::to_value(action)
            .and_then(serde_json::from_value)
            .map_err(|e| e.to_string())
    }
}

fn matches(pr: &PrRef, owner: &str, repo: &str, number: u64) -> bool {
    pr.number == number
        && pr.owner.eq_ignore_ascii_case(owner)
        && pr.repo.eq_ignore_ascii_case(repo)
}

/// Refuses an action built for another PR than the one the tab shows now, so
/// a confirm left open across a tab switch never lands on another PR.
pub fn still_shown(pr: &PrRef, owner: &str, repo: &str, number: u64) -> Result<(), String> {
    if matches(pr, owner, repo, number) {
        return Ok(());
    }
    Err(format!(
        "The active tab now shows {owner}/{repo}#{number}, not {}/{}#{}. Nothing was changed.",
        pr.owner, pr.repo, pr.number
    ))
}

/// The effect of `Command::RunGithubPrAction`. A refusal or a failed call
/// answers its text as it is.
pub(crate) fn run(
    deps: &WorkspaceDeps,
    pr: &PrRef,
    action: &PrActionRequest,
    cached: Option<&GithubStatusSnapshot>,
) -> Result<Reply, WorkspaceError> {
    let github = deps.ports().github.as_ref();
    perform(github, action, &pr.owner, &pr.repo, pr.number, cached)
        .map(|()| Reply::Acknowledged)
        .map_err(WorkspaceError::Failed)
}

fn perform(
    github: &dyn GitHub,
    action: &PrActionRequest,
    owner: &str,
    repo: &str,
    number: u64,
    cached: Option<&GithubStatusSnapshot>,
) -> Result<(), String> {
    let run = |a: PrAction| {
        github
            .run_pr_action(owner, repo, number, &a)
            .map_err(|e| e.to_string())
    };
    perform_with(github, action, owner, repo, number, cached, &run)
}

/// [`perform`] with the call that runs a `PrAction` handed in.
fn perform_with(
    github: &dyn GitHub,
    action: &PrActionRequest,
    owner: &str,
    repo: &str,
    number: u64,
    cached: Option<&GithubStatusSnapshot>,
    run: &dyn Fn(PrAction) -> Result<(), String>,
) -> Result<(), String> {
    match action {
        PrActionRequest::Merge {
            method,
            auto,
            admin,
            expected_head,
            delete_branch,
        } => {
            // An auto-merge has not happened yet, so there is nothing to
            // delete now; the box offers Delete once it has merged.
            let delete = *delete_branch && !*auto;
            // Check before merging, so a refusal never follows a merge.
            let status = if delete {
                Some(same_repo_status(cached)?)
            } else {
                None
            };
            run(PrAction::Merge {
                method: *method,
                auto: *auto,
                admin: *admin,
                head_oid: expected_head.clone(),
            })?;
            if let Some(status) = status {
                let merged = merged_now(pr_state(github, owner, repo, number))?;
                if merged {
                    // The merge was pinned to `expected_head`, so that is the
                    // tip the branch must still have to be safe to delete.
                    delete_branch_at(github, owner, repo, &status.head_ref, expected_head)
                        .map_err(|e| format!("Merged, but deleting the branch failed: {e}"))?;
                }
            }
            Ok(())
        }
        PrActionRequest::DisableAutoMerge => run(PrAction::DisableAutoMerge),
        PrActionRequest::UpdateBranch { rebase } => run(PrAction::UpdateBranch { rebase: *rebase }),
        PrActionRequest::Close => run(PrAction::Close),
        PrActionRequest::Reopen => run(PrAction::Reopen),
        PrActionRequest::MarkReady => run(PrAction::MarkReady),
        PrActionRequest::ConvertToDraft => run(PrAction::ConvertToDraft),
        PrActionRequest::DeleteBranch => {
            let status = same_repo_status(cached)?;
            // The cached state can be 30s old; a PR reopened on GitHub since
            // would be closed again by deleting its branch, so ask live too.
            not_open(&status.state)?;
            not_open(&pr_state(github, owner, repo, number).map_err(|e| {
                format!("Could not confirm the PR is closed, so the branch was kept: {e}")
            })?)?;
            delete_branch_at(github, owner, repo, &status.head_ref, &status.head_oid)
                .map_err(|e| e.to_string())
        }
        PrActionRequest::RestoreBranch => {
            let status = same_repo_status(cached)?;
            restore_branch_at(github, owner, repo, &status.head_ref, &status.head_oid)
                .map_err(|e| e.to_string())
        }
    }
}

fn pr_state(github: &dyn GitHub, owner: &str, repo: &str, number: u64) -> anyhow::Result<String> {
    github
        .pr_state(owner, repo, number)
        .map_err(|error| anyhow::anyhow!("gh pr view failed: {error}"))
}

fn delete_branch_at(
    github: &dyn GitHub,
    owner: &str,
    repo: &str,
    branch: &str,
    expected_tip: &str,
) -> anyhow::Result<()> {
    github
        .delete_remote_branch(owner, repo, branch, expected_tip)
        .map_err(|error| match error {
            GhError::Local { .. } => anyhow::Error::from(error),
            error => anyhow::anyhow!("Failed to delete branch {branch}: {error}"),
        })
}

fn restore_branch_at(
    github: &dyn GitHub,
    owner: &str,
    repo: &str,
    branch: &str,
    sha: &str,
) -> anyhow::Result<()> {
    github
        .restore_remote_branch(owner, repo, branch, sha)
        .map_err(|error| match error {
            GhError::Local { .. } => anyhow::Error::from(error),
            error => anyhow::anyhow!("Failed to restore branch {branch}: {error}"),
        })
}

/// Deleting an open PR's head branch closes the PR on GitHub.
fn not_open(state: &str) -> Result<(), String> {
    if state == "OPEN" {
        Err("Close or merge the PR before deleting its branch.".to_string())
    } else {
        Ok(())
    }
}

/// Whether a merge that `gh` accepted has actually landed. On a repo with a
/// merge queue, `gh pr merge` only enqueues the PR, and deleting its branch
/// then would drop it from the queue. A queued PR keeps its branch; the box
/// offers Delete once GitHub reports it merged.
fn merged_now(state: anyhow::Result<String>) -> Result<bool, String> {
    match state {
        Ok(s) => Ok(s == "MERGED"),
        Err(e) => Err(format!(
            "Merge sent, but its result could not be read, so the branch was kept: {e}"
        )),
    }
}

/// The cached status, for an action on the head branch. Refuses fork PRs: the
/// branch lives in the fork, and the base repo may hold an unrelated branch of
/// the same name, which a delete there would destroy (ADR 0040).
fn same_repo_status(
    cached: Option<&GithubStatusSnapshot>,
) -> Result<&GithubStatusSnapshot, String> {
    let status = cached
        .filter(|s| !s.head_ref.is_empty())
        .ok_or_else(|| "GitHub status not loaded yet. Refresh and try again.".to_string())?;
    if status.is_cross_repository {
        return Err("This PR's branch lives in a fork. Manage it on GitHub.".to_string());
    }
    Ok(status)
}

#[cfg(test)]
mod tests;
