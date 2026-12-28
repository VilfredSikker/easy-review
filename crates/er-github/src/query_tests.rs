use std::sync::Arc;

use crate::checks::{check_rollups_query, parse_check_rollups};
use crate::comments::THREAD_STATES_QUERY;
use crate::feedback::{
    smaller_page, PR_FEEDBACK_QUERY, PR_LIST_QUERY, PR_THREADS_QUERY, REACTORS_QUERY,
};
use crate::lookup::{
    parse_pr_list_summary_page, parse_pr_summary, pr_list_summary_query, pr_summary_query,
    PrListState, PR_PAGE_SIZE,
};
use crate::overview::{parse_pr_status, pr_status_query};
use crate::query_cost::{points, requests};
use crate::testing::ScriptedRunner;
use crate::{CliGitHub, GhError, Vote, Voter};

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

#[test]
fn the_thread_query_reads_the_viewers_thumbs_at_the_same_cost() {
    assert_eq!(
        no_spaces(THREAD_STATES_QUERY),
        "query($owner:String!,$name:String!,$pr:Int!,$after:String){repository(owner:$owner,name:$name){pullRequest(number:$pr){reviewThreads(first:100,after:$after){pageInfo{hasNextPage endCursor} nodes{isResolved isOutdated comments(first:100){nodes{fullDatabaseId reactionGroups{content viewerHasReacted}}}}}}}}"
    );
    assert_eq!(requests(THREAD_STATES_QUERY), 101);
    assert_eq!(points(THREAD_STATES_QUERY), 1);
}

#[test]
fn each_feedback_query_costs_one_point() {
    assert_eq!((requests(PR_LIST_QUERY), points(PR_LIST_QUERY)), (1, 1));
    assert_eq!(
        (requests(PR_FEEDBACK_QUERY), points(PR_FEEDBACK_QUERY)),
        (53, 1)
    );
    assert_eq!(
        (requests(PR_THREADS_QUERY), points(PR_THREADS_QUERY)),
        (51, 1)
    );
    for (query, asked) in [(PR_FEEDBACK_QUERY, 23), (PR_THREADS_QUERY, 21)] {
        let small = smaller_page(query);
        assert!(small.contains("reviewThreads(first:20,"), "{small}");
        assert_eq!((requests(&small), points(&small)), (asked, 1));
    }
    assert_eq!((requests(REACTORS_QUERY), points(REACTORS_QUERY)), (2, 1));
    for query in [
        PR_LIST_QUERY,
        PR_FEEDBACK_QUERY,
        PR_THREADS_QUERY,
        REACTORS_QUERY,
    ] {
        assert!(
            query.contains("rateLimit{cost remaining resetAt}"),
            "{query}"
        );
    }
}

fn scripted(answers: &[&str]) -> (Arc<ScriptedRunner>, CliGitHub) {
    let runner = Arc::new(ScriptedRunner::new());
    for answer in answers {
        runner.script(&["gh", "api"], Ok(ScriptedRunner::output(0, *answer, "")));
    }
    let github = CliGitHub::new(runner.clone());
    (runner, github)
}

fn assert_shapes_redacted(runner: &ScriptedRunner) {
    for call in runner.calls() {
        let shaped = crate::ledger::shape(&call[1..]);
        assert!(
            !shaped.contains("northwind") && !shaped.contains("ledger") && !shaped.contains("IC_"),
            "{shaped}"
        );
    }
}

fn pr_page(numbers: &[u64], cursor: &str, more: bool) -> String {
    let nodes: Vec<String> = numbers
        .iter()
        .map(|n| {
            format!(
                r#"{{"number":{n},"state":"MERGED","mergedAt":"2026-09-10T12:00:00Z","closedAt":"2026-09-10T12:00:00Z","author":{{"__typename":"Bot","login":"northwind-bot"}},"headRefOid":"abc","mergeCommit":{{"oid":"def"}},"reviewThreads":{{"totalCount":3}}}}"#
            )
        })
        .collect();
    format!(
        r#"{{"data":{{"repository":{{"pullRequests":{{"pageInfo":{{"hasNextPage":{more},"endCursor":"{cursor}"}},"nodes":[{}]}}}}}}}}"#,
        nodes.join(",")
    )
}

