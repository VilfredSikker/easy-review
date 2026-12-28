use std::sync::Arc;

use er_git::FakeGit;
use er_github::ports::Ports;
use er_github::{CreatedComment, FakeGitHub, GhError, PendingReview, PrLookup};

use super::github_sync::{calls_named, line_two, overview, pr_tab, RAW, WAIT};
use crate::deps::WorkspaceDeps;
use crate::github_posts::post::NO_PR_FOR_COMMENT;
use crate::protocol::{
    AnnotationTarget, Command, PrRef, Reply, ReviewEvent, SyncSource, TabContext,
};
use crate::{spawn, WorkspaceHandle};

const CHECKED_OUT: u64 = 10;
const SHOWN: u64 = 11;

fn present(number: u64) -> PrLookup {
    PrLookup::Present {
        owner: "acme".to_string(),
        repo: "widgets".to_string(),
        number,
    }
}

fn branch_tab(bucket: &str) -> TabContext {
    TabContext {
        is_remote: false,
        remote_repo: None,
        pr_number: None,
        local_branch_view: Some("b".to_string()),
        ..pr_tab(bucket)
    }
}

fn github(shown: Result<PrLookup, GhError>) -> Arc<FakeGitHub> {
    let created = CreatedComment {
        id: 501,
        created_at: "2026-01-01T00:00:00Z".to_string(),
        author: "you".to_string(),
    };
    let bundle = er_github::PrCommentBundle {
        comments: Vec::new(),
        threads: std::collections::HashMap::new(),
    };
    Arc::new(
        FakeGitHub::default()
            .with_lookup_pr_for_current_branch(Ok(present(CHECKED_OUT)))
            .with_lookup_pr_for_branch(shown)
            .with_pending_review(Ok(PendingReview::default()))
            .with_pending_review_add_comment(Ok(()))
            .with_pr_head_oid(Ok("abc123".to_string()))
            .with_post_general(Ok(created.clone()))
            .with_post_line_comment(Ok(created))
            .with_submit_review(Ok(()))
            .with_overview_no_checks(Ok(Some(overview("author"))))
            .with_pr_comment_bundle_cached(Ok(Arc::new(bundle))),
    )
}

fn actor(github: &Arc<FakeGitHub>) -> WorkspaceHandle {
    let git: Arc<dyn er_git::Git> = Arc::new(
        FakeGit::default()
            .with_is_merge_in_progress(false)
            .with_diff_against_branch(Ok(RAW.to_string())),
    );
    let github: Arc<dyn er_github::GitHub> = github.clone();
    spawn(WorkspaceDeps::new(Ports { git, github }))
}

fn commands(bucket: &str) -> Vec<Command> {
    let context = || branch_tab(bucket);
    vec![
        Command::PostGithubPrComment {
            context: context(),
            body: "for b".to_string(),
            client_id: None,
        },
        Command::PostGithubLineComment {
            context: context(),
            target: line_two(),
            body: "for b".to_string(),
            client_id: None,
        },
        Command::AddComment {
            context: context(),
            target: target(),
            body: "for b".to_string(),
            side: None,
            client_id: None,
        },
        Command::PromoteToComment {
            context: context(),
            id: "q-1".to_string(),
            body: None,
        },
        Command::GetPendingReview { context: context() },
        Command::AddPendingReviewComment {
            context: context(),
            target: line_two(),
            body: "for b".to_string(),
            expected_head: "abc123".to_string(),
        },
        Command::SubmitGithubPrDecision {
            context: context(),
            event: ReviewEvent::Comment,
            summary: "for b".to_string(),
            expected_head: "abc123".to_string(),
        },
        Command::SyncGithubComments {
            context: context(),
            source: SyncSource::Manual { force: false },
        },
    ]
}

fn target() -> AnnotationTarget {
    AnnotationTarget {
        file: "src/b.rs".to_string(),
        hunk_idx: 0,
        line_num: Some(2),
        line_num_end: None,
    }
}

fn ask(handle: &WorkspaceHandle, bucket: &str) -> anyhow::Result<()> {
    let question = Command::AddQuestion {
        context: branch_tab(bucket),
        target: target(),
        body: "private".to_string(),
        side: None,
        client_id: Some("q-1".to_string()),
        reply_to: None,
        finding_ref: None,
    };
    handle.send_and_wait_with(question, WAIT)?;
    Ok(())
}

