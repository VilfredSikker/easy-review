use super::TabState;

#[derive(Debug, Clone)]
pub struct PreloadedBranchRaw {
    pub raw: String,
    pub preview_head_oid: Option<String>,
    pub base_branch: String,
    pub pr_number: Option<u64>,
    pub local_branch_view: Option<String>,
    pub checkout_root: Option<String>,
    pub remote_repo: Option<String>,
    pub pr_head_ref: Option<String>,
    pub parity: bool,
}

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
    scope: &str,
    inputs: &BranchScopeFetchInputs,
) -> anyhow::Result<String> {
    if let Some(ref branch) = inputs.local_branch_view {
        return if let Some(checkout_root) = inputs.checkout_root.as_deref() {
            match scope {
                "unstaged" | "staged" => {
                    crate::git::git_diff_raw(scope, &inputs.base_branch, checkout_root, None)
                }
                _ => crate::git::git_diff_checkout_against_base(checkout_root, &inputs.base_branch),
            }
        } else if let Some(head_ref) = inputs.pr_head_ref.as_deref() {
            if let Some(pr_number) = inputs.pr_number {
                crate::github::gh_pr_diff(pr_number, &inputs.repo_root)
            } else {
                crate::git::git_diff_against_branch(
                    &inputs.repo_root,
                    &inputs.base_branch,
                    head_ref,
                )
            }
        } else if let Some(pr_number) = inputs.pr_number {
            crate::github::gh_pr_diff(pr_number, &inputs.repo_root)
        } else {
            crate::git::git_diff_against_branch(&inputs.repo_root, &inputs.base_branch, branch)
        };
    }

    if let Some(ref repo_slug) = inputs.remote_repo {
        let parts: Vec<&str> = repo_slug.split('/').collect();
        if parts.len() == 2 {
            let owner = parts[0];
            let repo = parts[1];
            if let Some(pr_number) = inputs.pr_number {
                return crate::github::gh_pr_diff_remote(owner, repo, pr_number);
            }
        }
        anyhow::bail!("Remote tab missing owner/repo or pr_number");
    }

    anyhow::bail!("Cannot fetch branch diff: tab has no branch view, checkout root, or remote")
}

impl TabState {
    #[expect(
        clippy::suspicious_operation_groupings,
        reason = "pre.* and self.* fields intentionally differ in name (e.g. checkout_root vs local_branch_checkout_root)"
    )]
    pub fn take_preloaded_branch_raw(&mut self) -> Option<String> {
        let pre = self.preloaded_branch_raw.take()?;
        let base_matches = normalize_base(&pre.base_branch) == normalize_base(&self.base_branch);
        let ref_matches = pre.pr_head_ref == self.pr_head_ref || pre.parity;
        let valid = base_matches
            && ref_matches
            && pre.pr_number == self.pr_number
            && pre.local_branch_view == self.local_branch_view
            && pre.checkout_root == self.local_branch_checkout_root
            && pre.remote_repo == self.remote_repo;
        if valid {
            self.preview_head_oid = pre.preview_head_oid;
            Some(pre.raw)
        } else {
            None
        }
    }

    pub fn take_preloaded_branch_ai(
        &mut self,
        bucket_dir: &str,
        diff_hash: &str,
        arbiter_overlay: Option<&[u8]>,
    ) -> Option<super::AiState> {
        if let Some(pre) = self.preloaded_branch_ai.as_ref() {
            if pre.bucket_dir == bucket_dir && pre.diff_hash == diff_hash {
                let pre = self.preloaded_branch_ai.take()?;
                return (pre.arbiter_overlay.as_deref() == arbiter_overlay).then_some(pre.ai);
            }
        }
        None
    }
}

fn normalize_base(base: &str) -> &str {
    base.strip_prefix("origin/").unwrap_or(base)
}

pub struct BranchAiPreload {
    pub bucket_dir: String,
    pub diff_hash: String,
    pub arbiter_overlay: Option<Vec<u8>>,
    pub ai: super::AiState,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_preloaded(raw: &str) -> PreloadedBranchRaw {
        PreloadedBranchRaw {
            raw: raw.to_string(),
            base_branch: "main".to_string(),
            pr_number: Some(42),
            local_branch_view: Some("feature-x".to_string()),
            checkout_root: None,
            remote_repo: None,
            pr_head_ref: Some("refs/er/pr/42/head".to_string()),
            preview_head_oid: None,
            parity: true,
        }
    }

