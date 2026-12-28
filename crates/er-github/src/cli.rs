use std::sync::Arc;
use std::time::Duration;

use crate::actions::{PrAction, RepoMergeSettings};
use crate::burst::{BurstGuard, Refusal, BURST_CALLS, BURST_REFILL_SECS};
use crate::cache::TtlCache;
use crate::classify::{classify, classify_at, GhOutput};
use crate::error::{GhError, RateKind};
use crate::gate::{Caller, Clock, RateBlock, RateGate};
use crate::ledger::{Ledger, RateSample, UsageReport};
use crate::pending_review::PendingReview;
use crate::review::ReviewBatchEntry;
use crate::runner::{GhCall, GhRunner};
use crate::types::ThreadAddressingSummary;
use crate::GitHub;
use crate::{
    BranchPrProbe, CheckRun, CommentVoters, CreatedComment, FeedbackPr, GhNotification,
    GitHubComment, IssueComment, NewLineComment, PrCommentBundle, PrFeedback, PrListState,
    PrLookup, PrOverviewData, PrRepository, PrStatusBundle, PrSummary, ReviewThreadState,
};
use std::collections::HashMap;

pub struct Caches {
    pub repo_info: TtlCache<String, Arc<(String, String)>>,
    pub pr_repository: TtlCache<(String, u64), PrRepository>,
    pub pr_comments: TtlCache<(String, String, u64), Arc<crate::comments::PrCommentBundle>>,
    pub merge_queue: TtlCache<String, bool>,
    pub bypass: TtlCache<String, bool>,
    pub branch_exists: TtlCache<String, bool>,
    pub repo_settings: TtlCache<String, crate::actions::RepoMergeSettings>,
    pub pr_template: TtlCache<String, Option<String>>,
}

impl Caches {
    pub fn new() -> Self {
        Self {
            repo_info: TtlCache::new(Duration::from_secs(60), Some(64)),
            pr_repository: TtlCache::new(Duration::from_secs(60), Some(64)),
            pr_comments: TtlCache::new(Duration::from_secs(60), Some(32)),
            merge_queue: TtlCache::new(Duration::from_mins(15), None),
            bypass: TtlCache::new(Duration::from_mins(15), None),
            branch_exists: TtlCache::new(Duration::from_mins(5), None),
            repo_settings: TtlCache::new(Duration::from_mins(15), None),
            pr_template: TtlCache::new(Duration::from_mins(15), None),
        }
    }
}

impl Default for Caches {
    fn default() -> Self {
        Self::new()
    }
}

pub struct CliGitHub {
    runner: Arc<dyn GhRunner>,
    caches: Arc<Caches>,
    gate: Arc<RateGate>,
    burst: Arc<BurstGuard>,
    ledger: Arc<Ledger>,
    clock: Arc<Clock>,
    caller: Caller,
}

impl CliGitHub {
    pub fn new(runner: Arc<dyn GhRunner>) -> Self {
        Self::with_clock(runner, Arc::new(er_core::clock::now_epoch_secs))
    }

    pub fn with_clock(runner: Arc<dyn GhRunner>, clock: Arc<Clock>) -> Self {
        Self {
            runner,
            caches: Arc::new(Caches::new()),
            gate: Arc::new(RateGate::new(Arc::clone(&clock))),
            burst: Arc::new(BurstGuard::default()),
            ledger: Arc::new(Ledger::default()),
            clock,
            caller: Caller::User,
        }
    }

    #[must_use]
    pub fn background_view(&self) -> Self {
        Self {
            runner: Arc::clone(&self.runner),
            caches: Arc::clone(&self.caches),
            gate: Arc::clone(&self.gate),
            burst: Arc::clone(&self.burst),
            ledger: Arc::clone(&self.ledger),
            clock: Arc::clone(&self.clock),
            caller: Caller::Background,
        }
    }

    pub fn rate_limited(&self) -> Option<RateBlock> {
        self.gate.blocked()
    }

    pub fn on_rate_limit(&self, listener: impl Fn(RateBlock) + Send + Sync + 'static) {
        self.gate.listen(Arc::new(listener));
    }

    pub fn set_call_log(&self, on: bool) {
        self.ledger.set_call_log(on);
    }

    pub fn usage_report(&self) -> UsageReport {
        self.ledger.report((self.clock)())
    }

    pub fn usage_top(&self, n: usize) -> String {
        self.ledger.top((self.clock)(), n)
    }

    pub fn graphql_left(&self) -> Option<crate::Bucket> {
        self.ledger.graphql_left((self.clock)())
    }

    pub fn usage_minute(&self) -> Option<String> {
        let now = (self.clock)();
        if !self.ledger.minute_due(now) {
            return None;
        }
        let sample = if self.gate.blocked().is_none() && self.ledger.spawned_since_sample() {
            self.sample_rate_limit(now)
        } else {
            None
        };
        self.ledger.close_minute(now, sample)
    }

    fn sample_rate_limit(&self, now: u64) -> Option<RateSample> {
        let args = ["api".to_string(), "rate_limit".to_string()];
        let call = GhCall {
            args: &args,
            dir: None,
            timeout: er_git::proc::GH_TIMEOUT,
            max_stdout: None,
            env: &[],
        };
        let output = classify(self.runner.run(&call), false, false).ok()?;
        RateSample::parse(now, &output.body)
    }

    pub(crate) fn cache(&self) -> &Caches {
        &self.caches
    }

    pub(crate) fn run_gh(
        &self,
        args: &[String],
        dir: Option<&str>,
        max_stdout: Option<usize>,
    ) -> Result<GhOutput, GhError> {
        self.run_gh_with_env(args, dir, max_stdout, &[])
    }

    pub(crate) fn run_gh_with_env(
        &self,
        args: &[String],
        dir: Option<&str>,
        max_stdout: Option<usize>,
        env: &[(&str, &str)],
    ) -> Result<GhOutput, GhError> {
        self.run_gh_call(args, dir, max_stdout, env, er_git::proc::GH_TIMEOUT)
    }

    pub(crate) fn run_gh_timed(
        &self,
        args: &[String],
        dir: Option<&str>,
        max_stdout: Option<usize>,
        timeout: std::time::Duration,
    ) -> Result<GhOutput, GhError> {
        self.run_gh_call(args, dir, max_stdout, &[], timeout)
    }

    fn run_gh_call(
        &self,
        args: &[String],
        dir: Option<&str>,
        max_stdout: Option<usize>,
        env: &[(&str, &str)],
        timeout: std::time::Duration,
    ) -> Result<GhOutput, GhError> {
        let admitted = self
            .gate
            .admit(self.caller)
            .and_then(|()| self.admit_burst(args));
        if let Err(held) = admitted {
            let line = self
                .ledger
                .record_held((self.clock)(), args, self.caller, &held);
            log_call(line);
            return Err(held);
        }
        let started = std::time::Instant::now();
        let include = args.first().is_some_and(|arg| arg == "api");
        let paginated = args.iter().any(|arg| arg == "--paginate");
        let mut final_args = args.to_vec();
        if include {
            final_args.insert(1, "--include".to_string());
        }
        let call = GhCall {
            args: &final_args,
            dir,
            timeout,
            max_stdout,
            env,
        };
        let output = classify_at(self.runner.run(&call), include, paginated, (self.clock)());
        let output = self.resolve_reset(output);
        let elapsed = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
        let line = self
            .ledger
            .record_result((self.clock)(), args, self.caller, &output, elapsed);
        log_call(line);
        self.gate.observe(reaches_api(args), &output);
        let output = output.map_err(|error| self.named_hold(error))?;
        if let Some(cap) = max_stdout {
            if output.body.len() > cap {
                return Err(GhError::TooLarge {
                    message: "command output exceeds byte limit".into(),
                });
            }
        }
        Ok(output)
    }

