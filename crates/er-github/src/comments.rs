use crate::with_prefix;
use anyhow::{Context, Result};
use serde::Deserialize;
use std::collections::HashMap;
use std::sync::Arc;

use crate::cli::graphql_args;
use crate::feedback::full_database_id;
use crate::review::{review_batch_entry, review_comment_json};
use crate::{default_handle, CliGitHub, GhError};

#[derive(Debug, Clone, Deserialize)]
pub struct GitHubComment {
    pub id: u64,
    pub body: String,
    pub path: Option<String>,
    pub line: Option<usize>,
    #[serde(default)]
    pub start_line: Option<usize>,
    pub original_line: Option<usize>,
    #[serde(default)]
    pub original_start_line: Option<usize>,
    pub side: Option<String>,
    pub in_reply_to_id: Option<u64>,
    pub user: GitHubUser,
    pub created_at: String,
    pub updated_at: String,
    pub diff_hunk: Option<String>,
    #[serde(default)]
    pub outdated: bool,
    #[serde(default)]
    pub reactions: Option<CommentReactions>,
    #[serde(default)]
    pub author_association: Option<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
pub struct CommentReactions {
    #[serde(rename = "+1", default)]
    pub plus_one: u32,
    #[serde(rename = "-1", default)]
    pub minus_one: u32,
    #[serde(default)]
    pub total_count: u32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct GitHubUser {
    pub login: String,
}

#[derive(Debug, Deserialize)]
struct CreateCommentResponse {
    id: u64,
    #[serde(default)]
    created_at: String,
    #[serde(default)]
    user: Option<GitHubUser>,
}

impl CreateCommentResponse {
    fn into_created(self) -> CreatedComment {
        CreatedComment {
            id: self.id,
            created_at: self.created_at,
            author: self.user.map(|user| user.login).unwrap_or_default(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreatedComment {
    pub id: u64,
    pub created_at: String,
    pub author: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct IssueComment {
    pub id: u64,
    pub body: String,
    pub user: GitHubUser,
    pub created_at: String,
}

pub(crate) fn parse_paginated<T: serde::de::DeserializeOwned>(stdout: &str) -> Result<Vec<T>> {
    let mut out = Vec::new();
    for batch in serde_json::Deserializer::from_str(stdout).into_iter::<Vec<T>>() {
        out.extend(batch.context("Failed to parse paginated gh api output")?);
    }
    Ok(out)
}

impl CliGitHub {
    pub(crate) fn pr_comments(
        &self,
        owner: &str,
        repo: &str,
        pr: u64,
        repo_root: &str,
    ) -> Result<Vec<GitHubComment>, GhError> {
        let path = format!("repos/{owner}/{repo}/pulls/{pr}/comments?per_page=100");
        let output = self.run_gh_args(&["api", &path, "--paginate"], Some(repo_root))?;
        let stdout = String::from_utf8_lossy(&output.body);
        parse_paginated(&stdout).map_err(GhError::from)
    }
}

#[derive(Debug, Clone, Copy)]
pub struct NewLineComment<'a> {
    pub path: &'a str,
    pub line_start: usize,
    pub line_end: Option<usize>,
    pub body: &'a str,
    pub side: &'a str,
}

impl CliGitHub {
    pub(crate) fn pr_head_oid(
        &self,
        owner: &str,
        repo: &str,
        pr: u64,
        repo_root: Option<&str>,
    ) -> Result<String, GhError> {
        let Some(repo_root) = repo_root else {
            return self.pr_head_oid_remote(owner, repo, pr);
        };
        let out = self.run_gh_args(
            &[
                "pr",
                "view",
                &pr.to_string(),
                "--json",
                "headRefOid",
                "--jq",
                ".headRefOid",
            ],
            Some(repo_root),
        )?;
        let commit_id = String::from_utf8_lossy(&out.body).trim().to_string();
        if commit_id.is_empty() {
            return Err(GhError::Local {
                message: "Failed to get HEAD SHA from gh pr view: empty output".to_string(),
            });
        }
        Ok(commit_id)
    }

    pub(crate) fn post_line_comment(
        &self,
        owner: &str,
        repo: &str,
        pr: u64,
        comment: NewLineComment<'_>,
        commit_id: &str,
        repo_root: Option<&str>,
    ) -> Result<CreatedComment, GhError> {
        let NewLineComment {
            path,
            line_start,
            line_end,
            body,
            side,
        } = comment;
        let entry = review_batch_entry(path, line_start, line_end, Some(side), body)
            .map_err(|message| GhError::Local { message })?;
        let mut payload = review_comment_json(&entry);
        payload["commit_id"] = serde_json::json!(commit_id);
        let path = format!("repos/{owner}/{repo}/pulls/{pr}/comments");
        let output = self.send_json("POST", &path, &payload, repo_root)?;
        let stdout = String::from_utf8_lossy(&output.body);
        let resp: CreateCommentResponse =
            serde_json::from_str(&stdout).map_err(|error| GhError::Local {
                message: format!("Failed to parse create comment response: {error}"),
            })?;
        Ok(resp.into_created())
    }
}

impl CliGitHub {
    pub(crate) fn post_reply(
        &self,
        owner: &str,
        repo: &str,
        pr: u64,
        in_reply_to: u64,
        body: &str,
        repo_root: Option<&str>,
    ) -> Result<CreatedComment, GhError> {
        let path = format!("repos/{owner}/{repo}/pulls/{pr}/comments");
        let payload = serde_json::json!({ "body": body, "in_reply_to": in_reply_to });
        let output = self.send_json("POST", &path, &payload, repo_root)?;
        let stdout = String::from_utf8_lossy(&output.body);
        let resp: CreateCommentResponse =
            serde_json::from_str(&stdout).map_err(|error| GhError::Local {
                message: format!("Failed to parse reply response: {error}"),
            })?;
        Ok(resp.into_created())
    }

    pub(crate) fn post_general(
        &self,
        owner: &str,
        repo: &str,
        pr: u64,
        body: &str,
        repo_root: Option<&str>,
    ) -> Result<CreatedComment, GhError> {
        let path = format!("repos/{owner}/{repo}/issues/{pr}/comments");
        let payload = serde_json::json!({ "body": body });
        let output = self.send_json("POST", &path, &payload, repo_root)?;
        let stdout = String::from_utf8_lossy(&output.body);
        let resp: CreateCommentResponse =
            serde_json::from_str(&stdout).map_err(|error| GhError::Local {
                message: format!("Failed to parse general comment response: {error}"),
            })?;
        Ok(resp.into_created())
    }

    pub(crate) fn update_issue_comment(
        &self,
        owner: &str,
        repo: &str,
        comment_id: u64,
        body: &str,
    ) -> Result<(), GhError> {
        let path = format!("repos/{owner}/{repo}/issues/comments/{comment_id}");
        self.send_json("PATCH", &path, &serde_json::json!({ "body": body }), None)
            .map(|_| ())
    }

    pub(crate) fn delete_issue_comment(
        &self,
        owner: &str,
        repo: &str,
        comment_id: u64,
    ) -> Result<(), GhError> {
        let path = format!("repos/{owner}/{repo}/issues/comments/{comment_id}");
        match self.run_gh_args(&["api", "-X", "DELETE", &path], None) {
            Ok(_) | Err(GhError::NotFound { .. }) => Ok(()),
            Err(error) => Err(error),
        }
    }

    pub(crate) fn issue_comments(
        &self,
        owner: &str,
        repo: &str,
        pr: u64,
        repo_root: Option<&str>,
    ) -> Result<Vec<IssueComment>, GhError> {
        let path = format!("repos/{owner}/{repo}/issues/{pr}/comments?per_page=100");
        let output = self.run_gh_args(&["api", &path, "--paginate"], repo_root)?;
        parse_paginated(&String::from_utf8_lossy(&output.body)).map_err(GhError::from)
    }
}

impl CliGitHub {
    pub(crate) fn push_comment(
        &self,
        owner: &str,
        repo: &str,
        pr: u64,
        comment: NewLineComment<'_>,
        repo_root: &str,
    ) -> Result<u64, GhError> {
        let commit_id = self.pr_head_oid(owner, repo, pr, Some(repo_root))?;
        Ok(self
            .post_line_comment(owner, repo, pr, comment, &commit_id, Some(repo_root))?
            .id)
    }

    pub(crate) fn reply_comment(
        &self,
        owner: &str,
        repo: &str,
        pr: u64,
        in_reply_to: u64,
        body: &str,
        repo_root: &str,
    ) -> Result<u64, GhError> {
        Ok(self
            .post_reply(owner, repo, pr, in_reply_to, body, Some(repo_root))?
            .id)
    }

    pub(crate) fn update_review_comment(
        &self,
        owner: &str,
        repo: &str,
        comment_id: u64,
        body: &str,
        repo_root: &str,
    ) -> Result<(), GhError> {
        let path = format!("repos/{owner}/{repo}/pulls/comments/{comment_id}");
        let payload = serde_json::json!({ "body": body });
        self.send_json("PATCH", &path, &payload, Some(repo_root))
            .map(|_| ())
    }

    pub(crate) fn delete_comment(
        &self,
        owner: &str,
        repo: &str,
        comment_id: u64,
        repo_root: &str,
    ) -> Result<(), GhError> {
        let path = format!("repos/{owner}/{repo}/pulls/comments/{comment_id}");
        match self.run_gh_args(&["api", "-X", "DELETE", &path], Some(repo_root)) {
            Ok(_) => Ok(()),
            Err(GhError::NotFound { .. }) => Ok(()),
            Err(error) => Err(error),
        }
    }
}

impl CliGitHub {
    pub(crate) fn pr_comments_remote(
        &self,
        owner: &str,
        repo: &str,
        pr: u64,
    ) -> Result<Vec<GitHubComment>, GhError> {
        let path = format!("repos/{owner}/{repo}/pulls/{pr}/comments?per_page=100");
        let output = self.run_gh_args(&["api", &path, "--paginate"], None)?;
        parse_paginated(&String::from_utf8_lossy(&output.body)).map_err(GhError::from)
    }
}

#[derive(Debug, Deserialize)]
struct ReviewThreadsResponse {
    data: ReviewThreadsData,
}

#[derive(Debug, Deserialize)]
struct ReviewThreadsData {
    repository: ReviewThreadsRepo,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ReviewThreadsRepo {
    pull_request: ReviewThreadsPr,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ReviewThreadsPr {
    review_threads: ReviewThreadsConnection,
}

#[derive(Debug, Deserialize)]
struct ReviewThreadsConnection {
    nodes: Vec<ReviewThread>,
    #[serde(default)]
    #[serde(rename = "pageInfo")]
    page_info: Option<GraphQlPageInfo>,
}

#[derive(Debug, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct GraphQlPageInfo {
    #[serde(default)]
    has_next_page: bool,
    #[serde(default)]
    end_cursor: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ReviewThread {
    is_resolved: bool,
    is_outdated: bool,
    comments: ReviewThreadComments,
}

#[derive(Debug, Deserialize)]
struct ReviewThreadComments {
    nodes: Vec<ReviewThreadComment>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ReviewThreadComment {
    #[serde(default, deserialize_with = "full_database_id")]
    full_database_id: Option<u64>,
    #[serde(default)]
    reaction_groups: Vec<ThreadReactionGroup>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ThreadReactionGroup {
    content: String,
    #[serde(default)]
    viewer_has_reacted: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ReviewThreadState {
    pub resolved: bool,
    pub outdated: bool,
    pub viewer_up: bool,
    pub viewer_down: bool,
}

pub(crate) const THREAD_STATES_QUERY: &str = "query($owner:String!,$name:String!,$pr:Int!,$after:String){repository(owner:$owner,name:$name){pullRequest(number:$pr){reviewThreads(first:100,after:$after){pageInfo{hasNextPage endCursor} nodes{isResolved isOutdated comments(first:100){nodes{fullDatabaseId reactionGroups{content viewerHasReacted}}}}}}}}";

const MAX_THREAD_PAGES: usize = 10;

impl CliGitHub {
    pub(crate) fn review_threads(
        &self,
        owner: &str,
        repo: &str,
        pr: u64,
        repo_root: &str,
    ) -> Result<HashMap<u64, ReviewThreadState>, GhError> {
        self.review_threads_in(owner, repo, pr, Some(repo_root))
    }

    pub(crate) fn review_threads_remote(
        &self,
        owner: &str,
        repo: &str,
        pr: u64,
    ) -> Result<HashMap<u64, ReviewThreadState>, GhError> {
        self.review_threads_in(owner, repo, pr, None)
    }

    fn review_threads_in(
        &self,
        owner: &str,
        repo: &str,
        pr: u64,
        dir: Option<&str>,
    ) -> Result<HashMap<u64, ReviewThreadState>, GhError> {
        let pr = pr.to_string();
        let mut states = HashMap::new();
        let mut cursor: Option<String> = None;
        for _ in 0..MAX_THREAD_PAGES {
            let mut strings = vec![("owner", owner), ("name", repo)];
            if let Some(after) = &cursor {
                strings.push(("after", after));
            }
            let args = graphql_args(THREAD_STATES_QUERY, &strings, &[("pr", &pr)]);
            let json = self.gh_ok(&args, dir)?;
            let (page, next) = parse_review_threads_response(&json)?;
            states.extend(page);
            cursor = next;
            if cursor.is_none() {
                break;
            }
        }
        Ok(states)
    }
}

pub(crate) fn run_parallel<A, B>(
    left: impl FnOnce() -> A + Send,
    right: impl FnOnce() -> B + Send,
) -> (A, B)
where
    A: Send,
    B: Send,
{
    std::thread::scope(|s| {
        let left_h = s.spawn(left);
        let right_h = s.spawn(right);
        (
            left_h
                .join()
                .unwrap_or_else(|_| panic!("left parallel task panicked")),
            right_h
                .join()
                .unwrap_or_else(|_| panic!("right parallel task panicked")),
        )
    })
}

#[derive(Debug, Clone)]
pub struct PrCommentBundle {
    pub comments: Vec<GitHubComment>,
    pub threads: HashMap<u64, ReviewThreadState>,
}

impl CliGitHub {
    pub(crate) fn fetch_pr_comment_bundle(
        &self,
        owner: &str,
        repo: &str,
        pr: u64,
        repo_root: Option<&str>,
    ) -> Result<PrCommentBundle, GhError> {
        let (comments, threads) = run_parallel(
            || match repo_root {
                Some(root) => self.pr_comments(owner, repo, pr, root),
                None => self.pr_comments_remote(owner, repo, pr),
            },
            || match repo_root {
                Some(root) => self.review_threads(owner, repo, pr, root),
                None => self.review_threads_remote(owner, repo, pr),
            },
        );
        Ok(PrCommentBundle {
            comments: comments?,
            threads: threads?,
        })
    }

    pub(crate) fn pr_comment_bundle_cached(
        &self,
        owner: &str,
        repo: &str,
        pr: u64,
        repo_root: Option<&str>,
    ) -> Result<Arc<PrCommentBundle>, GhError> {
        let key = (owner.to_ascii_lowercase(), repo.to_ascii_lowercase(), pr);
        self.cache().pr_comments.get_or_fetch(key, || {
            self.fetch_pr_comment_bundle(owner, repo, pr, repo_root)
                .map(Arc::new)
        })
    }

    pub(crate) fn invalidate_comments(&self) {
        self.cache().pr_comments.clear();
    }
}

pub fn fetch_pr_comment_bundle(
    owner: &str,
    repo: &str,
    pr: u64,
    repo_root: Option<&str>,
) -> Result<PrCommentBundle> {
    default_handle()
        .fetch_pr_comment_bundle(owner, repo, pr, repo_root)
        .map_err(anyhow::Error::from)
}

pub fn gh_pr_comment_bundle_cached(
    owner: &str,
    repo: &str,
    pr: u64,
    repo_root: Option<&str>,
) -> Result<Arc<PrCommentBundle>> {
    default_handle()
        .pr_comment_bundle_cached(owner, repo, pr, repo_root)
        .map_err(anyhow::Error::from)
}

type ThreadPage = (HashMap<u64, ReviewThreadState>, Option<String>);

pub(crate) fn parse_review_threads_response(json: &str) -> Result<ThreadPage, GhError> {
    let response: ReviewThreadsResponse =
        serde_json::from_str(json).map_err(|error| GhError::Local {
            message: format!("invalid review threads JSON: {error}"),
        })?;
    let threads = response.data.repository.pull_request.review_threads;
    let mut states = HashMap::new();
    for thread in &threads.nodes {
        for comment in &thread.comments.nodes {
            if let Some(id) = comment.full_database_id {
                let viewer = |content: &str| {
                    comment
                        .reaction_groups
                        .iter()
                        .any(|group| group.content == content && group.viewer_has_reacted)
                };
                states.insert(
                    id,
                    ReviewThreadState {
                        resolved: thread.is_resolved,
                        outdated: thread.is_outdated,
                        viewer_up: viewer("THUMBS_UP"),
                        viewer_down: viewer("THUMBS_DOWN"),
                    },
                );
            }
        }
    }
    let next = threads
        .page_info
        .filter(|page| page.has_next_page)
        .and_then(|page| page.end_cursor)
        .filter(|cursor| !cursor.is_empty());
    Ok((states, next))
}

impl CliGitHub {
    pub(crate) fn push_comment_remote(
        &self,
        owner: &str,
        repo: &str,
        pr: u64,
        comment: NewLineComment<'_>,
    ) -> Result<u64, GhError> {
        let commit_id = self.pr_head_oid(owner, repo, pr, None)?;
        Ok(self
            .post_line_comment(owner, repo, pr, comment, &commit_id, None)?
            .id)
    }

    pub(crate) fn general_comment(
        &self,
        owner: &str,
        repo: &str,
        pr: u64,
        body: &str,
        repo_root: &str,
    ) -> Result<u64, GhError> {
        Ok(self
            .post_general(owner, repo, pr, body, Some(repo_root))?
            .id)
    }

    pub(crate) fn general_comment_remote(
        &self,
        owner: &str,
        repo: &str,
        pr: u64,
        body: &str,
    ) -> Result<u64, GhError> {
        Ok(self.post_general(owner, repo, pr, body, None)?.id)
    }
}

pub fn gh_pr_push_comment_remote(
    owner: &str,
    repo: &str,
    pr: u64,
    comment: NewLineComment<'_>,
) -> Result<u64> {
    default_handle()
        .push_comment_remote(owner, repo, pr, comment)
        .map_err(|error| with_prefix("Failed to push comment", error))
}

pub fn gh_pr_general_comment(
    owner: &str,
    repo: &str,
    pr: u64,
    body: &str,
    repo_root: &str,
) -> Result<u64> {
    default_handle()
        .general_comment(owner, repo, pr, body, repo_root)
        .map_err(|error| with_prefix("Failed to post general comment", error))
}

pub fn gh_pr_general_comment_remote(owner: &str, repo: &str, pr: u64, body: &str) -> Result<u64> {
    default_handle()
        .general_comment_remote(owner, repo, pr, body)
        .map_err(|error| with_prefix("Failed to post general comment", error))
}

pub fn gh_pr_reply_comment_remote(
    owner: &str,
    repo: &str,
    pr: u64,
    in_reply_to: u64,
    body: &str,
) -> Result<u64> {
    default_handle()
        .reply_comment_remote(owner, repo, pr, in_reply_to, body)
        .map_err(|error| with_prefix("Failed to push reply", error))
}

impl CliGitHub {
    pub(crate) fn reply_comment_remote(
        &self,
        owner: &str,
        repo: &str,
        pr: u64,
        in_reply_to: u64,
        body: &str,
    ) -> Result<u64, GhError> {
        Ok(self
            .post_reply(owner, repo, pr, in_reply_to, body, None)?
            .id)
    }
}

pub fn gh_pr_comments(
    owner: &str,
    repo: &str,
    pr: u64,
    repo_root: &str,
) -> Result<Vec<GitHubComment>> {
    default_handle()
        .pr_comments(owner, repo, pr, repo_root)
        .map_err(|error| with_prefix("Failed to fetch PR comments", error))
}

pub fn gh_pr_comments_remote(owner: &str, repo: &str, pr: u64) -> Result<Vec<GitHubComment>> {
    default_handle()
        .pr_comments_remote(owner, repo, pr)
        .map_err(|error| with_prefix("Failed to fetch PR comments", error))
}

pub fn gh_pr_review_threads(
    owner: &str,
    repo: &str,
    pr: u64,
    repo_root: &str,
) -> Result<HashMap<u64, ReviewThreadState>> {
    default_handle()
        .review_threads(owner, repo, pr, repo_root)
        .map_err(anyhow::Error::from)
}

pub fn gh_pr_review_threads_remote(
    owner: &str,
    repo: &str,
    pr: u64,
) -> Result<HashMap<u64, ReviewThreadState>> {
    default_handle()
        .review_threads_remote(owner, repo, pr)
        .map_err(anyhow::Error::from)
}

pub fn gh_pr_head_oid(owner: &str, repo: &str, pr: u64, repo_root: Option<&str>) -> Result<String> {
    default_handle()
        .pr_head_oid(owner, repo, pr, repo_root)
        .map_err(|error| with_prefix("Failed to get HEAD SHA from gh pr view", error))
}

pub fn gh_pr_post_line_comment(
    owner: &str,
    repo: &str,
    pr: u64,
    comment: NewLineComment<'_>,
    commit_id: &str,
    repo_root: Option<&str>,
) -> Result<CreatedComment> {
    default_handle()
        .post_line_comment(owner, repo, pr, comment, commit_id, repo_root)
        .map_err(|error| with_prefix("Failed to push comment", error))
}

pub fn gh_pr_post_reply(
    owner: &str,
    repo: &str,
    pr: u64,
    in_reply_to: u64,
    body: &str,
    repo_root: Option<&str>,
) -> Result<CreatedComment> {
    default_handle()
        .post_reply(owner, repo, pr, in_reply_to, body, repo_root)
        .map_err(|error| with_prefix("Failed to push reply", error))
}

pub fn gh_pr_post_general(
    owner: &str,
    repo: &str,
    pr: u64,
    body: &str,
    repo_root: Option<&str>,
) -> Result<CreatedComment> {
    default_handle()
        .post_general(owner, repo, pr, body, repo_root)
        .map_err(|error| with_prefix("Failed to post general comment", error))
}

pub fn gh_pr_issue_comments(
    owner: &str,
    repo: &str,
    pr: u64,
    repo_root: Option<&str>,
) -> Result<Vec<IssueComment>> {
    default_handle()
        .issue_comments(owner, repo, pr, repo_root)
        .map_err(|error| with_prefix("Failed to fetch PR issue comments", error))
}

pub fn gh_pr_push_comment(
    owner: &str,
    repo: &str,
    pr: u64,
    comment: NewLineComment<'_>,
    repo_root: &str,
) -> Result<u64> {
    default_handle()
        .push_comment(owner, repo, pr, comment, repo_root)
        .map_err(|error| with_prefix("Failed to push comment", error))
}

pub fn gh_pr_reply_comment(
    owner: &str,
    repo: &str,
    pr: u64,
    in_reply_to: u64,
    body: &str,
    repo_root: &str,
) -> Result<u64> {
    default_handle()
        .reply_comment(owner, repo, pr, in_reply_to, body, repo_root)
        .map_err(|error| with_prefix("Failed to push reply", error))
}

pub fn gh_pr_update_review_comment(
    owner: &str,
    repo: &str,
    comment_id: u64,
    body: &str,
    repo_root: &str,
) -> Result<()> {
    default_handle()
        .update_review_comment(owner, repo, comment_id, body, repo_root)
        .map_err(|error| with_prefix("Failed to update comment", error))
}

pub fn gh_pr_delete_comment(
    owner: &str,
    repo: &str,
    comment_id: u64,
    repo_root: &str,
) -> Result<()> {
    default_handle()
        .delete_comment(owner, repo, comment_id, repo_root)
        .map_err(|error| with_prefix("Failed to delete comment", error))
}

pub fn summarize_thread_addressing_from_graphql(
    json: &str,
) -> crate::types::ThreadAddressingSummary {
    let Ok(response) = serde_json::from_str::<ReviewThreadsResponse>(json) else {
        return crate::types::ThreadAddressingSummary::default();
    };
    let flags: Vec<(bool, bool)> = response
        .data
        .repository
        .pull_request
        .review_threads
        .nodes
        .iter()
        .map(|t| (t.is_resolved, t.is_outdated))
        .collect();
    crate::types::ThreadAddressingSummary::from_thread_flags(&flags)
}

impl CliGitHub {
    pub(crate) fn pr_thread_addressing_remote(
        &self,
        owner: &str,
        repo: &str,
        pr: u64,
    ) -> Result<crate::types::ThreadAddressingSummary, GhError> {
        const PAGE_SIZE: u32 = 100;
        const MAX_PAGES: u32 = 10;

        let mut flags: Vec<(bool, bool)> = Vec::new();
        let mut cursor: Option<String> = None;
        let mut truncated = false;

        for page in 0..MAX_PAGES {
            let after_arg = match &cursor {
                Some(c) => format!(r#", after: "{}""#, c.replace('"', "")),
                None => String::new(),
            };
            let query = format!(
                r#"query {{ repository(owner: "{}", name: "{}") {{ pullRequest(number: {}) {{ reviewThreads(first: {}{}) {{ pageInfo {{ hasNextPage endCursor }} nodes {{ isResolved isOutdated comments(first: 1) {{ nodes {{ databaseId }} }} }} }} }} }} }}"#,
                owner, repo, pr, PAGE_SIZE, after_arg
            );
            let out = match self
                .run_gh_args(&["api", "graphql", "-f", &format!("query={query}")], None)
            {
                Ok(out) => out,
                Err(error)
                    if matches!(
                        error,
                        GhError::NotInstalled | GhError::Timeout | GhError::Tool { status: -1, .. }
                    ) =>
                {
                    return Err(error);
                }
                Err(_) => {
                    if page == 0 {
                        return Ok(crate::types::ThreadAddressingSummary::default());
                    }
                    truncated = true;
                    break;
                }
            };
            let json = String::from_utf8_lossy(&out.body);
            let Ok(response) = serde_json::from_str::<ReviewThreadsResponse>(&json) else {
                if page == 0 {
                    return Ok(crate::types::ThreadAddressingSummary::default());
                }
                truncated = true;
                break;
            };
            let conn = response.data.repository.pull_request.review_threads;
            for t in &conn.nodes {
                flags.push((t.is_resolved, t.is_outdated));
            }
            let page_info = conn.page_info.unwrap_or_default();
            if !page_info.has_next_page {
                break;
            }
            if page + 1 >= MAX_PAGES {
                truncated = true;
                break;
            }
            cursor = page_info.end_cursor;
            if cursor.as_ref().map(|s| s.is_empty()).unwrap_or(true) {
                truncated = true;
                break;
            }
        }

        Ok(crate::types::ThreadAddressingSummary::from_thread_flags_truncated(&flags, truncated))
    }
}

pub fn gh_pr_thread_addressing_remote(
    owner: &str,
    repo: &str,
    pr: u64,
) -> Result<crate::types::ThreadAddressingSummary> {
    default_handle()
        .pr_thread_addressing_remote(owner, repo, pr)
        .map_err(anyhow::Error::from)
}