fn questions(bucket: &str) -> usize {
    er_store::kinds::loader::load_ai_state(bucket, "", None)
        .questions
        .map_or(0, |stored| stored.questions.len())
}

const NAMES_A_PR: [&str; 7] = [
    "post_general",
    "post_line_comment",
    "pending_review",
    "pending_review_add_comment",
    "submit_review",
    "pr_comment_bundle_cached",
    "overview_no_checks",
];

#[test]
fn a_branch_tab_reads_and_writes_the_pr_of_its_own_branch() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let bucket = dir.path().join("bucket");
    std::fs::create_dir_all(&bucket)?;
    let bucket = bucket.to_string_lossy().into_owned();
    er_store::root::with_process_test_storage_root(dir.path(), || -> anyhow::Result<()> {
        let mut wrong = Vec::new();
        for command in commands(&bucket) {
            let github = github(Ok(present(SHOWN)));
            let handle = actor(&github);
            ask(&handle, &bucket)?;
            let sent = format!("{command:?}");
            handle.send_and_wait_with(command, WAIT)?;
            let calls: Vec<String> = github
                .calls()
                .into_iter()
                .filter(|call| {
                    NAMES_A_PR
                        .iter()
                        .any(|name| call.starts_with(&format!("{name}(")))
                })
                .collect();
            assert!(!calls.is_empty(), "{sent}");
            let sent = sent.split(' ').next().unwrap_or_default();
            for call in calls {
                if !call.contains(&SHOWN.to_string()) || call.contains(&CHECKED_OUT.to_string()) {
                    wrong.push(format!("{sent}: {call}"));
                }
            }
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
        Ok(())
    })
}

#[test]
fn a_branch_tab_with_no_pr_of_its_own_posts_nothing_and_keeps_the_note() -> anyhow::Result<()> {
    let unreadable = || {
        Err(GhError::Network {
            message: "offline".to_string(),
        })
    };
    let dir = tempfile::tempdir()?;
    let bucket = dir.path().join("bucket");
    std::fs::create_dir_all(&bucket)?;
    let bucket = bucket.to_string_lossy().into_owned();
    er_store::root::with_process_test_storage_root(dir.path(), || -> anyhow::Result<()> {
        ask(&actor(&github(Ok(PrLookup::Absent))), &bucket)?;
        for (shown, said) in [
            (Ok(PrLookup::Absent), NO_PR_FOR_COMMENT),
            (unreadable(), "Could not read this branch's pull request"),
        ] {
            for command in commands(&bucket) {
                let github = github(shown.clone());
                let handle = actor(&github);
                let sent = format!("{command:?}");
                let reply = handle.send_and_wait_with(command, WAIT);
                let refused = reply
                    .as_ref()
                    .is_err_and(|error| error.to_string().contains(said));
                assert!(refused, "{sent}: {reply:?}");
                let touched = calls_named(&github, &NAMES_A_PR);
                assert!(touched.is_empty(), "{sent}: {touched:?}");
                assert_eq!(questions(&bucket), 1, "{sent}: the private note went");
            }
        }
        Ok(())
    })
}

#[test]
fn a_note_promoted_on_a_branch_tab_names_the_shown_pr() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let bucket = dir.path().join("bucket");
    std::fs::create_dir_all(&bucket)?;
    let bucket = bucket.to_string_lossy().into_owned();
    er_store::root::with_process_test_storage_root(dir.path(), || -> anyhow::Result<()> {
        let github = github(Ok(present(SHOWN)));
        let handle = actor(&github);
        let note = Command::AddNote {
            context: branch_tab(&bucket),
            target: target(),
            body: "private".to_string(),
            side: None,
            client_id: Some("n-1".to_string()),
            reply_to: None,
            finding_ref: None,
        };
        handle.send_and_wait_with(note, WAIT)?;
        let general = Command::PostGithubPrComment {
            context: branch_tab(&bucket),
            body: "for b".to_string(),
            client_id: None,
        };
        let pr = PrRef {
            owner: "acme".to_string(),
            repo: "widgets".to_string(),
            number: SHOWN,
        };
        assert_eq!(
            handle.send_and_wait_with(general, WAIT)?,
            Reply::CommentPosted { pr }
        );
        let promote = Command::PromoteToComment {
            context: branch_tab(&bucket),
            id: "n-1".to_string(),
            body: None,
        };
        handle.send_and_wait_with(promote, WAIT)?;
        let posted: Vec<String> = github
            .calls()
            .into_iter()
            .filter(|call| call.starts_with("post_line_comment("))
            .collect();
        assert_eq!(posted.len(), 1);
        assert!(posted[0].contains("pr=11"), "{posted:?}");
        Ok(())
    })
}

