use std::sync::Arc;

use crate::checks::{check_rollups_query, parse_check_rollups};
use crate::lookup::{
    parse_pr_list_summary_page, parse_pr_summary, pr_list_summary_query, pr_summary_query,
    PrListState, PR_PAGE_SIZE,
};
use crate::overview::{parse_pr_status, pr_status_query};
use crate::query_cost::points;
use crate::testing::ScriptedRunner;
use crate::CliGitHub;

fn no_spaces(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[test]
fn the_pr_list_page_asks_only_for_what_the_sidebar_and_inbox_read() {
    assert_eq!(
        no_spaces(&pr_list_summary_query(PrListState::Open, 100)),
        "query($owner:String!,$name:String!,$after:String){repository(owner:$owner,name:$name){pullRequests(states:[OPEN],first:100,after:$after,orderBy:{field:CREATED_AT,direction:DESC}){pageInfo{hasNextPage endCursor} nodes{number title headRefName baseRefName headRefOid updatedAt state isDraft mergedAt reviewDecision author{login} assignees(first:10){nodes{login}} reviewRequests(first:25){nodes{requestedReviewer{...on User{login} ...on Bot{login}}}} latestReviews(first:50){nodes{author{login} state}}}}} rateLimit{cost remaining resetAt}}"
    );
    assert!(
        pr_list_summary_query(PrListState::Closed, 50).contains("states:[CLOSED,MERGED],first:50")
    );
}

#[test]
fn a_pr_list_page_costs_three_points_and_a_single_pr_one() {
    assert_eq!(
        points(&pr_list_summary_query(PrListState::Open, PR_PAGE_SIZE)),
        3
    );
    assert_eq!(points(&pr_list_summary_query(PrListState::Closed, 50)), 2);
    assert_eq!(points(&pr_summary_query()), 1);
}

#[test]
fn the_rollup_batch_asks_for_the_state_alone_and_costs_one_point() {
    assert_eq!(
        no_spaces(&check_rollups_query(&[7, 12])),
        "query($owner:String!,$name:String!){repository(owner:$owner,name:$name){pr7:pullRequest(number:7){number commits(last:1){nodes{commit{statusCheckRollup{state}}}}} pr12:pullRequest(number:12){number commits(last:1){nodes{commit{statusCheckRollup{state}}}}}} rateLimit{cost remaining resetAt}}"
    );
    let full: Vec<u64> = (1..=crate::checks::ROLLUP_BATCH as u64).collect();
    assert_eq!(points(&check_rollups_query(&full)), 1);
}

#[test]
fn the_status_query_keeps_counts_and_drops_nested_lists() {
    let query = no_spaces(&pr_status_query());
    assert_eq!(
        query,
        "query($owner:String!,$name:String!,$number:Int!){repository(owner:$owner,name:$name){pullRequest(number:$number){number title body state isDraft url createdAt reviewDecision mergeable mergeStateStatus headRefName headRefOid baseRefName isCrossRepository author{login} autoMergeRequest{mergeMethod} labels(first:50){nodes{name}} reviewRequests(first:50){nodes{requestedReviewer{__typename ...on User{login} ...on Bot{login} ...on Team{slug name organization{login}}}}} commits(last:1){totalCount} comments(last:5){totalCount nodes{author{login} body createdAt url}} reviews(last:100){totalCount nodes{author{login} state body submittedAt commit{oid}}}}} rateLimit{cost remaining resetAt}}"
    );
    assert!(query.contains("commits(last:1){totalCount}"), "{query}");
    assert!(
        query.contains("comments(last:5){totalCount nodes{author{login} body createdAt url}}"),
        "{query}"
    );
    assert!(!query.contains("reactionGroups"), "{query}");
    assert!(!query.contains("authors"), "{query}");
    assert!(
        query.contains("rateLimit{cost remaining resetAt}"),
        "{query}"
    );
    assert_eq!(points(&query), 1);
}

const LIST_PAGE: &str = r#"{"data":{"repository":{"pullRequests":{"pageInfo":{"hasNextPage":true,"endCursor":"Y3Vyc29yOjE="},"nodes":[
{"number":1506,"title":"Stack bottom","headRefName":"a","baseRefName":"main","headRefOid":"abc","updatedAt":"2026-09-10T12:30:43Z","state":"OPEN","isDraft":false,"mergedAt":null,"reviewDecision":"REVIEW_REQUIRED","author":{"login":"will"},
 "assignees":{"nodes":[{"login":"me"}]},
 "reviewRequests":{"nodes":[{"requestedReviewer":{"login":"carol"}},{"requestedReviewer":{}},{"requestedReviewer":null}]},
 "latestReviews":{"nodes":[{"author":{"login":"bo"},"state":"APPROVED"},{"author":null,"state":"COMMENTED"}]}},
{"number":1507,"title":"Ghost","headRefName":"b","baseRefName":"a","headRefOid":"def","updatedAt":"2026-09-11T00:00:00Z","state":"OPEN","isDraft":true,"mergedAt":null,"reviewDecision":"","author":null,
 "assignees":{"nodes":[]},"reviewRequests":{"nodes":[]},"latestReviews":{"nodes":[]}}
]}},"rateLimit":{"cost":3,"remaining":4990,"resetAt":"2026-12-07T12:00:00Z"}}}"#;

