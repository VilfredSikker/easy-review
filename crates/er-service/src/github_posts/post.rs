use std::collections::HashSet;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::Result;

use er_github as github;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrPostTarget {
    pub owner: String,
    pub repo: String,
    pub pr: u64,
    pub repo_root: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GitHubPostTarget {
    Line {
        path: String,
        line_start: usize,
        line_end: usize,
        side: String,
    },
    Reply {
        in_reply_to: u64,
    },
    General,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitHubPostRequest {
    pub client_id: String,
    pub pr: PrPostTarget,
    pub target: GitHubPostTarget,
    pub body: String,
    pub expected_head: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListedGitHubComment {
    pub id: u64,
    pub body: String,
    pub author: String,
    pub created_at: String,
    pub path: Option<String>,
    pub line: Option<usize>,
    pub start_line: Option<usize>,
    pub original_line: Option<usize>,
    pub original_start_line: Option<usize>,
    pub side: Option<String>,
    pub in_reply_to_id: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GitHubPostOutcome {
    Posted {
        github_id: u64,
        created_at: String,
        author: String,
    },
    UnknownOutcome {
        error: String,
    },
    NotPosted {
        error: String,
    },
}

pub trait GitHubCommentPoster: Send + Sync {
    fn post(&self, request: &GitHubPostRequest) -> GitHubPostOutcome;
    fn list(&self, request: &GitHubPostRequest) -> Result<Vec<ListedGitHubComment>>;
    fn viewer_login(&self, request: &GitHubPostRequest) -> Result<String>;
}

pub struct GhCommentPoster {
    github: std::sync::Arc<dyn er_github::GitHub>,
}

impl GhCommentPoster {
    pub fn new(github: std::sync::Arc<dyn er_github::GitHub>) -> Self {
        Self { github }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingGitHubPost {
    pub started_at: String,
    pub not_before_epoch: u64,
    pub known_ids: HashSet<u64>,
    pub bodies: Vec<String>,
    pub request: GitHubPostRequest,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GitHubPostExecution {
    Post(GitHubPostOutcome),
    Adopted { comment: ListedGitHubComment },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PostedGitHubComment {
    pub github_id: u64,
    pub store_id: Option<String>,
    pub kept_earlier_body: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GitHubPostError {
    NotPosted(String),
    UnknownOutcome(String),
    InFlight,
    RecordFailed(String),
}

impl std::fmt::Display for GitHubPostError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotPosted(m) => write!(f, "Comment not posted: {m}"),
            Self::UnknownOutcome(m) => {
                write!(
                    f,
                    "Comment may have reached GitHub; send again to check: {m}"
                )
            }
            Self::InFlight => write!(f, "A comment post for this draft is already running."),
            Self::RecordFailed(m) => {
                write!(
                    f,
                    "Comment posted to GitHub, but er could not record it: {m}"
                )
            }
        }
    }
}

pub const PENDING_REVIEW_BLOCKS_COMMENT: &str =
    "You have a pending review — add this to it or submit the review first";

pub const NO_PR_FOR_COMMENT: &str =
    "No pull request for this branch: comments post to GitHub when created. Start a question or a note to keep it private.";

pub const UNKNOWN_RETRY_NOT_BEFORE_SECS: u64 = 5;

pub const RETRY_TOO_EARLY: &str =
    "GitHub is still finishing the previous attempt; send again in a few seconds";

pub struct InFlightGuard {
    client_id: String,
}

impl std::fmt::Debug for InFlightGuard {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("InFlightGuard")
            .field("client_id", &self.client_id)
            .finish()
    }
}

impl Drop for InFlightGuard {
    fn drop(&mut self) {
        if let Ok(mut guard) = in_flight().lock() {
            guard.remove(&self.client_id);
        }
    }
}

fn in_flight() -> &'static Mutex<HashSet<String>> {
    static IN_FLIGHT: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    IN_FLIGHT.get_or_init(|| Mutex::new(HashSet::new()))
}

pub fn claim_in_flight(client_id: &str) -> Result<InFlightGuard, GitHubPostError> {
    let mut guard = in_flight().lock().map_err(|_| GitHubPostError::InFlight)?;
    if !guard.insert(client_id.to_string()) {
        return Err(GitHubPostError::InFlight);
    }
    Ok(InFlightGuard {
        client_id: client_id.to_string(),
    })
}

pub fn new_client_id() -> String {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    format!("c-{millis}-{seq}")
}

pub fn match_pending_post(
    pending: &PendingGitHubPost,
    request: &GitHubPostRequest,
    viewer_login: &str,
    listed: &[ListedGitHubComment],
) -> Result<Option<ListedGitHubComment>, String> {
    let started = super::sync::parse_iso8601_secs(&pending.started_at)
        .ok_or_else(|| "The pending post has no valid start time".to_string())?;

    let mut best: Option<(u64, ListedGitHubComment)> = None;
    for comment in listed {
        if pending.known_ids.contains(&comment.id) {
            continue;
        }
        if !comment.author.eq_ignore_ascii_case(viewer_login) {
            continue;
        }
        let body = comment.body.trim_end();
        if !pending.bodies.iter().any(|b| b.trim_end() == body) {
            continue;
        }
        let Some(created) = super::sync::parse_iso8601_secs(&comment.created_at) else {
            continue;
        };
        if created.saturating_add(60) < started {
            continue;
        }
        let target_matches = match &request.target {
            GitHubPostTarget::Line {
                path,
                line_start,
                line_end,
                side,
            } => {
                comment.path.as_deref() == Some(path.as_str())
                    && comment.in_reply_to_id.is_none()
                    && comment
                        .side
                        .as_deref()
                        .is_none_or(|s| s.eq_ignore_ascii_case(side))
                    && {
                        let current = (comment.start_line.or(comment.line), comment.line);
                        let original = (
                            comment.original_start_line.or(comment.original_line),
                            comment.original_line,
                        );
                        let want = (Some(*line_start), Some(*line_end));
                        current == want || original == want
                    }
            }
            GitHubPostTarget::Reply { in_reply_to } => comment.in_reply_to_id == Some(*in_reply_to),
            GitHubPostTarget::General => true,
        };
        if !target_matches {
            continue;
        }
        if best.as_ref().is_none_or(|(best_created, best_comment)| {
            (created, comment.id) > (*best_created, best_comment.id)
        }) {
            best = Some((created, comment.clone()));
        }
    }
    Ok(best.map(|(_, comment)| comment))
}

pub fn execute_comment_post(
    poster: &dyn GitHubCommentPoster,
    request: &GitHubPostRequest,
    pending: Option<&PendingGitHubPost>,
) -> GitHubPostExecution {
    if let Some(pending) = pending {
        if er_core::clock::now_epoch_secs() < pending.not_before_epoch {
            return GitHubPostExecution::Post(GitHubPostOutcome::UnknownOutcome {
                error: RETRY_TOO_EARLY.to_string(),
            });
        }
        let viewer = match poster.viewer_login(request) {
            Ok(viewer) => viewer,
            Err(e) => {
                return GitHubPostExecution::Post(GitHubPostOutcome::UnknownOutcome {
                    error: format!("{e:#}"),
                })
            }
        };
        let listed = match poster.list(request) {
            Ok(listed) => listed,
            Err(e) => {
                return GitHubPostExecution::Post(GitHubPostOutcome::UnknownOutcome {
                    error: format!("{e:#}"),
                })
            }
        };
        match match_pending_post(pending, request, &viewer, &listed) {
            Ok(Some(comment)) => return GitHubPostExecution::Adopted { comment },
            Ok(None) => {}
            Err(error) => {
                return GitHubPostExecution::Post(GitHubPostOutcome::UnknownOutcome { error })
            }
        }
    }
    GitHubPostExecution::Post(poster.post(request))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommentPostContext {
    pub repo_root: String,
    pub is_remote: bool,
    pub remote_repo: Option<String>,
    pub pr_number: Option<u64>,
    pub local_branch_view: Option<String>,
}

pub fn resolve_post_target(
    git: &dyn er_git::Git,
    ctx: &CommentPostContext,
) -> Result<PrPostTarget, GitHubPostError> {
    resolve_post_target_with(&*er_github::default_handle(), git, ctx)
}

pub fn resolve_post_target_with(
    github: &dyn er_github::GitHub,
    git: &dyn er_git::Git,
    ctx: &CommentPostContext,
) -> Result<PrPostTarget, GitHubPostError> {
    if ctx.is_remote {
        let slug = ctx.remote_repo.as_deref().ok_or_else(|| {
            GitHubPostError::NotPosted("No remote repository for this tab".to_string())
        })?;
        let pr = ctx.pr_number.ok_or_else(|| {
            GitHubPostError::NotPosted("No pull request for this tab".to_string())
        })?;
        let (owner, repo) = slug.split_once('/').ok_or_else(|| {
            GitHubPostError::NotPosted(format!("Invalid remote repository slug: {slug}"))
        })?;
        return Ok(PrPostTarget {
            owner: owner.to_string(),
            repo: repo.to_string(),
            pr,
            repo_root: None,
        });
    }
    if let Some(pr) = ctx.pr_number {
        let er_github::PrRepository {
            owner,
            repo,
            is_origin,
        } = github.pr_repository(git, &ctx.repo_root, pr).map_err(|e| {
            GitHubPostError::NotPosted(format!(
                "Could not read the repository for this pull request: {e:#}"
            ))
        })?;
        if ctx.local_branch_view.is_some() && !is_origin {
            return Err(GitHubPostError::NotPosted(format!(
                "This tab shows {owner}/{repo}#{pr}, which is not in this checkout's origin repository; open it with er --remote to read and write its comments"
            )));
        }
        return Ok(PrPostTarget {
            owner,
            repo,
            pr,
            repo_root: Some(ctx.repo_root.clone()),
        });
    }
    let lookup = match &ctx.local_branch_view {
        Some(branch) => github.lookup_pr_for_branch(git, &ctx.repo_root, branch),
        None => github.lookup_pr_for_current_branch(git, &ctx.repo_root),
    }
    .map_err(|error| {
        GitHubPostError::NotPosted(format!(
            "Could not read this branch's pull request: {error}"
        ))
    })?;
    post_target_from_lookup(lookup, ctx)
}

pub(crate) fn post_target_from_lookup(
    lookup: er_github::PrLookup,
    ctx: &CommentPostContext,
) -> Result<PrPostTarget, GitHubPostError> {
    match lookup {
        er_github::PrLookup::Present {
            owner,
            repo,
            number,
        } => Ok(PrPostTarget {
            owner,
            repo,
            pr: number,
            repo_root: Some(ctx.repo_root.clone()),
        }),
        er_github::PrLookup::Absent => {
            Err(GitHubPostError::NotPosted(NO_PR_FOR_COMMENT.to_string()))
        }
        er_github::PrLookup::Unknown(e) => Err(GitHubPostError::NotPosted(format!(
            "Could not read this branch's pull request: {e}"
        ))),
    }
}

fn is_http_4xx(error: &er_github::GhError) -> bool {
    use er_github::GhError;
    match error {
        GhError::Unauthenticated { .. }
        | GhError::NotFound { .. }
        | GhError::Forbidden { .. }
        | GhError::RateLimited { .. }
        | GhError::TooLarge { .. }
        | GhError::Conflict { .. }
        | GhError::Unprocessable { .. } => true,
        GhError::Tool { status, .. } => (400..500).contains(status),
        _ => false,
    }
}

fn classify_post_error(prefix: &str, error: &er_github::GhError) -> GitHubPostOutcome {
    let message = format!("{prefix}: {error}");
    if message.to_lowercase().contains("one pending review") {
        GitHubPostOutcome::NotPosted {
            error: PENDING_REVIEW_BLOCKS_COMMENT.to_string(),
        }
    } else if is_http_4xx(error) {
        GitHubPostOutcome::NotPosted { error: message }
    } else {
        GitHubPostOutcome::UnknownOutcome { error: message }
    }
}

fn listed_from_github(comment: github::GitHubComment) -> ListedGitHubComment {
    ListedGitHubComment {
        id: comment.id,
        body: comment.body,
        author: comment.user.login,
        created_at: comment.created_at,
        path: comment.path,
        line: comment.line,
        start_line: comment.start_line,
        original_line: comment.original_line,
        original_start_line: comment.original_start_line,
        side: comment.side,
        in_reply_to_id: comment.in_reply_to_id,
    }
}

fn listed_from_issue(comment: github::IssueComment) -> ListedGitHubComment {
    ListedGitHubComment {
        id: comment.id,
        body: comment.body,
        author: comment.user.login,
        created_at: comment.created_at,
        path: None,
        line: None,
        start_line: None,
        original_line: None,
        original_start_line: None,
        side: None,
        in_reply_to_id: None,
    }
}

impl GitHubCommentPoster for GhCommentPoster {
    fn post(&self, request: &GitHubPostRequest) -> GitHubPostOutcome {
        let pr = &request.pr;
        let repo_root = pr.repo_root.as_deref();
        match &request.target {
            GitHubPostTarget::Line {
                path,
                line_start,
                line_end,
                side,
            } => {
                if let Ok(pending) = self.github.pending_review(&pr.owner, &pr.repo, pr.pr) {
                    if pending.review_id.is_some() {
                        return GitHubPostOutcome::NotPosted {
                            error: PENDING_REVIEW_BLOCKS_COMMENT.to_string(),
                        };
                    }
                }
                let commit_id = match self
                    .github
                    .pr_head_oid(&pr.owner, &pr.repo, pr.pr, repo_root)
                {
                    Ok(commit_id) => commit_id,
                    Err(e) => {
                        return GitHubPostOutcome::NotPosted {
                            error: format!("Failed to get HEAD SHA from gh pr view: {e}"),
                        }
                    }
                };
                if request
                    .expected_head
                    .as_ref()
                    .is_some_and(|expected| *expected != commit_id)
                {
                    return GitHubPostOutcome::NotPosted {
                        error: er_core::promote::SUGGESTION_HEAD_MOVED.to_string(),
                    };
                }
                let comment = github::NewLineComment {
                    path,
                    line_start: *line_start,
                    line_end: Some(*line_end),
                    body: &request.body,
                    side,
                };
                match self
                    .github
                    .post_line_comment(&pr.owner, &pr.repo, pr.pr, comment, &commit_id, repo_root)
                {
                    Ok(created) => GitHubPostOutcome::Posted {
                        github_id: created.id,
                        created_at: created.created_at,
                        author: created.author,
                    },
                    Err(e) => classify_post_error("Failed to push comment", &e),
                }
            }
            GitHubPostTarget::Reply { in_reply_to } => {
                match self.github.post_reply(
                    &pr.owner,
                    &pr.repo,
                    pr.pr,
                    *in_reply_to,
                    &request.body,
                    repo_root,
                ) {
                    Ok(created) => GitHubPostOutcome::Posted {
                        github_id: created.id,
                        created_at: created.created_at,
                        author: created.author,
                    },
                    Err(e) => classify_post_error("Failed to push reply", &e),
                }
            }
            GitHubPostTarget::General => {
                match self
                    .github
                    .post_general(&pr.owner, &pr.repo, pr.pr, &request.body, repo_root)
                {
                    Ok(created) => GitHubPostOutcome::Posted {
                        github_id: created.id,
                        created_at: created.created_at,
                        author: created.author,
                    },
                    Err(e) => classify_post_error("Failed to post general comment", &e),
                }
            }
        }
    }

    fn list(&self, request: &GitHubPostRequest) -> Result<Vec<ListedGitHubComment>> {
        let pr = &request.pr;
        let repo_root = pr.repo_root.as_deref();
        let comments = match &request.target {
            GitHubPostTarget::General => self
                .github
                .issue_comments(&pr.owner, &pr.repo, pr.pr, repo_root)
                .map_err(|error| anyhow::anyhow!("Failed to fetch PR issue comments: {error}"))?
                .into_iter()
                .map(listed_from_issue)
                .collect(),
            _ => match repo_root {
                Some(root) => self
                    .github
                    .pr_comments(&pr.owner, &pr.repo, pr.pr, root)
                    .map_err(|error| anyhow::anyhow!("Failed to fetch PR comments: {error}"))?
                    .into_iter()
                    .map(listed_from_github)
                    .collect(),
                None => self
                    .github
                    .pr_comments_remote(&pr.owner, &pr.repo, pr.pr)
                    .map_err(|error| anyhow::anyhow!("Failed to fetch PR comments: {error}"))?
                    .into_iter()
                    .map(listed_from_github)
                    .collect(),
            },
        };
        Ok(comments)
    }

    fn viewer_login(&self, request: &GitHubPostRequest) -> Result<String> {
        self.github
            .viewer_login(request.pr.repo_root.as_deref())
            .map_err(|error| anyhow::anyhow!("Failed to read the gh user: {error}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classify_post_error_marks_a_4xx_as_not_posted() {
        let error = er_github::GhError::Unprocessable {
            message: "gh: Unprocessable Entity (HTTP 422)".into(),
        };
        match classify_post_error("Failed to push comment", &error) {
            GitHubPostOutcome::NotPosted { error } => {
                assert!(error.contains("HTTP 422"), "{error}");
                assert!(error.starts_with("Failed to push comment: "), "{error}");
            }
            other => panic!("expected NotPosted, got {other:?}"),
        }
        let unclassified = er_github::GhError::Tool {
            status: 400,
            stderr: "bad request".into(),
        };
        assert!(matches!(
            classify_post_error("Failed to push comment", &unclassified),
            GitHubPostOutcome::NotPosted { .. }
        ));
    }

    #[test]
    fn classify_post_error_marks_a_pending_review_refusal_as_not_posted() {
        let error = er_github::GhError::Unprocessable {
            message: "user_id can only have one pending review per pull request".into(),
        };
        assert_eq!(
            classify_post_error("Failed to push reply", &error),
            GitHubPostOutcome::NotPosted {
                error: PENDING_REVIEW_BLOCKS_COMMENT.to_string()
            }
        );
    }

    #[test]
    fn an_existing_pending_review_blocks_a_line_comment_before_any_post() {
        use er_github::{FakeGitHub, PendingReview};
        use std::sync::Arc;

        let github = Arc::new(FakeGitHub::default().with_pending_review(Ok(PendingReview {
            review_id: Some(9),
            review_node_id: Some("PRR_9".into()),
            comments: Vec::new(),
            viewer: Some("alice".into()),
            review_request: None,
        })));
        let poster = GhCommentPoster::new(github.clone());
        let request = GitHubPostRequest {
            client_id: "c-1".into(),
            pr: PrPostTarget {
                owner: "acme".into(),
                repo: "widgets".into(),
                pr: 7,
                repo_root: Some("/tmp".into()),
            },
            target: GitHubPostTarget::Line {
                path: "a.rs".into(),
                line_start: 1,
                line_end: 1,
                side: "RIGHT".into(),
            },
            body: "hi".into(),
            expected_head: None,
        };

        assert_eq!(
            poster.post(&request),
            GitHubPostOutcome::NotPosted {
                error: PENDING_REVIEW_BLOCKS_COMMENT.to_string()
            }
        );
        assert_eq!(
            github.calls(),
            vec!["pending_review(owner=\"acme\", repo=\"widgets\", pr=7)".to_string()]
        );
    }

    #[test]
    fn classify_post_error_marks_a_timeout_as_unknown() {
        let outcome = classify_post_error("Failed to push reply", &er_github::GhError::Timeout);
        assert!(matches!(outcome, GitHubPostOutcome::UnknownOutcome { .. }));
        let GitHubPostOutcome::UnknownOutcome { error } = outcome else {
            unreachable!()
        };
        assert!(error.starts_with("Failed to push reply: "), "{error}");
    }
}

#[cfg(test)]
mod reconcile_tests;