#[cfg(unix)]
fn summarize(context: &TabContext, github: &Arc<FakeGitHub>) -> anyhow::Result<Vec<String>> {
    run_summary(context, Arc::new(FakeGit::default()), github.clone())?;
    Ok(github
        .calls()
        .into_iter()
        .filter(|call| call.starts_with("edit_body("))
        .collect())
}

#[cfg(unix)]
pub(super) fn run_summary(
    context: &TabContext,
    git: Arc<dyn er_git::Git>,
    github: Arc<dyn er_github::GitHub>,
) -> anyhow::Result<()> {
    use crate::agent_jobs::agent_prompt::{launch_agent_prompt, AgentPromptRequest};
    use er_core::config::{AiProviderConfig, ErConfig};

    let mut config = ErConfig::default();
    config.summary.push_to_pr = true;
    config.ai_hub.default_provider = Some("fake".to_string());
    config.ai_hub.providers = [(
        "fake".to_string(),
        AiProviderConfig {
            command: "/bin/sh".to_string(),
            args: vec![
                "-c".to_string(),
                "printf 'the summary\n' > \"$ER_JOB_STAGING/summary.md\"".to_string(),
                "fake".to_string(),
                "{prompt}".to_string(),
            ],
            ..Default::default()
        },
    )]
    .into();
    let (log_tx, _log) = std::sync::mpsc::channel();
    let run = launch_agent_prompt(AgentPromptRequest {
        name: "summary",
        prompt: "summarize",
        inputs: None,
        repo_root: context.repo_root.clone(),
        er_dir: context.er_dir.clone(),
        is_remote: context.is_remote,
        remote_repo: context.remote_repo.clone(),
        post_context: crate::github_sync::post_context(context),
        config: &config,
        selection: er_core::config::AiSelection::default(),
        git,
        github,
        log_tx,
    })?;
    run.result.recv_timeout(WAIT * 4)??;
    Ok(())
}

#[cfg(unix)]
#[test]
fn a_summary_replaces_the_body_of_the_tabs_own_pr_only() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let bucket = dir.path().join("bucket");
    std::fs::create_dir_all(&bucket)?;
    let bucket = bucket.to_string_lossy().into_owned();
    let repo_root = dir.path().to_string_lossy().into_owned();
    let script = || {
        FakeGitHub::default()
            .with_lookup_pr_for_current_branch(Ok(present(CHECKED_OUT)))
            .with_get_repo_info(Ok(("acme".to_string(), "widgets".to_string())))
            .with_edit_body(Ok(()))
    };
    let branch = TabContext {
        repo_root: repo_root.clone(),
        ..branch_tab(&bucket)
    };
    let local_pr = TabContext {
        pr_number: Some(7),
        ..branch.clone()
    };
    let remote = TabContext {
        repo_root,
        ..pr_tab(&bucket)
    };
    let working = TabContext {
        local_branch_view: None,
        ..branch.clone()
    };
    er_store::root::with_process_test_storage_root(dir.path(), || -> anyhow::Result<()> {
        for (tab, number) in [(&local_pr, 7), (&remote, 7), (&working, CHECKED_OUT)] {
            let edits = summarize(tab, &Arc::new(script()))?;
            assert_eq!(edits.len(), 1, "{edits:?}");
            let to = format!("edit_body(owner=\"acme\", repo=\"widgets\", number={number}, ");
            assert!(edits[0].starts_with(&to), "{edits:?}");
            assert!(edits[0].contains("the summary"), "{edits:?}");
        }
        let absent = script().with_lookup_pr_for_branch(Ok(PrLookup::Absent));
        assert_eq!(summarize(&branch, &Arc::new(absent))?, Vec::<String>::new());
        Ok(())
    })
}
