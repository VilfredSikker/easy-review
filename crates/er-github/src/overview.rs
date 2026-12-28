use crate::{with_gh_sentence, with_prefix};
use anyhow::{Context, Result};
use std::collections::HashMap;

use crate::{default_handle, CliGitHub, GhError};
pub use er_core::pr_overview::{CiCheck, PrOverviewData, ReviewerStatus};

pub(crate) fn deduplicate_reviewers(reviews_arr: &[serde_json::Value]) -> Vec<ReviewerStatus> {
    let mut reviewer_map: HashMap<String, ReviewerStatus> = HashMap::new();
    let mut oldest_first: Vec<&serde_json::Value> = reviews_arr.iter().collect();
    oldest_first.sort_by_key(|review| review["submittedAt"].as_str().unwrap_or("9"));
    for r in oldest_first {
        if let Some(login) = r["author"]["login"].as_str() {
            let state = r["state"].as_str().unwrap_or("PENDING").to_string();
            if let Some(existing) = reviewer_map.get(login) {
                if (existing.state == "APPROVED" || existing.state == "CHANGES_REQUESTED")
                    && state == "COMMENTED"
                {
                    continue;
                }
            }
            reviewer_map.insert(
                login.to_string(),
                ReviewerStatus {
                    login: login.to_string(),
                    state,
                    commit_oid: review_commit_oid(r),
                },
            );
        }
    }
    reviewer_map.into_values().collect()
}

fn is_no_pull_request(error: &GhError) -> bool {
    matches!(error, GhError::NotFound { .. }) || crate::classify::is_no_pull_request_answer(error)
}

fn parse_overview_json(body: &[u8]) -> Result<serde_json::Value, GhError> {
    serde_json::from_str(&String::from_utf8_lossy(body)).map_err(|error| GhError::Local {
        message: format!("Unexpected gh pr view output: {error}"),
    })
}

fn checks_unreadable(error: &GhError) -> bool {
    matches!(
        error,
        GhError::NotInstalled
            | GhError::Timeout
            | GhError::RateLimited { .. }
            | GhError::Tool { status: -1, .. }
    )
}

fn review_commit_oid(review: &serde_json::Value) -> Option<String> {
    non_empty_str(&review["commit"]["oid"])
}

impl CliGitHub {
    pub(crate) fn edit_body(
        &self,
        owner: &str,
        repo: &str,
        number: u64,
        body: &str,
    ) -> Result<(), GhError> {
        self.send_json(
            "PATCH",
            &format!("repos/{owner}/{repo}/pulls/{number}"),
            &serde_json::json!({ "body": body }),
            None,
        )
        .map(|_| ())
    }
}

impl CliGitHub {
    pub(crate) fn overview(
        &self,
        repo_root: &str,
        pr_number: Option<u64>,
    ) -> Result<Option<PrOverviewData>, GhError> {
        self.overview_impl(repo_root, pr_number, true)
    }

    pub(crate) fn overview_no_checks(
        &self,
        repo_root: &str,
        pr_number: Option<u64>,
    ) -> Result<Option<PrOverviewData>, GhError> {
        self.overview_impl(repo_root, pr_number, false)
    }

    fn overview_impl(
        &self,
        repo_root: &str,
        pr_number: Option<u64>,
        include_checks: bool,
    ) -> Result<Option<PrOverviewData>, GhError> {
        let mut args = vec!["pr".to_string(), "view".to_string()];
        if let Some(n) = pr_number {
            args.push(n.to_string());
        }
        args.extend([
            "--json".to_string(),
            "number,title,body,state,author,url,baseRefName,headRefName,reviews".to_string(),
        ]);
        let view_output = match self.run_gh(&args, Some(repo_root), None) {
            Ok(output) => output,
            Err(error) if is_no_pull_request(&error) => return Ok(None),
            Err(error) => return Err(error),
        };
        let v = parse_overview_json(&view_output.body)?;

        let number = v["number"].as_u64().unwrap_or(0);
        let title = v["title"].as_str().unwrap_or("").to_string();
        let body = v["body"].as_str().unwrap_or("").to_string();
        let state = v["state"].as_str().unwrap_or("").to_string();
        let author = v["author"]["login"].as_str().unwrap_or("").to_string();
        let url = v["url"].as_str().unwrap_or("").to_string();
        let base_branch = v["baseRefName"].as_str().unwrap_or("").to_string();
        let head_branch = v["headRefName"].as_str().unwrap_or("").to_string();

        let reviewers: Vec<ReviewerStatus> = if let Some(reviews_arr) = v["reviews"].as_array() {
            deduplicate_reviewers(reviews_arr)
        } else {
            Vec::new()
        };

        let (checks, checks_error) = if include_checks {
            match self.checks_data(repo_root, number) {
                Ok(checks) => (checks, None),
                Err(error) => (Vec::new(), Some(error.to_string())),
            }
        } else {
            (Vec::new(), None)
        };

        Ok(Some(PrOverviewData {
            number,
            title,
            body,
            state,
            author,
            url,
            base_branch,
            head_branch,
            checks,
            reviewers,
            checks_error,
        }))
    }

