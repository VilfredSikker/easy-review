use crate::app_records::app_owner::ChangeHook;
use crate::app_records::sidebar::{
    CheckSummary, FailedCheckSummary, GhCommentSummary, GhReviewSummary, GhReviewerSummary,
    GithubStatusRecord,
};

/// Fetch all GitHub status data for a PR. The status bundle, `gh pr checks` and
/// the repo merge settings run in parallel; a failing check then adds one
/// check-runs call for its details.
/// Returns None when the status bundle fails (e.g. no network, a rate limit,
/// gh not authed), or when any later lookup hits a rate limit. Other lookup
/// failures are non-fatal — the snapshot still populates.
pub(crate) fn fetch_github_status(
    github: &dyn er_github::GitHub,
    owner: &str,
    repo: &str,
    number: u64,
    on_change: &ChangeHook,
) -> Option<GithubStatusRecord> {
    let t = std::time::Instant::now();
    // The independent lookups run concurrently. The branch and merge-queue
    // lookups after this need the PR state, so they wait for the bundle.
    let (bundle_res, checks, repo_merge) = std::thread::scope(|s| {
        let b = s.spawn(|| github.pr_status_remote(owner, repo, number));
        let c = s.spawn(|| github.pr_checks_remote(owner, repo, number));
        let r = s.spawn(|| github.cached_repo_merge_settings(owner, repo));
        (b.join().ok(), c.join().ok(), r.join().ok().flatten())
    });
    let bundle = bundle_res?.ok()?;
    let checks = match checks {
        Some(Err(er_github::GhError::RateLimited { .. })) => return None,
        Some(checks) => checks.unwrap_or_default(),
        None => Vec::new(),
    };
    let overview = bundle.overview;
    let head_branch_exists =
        head_branch_exists_after_close(github, owner, repo, &overview, repo_merge.as_ref());
    let (base_has_merge_queue, in_merge_queue) =
        merge_queue_status(github, owner, repo, number, &overview)?;
    let can_bypass_rules =
        can_bypass_rules(github, owner, repo, number, &overview, base_has_merge_queue);
    let comments = bundle.comments;
    let reviews = bundle.reviews;
    let comments_count = bundle.comments_count;
    let reviews_count = bundle.reviews_count;
    on_change(
        "gh_status_fetch",
        &[
            ("owner", owner.to_string()),
            ("repo", repo.to_string()),
            ("number", number.to_string()),
            ("ms", t.elapsed().as_millis().to_string()),
        ],
    );

    // Most recent 5, newest last in the source — keep the trailing 5.
    let recent_comments: Vec<GhCommentSummary> = comments
        .iter()
        .rev()
        .take(5)
        .map(|c| GhCommentSummary {
            author: c.author.clone(),
            body: c.body.clone(),
            created_at: c.created_at.clone(),
            url: c.url.clone(),
        })
        .collect();
    let recent_reviews: Vec<GhReviewSummary> = reviews
        .iter()
        .rev()
        .take(5)
        .map(|r| GhReviewSummary {
            author: r.author.clone(),
            state: r.state.clone(),
            body: r.body.clone(),
            submitted_at: r.submitted_at.clone(),
        })
        .collect();

    let failed_checks = failed_check_details(
        owner,
        repo,
        &overview.head_ref_oid,
        &checks,
        |owner, repo, head| github.failed_checks_remote(owner, repo, head),
    )?;
    let check_summaries: Vec<CheckSummary> = checks.into_iter().map(CheckSummary::from).collect();
    let reviewers = github_reviewers(&overview, &reviews);
    let body_gaps = er_core::pr_template::missing_template_headings(
        &overview.body,
        github
            .cached_pr_template(owner, repo, &overview.base_ref_name)
            .as_deref(),
    );

    // ISO-8601-ish timestamp using only std. Format: seconds since epoch as
    // string — frontend renders as "x sec ago". Avoids pulling in chrono.
    let last_updated = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()
        .map(|d| d.as_secs().to_string());

    Some(GithubStatusRecord {
        owner: owner.to_string(),
        repo: repo.to_string(),
        number,
        url: overview.url,
        state: overview.state,
        is_draft: overview.is_draft,
        title: overview.title,
        body: overview.body,
        body_gaps,
        failed_checks,
        author: overview.author,
        head_ref: overview.head_ref_name,
        base_ref: overview.base_ref_name,
        review_decision: overview.review_decision,
        mergeable: overview.mergeable,
        labels: overview.labels,
        checks: check_summaries,
        comments_count,
        reviews_count,
        recent_comments,
        recent_reviews,
        last_updated,
        is_authored_by_me: false,
        merge_state_status: overview.merge_state_status,
        head_oid: overview.head_ref_oid,
        is_cross_repository: overview.is_cross_repository,
        auto_merge_method: overview.auto_merge_method,
        head_branch_exists,
        repo_merge: repo_merge.map(Into::into),
        in_merge_queue,
        base_has_merge_queue,
        can_bypass_rules,
        created_at: overview.created_at,
        commit_count: overview.commit_count,
        reviewers,
        fetch_ticket: 0,
    })
}

