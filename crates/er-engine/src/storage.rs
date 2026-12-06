//! Managed review-artifact storage shared by TUI and Desktop.
//!
//! Flat branch-level layout under
//! `<app_data>/easy-review/v1/repos/<repo_slug>/branches/<branch_slug>/`.
//! Version 1.0.0 keeps its data under `v1/` so a 0.6 install's files are left
//! untouched and never half-read.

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

#[cfg(test)]
mod tests {
    use super::*;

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
}