    fn checks_data(&self, repo_root: &str, number: u64) -> Result<Vec<CiCheck>, GhError> {
        let output = match self.run_gh_args(
            &[
                "pr",
                "checks",
                &number.to_string(),
                "--json",
                "name,state,bucket",
            ],
            Some(repo_root),
        ) {
            Ok(output) => output,
            Err(error) if checks_unreadable(&error) => return Err(error),
            Err(_) => return Ok(Vec::new()),
        };
        let json_str = String::from_utf8_lossy(&output.body);
        let arr: Vec<serde_json::Value> =
            serde_json::from_str(&json_str).map_err(|error| GhError::Local {
                message: format!("Unexpected gh pr checks output: {error}"),
            })?;

        let checks = arr
            .iter()
            .filter_map(|c| {
                let name = c["name"].as_str()?;
                let state = c["state"].as_str().unwrap_or("unknown");
                let bucket = c["bucket"].as_str().map(|s| s.to_string());
                Some(CiCheck {
                    name: name.to_string(),
                    status: state.to_string(),
                    conclusion: bucket,
                })
            })
            .collect();

        Ok(checks)
    }

    pub(crate) fn pr_metadata_remote(
        &self,
        owner: &str,
        repo: &str,
        number: u64,
    ) -> Result<(String, String), GhError> {
        let repo_slug = format!("{owner}/{repo}");
        let out = self.run_gh_args(
            &[
                "pr",
                "view",
                &number.to_string(),
                "--repo",
                &repo_slug,
                "--json",
                "baseRefName,headRefName",
                "--jq",
                r#"[.baseRefName, .headRefName] | @tsv"#,
            ],
            None,
        )?;
        let text = String::from_utf8_lossy(&out.body);
        let text = text.trim();
        let (base, head) = text
            .split_once('\t')
            .ok_or_else(|| anyhow::anyhow!("Unexpected gh pr view output: {text}"))?;
        Ok((base.to_string(), head.to_string()))
    }

    pub(crate) fn overview_remote(
        &self,
        owner: &str,
        repo: &str,
        number: u64,
    ) -> Result<Option<PrOverviewData>, GhError> {
        let repo_slug = format!("{owner}/{repo}");
        let number_arg = number.to_string();
        let view_output = match self.run_gh_args(
            &[
                "pr",
                "view",
                &number_arg,
                "--repo",
                &repo_slug,
                "--json",
                "number,title,body,state,author,url,baseRefName,headRefName,reviews",
            ],
            None,
        ) {
            Ok(output) => output,
            Err(error) if is_no_pull_request(&error) => return Ok(None),
            Err(error) => return Err(error),
        };
        let v = parse_overview_json(&view_output.body)?;

        let number = v["number"].as_u64().unwrap_or(0);
        let title = v["title"].as_str().unwrap_or("").to_string();
        let body = v["body"].as_str().unwrap_or("").to_string();
        let state = v["state"].as_str().unwrap_or("").to_string();
        let author = v["author"]["login"].as_str().unwrap_or("").to_string();
        let url = v["url"].as_str().unwrap_or("").to_string();
        let base_branch = v["baseRefName"].as_str().unwrap_or("").to_string();
        let head_branch = v["headRefName"].as_str().unwrap_or("").to_string();

        let reviewers: Vec<ReviewerStatus> = if let Some(reviews_arr) = v["reviews"].as_array() {
            deduplicate_reviewers(reviews_arr)
        } else {
            Vec::new()
        };

        Ok(Some(PrOverviewData {
            number,
            title,
            body,
            state,
            author,
            url,
            base_branch,
            head_branch,
            checks: Vec::new(),
            reviewers,
            checks_error: None,
        }))
    }
}

