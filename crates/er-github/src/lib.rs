pub mod actions;
mod burst;
mod cache;
mod checkout;
mod checks;
pub mod classify;
mod cli;
mod comments;
mod commits;
mod diff;
pub mod diff_fetch;
pub mod diff_load;
mod error;
mod fake;
mod feedback;
mod gate;
pub mod gh_stack;
pub mod history;
mod ledger;
mod lookup;
mod overview;
pub mod pending_review;
pub mod ports;
#[cfg(test)]
mod post_tests;
pub mod preview_read;
#[cfg(test)]
mod query_cost;
#[cfg(test)]
mod query_tests;
mod repo;
pub mod review;
pub mod review_md;
mod runner;
mod slug;
pub mod storage_slug;
#[cfg(test)]
mod test_support;
#[cfg(test)]
mod tests;
mod threads;
pub mod types;

pub use actions::{
    cached_base_has_merge_queue, cached_remote_branch_exists, cached_repo_merge_settings,
    cached_viewer_can_bypass, gh_pr_in_merge_queue, MergeMethod, PrAction, RepoMergeSettings,
};
pub use burst::{BURST_CALLS, BURST_REFILL_SECS};
pub use checkout::*;
pub use checks::{
    gh_failed_checks, parse_check_rollups, parse_failed_check_runs, CheckRollup, FailedCheck,
};
pub use classify::{classify, is_unknown_command, split_pages, GhHeaders, GhOutput};
pub use cli::{Caches, CliGitHub};
pub use comments::*;
pub use commits::*;
pub use diff::*;
pub use error::{GhError, RateKind};
pub use fake::FakeGitHub;
pub use feedback::{
    CommentVoters, FeedbackComment, FeedbackPr, FeedbackReview, FeedbackThread, PrFeedback, Vote,
    Voter, MAX_FEEDBACK_THREAD_PAGES,
};
pub use gate::{Clock, RateBlock, UNKNOWN_RESET_SECS};
pub use ledger::{
    Bucket, CallRecord, Outcome, RateHeaders, RateSample, ShapeTally, Tally, UsageReport,
};
pub use lookup::*;
pub use overview::*;
pub use pending_review::{
    gh_pending_review, gh_pending_review_add_comment, gh_pending_review_remove_comment,
    gh_pending_review_submit, review_body_required, PendingReview, PendingReviewComment,
    ReviewRequest,
};
pub use ports::Ports;
pub use repo::*;
pub use review::{
    gh_pr_head_oid_remote, gh_pr_submit_review, gh_pr_submit_review_remote, review_batch_entry,
    ReviewBatchEntry,
};
pub use runner::{GhCall, GhRunner, ProcessRunner};
pub use slug::RepoSlug;
pub use types::{parse_github_updated_at, PrFileChange, QueuePr, ThreadAddressingSummary};

pub mod testing {
    pub use crate::runner::testing::ScriptedRunner;
}

use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

pub trait GitHub: Send + Sync {
    fn run_pr_action(
        &self,
        owner: &str,
        repo: &str,
        number: u64,
        action: &PrAction,
    ) -> Result<(), GhError>;
    fn delete_remote_branch(
        &self,
        owner: &str,
        repo: &str,
        branch: &str,
        expected_tip: &str,
    ) -> Result<(), GhError>;
    fn pr_state(&self, owner: &str, repo: &str, number: u64) -> Result<String, GhError>;
    fn base_has_merge_queue(&self, owner: &str, repo: &str, base: &str) -> Result<bool, GhError>;
    fn pr_in_merge_queue(&self, owner: &str, repo: &str, number: u64) -> Result<bool, GhError>;
    fn viewer_can_bypass(
        &self,
        owner: &str,
        repo: &str,
        base: &str,
        number: u64,
    ) -> Result<bool, GhError>;
    fn restore_remote_branch(
        &self,
        owner: &str,
        repo: &str,
        branch: &str,
        sha: &str,
    ) -> Result<(), GhError>;
    fn remote_branch_exists(&self, owner: &str, repo: &str, branch: &str) -> Result<bool, GhError>;
    fn repo_merge_settings(&self, owner: &str, repo: &str) -> Result<RepoMergeSettings, GhError>;
    fn cached_base_has_merge_queue(&self, owner: &str, repo: &str, base: &str) -> Option<bool>;
    fn cached_viewer_can_bypass(
        &self,
        owner: &str,
        repo: &str,
        base: &str,
        number: u64,
    ) -> Option<bool>;
    fn cached_remote_branch_exists(
        &self,
        owner: &str,
        repo: &str,
        branch: &str,
        deleting_itself: bool,
    ) -> Option<bool>;
    fn cached_repo_merge_settings(&self, owner: &str, repo: &str) -> Option<RepoMergeSettings>;