    fn admit_burst(&self, args: &[String]) -> Result<(), GhError> {
        if self.caller == Caller::User || !reaches_api(args) {
            return Ok(());
        }
        match self.burst.take((self.clock)()) {
            Ok(()) => Ok(()),
            Err(Refusal::First(error)) => {
                log::warn!(
                    target: "er.github",
                    "background gh calls passed er's limit ({BURST_CALLS} at once, then one per \
                     {BURST_REFILL_SECS}s); skipping them until it refills. Top gh calls this hour: {}",
                    self.usage_top(5)
                );
                Err(error)
            }
            Err(Refusal::Again(error)) => Err(error),
        }
    }

    fn resolve_reset(&self, output: Result<GhOutput, GhError>) -> Result<GhOutput, GhError> {
        let Err(GhError::RateLimited {
            reset_epoch_secs,
            kind: RateKind::Exhausted,
            message,
        }) = output
        else {
            return output;
        };
        let known = |reset_epoch_secs| GhError::RateLimited {
            reset_epoch_secs,
            kind: RateKind::Exhausted,
            message: message.clone(),
        };
        let held = self
            .gate
            .blocked()
            .is_some_and(|block| block.kind == RateKind::Exhausted);
        let now = (self.clock)();
        let sample = (!held).then(|| self.sample_rate_limit(now)).flatten();
        let Some(sample) = sample else {
            return Err(known(reset_epoch_secs));
        };
        Err(match spent_bucket(&sample, now) {
            Spent::Bucket(name, reset) => {
                log::info!(target: "er.github", "rate limit: the {name} budget is spent until {reset}");
                known(Some(reset))
            }
            Spent::None if reset_epoch_secs.is_some() => known(reset_epoch_secs),
            Spent::None => {
                log::info!(
                    target: "er.github",
                    "rate limit with no reset and budget left in every bucket; treating it as a slow-down"
                );
                GhError::RateLimited {
                    reset_epoch_secs: None,
                    kind: RateKind::SlowDown,
                    message: message.clone(),
                }
            }
            Spent::Unread => known(reset_epoch_secs),
        })
    }

    fn named_hold(&self, error: GhError) -> GhError {
        match error {
            GhError::RateLimited {
                reset_epoch_secs: None,
                kind: RateKind::SlowDown,
                message,
            } => GhError::RateLimited {
                reset_epoch_secs: self
                    .gate
                    .blocked()
                    .filter(|block| block.kind == RateKind::SlowDown)
                    .map(|block| block.until_epoch_secs),
                kind: RateKind::SlowDown,
                message,
            },
            error => error,
        }
    }

    pub(crate) fn run_detached(&self, args: &[String], dir: Option<&str>) -> std::io::Result<()> {
        self.runner.spawn_detached(args, dir)
    }

    pub(crate) fn gh_ok(&self, args: &[String], dir: Option<&str>) -> Result<String, GhError> {
        let output = self.run_gh(args, dir, None)?;
        Ok(String::from_utf8_lossy(&output.body).into_owned())
    }

    pub(crate) fn run_gh_args(
        &self,
        args: &[&str],
        dir: Option<&str>,
    ) -> Result<GhOutput, GhError> {
        let args: Vec<String> = args.iter().map(|arg| arg.to_string()).collect();
        self.run_gh(&args, dir, None)
    }

    pub(crate) fn send_json(
        &self,
        method: &str,
        path: &str,
        payload: &serde_json::Value,
        dir: Option<&str>,
    ) -> Result<GhOutput, GhError> {
        // ADR 0092
        let mut tmp = tempfile::NamedTempFile::new().map_err(|error| GhError::Local {
            message: format!("Failed to create the payload file: {error}"),
        })?;
        serde_json::to_writer(&mut tmp, payload).map_err(|error| GhError::Local {
            message: format!("Failed to write the payload: {error}"),
        })?;
        let input = tmp.path().to_string_lossy();
        self.run_gh_args(&["api", "-X", method, path, "--input", &input], dir)
    }

    pub(crate) fn graphql(
        &self,
        query: &str,
        strings: &[(&str, &str)],
        typed: &[(&str, &str)],
    ) -> Result<String, GhError> {
        self.gh_ok(&graphql_args(query, strings, typed), None)
    }
}

fn log_call(line: Option<String>) {
    if let Some(line) = line {
        log::info!(target: "er.github", "{line}");
    }
}

enum Spent {
    Bucket(&'static str, u64),
    None,
    Unread,
}

fn spent_bucket(sample: &RateSample, now: u64) -> Spent {
    let buckets = [("graphql", sample.graphql), ("core", sample.core)];
    if buckets.iter().all(|(_, bucket)| bucket.is_none()) {
        return Spent::Unread;
    }
    buckets
        .into_iter()
        .filter_map(|(name, bucket)| Some((name, bucket?)))
        .filter(|(_, bucket)| bucket.remaining == 0 && bucket.reset > now)
        .max_by_key(|(_, bucket)| bucket.reset)
        .map_or(Spent::None, |(name, bucket)| {
            Spent::Bucket(name, bucket.reset)
        })
}

fn reaches_api(args: &[String]) -> bool {
    !matches!(
        args.first().map(String::as_str),
        Some("auth" | "--version" | "version" | "config" | "alias" | "completion" | "help")
    )
}

impl GitHub for CliGitHub {
    fn run_pr_action(
        &self,
        owner: &str,
        repo: &str,
        number: u64,
        action: &PrAction,
    ) -> Result<(), GhError> {
        CliGitHub::run_pr_action(self, owner, repo, number, action)
    }

    fn delete_remote_branch(
        &self,
        owner: &str,
        repo: &str,
        branch: &str,
        expected_tip: &str,
    ) -> Result<(), GhError> {
        CliGitHub::delete_remote_branch(self, owner, repo, branch, expected_tip)
    }

    fn pr_state(&self, owner: &str, repo: &str, number: u64) -> Result<String, GhError> {
        CliGitHub::pr_state(self, owner, repo, number)
    }

    fn base_has_merge_queue(&self, owner: &str, repo: &str, base: &str) -> Result<bool, GhError> {
        CliGitHub::base_has_merge_queue(self, owner, repo, base)
    }

    fn pr_in_merge_queue(&self, owner: &str, repo: &str, number: u64) -> Result<bool, GhError> {
        CliGitHub::pr_in_merge_queue(self, owner, repo, number)
    }

    fn viewer_can_bypass(
        &self,
        owner: &str,
        repo: &str,
        base: &str,
        number: u64,
    ) -> Result<bool, GhError> {
        CliGitHub::viewer_can_bypass(self, owner, repo, base, number)
    }

    fn restore_remote_branch(
        &self,
        owner: &str,
        repo: &str,
        branch: &str,
        sha: &str,
    ) -> Result<(), GhError> {
        CliGitHub::restore_remote_branch(self, owner, repo, branch, sha)
    }

