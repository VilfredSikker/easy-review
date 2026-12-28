pub use er_github::{
    is_github_pr_url, is_pinned_pr_base, parse_github_pr_url, BranchPrProbe, GitHub, PendingReview,
    PrOverviewData, PrRef, RateBlock, RateKind, RepoSlug, ReviewerStatus,
};

pub fn on_rate_limit(listener: impl Fn(RateBlock) + Send + Sync + 'static) {
    er_github::default_handle().on_rate_limit(listener);
}

pub fn set_call_log(on: bool) {
    er_github::default_handle().set_call_log(on);
}

pub fn usage_minute() -> Option<String> {
    er_github::default_handle().usage_minute()
}

pub fn graphql_left() -> Option<(u64, u64)> {
    er_github::default_handle()
        .graphql_left()
        .map(|bucket| (bucket.remaining, bucket.limit))
}

pub fn usage_top(n: usize) -> String {
    er_github::default_handle().usage_top(n)
}

pub fn usage_report_json() -> String {
    serde_json::to_string_pretty(&er_github::default_handle().usage_report())
        .unwrap_or_else(|error| format!("{{\"error\":\"{error}\"}}"))
}