    fn pending_review(&self, owner: &str, repo: &str, pr: u64) -> Result<PendingReview, GhError>;
    fn pending_review_add_comment(
        &self,
        owner: &str,
        repo: &str,
        pr: u64,
        entry: &ReviewBatchEntry,
    ) -> Result<(), GhError>;
    fn pending_review_remove_comment(&self, comment_node_id: &str) -> Result<(), GhError>;
    fn pending_review_submit(
        &self,
        owner: &str,
        repo: &str,
        pr: u64,
        expected_head: &str,
        event: &str,
        body: &str,
    ) -> Result<usize, GhError>;
    #[expect(
        clippy::too_many_arguments,
        reason = "the review inputs travel together and match the wrapper's signature"
    )]
    fn submit_review(
        &self,
        owner: &str,
        repo: &str,
        pr: u64,
        commit_id: &str,
        comments: &[ReviewBatchEntry],
        repo_root: &str,
        event: &str,
        body: &str,
    ) -> Result<(), GhError>;
    #[expect(
        clippy::too_many_arguments,
        reason = "the review inputs travel together and match the wrapper's signature"
    )]
    fn submit_review_remote(
        &self,
        owner: &str,
        repo: &str,
        pr: u64,
        commit_id: &str,
        comments: &[ReviewBatchEntry],
        event: &str,
        body: &str,
    ) -> Result<(), GhError>;
    fn pr_head_oid_remote(&self, owner: &str, repo: &str, pr: u64) -> Result<String, GhError>;

    fn get_repo_info(
        &self,
        git: &dyn er_git::Git,
        repo_root: &str,
    ) -> Result<(String, String), GhError>;

    fn pr_repository(
        &self,
        git: &dyn er_git::Git,
        repo_root: &str,
        number: u64,
    ) -> Result<PrRepository, GhError>;

    fn local_checkout_for_repo(
        &self,
        git: &dyn er_git::Git,
        repo_root: &str,
        remote_repo: &str,
    ) -> Option<String> {
        if repo_root.is_empty() || remote_repo.is_empty() {
            return None;
        }
        let (owner, repo) = self.get_repo_info(git, repo_root).ok()?;
        crate::repo::owner_repo_matches_slug(&owner, &repo, remote_repo)
            .then(|| repo_root.to_string())
    }

    fn pr_comments(
        &self,
        owner: &str,
        repo: &str,
        pr: u64,
        repo_root: &str,
    ) -> Result<Vec<GitHubComment>, GhError>;
    fn pr_comments_remote(
        &self,
        owner: &str,
        repo: &str,
        pr: u64,
    ) -> Result<Vec<GitHubComment>, GhError>;
    fn review_threads(
        &self,
        owner: &str,
        repo: &str,
        pr: u64,
        repo_root: &str,
    ) -> Result<HashMap<u64, ReviewThreadState>, GhError>;
    fn review_threads_remote(
        &self,
        owner: &str,
        repo: &str,
        pr: u64,
    ) -> Result<HashMap<u64, ReviewThreadState>, GhError>;
    fn pr_head_oid(
        &self,
        owner: &str,
        repo: &str,
        pr: u64,
        repo_root: Option<&str>,
    ) -> Result<String, GhError>;
    fn post_line_comment(
        &self,
        owner: &str,
        repo: &str,
        pr: u64,
        comment: NewLineComment<'_>,
        commit_id: &str,
        repo_root: Option<&str>,
    ) -> Result<CreatedComment, GhError>;
    fn post_reply(
        &self,
        owner: &str,
        repo: &str,
        pr: u64,
        in_reply_to: u64,
        body: &str,
        repo_root: Option<&str>,
    ) -> Result<CreatedComment, GhError>;
    fn post_general(
        &self,
        owner: &str,
        repo: &str,
        pr: u64,
        body: &str,
        repo_root: Option<&str>,
    ) -> Result<CreatedComment, GhError>;
    fn issue_comments(
        &self,
        owner: &str,
        repo: &str,
        pr: u64,
        repo_root: Option<&str>,
    ) -> Result<Vec<IssueComment>, GhError>;
    fn update_issue_comment(
        &self,
        owner: &str,
        repo: &str,
        comment_id: u64,
        body: &str,
    ) -> Result<(), GhError>;
    fn delete_issue_comment(&self, owner: &str, repo: &str, comment_id: u64)
        -> Result<(), GhError>;
    fn viewer_login(&self, repo_root: Option<&str>) -> Result<String, GhError>;
    fn push_comment(
        &self,
        owner: &str,
        repo: &str,
        pr: u64,
        comment: NewLineComment<'_>,
        repo_root: &str,
    ) -> Result<u64, GhError>;
    fn push_comment_remote(
        &self,
        owner: &str,
        repo: &str,
        pr: u64,
        comment: NewLineComment<'_>,
    ) -> Result<u64, GhError>;
    fn reply_comment(
        &self,
        owner: &str,
        repo: &str,
        pr: u64,
        in_reply_to: u64,
        body: &str,
        repo_root: &str,
    ) -> Result<u64, GhError>;
    fn reply_comment_remote(
        &self,
        owner: &str,
        repo: &str,
        pr: u64,
        in_reply_to: u64,
        body: &str,
    ) -> Result<u64, GhError>;
    fn update_review_comment(
        &self,
        owner: &str,
        repo: &str,
        comment_id: u64,
        body: &str,
        repo_root: &str,
    ) -> Result<(), GhError>;
    fn delete_comment(
        &self,
        owner: &str,
        repo: &str,
        comment_id: u64,
        repo_root: &str,
    ) -> Result<(), GhError>;
    fn set_review_thread_resolved(
        &self,
        owner: &str,
        repo: &str,
        pr: u64,
        comment_id: u64,
        resolved: bool,
    ) -> Result<(), GhError>;
    fn edit_body(&self, owner: &str, repo: &str, number: u64, body: &str) -> Result<(), GhError>;
    fn fetch_pr_comment_bundle(
        &self,
        owner: &str,
        repo: &str,
        pr: u64,
        repo_root: Option<&str>,
    ) -> Result<PrCommentBundle, GhError>;
    fn pr_comment_bundle_cached(
        &self,
        owner: &str,
        repo: &str,
        pr: u64,
        repo_root: Option<&str>,
    ) -> Result<Arc<PrCommentBundle>, GhError>;
    fn invalidate_comments(&self);

    fn overview(
        &self,
        repo_root: &str,
        pr_number: Option<u64>,
    ) -> Result<Option<PrOverviewData>, GhError>;
    fn overview_no_checks(
        &self,
        repo_root: &str,
        pr_number: Option<u64>,
    ) -> Result<Option<PrOverviewData>, GhError>;
    fn overview_remote(
        &self,
        owner: &str,
        repo: &str,
        number: u64,
    ) -> Result<Option<PrOverviewData>, GhError>;

    fn api_get_bounded(&self, path: &str, max_bytes: usize) -> Result<Vec<u8>, GhError>;

    fn fetch_pr_base_ref(
        &self,
        git: &dyn er_git::Git,
        repo_root: &str,
        pr_number: u64,
        base_branch: &str,
    ) -> Result<String, GhError>;
    fn pr_head_branch_name(&self, number: u64, root: &str) -> Result<String, GhError>;

    fn pr_size_check_remote(&self, owner: &str, repo: &str, number: u64) -> Result<(), GhError>;
    fn pr_file_changes_remote(
        &self,
        owner: &str,
        repo: &str,
        number: u64,
    ) -> Result<Vec<PrFileChange>, GhError>;
    fn pr_diff_remote(
        &self,
        git: &dyn er_git::Git,
        owner: &str,
        repo: &str,
        number: u64,
    ) -> Result<String, GhError>;
    fn pr_diff(
        &self,
        git: &dyn er_git::Git,
        pr_number: u64,
        repo_root: &str,
    ) -> Result<String, GhError>;
    fn commit_shas_remote(
        &self,
        owner: &str,
        repo: &str,
        number: u64,
    ) -> Result<(String, String), GhError>;
    fn file_at_ref(
        &self,
        repo_slug: &str,
        path: &str,
        git_ref: &str,
        max_bytes: usize,
    ) -> Result<Vec<u8>, GhError>;
    fn files_at_ref(
        &self,
        repo_slug: &str,
        git_ref: &str,
        paths: &[String],
        max_bytes_each: usize,
    ) -> Result<Vec<(String, String)>, GhError>;
    fn pr_commits(
        &self,
        repo_root: &str,
        number: u64,
        limit: usize,
    ) -> Result<Vec<er_core::commit::CommitInfo>, GhError>;
    fn pr_base_branch_and_commits(
        &self,
        repo_root: &str,
        number: u64,
        limit: usize,
    ) -> Result<(String, Vec<er_core::commit::CommitInfo>), GhError>;
    fn commits_remote(
        &self,
        owner: &str,
        repo: &str,
        number: u64,
        limit: usize,
    ) -> Result<Vec<er_core::commit::CommitInfo>, GhError>;

    fn ensure_installed(&self) -> Result<(), GhError>;
    fn list_participating_notifications(&self) -> Result<Vec<GhNotification>, GhError>;
    fn pr_base_branch(&self, pr_number: u64, repo_root: &str) -> Result<String, GhError>;
    fn pr_branch_names(&self, pr_number: u64, repo_root: &str)
        -> Result<(String, String), GhError>;
    fn probe_pr_for_current_branch(&self, repo_root: &str) -> Result<BranchPrProbe, GhError>;
    fn pr_for_current_branch(&self, repo_root: &str) -> Result<Option<(u64, String)>, GhError>;
    fn lookup_pr_for_current_branch(
        &self,
        git: &dyn er_git::Git,
        repo_root: &str,
    ) -> Result<PrLookup, GhError>;
    fn lookup_pr_for_branch(
        &self,
        git: &dyn er_git::Git,
        repo_root: &str,
        branch: &str,
    ) -> Result<PrLookup, GhError>;
    fn open_pr_number_for_head(
        &self,
        owner: &str,
        repo: &str,
        head: &str,
    ) -> Result<Option<u64>, GhError>;
    fn pr_title(&self, owner: &str, repo: &str, number: u64) -> Result<Option<String>, GhError>;
    fn get_pr_info(
        &self,
        git: &dyn er_git::Git,
        repo_root: &str,
    ) -> Result<(String, String, u64), GhError>;
    fn current_login(&self) -> Result<Option<String>, GhError>;
    fn stack_view_json(&self, repo_root: &str) -> Result<String, GhError>;
    fn open_pr_refs_json(&self, repo_slug: &str) -> Result<String, GhError>;

    fn pr_summary(&self, owner: &str, repo: &str, number: u64) -> Result<PrSummary, GhError>;
    fn pr_list_summaries(
        &self,
        owner: &str,
        repo: &str,
        state: PrListState,
        limit: usize,
    ) -> Result<Vec<PrSummary>, GhError>;
    fn pr_check_rollups(
        &self,
        owner: &str,
        repo: &str,
        numbers: &[u64],
    ) -> Result<Vec<crate::CheckRollup>, GhError>;
    fn repo_name_with_owner(&self, dir: &str) -> Result<String, GhError>;
    fn auth_token(&self, hostname: &str) -> Result<String, GhError>;
    fn open_pr_in_browser(&self, dir: &str, number: u64, repo_slug: Option<&str>) -> bool;
    fn pr_metadata_remote(
        &self,
        owner: &str,
        repo: &str,
        number: u64,
    ) -> Result<(String, String), GhError>;
    fn pr_status_remote(
        &self,
        owner: &str,
        repo: &str,
        number: u64,
    ) -> Result<PrStatusBundle, GhError>;
    fn pr_checks_remote(
        &self,
        owner: &str,
        repo: &str,
        number: u64,
    ) -> Result<Vec<CheckRun>, GhError>;
    fn pr_checks_state_remote(
        &self,
        owner: &str,
        repo: &str,
        number: u64,
    ) -> Result<&'static str, GhError>;
    fn pr_thread_addressing_remote(
        &self,
        owner: &str,
        repo: &str,
        pr: u64,
    ) -> Result<ThreadAddressingSummary, GhError>;
    fn pr_list_queue(
        &self,
        owner: &str,
        repo: &str,
        state: &str,
        limit: usize,
    ) -> Result<Vec<QueuePr>, GhError>;
    fn failed_checks_remote(
        &self,
        owner: &str,
        repo: &str,
        head_oid: &str,
    ) -> Result<Vec<FailedCheck>, GhError>;
    fn cached_pr_template(&self, owner: &str, repo: &str, git_ref: &str) -> Option<String>;
    fn pr_list(&self, owner: &str, repo: &str, limit: usize) -> Result<Vec<FeedbackPr>, GhError>;
    fn pr_feedback(&self, owner: &str, repo: &str, number: u64) -> Result<PrFeedback, GhError>;
    fn reactors(&self, node_ids: &[String]) -> Result<Vec<CommentVoters>, GhError>;
    fn background(&self) -> Arc<dyn GitHub>;
}