#[test]
fn a_list_page_parses_into_summaries_and_its_cursor() {
    let page = parse_pr_list_summary_page(LIST_PAGE).expect("parses");
    assert_eq!(page.next.as_deref(), Some("Y3Vyc29yOjE="));
    assert_eq!(page.prs.len(), 2);
    let pr = &page.prs[0];
    assert_eq!(pr.number, 1506);
    assert_eq!(pr.head_ref, "a");
    assert_eq!(pr.base_ref, "main");
    assert_eq!(pr.head_oid, "abc");
    assert_eq!(pr.author, "will");
    assert_eq!(pr.assignees, vec!["me".to_string()]);
    assert_eq!(pr.requested_reviewers, vec!["carol".to_string()]);
    assert_eq!(pr.review_decision.as_deref(), Some("REVIEW_REQUIRED"));
    assert_eq!(
        pr.latest_reviews,
        vec![("bo".to_string(), "APPROVED".to_string())]
    );
    let ghost = &page.prs[1];
    assert_eq!(ghost.author, "");
    assert!(ghost.is_draft);
    assert_eq!(
        ghost.review_decision, None,
        "an empty decision is no decision"
    );
}

#[test]
fn the_last_page_has_no_cursor() {
    let last = LIST_PAGE.replace(r#""hasNextPage":true"#, r#""hasNextPage":false"#);
    assert_eq!(parse_pr_list_summary_page(&last).unwrap().next, None);
}

#[test]
fn the_list_pages_by_cursor_up_to_the_limit() {
    let runner = Arc::new(ScriptedRunner::new());
    runner.script(&["gh", "api"], Ok(ScriptedRunner::output(0, LIST_PAGE, "")));
    let second = LIST_PAGE
        .replace(r#""hasNextPage":true"#, r#""hasNextPage":false"#)
        .replace("1506", "1400")
        .replace("1507", "1401");
    runner.script(&["gh", "api"], Ok(ScriptedRunner::output(0, second, "")));
    let github = CliGitHub::new(runner.clone());

    let prs = github
        .pr_list_summaries("o", "r", PrListState::Open, 200)
        .expect("two pages");

    let numbers: Vec<u64> = prs.iter().map(|p| p.number).collect();
    assert_eq!(numbers, vec![1506, 1507, 1400, 1401]);
    let calls = runner.calls();
    assert_eq!(calls.len(), 2);
    assert!(calls[0].contains(&"owner=o".to_string()), "{calls:?}");
    assert!(calls[0].contains(&"name=r".to_string()), "{calls:?}");
    assert!(
        !calls[0].iter().any(|a| a.starts_with("after=")),
        "{calls:?}"
    );
    assert!(
        calls[1].contains(&"after=Y3Vyc29yOjE=".to_string()),
        "{calls:?}"
    );
    assert_eq!(
        runner.timeouts(),
        vec![std::time::Duration::from_secs(60); 2],
        "each page keeps the list's 60 s bound"
    );
}

#[test]
fn paging_stops_when_the_cursor_does_not_move_or_a_page_is_empty() {
    let runner = Arc::new(ScriptedRunner::new());
    runner.script(&["gh", "api"], Ok(ScriptedRunner::output(0, LIST_PAGE, "")));
    runner.script(&["gh", "api"], Ok(ScriptedRunner::output(0, LIST_PAGE, "")));
    let github = CliGitHub::new(runner.clone());
    let prs = github
        .pr_list_summaries("o", "r", PrListState::Open, 200)
        .expect("stuck cursor");
    assert_eq!(prs.len(), 2);
    assert_eq!(
        runner.calls().len(),
        2,
        "the repeated cursor ends the paging"
    );

    let empty = r#"{"data":{"repository":{"pullRequests":{"pageInfo":{"hasNextPage":true,"endCursor":"x"},"nodes":[]}}}}"#;
    let runner = Arc::new(ScriptedRunner::new());
    runner.script(&["gh", "api"], Ok(ScriptedRunner::output(0, empty, "")));
    let github = CliGitHub::new(runner.clone());
    let prs = github
        .pr_list_summaries("o", "r", PrListState::Open, 200)
        .expect("empty page");
    assert!(prs.is_empty());
    assert_eq!(runner.calls().len(), 1);
}

#[test]
fn a_short_limit_asks_for_a_short_page_and_stops() {
    let runner = Arc::new(ScriptedRunner::new());
    runner.script(&["gh", "api"], Ok(ScriptedRunner::output(0, LIST_PAGE, "")));
    let github = CliGitHub::new(runner.clone());

    let prs = github
        .pr_list_summaries("o", "r", PrListState::Closed, 2)
        .expect("one page");

    assert_eq!(prs.len(), 2);
    let calls = runner.calls();
    assert_eq!(calls.len(), 1, "the limit is reached on the first page");
    assert!(
        calls[0]
            .iter()
            .any(|a| a.contains("states:[CLOSED,MERGED],first:2,")),
        "{calls:?}"
    );
}

#[test]
fn a_single_pr_summary_parses_and_a_missing_one_is_an_error() {
    let one = r#"{"data":{"repository":{"pullRequest":{"number":7,"title":"T","headRefName":"f","state":"MERGED","isDraft":false,"mergedAt":"2026-09-10T12:30:43Z","author":{"login":"a"},"assignees":{"nodes":[]},"reviewRequests":{"nodes":[]},"latestReviews":{"nodes":[]}}}}}"#;
    let pr = parse_pr_summary(one).expect("parses");
    assert_eq!(pr.number, 7);
    assert_eq!(pr.merged_at.as_deref(), Some("2026-09-10T12:30:43Z"));
    assert!(parse_pr_summary(r#"{"data":{"repository":{"pullRequest":null}}}"#).is_err());
}

#[test]
fn rollups_parse_per_pr_with_no_checks_as_none() {
    let json = r#"{"data":{"repository":{
        "pr12":{"number":12,"commits":{"nodes":[{"commit":{"statusCheckRollup":{"state":"FAILURE"}}}]}},
        "pr7":{"number":7,"commits":{"nodes":[{"commit":{"statusCheckRollup":null}}]}},
        "pr9":null
    },"rateLimit":{"cost":1,"remaining":4000,"resetAt":"2026-12-07T12:00:00Z"}}}"#;
    assert_eq!(
        parse_check_rollups(json).unwrap(),
        vec![(7, None), (12, Some("FAILURE".to_string()))]
    );
}

#[test]
fn rollups_run_one_call_per_hundred_prs() {
    let runner = Arc::new(ScriptedRunner::new());
    let answer = r#"{"data":{"repository":{}}}"#;
    runner.script(&["gh", "api"], Ok(ScriptedRunner::output(0, answer, "")));
    runner.script(&["gh", "api"], Ok(ScriptedRunner::output(0, answer, "")));
    let github = CliGitHub::new(runner.clone());
    let numbers: Vec<u64> = (1..=150).collect();

    github
        .pr_check_rollups("o", "r", &numbers)
        .expect("two batches");

    assert_eq!(runner.calls().len(), 2);
}

const STATUS: &str = r#"{"data":{"repository":{"pullRequest":{
"number":42,"title":"Fix","body":"b","state":"OPEN","isDraft":false,"url":"https://github.com/o/r/pull/42","createdAt":"2026-06-01T00:00:00Z",
"reviewDecision":"APPROVED","mergeable":"MERGEABLE","mergeStateStatus":"CLEAN","headRefName":"fix","headRefOid":"abc","baseRefName":"main","isCrossRepository":false,
"author":{"login":"contributor"},"autoMergeRequest":{"mergeMethod":"SQUASH"},
"labels":{"nodes":[{"name":"bug"},{"name":"p1"}]},
"reviewRequests":{"nodes":[{"requestedReviewer":{"__typename":"User","login":"dana"}},{"requestedReviewer":{"__typename":"Team","slug":"core","name":"Core","organization":{"login":"acme"}}},{"requestedReviewer":null}]},
"commits":{"totalCount":12},
"comments":{"totalCount":31,"nodes":[{"author":{"login":"alice"},"body":"hi","createdAt":"2026-06-02T00:00:00Z","url":"u1"},{"author":{"login":"bob"},"body":"one nit","createdAt":"2026-06-03T00:00:00Z","url":"u2"}]},
"reviews":{"totalCount":2,"nodes":[{"author":{"login":"carol"},"state":"CHANGES_REQUESTED","body":"","submittedAt":"2026-06-02T09:00:00Z","commit":{"oid":"old"}},{"author":{"login":"carol"},"state":"APPROVED","body":"lgtm now","submittedAt":"2026-06-03T09:00:00Z","commit":{"oid":"abc"}}]}
}},"rateLimit":{"cost":1,"remaining":4999,"resetAt":"2026-12-07T12:00:00Z"}}}"#;

