use crate::GitHub;
use anyhow::Result;
use er_core::tab_identity::{DiffMode, TabIdentity};
use er_git::Git;

pub fn fetch_pr_diff(
    git: &dyn Git,
    github: &dyn GitHub,
    id: &TabIdentity<'_>,
) -> Option<Result<String>> {
    let pr_number = id.pr_number?;
    if id.checkout_root.is_some()
        && matches!(
            id.mode,
            DiffMode::Branch | DiffMode::Unstaged | DiffMode::Staged
        )
    {
        return None;
    }
    if id.is_remote() {
        if let Some(repo_slug) = id.remote_repo {
            let parts: Vec<&str> = repo_slug.split('/').collect();
            if parts.len() == 2 {
                return Some(
                    github
                        .pr_diff_remote(git, parts[0], parts[1], pr_number)
                        .map_err(anyhow::Error::from),
                );
            }
        }
        return Some(Err(anyhow::anyhow!(
            "Remote tab missing owner/repo for PR diff"
        )));
    }
    if id.repo_root.is_empty() {
        return None;
    }
    Some(
        github
            .pr_diff(git, pr_number, id.repo_root)
            .map_err(anyhow::Error::from),
    )
}

pub fn fetch_raw(
    git: &dyn Git,
    github: &dyn GitHub,
    id: &TabIdentity<'_>,
    scope: &str,
    committed_unpushed: bool,
) -> Result<String> {
    if id.mode == DiffMode::History || id.mode == DiffMode::Conflicts {
        anyhow::bail!("Cannot fetch diff in {:?} mode", id.mode);
    }
    if id.mode == DiffMode::Hidden {
        return Ok(String::new());
    }

    if let Some(result) = fetch_pr_diff(git, github, id) {
        return result;
    }

    if let Some(branch) = id.local_branch_view {
        let inputs = crate::diff_fetch::BranchScopeFetchInputs {
            repo_root: id.repo_root.to_string(),
            base_branch: id.base_branch.to_string(),
            local_branch_view: Some(branch.to_string()),
            pr_head_ref: id.pr_head_ref.map(str::to_string),
            pr_number: id.pr_number,
            checkout_root: id.checkout_root.map(str::to_string),
            remote_repo: id.remote_repo.map(str::to_string),
        };
        return crate::diff_fetch::fetch_branch_scope_raw(git, github, scope, &inputs);
    }

    if let Some(repo_slug) = id.remote_repo {
        let inputs = crate::diff_fetch::BranchScopeFetchInputs {
            repo_root: id.repo_root.to_string(),
            base_branch: id.base_branch.to_string(),
            local_branch_view: None,
            pr_head_ref: id.pr_head_ref.map(str::to_string),
            pr_number: id.pr_number,
            checkout_root: None,
            remote_repo: Some(repo_slug.to_string()),
        };
        return crate::diff_fetch::fetch_branch_scope_raw(git, github, scope, &inputs);
    }

    if scope == "staged" && committed_unpushed {
        let staged_raw = git.diff_raw("staged", id.base_branch, id.repo_root, id.pr_head_ref)?;
        if !staged_raw.is_empty() {
            return Ok(staged_raw);
        }
        match git.diff_raw_range("HEAD~1", "HEAD", id.repo_root) {
            Ok(raw) => return Ok(raw),
            Err(_) => return Ok(String::new()),
        }
    }

    git.diff_raw(scope, id.base_branch, id.repo_root, id.pr_head_ref)
        .map_err(anyhow::Error::from)
}

pub fn fetch_preview_head(github: &dyn GitHub, id: &TabIdentity<'_>) -> Option<String> {
    if id.pr_number.is_some()
        && (id.is_remote()
            || id.mode == DiffMode::PrDiff
            || (id.mode == DiffMode::Tour && id.tour_is_pr)
            || (id.local_branch_view.is_some() && id.checkout_root.is_none()))
    {
        id.remote_repo
            .and_then(|slug| slug.split_once('/'))
            .and_then(|(owner, repo)| {
                github
                    .pr_head_oid_remote(owner, repo, id.pr_number.unwrap_or(0))
                    .ok()
            })
    } else {
        None
    }
}

pub fn fetch_raw_with_preview_head(
    git: &dyn Git,
    github: &dyn GitHub,
    id: &TabIdentity<'_>,
    scope: &str,
    committed_unpushed: bool,
) -> Result<(String, Option<String>)> {
    let head = fetch_preview_head(github, id);
    let raw = fetch_raw(git, github, id, scope, committed_unpushed)?;
    let confirmed_head = fetch_preview_head(github, id);
    Ok((raw, if head == confirmed_head { head } else { None }))
}

#[derive(Debug, Clone)]
pub struct PrRefreshInputs {
    pub repo_root: String,
    pub pr_number: u64,
}

