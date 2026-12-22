use std::process::Output;
use std::sync::{Arc, Mutex, PoisonError};

use er_git::FakeGit;
use er_github::ports::Ports;
use er_github::testing::ScriptedRunner;
use er_github::{CliGitHub, GhCall, GhRunner};

use super::github_sync::{pr_tab, WAIT};
use crate::actor::WorkspaceDeps;
use crate::protocol::{Command, ReviewEvent, SyncSource, TabContext};
use crate::spawn;

struct Checkout {
    shown: &'static str,
    on_origin: Option<&'static str>,
    calls: Mutex<Vec<String>>,
}

impl Checkout {
    fn new(shown: &'static str, on_origin: Option<&'static str>) -> Arc<Self> {
        Arc::new(Self {
            shown,
            on_origin,
            calls: Mutex::default(),
        })
    }

    fn api_calls(&self) -> Vec<String> {
        let calls = self.calls.lock().unwrap_or_else(PoisonError::into_inner);
        calls
            .iter()
            .filter(|call| call.starts_with("api ") && !call.contains("rate_limit"))
            .cloned()
            .collect()
    }
}

impl GhRunner for Checkout {
    fn run(&self, call: &GhCall<'_>) -> std::io::Result<Output> {
        let argv = call.args.join(" ");
        self.calls
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(argv.clone());
        let ok = |body: String| Ok(ScriptedRunner::output(0, body, ""));
        let view = |url: &str| {
            let number = url.rsplit('/').next().unwrap_or_default();
            ok(format!(r#"{{"number":{number},"url":"{url}"}}"#))
        };
        if argv.starts_with("pr view") && argv.contains("url") {
            return match (argv.contains("--repo"), self.on_origin) {
                (false, _) => view(self.shown),
                (true, Some(url)) => view(url),
                (true, None) => Ok(ScriptedRunner::output(
                    1,
                    "",
                    "GraphQL: Could not resolve to a PullRequest with the number of 7.",
                )),
            };
        }
        if argv.contains("/comments") || argv.contains("-X PATCH") {
            return ok(
                r#"{"id":501,"created_at":"2026-01-01T00:00:00Z","user":{"login":"you"}}"#.into(),
            );
        }
        Err(std::io::Error::other(format!("unscripted: {argv}")))
    }

    fn spawn_detached(&self, _args: &[String], _dir: Option<&str>) -> std::io::Result<()> {
        Ok(())
    }
}

fn origin(url: &str) -> Arc<dyn er_git::Git> {
    Arc::new(
        FakeGit::default()
            .with_is_merge_in_progress(false)
            .with_remote_url(Ok(url.to_string())),
    )
}

const FORK: &str = "https://github.com/me/widgets.git";
const UPSTREAM_PR: &str = "https://github.com/acme/widgets/pull/7";
const FORK_PR: &str = "https://github.com/me/widgets/pull/7";

fn numbered_tab(bucket: &str) -> TabContext {
    TabContext {
        is_remote: false,
        remote_repo: None,
        local_branch_view: Some("pr/7".to_string()),
        ..pr_tab(bucket)
    }
}

fn with_bucket(test: impl FnOnce(&str, &str) -> anyhow::Result<()>) -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let bucket = dir.path().join("bucket");
    std::fs::create_dir_all(&bucket)?;
    let root = dir.path().to_string_lossy().into_owned();
    er_store::root::with_process_test_storage_root(dir.path(), || {
        test(&bucket.to_string_lossy(), &root)
    })
}

fn general(context: TabContext) -> Command {
    Command::PostGithubPrComment {
        context,
        body: "hello".to_string(),
        client_id: None,
    }
}

#[test]
fn a_numbered_tab_that_shows_the_upstream_pr_never_writes_to_the_forks() -> anyhow::Result<()> {
    with_bucket(|bucket, _| {
        for on_origin in [Some(FORK_PR), None] {
            let context = || numbered_tab(bucket);
            let commands = [
                general(context()),
                Command::GetPendingReview { context: context() },
                Command::SubmitGithubPrDecision {
                    context: context(),
                    event: ReviewEvent::Comment,
                    summary: "hello".to_string(),
                    expected_head: "abc123".to_string(),
                },
                Command::SyncGithubComments {
                    context: context(),
                    source: SyncSource::Manual { force: false },
                },
            ];
            for command in commands {
                let sent = format!("{command:?}");
                let gh = Checkout::new(UPSTREAM_PR, on_origin);
                let github = Arc::new(CliGitHub::new(gh.clone()));
                let handle = spawn(WorkspaceDeps::new(Ports {
                    git: origin(FORK),
                    github,
                }));
                let reply = handle.send_and_wait_with(command, WAIT);
                assert_eq!(gh.api_calls(), Vec::<String>::new(), "{sent}: {reply:?}");
                let refused = reply.err().map(|error| error.to_string());
                let named = refused
                    .as_ref()
                    .is_some_and(|text| text.contains("acme/widgets#7") && text.contains("origin"));
                assert!(named, "{sent}: {refused:?}");
            }
        }
        Ok(())
    })
}

#[test]
fn a_numbered_tab_posts_where_origin_and_the_shown_pr_agree() -> anyhow::Result<()> {
    let renamed = "https://github.com/acme/gadgets/pull/7";
    let cases = [
        ("git@github.com:Acme/widgets.git", UPSTREAM_PR, None),
        ("https://github.com/acme/widgets", renamed, Some(renamed)),
    ];
    with_bucket(|bucket, _| {
        for (remote, shown, on_origin) in cases {
            let gh = Checkout::new(shown, on_origin);
            let handle = spawn(WorkspaceDeps::new(Ports {
                git: origin(remote),
                github: Arc::new(CliGitHub::new(gh.clone())),
            }));
            handle.send_and_wait_with(general(numbered_tab(bucket)), WAIT)?;
            let calls = gh.api_calls();
            assert_eq!(calls.len(), 1, "{calls:?}");
            let path = "repos/acme/widgets/issues/7/comments";
            assert!(calls[0].to_lowercase().contains(path), "{calls:?}");
        }
        Ok(())
    })
}

#[test]
fn a_working_tab_posts_to_the_pr_its_checkout_shows() -> anyhow::Result<()> {
    with_bucket(|bucket, _| {
        let gh = Checkout::new(UPSTREAM_PR, Some(FORK_PR));
        let handle = spawn(WorkspaceDeps::new(Ports {
            git: origin(FORK),
            github: Arc::new(CliGitHub::new(gh.clone())),
        }));
        let working = |pr_number| TabContext {
            local_branch_view: None,
            pr_number,
            ..numbered_tab(bucket)
        };
        for pr_number in [None, Some(7)] {
            handle.send_and_wait_with(general(working(pr_number)), WAIT)?;
        }
        let calls = gh.api_calls();
        assert_eq!(calls.len(), 2, "{calls:?}");
        for call in &calls {
            assert!(
                call.contains("repos/acme/widgets/issues/7/comments"),
                "{calls:?}"
            );
        }
        Ok(())
    })
}

#[cfg(unix)]
#[test]
fn a_summary_of_the_upstream_pr_leaves_the_forks_description_alone() -> anyhow::Result<()> {
    with_bucket(|bucket, root| {
        let context = TabContext {
            repo_root: root.to_string(),
            ..numbered_tab(bucket)
        };
        let gh = Checkout::new(UPSTREAM_PR, Some(FORK_PR));
        let github = Arc::new(CliGitHub::new(gh.clone()));
        super::branch_tab_posts::run_summary(&context, origin(FORK), github)?;
        assert_eq!(gh.api_calls(), Vec::<String>::new());
        Ok(())
    })
}
