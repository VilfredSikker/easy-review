use anyhow::Result;
use er_git::{Git, GitError};
use std::sync::Arc;

use crate::slug::RepoSlug;
use crate::{default_handle, CliGitHub, GhError};

impl CliGitHub {
    pub(crate) fn get_repo_info(
        &self,
        git: &dyn Git,
        repo_root: &str,
    ) -> Result<(String, String), GhError> {
        let cached = self.cache().repo_info.get_or_fetch(
            repo_root.to_string(),
            || -> Result<Arc<(String, String)>, GhError> {
                let remote = git.remote_url(repo_root, "origin").map_err(|error| {
                    let detail = match error {
                        GitError::Failed { stderr, .. } => stderr.trim().to_string(),
                        error => error.to_string(),
                    };
                    GhError::Local {
                        message: format!("Failed to get origin remote: {detail}"),
                    }
                })?;
                let parsed = RepoSlug::parse(&remote)
                    .map(|slug| (slug.owner, slug.repo))
                    .ok_or_else(|| GhError::Local {
                        message: format!("Cannot parse owner/repo from remote: {remote}"),
                    })?;
                Ok(Arc::new(parsed))
            },
        )?;
        Ok((cached.0.clone(), cached.1.clone()))
    }
}

impl CliGitHub {
    pub(crate) fn repo_name_with_owner(&self, dir: &str) -> Result<String, GhError> {
        let out = self.run_gh_args(
            &[
                "repo",
                "view",
                "--json",
                "nameWithOwner",
                "--jq",
                ".nameWithOwner",
            ],
            Some(dir),
        )?;
        let name = String::from_utf8_lossy(&out.body).trim().to_string();
        if name.is_empty() {
            return Err(GhError::Local {
                message: "empty repository name".to_string(),
            });
        }
        Ok(name)
    }
}

pub fn get_repo_info(git: &dyn Git, repo_root: &str) -> Result<(String, String)> {
    default_handle()
        .get_repo_info(git, repo_root)
        .map_err(anyhow::Error::from)
}

pub(crate) fn owner_repo_matches_slug(owner: &str, repo: &str, slug: &str) -> bool {
    let Some(slug) = RepoSlug::parse(slug) else {
        return false;
    };
    let expected = RepoSlug {
        owner: owner.to_string(),
        repo: repo.strip_suffix(".git").unwrap_or(repo).to_string(),
    };
    expected.eq_ignore_case(&slug)
}

pub(crate) fn remote_matches_repo(remote: &str, owner: &str, repo: &str) -> bool {
    let Some(slug) = RepoSlug::parse(remote) else {
        return false;
    };
    let expected = RepoSlug {
        owner: owner.to_string(),
        repo: repo.strip_suffix(".git").unwrap_or(repo).to_string(),
    };
    expected.eq_ignore_case(&slug)
}

pub fn parse_remote_url(url: &str) -> Option<(String, String)> {
    RepoSlug::parse(url).map(|slug| (slug.owner, slug.repo))
}

pub fn parse_origin_remote(git: &dyn Git, repo_root: &str) -> Option<(String, String)> {
    let url = git.remote_url(repo_root, "origin").ok()?;
    RepoSlug::parse_remote(&url).map(|slug| (slug.owner, slug.repo))
}

const PR_TEMPLATE_PATHS: [&str; 5] = [
    ".github/pull_request_template.md",
    ".github/PULL_REQUEST_TEMPLATE.md",
    "PULL_REQUEST_TEMPLATE.md",
    "docs/pull_request_template.md",
    "docs/PULL_REQUEST_TEMPLATE.md",
];

const PR_TEMPLATE_MAX_BYTES: usize = 32 * 1024;

fn pr_template_key(owner: &str, repo: &str, git_ref: &str) -> String {
    format!("{owner}/{repo}#").to_ascii_lowercase() + git_ref
}

impl CliGitHub {
    fn fetch_pr_template(
        &self,
        owner: &str,
        repo: &str,
        git_ref: &str,
    ) -> Result<Option<String>, GhError> {
        let slug = format!("{owner}/{repo}");
        for path in PR_TEMPLATE_PATHS {
            match self.file_at_ref(&slug, path, git_ref, PR_TEMPLATE_MAX_BYTES) {
                Ok(bytes) => return Ok(Some(String::from_utf8_lossy(&bytes).into_owned())),
                Err(GhError::NotFound { .. } | GhError::TooLarge { .. }) => {}
                Err(error) => return Err(error),
            }
        }
        Ok(None)
    }

    pub(crate) fn cached_pr_template(
        &self,
        owner: &str,
        repo: &str,
        git_ref: &str,
    ) -> Option<String> {
        self.cache()
            .pr_template
            .get_or_fetch(pr_template_key(owner, repo, git_ref), || {
                self.fetch_pr_template(owner, repo, git_ref)
            })
            .ok()
            .flatten()
    }
}

pub fn cached_pr_template(owner: &str, repo: &str, git_ref: &str) -> Option<String> {
    default_handle().cached_pr_template(owner, repo, git_ref)
}

pub fn canonical_owner_repo_slug(git: &dyn Git, repo_root: &str) -> Option<String> {
    let (owner, repo) = parse_origin_remote(git, repo_root)?;
    Some(er_core::slug::repo_storage_slug(&owner, &repo))
}

#[cfg(test)]
mod slug_tests {
    use super::*;

    #[test]
    fn canonical_slug_matches_for_ssh_and_https_urls() {
        let (ssh_owner, ssh_repo) = parse_remote_url("git@github.com:Acme/My-Repo.git").unwrap();
        let (https_owner, https_repo) =
            parse_remote_url("https://github.com/Acme/My-Repo.git").unwrap();

        let slug_ssh = er_core::slug::repo_storage_slug(&ssh_owner, &ssh_repo);
        let slug_https = er_core::slug::repo_storage_slug(&https_owner, &https_repo);

        assert_eq!(slug_ssh, slug_https);
        assert_eq!(slug_ssh, "acme-my-repo-80b59845");
    }

    #[test]
    fn canonical_slug_is_case_insensitive() {
        let slug_upper = er_core::slug::repo_storage_slug("Acme", "My-Repo");
        let slug_lower = er_core::slug::repo_storage_slug("acme", "my-repo");
        assert_eq!(slug_upper, slug_lower);
        assert_eq!(slug_upper, "acme-my-repo-80b59845");
    }

    #[test]
    fn canonical_slug_lowercased() {
        let (owner, repo) = parse_remote_url("https://github.com/UPPER/lower.git").unwrap();
        let slug = er_core::slug::repo_storage_slug(&owner, &repo);
        assert_eq!(slug, "upper-lower-eacd0cf6");
    }

    #[test]
    fn canonical_owner_repo_slug_reads_origin_remote() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::process::Command::new("git")
            .args(["init", "-b", "main"])
            .current_dir(root)
            .output()
            .unwrap();
        std::process::Command::new("git")
            .args(["remote", "add", "origin", "git@github.com:Acme/My-Repo.git"])
            .current_dir(root)
            .output()
            .unwrap();
        let slug = canonical_owner_repo_slug(&er_git::CliGit, root.to_str().unwrap())
            .expect("slug from origin");
        assert_eq!(slug, er_core::slug::repo_storage_slug("Acme", "My-Repo"));
    }
}
