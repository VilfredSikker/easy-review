use serde::Deserialize;

use crate::cli::CliGitHub;
use crate::error::GhError;

const MAX_PAGES: usize = 10;

const THREADS_QUERY: &str = "query($owner:String!,$name:String!,$pr:Int!,$after:String){repository(owner:$owner,name:$name){pullRequest(number:$pr){reviewThreads(first:100,after:$after){pageInfo{hasNextPage endCursor} nodes{id isResolved comments(first:100){nodes{databaseId}}}}}}}";

const RESOLVE_MUTATION: &str =
    "mutation($id:ID!){resolveReviewThread(input:{threadId:$id}){thread{isResolved}}}";

const UNRESOLVE_MUTATION: &str =
    "mutation($id:ID!){unresolveReviewThread(input:{threadId:$id}){thread{isResolved}}}";

#[derive(Debug, Deserialize)]
struct ThreadsResponse {
    data: ThreadsData,
}

#[derive(Debug, Deserialize)]
struct ThreadsData {
    repository: ThreadsRepo,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ThreadsRepo {
    pull_request: ThreadsPr,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ThreadsPr {
    review_threads: ThreadsConnection,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ThreadsConnection {
    page_info: PageInfo,
    nodes: Vec<ThreadNode>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PageInfo {
    has_next_page: bool,
    end_cursor: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ThreadNode {
    id: String,
    is_resolved: bool,
    comments: ThreadComments,
}

#[derive(Debug, Deserialize)]
struct ThreadComments {
    nodes: Vec<ThreadComment>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ThreadComment {
    database_id: Option<u64>,
}

#[derive(Debug, Deserialize)]
struct MutationResponse {
    data: MutationData,
}

#[derive(Debug, Deserialize)]
struct MutationData {
    #[serde(rename = "resolveReviewThread", alias = "unresolveReviewThread")]
    payload: MutationPayload,
}

#[derive(Debug, Deserialize)]
struct MutationPayload {
    thread: MutatedThread,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct MutatedThread {
    is_resolved: bool,
}

#[derive(Debug, PartialEq, Eq)]
struct ThreadHandle {
    node_id: String,
    resolved: bool,
}

fn local(message: impl Into<String>) -> GhError {
    GhError::Local {
        message: message.into(),
    }
}

fn find_thread(
    json: &str,
    comment_id: u64,
) -> Result<(Option<ThreadHandle>, Option<String>), GhError> {
    let response: ThreadsResponse = serde_json::from_str(json)
        .map_err(|error| local(format!("invalid review threads JSON: {error}")))?;
    let connection = response.data.repository.pull_request.review_threads;
    let found = connection
        .nodes
        .into_iter()
        .find(|thread| {
            thread
                .comments
                .nodes
                .iter()
                .any(|comment| comment.database_id == Some(comment_id))
        })
        .map(|thread| ThreadHandle {
            node_id: thread.id,
            resolved: thread.is_resolved,
        });
    let next = connection
        .page_info
        .has_next_page
        .then_some(connection.page_info.end_cursor)
        .flatten()
        .filter(|cursor| !cursor.is_empty());
    Ok((found, next))
}

fn parse_mutated(json: &str) -> Result<bool, GhError> {
    let response: MutationResponse = serde_json::from_str(json)
        .map_err(|error| local(format!("invalid review thread mutation JSON: {error}")))?;
    Ok(response.data.payload.thread.is_resolved)
}

impl CliGitHub {
    fn review_thread_for_comment(
        &self,
        owner: &str,
        repo: &str,
        pr: u64,
        comment_id: u64,
    ) -> Result<ThreadHandle, GhError> {
        let pr = pr.to_string();
        let mut after: Option<String> = None;
        for _ in 0..MAX_PAGES {
            let mut strings = vec![("owner", owner), ("name", repo)];
            if let Some(cursor) = after.as_deref() {
                strings.push(("after", cursor));
            }
            let json = self.graphql(THREADS_QUERY, &strings, &[("pr", &pr)])?;
            let (found, next) = find_thread(&json, comment_id)?;
            if let Some(handle) = found {
                return Ok(handle);
            }
            match next {
                Some(cursor) => after = Some(cursor),
                None => break,
            }
        }
        Err(GhError::NotFound {
            message: format!("No review thread on this pull request holds comment {comment_id}"),
        })
    }

    pub(crate) fn set_review_thread_resolved(
        &self,
        owner: &str,
        repo: &str,
        pr: u64,
        comment_id: u64,
        resolved: bool,
    ) -> Result<(), GhError> {
        let handle = self.review_thread_for_comment(owner, repo, pr, comment_id)?;
        if handle.resolved == resolved {
            return Ok(());
        }
        let mutation = if resolved {
            RESOLVE_MUTATION
        } else {
            UNRESOLVE_MUTATION
        };
        let json = self.graphql(mutation, &[("id", &handle.node_id)], &[])?;
        if parse_mutated(&json)? == resolved {
            Ok(())
        } else {
            Err(local("GitHub did not change the thread's resolved state"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runner::testing::ScriptedRunner;
    use std::sync::Arc;

    fn ok(body: &str) -> std::io::Result<std::process::Output> {
        Ok(ScriptedRunner::output(
            0,
            format!("HTTP/2.0 200 OK\r\n\r\n{body}"),
            "",
        ))
    }

    fn page(has_next: bool, cursor: &str, threads: &str) -> String {
        format!(
            r#"{{"data":{{"repository":{{"pullRequest":{{"reviewThreads":{{"pageInfo":{{"hasNextPage":{has_next},"endCursor":"{cursor}"}},"nodes":[{threads}]}}}}}}}}}}"#
        )
    }

    fn thread(id: &str, resolved: bool, comment_ids: &[u64]) -> String {
        let comments: Vec<String> = comment_ids
            .iter()
            .map(|id| format!(r#"{{"databaseId":{id}}}"#))
            .collect();
        format!(
            r#"{{"id":"{id}","isResolved":{resolved},"comments":{{"nodes":[{}]}}}}"#,
            comments.join(",")
        )
    }

    fn mutated(name: &str, resolved: bool) -> String {
        format!(r#"{{"data":{{"{name}":{{"thread":{{"isResolved":{resolved}}}}}}}}}"#)
    }

    fn script_threads(runner: &ScriptedRunner, strings: &[&str], body: &str) {
        let query = format!("query={THREADS_QUERY}");
        let mut prefix = vec!["gh", "api", "--include", "graphql", "-f", &query];
        prefix.extend_from_slice(strings);
        runner.script(&prefix, ok(body));
    }

    fn script_mutation(runner: &ScriptedRunner, mutation: &str, body: &str) {
        let query = format!("query={mutation}");
        runner.script(
            &[
                "gh",
                "api",
                "--include",
                "graphql",
                "-f",
                &query,
                "-f",
                "id=PRRT_2",
            ],
            ok(body),
        );
    }

    fn github(runner: &Arc<ScriptedRunner>) -> CliGitHub {
        CliGitHub::new(runner.clone())
    }

    fn mutation_calls(runner: &ScriptedRunner) -> usize {
        runner
            .calls()
            .iter()
            .filter(|call| call.iter().any(|arg| arg.contains("mutation(")))
            .count()
    }

    #[test]
    fn resolving_finds_the_thread_holding_the_comment_and_sends_its_node_id() {
        let runner = Arc::new(ScriptedRunner::new());
        let body = page(
            false,
            "",
            &format!(
                "{},{}",
                thread("PRRT_1", false, &[10]),
                thread("PRRT_2", false, &[20, 21])
            ),
        );
        script_threads(
            &runner,
            &["-f", "owner=o", "-f", "name=r", "-F", "pr=7"],
            &body,
        );
        script_mutation(
            &runner,
            RESOLVE_MUTATION,
            &mutated("resolveReviewThread", true),
        );
        github(&runner)
            .set_review_thread_resolved("o", "r", 7, 21, true)
            .unwrap();
        let calls = runner.calls();
        assert_eq!(calls.len(), 2);
        assert_eq!(
            calls[1],
            vec![
                "gh".to_string(),
                "api".to_string(),
                "--include".to_string(),
                "graphql".to_string(),
                "-f".to_string(),
                format!("query={RESOLVE_MUTATION}"),
                "-f".to_string(),
                "id=PRRT_2".to_string(),
            ]
        );
    }

    #[test]
    fn unresolving_sends_the_unresolve_mutation() {
        let runner = Arc::new(ScriptedRunner::new());
        script_threads(
            &runner,
            &[],
            &page(false, "", &thread("PRRT_2", true, &[20])),
        );
        script_mutation(
            &runner,
            UNRESOLVE_MUTATION,
            &mutated("unresolveReviewThread", false),
        );
        github(&runner)
            .set_review_thread_resolved("o", "r", 7, 20, false)
            .unwrap();
        assert_eq!(mutation_calls(&runner), 1);
        assert!(runner.calls()[1]
            .iter()
            .any(|arg| arg.contains("unresolveReviewThread")));
    }

    #[test]
    fn a_thread_already_in_the_wanted_state_sends_no_mutation() {
        let runner = Arc::new(ScriptedRunner::new());
        script_threads(
            &runner,
            &[],
            &page(false, "", &thread("PRRT_2", true, &[20])),
        );
        github(&runner)
            .set_review_thread_resolved("o", "r", 7, 20, true)
            .unwrap();
        assert_eq!(mutation_calls(&runner), 0);
    }

    #[test]
    fn a_thread_on_a_later_page_is_found_with_the_cursor() {
        let runner = Arc::new(ScriptedRunner::new());
        script_threads(
            &runner,
            &["-f", "owner=o", "-f", "name=r", "-F", "pr=7"],
            &page(true, "CUR1", &thread("PRRT_1", false, &[10])),
        );
        script_threads(
            &runner,
            &[
                "-f",
                "owner=o",
                "-f",
                "name=r",
                "-f",
                "after=CUR1",
                "-F",
                "pr=7",
            ],
            &page(false, "", &thread("PRRT_2", false, &[20])),
        );
        script_mutation(
            &runner,
            RESOLVE_MUTATION,
            &mutated("resolveReviewThread", true),
        );
        github(&runner)
            .set_review_thread_resolved("o", "r", 7, 20, true)
            .unwrap();
        assert_eq!(runner.calls().len(), 3);
    }

    #[test]
    fn a_comment_in_no_thread_is_not_found_and_sends_no_mutation() {
        let runner = Arc::new(ScriptedRunner::new());
        script_threads(
            &runner,
            &[],
            &page(false, "", &thread("PRRT_1", false, &[10])),
        );
        let error = github(&runner)
            .set_review_thread_resolved("o", "r", 7, 99, true)
            .unwrap_err();
        assert!(matches!(error, GhError::NotFound { .. }), "{error:?}");
        assert_eq!(mutation_calls(&runner), 0);
    }

    #[test]
    fn a_refused_mutation_surfaces_its_error() {
        let runner = Arc::new(ScriptedRunner::new());
        script_threads(
            &runner,
            &[],
            &page(false, "", &thread("PRRT_2", false, &[20])),
        );
        let query = format!("query={RESOLVE_MUTATION}");
        runner.script(
            &["gh", "api", "--include", "graphql", "-f", &query],
            Ok(ScriptedRunner::output(
                1,
                "HTTP/2.0 403 Forbidden\r\n\r\n{}",
                "gh: Resource not accessible by integration (HTTP 403)",
            )),
        );
        let error = github(&runner)
            .set_review_thread_resolved("o", "r", 7, 20, true)
            .unwrap_err();
        assert!(matches!(error, GhError::Forbidden { .. }), "{error:?}");
    }

    #[test]
    fn a_mutation_that_leaves_the_state_unchanged_is_an_error() {
        let runner = Arc::new(ScriptedRunner::new());
        script_threads(
            &runner,
            &[],
            &page(false, "", &thread("PRRT_2", false, &[20])),
        );
        script_mutation(
            &runner,
            RESOLVE_MUTATION,
            &mutated("resolveReviewThread", false),
        );
        let error = github(&runner)
            .set_review_thread_resolved("o", "r", 7, 20, true)
            .unwrap_err();
        assert!(matches!(error, GhError::Local { .. }), "{error:?}");
    }
}
