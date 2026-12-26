#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffMode {
    Branch,
    Unstaged,
    Staged,
    History,
    Conflicts,
    Hidden,
    PrDiff,
    Tour,
}

impl DiffMode {
    pub const fn git_mode(&self) -> &'static str {
        match self {
            Self::Branch => "branch",
            Self::Unstaged => "unstaged",
            Self::Staged => "staged",
            Self::History => "history",
            Self::Conflicts => "conflicts",
            Self::Hidden => "hidden",
            Self::PrDiff => "pr",
            Self::Tour => "tour",
        }
    }

    pub const fn fetch_scope(&self) -> &'static str {
        match self {
            Self::PrDiff | Self::Tour => "branch",
            other => other.git_mode(),
        }
    }
}

pub const fn own_diff(mode: DiffMode) -> bool {
    matches!(
        mode,
        DiffMode::History | DiffMode::Conflicts | DiffMode::Hidden
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReviewBucket {
    Branch,
    Unstaged,
    Staged,
    History,
    Pr,
}

pub const fn review_bucket(
    has_remote_repo: bool,
    mode: DiffMode,
    tour_is_pr: bool,
) -> ReviewBucket {
    if has_remote_repo {
        return ReviewBucket::Pr;
    }
    match mode {
        DiffMode::PrDiff => ReviewBucket::Pr,
        DiffMode::Tour => {
            if tour_is_pr {
                ReviewBucket::Pr
            } else {
                ReviewBucket::Branch
            }
        }
        DiffMode::Unstaged => ReviewBucket::Unstaged,
        DiffMode::Staged => ReviewBucket::Staged,
        DiffMode::History => ReviewBucket::History,
        _ => ReviewBucket::Branch,
    }
}

pub const fn tour_context_is_pr(is_remote: bool, mode: DiffMode, tour_is_pr: bool) -> bool {
    if is_remote {
        return true;
    }
    match mode {
        DiffMode::PrDiff => true,
        DiffMode::Tour => tour_is_pr,
        _ => false,
    }
}

pub fn workspace_key(local_root: Option<&str>, remote: &str) -> String {
    match local_root.filter(|root| !root.is_empty()) {
        Some(root) => root.to_string(),
        None => format!("remote:{remote}"),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedTab {
    pub repo_root: String,
    pub current_branch: String,
    pub base_branch: String,
    pub mode: DiffMode,
    pub tour_is_pr: bool,
    pub remote_repo: Option<String>,
    pub pr_number: Option<u64>,
    pub local_branch_view: Option<String>,
    pub pr_head_ref: Option<String>,
    pub checkout_root: Option<String>,
}

impl ResolvedTab {
    pub fn identity(&self) -> TabIdentity<'_> {
        TabIdentity {
            repo_root: &self.repo_root,
            current_branch: &self.current_branch,
            base_branch: &self.base_branch,
            mode: self.mode,
            tour_is_pr: self.tour_is_pr,
            remote_repo: self.remote_repo.as_deref(),
            pr_number: self.pr_number,
            local_branch_view: self.local_branch_view.as_deref(),
            pr_head_ref: self.pr_head_ref.as_deref(),
            checkout_root: self.checkout_root.as_deref(),
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct TabIdentity<'a> {
    pub repo_root: &'a str,
    pub current_branch: &'a str,
    pub base_branch: &'a str,
    pub mode: DiffMode,
    pub tour_is_pr: bool,
    pub remote_repo: Option<&'a str>,
    pub pr_number: Option<u64>,
    pub local_branch_view: Option<&'a str>,
    pub pr_head_ref: Option<&'a str>,
    pub checkout_root: Option<&'a str>,
}

impl<'a> TabIdentity<'a> {
    pub const fn is_remote(&self) -> bool {
        self.remote_repo.is_some() && self.local_branch_view.is_none()
    }

    pub fn workspace_key(&self) -> String {
        let root = (!self.is_remote()).then_some(self.repo_root);
        workspace_key(root, self.remote_repo.unwrap_or(""))
    }

    pub const fn review_bucket(&self) -> ReviewBucket {
        review_bucket(self.remote_repo.is_some(), self.mode, self.tour_is_pr)
    }

    pub const fn persists_reviewed(&self) -> bool {
        !self.is_remote() || matches!(self.review_bucket(), ReviewBucket::Pr)
    }

    pub const fn tour_context_is_pr(&self) -> bool {
        tour_context_is_pr(self.is_remote(), self.mode, self.tour_is_pr)
    }

    pub const fn review_bucket_name(&self) -> &'static str {
        match self.review_bucket() {
            ReviewBucket::Unstaged => "unstaged",
            ReviewBucket::Staged => "staged",
            ReviewBucket::History => "history",
            ReviewBucket::Branch | ReviewBucket::Pr => "branch",
        }
    }

    pub fn branch_ref(&self) -> &'a str {
        self.local_branch_view.unwrap_or(self.current_branch)
    }

    pub fn storage_branch_scope(&self) -> Option<&'a str> {
        if let Some(view) = self.local_branch_view {
            if self.pr_number.is_some() && crate::slug::is_pr_placeholder_branch(view) {
                return None;
            }
            return Some(view);
        }
        if self.remote_repo.is_some() || self.current_branch.is_empty() {
            None
        } else {
            Some(self.current_branch)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_remote_tab_outside_the_pr_bucket_skips_saving_reviewed() {
        let resolved = |remote: Option<&str>, view: Option<&str>, mode| ResolvedTab {
            repo_root: "/repo".into(),
            current_branch: "main".into(),
            base_branch: "main".into(),
            mode,
            tour_is_pr: false,
            remote_repo: remote.map(str::to_string),
            pr_number: Some(1),
            local_branch_view: view.map(str::to_string),
            pr_head_ref: None,
            checkout_root: None,
        };
        assert!(resolved(None, None, DiffMode::Unstaged)
            .identity()
            .persists_reviewed());
        assert!(resolved(Some("a/b"), None, DiffMode::PrDiff)
            .identity()
            .persists_reviewed());
        assert!(resolved(Some("a/b"), Some("feature"), DiffMode::Staged)
            .identity()
            .persists_reviewed());
    }
}
