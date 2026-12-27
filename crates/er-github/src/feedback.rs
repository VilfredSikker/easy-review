use serde::{Deserialize, Deserializer};
use std::borrow::Cow;
use std::time::Duration;

use crate::cli::graphql_args;
use crate::{CliGitHub, GhError};

pub(crate) const PR_LIST_QUERY: &str = "query($owner:String!,$name:String!,$after:String){repository(owner:$owner,name:$name){pullRequests(states:[MERGED,CLOSED],first:50,after:$after,orderBy:{field:UPDATED_AT,direction:DESC}){pageInfo{hasNextPage endCursor} nodes{number state mergedAt closedAt author{__typename login} headRefOid mergeCommit{oid} reviewThreads{totalCount}}}} rateLimit{cost remaining resetAt}}";

macro_rules! pr_threads {
    () => {
        "query($owner:String!,$name:String!,$pr:Int!,$after:String){repository(owner:$owner,name:$name){pullRequest(number:$pr){reviewThreads(first:50,after:$after){pageInfo{hasNextPage endCursor} nodes{isResolved isOutdated resolvedBy{login} path line originalLine diffSide comments(first:10){nodes{id fullDatabaseId author{__typename login} authorAssociation createdAt body replyTo{fullDatabaseId} reactionGroups{content viewerHasReacted reactors{totalCount}}}}}}"
    };
}

pub(crate) const PR_FEEDBACK_QUERY: &str = concat!(
    pr_threads!(),
    " reviews(last:30){nodes{state author{__typename login} authorAssociation}} comments(last:30){nodes{id fullDatabaseId author{__typename login} authorAssociation createdAt body reactionGroups{content viewerHasReacted reactors{totalCount}}}}}} rateLimit{cost remaining resetAt}}"
);

pub(crate) const PR_THREADS_QUERY: &str =
    concat!(pr_threads!(), "}} rateLimit{cost remaining resetAt}}");

pub(crate) const REACTORS_QUERY: &str = "query($ids:[ID!]!){nodes(ids:$ids){... on PullRequestReviewComment{fullDatabaseId up:reactions(first:20,content:THUMBS_UP){totalCount nodes{user{login}}} down:reactions(first:20,content:THUMBS_DOWN){totalCount nodes{user{login}}}}} rateLimit{cost remaining resetAt}}";

pub const MAX_FEEDBACK_THREAD_PAGES: usize = 4;
const REACTOR_BATCH: usize = 50;
const MAX_FEEDBACK_BYTES: usize = 4 * 1024 * 1024;
const FEEDBACK_TIMEOUT: Duration = Duration::from_secs(60);

