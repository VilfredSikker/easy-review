use std::sync::Arc;

use er_git::FakeGit;

use crate::review::ReviewBatchEntry;
use crate::test_support::InputRunner;
use crate::testing::ScriptedRunner;
use crate::{CliGitHub, GhError, NewLineComment, PrLookup, PrRepository};

const SECRET: &str = "SECRET-BODY";

const DRAFT: &str = r#"{"data":{"viewer":{"login":"me"},"repository":{"pullRequest":{
  "reviews":{"nodes":[{"id":"PRR_1","databaseId":77,"viewerDidAuthor":true,"comments":{"nodes":[
    {"id":"a","path":"x","line":1,"body":"b"}]}}]},
  "reviewThreads":{"nodes":[]},"timelineItems":{"nodes":[]}}}}}"#;

fn scripted(answers: &[&str]) -> (Arc<InputRunner>, CliGitHub) {
    let runner = Arc::new(InputRunner::default());
    for answer in answers {
        runner.script(&[], Ok(ScriptedRunner::output(0, *answer, "")));
    }
    let github = CliGitHub::new(runner.clone());
    (runner, github)
}

fn sent(runner: &InputRunner) -> serde_json::Value {
    let argv = runner.calls().concat().join(" ");
    assert!(!argv.contains(SECRET), "the text is an argument: {argv}");
    let inputs = runner.inputs();
    assert_eq!(inputs.len(), 1, "{inputs:?}");
    serde_json::from_str(&inputs[0]).unwrap()
}

