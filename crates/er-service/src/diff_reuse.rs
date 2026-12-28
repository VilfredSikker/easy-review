// ADR 0050
use std::sync::Arc;

use er_core::tab_identity::{DiffMode, ResolvedTab};
use er_git::Git;

use crate::content::{DiffOids, DiffSection, TabContent};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DiffFetch {
    scope: &'static str,
    pr_parity: bool,
    raw_is_branch_diff: bool,
    repo_root: String,
    current_branch: String,
    base_branch: String,
    remote_repo: Option<String>,
    pr_number: Option<u64>,
    local_branch_view: Option<String>,
    pr_head_ref: Option<String>,
    checkout_root: Option<String>,
}

pub(crate) struct KeptDiff {
    pub fetch: DiffFetch,
    pub diff: Arc<DiffSection>,
}

fn is_remote_pr(tab: &ResolvedTab) -> bool {
    tab.pr_number.is_some()
        && tab
            .remote_repo
            .as_deref()
            .is_some_and(|slug| slug.split('/').count() == 2)
}

pub(crate) fn diff_scope(tab: &ResolvedTab) -> &'static str {
    let branch_view = tab.local_branch_view.is_some();
    if branch_view && tab.checkout_root.is_some() {
        tab.mode.git_mode()
    } else if branch_view || is_remote_pr(tab) {
        "branch"
    } else {
        tab.mode.fetch_scope()
    }
}

pub(crate) fn raw_is_branch_diff(tab: &ResolvedTab) -> bool {
    is_remote_pr(tab)
        || tab.mode == DiffMode::Branch
        || (tab.mode == DiffMode::Tour && !tab.tour_is_pr)
}

impl DiffFetch {
    pub(crate) fn of(tab: &ResolvedTab) -> Self {
        let skips_parity = tab.checkout_root.is_some()
            && matches!(
                tab.mode,
                DiffMode::Branch | DiffMode::Unstaged | DiffMode::Staged
            );
        Self {
            scope: diff_scope(tab),
            pr_parity: tab.pr_number.is_some() && !skips_parity,
            raw_is_branch_diff: raw_is_branch_diff(tab),
            repo_root: tab.repo_root.clone(),
            current_branch: tab.current_branch.clone(),
            base_branch: tab.base_branch.clone(),
            remote_repo: tab.remote_repo.clone(),
            pr_number: tab.pr_number,
            local_branch_view: tab.local_branch_view.clone(),
            pr_head_ref: tab.pr_head_ref.clone(),
            checkout_root: tab.checkout_root.clone(),
        }
    }
}

pub(crate) fn oids(git: &dyn Git, tab: &ResolvedTab) -> DiffOids {
    let shared = matches!(
        tab.mode,
        DiffMode::Branch | DiffMode::PrDiff | DiffMode::Tour
    );
    if !shared || tab.identity().is_remote() {
        return DiffOids::default();
    }
    let at = |rev: &str| git.rev_parse_verify(&tab.repo_root, rev).ok().flatten();
    let head = (tab.local_branch_view.as_deref())
        .or(tab.pr_head_ref.as_deref())
        .unwrap_or("HEAD");
    DiffOids {
        head: at(head),
        base: at(&tab.base_branch),
    }
}

fn tour_and_source(from: DiffMode, to: DiffMode) -> bool {
    matches!(
        (from, to),
        (DiffMode::Tour, DiffMode::Branch | DiffMode::PrDiff)
            | (DiffMode::Branch | DiffMode::PrDiff, DiffMode::Tour)
    )
}

pub(crate) fn offered(content: &TabContent, to: DiffMode) -> Option<KeptDiff> {
    let shareable = tour_and_source(content.tab.mode, to) && content.diff.context.is_empty();
    shareable.then(|| KeptDiff {
        fetch: DiffFetch::of(&content.tab),
        diff: Arc::clone(&content.diff),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tab(mode: DiffMode) -> ResolvedTab {
        ResolvedTab {
            repo_root: "/repo".to_string(),
            current_branch: "feature".to_string(),
            base_branch: "main".to_string(),
            mode,
            tour_is_pr: false,
            remote_repo: None,
            pr_number: None,
            local_branch_view: None,
            pr_head_ref: None,
            checkout_root: None,
        }
    }

    fn pr_tab(mode: DiffMode, tour_is_pr: bool) -> ResolvedTab {
        ResolvedTab {
            pr_number: Some(7),
            pr_head_ref: Some("pr/7".to_string()),
            tour_is_pr,
            ..tab(mode)
        }
    }

    fn same(a: &ResolvedTab, b: &ResolvedTab) -> bool {
        DiffFetch::of(a) == DiffFetch::of(b)
    }

    #[test]
    fn a_branch_tour_fetches_the_branch_diff() {
        assert!(same(&tab(DiffMode::Branch), &tab(DiffMode::Tour)));
        assert!(!same(&tab(DiffMode::Unstaged), &tab(DiffMode::Tour)));
    }

    #[test]
    fn a_pr_tour_fetches_the_pr_diff_and_not_the_branch() {
        assert!(same(
            &pr_tab(DiffMode::PrDiff, true),
            &pr_tab(DiffMode::Tour, true)
        ));
        assert!(!same(
            &pr_tab(DiffMode::PrDiff, false),
            &pr_tab(DiffMode::Tour, false)
        ));
    }

    #[test]
    fn a_checked_out_prs_branch_view_is_not_its_tour() {
        let checked_out = |mode| ResolvedTab {
            checkout_root: Some("/repo".to_string()),
            ..pr_tab(mode, true)
        };
        assert!(!same(
            &checked_out(DiffMode::Branch),
            &checked_out(DiffMode::Tour)
        ));
    }

    #[test]
    fn a_moved_input_fetches_again() {
        let moved = ResolvedTab {
            base_branch: "develop".to_string(),
            ..tab(DiffMode::Tour)
        };
        assert!(!same(&tab(DiffMode::Branch), &moved));
        let checked_out = ResolvedTab {
            checkout_root: Some("/elsewhere".to_string()),
            ..tab(DiffMode::Tour)
        };
        assert!(!same(&tab(DiffMode::Branch), &checked_out));
    }
}
