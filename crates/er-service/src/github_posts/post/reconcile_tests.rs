use std::collections::HashSet;
use std::sync::Mutex;

use super::*;

struct ScriptedPoster {
    listed: Vec<ListedGitHubComment>,
    posts: Mutex<usize>,
}

impl ScriptedPoster {
    fn new(listed: Vec<ListedGitHubComment>) -> Self {
        Self {
            listed,
            posts: Mutex::new(0),
        }
    }

    fn posts(&self) -> usize {
        self.posts.lock().map_or(0, |n| *n)
    }
}

impl GitHubCommentPoster for ScriptedPoster {
    fn post(&self, _request: &GitHubPostRequest) -> GitHubPostOutcome {
        if let Ok(mut n) = self.posts.lock() {
            *n += 1;
        }
        GitHubPostOutcome::Posted {
            github_id: 900,
            created_at: er_core::clock::now_rfc3339(),
            author: "you".to_string(),
        }
    }

    fn list(&self, _request: &GitHubPostRequest) -> Result<Vec<ListedGitHubComment>> {
        Ok(self.listed.clone())
    }

    fn viewer_login(&self, _request: &GitHubPostRequest) -> Result<String> {
        Ok("you".to_string())
    }
}

fn line_request() -> GitHubPostRequest {
    GitHubPostRequest {
        client_id: "line-1".to_string(),
        pr: PrPostTarget {
            owner: "northwind".to_string(),
            repo: "ledger".to_string(),
            pr: 7,
            repo_root: None,
        },
        target: GitHubPostTarget::Line {
            path: "src/ledger.rs".to_string(),
            line_start: 2,
            line_end: 2,
            side: "RIGHT".to_string(),
        },
        body: "here".to_string(),
        expected_head: None,
    }
}

fn pending_after_window() -> PendingGitHubPost {
    let request = line_request();
    PendingGitHubPost {
        started_at: er_core::clock::now_rfc3339(),
        not_before_epoch: 0,
        known_ids: HashSet::new(),
        bodies: vec![request.body.clone()],
        request,
    }
}

fn on_line(id: u64, author: &str) -> ListedGitHubComment {
    ListedGitHubComment {
        id,
        body: "here".to_string(),
        author: author.to_string(),
        created_at: er_core::clock::now_rfc3339(),
        path: Some("src/ledger.rs".to_string()),
        line: Some(2),
        start_line: None,
        original_line: Some(2),
        original_start_line: None,
        side: Some("RIGHT".to_string()),
        in_reply_to_id: None,
    }
}

#[test]
fn a_resent_line_comment_adopts_the_viewers_landed_copy() {
    let poster = ScriptedPoster::new(vec![on_line(41, "someone-else"), on_line(42, "you")]);
    let pending = pending_after_window();
    let execution = execute_comment_post(&poster, &line_request(), Some(&pending));
    assert_eq!(
        execution,
        GitHubPostExecution::Adopted {
            comment: on_line(42, "you")
        }
    );
    assert_eq!(poster.posts(), 0);
}

#[test]
fn a_resent_line_comment_does_not_adopt_another_users_identical_comment() {
    let poster = ScriptedPoster::new(vec![on_line(41, "someone-else")]);
    let pending = pending_after_window();
    let execution = execute_comment_post(&poster, &line_request(), Some(&pending));
    assert!(
        matches!(
            execution,
            GitHubPostExecution::Post(GitHubPostOutcome::Posted { github_id: 900, .. })
        ),
        "{execution:?}"
    );
    assert_eq!(poster.posts(), 1);
}

#[test]
fn a_resent_line_comment_does_not_adopt_one_on_another_line() {
    let mut elsewhere = on_line(43, "you");
    elsewhere.line = Some(3);
    elsewhere.original_line = Some(3);
    let poster = ScriptedPoster::new(vec![elsewhere]);
    let pending = pending_after_window();
    let execution = execute_comment_post(&poster, &line_request(), Some(&pending));
    assert!(
        matches!(
            execution,
            GitHubPostExecution::Post(GitHubPostOutcome::Posted { .. })
        ),
        "{execution:?}"
    );
    assert_eq!(poster.posts(), 1);
}
