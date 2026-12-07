pub use er_github::{
    is_github_pr_url, is_pinned_pr_base, parse_github_pr_url, BranchPrProbe, GitHub, PendingReview,
    PrOverviewData, PrRef, RateBlock, RepoSlug, ReviewerStatus,
};

pub fn on_rate_limit(listener: impl Fn(RateBlock) + Send + Sync + 'static) {
    er_github::default_handle().on_rate_limit(listener);
}
