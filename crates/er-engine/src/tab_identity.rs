//! What a tab reviews, and the storage buckets that follows from it.
//!
//! The identity types and their pure rules live in `er_core::tab_identity`.
//! The functions here read a repository through `Git` to resolve a bucket, so
//! they stay with the engine's storage layout.

use crate::paths::ErRoot;

pub use er_core::tab_identity::*;

/// Resolve a saved tab the way a restore does: the git reads a tab makes
/// before its first refresh, and no network call. A local PR tab opens on PR
/// Diff and a plain or branch tab on Branch; the checkout root is left unset.
///
/// A remote PR tab has no clone, so it roots at the process's directory, as
/// its constructor does.
pub fn resolve_descriptor(
    git: &dyn er_git::Git,
    d: &er_core::tabs_record::TabDescriptor,
) -> anyhow::Result<ResolvedTab> {
    use anyhow::Context;
    use er_core::tabs_record::TabKind;

    let non_empty = |value: &Option<String>| value.clone().filter(|s| !s.is_empty());
    if d.kind == TabKind::RemotePr {
        let owner = d.pr_owner.clone().context("remote_pr missing owner")?;
        let repo = d.pr_repo.clone().context("remote_pr missing repo")?;
        let number = d.pr_number.context("remote_pr missing number")?;
        let repo_root = std::env::current_dir()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|_| ".".to_string());
        return Ok(ResolvedTab {
            repo_root,
            current_branch: non_empty(&d.branch).unwrap_or_default(),
            base_branch: non_empty(&d.base_ref).unwrap_or_default(),
            mode: DiffMode::PrDiff,
            tour_is_pr: false,
            remote_repo: Some(format!("{owner}/{repo}")),
            pr_number: Some(number),
            local_branch_view: None,
            pr_head_ref: None,
            checkout_root: None,
        });
    }

    let (local_branch_view, pr_number, pr_head_ref, mode) = match d.kind {
        TabKind::LocalBranch => {
            let branch = d
                .branch
                .clone()
                .context("local_branch descriptor missing branch")?;
            (Some(branch), None, None, DiffMode::Branch)
        }
        TabKind::LocalPr => {
            let number = d
                .pr_number
                .context("local_pr descriptor missing pr_number")?;
            let view = d.branch.clone().unwrap_or_else(|| format!("pr/{number}"));
            (
                Some(view),
                Some(number),
                d.pr_head_ref.clone(),
                DiffMode::PrDiff,
            )
        }
        TabKind::Working | TabKind::RemotePr => (None, None, None, DiffMode::Branch),
    };
    // Prefer the persisted (user-chosen) base; fall back to auto-detection.
    let base_branch = match non_empty(&d.base_ref) {
        Some(base) => base,
        None => git.detect_base_branch(&d.repo_root)?,
    };
    let current_branch = git.current_branch(&d.repo_root)?;
    Ok(ResolvedTab {
        repo_root: d.repo_root.clone(),
        current_branch,
        base_branch,
        mode,
        tour_is_pr: false,
        remote_repo: None,
        pr_number,
        local_branch_view,
        pr_head_ref,
        checkout_root: None,
    })
}

/// PR bucket dir (`prs/pr-<N>/`) for a PR tab (local clone or remote), or
/// `None` when the tab has no PR. Mirrors the `Pr`-bucket arm of
/// [`managed_root`]; needs a resolvable owner/repo for local clones.
pub fn pr_bucket_er_dir(id: &TabIdentity<'_>, git: &dyn er_git::Git) -> Option<String> {
    let pr_num = id.pr_number?;
    let owner_repo_slug = if let Some(remote_repo) = id.remote_repo {
        crate::storage::repo_storage_slug_for(git, id.repo_root, Some(remote_repo))
    } else {
        crate::github::canonical_owner_repo_slug(git, id.repo_root)?
    };
    Some(
        crate::storage::pr_bucket_dir(&owner_repo_slug, pr_num)
            .to_string_lossy()
            .into_owned(),
    )
}

/// Directory of the "branch" review bucket for this tab — where `tour.json`
/// lives — regardless of the currently active view bucket. The guided tour
/// walks the branch diff, so it lives in the per-branch "branch" view bucket
/// and stays discoverable from the working-tree views (Branch/Unstaged/Staged/
/// History/Tour) — but not the PR Diff view (see `reload_ai_state`). Remote
/// tabs have no working tree, so the PR bucket is their only bucket. Returns
/// `None` when storage can't be resolved (empty repo/branch). Uses pure path
/// helpers (no dir creation).
pub fn branch_bucket_er_dir(id: &TabIdentity<'_>, git: &dyn er_git::Git) -> Option<String> {
    if let Some(remote_repo) = id.remote_repo {
        let pr_num = id.pr_number?;
        let owner_repo_slug =
            crate::storage::repo_storage_slug_for(git, id.repo_root, Some(remote_repo));
        return Some(
            crate::storage::pr_bucket_dir(&owner_repo_slug, pr_num)
                .to_string_lossy()
                .into_owned(),
        );
    }
    let branch = id.branch_ref();
    if branch.is_empty() || id.repo_root.is_empty() {
        return None;
    }
    let repo_slug = crate::storage::repo_storage_slug_from_root(git, id.repo_root);
    let branch_slug = crate::storage::slug_branch(branch);
    Some(
        crate::storage::view_bucket_dir(&repo_slug, &branch_slug, "branch")
            .to_string_lossy()
            .into_owned(),
    )
}

