//! Managed review-artifact storage shared by TUI and Desktop.
//!
//! Flat branch-level layout under
//! `<app_data>/easy-review/v1/repos/<repo_slug>/branches/<branch_slug>/`.
//! Version 1.0.0 keeps its data under `v1/` so a 0.6 install's files are left
//! untouched and never half-read.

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