    fn remote_branch_exists(&self, owner: &str, repo: &str, branch: &str) -> Result<bool, GhError> {
        CliGitHub::remote_branch_exists(self, owner, repo, branch)
    }

    fn repo_merge_settings(&self, owner: &str, repo: &str) -> Result<RepoMergeSettings, GhError> {
        CliGitHub::repo_merge_settings(self, owner, repo)
    }

    fn cached_base_has_merge_queue(&self, owner: &str, repo: &str, base: &str) -> Option<bool> {
        CliGitHub::cached_base_has_merge_queue(self, owner, repo, base)
    }

    fn cached_viewer_can_bypass(
        &self,
        owner: &str,
        repo: &str,
        base: &str,
        number: u64,
    ) -> Option<bool> {
        CliGitHub::cached_viewer_can_bypass(self, owner, repo, base, number)
    }

    fn cached_remote_branch_exists(
        &self,
        owner: &str,
        repo: &str,
        branch: &str,
        deleting_itself: bool,
    ) -> Option<bool> {
        CliGitHub::cached_remote_branch_exists(self, owner, repo, branch, deleting_itself)
    }

    fn cached_repo_merge_settings(&self, owner: &str, repo: &str) -> Option<RepoMergeSettings> {
        CliGitHub::cached_repo_merge_settings(self, owner, repo)
    }

    fn pending_review(&self, owner: &str, repo: &str, pr: u64) -> Result<PendingReview, GhError> {
        CliGitHub::pending_review(self, owner, repo, pr)
    }

    fn pending_review_add_comment(
        &self,
        owner: &str,
        repo: &str,
        pr: u64,
        entry: &ReviewBatchEntry,
    ) -> Result<(), GhError> {
        CliGitHub::pending_review_add_comment(self, owner, repo, pr, entry)
    }

    fn pending_review_remove_comment(&self, comment_node_id: &str) -> Result<(), GhError> {
        CliGitHub::pending_review_remove_comment(self, comment_node_id)
    }

    fn pending_review_submit(
        &self,
        owner: &str,
        repo: &str,
        pr: u64,
        expected_head: &str,
        event: &str,
        body: &str,
    ) -> Result<usize, GhError> {
        CliGitHub::pending_review_submit(self, owner, repo, pr, expected_head, event, body)
    }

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
    ) -> Result<(), GhError> {
        CliGitHub::submit_review(
            self, owner, repo, pr, commit_id, comments, repo_root, event, body,
        )
    }

    fn submit_review_remote(
        &self,
        owner: &str,
        repo: &str,
        pr: u64,
        commit_id: &str,
        comments: &[ReviewBatchEntry],
        event: &str,
        body: &str,
    ) -> Result<(), GhError> {
        CliGitHub::submit_review_remote(self, owner, repo, pr, commit_id, comments, event, body)
    }

    fn pr_head_oid_remote(&self, owner: &str, repo: &str, pr: u64) -> Result<String, GhError> {
        CliGitHub::pr_head_oid_remote(self, owner, repo, pr)
    }

    fn get_repo_info(
        &self,
        git: &dyn er_git::Git,
        repo_root: &str,
    ) -> Result<(String, String), GhError> {
        CliGitHub::get_repo_info(self, git, repo_root)
    }

    fn pr_repository(
        &self,
        git: &dyn er_git::Git,
        repo_root: &str,
        number: u64,
    ) -> Result<PrRepository, GhError> {
        CliGitHub::pr_repository(self, git, repo_root, number)
    }

    fn pr_comments(
        &self,
        owner: &str,
        repo: &str,
        pr: u64,
        repo_root: &str,
    ) -> Result<Vec<GitHubComment>, GhError> {
        CliGitHub::pr_comments(self, owner, repo, pr, repo_root)
    }

    fn pr_comments_remote(
        &self,
        owner: &str,
        repo: &str,
        pr: u64,
    ) -> Result<Vec<GitHubComment>, GhError> {
        CliGitHub::pr_comments_remote(self, owner, repo, pr)
    }

    fn review_threads(
        &self,
        owner: &str,
        repo: &str,
        pr: u64,
        repo_root: &str,
    ) -> Result<HashMap<u64, ReviewThreadState>, GhError> {
        CliGitHub::review_threads(self, owner, repo, pr, repo_root)
    }

    fn review_threads_remote(
        &self,
        owner: &str,
        repo: &str,
        pr: u64,
    ) -> Result<HashMap<u64, ReviewThreadState>, GhError> {
        CliGitHub::review_threads_remote(self, owner, repo, pr)
    }

    fn pr_head_oid(
        &self,
        owner: &str,
        repo: &str,
        pr: u64,
        repo_root: Option<&str>,
    ) -> Result<String, GhError> {
        CliGitHub::pr_head_oid(self, owner, repo, pr, repo_root)
    }

    fn post_line_comment(
        &self,
        owner: &str,
        repo: &str,
        pr: u64,
        comment: NewLineComment<'_>,
        commit_id: &str,
        repo_root: Option<&str>,
    ) -> Result<CreatedComment, GhError> {
        CliGitHub::post_line_comment(self, owner, repo, pr, comment, commit_id, repo_root)
    }

    fn post_reply(
        &self,
        owner: &str,
        repo: &str,
        pr: u64,
        in_reply_to: u64,
        body: &str,
        repo_root: Option<&str>,
    ) -> Result<CreatedComment, GhError> {
        CliGitHub::post_reply(self, owner, repo, pr, in_reply_to, body, repo_root)
    }

    fn post_general(
        &self,
        owner: &str,
        repo: &str,
        pr: u64,
        body: &str,
        repo_root: Option<&str>,
    ) -> Result<CreatedComment, GhError> {
        CliGitHub::post_general(self, owner, repo, pr, body, repo_root)
    }

    fn issue_comments(
        &self,
        owner: &str,
        repo: &str,
        pr: u64,
        repo_root: Option<&str>,
    ) -> Result<Vec<IssueComment>, GhError> {
        CliGitHub::issue_comments(self, owner, repo, pr, repo_root)
    }

    fn update_issue_comment(
        &self,
        owner: &str,
        repo: &str,
        comment_id: u64,
        body: &str,
    ) -> Result<(), GhError> {
        CliGitHub::update_issue_comment(self, owner, repo, comment_id, body)
    }

    fn delete_issue_comment(
        &self,
        owner: &str,
        repo: &str,
        comment_id: u64,
    ) -> Result<(), GhError> {
        CliGitHub::delete_issue_comment(self, owner, repo, comment_id)
    }

    fn viewer_login(&self, repo_root: Option<&str>) -> Result<String, GhError> {
        CliGitHub::viewer_login(self, repo_root)
    }

    fn push_comment(
        &self,
        owner: &str,
        repo: &str,
        pr: u64,
        comment: NewLineComment<'_>,
        repo_root: &str,
    ) -> Result<u64, GhError> {
        CliGitHub::push_comment(self, owner, repo, pr, comment, repo_root)
    }

    fn push_comment_remote(
        &self,
        owner: &str,
        repo: &str,
        pr: u64,
        comment: NewLineComment<'_>,
    ) -> Result<u64, GhError> {
        CliGitHub::push_comment_remote(self, owner, repo, pr, comment)
    }

