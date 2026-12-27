use er_github::actions::PrAction;
use er_github::{GhError, GitHub};

use crate::app_records::sidebar::GithubStatusRecord;
use crate::deps::WorkspaceDeps;
use crate::error::WorkspaceError;
use crate::protocol::{PrActionRequest, PrRef, Reply};

fn matches(pr: &PrRef, owner: &str, repo: &str, number: u64) -> bool {
    pr.number == number
        && pr.owner.eq_ignore_ascii_case(owner)
        && pr.repo.eq_ignore_ascii_case(repo)
}

// ADR 0040
pub fn still_shown(pr: &PrRef, owner: &str, repo: &str, number: u64) -> Result<(), String> {
    if matches(pr, owner, repo, number) {
        return Ok(());
    }
    Err(format!(
        "The active tab now shows {owner}/{repo}#{number}, not {}/{}#{}. Nothing was changed.",
        pr.owner, pr.repo, pr.number
    ))
}

pub(crate) fn run(
    deps: &WorkspaceDeps,
    pr: &PrRef,
    action: &PrActionRequest,
    cached: Option<&GithubStatusRecord>,
) -> Result<Reply, WorkspaceError> {
    let github = deps.ports().github.as_ref();
    perform(github, action, &pr.owner, &pr.repo, pr.number, cached)
        .map(|()| Reply::Acknowledged)
        .map_err(WorkspaceError::Failed)
}

// ADR 0192
fn perform(
    github: &dyn GitHub,
    action: &PrActionRequest,
    owner: &str,
    repo: &str,
    number: u64,
    cached: Option<&GithubStatusRecord>,
) -> Result<(), String> {
    let run = |a: PrAction| {
        github
            .run_pr_action(owner, repo, number, &a)
            .map_err(|e| e.to_string())
    };
    perform_with(github, action, owner, repo, number, cached, &run)
}

// ADR 0040
fn perform_with(
    github: &dyn GitHub,
    action: &PrActionRequest,
    owner: &str,
    repo: &str,
    number: u64,
    cached: Option<&GithubStatusRecord>,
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
            let delete = *delete_branch && !*auto;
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
            // ADR 0040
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

fn not_open(state: &str) -> Result<(), String> {
    if state == "OPEN" {
        Err("Close or merge the PR before deleting its branch.".to_string())
    } else {
        Ok(())
    }
}

// ADR 0040
fn merged_now(state: anyhow::Result<String>) -> Result<bool, String> {
    match state {
        Ok(s) => Ok(s == "MERGED"),
        Err(e) => Err(format!(
            "Merge sent, but its result could not be read, so the branch was kept: {e}"
        )),
    }
}

// ADR 0040
fn same_repo_status(cached: Option<&GithubStatusRecord>) -> Result<&GithubStatusRecord, String> {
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
