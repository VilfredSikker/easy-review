//! Managed review-artifact storage shared by TUI and Desktop.
//!
//! Flat branch-level layout under
//! `<app_data>/easy-review/v1/repos/<repo_slug>/branches/<branch_slug>/`.
//! Version 1.0.0 keeps its data under `v1/` so a 0.6 install's files are left
//! untouched and never half-read.

use std::path::PathBuf;

#[cfg(test)]
use er_core::slug::short_hash;
use er_core::slug::{named_slug, readable_part};

pub use er_core::slug::{
    is_pr_placeholder_branch, pr_placeholder_branch, repo_storage_slug, slug_branch, slugify,
};
pub use er_store::layout::{
    branch_dir, legacy_root_entries, legacy_root_entries_in, pr_bucket_dir,
    resolve_managed_root_for_pr_bucket, resolve_managed_root_for_view_bucket,
    resolve_managed_root_from_slugs, view_bucket_dir,
};
pub use er_store::root::{storage_base, storage_base_from, storage_root, storage_root_from};
#[cfg(any(test, feature = "test-support"))]
pub use er_store::root::{with_process_test_storage_root, with_test_storage_root};

/// The key a repo's `[risk.<repo>]` / `[file_kinds]` tables live under.
///
/// Pass `remote_repo` (`owner/repo`) only for a target with no clone: its
/// `repo_root` is whatever directory the process runs in, so the key comes from
/// the repo name, which is what [`slug_repo`] returns for a clone of it. With
/// `None` the clone is asked, so every view of one clone shares a key.
pub fn rules_key(git: &dyn er_git::Git, repo_root: &str, remote_repo: Option<&str>) -> String {
    match remote_repo.map(str::trim).filter(|r| !r.is_empty()) {
        Some(remote) => {
            let name = remote.rsplit('/').next().unwrap_or(remote);
            slugify(name.trim_end_matches(".git"))
        }
        None => slug_repo(git, repo_root),
    }
}

/// Derive a stable repo slug. Prefer the basename of the git remote origin URL;
/// fall back to the basename of `repo_root`.
pub fn slug_repo(git: &dyn er_git::Git, repo_root: &str) -> String {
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

/// The folder name for a repo, read from its `origin` remote.
///
/// Without a remote the canonical repo path is hashed, so two clones of
/// differently-named directories still get separate folders.
pub fn repo_storage_slug_from_root(git: &dyn er_git::Git, repo_root: &str) -> String {
    if let Some((owner, repo)) = crate::github::parse_origin_remote(git, repo_root) {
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

/// The folder name for a repo, preferring an explicit `owner/repo` over the
/// clone's origin.
pub fn repo_storage_slug_for(
    git: &dyn er_git::Git,
    repo_root: &str,
    remote_repo: Option<&str>,
) -> String {
    match remote_repo
        .map(str::trim)
        .filter(|remote| !remote.is_empty())
    {
        Some(remote) => crate::github::RepoSlug::parse(remote)
            .map(|slug| repo_storage_slug(&slug.owner, &slug.repo))
            .unwrap_or_else(|| repo_storage_slug_from_root(git, repo_root)),
        None => repo_storage_slug_from_root(git, repo_root),
    }
}

/// Directory for the checked-out branch's local review bucket.
///
/// This follows the same storage rules as a local `er` tab: the `branch` view
/// bucket under managed storage.
pub fn local_branch_bucket_dir(git: &dyn er_git::Git, repo_root: &str, branch: &str) -> PathBuf {
    view_bucket_dir(
        &repo_storage_slug_from_root(git, repo_root),
        &slug_branch(branch),
        "branch",
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn slug_branch_replaces_slashes_and_hashes_the_raw_name() {
        let slug = slug_branch("feature/foo");
        assert_eq!(slug, "feature-foo-f9320326");
        assert_eq!(slug, slug_branch("feature/foo"));
    }

    #[test]
    fn branch_slugs_differ_for_names_that_slugify_alike() {
        assert_ne!(slug_branch("feat/x"), slug_branch("feat-x"));
        assert_ne!(slug_branch("Feature"), slug_branch("feature"));
        assert_ne!(slug_branch("é"), slug_branch("e\u{301}"));
    }

    #[test]
    fn a_long_branch_name_gives_a_component_of_at_most_89_bytes() {
        let name = "a".repeat(300);
        let slug = slug_branch(&name);
        assert_eq!(slug.len(), 89, "{slug}");
        assert!(slug.ends_with(&short_hash(&name)), "{slug}");
    }

    #[test]
    fn ssh_https_and_host_alias_remotes_give_one_folder() {
        let parse = |url: &str| crate::github::parse_remote_url(url).expect(url);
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

        assert_eq!(
            crate::github::owner_repo_storage_slug("acme", "widgets"),
            expected
        );
        assert_eq!(
            crate::github::canonical_owner_repo_slug(&git, root).as_deref(),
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
    fn local_branch_bucket_dir_uses_branch_view_bucket() {
        let tmp = TempDir::new().unwrap();
        with_test_storage_root(tmp.path(), || {
            let ports = crate::ports::Ports::for_test();
            let repo = repo_storage_slug_from_root(&*ports.git, "/tmp/example-repo");
            let branch = slug_branch("feature/foo");
            let dir = local_branch_bucket_dir(&*ports.git, "/tmp/example-repo", "feature/foo");
            let s = dir.to_string_lossy();
            assert!(
                s.contains(&format!(
                    "repos/{repo}/branches/{branch}/view-buckets/branch"
                )),
                "{s}"
            );
        });
    }

    #[test]
    fn slug_repo_uses_the_remote_url_from_the_handle() {
        let fake = er_git::FakeGit::default()
            .with_remote_url(Ok("git@github.com:Acme/My-Repo.git".into()));
        assert_eq!(slug_repo(&fake, "/anywhere"), "My-Repo");
    }

    #[test]
    fn slug_repo_falls_back_to_the_directory_name_when_the_remote_is_missing() {
        let fake = er_git::FakeGit::default().with_remote_url(Err(er_git::GitError::Failed {
            context: "no origin".into(),
            stderr: String::new(),
        }));
        assert_eq!(slug_repo(&fake, "/tmp/Some-Dir"), "Some-Dir");
    }

    #[test]
    fn local_branch_buckets_are_always_managed() {
        let tmp = TempDir::new().unwrap();
        let dir = with_test_storage_root(tmp.path(), || {
            local_branch_bucket_dir(
                &*crate::ports::Ports::for_test().git,
                "/some/repo",
                "feature",
            )
        });

        let s = dir.to_string_lossy();
        assert!(
            s.starts_with(&*tmp.path().to_string_lossy()),
            "not under the storage root: {s}"
        );
        assert!(s.ends_with("view-buckets/branch"), "unexpected path: {s}");
    }
}