    fn reply_comment(
        &self,
        owner: &str,
        repo: &str,
        pr: u64,
        in_reply_to: u64,
        body: &str,
        repo_root: &str,
    ) -> Result<u64, GhError> {
        CliGitHub::reply_comment(self, owner, repo, pr, in_reply_to, body, repo_root)
    }

    fn reply_comment_remote(
        &self,
        owner: &str,
        repo: &str,
        pr: u64,
        in_reply_to: u64,
        body: &str,
    ) -> Result<u64, GhError> {
        CliGitHub::reply_comment_remote(self, owner, repo, pr, in_reply_to, body)
    }

    fn update_review_comment(
        &self,
        owner: &str,
        repo: &str,
        comment_id: u64,
        body: &str,
        repo_root: &str,
    ) -> Result<(), GhError> {
        CliGitHub::update_review_comment(self, owner, repo, comment_id, body, repo_root)
    }

    fn delete_comment(
        &self,
        owner: &str,
        repo: &str,
        comment_id: u64,
        repo_root: &str,
    ) -> Result<(), GhError> {
        CliGitHub::delete_comment(self, owner, repo, comment_id, repo_root)
    }

    fn set_review_thread_resolved(
        &self,
        owner: &str,
        repo: &str,
        pr: u64,
        comment_id: u64,
        resolved: bool,
    ) -> Result<(), GhError> {
        CliGitHub::set_review_thread_resolved(self, owner, repo, pr, comment_id, resolved)
    }

    fn edit_body(&self, owner: &str, repo: &str, number: u64, body: &str) -> Result<(), GhError> {
        CliGitHub::edit_body(self, owner, repo, number, body)
    }

    fn fetch_pr_comment_bundle(
        &self,
        owner: &str,
        repo: &str,
        pr: u64,
        repo_root: Option<&str>,
    ) -> Result<PrCommentBundle, GhError> {
        CliGitHub::fetch_pr_comment_bundle(self, owner, repo, pr, repo_root)
    }

    fn pr_comment_bundle_cached(
        &self,
        owner: &str,
        repo: &str,
        pr: u64,
        repo_root: Option<&str>,
    ) -> Result<Arc<PrCommentBundle>, GhError> {
        CliGitHub::pr_comment_bundle_cached(self, owner, repo, pr, repo_root)
    }

    fn invalidate_comments(&self) {
        CliGitHub::invalidate_comments(self);
    }

    fn overview(
        &self,
        repo_root: &str,
        pr_number: Option<u64>,
    ) -> Result<Option<PrOverviewData>, GhError> {
        CliGitHub::overview(self, repo_root, pr_number)
    }

    fn overview_no_checks(
        &self,
        repo_root: &str,
        pr_number: Option<u64>,
    ) -> Result<Option<PrOverviewData>, GhError> {
        CliGitHub::overview_no_checks(self, repo_root, pr_number)
    }

    fn overview_remote(
        &self,
        owner: &str,
        repo: &str,
        number: u64,
    ) -> Result<Option<PrOverviewData>, GhError> {
        CliGitHub::overview_remote(self, owner, repo, number)
    }

    fn api_get_bounded(&self, path: &str, max_bytes: usize) -> Result<Vec<u8>, GhError> {
        CliGitHub::api_get_bounded(self, path, max_bytes)
    }

    fn fetch_pr_base_ref(
        &self,
        git: &dyn er_git::Git,
        repo_root: &str,
        pr_number: u64,
        base_branch: &str,
    ) -> Result<String, GhError> {
        CliGitHub::fetch_pr_base_ref(self, git, repo_root, pr_number, base_branch)
    }

    fn pr_head_branch_name(&self, number: u64, root: &str) -> Result<String, GhError> {
        CliGitHub::pr_head_branch_name(self, number, root)
    }

    fn pr_size_check_remote(&self, owner: &str, repo: &str, number: u64) -> Result<(), GhError> {
        CliGitHub::pr_size_check_remote(self, owner, repo, number)
    }

    fn pr_file_changes_remote(
        &self,
        owner: &str,
        repo: &str,
        number: u64,
    ) -> Result<Vec<crate::PrFileChange>, GhError> {
        CliGitHub::pr_file_changes_remote(self, owner, repo, number)
    }

    fn pr_diff_remote(
        &self,
        git: &dyn er_git::Git,
        owner: &str,
        repo: &str,
        number: u64,
    ) -> Result<String, GhError> {
        CliGitHub::pr_diff_remote(self, git, owner, repo, number)
    }

    fn pr_diff(
        &self,
        git: &dyn er_git::Git,
        pr_number: u64,
        repo_root: &str,
    ) -> Result<String, GhError> {
        CliGitHub::pr_diff(self, git, pr_number, repo_root)
    }

    fn commit_shas_remote(
        &self,
        owner: &str,
        repo: &str,
        number: u64,
    ) -> Result<(String, String), GhError> {
        CliGitHub::commit_shas_remote(self, owner, repo, number)
    }

    fn file_at_ref(
        &self,
        repo_slug: &str,
        path: &str,
        git_ref: &str,
        max_bytes: usize,
    ) -> Result<Vec<u8>, GhError> {
        CliGitHub::file_at_ref(self, repo_slug, path, git_ref, max_bytes)
    }

    fn files_at_ref(
        &self,
        repo_slug: &str,
        git_ref: &str,
        paths: &[String],
        max_bytes_each: usize,
    ) -> Result<Vec<(String, String)>, GhError> {
        CliGitHub::files_at_ref(self, repo_slug, git_ref, paths, max_bytes_each)
    }

    fn pr_commits(
        &self,
        repo_root: &str,
        number: u64,
        limit: usize,
    ) -> Result<Vec<er_core::commit::CommitInfo>, GhError> {
        CliGitHub::pr_commits(self, repo_root, number, limit)
    }

    fn pr_base_branch_and_commits(
        &self,
        repo_root: &str,
        number: u64,
        limit: usize,
    ) -> Result<(String, Vec<er_core::commit::CommitInfo>), GhError> {
        CliGitHub::pr_base_branch_and_commits(self, repo_root, number, limit)
    }

    fn commits_remote(
        &self,
        owner: &str,
        repo: &str,
        number: u64,
        limit: usize,
    ) -> Result<Vec<er_core::commit::CommitInfo>, GhError> {
        CliGitHub::commits_remote(self, owner, repo, number, limit)
    }

    fn ensure_installed(&self) -> Result<(), GhError> {
        CliGitHub::ensure_installed(self)
    }

    fn list_participating_notifications(&self) -> Result<Vec<GhNotification>, GhError> {
        CliGitHub::list_participating_notifications(self)
    }

    fn pr_base_branch(&self, pr_number: u64, repo_root: &str) -> Result<String, GhError> {
        CliGitHub::pr_base_branch(self, pr_number, repo_root)
    }

    fn pr_branch_names(
        &self,
        pr_number: u64,
        repo_root: &str,
    ) -> Result<(String, String), GhError> {
        CliGitHub::pr_branch_names(self, pr_number, repo_root)
    }

    fn probe_pr_for_current_branch(&self, repo_root: &str) -> Result<BranchPrProbe, GhError> {
        CliGitHub::probe_pr_for_current_branch(self, repo_root)
    }