pub fn gh_pr_metadata_remote(owner: &str, repo: &str, number: u64) -> Result<(String, String)> {
    default_handle()
        .pr_metadata_remote(owner, repo, number)
        .map_err(|error| with_gh_sentence(format!("Failed to get PR #{number} metadata"), error))
}

pub fn gh_pr_overview(repo_root: &str, pr_number: Option<u64>) -> Option<PrOverviewData> {
    default_handle()
        .overview(repo_root, pr_number)
        .ok()
        .flatten()
}

pub fn gh_pr_overview_no_checks(repo_root: &str, pr_number: Option<u64>) -> Option<PrOverviewData> {
    default_handle()
        .overview_no_checks(repo_root, pr_number)
        .ok()
        .flatten()
}

pub fn gh_pr_overview_remote(owner: &str, repo: &str, number: u64) -> Option<PrOverviewData> {
    default_handle()
        .overview_remote(owner, repo, number)
        .ok()
        .flatten()
}

#[derive(Debug, Clone)]
pub struct PrOverviewFull {
    pub number: u64,
    pub title: String,
    pub body: String,
    pub state: String,
    pub is_draft: bool,
    pub author: String,
    pub url: String,
    pub review_decision: Option<String>,
    pub mergeable: Option<String>,
    pub head_ref_name: String,
    pub base_ref_name: String,
    pub labels: Vec<String>,
    pub merge_state_status: Option<String>,
    pub head_ref_oid: String,
    pub is_cross_repository: bool,
    pub auto_merge_method: Option<String>,
    pub created_at: Option<String>,
    pub review_requests: Vec<PrReviewRequest>,
    pub commit_count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrReviewRequest {
    pub reviewer: String,
    pub is_team: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrReviewer {
    pub reviewer: String,
    pub is_team: bool,
    pub requested: bool,
    pub state: Option<String>,
    pub commit_oid: Option<String>,
}

#[derive(Debug, Clone)]
pub struct PrComment {
    pub author: String,
    pub body: String,
    pub created_at: String,
    pub url: String,
}

#[derive(Debug, Clone)]
pub struct PrReview {
    pub author: String,
    pub state: String,
    pub body: String,
    pub submitted_at: String,
    pub commit_oid: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct CheckRun {
    pub name: String,
    pub status: String,
    pub conclusion: String,
    pub url: Option<String>,
    pub started_at: Option<String>,
    pub completed_at: Option<String>,
    pub description: Option<String>,
}

impl CheckRun {
    pub fn duration_secs(&self) -> Option<u64> {
        let start = crate::types::parse_github_updated_at(self.started_at.as_deref()?)?;
        let end = crate::types::parse_github_updated_at(self.completed_at.as_deref()?)?;
        u64::try_from(end - start).ok()
    }
}

pub fn parse_pr_overview(json: &str) -> Result<PrOverviewFull> {
    let v: serde_json::Value = serde_json::from_str(json).context("invalid PR overview JSON")?;
    Ok(PrOverviewFull {
        number: v["number"].as_u64().unwrap_or(0),
        title: v["title"].as_str().unwrap_or("").to_string(),
        body: v["body"].as_str().unwrap_or("").to_string(),
        state: v["state"].as_str().unwrap_or("").to_string(),
        is_draft: v["isDraft"].as_bool().unwrap_or(false),
        author: v["author"]["login"].as_str().unwrap_or("").to_string(),
        url: v["url"].as_str().unwrap_or("").to_string(),
        review_decision: v["reviewDecision"]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string()),
        mergeable: v["mergeable"]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string()),
        head_ref_name: v["headRefName"].as_str().unwrap_or("").to_string(),
        base_ref_name: v["baseRefName"].as_str().unwrap_or("").to_string(),
        labels: v["labels"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .filter_map(|l| l["name"].as_str().map(|s| s.to_string()))
                    .collect()
            })
            .unwrap_or_default(),
        merge_state_status: non_empty_str(&v["mergeStateStatus"]),
        head_ref_oid: v["headRefOid"].as_str().unwrap_or("").to_string(),
        is_cross_repository: v["isCrossRepository"].as_bool().unwrap_or(false),
        auto_merge_method: non_empty_str(&v["autoMergeRequest"]["mergeMethod"]),
        created_at: non_empty_str(&v["createdAt"]),
        review_requests: v["reviewRequests"]
            .as_array()
            .map(|arr| arr.iter().filter_map(parse_review_request).collect())
            .unwrap_or_default(),
        commit_count: v["commits"].as_array().map_or(0, Vec::len),
    })
}

