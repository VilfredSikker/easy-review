use crate::{with_gh_sentence, with_prefix};
use anyhow::{Context, Result};
use er_git::Git;
use serde::Deserialize;

use crate::{default_handle, CliGitHub, GhError, RepoSlug};

#[derive(Debug, Clone)]
pub struct PrRef {
    pub owner: String,
    pub repo: String,
    pub number: u64,
}

pub fn parse_github_pr_url(url: &str) -> Option<PrRef> {
    let stripped = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .unwrap_or(url);

    let rest = stripped.strip_prefix("github.com/")?;

    let parts: Vec<&str> = rest.split('/').collect();
    if parts.len() < 4 {
        return None;
    }
    if parts[2] != "pull" {
        return None;
    }

    let owner = parts[0].to_string();
    let repo = parts[1].to_string();
    let number = parts[3].parse::<u64>().ok()?;

    if owner.is_empty() || repo.is_empty() || number == 0 {
        return None;
    }

    Some(PrRef {
        owner,
        repo,
        number,
    })
}

pub fn is_github_pr_url(s: &str) -> bool {
    parse_github_pr_url(s).is_some()
}

impl CliGitHub {
    pub(crate) fn ensure_installed(&self) -> Result<(), GhError> {
        match self.run_gh_args(&["--version"], None) {
            Ok(_) => {}
            Err(GhError::NotInstalled) => {
                return Err(GhError::Local {
                    message: "GitHub CLI (gh) is not installed. Install it: https://cli.github.com"
                        .to_string(),
                });
            }
            Err(_) => {
                return Err(GhError::Local {
                    message: "GitHub CLI (gh) is not working properly".to_string(),
                });
            }
        }
        match self.run_gh_args(&["auth", "status"], None) {
            Ok(_) => Ok(()),
            Err(_) => Err(GhError::Unauthenticated {
                message: "GitHub CLI is not authenticated. Run: gh auth login".to_string(),
            }),
        }
    }

    pub(crate) fn list_participating_notifications(&self) -> Result<Vec<GhNotification>, GhError> {
        let out = self.run_gh_args(
            &["api", "notifications?participating=true&per_page=50"],
            None,
        )?;
        serde_json::from_slice(&out.body).map_err(|error| GhError::Local {
            message: format!("Failed to parse GitHub notifications: {error}"),
        })
    }

    pub(crate) fn pr_base_branch(
        &self,
        pr_number: u64,
        repo_root: &str,
    ) -> Result<String, GhError> {
        let out = self.run_gh_args(
            &[
                "pr",
                "view",
                &pr_number.to_string(),
                "--json",
                "baseRefName",
                "--jq",
                ".baseRefName",
            ],
            Some(repo_root),
        )?;
        let base = String::from_utf8_lossy(&out.body).trim().to_string();
        if base.is_empty() {
            return Err(GhError::Local {
                message: format!("PR #{pr_number} has no base branch"),
            });
        }
        Ok(base)
    }
}

pub fn ensure_gh_installed() -> Result<()> {
    default_handle()
        .ensure_installed()
        .map_err(anyhow::Error::from)
}

pub fn gh_list_participating_notifications() -> Result<Vec<GhNotification>> {
    default_handle()
        .list_participating_notifications()
        .map_err(|error| with_gh_sentence("Failed to fetch GitHub notifications", error))
}

pub fn gh_pr_base_branch(pr_number: u64, repo_root: &str) -> Result<String> {
    default_handle()
        .pr_base_branch(pr_number, repo_root)
        .map_err(|error| with_gh_sentence(format!("Failed to get PR #{pr_number}"), error))
}

#[derive(Debug, Clone, Deserialize)]
pub struct GhNotification {
    pub id: String,
    pub reason: String,
    #[serde(default)]
    pub unread: bool,
    #[serde(default)]
    pub updated_at: String,
    pub subject: GhNotificationSubject,
    pub repository: GhNotificationRepo,
}