    fn pr_for_current_branch(&self, repo_root: &str) -> Result<Option<(u64, String)>, GhError> {
        CliGitHub::pr_for_current_branch(self, repo_root)
    }

    fn lookup_pr_for_current_branch(
        &self,
        git: &dyn er_git::Git,
        repo_root: &str,
    ) -> Result<PrLookup, GhError> {
        CliGitHub::lookup_pr_for_current_branch(self, git, repo_root)
    }

    fn lookup_pr_for_branch(
        &self,
        git: &dyn er_git::Git,
        repo_root: &str,
        branch: &str,
    ) -> Result<PrLookup, GhError> {
        CliGitHub::lookup_pr_for_branch(self, git, repo_root, branch)
    }

    fn open_pr_number_for_head(
        &self,
        owner: &str,
        repo: &str,
        head: &str,
    ) -> Result<Option<u64>, GhError> {
        CliGitHub::open_pr_number_for_head(self, owner, repo, head)
    }

    fn pr_title(&self, owner: &str, repo: &str, number: u64) -> Result<Option<String>, GhError> {
        CliGitHub::pr_title(self, owner, repo, number)
    }

    fn get_pr_info(
        &self,
        git: &dyn er_git::Git,
        repo_root: &str,
    ) -> Result<(String, String, u64), GhError> {
        CliGitHub::get_pr_info(self, git, repo_root)
    }

    fn current_login(&self) -> Result<Option<String>, GhError> {
        CliGitHub::current_login(self)
    }

    fn stack_view_json(&self, repo_root: &str) -> Result<String, GhError> {
        CliGitHub::stack_view_json(self, repo_root)
    }

    fn open_pr_refs_json(&self, repo_slug: &str) -> Result<String, GhError> {
        CliGitHub::open_pr_refs_json(self, repo_slug)
    }

    fn pr_summary(&self, owner: &str, repo: &str, number: u64) -> Result<PrSummary, GhError> {
        CliGitHub::pr_summary(self, owner, repo, number)
    }

    fn pr_list_summaries(
        &self,
        owner: &str,
        repo: &str,
        state: PrListState,
        limit: usize,
    ) -> Result<Vec<PrSummary>, GhError> {
        CliGitHub::pr_list_summaries(self, owner, repo, state, limit)
    }

    fn pr_check_rollups(
        &self,
        owner: &str,
        repo: &str,
        numbers: &[u64],
    ) -> Result<Vec<crate::CheckRollup>, GhError> {
        CliGitHub::pr_check_rollups(self, owner, repo, numbers)
    }

    fn repo_name_with_owner(&self, dir: &str) -> Result<String, GhError> {
        CliGitHub::repo_name_with_owner(self, dir)
    }

    fn auth_token(&self, hostname: &str) -> Result<String, GhError> {
        CliGitHub::auth_token(self, hostname)
    }

    fn open_pr_in_browser(&self, dir: &str, number: u64, repo_slug: Option<&str>) -> bool {
        CliGitHub::open_pr_in_browser(self, dir, number, repo_slug)
    }

    fn pr_metadata_remote(
        &self,
        owner: &str,
        repo: &str,
        number: u64,
    ) -> Result<(String, String), GhError> {
        CliGitHub::pr_metadata_remote(self, owner, repo, number)
    }

    fn pr_status_remote(
        &self,
        owner: &str,
        repo: &str,
        number: u64,
    ) -> Result<PrStatusBundle, GhError> {
        CliGitHub::pr_status_remote(self, owner, repo, number)
    }

    fn pr_checks_remote(
        &self,
        owner: &str,
        repo: &str,
        number: u64,
    ) -> Result<Vec<CheckRun>, GhError> {
        CliGitHub::pr_checks_remote(self, owner, repo, number)
    }

    fn pr_checks_state_remote(
        &self,
        owner: &str,
        repo: &str,
        number: u64,
    ) -> Result<&'static str, GhError> {
        CliGitHub::pr_checks_state_remote(self, owner, repo, number)
    }

    fn pr_thread_addressing_remote(
        &self,
        owner: &str,
        repo: &str,
        pr: u64,
    ) -> Result<ThreadAddressingSummary, GhError> {
        CliGitHub::pr_thread_addressing_remote(self, owner, repo, pr)
    }

    fn pr_list_queue(
        &self,
        owner: &str,
        repo: &str,
        state: &str,
        limit: usize,
    ) -> Result<Vec<crate::QueuePr>, GhError> {
        CliGitHub::pr_list_queue(self, owner, repo, state, limit)
    }

    fn failed_checks_remote(
        &self,
        owner: &str,
        repo: &str,
        head_oid: &str,
    ) -> Result<Vec<crate::FailedCheck>, GhError> {
        CliGitHub::failed_checks_remote(self, owner, repo, head_oid)
    }

    fn cached_pr_template(&self, owner: &str, repo: &str, git_ref: &str) -> Option<String> {
        CliGitHub::cached_pr_template(self, owner, repo, git_ref)
    }

    fn pr_list(&self, owner: &str, repo: &str, limit: usize) -> Result<Vec<FeedbackPr>, GhError> {
        CliGitHub::pr_list(self, owner, repo, limit)
    }

    fn pr_feedback(&self, owner: &str, repo: &str, number: u64) -> Result<PrFeedback, GhError> {
        CliGitHub::pr_feedback(self, owner, repo, number)
    }

    fn reactors(&self, node_ids: &[String]) -> Result<Vec<CommentVoters>, GhError> {
        CliGitHub::reactors(self, node_ids)
    }

    fn background(&self) -> Arc<dyn GitHub> {
        Arc::new(self.background_view())
    }
}