#[test]
fn the_pr_list_pages_to_the_limit() {
    let first = pr_page(&[1, 2], "c1", true);
    let second = pr_page(&[3, 4], "c2", true);
    let (runner, github) = scripted(&[&first, &second]);

    let prs = github.pr_list("northwind", "ledger", 3).expect("two pages");

    let numbers: Vec<u64> = prs.iter().map(|pr| pr.number).collect();
    assert_eq!(numbers, vec![1, 2, 3]);
    assert_eq!(prs[0].author.as_deref(), Some("northwind-bot[bot]"));
    assert_eq!(prs[0].merge_commit_oid.as_deref(), Some("def"));
    assert_eq!(prs[0].review_threads, 3);
    assert!(runner.calls()[1].contains(&"after=c1".to_string()));
    assert_shapes_redacted(&runner);
}

fn feedback_page(thread_comment: u64, cursor: &str, more: bool) -> String {
    format!(
        r#"{{"data":{{"repository":{{"pullRequest":{{
"reviewThreads":{{"pageInfo":{{"hasNextPage":{more},"endCursor":"{cursor}"}},"nodes":[
{{"isResolved":true,"isOutdated":true,"resolvedBy":{{"login":"ada-test"}},"path":"src/a.rs","line":null,"originalLine":4,"diffSide":"RIGHT",
"comments":{{"nodes":[
{{"id":"IC_1","fullDatabaseId":"{thread_comment}","author":{{"__typename":"Bot","login":"github-actions"}},"authorAssociation":"NONE","createdAt":"2026-09-10T12:00:00Z","body":"finding","replyTo":null,
"reactionGroups":[{{"content":"THUMBS_UP","viewerHasReacted":false,"reactors":{{"totalCount":0}}}},{{"content":"THUMBS_DOWN","viewerHasReacted":true,"reactors":{{"totalCount":2}}}},{{"content":"HEART","viewerHasReacted":true,"reactors":{{"totalCount":5}}}}]}},
{{"id":"IC_2","fullDatabaseId":"9","author":null,"authorAssociation":"MEMBER","createdAt":"","body":"reply","replyTo":{{"fullDatabaseId":"{thread_comment}"}},"reactionGroups":[]}}
]}}}}]}},
"reviews":{{"nodes":[{{"state":"APPROVED","author":{{"__typename":"User","login":"ada-test"}},"authorAssociation":"OWNER"}}]}},
"comments":{{"nodes":[{{"id":"IC_3","fullDatabaseId":"11","author":{{"__typename":"User","login":"ada-test"}},"authorAssociation":"OWNER","createdAt":"","body":"summary","reactionGroups":[]}}]}}
}}}}}}}}"#
    )
}

#[test]
fn pr_feedback_parses_threads_reviews_and_summary_comments() {
    let page = feedback_page(7, "c1", false);
    let (runner, github) = scripted(&[&page]);

    let feedback = github
        .pr_feedback("northwind", "ledger", 12)
        .expect("one page");

    assert!(!feedback.truncated);
    let thread = &feedback.threads[0];
    assert!(thread.resolved && thread.outdated);
    assert_eq!(thread.resolved_by.as_deref(), Some("ada-test"));
    assert_eq!((thread.line, thread.original_line), (None, Some(4)));
    let root = &thread.comments[0];
    assert_eq!(root.id, Some(7));
    assert_eq!(root.node_id, "IC_1");
    assert_eq!(root.author.as_deref(), Some("github-actions[bot]"));
    assert!(root.author_is_bot);
    assert_eq!((root.votes_up, root.votes_down), (0, 2));
    assert!(root.viewer_down && !root.viewer_up);
    assert_eq!(thread.comments[1].reply_to, Some(7));
    assert_eq!(thread.comments[1].author, None);
    assert_eq!(feedback.reviews[0].state, "APPROVED");
    assert_eq!(feedback.comments[0].id, Some(11));
    assert!(runner.calls()[0].contains(&"pr=12".to_string()));
    assert_shapes_redacted(&runner);
}

#[test]
fn pr_feedback_stops_at_four_pages_and_says_it_was_cut() {
    let pages: Vec<String> = (1..=5)
        .map(|n| feedback_page(n, &format!("c{n}"), true))
        .collect();
    let answers: Vec<&str> = pages.iter().map(String::as_str).collect();
    let (runner, github) = scripted(&answers);

    let feedback = github
        .pr_feedback("northwind", "ledger", 12)
        .expect("four pages");

    assert_eq!(runner.calls().len(), 4);
    assert_eq!(feedback.threads.len(), 4);
    assert_eq!(feedback.reviews.len(), 1);
    assert!(feedback.truncated);
    let asks_reviews = |call: &[String]| call.iter().any(|a| a.contains("reviews(last:30)"));
    let calls = runner.calls();
    assert!(asks_reviews(&calls[0]));
    assert!(calls[1..].iter().all(|call| !asks_reviews(call)));
}