#[derive(Debug, Clone, Deserialize)]
pub struct GhNotificationSubject {
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub url: String,
    #[serde(default, rename = "type")]
    pub subject_type: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct GhNotificationRepo {
    #[serde(default)]
    pub full_name: String,
}

pub fn pr_number_from_notification_url(url: &str) -> Option<u64> {
    let path = url.split('?').next().unwrap_or(url);
    let mut parts = path.rsplit('/');
    let last = parts.next()?;
    let kind = parts.next()?;
    if kind != "pulls" && kind != "issues" && kind != "pull" {
        return None;
    }
    last.parse().ok()
}

impl CliGitHub {
    pub(crate) fn pr_branch_names(
        &self,
        pr_number: u64,
        repo_root: &str,
    ) -> Result<(String, String), GhError> {
        let out = self.run_gh_args(
            &[
                "pr",
                "view",
                &pr_number.to_string(),
                "--json",
                "baseRefName,headRefName",
                "--jq",
                r#"[.baseRefName, .headRefName] | @tsv"#,
            ],
            Some(repo_root),
        )?;
        let text = String::from_utf8_lossy(&out.body);
        let mut parts = text.trim().split('\t');
        let base = parts.next().unwrap_or("").to_string();
        let head = parts.next().unwrap_or("").to_string();
        if base.is_empty() {
            return Err(GhError::Local {
                message: format!("PR #{pr_number} has no base branch"),
            });
        }
        Ok((base, head))
    }
}

pub fn gh_pr_branch_names(pr_number: u64, repo_root: &str) -> Result<(String, String)> {
    default_handle()
        .pr_branch_names(pr_number, repo_root)
        .map_err(|error| with_gh_sentence(format!("Failed to get PR #{pr_number}"), error))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BranchPrProbe {
    Present { number: u64, base: String },
    Absent,
    Unknown,
}

impl CliGitHub {
    pub(crate) fn probe_pr_for_current_branch(
        &self,
        repo_root: &str,
    ) -> Result<BranchPrProbe, GhError> {
        let out = match self.run_gh_args(
            &[
                "pr",
                "view",
                "--json",
                "number,baseRefName",
                "--jq",
                r#"[.number, .baseRefName] | @tsv"#,
            ],
            Some(repo_root),
        ) {
            Ok(out) => out,
            Err(error) if crate::classify::is_no_pull_request_answer(&error) => {
                return Ok(BranchPrProbe::Absent);
            }
            Err(error) => return Err(error),
        };

        let text = String::from_utf8_lossy(&out.body);
        let text = text.trim();
        let Some((num_str, base)) = text.split_once('\t') else {
            return Err(GhError::Local {
                message: format!("Unexpected gh pr view output: {text}"),
            });
        };
        let Ok(number) = num_str.parse::<u64>() else {
            return Err(GhError::Local {
                message: format!("Unexpected gh pr view output: {text}"),
            });
        };
        if base.is_empty() {
            return Err(GhError::Local {
                message: format!("Unexpected gh pr view output: {text}"),
            });
        }
        Ok(BranchPrProbe::Present {
            number,
            base: base.to_string(),
        })
    }

    pub(crate) fn pr_for_current_branch(
        &self,
        repo_root: &str,
    ) -> Result<Option<(u64, String)>, GhError> {
        match self.probe_pr_for_current_branch(repo_root)? {
            BranchPrProbe::Present { number, base } => Ok(Some((number, base))),
            BranchPrProbe::Absent | BranchPrProbe::Unknown => Ok(None),
        }
    }
}

pub fn probe_pr_for_current_branch(repo_root: &str) -> BranchPrProbe {
    default_handle()
        .probe_pr_for_current_branch(repo_root)
        .unwrap_or(BranchPrProbe::Unknown)
}

pub fn gh_pr_for_current_branch(repo_root: &str) -> Option<(u64, String)> {
    default_handle()
        .pr_for_current_branch(repo_root)
        .ok()
        .flatten()
}

fn base_repo_of(pr_url: &str) -> Option<(String, String)> {
    let (repo_url, _) = pr_url.split_once("/pull/")?;
    crate::slug::RepoSlug::parse(repo_url).map(|slug| (slug.owner, slug.repo))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrRepository {
    pub owner: String,
    pub repo: String,
    pub is_origin: bool,
}

impl CliGitHub {
    fn pr_url_repository(
        &self,
        repo_root: &str,
        number: u64,
        slug: Option<&str>,
    ) -> Result<RepoSlug, GhError> {
        let number = number.to_string();
        let mut args = vec!["pr", "view", &number, "--json", "url"];
        if let Some(slug) = slug {
            args.extend(["--repo", slug]);
        }
        let out = self.run_gh_args(&args, Some(repo_root))?;
        serde_json::from_slice::<serde_json::Value>(&out.body)
            .ok()
            .and_then(|view| base_repo_of(view["url"].as_str()?))
            .map(|(owner, repo)| RepoSlug { owner, repo })
            .ok_or_else(|| GhError::Local {
                message: "Could not read the pull request's repository".to_string(),
            })
    }

    pub(crate) fn pr_repository(
        &self,
        git: &dyn Git,
        repo_root: &str,
        number: u64,
    ) -> Result<PrRepository, GhError> {
        let key = (repo_root.to_string(), number);
        self.cache().pr_repository.get_or_fetch(key, || {
            let shown = self.pr_url_repository(repo_root, number, None)?;
            let origin = self
                .get_repo_info(git, repo_root)
                .ok()
                .map(|(owner, repo)| RepoSlug { owner, repo });
            let is_origin = match &origin {
                None => false,
                Some(origin) if origin.eq_ignore_case(&shown) => true,
                Some(origin) => {
                    match self.pr_url_repository(repo_root, number, Some(&origin.to_string())) {
                        Ok(named) => named.eq_ignore_case(&shown),
                        Err(GhError::NotFound { .. }) => false,
                        Err(error) => return Err(error),
                    }
                }
            };
            let RepoSlug { owner, repo } = origin.filter(|_| is_origin).unwrap_or(shown);
            Ok(PrRepository {
                owner,
                repo,
                is_origin,
            })
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PrLookup {
    Present {
        owner: String,
        repo: String,
        number: u64,
    },
    Absent,
    Unknown(String),
}

impl CliGitHub {
    pub(crate) fn lookup_pr_for_current_branch(
        &self,
        _git: &dyn Git,
        repo_root: &str,
    ) -> Result<PrLookup, GhError> {
        let out = match self.run_gh_args(&["pr", "view", "--json", "number,url"], Some(repo_root)) {
            Ok(out) => out,
            Err(error) if crate::classify::is_no_pull_request_answer(&error) => {
                return Ok(PrLookup::Absent);
            }
            Err(error) => return Err(error),
        };

        let v: serde_json::Value =
            serde_json::from_slice(&out.body).map_err(|error| GhError::Local {
                message: format!("Failed to parse PR info JSON: {error}"),
            })?;
        let Some(number) = v["number"].as_u64() else {
            return Err(GhError::Local {
                message: "Missing PR number".to_string(),
            });
        };
        let (owner, repo) =
            v["url"]
                .as_str()
                .and_then(base_repo_of)
                .ok_or_else(|| GhError::Local {
                    message: "Could not read the pull request's repository".to_string(),
                })?;
        Ok(PrLookup::Present {
            owner,
            repo,
            number,
        })
    }
}

pub fn lookup_pr_for_current_branch(git: &dyn Git, repo_root: &str) -> PrLookup {
    default_handle()
        .lookup_pr_for_current_branch(git, repo_root)
        .unwrap_or_else(|error| PrLookup::Unknown(error.to_string()))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct HeadPr {
    number: u64,
    state: String,
    head_ref_name: String,
    is_cross_repository: bool,
}

impl CliGitHub {
    pub(crate) fn lookup_pr_for_branch(
        &self,
        git: &dyn Git,
        repo_root: &str,
        branch: &str,
    ) -> Result<PrLookup, GhError> {
        let (owner, repo) = self.get_repo_info(git, repo_root)?;
        let slug = format!("{owner}/{repo}");
        let out = self.run_gh_args(
            &[
                "pr",
                "list",
                "--repo",
                &slug,
                "--head",
                branch,
                "--state",
                "all",
                "--limit",
                "100",
                "--json",
                "number,state,headRefName,isCrossRepository",
            ],
            None,
        )?;
        let rows: Vec<HeadPr> =
            serde_json::from_slice(&out.body).map_err(|error| GhError::Local {
                message: format!("invalid gh pr list JSON: {error}"),
            })?;
        let (open, closed): (Vec<HeadPr>, Vec<HeadPr>) = rows
            .into_iter()
            .filter(|row| row.head_ref_name == branch)
            .partition(|row| row.state == "OPEN");
        let shown = if open.is_empty() { closed } else { open };
        match shown.as_slice() {
            [] => Ok(PrLookup::Absent),
            [row] if !row.is_cross_repository => Ok(PrLookup::Present {
                owner,
                repo,
                number: row.number,
            }),
            [row] => Err(GhError::Local {
                message: format!(
                    "#{} comes from a fork's {branch}, not this one; open it in its own tab",
                    row.number
                ),
            }),
            _ => Err(GhError::Local {
                message: format!(
                    "more than one pull request comes from {branch}; open the one you mean in its own tab"
                ),
            }),
        }
    }

    pub(crate) fn open_pr_number_for_head(
        &self,
        owner: &str,
        repo: &str,
        head: &str,
    ) -> Result<Option<u64>, GhError> {
        let slug = format!("{owner}/{repo}");
        let out = self.run_gh_args(
            &[
                "pr",
                "list",
                "--repo",
                &slug,
                "--head",
                head,
                "--state",
                "open",
                "--limit",
                "10",
                "--json",
                "number,isDraft",
            ],
            None,
        )?;
        let rows: Vec<serde_json::Value> =
            serde_json::from_slice(&out.body).map_err(|error| GhError::Local {
                message: format!("invalid gh pr list JSON: {error}"),
            })?;
        Ok(rows
            .iter()
            .find(|row| row.get("isDraft").and_then(|v| v.as_bool()) != Some(true))
            .and_then(|row| row.get("number").and_then(|v| v.as_u64())))
    }

    pub(crate) fn pr_title(
        &self,
        owner: &str,
        repo: &str,
        number: u64,
    ) -> Result<Option<String>, GhError> {
        let slug = format!("{owner}/{repo}");
        let out = self.run_gh_args(
            &[
                "pr",
                "view",
                &number.to_string(),
                "--repo",
                &slug,
                "--json",
                "title",
            ],
            None,
        )?;
        let value: serde_json::Value =
            serde_json::from_slice(&out.body).map_err(|error| GhError::Local {
                message: format!("invalid gh pr view JSON: {error}"),
            })?;
        Ok(value
            .get("title")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string()))
    }

    pub(crate) fn get_pr_info(
        &self,
        git: &dyn Git,
        repo_root: &str,
    ) -> Result<(String, String, u64), GhError> {
        let lookup = self
            .lookup_pr_for_current_branch(git, repo_root)
            .map_err(|error| GhError::Local {
                message: format!("Failed to get PR info: {error}"),
            })?;
        match lookup {
            PrLookup::Present {
                owner,
                repo,
                number,
            } => {
                let (owner, repo) =
                    crate::repo::parse_origin_remote(git, repo_root).unwrap_or((owner, repo));
                Ok((owner, repo, number))
            }
            PrLookup::Absent => Err(GhError::Local {
                message: "No PR associated with current branch".to_string(),
            }),
            PrLookup::Unknown(e) => Err(GhError::Local {
                message: format!("Failed to get PR info: {e}"),
            }),
        }
    }

    pub(crate) fn viewer_login(&self, repo_root: Option<&str>) -> Result<String, GhError> {
        let out = self.run_gh_args(&["api", "user", "--jq", ".login"], repo_root)?;
        let login = String::from_utf8_lossy(&out.body).trim().to_string();
        if login.is_empty() {
            return Err(GhError::Local {
                message: "empty login".to_string(),
            });
        }
        Ok(login)
    }
}

impl CliGitHub {
    pub(crate) fn stack_view_json(&self, repo_root: &str) -> Result<String, GhError> {
        const ENV: &[(&str, &str)] = &[("GH_PROMPT_DISABLED", "1"), ("GH_NO_UPDATE_NOTIFIER", "1")];
        let args = [
            "stack".to_string(),
            "view".to_string(),
            "--json".to_string(),
        ];
        let out = self.run_gh_with_env(&args, Some(repo_root), None, ENV)?;
        Ok(String::from_utf8_lossy(&out.body).to_string())
    }

    pub(crate) fn open_pr_refs_json(&self, repo_slug: &str) -> Result<String, GhError> {
        const ENV: &[(&str, &str)] = &[("GH_PROMPT_DISABLED", "1"), ("GH_NO_UPDATE_NOTIFIER", "1")];
        let args = vec![
            "pr".to_string(),
            "list".to_string(),
            "--repo".to_string(),
            repo_slug.to_string(),
            "--state".to_string(),
            "open".to_string(),
            "--limit".to_string(),
            "200".to_string(),
            "--json".to_string(),
            "number,url,headRefName,baseRefName".to_string(),
        ];
        let out = self.run_gh_with_env(&args, None, None, ENV)?;
        Ok(String::from_utf8_lossy(&out.body).to_string())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrListState {
    Open,
    Closed,
}

impl PrListState {
    fn cost_label(self) -> &'static str {
        match self {
            PrListState::Open => "pr list open",
            PrListState::Closed => "pr list closed",
        }
    }

    fn graphql_states(self) -> &'static str {
        match self {
            PrListState::Open => "[OPEN]",
            PrListState::Closed => "[CLOSED,MERGED]",
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PrSummary {
    pub number: u64,
    pub title: String,
    pub head_ref: String,
    pub base_ref: String,
    pub head_oid: String,
    pub updated_at: String,
    pub state: String,
    pub is_draft: bool,
    pub author: String,
    pub assignees: Vec<String>,
    pub requested_reviewers: Vec<String>,
    pub review_decision: Option<String>,
    pub merged_at: Option<String>,
    pub latest_reviews: Vec<(String, String)>,
}

pub(crate) const PR_SUMMARY_FIELDS: &str = "number title headRefName baseRefName headRefOid updatedAt state isDraft mergedAt reviewDecision author{login} assignees(first:10){nodes{login}} reviewRequests(first:25){nodes{requestedReviewer{...on User{login} ...on Bot{login}}}} latestReviews(first:50){nodes{author{login} state}}";

pub(crate) const RATE_LIMIT_FIELDS: &str = "rateLimit{cost remaining resetAt}";

pub(crate) const PR_PAGE_SIZE: usize = 100;

pub(crate) fn pr_list_summary_query(state: PrListState, page_size: usize) -> String {
    format!(
        "query($owner:String!,$name:String!,$after:String){{repository(owner:$owner,name:$name){{pullRequests(states:{},first:{page_size},after:$after,orderBy:{{field:CREATED_AT,direction:DESC}}){{pageInfo{{hasNextPage endCursor}} nodes{{{PR_SUMMARY_FIELDS}}}}}}} {RATE_LIMIT_FIELDS}}}",
        state.graphql_states()
    )
}

pub(crate) fn pr_summary_query() -> String {
    format!(
        "query($owner:String!,$name:String!,$number:Int!){{repository(owner:$owner,name:$name){{pullRequest(number:$number){{{PR_SUMMARY_FIELDS}}}}} {RATE_LIMIT_FIELDS}}}"
    )
}

#[derive(Deserialize)]
struct RawSummary {
    number: u64,
    #[serde(default)]
    title: String,
    #[serde(default, rename = "headRefName")]
    head_ref_name: String,
    #[serde(default, rename = "baseRefName")]
    base_ref_name: String,
    #[serde(default, rename = "headRefOid")]
    head_ref_oid: String,
    #[serde(default, rename = "updatedAt")]
    updated_at: String,
    #[serde(default)]
    state: String,
    #[serde(default, rename = "isDraft")]
    is_draft: bool,
    #[serde(default, rename = "mergedAt")]
    merged_at: Option<String>,
    #[serde(default, rename = "reviewDecision")]
    review_decision: Option<String>,
    #[serde(default)]
    author: Option<RawLogin>,
    #[serde(default)]
    assignees: RawNodes<RawLogin>,
    #[serde(default, rename = "reviewRequests")]
    review_requests: RawNodes<RawReviewRequest>,
    #[serde(default, rename = "latestReviews")]
    latest_reviews: RawNodes<RawReview>,
}

#[derive(Deserialize)]
struct RawNodes<T> {
    #[serde(default = "Vec::new")]
    nodes: Vec<Option<T>>,
}

impl<T> Default for RawNodes<T> {
    fn default() -> Self {
        Self { nodes: Vec::new() }
    }
}

impl<T> RawNodes<T> {
    fn into_iter(self) -> impl Iterator<Item = T> {
        self.nodes.into_iter().flatten()
    }
}

#[derive(Deserialize)]
struct RawLogin {
    #[serde(default)]
    login: Option<String>,
}

#[derive(Deserialize)]
struct RawReviewRequest {
    #[serde(default, rename = "requestedReviewer")]
    requested_reviewer: Option<RawLogin>,
}

#[derive(Deserialize)]
struct RawReview {
    #[serde(default)]
    author: Option<RawLogin>,
    #[serde(default)]
    state: String,
}

impl From<RawSummary> for PrSummary {
    fn from(raw: RawSummary) -> Self {
        let login = |l: Option<RawLogin>| l.and_then(|l| l.login).filter(|s| !s.is_empty());
        PrSummary {
            number: raw.number,
            title: raw.title,
            head_ref: raw.head_ref_name,
            base_ref: raw.base_ref_name,
            head_oid: raw.head_ref_oid,
            updated_at: raw.updated_at,
            state: raw.state,
            is_draft: raw.is_draft,
            author: login(raw.author).unwrap_or_default(),
            assignees: raw
                .assignees
                .into_iter()
                .filter_map(|a| login(Some(a)))
                .collect(),
            requested_reviewers: raw
                .review_requests
                .into_iter()
                .filter_map(|r| login(r.requested_reviewer))
                .collect(),
            review_decision: raw.review_decision.filter(|s| !s.is_empty()),
            merged_at: raw.merged_at.filter(|s| !s.is_empty()),
            latest_reviews: raw
                .latest_reviews
                .into_iter()
                .filter_map(|r| login(r.author).map(|l| (l, r.state)))
                .collect(),
        }
    }
}

pub struct PrSummaryPage {
    pub prs: Vec<PrSummary>,
    pub next: Option<String>,
}

pub fn parse_pr_list_summary_page(json: &str) -> Result<PrSummaryPage> {
    #[derive(Deserialize)]
    struct PageInfo {
        #[serde(default, rename = "hasNextPage")]
        has_next_page: bool,
        #[serde(default, rename = "endCursor")]
        end_cursor: Option<String>,
    }
    #[derive(Deserialize)]
    struct Connection {
        #[serde(rename = "pageInfo")]
        page_info: PageInfo,
        #[serde(default = "Vec::new")]
        nodes: Vec<Option<RawSummary>>,
    }
    #[derive(Deserialize)]
    struct Repository {
        #[serde(rename = "pullRequests")]
        pull_requests: Connection,
    }
    #[derive(Deserialize)]
    struct Data {
        repository: Repository,
    }
    #[derive(Deserialize)]
    struct Root {
        data: Data,
    }
    let root: Root = serde_json::from_str(json).context("invalid PR list JSON")?;
    let connection = root.data.repository.pull_requests;
    let next = connection
        .page_info
        .end_cursor
        .filter(|_| connection.page_info.has_next_page);
    Ok(PrSummaryPage {
        prs: connection
            .nodes
            .into_iter()
            .flatten()
            .map(PrSummary::from)
            .collect(),
        next,
    })
}

pub fn parse_pr_summary(json: &str) -> Result<PrSummary> {
    #[derive(Deserialize)]
    struct Repository {
        #[serde(rename = "pullRequest")]
        pull_request: Option<RawSummary>,
    }
    #[derive(Deserialize)]
    struct Data {
        repository: Repository,
    }
    #[derive(Deserialize)]
    struct Root {
        data: Data,
    }
    let root: Root = serde_json::from_str(json).context("invalid PR JSON")?;
    root.data
        .repository
        .pull_request
        .map(PrSummary::from)
        .context("GitHub answered no pull request")
}

pub(crate) fn log_query_cost(label: &str, json: &str) {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(json) else {
        return;
    };
    let rate = &value["data"]["rateLimit"];
    if let Some(cost) = rate["cost"].as_u64() {
        log::debug!(
            "[gh-cost] {label}: cost {cost}, remaining {}, resets {}",
            rate["remaining"].as_u64().unwrap_or_default(),
            rate["resetAt"].as_str().unwrap_or("?")
        );
    }
}

impl CliGitHub {
    pub(crate) fn pr_list_summaries(
        &self,
        owner: &str,
        repo: &str,
        state: PrListState,
        limit: usize,
    ) -> Result<Vec<PrSummary>, GhError> {
        let mut prs: Vec<PrSummary> = Vec::new();
        let mut after: Option<String> = None;
        while prs.len() < limit {
            let page = (limit - prs.len()).min(PR_PAGE_SIZE);
            let query = pr_list_summary_query(state, page);
            let mut strings = vec![("owner", owner), ("name", repo)];
            if let Some(cursor) = after.as_deref() {
                strings.push(("after", cursor));
            }
            let args = crate::cli::graphql_args(&query, &strings, &[]);
            let out = self.run_gh_timed(&args, None, None, std::time::Duration::from_secs(60))?;
            let json = String::from_utf8_lossy(&out.body);
            log_query_cost(state.cost_label(), &json);
            let parsed = parse_pr_list_summary_page(&json).map_err(GhError::from)?;
            if parsed.prs.is_empty() {
                break;
            }
            for pr in parsed.prs {
                if !prs.iter().any(|p| p.number == pr.number) {
                    prs.push(pr);
                }
            }
            match parsed.next {
                Some(cursor) if after.as_deref() != Some(cursor.as_str()) => after = Some(cursor),
                _ => break,
            }
        }
        prs.truncate(limit);
        Ok(prs)
    }

    pub(crate) fn pr_summary(
        &self,
        owner: &str,
        repo: &str,
        number: u64,
    ) -> Result<PrSummary, GhError> {
        let n = number.to_string();
        let json = self.graphql(
            &pr_summary_query(),
            &[("owner", owner), ("name", repo)],
            &[("number", &n)],
        )?;
        log_query_cost("pr summary", &json);
        parse_pr_summary(&json).map_err(GhError::from)
    }
}

impl CliGitHub {
    pub(crate) fn open_pr_in_browser(
        &self,
        dir: &str,
        number: u64,
        repo_slug: Option<&str>,
    ) -> bool {
        let mut args = vec![
            "pr".to_string(),
            "view".to_string(),
            number.to_string(),
            "--web".to_string(),
        ];
        if let Some(slug) = repo_slug {
            args.push("-R".to_string());
            args.push(slug.to_string());
        }
        self.run_detached(&args, Some(dir)).is_ok()
    }
}

impl CliGitHub {
    pub(crate) fn auth_token(&self, hostname: &str) -> Result<String, GhError> {
        let out = self.run_gh_args(&["auth", "token", "--hostname", hostname], None)?;
        let token = String::from_utf8_lossy(&out.body).trim().to_string();
        if token.is_empty() {
            return Err(GhError::Local {
                message: "empty auth token".to_string(),
            });
        }
        Ok(token)
    }
}

pub fn gh_open_pr_number_for_head(owner: &str, repo: &str, head: &str) -> Result<Option<u64>> {
    default_handle()
        .open_pr_number_for_head(owner, repo, head)
        .map_err(|error| with_gh_sentence("gh pr list --head failed", error))
}

pub fn gh_pr_title(owner: &str, repo: &str, number: u64) -> Option<String> {
    default_handle()
        .pr_title(owner, repo, number)
        .ok()
        .flatten()
}

pub fn get_pr_info(git: &dyn Git, repo_root: &str) -> Result<(String, String, u64)> {
    default_handle()
        .get_pr_info(git, repo_root)
        .map_err(anyhow::Error::from)
}

pub fn gh_viewer_login(repo_root: Option<&str>) -> Result<String> {
    default_handle()
        .viewer_login(repo_root)
        .map_err(|error| with_prefix("Failed to read the gh user", error))
}

pub fn gh_stack_view_json(repo_root: &str) -> Result<String> {
    default_handle()
        .stack_view_json(repo_root)
        .map_err(anyhow::Error::from)
}

pub fn gh_open_pr_refs_json(repo_slug: &str) -> Result<String> {
    default_handle()
        .open_pr_refs_json(repo_slug)
        .map_err(|error| with_gh_sentence("gh pr list failed", error))
}

impl CliGitHub {
    pub(crate) fn current_login(&self) -> Result<Option<String>, GhError> {
        let out = self.run_gh_args(&["api", "user", "--jq", ".login"], None)?;
        let login = String::from_utf8_lossy(&out.body).trim().to_string();
        Ok((!login.is_empty()).then_some(login))
    }
}

pub fn gh_current_login() -> Option<String> {
    default_handle().current_login().ok().flatten()
}

impl CliGitHub {
    pub(crate) fn pr_list_queue(
        &self,
        owner: &str,
        repo: &str,
        state: &str,
        limit: usize,
    ) -> Result<Vec<crate::types::QueuePr>, GhError> {
        let repo_slug = format!("{owner}/{repo}");
        let limit = limit.clamp(1, 100).to_string();
        let out = self.run_gh_args(
            &[
                "pr",
                "list",
                "--repo",
                &repo_slug,
                "--state",
                state,
                "--limit",
                &limit,
                "--json",
                "number,title,headRefName,baseRefName,state,isDraft,author,reviewRequests,reviewDecision,mergeable,mergeStateStatus,additions,deletions,changedFiles,updatedAt,labels,url,latestReviews",
            ],
            None,
        )?;
        let me = self.current_login().ok().flatten();
        parse_pr_list_queue(&String::from_utf8_lossy(&out.body), me.as_deref())
            .map_err(GhError::from)
    }
}

pub fn gh_pr_list_queue(
    owner: &str,
    repo: &str,
    state: &str,
    limit: usize,
) -> Result<Vec<crate::types::QueuePr>> {
    default_handle()
        .pr_list_queue(owner, repo, state, limit)
        .map_err(|error| with_gh_sentence("gh pr list failed", error))
}

pub fn parse_pr_list_queue(
    json: &str,
    current_login: Option<&str>,
) -> Result<Vec<crate::types::QueuePr>> {
    #[derive(Deserialize)]
    struct Raw {
        number: u64,
        title: String,
        #[serde(default, rename = "headRefName")]
        head_ref_name: String,
        #[serde(default, rename = "baseRefName")]
        base_ref_name: String,
        state: String,
        #[serde(rename = "isDraft")]
        is_draft: bool,
        author: RawAuthor,
        #[serde(default, rename = "reviewRequests")]
        review_requests: Vec<RawReviewRequest>,
        #[serde(default, rename = "reviewDecision")]
        review_decision: Option<String>,
        #[serde(default)]
        mergeable: Option<String>,
        #[serde(default, rename = "mergeStateStatus")]
        merge_state_status: Option<String>,
        #[serde(default)]
        additions: u64,
        #[serde(default)]
        deletions: u64,
        #[serde(default, rename = "changedFiles")]
        changed_files: u64,
        #[serde(default, rename = "updatedAt")]
        updated_at: String,
        #[serde(default)]
        labels: Vec<RawLabel>,
        #[serde(default)]
        url: String,
        #[serde(default, rename = "latestReviews")]
        latest_reviews: Vec<RawReview>,
    }
    #[derive(Deserialize)]
    struct RawAuthor {
        login: Option<String>,
    }
    #[derive(Deserialize)]
    struct RawReviewRequest {
        #[serde(default)]
        login: Option<String>,
    }
    #[derive(Deserialize)]
    struct RawLabel {
        name: String,
    }
    #[derive(Deserialize)]
    struct RawReview {
        author: RawAuthor,
        state: String,
    }

    let raw: Vec<Raw> = serde_json::from_str(json).context("invalid gh pr list JSON")?;
    let me = current_login.map(|s| s.to_ascii_lowercase());
    Ok(raw
        .into_iter()
        .map(|r| {
            let reviewers: Vec<String> = r
                .review_requests
                .into_iter()
                .filter_map(|rr| rr.login)
                .collect();
            let review_requested_of_me = me
                .as_ref()
                .map(|m| reviewers.iter().any(|r| r.eq_ignore_ascii_case(m)))
                .unwrap_or(false);
            let my_latest_review_state = me.as_ref().and_then(|m| {
                r.latest_reviews
                    .iter()
                    .find(|rv| {
                        rv.author
                            .login
                            .as_deref()
                            .is_some_and(|l| l.eq_ignore_ascii_case(m))
                    })
                    .map(|rv| rv.state.clone())
            });
            crate::types::QueuePr {
                number: r.number,
                title: r.title,
                author: r.author.login.unwrap_or_default(),
                is_draft: r.is_draft,
                state: r.state,
                review_decision: r.review_decision.filter(|s| !s.is_empty()),
                mergeable: r.mergeable.filter(|s| !s.is_empty()),
                merge_state_status: r.merge_state_status.filter(|s| !s.is_empty()),
                additions: r.additions,
                deletions: r.deletions,
                changed_files: r.changed_files,
                updated_at: r.updated_at,
                labels: r.labels.into_iter().map(|l| l.name).collect(),
                reviewers,
                url: r.url,
                head_ref: r.head_ref_name,
                base_ref: r.base_ref_name,
                production_lines: None,
                review_requested_of_me,
                my_latest_review_state,
                checks_state: None,
            }
        })
        .collect())
}
