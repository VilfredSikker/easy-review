use std::sync::Arc;

use super::*;
use crate::tests::{review_flow_test_state, ReviewFlowTestDir};

/// Both prefetch commands go to the app registry, which warms its caches
/// through the service's ports.
#[test]
fn the_prefetch_commands_route_with_the_feature_on() {
    use er_engine::github::FakeGitHub;
    use std::time::{Duration, Instant};

    let wait_for = |ready: &dyn Fn() -> bool| {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !ready() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        ready()
    };
    let dir = ReviewFlowTestDir::new();
    let Ok(tmp) = tempfile::tempdir() else {
        panic!("temp dir");
    };
    er_engine::storage::with_process_test_storage_root(tmp.path(), || {
        let hint = PrOpenHint {
            base_ref: "main".to_string(),
            head_ref: "feature".to_string(),
            head_oid: "head-1".to_string(),
            updated_at: "2026-11-15T00:00:00Z".to_string(),
            title: "T".to_string(),
            author: "octo".to_string(),
        };
        let github = Arc::new(
            FakeGitHub::default()
                .with_pr_diff(Ok("diff --git a/y b/y\n".to_string()))
                .with_pr_commits(Ok(Vec::new()))
                .with_pr_head_oid_remote(Ok("head-1".to_string()))
                .with_overview_remote(Ok(Some(er_engine::github::PrOverviewData {
                    number: 7,
                    title: hint.title.clone(),
                    state: "OPEN".to_string(),
                    author: hint.author.clone(),
                    base_branch: hint.base_ref.clone(),
                    head_branch: hint.head_ref.clone(),
                    url: String::new(),
                    body: String::new(),
                    checks: Vec::new(),
                    reviewers: Vec::new(),
                })))
                .with_pr_diff_remote(Ok("diff --git a/x b/x\n".to_string()))
                .with_commits_remote(Ok(Vec::new())),
        );
        let ports = er_engine::ports::Ports {
            git: Arc::new(
                er_git::FakeGit::default().with_rev_parse_verify(Ok(Some("base".to_string()))),
            ),
            github: github.clone(),
        };
        let mut state = review_flow_test_state(&dir);
        let settings = dir.path().join("config.toml");
        state.service = crate::service::test_host(ports, settings, &state.app_owner);
        let project_id = state
            .app_owner
            .ensure_remote_project("acme/widgets")
            .expect("project");
        let repo_root = projects::load()
            .projects
            .iter()
            .find(|p| p.id == project_id)
            .map(|p| p.root_path.clone())
            .expect("the project is saved");

        prefetch_remote_pr_open_impl("acme".into(), "widgets".into(), 7, &state)
            .expect("remote prefetch");
        prefetch_pr_open_impl(project_id.clone(), 7, hint, &state).expect("local prefetch");

        let registry = state.service.registry();
        let key = er_engine::pr_open_entry::PrOpenCacheKey {
            project_id: project_id.clone(),
            repo_root,
            pr_number: 7,
        };
        assert!(
            wait_for(&|| registry
                .remote_pr_open_entry("acme", "widgets", 7)
                .is_some()),
            "the remote prefetch did not reach the registry"
        );
        // Wait for the registry's save too, so it lands under this root.
        let saved = || {
            er_engine::pr_open_cache::load_persisted_pr_open_cache()
                .ok()
                .flatten()
                .is_some_and(|map| map.contains_key(&key))
        };
        assert!(
            wait_for(&saved),
            "the local prefetch did not reach the registry"
        );
        assert!(registry.pr_open_entry(&key).is_some());
        let calls = github.calls();
        for sent in ["pr_diff_remote", "overview_remote", "pr_diff", "pr_commits"] {
            assert!(
                calls
                    .iter()
                    .any(|call| call.split('(').next() == Some(sent)),
                "{sent} did not go through the port: {calls:?}"
            );
        }
    });
}

/// The open path resolves the project and sends to the actor.
#[test]
fn the_service_open_path_opens_through_the_actor() {
    let dir = ReviewFlowTestDir::new();
    let Ok(tmp) = tempfile::tempdir() else {
        panic!("temp dir");
    };
    er_engine::storage::with_process_test_storage_root(tmp.path(), || {
        let diff = "diff --git a/a.rs b/a.rs\n--- a/a.rs\n+++ b/a.rs\n@@ -1 +1 @@\n-a\n+b\n";
        let github = Arc::new(
            er_engine::github::FakeGitHub::default()
                .with_pr_state(Ok("OPEN".to_string()))
                .with_pr_diff_remote(Ok(diff.to_string())),
        );
        let github_port: Arc<dyn er_engine::github::GitHub> = github.clone();
        let mut state = review_flow_test_state(&dir);
        let ports = er_engine::ports::Ports::with_github(github_port);
        let settings = dir.path().join("config.toml");
        state.service = crate::service::test_host(ports, settings, &state.app_owner);
        let result = service_open_pr_url(
            &state,
            "https://github.com/acme/widgets/pull/7".to_string(),
            None,
        );
        assert!(result.is_ok(), "the service open path failed: {result:?}");
        // The open resolves the target, then loads the new tab's diff and
        // fills its PR section, which no prefetch warmed.
        assert_eq!(
            github.calls(),
            vec![
                "pr_state(owner=\"acme\", repo=\"widgets\", number=7)",
                "pr_head_oid_remote(owner=\"acme\", repo=\"widgets\", pr=7)",
                "pr_diff_remote(owner=\"acme\", repo=\"widgets\", number=7)",
                "pr_head_oid_remote(owner=\"acme\", repo=\"widgets\", pr=7)",
                "overview_remote(owner=\"acme\", repo=\"widgets\", number=7)",
                "commits_remote(owner=\"acme\", repo=\"widgets\", number=7, limit=250)",
            ]
        );
    });
}
