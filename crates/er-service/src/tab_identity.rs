use std::path::PathBuf;

use er_core::tab_identity::{DiffMode, ResolvedTab, ReviewBucket, TabIdentity};
use er_store::layout::ErRoot;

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

pub fn pr_bucket_er_dir(id: &TabIdentity<'_>, git: &dyn er_git::Git) -> Option<String> {
    let pr_num = id.pr_number?;
    let owner_repo_slug = if let Some(remote_repo) = id.remote_repo {
        er_github::storage_slug::repo_storage_slug_for(git, id.repo_root, Some(remote_repo))
    } else {
        er_github::canonical_owner_repo_slug(git, id.repo_root)?
    };
    Some(
        er_store::layout::pr_bucket_dir(&owner_repo_slug, pr_num)
            .to_string_lossy()
            .into_owned(),
    )
}

pub fn branch_bucket_er_dir(id: &TabIdentity<'_>, git: &dyn er_git::Git) -> Option<String> {
    if let Some(remote_repo) = id.remote_repo {
        let pr_num = id.pr_number?;
        let owner_repo_slug =
            er_github::storage_slug::repo_storage_slug_for(git, id.repo_root, Some(remote_repo));
        return Some(
            er_store::layout::pr_bucket_dir(&owner_repo_slug, pr_num)
                .to_string_lossy()
                .into_owned(),
        );
    }
    let branch = id.branch_ref();
    if branch.is_empty() || id.repo_root.is_empty() {
        return None;
    }
    let repo_slug = er_github::storage_slug::repo_storage_slug_from_root(git, id.repo_root);
    let branch_slug = er_core::slug::slug_branch(branch);
    Some(
        er_store::layout::view_bucket_dir(&repo_slug, &branch_slug, "branch")
            .to_string_lossy()
            .into_owned(),
    )
}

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

pub fn managed_root(id: &TabIdentity<'_>, git: &dyn er_git::Git) -> Option<ErRoot> {
    if let Some(pr_num) = id.pr_number {
        if id.review_bucket() == ReviewBucket::Pr {
            let owner_repo_slug = if let Some(remote_repo) = id.remote_repo {
                Some(er_github::storage_slug::repo_storage_slug_for(
                    git,
                    id.repo_root,
                    Some(remote_repo),
                ))
            } else {
                er_github::canonical_owner_repo_slug(git, id.repo_root)
            };
            if let Some(slug) = owner_repo_slug {
                return Some(er_store::layout::resolve_managed_root_for_pr_bucket(
                    &slug, pr_num,
                ));
            }
        }
    }

    let branch = id.branch_ref();
    if branch.is_empty() || id.repo_root.is_empty() {
        return None;
    }
    let repo_slug = er_github::storage_slug::repo_storage_slug_from_root(git, id.repo_root);
    let branch_slug = er_core::slug::slug_branch(branch);
    let bucket = id.review_bucket_name();

    Some(er_store::layout::resolve_managed_root_for_view_bucket(
        &repo_slug,
        &branch_slug,
        bucket,
    ))
}

pub fn unresolved_root(repo_root: &str, git: &dyn er_git::Git) -> ErRoot {
    let dir = er_store::root::storage_root().join("unresolved");
    if repo_root.is_empty() {
        return ErRoot::managed(dir.to_string_lossy().into_owned());
    }
    ErRoot::managed(
        dir.join(er_github::storage_slug::repo_storage_slug_from_root(
            git, repo_root,
        ))
        .to_string_lossy()
        .into_owned(),
    )
}