fn failed_check_details(
    owner: &str,
    repo: &str,
    head_oid: &str,
    checks: &[er_github::CheckRun],
    fetch: impl FnOnce(&str, &str, &str) -> Result<Vec<er_github::FailedCheck>, er_github::GhError>,
) -> Option<Vec<FailedCheckSummary>> {
    if head_oid.is_empty() || !checks.iter().any(er_github::check_run_is_failing) {
        return Some(Vec::new());
    }
    let fetched = match fetch(owner, repo, head_oid) {
        Err(er_github::GhError::RateLimited { .. }) => return None,
        fetched => fetched.unwrap_or_default(),
    };
    Some(fetched.into_iter().map(FailedCheckSummary::from).collect())
}

/// Delete/Restore branch only make sense once a same-repo PR is merged or
/// closed, so the extra `gh api` lookup runs only then. A fork's branch is
/// never looked up in the base repo: a same-named branch there is a different
/// branch (ADR 0040).
fn head_branch_exists_after_close(
    github: &dyn er_github::GitHub,
    owner: &str,
    repo: &str,
    overview: &er_github::PrOverviewFull,
    repo_merge: Option<&er_github::actions::RepoMergeSettings>,
) -> Option<bool> {
    if overview.state == "OPEN" || overview.head_ref_name.is_empty() || overview.is_cross_repository
    {
        return None;
    }
    // GitHub deletes the branch a moment after the merge on such repos.
    let deleting_itself =
        overview.state == "MERGED" && repo_merge.is_some_and(|s| s.delete_branch_on_merge);
    github.cached_remote_branch_exists(owner, repo, &overview.head_ref_name, deleting_itself)
}

/// `(base has a merge queue, PR is in it)` for an open PR. Queue presence is
/// cached per repo and base; the membership lookup costs a `gh` call, so it
/// runs only on a base that has a queue.
fn merge_queue_status(
    github: &dyn er_github::GitHub,
    owner: &str,
    repo: &str,
    number: u64,
    overview: &er_github::PrOverviewFull,
) -> Option<(bool, bool)> {
    let has_queue = overview.state == "OPEN"
        && github.cached_base_has_merge_queue(owner, repo, &overview.base_ref_name) == Some(true);
    if !has_queue {
        return Some((false, false));
    }
    match github.pr_in_merge_queue(owner, repo, number) {
        Err(er_github::GhError::RateLimited { .. }) => None,
        queued => Some((true, queued.unwrap_or(false))),
    }
}

/// Only a blocked PR can use a bypass, so other states skip the lookup. A
/// merge-queue base is skipped too: `--admin` there merges past the queue.
fn can_bypass_rules(
    github: &dyn er_github::GitHub,
    owner: &str,
    repo: &str,
    number: u64,
    overview: &er_github::PrOverviewFull,
    base_has_merge_queue: bool,
) -> bool {
    overview.state == "OPEN"
        && !base_has_merge_queue
        && overview.merge_state_status.as_deref() == Some("BLOCKED")
        && github.cached_viewer_can_bypass(owner, repo, &overview.base_ref_name, number)
            == Some(true)
}