#[test]
fn an_oversize_feedback_page_is_read_again_smaller() {
    let page = feedback_page(7, "c1", false);
    let runner = Arc::new(ScriptedRunner::new());
    runner.script(
        &["gh", "api"],
        Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "command output exceeds byte limit",
        )),
    );
    runner.script(&["gh", "api"], Ok(ScriptedRunner::output(0, page, "")));
    let github = CliGitHub::new(runner.clone());

    let feedback = github
        .pr_feedback("northwind", "ledger", 12)
        .expect("the smaller page");

    assert_eq!(feedback.threads.len(), 1);
    let calls = runner.calls();
    assert_eq!(calls.len(), 2);
    let asked = |call: &[String], size: &str| call.iter().any(|a| a.contains(size));
    assert!(asked(&calls[0], "reviewThreads(first:50,"));
    assert!(asked(&calls[1], "reviewThreads(first:20,"));
}

#[test]
fn a_feedback_page_too_large_twice_is_an_error() {
    let huge = "x".repeat(4 * 1024 * 1024 + 1);
    let (runner, github) = scripted(&[&huge, &huge]);

    let error = github
        .pr_feedback("northwind", "ledger", 12)
        .expect_err("still too large");

    assert!(matches!(error, GhError::TooLarge { .. }), "{error:?}");
    assert_eq!(runner.calls().len(), 2);
}

#[test]
fn voters_are_read_fifty_comments_at_a_time_and_say_when_cut() {
    let answer = r#"{"data":{"nodes":[{"fullDatabaseId":"7",
"up":{"totalCount":1,"nodes":[{"user":null}]},
"down":{"totalCount":1,"nodes":[{"user":{"login":"ada-test"}}]}},
{"fullDatabaseId":"8","up":{"totalCount":21,"nodes":[]},"down":{"totalCount":0,"nodes":[]}},
{"fullDatabaseId":"9","up":{"totalCount":1,"nodes":[{"user":{"login":"bo-test"}}]},"down":null},null,{}]}}"#;
    let (runner, github) = scripted(&[answer, r#"{"data":{"nodes":[]}}"#]);
    let ids: Vec<String> = (0..51).map(|n| format!("IC_{n}")).collect();

    let reacted = github.reactors(&ids).expect("two batches");

    assert_eq!(reacted.len(), 3);
    assert_eq!((reacted[0].id, reacted[0].truncated), (7, false));
    assert_eq!(
        reacted[0].voters,
        vec![Voter {
            login: "ada-test".to_string(),
            vote: Vote::Down
        }]
    );
    assert_eq!((reacted[1].id, reacted[1].truncated), (8, true));
    assert_eq!(
        reacted[2].voters,
        vec![Voter {
            login: "bo-test".to_string(),
            vote: Vote::Up
        }]
    );
    let calls = runner.calls();
    let sent = |call: &[String]| call.iter().filter(|a| a.starts_with("ids[]=")).count();
    assert_eq!((sent(&calls[0]), sent(&calls[1])), (50, 1));
    assert_eq!(
        crate::ledger::shape(&calls[0][1..]),
        crate::ledger::shape(&calls[1][1..])
    );
    assert_shapes_redacted(&runner);
}

#[test]
fn a_rest_review_comment_carries_its_reactions_and_association() {
    let comments: Vec<crate::GitHubComment> = crate::comments::parse_paginated(
        r#"[{"id":1,"body":"b","user":{"login":"ada-test"},"created_at":"","updated_at":"",
"author_association":"COLLABORATOR","reactions":{"url":"u","total_count":3,"+1":1,"-1":2,"heart":0}}]"#,
    )
    .expect("parses");
    assert_eq!(
        comments[0].reactions,
        Some(crate::VoteCounts {
            plus_one: 1,
            minus_one: 2,
            total_count: 3
        })
    );
    assert_eq!(
        comments[0].author_association.as_deref(),
        Some("COLLABORATOR")
    );
}