    fn tab_with(f: impl FnOnce(&mut TabState)) -> TabState {
        let mut tab = TabState::new_for_test(vec![]);
        tab.base_branch = "main".to_string();
        tab.pr_number = Some(42);
        tab.local_branch_view = Some("feature-x".to_string());
        tab.pr_head_ref = Some("refs/er/pr/42/head".to_string());
        f(&mut tab);
        tab
    }

    #[test]
    fn take_consumes_once_and_returns_raw_when_inputs_match() {
        let mut tab = tab_with(|t| t.preloaded_branch_raw = Some(make_preloaded("raw-branch")));
        assert_eq!(
            tab.take_preloaded_branch_raw().as_deref(),
            Some("raw-branch")
        );
        assert!(tab.take_preloaded_branch_raw().is_none(), "one-shot");
    }

    #[test]
    fn take_drops_slot_when_pr_number_changed() {
        let mut tab = tab_with(|t| t.preloaded_branch_raw = Some(make_preloaded("raw")));
        tab.pr_number = Some(99);
        assert!(tab.take_preloaded_branch_raw().is_none());
        assert!(tab.preloaded_branch_raw.is_none(), "slot dropped");
    }

    #[test]
    fn take_drops_slot_when_base_branch_changed() {
        let mut tab = tab_with(|t| t.preloaded_branch_raw = Some(make_preloaded("raw")));
        tab.base_branch = "develop".to_string();
        assert!(tab.take_preloaded_branch_raw().is_none());
    }

    #[test]
    fn take_survives_origin_prefix_drift_on_base_branch() {
        let mut tab = tab_with(|t| t.preloaded_branch_raw = Some(make_preloaded("raw")));
        assert_eq!(tab.base_branch, "main");
        tab.base_branch = "origin/main".to_string();
        assert_eq!(tab.take_preloaded_branch_raw().as_deref(), Some("raw"));
        let mut tab = tab_with(|t| {
            let mut pre = make_preloaded("raw2");
            pre.base_branch = "origin/main".to_string();
            t.preloaded_branch_raw = Some(pre);
        });
        tab.base_branch = "main".to_string();
        assert_eq!(tab.take_preloaded_branch_raw().as_deref(), Some("raw2"));
    }

    #[test]
    fn take_survives_pr_head_ref_drift_when_parity() {
        let mut tab = tab_with(|t| {
            let mut pre = make_preloaded("raw");
            pre.pr_head_ref = None;
            t.preloaded_branch_raw = Some(pre);
        });
        assert_eq!(
            tab.pr_head_ref.as_deref(),
            Some("refs/er/pr/42/head"),
            "fixture tab has the ref (drift: preload None → tab Some)"
        );
        tab.pr_head_ref = Some("refs/er/pr/42/head".to_string());
        assert_eq!(
            tab.take_preloaded_branch_raw().as_deref(),
            Some("raw"),
            "parity preload survives ref drift"
        );
    }

    #[test]
    fn take_drops_when_ref_drift_and_non_parity() {
        let mut tab = tab_with(|t| {
            let mut pre = make_preloaded("raw");
            pre.parity = false;
            t.preloaded_branch_raw = Some(pre);
        });
        tab.pr_head_ref = Some("refs/er/pr/99/head".to_string());
        assert_eq!(
            tab.take_preloaded_branch_raw(),
            None,
            "non-parity preload is ref-sensitive"
        );
    }

    #[test]
    fn branch_ai_preload_adopted_only_on_bucket_and_hash_match() {
        let mut tab = tab_with(|t| {
            t.repo_root = "/home/user/my-project".to_string();
            t.local_branch_view = Some("feature-x".to_string());
            t.current_branch = "feature-x".to_string();
            t.branch_diff_hash = "hash-1".to_string();
        });
        let bucket = tab.branch_bucket_er_dir().expect("bucket dir");
        tab.preloaded_branch_ai = Some(BranchAiPreload {
            bucket_dir: bucket.clone(),
            diff_hash: "hash-1".to_string(),
            arbiter_overlay: None,
            ai: super::super::AiState::default(),
        });
        let adopted = tab
            .take_preloaded_branch_ai(&bucket, "hash-1", None)
            .expect("adopted");
        assert!(adopted.questions.is_none(), "preload state returned as-is");
        assert!(tab.preloaded_branch_ai.is_none(), "consumed on match");

        tab.preloaded_branch_ai = Some(BranchAiPreload {
            bucket_dir: bucket.clone(),
            diff_hash: "hash-1".to_string(),
            arbiter_overlay: None,
            ai: super::super::AiState::default(),
        });
        assert!(
            tab.take_preloaded_branch_ai("pr-bucket-dir", "hash-1", None)
                .is_none(),
            "other-bucket reload leaves the slot alone"
        );
        assert!(tab.preloaded_branch_ai.is_some(), "cross-bucket keep");
        assert!(
            tab.take_preloaded_branch_ai(&bucket, "hash-1", None)
                .is_some(),
            "later matching consume adopts"
        );
        assert!(tab.preloaded_branch_ai.is_none(), "one-shot");
    }