/// The reviewer list for a PR. The author is left out: their reviews are
/// replies on their own PR, not reviews of it.
pub fn github_reviewers(
    overview: &er_github::PrOverviewFull,
    reviews: &[er_github::PrReview],
) -> Vec<GhReviewerSummary> {
    er_github::pr_reviewers(&overview.author, &overview.review_requests, reviews)
        .into_iter()
        .map(|r| GhReviewerSummary {
            reviewer: r.reviewer,
            is_team: r.is_team,
            requested: r.requested,
            state: r.state,
            commit_oid: r.commit_oid,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    fn check(conclusion: &str) -> er_github::CheckRun {
        er_github::CheckRun {
            name: "ci".to_string(),
            status: "COMPLETED".to_string(),
            conclusion: conclusion.to_string(),
            ..Default::default()
        }
    }

    #[test]
    fn no_failing_check_makes_no_call() {
        let calls = Cell::new(0);
        let details = failed_check_details("o", "r", "abc", &[check("SUCCESS")], |_, _, _| {
            calls.set(calls.get() + 1);
            Ok(Vec::new())
        });
        assert_eq!(details.map(|d| d.len()), Some(0));
        assert_eq!(calls.get(), 0);
    }

    #[test]
    fn a_fetch_error_leaves_the_details_empty() {
        let details = failed_check_details("o", "r", "abc", &[check("FAILURE")], |_, _, _| {
            Err(er_github::GhError::Network {
                message: "gh down".into(),
            })
        });
        assert_eq!(details.map(|d| d.len()), Some(0));
    }

    #[test]
    fn a_failing_check_maps_the_fetched_runs() {
        let details = failed_check_details("o", "r", "abc", &[check("FAILURE")], |o, r, sha| {
            assert_eq!((o, r, sha), ("o", "r", "abc"));
            Ok(vec![er_github::FailedCheck {
                name: "lint".to_string(),
                summary: "2 errors".to_string(),
                url: Some("https://ci/lint".to_string()),
            }])
        });
        let details = details.unwrap_or_default();
        assert_eq!(details.len(), 1);
        assert_eq!(details[0].name, "lint");
        assert_eq!(details[0].summary, "2 errors");
    }

    fn limited() -> er_github::GhError {
        er_github::GhError::RateLimited {
            reset_epoch_secs: Some(1_003),
            kind: er_github::RateKind::OverBudget,
            message: String::new(),
        }
    }

    fn open_pr() -> er_github::PrStatusBundle {
        er_github::PrStatusBundle {
            overview: er_github::PrOverviewFull {
                number: 7,
                title: "t".into(),
                body: String::new(),
                state: "OPEN".into(),
                is_draft: false,
                author: "a".into(),
                url: String::new(),
                review_decision: None,
                mergeable: None,
                head_ref_name: "feat".into(),
                base_ref_name: "main".into(),
                labels: Vec::new(),
                merge_state_status: None,
                head_ref_oid: "abc".into(),
                is_cross_repository: false,
                auto_merge_method: None,
                created_at: None,
                review_requests: Vec::new(),
                commit_count: 1,
            },
            comments: Vec::new(),
            comments_count: 0,
            reviews: Vec::new(),
            reviews_count: 0,
        }
    }

    fn status_with(github: er_github::FakeGitHub) -> Option<GithubStatusRecord> {
        let hook = |_: &str, _: &[(&str, String)]| {};
        fetch_github_status(&github, "o", "r", 7, &hook)
    }

    fn scripted() -> er_github::FakeGitHub {
        er_github::FakeGitHub::default()
            .with_pr_status_remote(Ok(open_pr()))
            .with_cached_repo_merge_settings(None)
            .with_cached_viewer_can_bypass(None)
            .with_cached_pr_template(None)
    }

    #[test]
    fn a_rate_limit_partway_through_the_fetch_publishes_nothing() {
        let failing_details = scripted()
            .with_pr_checks_remote(Ok(vec![check("FAILURE")]))
            .with_failed_checks_remote(Err(limited()))
            .with_cached_base_has_merge_queue(Some(false));
        assert!(status_with(failing_details).is_none());

        let queue = scripted()
            .with_pr_checks_remote(Ok(vec![check("SUCCESS")]))
            .with_cached_base_has_merge_queue(Some(true))
            .with_pr_in_merge_queue(Err(limited()));
        assert!(status_with(queue).is_none());

        let fine = scripted()
            .with_pr_checks_remote(Ok(vec![check("SUCCESS")]))
            .with_cached_base_has_merge_queue(Some(true))
            .with_pr_in_merge_queue(Ok(true));
        assert!(status_with(fine).is_some_and(|status| status.in_merge_queue));
    }
}