fn parse_review_request(r: &serde_json::Value) -> Option<PrReviewRequest> {
    let is_team = r["__typename"].as_str() == Some("Team");
    let reviewer = non_empty_str(&r["login"])
        .or_else(|| non_empty_str(&r["slug"]))
        .or_else(|| non_empty_str(&r["name"]))?;
    Some(PrReviewRequest { reviewer, is_team })
}

pub fn pr_reviewers(
    author: &str,
    requests: &[PrReviewRequest],
    reviews: &[PrReview],
) -> Vec<PrReviewer> {
    let mut out: Vec<PrReviewer> = requests
        .iter()
        .map(|r| PrReviewer {
            reviewer: r.reviewer.clone(),
            is_team: r.is_team,
            requested: true,
            state: None,
            commit_oid: None,
        })
        .collect();
    let mut ordered: Vec<&PrReview> = reviews
        .iter()
        .filter(|r| !r.author.is_empty() && !r.author.eq_ignore_ascii_case(author))
        .filter(|r| r.state != "PENDING")
        .collect();
    ordered.sort_by(|a, b| a.submitted_at.cmp(&b.submitted_at));
    for review in ordered {
        let idx = match out
            .iter()
            .position(|p| !p.is_team && p.reviewer.eq_ignore_ascii_case(&review.author))
        {
            Some(i) => i,
            None => {
                out.push(PrReviewer {
                    reviewer: review.author.clone(),
                    is_team: false,
                    requested: false,
                    state: None,
                    commit_oid: None,
                });
                out.len() - 1
            }
        };
        let slot = &mut out[idx];
        let decisive = review.state != "COMMENTED";
        if decisive || slot.state.is_none() {
            slot.state = Some(review.state.clone());
            slot.commit_oid = review.commit_oid.clone();
        }
    }
    out
}

fn non_empty_str(v: &serde_json::Value) -> Option<String> {
    v.as_str().filter(|s| !s.is_empty()).map(|s| s.to_string())
}

pub fn parse_pr_comments(json: &str) -> Result<Vec<PrComment>> {
    let v: serde_json::Value = serde_json::from_str(json).context("invalid comments JSON")?;
    let arr = v["comments"].as_array().cloned().unwrap_or_default();
    Ok(arr
        .into_iter()
        .map(|c| PrComment {
            author: c["author"]["login"].as_str().unwrap_or("").to_string(),
            body: c["body"].as_str().unwrap_or("").to_string(),
            created_at: c["createdAt"].as_str().unwrap_or("").to_string(),
            url: c["url"].as_str().unwrap_or("").to_string(),
        })
        .collect())
}

pub fn parse_pr_reviews(json: &str) -> Result<Vec<PrReview>> {
    let v: serde_json::Value = serde_json::from_str(json).context("invalid reviews JSON")?;
    let arr = v["reviews"].as_array().cloned().unwrap_or_default();
    Ok(arr
        .into_iter()
        .map(|r| PrReview {
            author: r["author"]["login"].as_str().unwrap_or("").to_string(),
            state: r["state"].as_str().unwrap_or("").to_string(),
            body: r["body"].as_str().unwrap_or("").to_string(),
            submitted_at: r["submittedAt"].as_str().unwrap_or("").to_string(),
            commit_oid: review_commit_oid(&r),
        })
        .collect())
}