    #[test]
    fn preload_uses_the_callers_captured_overlay_for_adoption() {
        let dir = tempfile::tempdir().unwrap();
        let bucket = dir.path().to_str().unwrap();
        std::fs::write(dir.path().join("arbiter.json"), b"B").unwrap();
        let mut tab = tab_with(|_| {});
        tab.preloaded_branch_ai = Some(BranchAiPreload {
            bucket_dir: bucket.into(),
            diff_hash: "hash".into(),
            arbiter_overlay: Some(b"B".to_vec()),
            ai: super::super::AiState::default(),
        });
        assert!(tab
            .take_preloaded_branch_ai(bucket, "hash", Some(b"A"))
            .is_none());
        assert!(tab.preloaded_branch_ai.is_none());
    }

    #[test]
    fn take_drops_slot_when_checkout_root_appears() {
        let mut tab = tab_with(|t| t.preloaded_branch_raw = Some(make_preloaded("raw")));
        tab.local_branch_checkout_root = Some("/worktree".to_string());
        assert!(tab.take_preloaded_branch_raw().is_none());
    }

    #[test]
    fn take_drops_slot_when_branch_name_changed() {
        let mut tab = tab_with(|t| t.preloaded_branch_raw = Some(make_preloaded("raw")));
        tab.local_branch_view = Some("other-branch".to_string());
        assert!(tab.take_preloaded_branch_raw().is_none());
    }

    #[test]
    fn take_drops_slot_when_remote_flips() {
        let mut tab = tab_with(|t| t.preloaded_branch_raw = Some(make_preloaded("raw")));
        tab.remote_repo = Some("owner/repo".to_string());
        assert!(tab.take_preloaded_branch_raw().is_none());
    }

    #[test]
    fn take_drops_slot_when_head_ref_moves() {
        let mut tab = tab_with(|t| {
            let mut pre = make_preloaded("raw");
            pre.parity = false;
            t.preloaded_branch_raw = Some(pre);
        });
        tab.pr_head_ref = Some("refs/er/pr/99/head".to_string());
        assert!(tab.take_preloaded_branch_raw().is_none());
    }

    #[test]
    fn dedupe_key_prefers_remote_slug_then_checkout_root() {
        let local = BranchScopeFetchInputs {
            repo_root: "/r".to_string(),
            base_branch: "main".to_string(),
            local_branch_view: Some("f".to_string()),
            pr_head_ref: Some("refs/er/pr/7/head".to_string()),
            pr_number: Some(7),
            checkout_root: Some("/wt".to_string()),
            remote_repo: None,
        };
        assert_eq!(local.dedupe_key(), ("/wt".to_string(), 7));
        let remote = BranchScopeFetchInputs {
            remote_repo: Some("owner/repo".to_string()),
            checkout_root: None,
            ..local
        };
        assert_eq!(remote.dedupe_key(), ("owner/repo".to_string(), 7));
    }

    #[test]
    fn branch_mode_refresh_consumes_preloaded_raw() {
        const CONSTRUCTOR_DIFF: &str = "diff --git a/a.rs b/a.rs\nindex 0000000..1111111 100644\n--- a/a.rs\n+++ b/a.rs\n@@ -1 +1,2 @@\n fn a() {}\n+fn a2() {}\n";
        const PRELOADED_DIFF: &str = "diff --git a/b.rs b/b.rs\nindex 0000000..2222222 100644\n--- a/b.rs\n+++ b/b.rs\n@@ -1 +1,2 @@\n fn b() {}\n+fn b2() {}\n";
        let mut tab = TabState::new_for_test(crate::git::parse_diff(CONSTRUCTOR_DIFF));
        tab.base_branch = "main".to_string();
        tab.pr_number = Some(42);
        tab.local_branch_view = Some("feature-x".to_string());
        tab.pr_head_ref = Some("refs/er/pr/42/head".to_string());
        tab.preloaded_branch_raw = Some(PreloadedBranchRaw {
            raw: PRELOADED_DIFF.to_string(),
            base_branch: "main".to_string(),
            pr_number: Some(42),
            local_branch_view: Some("feature-x".to_string()),
            checkout_root: None,
            remote_repo: None,
            pr_head_ref: Some("refs/er/pr/42/head".to_string()),
            preview_head_oid: None,
            parity: true,
        });
        tab.refresh_diff_mode_switch().unwrap();
        assert!(tab.preloaded_branch_raw.is_none(), "preload consumed");
        assert_eq!(tab.files.len(), 1);
        assert_eq!(tab.files[0].path, "b.rs", "files parsed from preloaded raw");
    }