pub fn local_branch_bucket_dir(git: &dyn er_git::Git, repo_root: &str, branch: &str) -> PathBuf {
    er_store::layout::view_bucket_dir(
        &er_github::storage_slug::repo_storage_slug_from_root(git, repo_root),
        &er_core::slug::slug_branch(branch),
        "branch",
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use er_core::tab_identity::workspace_key;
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

    #[test]
    fn local_branch_bucket_dir_uses_branch_view_bucket() {
        let tmp = tempfile::TempDir::new().unwrap();
        er_store::root::with_test_storage_root(tmp.path(), || {
            let ports = er_github::ports::Ports::for_test();
            let repo = er_github::storage_slug::repo_storage_slug_from_root(
                &*ports.git,
                "/tmp/example-repo",
            );
            let branch = er_core::slug::slug_branch("feature/foo");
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
        let tmp = tempfile::TempDir::new().unwrap();
        let dir = er_store::root::with_test_storage_root(tmp.path(), || {
            local_branch_bucket_dir(
                &*er_github::ports::Ports::for_test().git,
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

    #[test]
    fn every_bucket_path_matches_the_engine_fixture_byte_for_byte() {
        let root = tempfile::TempDir::new().unwrap();
        let lines =
            er_store::root::with_test_storage_root(root.path(), || bucket_lines(root.path()));
        let expected: Vec<&str> = include_str!("../tests/fixtures/bucket_paths.txt")
            .lines()
            .collect();
        assert_eq!(lines, expected);
    }

    fn bucket_lines(root: &std::path::Path) -> Vec<String> {
        use er_core::tab_identity::{DiffMode, TabIdentity};
        use er_git::FakeGit;
        let origin =
            FakeGit::default().with_remote_url(Ok("git@github.com:acme/widgets.git".to_string()));
        let no_origin = FakeGit::default();
        let base = |mode: DiffMode| TabIdentity {
            repo_root: "/fixture/repo-x",
            current_branch: "feature/foo",
            base_branch: "main",
            mode,
            tour_is_pr: false,
            remote_repo: None,
            pr_number: None,
            local_branch_view: None,
            pr_head_ref: None,
            checkout_root: None,
        };
        let local_pr = |mode: DiffMode| TabIdentity {
            pr_number: Some(12),
            local_branch_view: Some("pr/12"),
            pr_head_ref: Some("refs/er/pr/12/head"),
            ..base(mode)
        };
        let remote_pr = TabIdentity {
            repo_root: "/fixture/cwd",
            current_branch: "head",
            remote_repo: Some("Acme/Widgets"),
            pr_number: Some(7),
            ..base(DiffMode::PrDiff)
        };
        let cases: Vec<(&str, TabIdentity<'_>)> = vec![
            ("branch", base(DiffMode::Branch)),
            ("unstaged", base(DiffMode::Unstaged)),
            ("history", base(DiffMode::History)),
            ("tour", base(DiffMode::Tour)),
            ("local-pr-branch", local_pr(DiffMode::Branch)),
            ("local-pr-diff", local_pr(DiffMode::PrDiff)),
            (
                "local-pr-tour",
                TabIdentity {
                    tour_is_pr: true,
                    ..local_pr(DiffMode::Tour)
                },
            ),
            ("remote-pr", remote_pr),
            (
                "empty-branch",
                TabIdentity {
                    current_branch: "",
                    ..base(DiffMode::Branch)
                },
            ),
        ];
        let rel = |path: &str| {
            std::path::Path::new(path)
                .strip_prefix(root)
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_else(|_| format!("OUTSIDE {path}"))
        };
        let show = |dir: Option<String>| dir.map_or_else(|| "none".to_string(), |d| rel(&d));
        let mut out = Vec::new();
        for (git_name, git) in [("origin", &origin), ("no-origin", &no_origin)] {
            for (name, id) in &cases {
                let at = format!("{git_name} {name}");
                out.push(format!("{at} pr={}", show(pr_bucket_er_dir(id, git))));
                out.push(format!(
                    "{at} branch={}",
                    show(branch_bucket_er_dir(id, git))
                ));
                out.push(format!("{at} tour={}", show(tour_bucket_er_dir(id, git))));
                out.push(format!(
                    "{at} cross={}",
                    show(cross_tour_bucket_er_dir(id, git))
                ));
                let managed = managed_root(id, git);
                let made = managed
                    .as_ref()
                    .is_some_and(|r| std::path::Path::new(&r.er_dir()).is_dir());
                out.push(format!(
                    "{at} managed={} made={made}",
                    show(managed.map(|r| r.er_dir()))
                ));
            }
            for repo in ["/fixture/repo-x", ""] {
                out.push(format!(
                    "{git_name} unresolved {repo:?}={}",
                    rel(&unresolved_root(repo, git).er_dir())
                ));
            }
            out.push(format!(
                "{git_name} local-branch={}",
                rel(
                    &local_branch_bucket_dir(git, "/fixture/repo-x", "feature/foo")
                        .to_string_lossy()
                )
            ));
        }
        out
    }
}
