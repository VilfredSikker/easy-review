use er_core::slug::slugify;

use crate::Git;

pub fn rules_key(git: &dyn Git, repo_root: &str, remote_repo: Option<&str>) -> String {
    match remote_repo.map(str::trim).filter(|r| !r.is_empty()) {
        Some(remote) => {
            let name = remote.rsplit('/').next().unwrap_or(remote);
            slugify(name.trim_end_matches(".git"))
        }
        None => slug_repo(git, repo_root),
    }
}

pub fn slug_repo(git: &dyn Git, repo_root: &str) -> String {
    if let Ok(url) = git.remote_url(repo_root, "origin") {
        let url = url.trim_end_matches(".git").to_string();
        let name = url
            .rsplit('/')
            .next()
            .or_else(|| url.rsplit(':').next())
            .unwrap_or(&url)
            .to_string();
        if !name.is_empty() {
            return slugify(&name);
        }
    }
    std::path::Path::new(repo_root)
        .file_name()
        .and_then(|s| s.to_str())
        .map(slugify)
        .unwrap_or_else(|| "repo".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{FakeGit, GitError};

    fn no_remote() -> FakeGit {
        FakeGit::default().with_remote_url(Err(GitError::Failed {
            context: "no origin".into(),
            stderr: String::new(),
        }))
    }

    fn remote(url: &str) -> FakeGit {
        FakeGit::default().with_remote_url(Ok(url.into()))
    }

    #[test]
    fn slug_repo_uses_the_remote_url_from_the_handle() {
        assert_eq!(
            slug_repo(&remote("git@github.com:Acme/My-Repo.git"), "/anywhere"),
            "My-Repo"
        );
    }

    #[test]
    fn slug_repo_falls_back_to_the_directory_name_when_the_remote_is_missing() {
        assert_eq!(slug_repo(&no_remote(), "/tmp/Some-Dir"), "Some-Dir");
    }

    #[test]
    fn slug_repo_without_a_remote_keeps_its_storage_bytes() {
        for (root, expected) in [
            ("/tmp/Some-Dir", "Some-Dir"),
            ("/home/u/my repo", "my-repo"),
            ("/home/u/.hidden", ".hidden"),
            ("/home/u/__x__", "x"),
            ("/home/u/é-dir", "é-dir"),
            ("relative/dir/", "dir"),
            ("/", "repo"),
        ] {
            assert_eq!(slug_repo(&no_remote(), root), expected, "{root}");
        }
    }

    #[test]
    fn slug_repo_with_a_remote_keeps_its_storage_bytes() {
        for (url, expected) in [
            ("git@github.com:Acme/My-Repo.git", "My-Repo"),
            ("https://github.com/acme/widgets", "widgets"),
            ("git@host:solo.git", "git-host-solo"),
            ("https://example.com/acme/", "Fallback"),
            ("", "Fallback"),
        ] {
            assert_eq!(slug_repo(&remote(url), "/x/Fallback"), expected, "{url}");
        }
    }

    #[test]
    fn rules_key_names_a_remote_target_by_its_repo() {
        assert_eq!(
            rules_key(&no_remote(), "/x/clone", Some("acme/widgets.git")),
            "widgets"
        );
        assert_eq!(
            rules_key(&no_remote(), "/x/clone", Some("Widgets")),
            "Widgets"
        );
        assert_eq!(rules_key(&no_remote(), "/x/clone", Some("  ")), "clone");
        assert_eq!(rules_key(&no_remote(), "/x/clone", None), "clone");
    }
}