pub fn parse_pr_checks(json: &str) -> Result<Vec<CheckRun>> {
    let v: serde_json::Value = serde_json::from_str(json).context("invalid checks JSON")?;
    let arr = v.as_array().cloned().unwrap_or_default();
    Ok(arr
        .into_iter()
        .map(|c| {
            let state = c["state"].as_str().unwrap_or("").to_string();
            let bucket = c["bucket"].as_str().unwrap_or("").to_string();
            let state_l = state.to_ascii_lowercase();
            let (status, conclusion) = if state_l == "pending"
                || state_l == "in_progress"
                || state_l == "queued"
                || state_l == "waiting"
                || state_l == "requested"
                || state_l == "expected"
                || bucket.eq_ignore_ascii_case("pending")
            {
                ("PENDING".to_string(), "".to_string())
            } else {
                ("COMPLETED".to_string(), state)
            };
            CheckRun {
                name: c["name"].as_str().unwrap_or("").to_string(),
                status,
                conclusion: if conclusion.is_empty() {
                    bucket
                } else {
                    conclusion
                },
                url: c["link"].as_str().map(|s| s.to_string()),
                started_at: check_time(&c["startedAt"]),
                completed_at: check_time(&c["completedAt"]),
                description: non_empty_str(&c["description"]),
            }
        })
        .collect())
}

fn check_time(v: &serde_json::Value) -> Option<String> {
    non_empty_str(v).filter(|s| !s.starts_with("0001-01-01"))
}

#[derive(Debug, Clone)]
pub struct PrStatusBundle {
    pub overview: PrOverviewFull,
    pub comments: Vec<PrComment>,
    pub comments_count: usize,
    pub reviews: Vec<PrReview>,
    pub reviews_count: usize,
}

pub(crate) const PR_STATUS_RECENT_COMMENTS: usize = 5;

pub(crate) fn pr_status_query() -> String {
    format!(
        "query($owner:String!,$name:String!,$number:Int!){{repository(owner:$owner,name:$name){{pullRequest(number:$number){{\
number title body state isDraft url createdAt reviewDecision mergeable mergeStateStatus \
headRefName headRefOid baseRefName isCrossRepository author{{login}} autoMergeRequest{{mergeMethod}} \
labels(first:50){{nodes{{name}}}} \
reviewRequests(first:50){{nodes{{requestedReviewer{{__typename ...on User{{login}} ...on Bot{{login}} ...on Team{{slug name organization{{login}}}}}}}}}} \
commits(last:1){{totalCount}} \
comments(last:{PR_STATUS_RECENT_COMMENTS}){{totalCount nodes{{author{{login}} body createdAt url}}}} \
reviews(last:100){{totalCount nodes{{author{{login}} state body submittedAt commit{{oid}}}}}}\
}}}} {}}}",
        crate::lookup::RATE_LIMIT_FIELDS
    )
}

fn team_as_org_slug(mut reviewer: serde_json::Value) -> serde_json::Value {
    let org = reviewer["organization"]["login"]
        .as_str()
        .map(str::to_string);
    let slug = reviewer["slug"].as_str().map(str::to_string);
    if let (Some(org), Some(slug)) = (org, slug) {
        reviewer["slug"] = serde_json::Value::String(format!("{org}/{slug}"));
    }
    reviewer
}

pub fn parse_pr_status(json: &str) -> Result<PrStatusBundle> {
    let root: serde_json::Value = serde_json::from_str(json).context("invalid PR status JSON")?;
    let pr = &root["data"]["repository"]["pullRequest"];
    if !pr.is_object() {
        anyhow::bail!("GitHub answered no pull request");
    }
    let nodes = |key: &str| pr[key]["nodes"].as_array().cloned().unwrap_or_default();
    let total = |key: &str| pr[key]["totalCount"].as_u64().unwrap_or(0) as usize;
    let mut flat = pr.clone();
    flat["labels"] = serde_json::Value::Array(nodes("labels"));
    flat["reviewRequests"] = serde_json::Value::Array(
        nodes("reviewRequests")
            .into_iter()
            .map(|r| team_as_org_slug(r["requestedReviewer"].clone()))
            .filter(serde_json::Value::is_object)
            .collect(),
    );
    flat["comments"] = serde_json::Value::Array(nodes("comments"));
    flat["reviews"] = serde_json::Value::Array(nodes("reviews"));
    flat["commits"] = serde_json::Value::Null;
    let flat = flat.to_string();
    let mut overview = parse_pr_overview(&flat)?;
    overview.commit_count = total("commits");
    Ok(PrStatusBundle {
        overview,
        comments: parse_pr_comments(&flat)?,
        comments_count: total("comments"),
        reviews: parse_pr_reviews(&flat)?,
        reviews_count: total("reviews"),
    })
}