#[derive(Debug)]
pub struct PrRefreshResult {
    pub head_ref: String,
    pub resolved_base: String,
    pub last_diff_head_oid: Option<String>,
    pub commits: Vec<er_git::CommitInfo>,
}

pub fn fetch_pr_refresh_with(
    github: &dyn GitHub,
    git: &dyn Git,
    inputs: &PrRefreshInputs,
) -> Result<PrRefreshResult> {
    let pr_number = inputs.pr_number;
    let repo_root = inputs.repo_root.as_str();

    let (head_result, lookup_result) = std::thread::scope(|s| {
        let head_handle = s.spawn(move || crate::fetch_pr_head(git, pr_number, repo_root));
        let lookup = github.pr_base_branch_and_commits(repo_root, pr_number, 250);
        let head_result = head_handle
            .join()
            .unwrap_or_else(|_| Err(anyhow::anyhow!("pr head fetch thread panicked")));
        (head_result, lookup)
    });
    let head_ref = head_result?;

    let (base_branch, commits) = match lookup_result {
        Ok(pair) => pair,
        Err(_) => (
            github.pr_base_branch(pr_number, repo_root)?,
            github
                .pr_commits(repo_root, pr_number, 250)
                .map_err(|e| {
                    eprintln!("sync: pr commits re-fetch failed for #{pr_number}: {e}");
                })
                .unwrap_or_default(),
        ),
    };

    let resolved_base = github.fetch_pr_base_ref(git, repo_root, pr_number, &base_branch)?;
    let last_diff_head_oid = crate::rev_parse_oid(git, repo_root, &head_ref);

    Ok(PrRefreshResult {
        head_ref,
        resolved_base,
        last_diff_head_oid,
        commits,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{FakeGitHub, GhError};
    use er_git::FakeGit;

    fn identity(mode: DiffMode) -> TabIdentity<'static> {
        TabIdentity {
            repo_root: "/repo",
            current_branch: "feature",
            base_branch: "main",
            mode,
            tour_is_pr: false,
            remote_repo: None,
            pr_number: Some(7),
            local_branch_view: None,
            pr_head_ref: None,
            checkout_root: None,
        }
    }

    #[test]
    fn a_checked_out_branch_reads_the_working_tree_in_its_local_scopes() {
        let mut id = identity(DiffMode::Branch);
        id.checkout_root = Some("/repo");
        let github = FakeGitHub::default();
        for mode in [DiffMode::Branch, DiffMode::Unstaged, DiffMode::Staged] {
            id.mode = mode;
            assert!(fetch_pr_diff(&FakeGit::default(), &github, &id).is_none());
        }
        id.mode = DiffMode::PrDiff;
        let github = FakeGitHub::default().with_pr_diff(Ok("pr".to_string()));
        let diff = fetch_pr_diff(&FakeGit::default(), &github, &id);
        assert_eq!(diff.unwrap().unwrap(), "pr");
    }

    #[test]
    fn a_tab_with_no_pr_or_no_root_fetches_no_pr_diff() {
        let github = FakeGitHub::default();
        let mut id = identity(DiffMode::PrDiff);
        id.pr_number = None;
        assert!(fetch_pr_diff(&FakeGit::default(), &github, &id).is_none());
        let mut id = identity(DiffMode::PrDiff);
        id.repo_root = "";
        assert!(fetch_pr_diff(&FakeGit::default(), &github, &id).is_none());
    }

    #[test]
    fn a_remote_tab_reads_the_remote_diff_and_a_local_pr_tab_the_local_one() {
        let github = FakeGitHub::default()
            .with_pr_diff_remote(Ok("remote".to_string()))
            .with_pr_diff(Ok("local".to_string()));
        let mut remote = identity(DiffMode::PrDiff);
        remote.remote_repo = Some("o/r");
        let diff = fetch_pr_diff(&FakeGit::default(), &github, &remote);
        assert_eq!(diff.unwrap().unwrap(), "remote");

        let mut local = identity(DiffMode::PrDiff);
        local.local_branch_view = Some("pr/7");
        local.remote_repo = Some("o/r");
        let diff = fetch_pr_diff(&FakeGit::default(), &github, &local);
        assert_eq!(diff.unwrap().unwrap(), "local");

        let mut malformed = identity(DiffMode::PrDiff);
        malformed.remote_repo = Some("no-slash");
        let diff = fetch_pr_diff(&FakeGit::default(), &github, &malformed);
        assert!(diff.unwrap().is_err());
    }

    #[test]
    fn history_and_conflicts_fetch_no_raw_diff_and_hidden_fetches_an_empty_one() {
        let git = FakeGit::default();
        let github = FakeGitHub::default();
        for mode in [DiffMode::History, DiffMode::Conflicts] {
            assert!(fetch_raw(&git, &github, &identity(mode), "branch", false).is_err());
        }
        let hidden = fetch_raw(&git, &github, &identity(DiffMode::Hidden), "branch", false);
        assert_eq!(hidden.unwrap(), "");
    }

    #[test]
    fn a_just_committed_staged_view_shows_the_last_commit_while_nothing_is_staged() {
        let mut id = identity(DiffMode::Staged);
        id.pr_number = None;
        let git = FakeGit::default().with_diff_raw(Ok(String::new()));
        let github = FakeGitHub::default();
        let raw = fetch_raw(&git, &github, &id, "staged", true);
        assert!(raw.unwrap().is_empty());
        assert!(
            git.calls().iter().any(|c| c.contains("diff_raw_range")),
            "{:?}",
            git.calls()
        );
    }

    #[test]
    fn the_preview_head_is_read_only_for_a_pr_viewed_without_a_checkout() {
        let github = FakeGitHub::default().with_pr_head_oid_remote(Ok("abc".to_string()));
        let mut remote = identity(DiffMode::PrDiff);
        remote.remote_repo = Some("o/r");
        assert_eq!(fetch_preview_head(&github, &remote).as_deref(), Some("abc"));

        let mut checked_out = identity(DiffMode::Branch);
        checked_out.remote_repo = Some("o/r");
        checked_out.local_branch_view = Some("pr/7");
        checked_out.checkout_root = Some("/repo");
        assert!(fetch_preview_head(&github, &checked_out).is_none());
        assert!(fetch_preview_head(&github, &identity(DiffMode::PrDiff)).is_none());
    }

    fn preview_head_across(answers: [&str; 2]) -> Option<String> {
        let github = FakeGitHub::default()
            .with_pr_head_oid_remote_answers(answers.map(|a| Ok(a.to_string())).into())
            .with_pr_diff_remote(Ok("raw".to_string()));
        let mut id = identity(DiffMode::PrDiff);
        id.remote_repo = Some("o/r");
        let (raw, head) =
            fetch_raw_with_preview_head(&FakeGit::default(), &github, &id, "branch", false)
                .unwrap();
        assert_eq!(raw, "raw");
        head
    }

    #[test]
    fn a_head_that_holds_still_during_the_fetch_is_kept() {
        assert_eq!(preview_head_across(["a", "a"]).as_deref(), Some("a"));
    }

    #[test]
    fn a_head_that_moves_during_the_fetch_is_dropped() {
        assert_eq!(preview_head_across(["a", "b"]), None);
    }

    fn refresh_inputs() -> PrRefreshInputs {
        PrRefreshInputs {
            repo_root: "/repo".to_string(),
            pr_number: 7,
        }
    }

    fn unavailable() -> GhError {
        GhError::Timeout
    }

    #[test]
    fn a_refresh_reads_base_and_commits_from_one_lookup() {
        let git = FakeGit::default()
            .with_fetch(Ok(()))
            .with_rev_parse_verify(Ok(Some("oid1".to_string())));
        let github = FakeGitHub::default()
            .with_pr_base_branch_and_commits(Ok(("main".to_string(), Vec::new())))
            .with_fetch_pr_base_ref(Ok("origin/main".to_string()));
        let result = fetch_pr_refresh_with(&github, &git, &refresh_inputs()).unwrap();
        assert_eq!(result.head_ref, "refs/er/pr/7/head");
        assert_eq!(result.resolved_base, "origin/main");
        assert_eq!(result.last_diff_head_oid.as_deref(), Some("oid1"));
        assert!(github
            .calls()
            .iter()
            .all(|c| !c.starts_with("pr_base_branch(") && !c.starts_with("pr_commits(")));
    }

    #[test]
    fn a_failed_union_falls_back_to_two_calls_and_only_a_base_failure_is_fatal() {
        let git = FakeGit::default()
            .with_fetch(Ok(()))
            .with_rev_parse_verify(Ok(None));
        let github = FakeGitHub::default()
            .with_pr_base_branch_and_commits(Err(unavailable()))
            .with_pr_base_branch(Ok("main".to_string()))
            .with_pr_commits(Err(unavailable()))
            .with_fetch_pr_base_ref(Ok("origin/main".to_string()));
        let result = fetch_pr_refresh_with(&github, &git, &refresh_inputs()).unwrap();
        assert!(result.commits.is_empty());

        let no_base = FakeGitHub::default()
            .with_pr_base_branch_and_commits(Err(unavailable()))
            .with_pr_base_branch(Err(unavailable()));
        assert!(fetch_pr_refresh_with(&no_base, &git, &refresh_inputs()).is_err());
    }
}