    #[test]
    fn pr_diff_mode_refresh_does_not_consume_branch_preload() {
        const PR_DIFF: &str = "diff --git a/a.rs b/a.rs\nindex 0000000..1111111 100644\n--- a/a.rs\n+++ b/a.rs\n@@ -1 +1,2 @@\n fn a() {}\n+fn a2() {}\n";
        const PRELOADED_DIFF: &str = "diff --git a/b.rs b/b.rs\nindex 0000000..2222222 100644\n--- a/b.rs\n+++ b/b.rs\n@@ -1 +1,2 @@\n fn b() {}\n+fn b2() {}\n";
        let mut tab = TabState::new_for_test(crate::git::parse_diff(PR_DIFF));
        tab.base_branch = "main".to_string();
        tab.pr_number = Some(42);
        tab.local_branch_view = Some("feature-x".to_string());
        tab.pr_head_ref = Some("refs/er/pr/42/head".to_string());
        tab.mode = super::super::DiffMode::PrDiff;
        tab.preloaded_branch_raw = Some(PreloadedBranchRaw {
            raw: PRELOADED_DIFF.to_string(),
            base_branch: "main".to_string(),
            pr_number: Some(42),
            local_branch_view: Some("feature-x".to_string()),
            checkout_root: None,
            remote_repo: None,
            pr_head_ref: Some("refs/er/pr/42/head".to_string()),
            preview_head_oid: None,
            parity: true,
        });
        let _ = tab.refresh_diff_mode_switch();
        assert!(
            tab.preloaded_branch_raw.is_some(),
            "PrDiff-mode refresh must not burn the branch preload"
        );
    }

    #[test]
    fn explicit_refresh_drops_remote_preload() {
        let mut tab = TabState::new_for_test(vec![]);
        tab.remote_repo = Some("owner/repo".to_string());
        tab.pr_number = Some(7);
        tab.preloaded_branch_raw = Some(PreloadedBranchRaw {
            raw: "diff".to_string(),
            base_branch: "main".to_string(),
            pr_number: Some(7),
            local_branch_view: None,
            checkout_root: None,
            remote_repo: Some("owner/repo".to_string()),
            pr_head_ref: None,
            preview_head_oid: None,
            parity: true,
        });
        let _ = tab.refresh_diff();
        assert!(
            tab.preloaded_branch_raw.is_none(),
            "explicit refresh must drop the preload (fresh fetch required)"
        );
    }

    #[test]
    fn new_remote_with_data_builds_tab_without_network() {
        let _guard = crate::storage::STORAGE_TEST_ENV_LOCK.lock();
        let tmp = tempfile::tempdir().unwrap();
        std::env::set_var("ER_STORAGE_ROOT", tmp.path());
        let pr_ref = crate::github::PrRef {
            owner: "o".to_string(),
            repo: "r".to_string(),
            number: 7,
        };
        const DIFF: &str = "diff --git a/f.rs b/f.rs\nindex 0000000..1111111 100644\n--- a/f.rs\n+++ b/f.rs\n@@ -1 +1,2 @@\n fn f() {}\n+fn f2() {}\n";
        let tab = TabState::new_remote_with_data(
            &pr_ref,
            "main".to_string(),
            "feature".to_string(),
            DIFF.to_string(),
            Vec::new(),
        )
        .unwrap();
        assert_eq!(tab.remote_repo.as_deref(), Some("o/r"));
        assert_eq!(tab.pr_number, Some(7));
        assert_eq!(tab.base_branch, "main");
        assert_eq!(tab.current_branch, "feature");
        assert_eq!(tab.files.len(), 1);
        assert_eq!(tab.files[0].path, "f.rs");
        assert_eq!(
            tab.raw_diff_for_review("branch").unwrap(),
            DIFF,
            "small remote diffs must keep raw_diff so review can prepare artifacts without gh"
        );
        assert!(!tab.needs_initial_refresh, "loaded tab is not a stub");
        std::env::remove_var("ER_STORAGE_ROOT");
    }
}