/// Storage bucket for the tour attached to the current view context: the PR bucket
/// when the active context is the PR diff (PrDiff, remote, or a Guide tab opened from
/// the PR view — see `tour_context_is_pr`), otherwise the branch bucket. Both
/// `generate_tour` (write) and `resolve_view_tour` (read) route through this, so a
/// tour is always written where it will be read — including when "Re-run guide" is
/// clicked from inside the Guide (Tour mode), where the active mode alone is ambiguous.
pub fn tour_bucket_er_dir(id: &TabIdentity<'_>, git: &dyn er_git::Git) -> Option<String> {
    if id.tour_context_is_pr() {
        pr_bucket_er_dir(id, git)
    } else {
        branch_bucket_er_dir(id, git)
    }
}

pub fn cross_tour_bucket_er_dir(id: &TabIdentity<'_>, git: &dyn er_git::Git) -> Option<String> {
    if id.tour_context_is_pr() {
        branch_bucket_er_dir(id, git)
    } else {
        pr_bucket_er_dir(id, git)
    }
}

/// The managed root this tab's active bucket resolves to, or `None` when
/// it cannot be resolved (empty repo or branch) and the caller should keep
/// the root it has.
///
/// Only the PR Diff view (head-vs-base) uses the shared PR bucket
/// (prs/pr-<N>/). Its review artifacts — triage, review.json, questions,
/// reviewed — stay separate from the local working-tree views. Remote tabs
/// are always PrDiff (review_bucket() == Pr). Branch/Unstaged/Staged/History
/// fall through to per-branch view buckets even on a local PR tab: the local
/// branch diff is a different diff than the PR head-vs-base diff, so it is
/// reviewed independently.
pub fn managed_root(id: &TabIdentity<'_>, git: &dyn er_git::Git) -> Option<ErRoot> {
    if let Some(pr_num) = id.pr_number {
        if id.review_bucket() == ReviewBucket::Pr {
            let owner_repo_slug = if let Some(remote_repo) = id.remote_repo {
                Some(crate::storage::repo_storage_slug_for(
                    git,
                    id.repo_root,
                    Some(remote_repo),
                ))
            } else {
                crate::github::canonical_owner_repo_slug(git, id.repo_root)
            };
            if let Some(slug) = owner_repo_slug {
                return Some(crate::storage::resolve_managed_root_for_pr_bucket(
                    &slug, pr_num,
                ));
            }
        }
    }

    let branch = id.branch_ref();
    if branch.is_empty() || id.repo_root.is_empty() {
        return None;
    }
    let repo_slug = crate::storage::repo_storage_slug_from_root(git, id.repo_root);
    let branch_slug = crate::storage::slug_branch(branch);
    let bucket = id.review_bucket_name();

    Some(crate::storage::resolve_managed_root_for_view_bucket(
        &repo_slug,
        &branch_slug,
        bucket,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use er_core::tabs_record::{TabDescriptor, TabKind};
    use er_git::FakeGit;

    fn descriptor(kind: TabKind) -> TabDescriptor {
        TabDescriptor {
            kind,
            repo_root: "/repo".to_string(),
            branch: None,
            pr_owner: None,
            pr_repo: None,
            pr_number: None,
            pr_head_ref: None,
            base_ref: None,
            extra: serde_json::Map::new(),
        }
    }

    fn git() -> FakeGit {
        FakeGit::default()
            .with_current_branch(Ok("checkout".to_string()))
            .with_detect_base_branch(Ok("detected".to_string()))
    }

    #[test]
    fn a_plain_tab_reads_its_checkout_and_detects_its_base() -> anyhow::Result<()> {
        let git = git();
        let resolved = resolve_descriptor(&git, &descriptor(TabKind::Working))?;
        assert_eq!(resolved.current_branch, "checkout");
        assert_eq!(resolved.base_branch, "detected");
        assert_eq!(resolved.mode, DiffMode::Branch);
        assert_eq!(resolved.local_branch_view, None);
        assert_eq!(resolved.identity().review_bucket(), ReviewBucket::Branch);
        assert_eq!(
            git.calls(),
            vec![
                "detect_base_branch(repo_root=\"/repo\")",
                "current_branch(repo_root=\"/repo\")"
            ]
        );
        Ok(())
    }

    #[test]
    fn a_saved_base_skips_detection() -> anyhow::Result<()> {
        let git = git();
        let mut d = descriptor(TabKind::LocalBranch);
        d.branch = Some("feature".to_string());
        d.base_ref = Some("origin/main".to_string());
        let resolved = resolve_descriptor(&git, &d)?;
        assert_eq!(resolved.base_branch, "origin/main");
        assert_eq!(resolved.local_branch_view.as_deref(), Some("feature"));
        assert_eq!(resolved.mode, DiffMode::Branch);
        assert_eq!(git.calls(), vec!["current_branch(repo_root=\"/repo\")"]);
        Ok(())
    }

    #[test]
    fn a_local_pr_tab_opens_on_its_pr_diff() -> anyhow::Result<()> {
        let mut d = descriptor(TabKind::LocalPr);
        d.pr_number = Some(12);
        d.pr_head_ref = Some("refs/er/pr/12/head".to_string());
        let resolved = resolve_descriptor(&git(), &d)?;
        assert_eq!(resolved.mode, DiffMode::PrDiff);
        assert_eq!(resolved.pr_number, Some(12));
        assert_eq!(resolved.local_branch_view.as_deref(), Some("pr/12"));
        assert_eq!(resolved.pr_head_ref.as_deref(), Some("refs/er/pr/12/head"));
        assert_eq!(resolved.remote_repo, None);
        assert_eq!(resolved.identity().review_bucket(), ReviewBucket::Pr);
        Ok(())
    }

    #[test]
    fn a_remote_pr_tab_touches_no_git() -> anyhow::Result<()> {
        let git = git();
        let mut d = descriptor(TabKind::RemotePr);
        d.pr_owner = Some("acme".to_string());
        d.pr_repo = Some("widgets".to_string());
        d.pr_number = Some(7);
        d.branch = Some("head".to_string());
        d.base_ref = Some(String::new());
        let resolved = resolve_descriptor(&git, &d)?;
        assert!(resolved.identity().is_remote());
        assert_eq!(resolved.remote_repo.as_deref(), Some("acme/widgets"));
        assert_eq!(resolved.current_branch, "head");
        assert_eq!(resolved.base_branch, "");
        assert_eq!(resolved.mode, DiffMode::PrDiff);
        assert!(git.calls().is_empty());
        Ok(())
    }

    #[test]
    fn a_descriptor_missing_its_kind_fields_is_refused() {
        let git = git();
        assert!(resolve_descriptor(&git, &descriptor(TabKind::LocalBranch)).is_err());
        assert!(resolve_descriptor(&git, &descriptor(TabKind::LocalPr)).is_err());
        assert!(resolve_descriptor(&git, &descriptor(TabKind::RemotePr)).is_err());
        assert!(git.calls().is_empty(), "a refused descriptor ran git");
    }

    #[test]
    fn a_descriptor_keys_a_remote_pr_on_its_remote() {
        let remote = TabDescriptor {
            pr_owner: Some("acme".to_string()),
            pr_repo: Some("widgets".to_string()),
            pr_number: Some(7),
            ..descriptor(TabKind::RemotePr)
        };
        assert_eq!(remote.workspace_key(), workspace_key(None, "acme/widgets"));
        assert_ne!(remote.workspace_key(), "/repo");
        let opened = TabDescriptor {
            repo_root: String::new(),
            ..remote.clone()
        };
        assert_eq!(opened.workspace_key(), remote.workspace_key());
        let local = TabDescriptor {
            pr_number: Some(7),
            ..descriptor(TabKind::LocalPr)
        };
        assert_eq!(local.workspace_key(), "/repo");
        assert_eq!(descriptor(TabKind::Working).workspace_key(), "/repo");
    }

    #[test]
    fn an_identity_keys_the_same_actor_as_its_descriptor() -> anyhow::Result<()> {
        let remote = TabDescriptor {
            pr_owner: Some("acme".to_string()),
            pr_repo: Some("widgets".to_string()),
            pr_number: Some(7),
            ..descriptor(TabKind::RemotePr)
        };
        let tab = resolve_descriptor(&git(), &remote)?;
        assert!(!tab.repo_root.is_empty());
        assert_eq!(tab.identity().workspace_key(), remote.workspace_key());
        let local_pr = ResolvedTab {
            remote_repo: Some("acme/widgets".to_string()),
            local_branch_view: Some("pr/7".to_string()),
            ..resolve_descriptor(&git(), &descriptor(TabKind::Working))?
        };
        assert_eq!(local_pr.identity().workspace_key(), "/repo");
        Ok(())
    }

    /// One key function: no crate builds an actor key by hand, and the old
    /// helper is gone. The needles are built at run time so this text never
    /// matches itself.
    #[test]
    fn no_actor_key_is_built_outside_workspace_key() {
        let crates = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let old = ["service", "_key"].concat();
        let by_hand = ["\"remote", ":"].concat();
        let mut found = Vec::new();
        let mut dirs = vec![crates];
        while let Some(dir) = dirs.pop() {
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    if path.file_name().is_some_and(|name| name != "target") {
                        dirs.push(path);
                    }
                    continue;
                }
                if path.extension().is_none_or(|ext| ext != "rs") {
                    continue;
                }
                let Ok(text) = std::fs::read_to_string(&path) else {
                    continue;
                };
                let allowed = usize::from(path.ends_with("er-core/src/tab_identity.rs"));
                if text.matches(&old).count() > 0 || text.matches(&by_hand).count() > allowed {
                    found.push(path.display().to_string());
                }
            }
        }
        assert!(found.is_empty(), "actor keys built by hand in {found:?}");
    }
}
