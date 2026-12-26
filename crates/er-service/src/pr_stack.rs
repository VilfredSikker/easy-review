use er_core::tab_identity::ResolvedTab;
use er_github::gh_stack::{StackInfo, StackSource};
use er_github::PrOverviewData;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StackRead {
    pub source: StackSource,
    pub branch: String,
    pub info: StackInfo,
}

pub(crate) fn still_reads(
    tab: &ResolvedTab,
    overview: Option<&PrOverviewData>,
    read: &StackRead,
) -> bool {
    stack_source(tab, overview).as_ref() == Some(&read.source) && read.branch == viewed_branch(tab)
}

pub(crate) fn viewed_branch(tab: &ResolvedTab) -> String {
    tab.local_branch_view
        .clone()
        .unwrap_or_else(|| tab.current_branch.clone())
}

pub(crate) fn stack_source(
    tab: &ResolvedTab,
    overview: Option<&PrOverviewData>,
) -> Option<StackSource> {
    if !tab.identity().is_remote() {
        let checkout = match tab.local_branch_view {
            Some(_) => tab.checkout_root.as_deref(),
            None => Some(tab.repo_root.as_str()),
        };
        if let Some(root) = checkout {
            return Some(StackSource::Checkout(root.to_string()));
        }
    }
    tab.pr_number?;
    let repo = tab.remote_repo.clone().filter(|r| !r.is_empty())?;
    let head = overview
        .map(|pr| pr.head_branch.clone())
        .filter(|head| !head.is_empty())
        .or_else(|| {
            tab.local_branch_view
                .clone()
                .filter(|b| !er_core::slug::is_pr_placeholder_branch(b))
        })?;
    Some(StackSource::PrChain { repo, head })
}

#[cfg(test)]
mod tests {
    use er_core::tab_identity::{DiffMode, ResolvedTab};
    use er_github::gh_stack::{StackInfo, StackSource};

    use super::{still_reads, StackRead};

    #[test]
    fn a_stack_read_on_one_branch_does_not_describe_another() {
        let tab = ResolvedTab {
            repo_root: "/repo".into(),
            current_branch: "feature".into(),
            base_branch: "main".into(),
            mode: DiffMode::Branch,
            tour_is_pr: false,
            remote_repo: None,
            pr_number: None,
            local_branch_view: None,
            pr_head_ref: None,
            checkout_root: None,
        };
        let read = StackRead {
            source: StackSource::Checkout("/repo".into()),
            branch: "feature".into(),
            info: StackInfo::Unavailable(String::new()),
        };
        assert!(still_reads(&tab, None, &read));
        let moved = ResolvedTab {
            current_branch: "other".into(),
            ..tab
        };
        assert!(!still_reads(&moved, None, &read));
    }
}
