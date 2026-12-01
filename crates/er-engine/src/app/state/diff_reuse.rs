use super::{DiffMode, TabState};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DiffRoute {
    PrParity,
    CheckoutAgainstBase,
    Branch,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DiffSourceKey {
    route: DiffRoute,
    pairs_preview_head: bool,
    base_branch: String,
    pr_head_ref: Option<String>,
    pr_number: Option<u64>,
    local_branch_view: Option<String>,
    checkout_root: Option<String>,
    remote_repo: Option<String>,
    current_branch: String,
    last_diff_head_oid: Option<String>,
    diff_hash: String,
}

impl TabState {
    fn diff_source_key(&self, mode: DiffMode) -> Option<DiffSourceKey> {
        if !matches!(mode, DiffMode::Branch | DiffMode::PrDiff | DiffMode::Tour) {
            return None;
        }
        let checkout = self.local_branch_checkout_root.is_some();
        let route = if self.pr_number.is_some()
            && !(checkout && mode == DiffMode::Branch)
            && (self.is_remote() || !self.repo_root.is_empty())
        {
            DiffRoute::PrParity
        } else if checkout && self.local_branch_view.is_some() {
            DiffRoute::CheckoutAgainstBase
        } else {
            DiffRoute::Branch
        };
        let pairs_preview_head = self.pr_number.is_some()
            && (self.is_remote()
                || mode == DiffMode::PrDiff
                || (mode == DiffMode::Tour && self.tour_is_pr)
                || (self.local_branch_view.is_some() && !checkout));
        Some(DiffSourceKey {
            route,
            pairs_preview_head,
            base_branch: self.base_branch.clone(),
            pr_head_ref: self.pr_head_ref.clone(),
            pr_number: self.pr_number,
            local_branch_view: self.local_branch_view.clone(),
            checkout_root: self.local_branch_checkout_root.clone(),
            remote_repo: self.remote_repo.clone(),
            current_branch: self.current_branch.clone(),
            last_diff_head_oid: self.last_diff_head_oid.clone(),
            diff_hash: self.diff_hash.clone(),
        })
    }

    pub(super) fn record_loaded_diff_source(&mut self) {
        self.loaded_diff_source = self.diff_source_key(self.mode);
    }

    pub(crate) fn can_reuse_loaded_diff(&self, from: DiffMode, to: DiffMode) -> bool {
        let tour_and_source = match (from, to) {
            (DiffMode::Tour, other) | (other, DiffMode::Tour) => {
                let source = if self.tour_is_pr {
                    DiffMode::PrDiff
                } else {
                    DiffMode::Branch
                };
                other == source || (self.is_remote() && other == DiffMode::Branch)
            }
            _ => false,
        };
        if !tour_and_source || self.preloaded_branch_raw.is_some() || self.raw_diff.is_none() {
            return false;
        }
        let Some(loaded) = self.loaded_diff_source.as_ref() else {
            return false;
        };
        self.diff_source_key(to).as_ref() == Some(loaded)
    }
}
