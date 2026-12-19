use std::path::PathBuf;

use er_core::slug::{named_slug, readable_part, repo_storage_slug};
use er_git::Git;

use crate::{parse_origin_remote, RepoSlug};

pub fn repo_storage_slug_from_root(git: &dyn Git, repo_root: &str) -> String {
    if let Some((owner, repo)) = parse_origin_remote(git, repo_root) {
        return repo_storage_slug(&owner, &repo);
    }
    let canonical = std::fs::canonicalize(repo_root).unwrap_or_else(|_| PathBuf::from(repo_root));
    let raw = canonical.to_string_lossy().into_owned();
    let readable = canonical
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default();
    named_slug(&raw, &readable_part(readable))
}

pub fn repo_storage_slug_for(git: &dyn Git, repo_root: &str, remote_repo: Option<&str>) -> String {
    match remote_repo
        .map(str::trim)
        .filter(|remote| !remote.is_empty())
    {
        Some(remote) => RepoSlug::parse(remote)
            .map(|slug| repo_storage_slug(&slug.owner, &slug.repo))
            .unwrap_or_else(|| repo_storage_slug_from_root(git, repo_root)),
        None => repo_storage_slug_from_root(git, repo_root),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn repo_with_origin(origin: &str) -> TempDir {
        let tmp = TempDir::new().unwrap();
        let run = |args: &[&str]| {
            let out = std::process::Command::new("git")
                .args(args)
                .current_dir(tmp.path())
                .output()
                .unwrap();
            assert!(out.status.success(), "git {args:?}: {out:?}");
        };
        run(&["init", "-q", "-b", "main"]);
        run(&["remote", "add", "origin", origin]);
        tmp
    }

    #[test]
    fn every_producer_gives_one_folder_for_one_pr() {
        let tmp = repo_with_origin("git@github.com:acme/widgets.git");
        let root = tmp.path().to_str().unwrap();
        let git = er_git::CliGit;
        let expected = "acme-widgets-d782c874";

        assert_eq!(repo_storage_slug("acme", "widgets"), expected);
        assert_eq!(
            crate::canonical_owner_repo_slug(&git, root).as_deref(),
            Some(expected)
        );
        assert_eq!(repo_storage_slug_for(&git, root, None), expected);
        assert_eq!(
            repo_storage_slug_for(&git, root, Some("acme/widgets")),
            expected
        );
        assert_eq!(repo_storage_slug_from_root(&git, root), expected);
    }

    #[test]
    fn a_clone_without_a_remote_hashes_its_canonical_path() {
        let first = TempDir::new().unwrap();
        let second = TempDir::new().unwrap();
        std::fs::create_dir_all(first.path().join("same-name")).unwrap();
        std::fs::create_dir_all(second.path().join("same-name")).unwrap();
        let git = er_git::FakeGit::default();

        let one =
            repo_storage_slug_from_root(&git, first.path().join("same-name").to_str().unwrap());
        let two =
            repo_storage_slug_from_root(&git, second.path().join("same-name").to_str().unwrap());

        assert!(one.starts_with("same-name-"), "{one}");
        assert_eq!(one.len(), "same-name-".len() + 8, "{one}");
        assert_ne!(one, two, "two canonical paths must get different folders");
    }

    #[cfg(unix)]
    #[test]
    fn a_clone_without_a_remote_keeps_its_storage_bytes() {
        let git = er_git::FakeGit::default();
        assert_eq!(
            repo_storage_slug_from_root(&git, "/nonexistent/er-fixture/Some Repo"),
            "some-repo-04283446"
        );
    }

    #[test]
    fn a_bare_remote_keeps_its_folder() {
        let git = er_git::FakeGit::default();
        for remote in [
            "Acme/Widgets",
            "Acme/Widgets.git",
            "acme/widgets",
            "vendor/lib",
        ] {
            let expected = repo_storage_slug("acme", "widgets");
            let key = repo_storage_slug_for(&git, "/repo", Some(remote));
            if remote == "vendor/lib" {
                assert_eq!(key, "vendor-lib-87fb7046", "{remote}");
            } else {
                assert_eq!(key, expected, "{remote}");
            }
        }
    }

    #[test]
    fn origin_forms_and_their_owner_repo_share_the_folder() {
        let git = er_git::FakeGit::default();
        let expected = "acme-widgets-d782c874";
        for remote in [
            "Acme/Widgets",
            "git@github.com:Acme/Widgets.git",
            "https://github.com/Acme/Widgets.git",
            "ssh://git@github.com:22/Acme/Widgets",
            "git@github.com:/Acme/Widgets.git",
            "https://github.com//Acme/Widgets",
            "git+ssh://git@github.com/Acme/Widgets.git",
        ] {
            assert_eq!(
                repo_storage_slug_for(&git, "/repo", Some(remote)),
                expected,
                "{remote}"
            );
        }
    }

    #[test]
    fn windows_paths_are_not_read_as_github_repos() {
        let git = er_git::FakeGit::default()
            .with_remote_url(Ok("git@github.com:acme/widgets.git".into()));
        let github_users_me = repo_storage_slug("users", "me");

        for remote in ["C:/Users/me/repo", "C:/Users/me/other", "D:/Users/me/x"] {
            let key = repo_storage_slug_for(&git, "/repo", Some(remote));
            assert_eq!(key, "acme-widgets-d782c874", "{remote}: clone fallback");
            assert_ne!(
                key, github_users_me,
                "{remote}: must not collide with GitHub"
            );
        }
        assert_ne!(github_users_me, "acme-widgets-d782c874");
    }

    #[test]
    fn unparseable_remotes_fall_back_to_the_clone_folder() {
        let git = er_git::FakeGit::default()
            .with_remote_url(Ok("git@github.com:acme/widgets.git".into()));
        for remote in [
            "/Users/me/x.git",
            "/srv/git/w.git",
            "file:///srv/git/w.git",
            "~/x/y",
            "../a/b",
            "./a/b",
            "a/b/c",
            "",
        ] {
            assert_eq!(
                repo_storage_slug_for(&git, "/repo", Some(remote)),
                "acme-widgets-d782c874",
                "{remote}"
            );
        }
    }

    #[test]
    fn ssh_https_and_host_alias_remotes_give_one_folder() {
        let parse = |url: &str| crate::parse_remote_url(url).expect(url);
        let (owner, repo) = parse("git@github.com:o/r.git");
        let expected = repo_storage_slug(&owner, &repo);

        for url in [
            "git@github.com:o/r.git",
            "https://github.com/o/r",
            "git@github-work:o/r.git",
        ] {
            let (owner, repo) = parse(url);
            assert_eq!(repo_storage_slug(&owner, &repo), expected, "{url}");
        }
    }
}