#[test]
fn the_status_bundle_reads_the_hand_written_answer() {
    let bundle = parse_pr_status(STATUS).expect("parses");
    let overview = &bundle.overview;
    assert_eq!(overview.number, 42);
    assert_eq!(overview.author, "contributor");
    assert_eq!(overview.labels, vec!["bug".to_string(), "p1".to_string()]);
    assert_eq!(overview.auto_merge_method.as_deref(), Some("SQUASH"));
    assert_eq!(overview.merge_state_status.as_deref(), Some("CLEAN"));
    assert_eq!(overview.commit_count, 12);
    assert_eq!(overview.review_requests.len(), 2);
    assert!(!overview.review_requests[0].is_team);
    assert_eq!(overview.review_requests[0].reviewer, "dana");
    assert!(overview.review_requests[1].is_team);
    assert_eq!(overview.review_requests[1].reviewer, "acme/core");
    assert_eq!(bundle.comments_count, 31);
    assert_eq!(bundle.comments.len(), 2);
    assert_eq!(bundle.comments[1].body, "one nit");
    assert_eq!(bundle.reviews_count, 2);
    assert_eq!(bundle.reviews[1].commit_oid.as_deref(), Some("abc"));
}

#[test]
fn a_status_answer_with_no_pull_request_is_an_error() {
    assert!(parse_pr_status(r#"{"data":{"repository":{"pullRequest":null}}}"#).is_err());
}