impl CliGitHub {
    pub(crate) fn pr_status_remote(
        &self,
        owner: &str,
        repo: &str,
        number: u64,
    ) -> Result<PrStatusBundle, GhError> {
        let n = number.to_string();
        let json = self.graphql(
            &pr_status_query(),
            &[("owner", owner), ("name", repo)],
            &[("number", &n)],
        )?;
        crate::lookup::log_query_cost("pr status", &json);
        parse_pr_status(&json).map_err(GhError::from)
    }

    pub(crate) fn pr_checks_remote(
        &self,
        owner: &str,
        repo: &str,
        number: u64,
    ) -> Result<Vec<CheckRun>, GhError> {
        let repo_slug = format!("{owner}/{repo}");
        let out = match self.run_gh_args(
            &[
                "pr",
                "checks",
                &number.to_string(),
                "--repo",
                &repo_slug,
                "--json",
                "name,state,bucket,link,startedAt,completedAt,description",
            ],
            None,
        ) {
            Ok(out) => out,
            Err(error) if checks_unreadable(&error) => return Err(error),
            Err(_) => return Ok(Vec::new()),
        };
        parse_pr_checks(&String::from_utf8_lossy(&out.body)).map_err(GhError::from)
    }
}

pub fn gh_pr_status_remote(owner: &str, repo: &str, number: u64) -> Result<PrStatusBundle> {
    default_handle()
        .pr_status_remote(owner, repo, number)
        .map_err(|error| with_gh_sentence("gh pr view (status bundle) failed", error))
}

pub fn gh_pr_checks_remote(owner: &str, repo: &str, number: u64) -> Result<Vec<CheckRun>> {
    default_handle()
        .pr_checks_remote(owner, repo, number)
        .map_err(anyhow::Error::from)
}

pub fn gh_pr_edit_body(owner: &str, repo: &str, number: u64, body: &str) -> Result<()> {
    default_handle()
        .edit_body(owner, repo, number, body)
        .map_err(|error| with_prefix("Failed to update PR body", error))
}

pub fn check_run_is_failing(check: &CheckRun) -> bool {
    conclusion_is_failing(&check.conclusion)
}

pub(crate) fn conclusion_is_failing(conclusion: &str) -> bool {
    let conclusion = conclusion.to_ascii_lowercase();
    matches!(
        conclusion.as_str(),
        "failure"
            | "fail"
            | "cancelled"
            | "canceled"
            | "timed_out"
            | "timeout"
            | "error"
            | "action_required"
    )
}

pub fn summarize_checks_state(checks: &[CheckRun]) -> &'static str {
    if checks.is_empty() {
        return "unknown";
    }
    if checks.iter().any(check_run_is_failing) {
        return "failing";
    }
    if checks.iter().any(check_run_is_pending) {
        return "pending";
    }
    "passing"
}

fn check_run_is_pending(c: &CheckRun) -> bool {
    let status = c.status.to_ascii_lowercase();
    let conclusion = c.conclusion.to_ascii_lowercase();
    matches!(
        status.as_str(),
        "pending" | "in_progress" | "queued" | "waiting" | "requested" | "expected"
    ) || matches!(conclusion.as_str(), "pending" | "in_progress" | "queued")
}

impl CliGitHub {
    pub(crate) fn pr_checks_state_remote(
        &self,
        owner: &str,
        repo: &str,
        number: u64,
    ) -> Result<&'static str, GhError> {
        let checks = self.pr_checks_remote(owner, repo, number)?;
        Ok(summarize_checks_state(&checks))
    }
}

pub fn gh_pr_checks_state_remote(owner: &str, repo: &str, number: u64) -> Result<&'static str> {
    default_handle()
        .pr_checks_state_remote(owner, repo, number)
        .map_err(anyhow::Error::from)
}
