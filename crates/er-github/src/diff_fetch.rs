use crate::GitHub;
use er_git::Git;

#[derive(Debug, Clone)]
pub struct BranchScopeFetchInputs {
    pub repo_root: String,
    pub base_branch: String,
    pub local_branch_view: Option<String>,
    pub pr_head_ref: Option<String>,
    pub pr_number: Option<u64>,
    pub checkout_root: Option<String>,
    pub remote_repo: Option<String>,
}

impl BranchScopeFetchInputs {
    pub fn dedupe_key(&self) -> (String, u64) {
        let repo = self
            .remote_repo
            .clone()
            .or_else(|| self.checkout_root.clone())
            .or_else(|| Some(self.repo_root.clone()))
            .unwrap_or_default();
        (repo, self.pr_number.unwrap_or(0))
    }
}

pub fn fetch_branch_scope_raw(
    git: &dyn Git,
    github: &dyn GitHub,
    scope: &str,
    inputs: &BranchScopeFetchInputs,
) -> anyhow::Result<String> {
    if let Some(ref branch) = inputs.local_branch_view {
        return if let Some(checkout_root) = inputs.checkout_root.as_deref() {
            match scope {
                "unstaged" | "staged" => git
                    .diff_raw(scope, &inputs.base_branch, checkout_root, None)
                    .map_err(anyhow::Error::from),
                _ => git
                    .diff_checkout_against_base(checkout_root, &inputs.base_branch)
                    .map_err(anyhow::Error::from),
            }
        } else if let Some(head_ref) = inputs.pr_head_ref.as_deref() {
            if let Some(pr_number) = inputs.pr_number {
                github
                    .pr_diff(git, pr_number, &inputs.repo_root)
                    .map_err(anyhow::Error::from)
            } else {
                git.diff_against_branch(&inputs.repo_root, &inputs.base_branch, head_ref)
                    .map_err(anyhow::Error::from)
            }
        } else if let Some(pr_number) = inputs.pr_number {
            github
                .pr_diff(git, pr_number, &inputs.repo_root)
                .map_err(anyhow::Error::from)
        } else {
            git.diff_against_branch(&inputs.repo_root, &inputs.base_branch, branch)
                .map_err(anyhow::Error::from)
        };
    }

    if let Some(ref repo_slug) = inputs.remote_repo {
        let parts: Vec<&str> = repo_slug.split('/').collect();
        if parts.len() == 2 {
            let owner = parts[0];
            let repo = parts[1];
            if let Some(pr_number) = inputs.pr_number {
                return github
                    .pr_diff_remote(git, owner, repo, pr_number)
                    .map_err(anyhow::Error::from);
            }
        }
        anyhow::bail!("Remote tab missing owner/repo or pr_number");
    }

    anyhow::bail!("Cannot fetch branch diff: tab has no branch view, checkout root, or remote")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::FakeGitHub;
    use er_git::FakeGit;

    fn inputs() -> BranchScopeFetchInputs {
        BranchScopeFetchInputs {
            repo_root: "/repo".to_string(),
            base_branch: "main".to_string(),
            local_branch_view: Some("pr/7".to_string()),
            pr_head_ref: None,
            pr_number: Some(7),
            checkout_root: None,
            remote_repo: None,
        }
    }

    #[test]
    fn a_local_pr_tab_whose_refs_have_not_landed_fetches_the_pr_parity_diff() {
        let git = FakeGit::default().with_diff_against_branch(Ok("branch".to_string()));
        let github = FakeGitHub::default().with_pr_diff(Ok("pr".to_string()));
        let raw = fetch_branch_scope_raw(&git, &github, "branch", &inputs()).unwrap();
        assert_eq!(raw, "pr");
        assert!(git
            .calls()
            .iter()
            .all(|c| !c.contains("diff_against_branch")));
    }

    #[test]
    fn a_remote_tab_dedupes_on_its_slug_a_local_tab_on_its_checkout_else_on_the_repo() {
        let mut tab = inputs();
        tab.remote_repo = Some("o/r".to_string());
        tab.checkout_root = Some("/wt".to_string());
        assert_eq!(tab.dedupe_key(), ("o/r".to_string(), 7));
        tab.remote_repo = None;
        assert_eq!(tab.dedupe_key(), ("/wt".to_string(), 7));
        tab.checkout_root = None;
        tab.pr_number = None;
        assert_eq!(tab.dedupe_key(), ("/repo".to_string(), 0));
    }
}