#[test]
fn a_line_comment_is_sent_through_a_file() {
    let (runner, github) = scripted(&[r#"{"id":9}"#]);
    let range = NewLineComment {
        path: "a.rs",
        line_start: 3,
        line_end: Some(5),
        body: SECRET,
        side: "LEFT",
    };
    github
        .post_line_comment("o", "r", 7, range, "abc", None)
        .unwrap();
    assert_eq!(
        sent(&runner),
        serde_json::json!({
            "body": SECRET, "path": "a.rs", "commit_id": "abc",
            "side": "LEFT", "line": 5, "start_line": 3, "start_side": "LEFT",
        })
    );
}

#[test]
fn a_reply_is_sent_through_a_file() {
    let (runner, github) = scripted(&[r#"{"id":9}"#]);
    github.post_reply("o", "r", 7, 42, SECRET, None).unwrap();
    assert_eq!(
        sent(&runner),
        serde_json::json!({ "body": SECRET, "in_reply_to": 42 })
    );
}

#[test]
fn a_pr_wide_comment_is_sent_through_a_file() {
    let (runner, github) = scripted(&[r#"{"id":9}"#]);
    github.post_general("o", "r", 7, SECRET, None).unwrap();
    assert_eq!(sent(&runner), serde_json::json!({ "body": SECRET }));
}

#[test]
fn an_edit_is_sent_through_a_file() {
    let (runner, github) = scripted(&["{}"]);
    github
        .update_review_comment("o", "r", 5, SECRET, "/tmp")
        .unwrap();
    assert_eq!(sent(&runner), serde_json::json!({ "body": SECRET }));

    let (runner, github) = scripted(&["{}"]);
    github.update_issue_comment("o", "r", 5, SECRET).unwrap();
    assert_eq!(sent(&runner), serde_json::json!({ "body": SECRET }));
}

#[test]
fn a_comment_added_to_a_draft_is_sent_through_a_file() {
    let entry = |start_line| ReviewBatchEntry {
        file: "a.rs".into(),
        line: 5,
        start_line,
        body: SECRET.into(),
        side: "RIGHT".into(),
    };
    let (runner, github) = scripted(&[DRAFT, "{}"]);
    github
        .pending_review_add_comment("o", "r", 7, &entry(None))
        .unwrap();
    let payload = sent(&runner);
    assert!(payload["query"]
        .as_str()
        .is_some_and(|query| query.contains("addPullRequestReviewThread")));
    assert_eq!(
        payload["variables"],
        serde_json::json!({
            "review": "PRR_1", "path": "a.rs", "body": SECRET, "side": "RIGHT", "line": 5,
        })
    );

    let (runner, github) = scripted(&[DRAFT, "{}"]);
    github
        .pending_review_add_comment("o", "r", 7, &entry(Some(3)))
        .unwrap();
    let payload = sent(&runner);
    assert_eq!(payload["variables"]["startLine"], 3);
    assert_eq!(payload["variables"]["startSide"], "RIGHT");
}

#[test]
fn a_draft_is_submitted_with_its_summary_in_a_file() {
    let (runner, github) = scripted(&[DRAFT, "{}"]);
    github
        .pending_review_submit("o", "r", 7, "abc", "COMMENT", SECRET)
        .unwrap();
    assert_eq!(
        sent(&runner),
        serde_json::json!({ "event": "COMMENT", "body": SECRET })
    );
}

#[test]
fn an_overview_reads_the_checks_of_the_pr_it_describes() {
    let view = r#"{"number":7,"title":"T","state":"OPEN","reviews":[]}"#;
    for asked in [Some(7), None] {
        let (runner, github) =
            scripted(&[view, r#"[{"name":"ci","state":"SUCCESS","bucket":"pass"}]"#]);
        let overview = github.overview("/tmp", asked).unwrap().unwrap();
        assert_eq!(overview.checks.len(), 1);
        assert_eq!(
            runner.calls()[1],
            ["gh", "pr", "checks", "7", "--json", "name,state,bucket"]
        );
    }
}

#[test]
fn an_overview_carries_a_failed_checks_read_and_not_a_branch_with_no_checks() {
    let view = r#"{"number":7,"title":"T","state":"OPEN","reviews":[]}"#;
    let read = |stderr: &str| {
        let runner = Arc::new(InputRunner::default());
        runner.script(&[], Ok(ScriptedRunner::output(0, view, "")));
        runner.script(&[], Ok(ScriptedRunner::output(1, "", stderr)));
        CliGitHub::new(runner)
            .overview("/tmp", Some(7))
            .unwrap()
            .unwrap()
    };
    let limited = read("gh: API rate limit exceeded (HTTP 403)");
    assert!(limited.checks.is_empty());
    assert!(limited.checks_error.is_some_and(|error| !error.is_empty()));
    let none = read("no checks reported on the 'feature/ledger' branch");
    assert!(none.checks.is_empty());
    assert_eq!(none.checks_error, None);

    let (_, github) = scripted(&[view, "not json"]);
    let garbled = github.overview("/tmp", Some(7)).unwrap().unwrap();
    assert!(garbled
        .checks_error
        .is_some_and(|error| error.contains("gh pr checks")));
}

#[test]
fn an_overview_tells_a_failed_read_from_a_branch_with_no_pr() {
    let failed = |stderr: &str| {
        let runner = Arc::new(InputRunner::default());
        for _ in 0..4 {
            runner.script(&[], Ok(ScriptedRunner::output(1, "", stderr)));
        }
        CliGitHub::new(runner)
    };
    let none = "no pull requests found for branch \"feature/ledger\"";
    assert!(failed(none).overview("/tmp", None).unwrap().is_none());
    assert!(failed(none)
        .overview_no_checks("/tmp", None)
        .unwrap()
        .is_none());
    for stderr in [
        "gh: API rate limit exceeded (HTTP 403)",
        "error connecting to api.github.com",
    ] {
        assert!(
            failed(stderr).overview("/tmp", Some(7)).is_err(),
            "{stderr}"
        );
        assert!(
            failed(stderr).overview_no_checks("/tmp", Some(7)).is_err(),
            "{stderr}"
        );
        assert!(
            failed(stderr)
                .overview_remote("northwind", "ledger", 7)
                .is_err(),
            "{stderr}"
        );
    }
}

#[test]
fn a_failed_thread_read_fails_the_bundle() {
    for stderr in [
        "gh: API rate limit exceeded (HTTP 403)",
        "gh: Resource not accessible (HTTP 403)",
        "error connecting to api.github.com",
    ] {
        for root in [None, Some("/tmp")] {
            let runner = Arc::new(ScriptedRunner::new());
            runner.script(
                &["gh", "api", "--include", "graphql"],
                Ok(ScriptedRunner::output(1, "", stderr)),
            );
            runner.script(
                &["gh", "api", "--include"],
                Ok(ScriptedRunner::output(0, "[]", "")),
            );
            let github = CliGitHub::new(runner);
            let read = github.fetch_pr_comment_bundle("o", "r", 7, root);
            assert!(read.is_err(), "{stderr}: {read:?}");
        }
    }
    let (_, github) = scripted(&["not json"]);
    assert!(github.review_threads_remote("o", "r", 7).is_err());
}

#[test]
fn threads_past_the_first_page_are_read() {
    let page = |id: u64, next: &str| {
        format!(
            r#"{{"data":{{"repository":{{"pullRequest":{{"reviewThreads":{{{next}"nodes":[{{"isResolved":true,"isOutdated":false,"comments":{{"nodes":[{{"fullDatabaseId":"{id}"}}]}}}}]}}}}}}}}}}"#
        )
    };
    let first = page(1, r#""pageInfo":{"hasNextPage":true,"endCursor":"CUR"},"#);
    let last = page(2, r#""pageInfo":{"hasNextPage":false,"endCursor":null},"#);
    let (runner, github) = scripted(&[&first, &last]);
    let threads = github.review_threads("o", "r", 7, "/tmp").unwrap();
    assert!(threads[&1].resolved);
    assert!(threads.get(&2).is_some_and(|thread| thread.resolved));
    let calls = runner.calls();
    assert_eq!(calls.len(), 2, "{calls:?}");
    assert!(calls[1].join(" ").contains("CUR"), "{calls:?}");
}

fn from_origin(url: &str) -> FakeGit {
    FakeGit::default().with_remote_url(Ok(url.to_string()))
}

fn acme() -> FakeGit {
    from_origin("https://github.com/acme/widgets.git")
}

#[test]
fn the_checked_out_branch_pr_is_named_by_its_own_repository() {
    let view = r#"{"number":10,"url":"https://github.com/acme/widgets/pull/10"}"#;
    let (_, github) = scripted(&[view, view]);
    let fork = from_origin("https://github.com/me/widgets.git");
    assert_eq!(
        github.lookup_pr_for_current_branch(&fork, "/tmp").unwrap(),
        PrLookup::Present {
            owner: "acme".into(),
            repo: "widgets".into(),
            number: 10,
        }
    );
    assert_eq!(
        github.get_pr_info(&fork, "/tmp").unwrap(),
        ("me".to_string(), "widgets".to_string(), 10),
        "the storage bucket keeps the checkout's origin"
    );
}

#[test]
fn a_numbered_pr_is_named_by_the_repository_its_checkout_shows() {
    let acme_7 = r#"{"url":"https://github.com/acme/widgets/pull/7"}"#;
    let mine_7 = r#"{"url":"https://github.com/me/widgets/pull/7"}"#;
    let named = |owner: &str, is_origin| PrRepository {
        owner: owner.into(),
        repo: "widgets".into(),
        is_origin,
    };
    let fork = from_origin("https://github.com/me/widgets.git");
    for (git, answers, expected) in [
        (acme(), vec![acme_7], named("acme", true)),
        (fork, vec![acme_7, mine_7], named("acme", false)),
        (
            from_origin("https://github.com/old/widgets.git"),
            vec![acme_7, acme_7],
            named("old", true),
        ),
    ] {
        let (runner, github) = scripted(&answers);
        for _ in 0..2 {
            assert_eq!(github.pr_repository(&git, "/tmp", 7).unwrap(), expected);
        }
        let calls = runner.calls();
        assert_eq!(
            calls.len(),
            answers.len(),
            "a repeat asked again: {calls:?}"
        );
        assert!(!calls[0].contains(&"--repo".to_string()), "{calls:?}");
    }

    let (_, unreadable) = scripted(&["{}"]);
    assert!(unreadable.pr_repository(&acme(), "/tmp", 7).is_err());
}

#[test]
fn a_failed_origin_lookup_is_an_error_and_is_not_held() {
    let shown = r#"{"url":"https://github.com/acme/widgets/pull/7"}"#;
    let answer = |body: &str| Ok(ScriptedRunner::output(0, body, ""));
    let failed = |stderr: &str| Ok(ScriptedRunner::output(1, "", stderr));
    let renamed = from_origin("https://github.com/old/widgets.git");
    let failures = [
        Err(std::io::Error::from(std::io::ErrorKind::TimedOut)),
        failed("error connecting to api.github.com"),
        failed("gh: Bad credentials (HTTP 401)"),
    ];
    for failure in failures {
        let runner = Arc::new(InputRunner::default());
        for scripted in [answer(shown), failure, answer(shown), answer(shown)] {
            runner.script(&[], scripted);
        }
        let github = CliGitHub::new(runner);
        let first = github.pr_repository(&renamed, "/tmp", 7);
        assert!(first.is_err(), "{first:?}");
        let again = github.pr_repository(&renamed, "/tmp", 7).unwrap();
        assert!(again.is_origin, "{again:?}");
    }

    let runner = Arc::new(InputRunner::default());
    runner.script(&[], answer(shown));
    runner.script(
        &[],
        failed("GraphQL: Could not resolve to a PullRequest with the number of 7."),
    );
    let github = CliGitHub::new(runner);
    let absent = github.pr_repository(&renamed, "/tmp", 7).unwrap();
    assert!(!absent.is_origin, "{absent:?}");
}

fn by_branch(branch: &str, rows: &str) -> (Result<PrLookup, GhError>, Vec<String>) {
    let (runner, github) = scripted(&[rows]);
    let found = github.lookup_pr_for_branch(&acme(), "/tmp", branch);
    (found, runner.calls().concat())
}

fn acme_pr(number: u64) -> PrLookup {
    PrLookup::Present {
        owner: "acme".into(),
        repo: "widgets".into(),
        number,
    }
}

#[test]
fn a_named_branch_finds_its_open_pr_even_when_it_is_a_number() {
    let (found, argv) = by_branch(
        "123",
        r#"[{"number":9,"state":"MERGED","headRefName":"123","isCrossRepository":false},
            {"number":11,"state":"OPEN","headRefName":"123","isCrossRepository":false},
            {"number":12,"state":"OPEN","headRefName":"1234","isCrossRepository":false}]"#,
    );
    assert_eq!(found.unwrap(), acme_pr(11));
    let argv = argv.join(" ");
    assert!(argv.contains("--repo acme/widgets --head 123"), "{argv}");

    let (found, _) = by_branch(
        "b",
        r#"[{"number":9,"state":"MERGED","headRefName":"b","isCrossRepository":false}]"#,
    );
    assert_eq!(found.unwrap(), acme_pr(9));
    assert_eq!(by_branch("b", "[]").0.unwrap(), PrLookup::Absent);
}

#[test]
fn a_named_branch_with_no_single_pr_of_its_own_is_refused() {
    for rows in [
        r#"[{"number":9,"state":"OPEN","headRefName":"b","isCrossRepository":false},
            {"number":11,"state":"OPEN","headRefName":"b","isCrossRepository":false}]"#,
        r#"[{"number":9,"state":"OPEN","headRefName":"b","isCrossRepository":true}]"#,
        "not json",
    ] {
        let (found, _) = by_branch("b", rows);
        assert!(found.is_err(), "{rows}: {found:?}");
    }
}