pub(crate) fn graphql_args(
    query: &str,
    strings: &[(&str, &str)],
    typed: &[(&str, &str)],
) -> Vec<String> {
    let mut args = vec![
        "api".to_string(),
        "graphql".to_string(),
        "-f".to_string(),
        format!("query={query}"),
    ];
    for (key, value) in strings {
        args.extend(["-f".to_string(), format!("{key}={value}")]);
    }
    for (key, value) in typed {
        args.extend(["-F".to_string(), format!("{key}={value}")]);
    }
    args
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::actions::{MergeMethod, PrAction};
    use crate::testing::ScriptedRunner;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::Arc;

    fn github(runner: &Arc<ScriptedRunner>) -> CliGitHub {
        CliGitHub::new(runner.clone())
    }

    #[test]
    fn merge_sends_the_pinned_head_commit() {
        let runner = Arc::new(ScriptedRunner::new());
        runner.script(
            &["gh", "pr", "merge"],
            Ok(ScriptedRunner::output(0, "", "")),
        );
        let github = github(&runner);
        github
            .run_pr_action(
                "o",
                "r",
                7,
                &PrAction::Merge {
                    method: MergeMethod::Squash,
                    auto: false,
                    admin: false,
                    head_oid: "abc".into(),
                },
            )
            .unwrap();
        let calls = runner.calls();
        assert_eq!(calls.len(), 1);
        assert!(calls[0].contains(&"--match-head-commit".to_string()));
        assert!(calls[0].contains(&"abc".to_string()));
    }

    #[test]
    fn delete_branch_refuses_when_the_tip_moved_and_never_sends_the_delete() {
        let runner = Arc::new(ScriptedRunner::new());
        runner.script(
            &["gh", "api"],
            Ok(ScriptedRunner::output(0, "newsha\n", "")),
        );
        let github = github(&runner);
        let error = github
            .delete_remote_branch("o", "r", "feat", "prhead")
            .unwrap_err();
        assert!(
            error.to_string().contains("has moved past this PR"),
            "{error}"
        );
        let calls = runner.calls();
        assert_eq!(calls.len(), 1);
        assert!(calls
            .iter()
            .all(|argv| !argv.iter().any(|arg| arg == "DELETE")));
    }

    #[test]
    fn delete_branch_treats_a_422_missing_ref_as_done_and_a_404_as_failure() {
        let not_found = || {
            ScriptedRunner::output(
                1,
                "HTTP/2.0 404 Not Found\r\n\r\n{}",
                "gh: Not Found (HTTP 404)",
            )
        };
        let missing_ref = ScriptedRunner::output(
            1,
            "HTTP/2.0 422 Unprocessable Entity\r\n\r\n\
             {\"message\":\"Reference does not exist\"}",
            "gh: Unprocessable Entity (HTTP 422)",
        );

        let runner = Arc::new(ScriptedRunner::new());
        runner.script(&["gh", "api"], Ok(not_found()));
        runner.script(&["gh", "api", "--include", "-X", "DELETE"], Ok(missing_ref));
        github(&runner)
            .delete_remote_branch("o", "r", "feat", "abc")
            .unwrap();

        let runner = Arc::new(ScriptedRunner::new());
        runner.script(&["gh", "api"], Ok(not_found()));
        runner.script(&["gh", "api", "--include", "-X", "DELETE"], Ok(not_found()));
        let error = github(&runner)
            .delete_remote_branch("o", "r", "feat", "abc")
            .unwrap_err();
        assert!(matches!(error, GhError::NotFound { .. }), "{error:?}");
    }

    #[test]
    fn pending_review_submit_reads_the_review_before_submitting() {
        let pending = r#"{"data":{"viewer":{"login":"vsd"},"repository":{"pullRequest":{
          "reviews":{"nodes":[{"id":"PRR_1","databaseId":77,"viewerDidAuthor":true,"comments":{"nodes":[
            {"id":"a","path":"x","line":1,"body":"b"},
            {"id":"b","path":"y","line":2,"body":"c"}]}}]},
          "reviewThreads":{"nodes":[]},"timelineItems":{"nodes":[]}}}}}"#;
        let runner = Arc::new(ScriptedRunner::new());
        runner.script(
            &["gh", "api", "--include", "graphql"],
            Ok(ScriptedRunner::output(0, pending, "")),
        );
        runner.script(
            &["gh", "api", "--include", "-X", "POST"],
            Ok(ScriptedRunner::output(0, "", "")),
        );
        let count = github(&runner)
            .pending_review_submit("o", "r", 7, "reviewed1", "COMMENT", "body")
            .unwrap();
        assert_eq!(count, 2);
        let calls = runner.calls();
        assert_eq!(calls.len(), 2);
        assert!(calls[0].iter().any(|arg| arg == "graphql"), "{calls:?}");
        assert!(
            calls[1].iter().any(|arg| arg.contains("reviews/77/events")),
            "{calls:?}"
        );
    }

    #[test]
    fn a_rate_limited_answer_is_not_cached_as_a_value() {
        let rate_limited = "HTTP/2.0 403 Forbidden\r\nX-Ratelimit-Remaining: 0\r\n\
             X-Ratelimit-Reset: 1793976383\r\n\r\n\
             {\"message\":\"API rate limit exceeded\"}";
        let settings = r#"{"data":{"repository":{"mergeCommitAllowed":true}}}"#;
        let runner = Arc::new(ScriptedRunner::new());
        runner.script(
            &["gh", "api", "--include", "graphql"],
            Ok(ScriptedRunner::output(
                1,
                rate_limited,
                "gh: API rate limit exceeded (HTTP 403)",
            )),
        );
        runner.script(
            &["gh", "api", "--include", "graphql"],
            Ok(ScriptedRunner::output(0, settings, "")),
        );
        let github = github(&runner);
        assert!(github.cached_repo_merge_settings("o", "r").is_none());
        assert!(github.cached_repo_merge_settings("o", "r").is_some());
        assert_eq!(runner.calls().len(), 2);
    }

    fn at(now: &Arc<AtomicU64>, runner: &Arc<ScriptedRunner>) -> CliGitHub {
        let now = Arc::clone(now);
        CliGitHub::with_clock(runner.clone(), Arc::new(move || now.load(Ordering::SeqCst)))
    }

    const RESET: u64 = 1_793_976_383;

    fn graphql_rate_limited() -> std::io::Result<std::process::Output> {
        Ok(ScriptedRunner::output(
            1,
            "HTTP/2.0 403 Forbidden\r\nX-Ratelimit-Remaining: 0\r\n\
             X-Ratelimit-Reset: 1793976383\r\n\r\n\
             {\"message\":\"API rate limit exceeded\"}",
            "gh: API rate limit exceeded (HTTP 403)",
        ))
    }

    #[test]
    fn a_rate_limit_holds_background_calls_until_the_reset_and_lets_user_calls_through() {
        let settings = r#"{"data":{"repository":{"mergeCommitAllowed":true}}}"#;
        let runner = Arc::new(ScriptedRunner::new());
        runner.script(
            &["gh", "api", "--include", "graphql"],
            graphql_rate_limited(),
        );
        runner.script(
            &["gh", "api", "--include", "graphql"],
            graphql_rate_limited(),
        );
        runner.script(
            &["gh", "api", "--include", "graphql"],
            Ok(ScriptedRunner::output(0, settings, "")),
        );
        let now = Arc::new(AtomicU64::new(RESET - 600));
        let github = at(&now, &runner);
        let background = github.background_view();
        let held = GhError::RateLimited {
            reset_epoch_secs: Some(RESET),
            kind: crate::RateKind::Exhausted,
            message: String::new(),
        };

        assert!(matches!(
            background.repo_merge_settings("o", "r"),
            Err(GhError::RateLimited {
                reset_epoch_secs: Some(RESET),
                ..
            })
        ));
        assert_eq!(runner.calls().len(), 1);
        assert_eq!(background.repo_merge_settings("o", "r"), Err(held.clone()));
        assert_eq!(background.cached_repo_merge_settings("o", "r"), None);
        assert_eq!(runner.calls().len(), 1, "a held call spawned gh");
        assert_eq!(
            github.rate_limited().map(|b| b.until_epoch_secs),
            Some(RESET)
        );

        assert!(github.repo_merge_settings("o", "r").is_err());
        assert_eq!(runner.calls().len(), 2, "a user call was held");

        now.store(RESET, Ordering::SeqCst);
        assert!(background.repo_merge_settings("o", "r").is_ok());
        assert_eq!(runner.calls().len(), 3);
        assert_eq!(github.rate_limited(), None);
    }

    #[test]
    fn a_porcelain_rate_limit_holds_background_calls_for_a_minute() {
        let runner = Arc::new(ScriptedRunner::new());
        runner.script(
            &["gh", "pr", "checks"],
            Ok(ScriptedRunner::output(
                1,
                "",
                "GraphQL: API rate limit already exceeded for user ID 1.",
            )),
        );
        let now = Arc::new(AtomicU64::new(1_000));
        let background = at(&now, &runner).background_view();
        let unknown = GhError::RateLimited {
            reset_epoch_secs: None,
            kind: crate::RateKind::Exhausted,
            message: String::new(),
        };
        assert!(matches!(
            background.pr_checks_remote("o", "r", 7),
            Err(GhError::RateLimited { .. })
        ));
        assert_eq!(
            background.pr_checks_remote("o", "r", 7).err(),
            Some(unknown)
        );
        assert_eq!(runner.calls().len(), 1);
        now.store(1_000 + crate::UNKNOWN_RESET_SECS, Ordering::SeqCst);
        runner.script(
            &["gh", "pr", "checks"],
            Ok(ScriptedRunner::output(
                1,
                "",
                "no checks reported on the 'f' branch",
            )),
        );
        assert!(background
            .pr_checks_remote("o", "r", 7)
            .is_ok_and(|checks| checks.is_empty()));
        assert_eq!(runner.calls().len(), 2);
    }

    #[test]
    fn a_block_is_heard_once_whoever_hits_it_first() {
        let runner = Arc::new(ScriptedRunner::new());
        for _ in 0..2 {
            runner.script(
                &["gh", "api", "--include", "graphql"],
                graphql_rate_limited(),
            );
        }
        let now = Arc::new(AtomicU64::new(RESET - 600));
        let github = at(&now, &runner);
        let heard = Arc::new(std::sync::Mutex::new(Vec::new()));
        let sink = Arc::clone(&heard);
        github.on_rate_limit(move |block| sink.lock().unwrap().push(block));
        let background = github.background_view();
        let _ = github.repo_merge_settings("o", "r");
        let _ = background.repo_merge_settings("o", "r");
        let _ = background.repo_merge_settings("o", "r");
        let _ = github.repo_merge_settings("o", "r");
        assert_eq!(runner.calls().len(), 2);
        assert_eq!(
            *heard.lock().unwrap(),
            vec![crate::RateBlock {
                until_epoch_secs: RESET,
                reset_known: true,
                kind: crate::RateKind::Exhausted,
            }]
        );
    }

    #[test]
    fn every_call_reaches_the_ledger_and_the_minute_sample_waits_for_the_gate() {
        let runner = Arc::new(ScriptedRunner::new());
        runner.script(
            &["gh", "api", "--include", "graphql"],
            graphql_rate_limited(),
        );
        for _ in 0..2 {
            runner.script(
                &["gh", "api", "rate_limit"],
                Ok(ScriptedRunner::output(
                    0,
                    r#"{"resources":{"graphql":{"limit":5000,"used":5000,"remaining":0,"reset":1793976383},
                   "core":{"limit":5000,"used":92,"remaining":4908,"reset":1793977000}}}"#,
                    "",
                )),
            );
        }
        let now = Arc::new(AtomicU64::new(RESET - 600));
        let github = at(&now, &runner);
        let background = github.background_view();
        assert!(background.repo_merge_settings("acme", "widgets").is_err());
        assert!(background.repo_merge_settings("acme", "widgets").is_err());
        assert_eq!(github.usage_minute(), None);
        now.store(RESET - 500, Ordering::SeqCst);
        let line = github.usage_minute().unwrap_or_default();
        assert!(line.contains("2 calls"), "{line}");
        assert!(line.contains("held 1"), "{line}");
        assert!(!line.contains("graphql 5000/5000"), "{line}");
        assert_eq!(runner.calls().len(), 1);
        assert_eq!(github.usage_minute(), None);

        let report = github.usage_report();
        let calls: Vec<_> = report
            .recent_calls
            .iter()
            .map(|call| (call.caller, call.outcome))
            .collect();
        assert_eq!(
            calls,
            [
                ("background", crate::Outcome::RateLimited),
                ("background", crate::Outcome::Held)
            ]
        );
        assert_eq!(report.recent_calls[0].rate.reset, Some(RESET));
        assert!(report.recent_calls[0]
            .shape
            .starts_with("api graphql -f query=repository"));
        assert!(report.rate_limit_samples.is_empty());
        assert!(github.usage_top(3).contains("x2 [background]"));
        assert_eq!(
            github.rate_limited().map(|b| b.until_epoch_secs),
            Some(RESET)
        );

        runner.script(
            &["gh", "pr", "merge"],
            Ok(ScriptedRunner::output(0, "", "")),
        );
        now.store(RESET + 10, Ordering::SeqCst);
        github
            .run_pr_action(
                "o",
                "r",
                7,
                &PrAction::Merge {
                    method: MergeMethod::Squash,
                    auto: false,
                    admin: false,
                    head_oid: "abc".into(),
                },
            )
            .unwrap();
        now.store(RESET + 80, Ordering::SeqCst);
        let line = github.usage_minute().unwrap_or_default();
        assert!(line.contains("graphql 5000/5000"), "{line}");
        assert_eq!(runner.calls().len(), 2);
        assert_eq!(runner.rate_limit_reads(), 2);
        let samples = github.usage_report().rate_limit_samples;
        assert_eq!(samples.len(), 1);
        assert_eq!(samples[0].calls_since_last, 2);
    }

    #[test]
    fn the_rate_limit_error_names_the_reset_or_says_later() {
        let unknown = GhError::RateLimited {
            reset_epoch_secs: None,
            kind: crate::RateKind::Exhausted,
            message: "API rate limit already exceeded for user ID 1.".into(),
        };
        assert_eq!(
            unknown.to_string(),
            "GitHub rate limit reached, try again later."
        );
        let known = GhError::RateLimited {
            reset_epoch_secs: Some(RESET),
            kind: crate::RateKind::Exhausted,
            message: String::new(),
        }
        .to_string();
        let local = chrono::DateTime::from_timestamp(i64::try_from(RESET).unwrap(), 0)
            .unwrap()
            .with_timezone(&chrono::Local)
            .format("%H:%M")
            .to_string();
        assert_eq!(
            known,
            format!("GitHub rate limit reached, resets at {local}.")
        );
    }

    const CORE_RESET: u64 = RESET - 1_200;
    const GRAPHQL_RESET: u64 = RESET + 900;

    fn buckets(
        graphql_remaining: u64,
        core_remaining: u64,
    ) -> std::io::Result<std::process::Output> {
        let body = format!(
            r#"{{"resources":{{"graphql":{{"limit":5000,"used":{},"remaining":{graphql_remaining},"reset":{GRAPHQL_RESET}}},
               "core":{{"limit":5000,"used":81,"remaining":{core_remaining},"reset":{CORE_RESET}}}}}}}"#,
            5000 - graphql_remaining
        );
        Ok(ScriptedRunner::output(0, body, ""))
    }

    fn local(epoch_secs: u64, format: &str) -> String {
        chrono::DateTime::from_timestamp(i64::try_from(epoch_secs).unwrap(), 0)
            .unwrap()
            .with_timezone(&chrono::Local)
            .format(format)
            .to_string()
    }

    #[test]
    fn the_spent_bucket_sets_the_reset_not_the_header_or_a_guess() {
        let header_with_core_reset = format!(
            "HTTP/2.0 403 Forbidden\r\nX-Ratelimit-Remaining: 0\r\n\
             X-Ratelimit-Reset: {CORE_RESET}\r\n\r\n\
             {{\"message\":\"API rate limit exceeded\"}}"
        );
        let porcelain = "GraphQL: API rate limit already exceeded for user ID 1.";
        for (prefix, answer) in [
            (
                ["gh", "api", "--include", "graphql"].as_slice(),
                ScriptedRunner::output(1, header_with_core_reset.clone(), "gh: (HTTP 403)"),
            ),
            (
                ["gh", "pr", "checks"].as_slice(),
                ScriptedRunner::output(1, "", porcelain),
            ),
        ] {
            let runner = Arc::new(ScriptedRunner::new());
            runner.script(prefix, Ok(answer));
            runner.script(&["gh", "api", "rate_limit"], buckets(0, 4919));
            let now = Arc::new(AtomicU64::new(CORE_RESET - 600));
            let github = at(&now, &runner);
            let heard = Arc::new(std::sync::Mutex::new(Vec::new()));
            let sink = Arc::clone(&heard);
            github.on_rate_limit(move |block| sink.lock().unwrap().push(block));
            let background = github.background_view();
            let error = if prefix[1] == "pr" {
                background.pr_checks_remote("o", "r", 7).unwrap_err()
            } else {
                background.repo_merge_settings("o", "r").unwrap_err()
            };

            assert!(
                matches!(
                    error,
                    GhError::RateLimited {
                        reset_epoch_secs: Some(GRAPHQL_RESET),
                        kind: RateKind::Exhausted,
                        ..
                    }
                ),
                "{error:?}"
            );
            let block = RateBlock {
                until_epoch_secs: GRAPHQL_RESET,
                reset_known: true,
                kind: RateKind::Exhausted,
            };
            assert_eq!(github.rate_limited(), Some(block));
            assert_eq!(*heard.lock().unwrap(), vec![block]);
            assert_eq!(
                block.error().to_string(),
                format!(
                    "GitHub rate limit reached, resets at {}.",
                    local(GRAPHQL_RESET, "%H:%M")
                )
            );
            now.store(CORE_RESET + 1, Ordering::SeqCst);
            assert!(background.repo_merge_settings("o", "r").is_err());
            assert_eq!(runner.calls().len(), 1, "a call ran after the core reset");
            assert_eq!(runner.rate_limit_reads(), 1);
        }
    }

    #[test]
    fn a_rate_limit_with_budget_left_everywhere_is_held_as_a_slow_down() {
        let runner = Arc::new(ScriptedRunner::new());
        runner.script(
            &["gh", "pr", "checks"],
            Ok(ScriptedRunner::output(1, "", "API rate limit exceeded")),
        );
        runner.script(&["gh", "api", "rate_limit"], buckets(4000, 4919));
        let now = Arc::new(AtomicU64::new(CORE_RESET - 600));
        let github = at(&now, &runner);
        let error = github.background_view().pr_checks_remote("o", "r", 7);
        let held_until = CORE_RESET - 600 + crate::UNKNOWN_RESET_SECS;
        assert!(matches!(
            error,
            Err(GhError::RateLimited {
                reset_epoch_secs: Some(until),
                kind: RateKind::SlowDown,
                ..
            }) if until == held_until
        ));
        assert_eq!(
            github.rate_limited(),
            Some(RateBlock {
                until_epoch_secs: CORE_RESET - 600 + crate::UNKNOWN_RESET_SECS,
                reset_known: false,
                kind: RateKind::SlowDown,
            })
        );
    }

    #[test]
    fn a_spent_header_reset_stands_when_the_read_shows_budget_left() {
        let runner = Arc::new(ScriptedRunner::new());
        runner.script(
            &["gh", "api", "--include", "graphql"],
            graphql_rate_limited(),
        );
        runner.script(&["gh", "api", "rate_limit"], buckets(4000, 4919));
        let now = Arc::new(AtomicU64::new(RESET - 600));
        let github = at(&now, &runner);
        assert!(github
            .background_view()
            .repo_merge_settings("o", "r")
            .is_err());
        assert_eq!(
            github.rate_limited(),
            Some(RateBlock {
                until_epoch_secs: RESET,
                reset_known: true,
                kind: RateKind::Exhausted,
            })
        );
    }

    #[test]
    fn a_secondary_limit_honours_retry_after_and_reads_no_hourly_reset() {
        let runner = Arc::new(ScriptedRunner::new());
        runner.script(
            &["gh", "api", "--include", "graphql"],
            Ok(ScriptedRunner::output(
                1,
                format!(
                    "HTTP/2.0 403 Forbidden\r\nRetry-After: 30\r\nX-Ratelimit-Remaining: 4000\r\n\
                     X-Ratelimit-Reset: {GRAPHQL_RESET}\r\n\r\n\
                     {{\"message\":\"You have exceeded a secondary rate limit.\"}}"
                ),
                "gh: You have exceeded a secondary rate limit. (HTTP 403)",
            )),
        );
        let start = 1_000_000;
        let now = Arc::new(AtomicU64::new(start));
        let github = at(&now, &runner);
        let heard = Arc::new(std::sync::Mutex::new(Vec::new()));
        let sink = Arc::clone(&heard);
        github.on_rate_limit(move |block| sink.lock().unwrap().push(block));
        assert!(github
            .background_view()
            .repo_merge_settings("o", "r")
            .is_err());
        let block = github.rate_limited().unwrap();
        assert_eq!(block.kind, RateKind::SlowDown);
        assert!(block.reset_known);
        assert_eq!(block.until_epoch_secs, start + 30);
        assert_eq!(runner.rate_limit_reads(), 0);
        assert_eq!(*heard.lock().unwrap(), vec![block]);
        assert!(block
            .error()
            .to_string()
            .starts_with("GitHub asked er to slow down, try again after "));
    }

    #[test]
    fn a_runaway_background_loop_is_held_to_the_burst_cap() {
        let runner = Arc::new(ScriptedRunner::new());
        for _ in 0..400 {
            runner.script(&["gh", "api"], Ok(ScriptedRunner::output(0, "{}", "")));
        }
        let start = 1_800_000_010;
        let now = Arc::new(AtomicU64::new(start));
        let github = at(&now, &runner);
        let background = github.background_view();
        let minutes = 10;
        for second in 0..minutes * 60 {
            now.store(start + second, Ordering::SeqCst);
            for _ in 0..10 {
                let _ = background.run_gh_args(&["api", "user"], None);
            }
        }
        let cap = crate::BURST_CALLS + (minutes * 60 - 1) / crate::BURST_REFILL_SECS;
        let spawned = |runner: &ScriptedRunner| u64::try_from(runner.calls().len()).unwrap();
        assert_eq!(spawned(&runner), cap);

        let refused = background.run_gh_args(&["api", "user"], None);
        assert!(matches!(
            refused,
            Err(GhError::RateLimited {
                kind: RateKind::OverBudget,
                ..
            })
        ));
        assert!(github.run_gh_args(&["api", "user"], None).is_ok());
        assert_eq!(spawned(&runner), cap + 1);
        assert_eq!(github.rate_limited(), None);

        let held: u64 = github
            .usage_report()
            .top_shapes
            .iter()
            .filter(|row| row.caller == "background")
            .map(|row| row.tally.held)
            .sum();
        assert_eq!(held, minutes * 60 * 10 + 1 - cap);
    }
}
