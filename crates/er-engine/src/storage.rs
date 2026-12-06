//! Managed review-artifact storage shared by TUI and Desktop.
//!
//! Flat branch-level layout under
//! `<app_data>/easy-review/v1/repos/<repo_slug>/branches/<branch_slug>/`.
//! Version 1.0.0 keeps its data under `v1/` so a 0.6 install's files are left
//! untouched and never half-read.

use std::path::PathBuf;

#[cfg(test)]
use er_core::slug::short_hash;

pub use er_core::slug::{
    is_pr_placeholder_branch, pr_placeholder_branch, repo_storage_slug, slug_branch, slugify,
};
pub use er_git::slug::{rules_key, slug_repo};
pub use er_github::storage_slug::{repo_storage_slug_for, repo_storage_slug_from_root};
pub use er_store::layout::{
    branch_dir, legacy_root_entries, legacy_root_entries_in, pr_bucket_dir,
    resolve_managed_root_for_pr_bucket, resolve_managed_root_for_view_bucket,
    resolve_managed_root_from_slugs, view_bucket_dir,
};
pub use er_store::root::{storage_base, storage_base_from, storage_root, storage_root_from};
#[cfg(any(test, feature = "test-support"))]
pub use er_store::root::{with_process_test_storage_root, with_test_storage_root};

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