pub(crate) fn smaller_page(query: &str) -> String {
    query.replacen("first:50", "first:20", 1)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeedbackPr {
    pub number: u64,
    pub state: String,
    pub merged_at: Option<String>,
    pub closed_at: Option<String>,
    pub author: Option<String>,
    pub head_oid: String,
    pub merge_commit_oid: Option<String>,
    pub review_threads: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PrFeedback {
    pub threads: Vec<FeedbackThread>,
    pub reviews: Vec<FeedbackReview>,
    pub comments: Vec<FeedbackComment>,
    pub truncated: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FeedbackThread {
    pub resolved: bool,
    pub outdated: bool,
    pub resolved_by: Option<String>,
    pub path: String,
    pub line: Option<usize>,
    pub original_line: Option<usize>,
    pub side: String,
    pub comments: Vec<FeedbackComment>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FeedbackComment {
    pub node_id: String,
    pub id: Option<u64>,
    pub author: Option<String>,
    pub author_is_bot: bool,
    pub author_association: String,
    pub created_at: String,
    pub body: String,
    pub reply_to: Option<u64>,
    pub votes_up: u32,
    pub votes_down: u32,
    pub viewer_up: bool,
    pub viewer_down: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeedbackReview {
    pub state: String,
    pub author: Option<String>,
    pub author_is_bot: bool,
    pub author_association: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Vote {
    Up,
    Down,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Voter {
    pub login: String,
    pub vote: Vote,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommentVoters {
    pub id: u64,
    pub voters: Vec<Voter>,
    pub truncated: bool,
}

pub(crate) fn full_database_id<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<u64>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum BigInt {
        Number(u64),
        Text(String),
    }
    match Option::<BigInt>::deserialize(deserializer)? {
        None => Ok(None),
        Some(BigInt::Number(id)) => Ok(Some(id)),
        Some(BigInt::Text(text)) => text.parse().map(Some).map_err(serde::de::Error::custom),
    }
}

#[derive(Deserialize)]
struct Root<T> {
    data: T,
}

#[derive(Deserialize)]
struct RepositoryData<T> {
    repository: T,
}

#[derive(Deserialize)]
struct Nodes<T> {
    #[serde(default = "Vec::new")]
    nodes: Vec<Option<T>>,
}

impl<T> Nodes<T> {
    fn into_vec<U: From<T>>(self) -> Vec<U> {
        self.nodes.into_iter().flatten().map(U::from).collect()
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Page<T> {
    page_info: PageInfo,
    #[serde(default = "Vec::new")]
    nodes: Vec<Option<T>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PageInfo {
    #[serde(default)]
    has_next_page: bool,
    #[serde(default)]
    end_cursor: Option<String>,
}

impl PageInfo {
    fn next_after(&self, current: Option<&str>) -> Option<String> {
        self.end_cursor
            .clone()
            .filter(|cursor| self.has_next_page && !cursor.is_empty())
            .filter(|cursor| current != Some(cursor.as_str()))
    }
}

#[derive(Deserialize)]
struct RawActor {
    #[serde(default, rename = "__typename")]
    kind: String,
    #[serde(default)]
    login: String,
}

fn actor(raw: Option<RawActor>) -> (Option<String>, bool) {
    match raw.filter(|raw| !raw.login.is_empty()) {
        Some(raw) if raw.kind == "Bot" => (Some(format!("{}[bot]", raw.login)), true),
        Some(raw) => (Some(raw.login), false),
        None => (None, false),
    }
}

#[derive(Deserialize)]
struct PrListRepo {
    #[serde(rename = "pullRequests")]
    pull_requests: Page<RawPr>,
}

#[derive(Deserialize)]
struct Oid {
    oid: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Count {
    total_count: u64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawPr {
    number: u64,
    state: String,
    merged_at: Option<String>,
    closed_at: Option<String>,
    author: Option<RawActor>,
    #[serde(default)]
    head_ref_oid: String,
    merge_commit: Option<Oid>,
    review_threads: Count,
}

impl From<RawPr> for FeedbackPr {
    fn from(raw: RawPr) -> Self {
        Self {
            number: raw.number,
            state: raw.state,
            merged_at: raw.merged_at,
            closed_at: raw.closed_at,
            author: actor(raw.author).0,
            head_oid: raw.head_ref_oid,
            merge_commit_oid: raw.merge_commit.map(|commit| commit.oid),
            review_threads: raw.review_threads.total_count,
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FeedbackRepo {
    pull_request: Option<RawFeedback>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawFeedback {
    review_threads: Page<RawThread>,
    reviews: Option<Nodes<RawReview>>,
    comments: Option<Nodes<RawComment>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawThread {
    is_resolved: bool,
    is_outdated: bool,
    resolved_by: Option<RawActor>,
    #[serde(default)]
    path: String,
    line: Option<usize>,
    original_line: Option<usize>,
    #[serde(default)]
    diff_side: String,
    comments: Nodes<RawComment>,
}

impl From<RawThread> for FeedbackThread {
    fn from(raw: RawThread) -> Self {
        Self {
            resolved: raw.is_resolved,
            outdated: raw.is_outdated,
            resolved_by: raw.resolved_by.map(|by| by.login),
            path: raw.path,
            line: raw.line,
            original_line: raw.original_line,
            side: raw.diff_side,
            comments: raw.comments.into_vec(),
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ReplyTo {
    #[serde(default, deserialize_with = "full_database_id")]
    full_database_id: Option<u64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ReactionGroup {
    content: String,
    #[serde(default)]
    viewer_has_reacted: bool,
    reactors: Count,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawComment {
    id: String,
    #[serde(default, deserialize_with = "full_database_id")]
    full_database_id: Option<u64>,
    author: Option<RawActor>,
    #[serde(default)]
    author_association: String,
    #[serde(default)]
    created_at: String,
    #[serde(default)]
    body: String,
    #[serde(default)]
    reply_to: Option<ReplyTo>,
    #[serde(default)]
    reaction_groups: Vec<ReactionGroup>,
}

impl From<RawComment> for FeedbackComment {
    fn from(raw: RawComment) -> Self {
        let (author, author_is_bot) = actor(raw.author);
        let group = |content: &str| raw.reaction_groups.iter().find(|g| g.content == content);
        let count = |content: &str| {
            group(content).map_or(0, |g| {
                u32::try_from(g.reactors.total_count).unwrap_or(u32::MAX)
            })
        };
        let viewer = |content: &str| group(content).is_some_and(|g| g.viewer_has_reacted);
        Self {
            node_id: raw.id,
            id: raw.full_database_id,
            author,
            author_is_bot,
            author_association: raw.author_association,
            created_at: raw.created_at,
            body: raw.body,
            reply_to: raw.reply_to.and_then(|to| to.full_database_id),
            votes_up: count("THUMBS_UP"),
            votes_down: count("THUMBS_DOWN"),
            viewer_up: viewer("THUMBS_UP"),
            viewer_down: viewer("THUMBS_DOWN"),
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawReview {
    state: String,
    author: Option<RawActor>,
    #[serde(default)]
    author_association: String,
}

impl From<RawReview> for FeedbackReview {
    fn from(raw: RawReview) -> Self {
        let (author, author_is_bot) = actor(raw.author);
        Self {
            state: raw.state,
            author,
            author_is_bot,
            author_association: raw.author_association,
        }
    }
}

#[derive(Deserialize)]
struct ReactorsData {
    #[serde(default = "Vec::new")]
    nodes: Vec<Option<RawReacted>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawReacted {
    #[serde(default, deserialize_with = "full_database_id")]
    full_database_id: Option<u64>,
    up: Option<VoteList>,
    down: Option<VoteList>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct VoteList {
    total_count: u64,
    #[serde(default = "Vec::new")]
    nodes: Vec<Option<RawVote>>,
}

#[derive(Deserialize)]
struct RawVote {
    user: Option<RawActor>,
}

fn parse<T: serde::de::DeserializeOwned>(json: &str, what: &str) -> Result<T, GhError> {
    serde_json::from_str::<Root<T>>(json)
        .map(|root| root.data)
        .map_err(|error| GhError::Local {
            message: format!("invalid {what} JSON: {error}"),
        })
}

impl CliGitHub {
    fn feedback_call(
        &self,
        label: &str,
        query: &str,
        strings: &[(&str, &str)],
        typed: &[(&str, &str)],
    ) -> Result<String, GhError> {
        let args = graphql_args(query, strings, typed);
        let output = self.run_gh_timed(&args, None, Some(MAX_FEEDBACK_BYTES), FEEDBACK_TIMEOUT)?;
        let json = String::from_utf8_lossy(&output.body).into_owned();
        crate::lookup::log_query_cost(label, &json);
        Ok(json)
    }

    pub(crate) fn pr_list(
        &self,
        owner: &str,
        repo: &str,
        limit: usize,
    ) -> Result<Vec<FeedbackPr>, GhError> {
        let mut prs: Vec<FeedbackPr> = Vec::new();
        let mut cursor: Option<String> = None;
        while prs.len() < limit {
            let mut strings = vec![("owner", owner), ("name", repo)];
            if let Some(after) = &cursor {
                strings.push(("after", after));
            }
            let json = self.feedback_call("feedback PR list", PR_LIST_QUERY, &strings, &[])?;
            let data: RepositoryData<PrListRepo> = parse(&json, "PR list")?;
            let page = data.repository.pull_requests;
            let next = page.page_info.next_after(cursor.as_deref());
            let before = prs.len();
            prs.extend(page.nodes.into_iter().flatten().map(FeedbackPr::from));
            if prs.len() == before || next.is_none() {
                break;
            }
            cursor = next;
        }
        prs.truncate(limit);
        Ok(prs)
    }

    pub(crate) fn pr_feedback(
        &self,
        owner: &str,
        repo: &str,
        number: u64,
    ) -> Result<PrFeedback, GhError> {
        let number = number.to_string();
        let mut small = false;
        let mut feedback = PrFeedback::default();
        let mut cursor: Option<String> = None;
        for page in 0..MAX_FEEDBACK_THREAD_PAGES {
            let mut strings = vec![("owner", owner), ("name", repo)];
            if let Some(after) = &cursor {
                strings.push(("after", after));
            }
            let typed = [("pr", number.as_str())];
            let full = if page == 0 {
                PR_FEEDBACK_QUERY
            } else {
                PR_THREADS_QUERY
            };
            let ask = |small: bool| {
                let query = if small {
                    Cow::Owned(smaller_page(full))
                } else {
                    Cow::Borrowed(full)
                };
                self.feedback_call("PR feedback", &query, &strings, &typed)
            };
            let json = match ask(small) {
                Err(GhError::TooLarge { .. }) if !small => {
                    small = true;
                    ask(small)?
                }
                answer => answer?,
            };
            let data: RepositoryData<FeedbackRepo> = parse(&json, "PR feedback")?;
            let Some(pull_request) = data.repository.pull_request else {
                return Err(GhError::NotFound {
                    message: format!("pull request {number} not found"),
                });
            };
            if let Some(reviews) = pull_request.reviews {
                feedback.reviews = reviews.into_vec();
            }
            if let Some(comments) = pull_request.comments {
                feedback.comments = comments.into_vec();
            }
            let threads = pull_request.review_threads;
            let has_more = threads.page_info.has_next_page;
            let next = threads.page_info.next_after(cursor.as_deref());
            feedback.threads.extend(
                threads
                    .nodes
                    .into_iter()
                    .flatten()
                    .map(FeedbackThread::from),
            );
            feedback.truncated = has_more;
            if next.is_none() {
                break;
            }
            cursor = next;
        }
        Ok(feedback)
    }

    pub(crate) fn reactors(&self, node_ids: &[String]) -> Result<Vec<CommentVoters>, GhError> {
        let mut out = Vec::new();
        for batch in node_ids.chunks(REACTOR_BATCH) {
            let ids: Vec<(&str, &str)> = batch.iter().map(|id| ("ids[]", id.as_str())).collect();
            let json = self.feedback_call("comment voters", REACTORS_QUERY, &ids, &[])?;
            let data: ReactorsData = parse(&json, "reactors")?;
            out.extend(data.nodes.into_iter().flatten().filter_map(reacted));
        }
        Ok(out)
    }
}

fn reacted(raw: RawReacted) -> Option<CommentVoters> {
    let mut voters = Vec::new();
    let mut truncated = false;
    let lists = [(raw.up, Vote::Up), (raw.down, Vote::Down)];
    for (list, vote) in lists {
        let list = list.unwrap_or_default();
        truncated |= list.total_count > list.nodes.len() as u64;
        voters.extend(list.nodes.into_iter().flatten().filter_map(|node| {
            let login = node.user?.login;
            Some(Voter { login, vote })
        }));
    }
    Some(CommentVoters {
        id: raw.full_database_id?,
        voters,
        truncated,
    })
}