pub(crate) fn with_prefix(prefix: &str, error: GhError) -> anyhow::Error {
    anyhow::anyhow!("{prefix}: {error}")
}

pub fn with_gh_sentence(prefix: impl std::fmt::Display, error: GhError) -> anyhow::Error {
    match error {
        GhError::Local { .. }
        | GhError::NotInstalled
        | GhError::Timeout
        | GhError::Tool { status: -1, .. } => anyhow::Error::from(error),
        error => anyhow::anyhow!("{prefix}: {error}"),
    }
}

static DEFAULT_HANDLE: OnceLock<Arc<CliGitHub>> = OnceLock::new();

#[cfg(test)]
thread_local! {
    static TEST_HANDLE: std::cell::RefCell<Option<Arc<CliGitHub>>> =
        const { std::cell::RefCell::new(None) };
}

pub fn default_handle() -> Arc<CliGitHub> {
    #[cfg(test)]
    if let Some(handle) = TEST_HANDLE.with(|slot| slot.borrow().clone()) {
        return handle;
    }
    DEFAULT_HANDLE
        .get_or_init(|| Arc::new(CliGitHub::new(Arc::new(ProcessRunner))))
        .clone()
}

#[cfg(test)]
pub(crate) fn with_test_handle<T>(handle: Arc<CliGitHub>, f: impl FnOnce() -> T) -> T {
    let previous = TEST_HANDLE.with(|slot| slot.replace(Some(handle)));
    let result = f();
    TEST_HANDLE.with(|slot| slot.replace(previous));
    result
}
