use std::sync::Arc;
use std::time::{Duration, Instant};

use er_core::pr_open_entry::PrOpenFreshness;
use er_github::{FakeGitHub, GhError};

use super::*;

fn settled(registry: &AppRegistry) -> bool {
    lock(&registry.pr_open_in_flight).is_empty()
        && registry
            .remote_in_flight
            .lock()
            .map(|set| set.is_empty())
            .unwrap_or(false)
}

fn wait_until_settled(registry: &AppRegistry) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if settled(registry) && !lock(&registry.failed).is_empty() {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("the prefetch did not finish");
}

fn count(github: &FakeGitHub, name: &str) -> usize {
    github
        .calls()
        .iter()
        .filter(|call| call.split('(').next() == Some(name))
        .count()
}

#[test]
fn a_failed_remote_prefetch_is_not_retried_by_the_next_hover() {
    let github = Arc::new(FakeGitHub::default().with_overview_remote(Ok(None)));
    let registry = Arc::new(AppRegistry::in_memory(Ports::with_github(github.clone())));
    let hover = || {
        registry
            .send(AppCommand::PrefetchRemoteOpenTarget {
                owner: "acme".into(),
                repo: "widgets".into(),
                number: 7,
            })
            .map(drop)
    };
    assert!(hover().is_ok());
    wait_until_settled(&registry);
    let after_first = github.calls().len();
    assert!(
        count(&github, "overview_remote") == 1,
        "{:?}",
        github.calls()
    );
    for _ in 0..5 {
        assert!(hover().is_ok());
    }
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(github.calls().len(), after_first, "{:?}", github.calls());
}

#[test]
fn a_failed_local_prefetch_waits_unless_the_pr_moved() {
    let github = Arc::new(FakeGitHub::default().with_pr_diff(Err(GhError::Timeout)));
    let registry = Arc::new(AppRegistry::in_memory(Ports::with_github(github.clone())));
    let hover = |head: &str| {
        registry
            .send(AppCommand::PrefetchOpenTarget {
                project_id: "p".into(),
                repo_root: "/repo".into(),
                pr_number: 7,
                freshness: PrOpenFreshness {
                    base_branch: "main".into(),
                    head_branch: "feat".into(),
                    head_oid: head.into(),
                    updated_at: "2026-12-07T10:00:00Z".into(),
                },
            })
            .map(drop)
    };
    assert!(hover("a1").is_ok());
    wait_until_settled(&registry);
    assert_eq!(count(&github, "pr_diff"), 1, "{:?}", github.calls());
    for _ in 0..5 {
        assert!(hover("a1").is_ok());
    }
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(count(&github, "pr_diff"), 1, "{:?}", github.calls());
    assert!(hover("b2").is_ok());
    let deadline = Instant::now() + Duration::from_secs(5);
    while count(&github, "pr_diff") < 2 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(count(&github, "pr_diff"), 2, "{:?}", github.calls());
}
