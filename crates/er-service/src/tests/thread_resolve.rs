use std::sync::Arc;

use er_core::annotations::{ErGithubComments, GithubComment};
use er_github::{FakeGitHub, GhError};

use super::github_sync::{actor, pr_tab, WAIT};
use crate::handle::WorkspaceError;
use crate::protocol::{Command, Reply};

fn seed(dir: &tempfile::TempDir, github_id: Option<u64>, resolved: bool) -> String {
    let bucket = dir.path().join("bucket");
    std::fs::create_dir_all(&bucket).unwrap();
    er_engine::test_support::write_sidecar_json::<ErGithubComments>(
        &bucket,
        serde_json::json!({
            "version": 1,
            "diff_hash": "",
            "github": {
                "pr_number": 7,
                "owner": "acme",
                "repo": "widgets",
                "last_synced": ""
            },
            "comments": [{
                "id": "gh-99",
                "timestamp": "2026-01-01T00:00:00Z",
                "file": "src/b.rs",
                "hunk_index": 0,
                "line_start": 2,
                "line_content": "b-new",
                "comment": "parent",
                "github_id": github_id,
                "author": "you",
                "source": "github",
                "side": "RIGHT",
                "resolved": resolved
            }]
        }),
    );
    bucket.to_string_lossy().into_owned()
}

fn row(bucket: &str) -> GithubComment {
    let store = er_engine::store_registry::store();
    let scope = er_store::Scope::dir(bucket).unwrap();
    let er_store::Loaded::Found(stored) =
        er_engine::ai::annotation_store::load_github_comments(&store, &scope).unwrap()
    else {
        panic!("the comments file is missing");
    };
    stored.value.comments[0].clone()
}

fn resolve(handle: &crate::WorkspaceHandle, bucket: &str) -> Result<Reply, WorkspaceError> {
    handle.send_and_wait_with(
        Command::ResolveThread {
            context: pr_tab(bucket),
            id: "gh-99".to_string(),
        },
        WAIT,
    )
}

#[test]
fn resolving_a_posted_comment_resolves_its_thread_on_github_then_the_row() {
    let dir = tempfile::tempdir().unwrap();
    er_engine::storage::with_process_test_storage_root(dir.path(), || {
        let bucket = seed(&dir, Some(4242), false);
        let github = Arc::new(FakeGitHub::default().with_set_review_thread_resolved(Ok(())));
        let handle = actor(&github);
        let reply = resolve(&handle, &bucket).unwrap();
        assert!(matches!(reply, Reply::ThreadChanged { .. }), "{reply:?}");
        assert_eq!(
            github.calls(),
            [
                r#"set_review_thread_resolved(owner="acme", repo="widgets", pr=7, comment_id=4242, resolved=true)"#,
                "invalidate_comments()"
            ]
        );
        assert!(row(&bucket).resolved);
    });
}

#[test]
fn a_refused_resolve_leaves_the_row_open() {
    let dir = tempfile::tempdir().unwrap();
    er_engine::storage::with_process_test_storage_root(dir.path(), || {
        let bucket = seed(&dir, Some(4242), false);
        let github = Arc::new(FakeGitHub::default().with_set_review_thread_resolved(Err(
            GhError::Forbidden {
                message: "no write access".to_string(),
            },
        )));
        let handle = actor(&github);
        let error = resolve(&handle, &bucket).unwrap_err();
        assert!(error.to_string().contains("no write access"), "{error}");
        assert!(!row(&bucket).resolved);
    });
}

#[test]
fn unresolving_clears_the_thread_on_github_then_the_row() {
    let dir = tempfile::tempdir().unwrap();
    er_engine::storage::with_process_test_storage_root(dir.path(), || {
        let bucket = seed(&dir, Some(4242), true);
        let github = Arc::new(FakeGitHub::default().with_set_review_thread_resolved(Ok(())));
        let handle = actor(&github);
        handle
            .send_and_wait_with(
                Command::SetGithubThreadResolved {
                    context: pr_tab(&bucket),
                    id: "gh-99".to_string(),
                    resolved: false,
                },
                WAIT,
            )
            .unwrap();
        assert!(github.calls()[0].ends_with("comment_id=4242, resolved=false)"));
        assert!(!row(&bucket).resolved);
    });
}

#[test]
fn a_comment_never_posted_resolves_locally_without_a_github_call() {
    let dir = tempfile::tempdir().unwrap();
    er_engine::storage::with_process_test_storage_root(dir.path(), || {
        let bucket = seed(&dir, None, false);
        let github = Arc::new(FakeGitHub::default());
        let handle = actor(&github);
        resolve(&handle, &bucket).unwrap();
        assert!(github.calls().is_empty(), "{:?}", github.calls());
        assert!(row(&bucket).resolved);
    });
}
