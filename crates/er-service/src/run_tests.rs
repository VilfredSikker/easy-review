use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::TryRecvError;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::tab_key::TabKey;
use er_core::tab_identity::DiffMode;
use er_core::tabs_record::{TabDescriptor, TabKind};
use er_git::FakeGit;
use er_github::ports::Ports;
use er_github::FakeGitHub;

use crate::app_registry::AppCommand;
use crate::content::TabContent;
use crate::protocol::{AnnotationTarget, Command, Reply};
use crate::test_support::Agent;
use crate::{RunRequest, ServiceHost};

const WAIT: Duration = Duration::from_secs(10);

const RAW: &str = "\
diff --git a/src/a.rs b/src/a.rs
--- a/src/a.rs
+++ b/src/a.rs
@@ -1,2 +1,2 @@
 a-one
-a-old
+a-new
diff --git a/src/b.rs b/src/b.rs
--- a/src/b.rs
+++ b/src/b.rs
@@ -1,2 +1,2 @@
 b-one
-b-old
+b-new
";

/// A git port whose `read_blob`, which a review's planning reads the base's
/// `REVIEW.md` with, waits while `closed` is set.
fn gated_ports(closed: Arc<AtomicBool>) -> Ports {
    let git = FakeGit::default()
        .with_is_merge_in_progress(false)
        .with_current_branch(Ok("feature".to_string()))
        .with_diff_shortstat((0, 0, 0))
        .with_diff_raw(Ok(RAW.to_string()))
        .with_paths_present_at(Ok(vec!["REVIEW.md".to_string()]))
        .with_read_blob(Ok(b"Review rules".to_vec()))
        .with_read_blob_hook(move || {
            let deadline = Instant::now() + Duration::from_secs(30);
            while closed.load(Ordering::Acquire) && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(5));
            }
        });
    Ports {
        git: Arc::new(git),
        github: Arc::new(FakeGitHub::default()),
    }
}

fn loaded(host: &ServiceHost, repo: &str) -> anyhow::Result<(TabKey, Arc<TabContent>)> {
    loaded_in(host, repo, None)
}

fn loaded_in(
    host: &ServiceHost,
    repo: &str,
    mode: Option<DiffMode>,
) -> anyhow::Result<(TabKey, Arc<TabContent>)> {
    let tab = TabDescriptor {
        kind: TabKind::Working,
        repo_root: repo.to_string(),
        branch: None,
        pr_owner: None,
        pr_repo: None,
        pr_number: None,
        pr_head_ref: None,
        base_ref: Some("main".to_string()),
        extra: serde_json::Map::new(),
    };
    loaded_tab(host, tab, mode)
}

fn loaded_tab(
    host: &ServiceHost,
    tab: TabDescriptor,
    mode: Option<DiffMode>,
) -> anyhow::Result<(TabKey, Arc<TabContent>)> {
    let Reply::Tabs(view) = host
        .registry()
        .send(AppCommand::NewTab { tab: tab.clone() })?
    else {
        anyhow::bail!("a new tab answered no tabs");
    };
    let key = view
        .active
        .ok_or_else(|| anyhow::anyhow!("no active tab"))?;
    let load = Command::LoadTab {
        key,
        tab: tab.clone(),
        mode,
    };
    host.post(&tab.workspace_key(), load).recv_timeout(WAIT)??;
    let content = host
        .content(&tab.workspace_key(), key)
        .ok_or_else(|| anyhow::anyhow!("no content"))?;
    Ok((key, content))
}

fn with_repo(
    test: impl FnOnce(&std::path::Path, &str) -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let repo = dir.path().join("repo");
    std::fs::create_dir_all(&repo)?;
    let repo_text = repo.to_string_lossy().into_owned();
    er_store::root::with_process_test_storage_root(dir.path().join("storage"), || {
        test(dir.path(), &repo_text)
    })
}

#[test]
fn planning_that_reads_git_does_not_hold_the_caller() -> anyhow::Result<()> {
    with_repo(|dir, repo| {
        let closed = Arc::new(AtomicBool::new(false));
        let host = ServiceHost::new(gated_ports(Arc::clone(&closed)), dir.join("config.toml"));
        let (key, _) = loaded(&host, repo)?;
        closed.store(true, Ordering::Release);
        // Git answers after a few ticks whether or not the caller waits.
        let opener = Arc::clone(&closed);
        let open = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(2));
            opener.store(false, Ordering::Release);
        });

        let started = Instant::now();
        let planned = host.run(
            key,
            RunRequest::Review {
                scope: "branch".into(),
            },
        );
        let took = started.elapsed();
        let still_planning = matches!(planned.try_recv(), Err(TryRecvError::Empty));
        let _ = open.join();
        assert!(
            took < Duration::from_millis(250),
            "the run held the caller for {took:?}"
        );
        assert!(still_planning, "the plan finished before git answered");
        planned.recv_timeout(WAIT)?.ok();
        Ok(())
    })
}

#[test]
fn a_questions_run_points_the_agent_at_the_new_question() -> anyhow::Result<()> {
    with_repo(|dir, repo| {
        let closed = Arc::new(AtomicBool::new(false));
        let agent = Agent::in_dir(dir);
        // Cats the questions file its prompt names, as the agent would read it.
        let script = r#"f=$(printf '%s' "$1" | grep -o "'[^']*'/questions.json" | head -n 1 | tr -d "'"); cat "$f""#;
        let host = ServiceHost::new(gated_ports(closed), agent.write_script_config(script));
        let (key, content) = loaded(&host, repo)?;
        let add = Command::AddQuestion {
            context: content.context.clone(),
            target: AnnotationTarget {
                file: "src/a.rs".into(),
                hunk_idx: 0,
                line_num: Some(2),
                line_num_end: None,
            },
            body: "why-a-new".into(),
            side: None,
            client_id: None,
            reply_to: None,
            finding_ref: None,
        };
        let workspace = content.context.workspace_key();
        let written = host.post(&workspace, add).recv_timeout(WAIT)??;
        anyhow::ensure!(
            matches!(written, Reply::AnnotationWritten { .. }),
            "the question was not written: {written:?}"
        );
        // The actor writes the tab's bucket; the question must be there.
        let bucket = content.context.er_dir.clone();
        let path = std::path::Path::new(&bucket).join("questions.json");
        assert!(std::fs::read_to_string(&path)?.contains("why-a-new"));

        host.run(key, RunRequest::Questions)
            .recv_timeout(WAIT)?
            .map_err(|error| anyhow::anyhow!(error.message))?;
        let read = || {
            host.tasks()
                .bucket_log(&bucket)
                .iter()
                .any(|line| line.text.contains("why-a-new"))
        };
        let deadline = Instant::now() + WAIT;
        while !read() {
            let log: Vec<_> = (host.tasks().bucket_log(&bucket).into_iter())
                .map(|line| line.text)
                .collect();
            anyhow::ensure!(
                Instant::now() < deadline,
                "the agent never read the new question: {log:?}"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        Ok(())
    })
}

#[test]
fn a_local_questions_run_reads_ers_diff_and_its_answer_lands() -> anyhow::Result<()> {
    with_repo(|dir, repo| {
        let agent = Agent::in_dir(dir);
        let script = r#"cd "$ER_JOB_STAGING" && grep -q '^.h0 L2. +a-new' diff-annotated && h=$(cat .diff-tmp.sha256) && sed -e 's/"diff_hash": *"[^"]*"/"diff_hash": "'"$h"'"/' -e 's/why-a-new/why-a-new, answered/' questions.json > next && mv next questions.json && cp questions.json questions.prev.json"#;
        let host = ServiceHost::new(
            gated_ports(Arc::default()),
            agent.write_script_config(script),
        );
        let (key, content) = loaded_in(&host, repo, Some(DiffMode::Unstaged))?;
        let add = Command::AddQuestion {
            context: content.context.clone(),
            target: AnnotationTarget {
                file: "src/a.rs".into(),
                hunk_idx: 0,
                line_num: Some(2),
                line_num_end: None,
            },
            body: "why-a-new".into(),
            side: None,
            client_id: None,
            reply_to: None,
            finding_ref: None,
        };
        let workspace = content.context.workspace_key();
        host.post(&workspace, add).recv_timeout(WAIT)??;
        let bucket = std::path::PathBuf::from(&content.context.er_dir);

        for command in [
            crate::tab_commands::TabCommand::Questions,
            crate::tab_commands::TabCommand::Notes,
            crate::tab_commands::TabCommand::Summary,
        ] {
            let prompt = crate::tab_commands::tab_command_prompt(&content, command)
                .map_err(|error| anyhow::anyhow!(error.message))?;
            for shell in ["awk", "git diff", "mkdir"] {
                anyhow::ensure!(!prompt.contains(shell), "{command:?} asks for {shell}");
            }
        }

        host.run(key, RunRequest::Questions)
            .recv_timeout(WAIT)?
            .map_err(|error| anyhow::anyhow!(error.message))?;
        let deadline = Instant::now() + WAIT;
        while !std::fs::read_to_string(bucket.join("questions.json"))?.contains("answered") {
            let log: Vec<_> = (host.tasks().bucket_log(&content.context.er_dir).into_iter())
                .map(|line| line.text)
                .collect();
            anyhow::ensure!(
                Instant::now() < deadline,
                "the answer never landed: {log:?}"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(
            !bucket.join("diff-tmp").exists(),
            "a question run replaced the review's prepared diff"
        );
        Ok(())
    })
}

#[test]
fn a_control_for_a_moved_bucket_is_refused() -> anyhow::Result<()> {
    with_repo(|dir, repo| {
        let host = ServiceHost::new(gated_ports(Arc::default()), dir.join("config.toml"));
        let (key, _) = loaded(&host, repo)?;
        let cancel = crate::FlowRequest::Cancel {
            er_dir: "/another/bucket".into(),
        };
        let answer = host.flow(key, cancel).recv_timeout(WAIT)?;
        assert!(
            matches!(&answer, Err(crate::WorkspaceError::Failed(message))
                if message.contains("active review bucket changed")),
            "{answer:?}"
        );
        Ok(())
    })
}

#[test]
fn an_acceptance_goes_to_the_actor_holding_the_flow() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let host = ServiceHost::new(Ports::for_test(), dir.path().join("config.toml"));
    let holder = host.handle_for("/a");
    host.handle_for("/b");
    let flow = crate::LiveReviewFlow {
        er_dir: "/flows/a".into(),
        flow: er_core::review_flow::ReviewFlow::new("hash"),
        draining: false,
        run_targets: Vec::new(),
        rerun_stages: Vec::new(),
    };
    *holder
        .view
        .write()
        .map_err(|_| anyhow::anyhow!("poisoned view"))? = Arc::new(crate::WorkspaceView {
        review_flows: vec![flow],
        ..Default::default()
    });

    let accept = crate::FlowRequest::Accept {
        er_dir: "/flows/a".into(),
        run_id: "run".into(),
        finding_ids: Vec::new(),
    };
    assert_eq!(host.flow_actor("/b", &accept), "/a");
    let cancel = crate::FlowRequest::Cancel {
        er_dir: "/flows/a".into(),
    };
    assert_eq!(host.flow_actor("/b", &cancel), "/b");
    Ok(())
}

fn lens_run(request: RunRequest) -> anyhow::Result<(Vec<String>, bool)> {
    let mut seen = (Vec::new(), false);
    with_repo(|dir, repo| {
        let agent = Agent::in_dir(dir);
        let host = ServiceHost::new(gated_ports(Arc::default()), agent.write_config(50));
        let (key, content) = loaded(&host, repo)?;
        host.run(key, request)
            .recv_timeout(WAIT)?
            .map_err(|error| anyhow::anyhow!(error.message))?;
        let bucket = &content.context.er_dir;
        seen.0 = (host.tasks().rows().into_iter())
            .filter(|row| &row.er_dir == bucket)
            .map(|row| row.kind)
            .collect();
        seen.1 = std::path::Path::new(bucket).join("diff-tmp").exists();
        for row in host.tasks().rows() {
            host.tasks().stop(&row.id);
        }
        crate::test_support::open_gate(&agent.first);
        crate::test_support::open_gate(&agent.second);
        Ok(())
    })?;
    Ok(seen)
}

#[test]
fn a_professor_run_queues_the_professor_lens() -> anyhow::Result<()> {
    let (kinds, prepared) = lens_run(RunRequest::Professor)?;
    assert_eq!(kinds, [er_core::professor::professor_task_kind()]);
    assert!(prepared, "no prepared diff in the bucket");
    Ok(())
}

#[test]
fn a_triage_run_queues_the_triage_lens() -> anyhow::Result<()> {
    let (kinds, prepared) = lens_run(RunRequest::Triage)?;
    assert_eq!(kinds, [er_core::triage::triage_task_kind()]);
    assert!(prepared, "no prepared diff in the bucket");
    Ok(())
}

#[test]
fn a_scoped_run_leaves_the_full_diff_in_the_bucket_for_validate() -> anyhow::Result<()> {
    let mut seen = (None, false, None);
    with_repo(|dir, repo| {
        let agent = Agent::in_dir(dir);
        let host = ServiceHost::new(gated_ports(Arc::default()), agent.write_config(50));
        let (_, content) = loaded(&host, repo)?;
        let hooks = host.task_hooks();
        let run = crate::runs::RunTab {
            host: host.tasks(),
            hooks: &hooks,
            content: &content,
        };
        let ask = crate::runs::scoped::ScopedAsk::new(
            "branch".to_string(),
            vec!["src/a.rs".to_string()],
            vec!["general".to_string()],
            None,
        )
        .map_err(|error| anyhow::anyhow!(error.message))?;
        let ran = crate::runs::scoped::scoped(&run, ask);
        let er_dir = content.context.er_dir.clone();
        let bucket = std::path::Path::new(&er_dir);
        seen = (
            std::fs::read_to_string(bucket.join("diff-tmp")).ok(),
            bucket.join("scoped/experts").is_dir(),
            crate::arena::review_time_diff(&er_dir, &er_core::hash::compute_diff_hash(RAW))
                .ok()
                .map(|(_, hash)| hash),
        );
        for row in host.tasks().rows() {
            host.tasks().stop(&row.id);
        }
        crate::test_support::open_gate(&agent.first);
        crate::test_support::open_gate(&agent.second);
        ran.map_err(|error| anyhow::anyhow!(error.message))
    })?;
    assert_eq!(seen.0.as_deref(), Some(RAW));
    assert!(seen.1, "no scoped/experts directory in the bucket");
    assert_eq!(
        seen.2.as_deref(),
        Some(er_core::hash::compute_diff_hash(RAW).as_str()),
        "Validate refuses the bucket's diff after a scoped run"
    );
    Ok(())
}

#[test]
fn a_remote_tab_command_gets_its_diff_from_er_not_gh() -> anyhow::Result<()> {
    let mut seen = (None, false, String::new());
    with_repo(|dir, repo| {
        let agent = Agent::in_dir(dir);
        let host = ServiceHost::new(gated_ports(Arc::default()), agent.write_config(50));
        let (_, content) = loaded(&host, repo)?;
        let mut remote = (*content).clone();
        remote.context.is_remote = true;
        remote.tab.remote_repo = Some("owner/repo".into());
        remote.tab.pr_number = Some(7);
        let hooks = host.task_hooks();
        let run = crate::runs::RunTab {
            host: host.tasks(),
            hooks: &hooks,
            content: &remote,
        };
        let ran = crate::tab_commands::summary(&run);
        let bucket = std::path::Path::new(&remote.context.er_dir);
        seen = (
            std::fs::read_to_string(bucket.join("diff-tmp")).ok(),
            bucket.join("diff-annotated").is_file(),
            crate::tab_commands::tab_command_prompt(
                &remote,
                crate::tab_commands::TabCommand::Questions,
            )
            .map_err(|error| anyhow::anyhow!(error.message))?,
        );
        for row in host.tasks().rows() {
            host.tasks().stop(&row.id);
        }
        crate::test_support::open_gate(&agent.first);
        crate::test_support::open_gate(&agent.second);
        ran.map_err(|error| anyhow::anyhow!(error.message))
    })?;
    assert_eq!(seen.0.as_deref(), Some(RAW));
    assert!(seen.1, "no annotated diff in the bucket");
    assert!(!seen.2.contains("gh "), "{}", seen.2);
    Ok(())
}

#[test]
fn the_lenses_refuse_what_the_app_refuses() -> anyhow::Result<()> {
    with_repo(|dir, repo| {
        let host = ServiceHost::new(gated_ports(Arc::default()), dir.join("config.toml"));
        let (_, content) = loaded(&host, repo)?;
        let mut history = (*content).clone();
        history.tab.mode = er_core::tab_identity::DiffMode::History;
        let mut remote = (*content).clone();
        remote.context.is_remote = true;
        let hooks = host.task_hooks();
        let refusal =
            |content: &TabContent,
             plan: fn(&crate::runs::RunTab<'_>) -> Result<(), er_protocol::ErError>| {
                let run = crate::runs::RunTab {
                    host: host.tasks(),
                    hooks: &hooks,
                    content,
                };
                plan(&run).err().map(|error| error.message)
            };
        let cases = [
            (
                refusal(&history, crate::runs::professor),
                "Professor not available in this mode",
            ),
            (
                refusal(&remote, crate::runs::professor),
                "Professor is local-only in v1 — checkout the PR first",
            ),
            (
                refusal(&remote, crate::runs::triage),
                "Triage is local-only in v1 — checkout the PR first",
            ),
        ];
        for (refused, message) in cases {
            assert_eq!(refused.as_deref(), Some(message));
        }
        assert!(
            host.tasks().rows().is_empty(),
            "a refused lens queued a task"
        );
        Ok(())
    })
}

#[test]
fn a_flow_acceptance_reaches_the_actor_holding_the_flow() -> anyhow::Result<()> {
    with_repo(|dir, repo| {
        let host = ServiceHost::new(gated_ports(Arc::default()), dir.join("config.toml"));
        let (key, _) = loaded(&host, repo)?;
        let holder = host.handle_for("/a");
        drop(holder.send(Command::Hold));
        let flow = crate::LiveReviewFlow {
            er_dir: "/flows/a".into(),
            flow: er_core::review_flow::ReviewFlow::new("hash"),
            draining: false,
            run_targets: Vec::new(),
            rerun_stages: Vec::new(),
        };
        *holder
            .view
            .write()
            .map_err(|_| anyhow::anyhow!("poisoned view"))? = Arc::new(crate::WorkspaceView {
            review_flows: vec![flow],
            ..Default::default()
        });
        let accept = crate::FlowRequest::Accept {
            er_dir: "/flows/a".into(),
            run_id: "run".into(),
            finding_ids: Vec::new(),
        };
        let answer = host.flow(key, accept).recv_timeout(Duration::from_secs(1));
        assert!(
            matches!(answer, Err(std::sync::mpsc::RecvTimeoutError::Timeout)),
            "the tab's own actor answered: {answer:?}"
        );
        Ok(())
    })
}

fn validate_until(
    script: &str,
    plant: &dyn Fn(&std::path::Path),
    landed: &dyn Fn(&std::path::Path) -> bool,
) -> anyhow::Result<()> {
    with_repo(|dir, repo| {
        let agent = Agent::in_dir(dir);
        let host = ServiceHost::new(
            gated_ports(Arc::default()),
            agent.write_script_config(script),
        );
        let (key, content) = loaded(&host, repo)?;
        let er_dir = &content.context.er_dir;
        assert_eq!(er_dir, &content.context.comments_dir);
        let bucket = std::path::Path::new(er_dir);
        plant(bucket);
        host.run(
            key,
            RunRequest::Validate {
                scope: "current".into(),
            },
        )
        .recv_timeout(WAIT)?
        .map_err(|error| anyhow::anyhow!(error.message))?;
        let deadline = Instant::now() + WAIT;
        while !landed(bucket) {
            let log: Vec<_> = (host.tasks().bucket_log(er_dir).into_iter())
                .map(|line| line.text)
                .collect();
            anyhow::ensure!(
                Instant::now() < deadline,
                "the validation never landed: {log:?}, {:?}",
                host.tasks().rows()
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        Ok(())
    })
}

#[test]
fn a_validation_reads_the_review_and_keeps_the_summary_and_the_earlier_outcomes(
) -> anyhow::Result<()> {
    let hash = er_core::hash::compute_diff_hash(RAW);
    let plant = |bucket: &std::path::Path| {
        er_store::sidecar_fixtures::write_sidecar_json::<er_core::review::ErReview>(
            bucket,
            serde_json::json!({
                "version": 1, "diff_hash": hash, "created_at": "t0",
                "files": { "src/a.rs": { "risk": "low", "findings": [
                    { "id": "a1", "severity": "low", "title": "Old A", "line_start": 2 }
                ] } }
            }),
        );
        std::fs::create_dir_all(bucket.join("scoped")).unwrap_or_else(|e| panic!("{e}"));
        er_store::sidecar_fixtures::write_sidecar_json::<er_core::scoped::ScopedReview>(
            bucket,
            serde_json::json!({
                "version": 1, "diff_hash": hash, "created_at": "t1", "files": {},
                "scope_paths": ["src/b.rs"], "base_diff_hash": hash,
                "base_created_at": "t0", "host_stamped": true
            }),
        );
        er_store::sidecar_fixtures::write_sidecar_json::<er_core::validation::ValidationReview>(
            bucket,
            serde_json::json!({
                "version": 1, "diff_hash": hash, "review_created_at": "t0",
                "created_at": "first-pass",
                "outcomes": [{ "key": "earlier", "file": "src/a.rs", "result": "persists" }]
            }),
        );
        std::fs::write(bucket.join("summary.md"), "The earlier summary.\n")
            .unwrap_or_else(|e| panic!("{e}"));
    };
    let script = r#"cd "$ER_JOB_STAGING" && for f in review.json scoped/general.json validation.json summary.md; do [ -f "$f" ] || { echo "missing $f"; exit 1; }; done; grep -q 'Review rules' review-md.md && sed 's/first-pass/second-pass/' validation.json > next && mv next validation.json && echo 'Refresh: 0 removed, 0 updated, 0 re-anchored.' >> summary.md"#;
    validate_until(script, &plant, &|bucket| {
        let read = |name: &str| std::fs::read_to_string(bucket.join(name)).unwrap_or_default();
        let (summary, validation) = (read("summary.md"), read("validation.json"));
        summary.starts_with("The earlier summary.\n")
            && summary.contains("Refresh: 0 removed")
            && validation.contains("second-pass")
            && validation.contains("earlier")
    })
}

#[test]
fn a_comment_validation_that_follows_its_prompt_is_committed() -> anyhow::Result<()> {
    let plant = |bucket: &std::path::Path| {
        er_store::sidecar_fixtures::write_sidecar_json::<er_core::annotations::ErGithubComments>(
            bucket,
            serde_json::json!({
                "version": 1, "diff_hash": "older",
                "comments": [{
                    "id": "gh-1", "file": "src/a.rs", "hunk_index": 0, "line_start": 2,
                    "line_end": null, "comment": "why", "source": "github"
                }]
            }),
        );
    };
    let script = r#"cd "$ER_JOB_STAGING" && h=$(printf '%s' "$1" | sed -n 's/.*top-level .diff_hash. set to .\([0-9a-f]*\).*/\1/p') && sed -e 's/older/'"${h:-older}"'/' -e 's/"why"/"why, checked"/' github-comments.json > next && mv next github-comments.json"#;
    validate_until(script, &plant, &|bucket| {
        std::fs::read_to_string(bucket.join("github-comments.json"))
            .is_ok_and(|text| text.contains("why, checked"))
    })
}

struct Validated {
    answer: Result<(), String>,
    queued: Vec<String>,
    told: Vec<String>,
    prepared: bool,
}

fn validate_a_local_pr_in_the_branch_view(
    has_review: bool,
    has_accepted: bool,
) -> anyhow::Result<Validated> {
    let mut seen = Validated {
        answer: Ok(()),
        queued: Vec::new(),
        told: Vec::new(),
        prepared: false,
    };
    with_repo(|dir, repo| {
        let agent = Agent::in_dir(dir);
        let git = FakeGit::default()
            .with_is_merge_in_progress(false)
            .with_current_branch(Ok("feature".to_string()))
            .with_diff_shortstat((0, 0, 0))
            .with_diff_raw(Ok(RAW.to_string()))
            .with_diff_checkout_against_base(Ok(RAW.to_string()))
            .with_diff_against_branch(Ok(RAW.to_string()))
            .with_remote_url(Ok("git@github.com:acme/widgets.git".to_string()))
            .with_fetch(Ok(()));
        let github = FakeGitHub::default()
            .with_pr_base_branch_and_commits(Ok(("main".to_string(), Vec::new())))
            .with_fetch_pr_base_ref(Ok("origin/main".to_string()))
            .with_pr_diff(Ok(RAW.to_string()));
        let ports = Ports {
            git: Arc::new(git),
            github: Arc::new(github),
        };
        let pr_bucket = er_store::layout::pr_bucket_dir(
            &er_core::slug::repo_storage_slug("acme", "widgets"),
            9,
        );
        std::fs::create_dir_all(&pr_bucket)?;
        er_store::sidecar_fixtures::write_sidecar_json::<er_core::annotations::ErGithubComments>(
            &pr_bucket,
            serde_json::json!({
                "version": 1, "diff_hash": "older",
                "comments": [{
                    "id": "gh-1", "file": "src/a.rs", "hunk_index": 0, "line_start": 2,
                    "line_end": null, "comment": "why", "source": "github"
                }]
            }),
        );
        let written = std::fs::read(pr_bucket.join("github-comments.json"))?;
        let host = ServiceHost::new(ports, agent.write_config(50));
        let tab = TabDescriptor {
            kind: TabKind::LocalPr,
            repo_root: repo.to_string(),
            branch: None,
            pr_owner: None,
            pr_repo: None,
            pr_number: Some(9),
            pr_head_ref: None,
            base_ref: Some("main".to_string()),
            extra: serde_json::Map::new(),
        };
        let (key, mut content) = loaded_tab(&host, tab, Some(DiffMode::Branch))?;
        let bucket = std::path::PathBuf::from(&content.context.er_dir);
        assert_eq!(
            std::path::Path::new(&content.context.comments_dir),
            pr_bucket
        );
        assert_ne!(content.context.er_dir, content.context.comments_dir);
        if has_review {
            er_store::sidecar_fixtures::write_sidecar_json::<er_core::review::ErReview>(
                &bucket,
                serde_json::json!({"version": 1, "diff_hash": "h", "files": {}}),
            );
        }
        if has_accepted {
            write_accepted(&content);
            let workspace = content.context.workspace_key();
            host.post(&workspace, Command::ReloadSidecars { key })
                .recv_timeout(WAIT)??;
            content = host
                .content(&workspace, key)
                .ok_or_else(|| anyhow::anyhow!("no content"))?;
        }
        let told = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let mut hooks = host.task_hooks();
        let notices = Arc::clone(&told);
        hooks.notify = Arc::new(move |message, _| {
            let mut notices = notices.lock().unwrap_or_else(|e| e.into_inner());
            notices.push(message);
        });
        let run = crate::runs::RunTab {
            host: host.tasks(),
            hooks: &hooks,
            content: &content,
        };
        seen.answer = crate::runs::validate(&run, "current").map_err(|error| error.message);
        seen.queued = (host.tasks().rows().into_iter())
            .map(|row| row.kind)
            .collect();
        seen.told = told.lock().unwrap_or_else(|e| e.into_inner()).clone();
        seen.prepared = bucket.join("diff-tmp").exists();
        for row in host.tasks().rows() {
            host.tasks().stop(&row.id);
        }
        crate::test_support::open_gate(&agent.first);
        crate::test_support::open_gate(&agent.second);
        assert_eq!(
            std::fs::read(pr_bucket.join("github-comments.json"))?,
            written
        );
        Ok(())
    })?;
    Ok(seen)
}

#[test]
fn a_branch_view_sends_a_pr_comment_validation_to_pr_diff() -> anyhow::Result<()> {
    let Validated {
        answer,
        queued,
        prepared,
        ..
    } = validate_a_local_pr_in_the_branch_view(false, false)?;
    assert_eq!(
        answer,
        Err("GitHub comments are validated in PR Diff. Switch to PR Diff first.".to_string())
    );
    assert!(queued.is_empty(), "a refused validation queued {queued:?}");
    assert!(!prepared, "a refused validation prepared its diff");
    Ok(())
}

#[test]
fn a_branch_view_validates_its_review_and_leaves_the_pr_comments() -> anyhow::Result<()> {
    let Validated {
        answer,
        queued,
        told,
        ..
    } = validate_a_local_pr_in_the_branch_view(true, false)?;
    assert_eq!(answer, Ok(()));
    assert_eq!(queued, ["validate"]);
    let start = "Validation started (review). GitHub comments are validated in PR Diff.";
    assert!(told.iter().any(|message| message == start), "{told:?}");
    Ok(())
}

#[test]
fn a_branch_view_checks_its_accepted_findings_and_leaves_the_pr_comments() -> anyhow::Result<()> {
    let Validated {
        answer,
        queued,
        told,
        ..
    } = validate_a_local_pr_in_the_branch_view(false, true)?;
    assert_eq!(answer, Ok(()));
    assert_eq!(queued, ["validate-accepted"]);
    let start = "Validation started (1 accepted). GitHub comments are validated in PR Diff.";
    assert!(told.iter().any(|message| message == start), "{told:?}");
    Ok(())
}

/// Validate tells its start before it launches the agent, so a validation
/// that fails at once tells its failure after the start, never under it.
/// The only config read in `validate` is the launch's own.
#[test]
fn a_validation_tells_its_start_before_the_launch() -> anyhow::Result<()> {
    with_repo(|dir, repo| {
        let agent = Agent::in_dir(dir);
        let host = ServiceHost::new(gated_ports(Arc::default()), agent.write_config(50));
        let (_, content) = loaded(&host, repo)?;
        er_store::sidecar_fixtures::write_sidecar_json::<er_core::review::ErReview>(
            std::path::Path::new(&content.context.er_dir),
            serde_json::json!({"version": 1, "diff_hash": "h", "files": {}}),
        );
        let seen = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let mut hooks = host.task_hooks();
        let (read, told, config) = (Arc::clone(&seen), Arc::clone(&seen), hooks.config);
        hooks.config = Arc::new(move || {
            read.lock()
                .unwrap_or_else(|e| e.into_inner())
                .push("launch".into());
            config()
        });
        hooks.notify = Arc::new(move |message, _| {
            told.lock().unwrap_or_else(|e| e.into_inner()).push(message);
        });
        let run = crate::runs::RunTab {
            host: host.tasks(),
            hooks: &hooks,
            content: &content,
        };
        let planned = crate::runs::validate(&run, "current");
        for row in host.tasks().rows() {
            host.tasks().stop(&row.id);
        }
        crate::test_support::open_gate(&agent.first);
        crate::test_support::open_gate(&agent.second);
        planned.map_err(|error| anyhow::anyhow!(error.message))?;
        let seen = seen.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let at = |what: &str| seen.iter().position(|message| message == what);
        let (started, launched) = (at("Validation started (review)"), at("launch"));
        assert!(started.is_some() && launched.is_some(), "{seen:?}");
        assert!(
            started < launched,
            "the start was told after the launch: {seen:?}"
        );
        Ok(())
    })
}

#[test]
fn validate_checks_accepted_findings_when_nothing_else_is_there() -> anyhow::Result<()> {
    with_repo(|dir, repo| {
        let agent = Agent::in_dir(dir);
        let host = ServiceHost::new(gated_ports(Arc::default()), agent.write_config(50));
        let (key, content) = loaded(&host, repo)?;
        let workspace = content.context.workspace_key();
        let validate = || {
            let hooks = host.task_hooks();
            let content = host
                .content(&workspace, key)
                .ok_or_else(|| anyhow::anyhow!("no content"))?;
            let run = crate::runs::RunTab {
                host: host.tasks(),
                hooks: &hooks,
                content: &content,
            };
            crate::runs::validate(&run, "current").map_err(|error| anyhow::anyhow!(error.message))
        };
        let refused = validate().unwrap_err().to_string();
        assert!(refused.contains("Nothing to validate"), "{refused}");

        er_store::sidecar_fixtures::write_sidecar_json::<
            er_core::accepted_findings::AcceptedFindings,
        >(
            std::path::Path::new(&content.context.er_dir),
            serde_json::json!({"version": 1, "findings": [{
                "file": "src/a.rs", "run_finding_id": "f1", "run_id": "r",
                "run_diff_hash": "an earlier head", "accepted_at": "t0",
                "finding": {"id": "arena-r-f1", "severity": "high", "title": "deep",
                    "line_start": 2, "line_content": "a-new"}
            }]}),
        );
        host.post(&workspace, Command::ReloadSidecars { key })
            .recv_timeout(WAIT)??;
        let planned = validate();
        let kinds: Vec<String> = host
            .tasks()
            .rows()
            .into_iter()
            .map(|row| row.kind)
            .collect();
        for row in host.tasks().rows() {
            host.tasks().stop(&row.id);
        }
        crate::test_support::open_gate(&agent.first);
        crate::test_support::open_gate(&agent.second);
        planned?;
        assert_eq!(kinds, ["validate-accepted"]);
        Ok(())
    })
}

#[test]
fn an_accepted_check_leaves_the_review_alone() -> anyhow::Result<()> {
    with_repo(|dir, repo| {
        let agent = Agent::in_dir(dir);
        let host = ServiceHost::new(gated_ports(Arc::default()), agent.write_config(50));
        let (key, content) = loaded(&host, repo)?;
        let workspace = content.context.workspace_key();
        let validate = || {
            let hooks = host.task_hooks();
            let content = host
                .content(&workspace, key)
                .ok_or_else(|| anyhow::anyhow!("no content"))?;
            let run = crate::runs::RunTab {
                host: host.tasks(),
                hooks: &hooks,
                content: &content,
            };
            crate::runs::validate_accepted(&run, "current")
                .map_err(|error| anyhow::anyhow!(error.message))
        };
        let refused = validate().unwrap_err().to_string();
        assert!(refused.contains("Nothing to validate"), "{refused}");

        er_store::sidecar_fixtures::write_sidecar_json::<
            er_core::accepted_findings::AcceptedFindings,
        >(
            std::path::Path::new(&content.context.er_dir),
            serde_json::json!({"version": 1, "findings": [{
                "file": "src/a.rs", "run_finding_id": "f1", "run_id": "r",
                "run_diff_hash": "an earlier head", "accepted_at": "t0",
                "finding": {"id": "arena-r-f1", "severity": "high", "title": "deep",
                    "line_start": 2, "line_content": "a-new"}
            }]}),
        );
        er_store::sidecar_fixtures::write_sidecar_json::<er_core::review::ErReview>(
            std::path::Path::new(&content.context.er_dir),
            serde_json::json!({"version": 1, "diff_hash": "h", "created_at": "t0", "files": {}}),
        );
        host.post(&workspace, Command::ReloadSidecars { key })
            .recv_timeout(WAIT)??;
        let bucket = content.context.er_dir.clone();
        er_store::kinds::prepared_inputs::ensure_diff_artifacts(&bucket, "the reviewed diff")
            .map_err(|error| anyhow::anyhow!(error))?;
        let planned = validate();
        assert_eq!(
            er_store::kinds::prepared_inputs::read_diff_tmp(&bucket).unwrap(),
            "the reviewed diff"
        );
        let kinds = || -> Vec<String> {
            host.tasks()
                .rows()
                .into_iter()
                .map(|row| row.kind)
                .collect()
        };
        let alone = kinds();

        er_store::sidecar_fixtures::write_sidecar_json::<er_core::annotations::ErGithubComments>(
            std::path::Path::new(&content.context.comments_dir),
            serde_json::json!({"version": 1, "diff_hash": "h", "comments": [{
                "id": "gh-1", "timestamp": "t0", "file": "src/a.rs", "comment": "look",
                "source": "github", "github_id": 1, "line_start": 2
            }]}),
        );
        host.post(&workspace, Command::ReloadSidecars { key })
            .recv_timeout(WAIT)??;
        let hooks = host.task_hooks();
        let reloaded = host.content(&workspace, key).unwrap();
        let run = crate::runs::RunTab {
            host: host.tasks(),
            hooks: &hooks,
            content: &reloaded,
        };
        let busy = crate::runs::validate(&run, "current").unwrap_err().message;
        let all = kinds();
        for row in host.tasks().rows() {
            host.tasks().stop(&row.id);
        }
        crate::test_support::open_gate(&agent.first);
        crate::test_support::open_gate(&agent.second);
        planned?;
        assert_eq!(alone, ["validate-accepted"]);
        assert!(busy.contains("validate-accepted"), "{busy}");
        assert!(
            all.iter().any(|kind| kind == "validate-comments"),
            "{all:?}"
        );
        Ok(())
    })
}

#[test]
fn a_staged_or_unstaged_tab_refuses_a_review_of_another_diff() -> anyhow::Result<()> {
    for mode in [DiffMode::Staged, DiffMode::Unstaged] {
        with_repo(|dir, repo| {
            let agent = Agent::in_dir(dir);
            let host = ServiceHost::new(gated_ports(Arc::default()), agent.write_config(50));
            let (key, content) = loaded_in(&host, repo, Some(mode))?;
            assert_eq!(content.tab.mode, mode);
            let bucket = content.context.er_dir.clone();
            assert!(
                bucket.ends_with(mode.git_mode()),
                "{bucket} is the view's bucket"
            );
            let refusal = format!(
                "Branch review not available in {} view — switch to All changes or PR Diff",
                if mode == DiffMode::Staged {
                    "Staged"
                } else {
                    "Unstaged"
                }
            );
            let mut answers = Vec::new();
            for scope in ["branch", "pr"] {
                let review = RunRequest::Review {
                    scope: scope.into(),
                };
                answers.push(
                    host.run(key, review)
                        .recv_timeout(WAIT)?
                        .map_err(|e| e.message),
                );
                let start = crate::FlowRequest::Start {
                    scope: scope.into(),
                    full: false,
                };
                answers.push(
                    host.flow(key, start)
                        .recv_timeout(WAIT)?
                        .map(|_| ())
                        .map_err(|error| match error {
                            crate::WorkspaceError::Failed(message) => message,
                            other => format!("{other:?}"),
                        }),
                );
            }
            let queued: Vec<_> = (host.tasks().rows().into_iter())
                .filter(|row| row.er_dir == bucket)
                .map(|row| row.kind)
                .collect();
            let prepared = std::path::Path::new(&bucket).join("diff-tmp").exists();
            for row in host.tasks().rows() {
                host.tasks().stop(&row.id);
            }
            crate::test_support::open_gate(&agent.first);
            crate::test_support::open_gate(&agent.second);
            for answer in answers {
                assert_eq!(answer, Err(refusal.clone()));
            }
            assert!(queued.is_empty(), "a refused review queued {queued:?}");
            assert!(!prepared, "a refused review prepared its diff in {bucket}");
            Ok(())
        })?;
    }
    Ok(())
}

fn refused_in(
    mode: DiffMode,
    scopes: &[&str],
    refusal: &dyn Fn(&str) -> String,
) -> anyhow::Result<()> {
    with_repo(|dir, repo| {
        let agent = Agent::in_dir(dir);
        let host = ServiceHost::new(gated_ports(Arc::default()), agent.write_config(50));
        let (key, content) = loaded_in(&host, repo, Some(mode))?;
        assert_eq!(content.tab.mode, mode);
        let bucket = content.context.er_dir.clone();
        let mut answers = Vec::new();
        for scope in scopes {
            let review = RunRequest::Review {
                scope: (*scope).into(),
            };
            let answer = host.run(key, review).recv_timeout(WAIT)?;
            answers.push((*scope, answer.map_err(|e| e.message)));
            let start = crate::FlowRequest::Start {
                scope: (*scope).into(),
                full: false,
            };
            let answer = host.flow(key, start).recv_timeout(WAIT)?;
            answers.push((
                *scope,
                answer.map(|_| ()).map_err(|error| match error {
                    crate::WorkspaceError::Failed(message) => message,
                    other => format!("{other:?}"),
                }),
            ));
        }
        let queued: Vec<_> = (host.tasks().rows().into_iter())
            .filter(|row| row.er_dir == bucket)
            .map(|row| row.kind)
            .collect();
        let prepared = std::path::Path::new(&bucket).join("diff-tmp").exists();
        for row in host.tasks().rows() {
            host.tasks().stop(&row.id);
        }
        crate::test_support::open_gate(&agent.first);
        crate::test_support::open_gate(&agent.second);
        for (scope, answer) in answers {
            assert_eq!(answer, Err(refusal(scope)), "{scope} in {mode:?}");
        }
        assert!(queued.is_empty(), "a refused review queued {queued:?}");
        assert!(!prepared, "a refused review prepared its diff in {bucket}");
        Ok(())
    })
}

#[test]
fn a_tab_on_the_branch_bucket_refuses_a_staged_or_unstaged_review() -> anyhow::Result<()> {
    for (mode, view) in [(DiffMode::Branch, "All changes"), (DiffMode::Tour, "Guide")] {
        refused_in(mode, &["staged", "unstaged"], &|scope| {
            let label = if scope == "staged" {
                "Staged"
            } else {
                "Unstaged"
            };
            format!("{label} review not available in {view} view — switch to {label} view")
        })?;
    }
    Ok(())
}

#[test]
fn a_history_tab_refuses_every_review() -> anyhow::Result<()> {
    refused_in(
        DiffMode::History,
        &["branch", "pr", "staged", "unstaged"],
        &|_| {
            "AI review not available in history view — switch to All changes, PR Diff, Unstaged, or Staged"
                .to_string()
        },
    )
}

fn interrupted_deep(bucket: &str) {
    let record = serde_json::json!({
        "version": 1, "diff_hash": "hash", "started_at": "t0",
        "kind": "deep",
        "stages": [
            { "id": "triage", "stage": "triage", "label": "Triage",
              "status": "complete", "diff_hash": "hash" },
            { "id": "finding:security", "stage": "finding", "label": "Security",
              "status": "interrupted", "diff_hash": "hash" }
        ]
    });
    std::fs::create_dir_all(bucket).unwrap_or_else(|e| panic!("bucket: {e}"));
    er_store::sidecar_fixtures::write_sidecar_json::<er_core::workflow::WorkflowRecord>(
        std::path::Path::new(bucket),
        record,
    );
}

fn interrupted_finder(bucket: &str, raw: &str) {
    let hash = crate::config::ensure_review_inputs_from_config(bucket, raw, "repo", None)
        .unwrap_or_else(|e| panic!("inputs: {e}"));
    let record = serde_json::json!({
        "version": 1, "diff_hash": hash, "started_at": "t0",
        "kind": "standard", "outcome": "interrupted",
        "stages": [
            { "id": "triage", "stage": "triage", "label": "Triage",
              "status": "complete", "diff_hash": hash },
            { "id": "finding:general", "stage": "finding", "label": "General",
              "status": "interrupted", "diff_hash": hash }
        ]
    });
    er_store::sidecar_fixtures::write_sidecar_json::<er_core::workflow::WorkflowRecord>(
        std::path::Path::new(bucket),
        record,
    );
}

#[test]
fn a_restarted_rerun_on_a_staged_or_unstaged_tab_reviews_that_view() -> anyhow::Result<()> {
    rerun_reviews_its_view(
        &|bucket, _| interrupted_deep(bucket),
        "triage.json",
        &|scope| format!("for scope `{scope}`"),
    )
}

#[test]
fn a_resumed_rerun_on_a_staged_or_unstaged_tab_reviews_that_view() -> anyhow::Result<()> {
    rerun_reviews_its_view(&interrupted_finder, "order.json", &|scope| {
        format!("\"diff_scope\": \"{scope}\"")
    })
}

fn rerun_reviews_its_view(
    plant: &dyn Fn(&str, &str),
    first: &str,
    names_scope: &dyn Fn(&str) -> String,
) -> anyhow::Result<()> {
    for mode in [DiffMode::Staged, DiffMode::Unstaged] {
        with_repo(|dir, repo| {
            let agent = Agent::in_dir(dir);
            let prompt = dir.join("prompt");
            let script = format!(
                r#"printf '%s' "$1" > "{0}.part"; mv "{0}.part" "{0}"; n=0; while [ ! -e "{1}" ] && [ -d "{2}" ] && [ $n -lt 1500 ]; do sleep 0.02; n=$((n+1)); done"#,
                prompt.display(),
                agent.first.display(),
                agent.settings.display(),
            );
            let config = agent.write_script_config(&script);
            let one = r#"{ provider_id = "gated", model_id = "one" }"#;
            let models = format!(
                "\n[ai_hub.review_models]\nfast = [{one}]\nstandard = [{one}]\nadvanced = [{one}]\n"
            );
            let written = std::fs::read_to_string(&config)?;
            std::fs::write(&config, format!("{written}{models}"))?;
            let host = ServiceHost::new(gated_ports(Arc::default()), config);
            let (key, content) = loaded_in(&host, repo, Some(mode))?;
            let bucket = content.context.er_dir.clone();
            plant(&bucket, &content.diff.meta.raw);

            let rerun = crate::FlowRequest::Rerun {
                er_dir: bucket.clone(),
            };
            let answer = host
                .flow(key, rerun)
                .recv_timeout(WAIT)?
                .map(|_| ())
                .map_err(|error| format!("{error:?}"));
            let deadline = Instant::now() + WAIT;
            while answer.is_ok()
                && std::fs::metadata(&prompt).map_or(true, |m| m.len() == 0)
                && Instant::now() < deadline
            {
                std::thread::sleep(Duration::from_millis(20));
            }
            let asked = std::fs::read_to_string(&prompt).unwrap_or_default();
            for row in host.tasks().rows() {
                host.tasks().stop(&row.id);
            }
            crate::test_support::open_gate(&agent.first);
            crate::test_support::open_gate(&agent.second);
            assert_eq!(answer, Ok(()), "a re-run in {mode:?}");
            assert!(
                asked.contains(first),
                "a re-run in {mode:?} started elsewhere: {asked}"
            );
            assert!(
                asked.contains(&names_scope(mode.git_mode())),
                "the prompt names another scope: {asked}"
            );
            Ok(())
        })?;
    }
    Ok(())
}

fn write_accepted(content: &TabContent) {
    er_store::sidecar_fixtures::write_sidecar_json::<er_core::accepted_findings::AcceptedFindings>(
        std::path::Path::new(&content.context.er_dir),
        serde_json::json!({"version": 1, "findings": [{
            "file": "src/a.rs", "run_finding_id": "f1", "run_id": "r",
            "run_diff_hash": "an earlier head", "accepted_at": "t0",
            "finding": {"id": "arena-r-f1", "severity": "high", "title": "deep",
                "line_start": 2, "line_content": "a-new"}
        }]}),
    );
}

#[test]
fn a_running_review_check_does_not_stop_the_accepted_one() -> anyhow::Result<()> {
    with_repo(|dir, repo| {
        let agent = Agent::in_dir(dir);
        let host = ServiceHost::new(gated_ports(Arc::default()), agent.write_config(50));
        let (key, content) = loaded(&host, repo)?;
        let workspace = content.context.workspace_key();
        let validate = || {
            let hooks = host.task_hooks();
            let content = host.content(&workspace, key).unwrap();
            let run = crate::runs::RunTab {
                host: host.tasks(),
                hooks: &hooks,
                content: &content,
            };
            crate::runs::validate(&run, "current").map_err(|error| error.message)
        };
        er_store::sidecar_fixtures::write_sidecar_json::<er_core::review::ErReview>(
            std::path::Path::new(&content.context.er_dir),
            serde_json::json!({"version": 1, "diff_hash": "h", "created_at": "t0", "files": {}}),
        );
        let first = validate();
        write_accepted(&content);
        host.post(&workspace, Command::ReloadSidecars { key })
            .recv_timeout(WAIT)??;
        let second = validate();
        let kinds: Vec<String> = (host.tasks().rows().into_iter())
            .map(|row| row.kind)
            .collect();
        for row in host.tasks().rows() {
            host.tasks().stop(&row.id);
        }
        crate::test_support::open_gate(&agent.first);
        crate::test_support::open_gate(&agent.second);
        assert_eq!(first, Ok(()));
        let refused = second.unwrap_err();
        assert!(refused.starts_with("Not started: review:"), "{refused}");
        assert!(
            refused.ends_with("The other checks are running"),
            "{refused}"
        );
        assert!(
            kinds.iter().any(|kind| kind == "validate-accepted"),
            "{kinds:?}"
        );
        Ok(())
    })
}

#[test]
fn a_check_on_a_branch_that_is_not_checked_out_reads_that_branch() -> anyhow::Result<()> {
    with_repo(|dir, repo| {
        let agent = Agent::in_dir(dir);
        let script = r#"pwd; cat "$ER_JOB_STAGING/diff-tmp"; printf '%s\n' "$1""#;
        let host = ServiceHost::new(
            gated_ports(Arc::default()),
            agent.write_script_config(script),
        );
        let (key, content) = loaded(&host, repo)?;
        let workspace = content.context.workspace_key();
        write_accepted(&content);
        host.post(&workspace, Command::ReloadSidecars { key })
            .recv_timeout(WAIT)??;
        let worktree = dir.join("feature-worktree");
        std::fs::create_dir_all(&worktree)?;
        let worktree = worktree.to_string_lossy().into_owned();
        let bucket = content.context.er_dir.clone();
        let log = || -> Vec<String> {
            (host.tasks().bucket_log(&bucket).into_iter())
                .map(|line| line.text)
                .collect()
        };
        let told = "git show feature:<path>";
        for (checkout, expected) in [
            (None, told),
            (None, "+a-new"),
            (Some(worktree.clone()), worktree.as_str()),
        ] {
            let mut content = TabContent::clone(&*host.content(&workspace, key).unwrap());
            content.tab.local_branch_view = Some("feature".into());
            content.tab.checkout_root = checkout;
            let hooks = host.task_hooks();
            let run = crate::runs::RunTab {
                host: host.tasks(),
                hooks: &hooks,
                content: &content,
            };
            let deadline = Instant::now() + WAIT;
            while let Err(error) = crate::runs::validate_accepted(&run, "current") {
                anyhow::ensure!(Instant::now() < deadline, "{}", error.message);
                std::thread::sleep(Duration::from_millis(20));
            }
            while !log().iter().any(|line| line.contains(expected)) {
                anyhow::ensure!(Instant::now() < deadline, "no {expected}: {:?}", log());
                std::thread::sleep(Duration::from_millis(20));
            }
        }
        Ok(())
    })
}

fn ignore_in_repo(repo: &str, globs: &[&str]) {
    let file = er_core::projects_pins::ProjectsFile {
        projects: vec![er_core::projects_pins::ProjectRecord {
            id: "local-ledger".to_string(),
            name: "northwind/ledger".to_string(),
            root_path: repo.to_string(),
            remote: None,
            review_ignore_globs: globs.iter().map(|glob| glob.to_string()).collect(),
            ..Default::default()
        }],
        active_id: None,
    };
    let key = er_store::layout::app_key::<er_core::projects_pins::ProjectsFile>()
        .unwrap_or_else(|e| panic!("{e}"));
    er_store::layout::store()
        .write_durable(&key, &file)
        .unwrap_or_else(|e| panic!("{e}"));
}

fn refused_with_ignored(request: RunRequest, globs: &[&str]) -> anyhow::Result<(String, usize)> {
    let mut seen = (String::new(), 0);
    with_repo(|dir, repo| {
        ignore_in_repo(repo, globs);
        let agent = Agent::in_dir(dir);
        let host = ServiceHost::new(gated_ports(Arc::default()), agent.write_config(50));
        let (key, _) = loaded(&host, repo)?;
        seen.0 = match host.run(key, request).recv_timeout(WAIT)? {
            Ok(()) => String::new(),
            Err(error) => error.message,
        };
        seen.1 = host.tasks().rows().len();
        for row in host.tasks().rows() {
            host.tasks().stop(&row.id);
        }
        crate::test_support::open_gate(&agent.first);
        crate::test_support::open_gate(&agent.second);
        Ok(())
    })?;
    Ok(seen)
}

#[test]
fn an_expert_run_over_only_ignored_files_is_refused() -> anyhow::Result<()> {
    let (refused, queued) = refused_with_ignored(
        RunRequest::Expert {
            scope: "current".into(),
            expert_id: "security".into(),
        },
        &["src/**"],
    )?;
    assert_eq!(refused, "Nothing to review after ignored files are removed");
    assert_eq!(queued, 0);
    Ok(())
}

#[test]
fn a_validation_keeps_the_ignored_files_out_of_the_bucket_diff() -> anyhow::Result<()> {
    let hash = er_core::hash::compute_diff_hash(RAW);
    let mut seen = None;
    with_repo(|dir, repo| {
        ignore_in_repo(repo, &["src/b.rs"]);
        let agent = Agent::in_dir(dir);
        let host = ServiceHost::new(gated_ports(Arc::default()), agent.write_config(50));
        let (key, content) = loaded(&host, repo)?;
        let bucket = std::path::Path::new(&content.context.er_dir);
        er_store::sidecar_fixtures::write_sidecar_json::<er_core::review::ErReview>(
            bucket,
            serde_json::json!({
                "version": 1, "diff_hash": hash, "created_at": "t0",
                "files": { "src/a.rs": { "risk": "low", "findings": [] } }
            }),
        );
        let ran = host
            .run(
                key,
                RunRequest::Validate {
                    scope: "current".into(),
                },
            )
            .recv_timeout(WAIT)?;
        seen = std::fs::read_to_string(bucket.join("diff-tmp")).ok();
        for row in host.tasks().rows() {
            host.tasks().stop(&row.id);
        }
        crate::test_support::open_gate(&agent.first);
        crate::test_support::open_gate(&agent.second);
        ran.map_err(|error| anyhow::anyhow!(error.message))
    })?;
    let diff = seen.ok_or_else(|| anyhow::anyhow!("no diff-tmp in the bucket"))?;
    assert!(diff.contains("src/a.rs"), "{diff}");
    assert!(!diff.contains("src/b.rs"), "{diff}");
    Ok(())
}

#[test]
fn a_scoped_run_on_an_ignored_file_is_refused() -> anyhow::Result<()> {
    let mut refused = String::new();
    with_repo(|dir, repo| {
        ignore_in_repo(repo, &["src/b.rs"]);
        let agent = Agent::in_dir(dir);
        let host = ServiceHost::new(gated_ports(Arc::default()), agent.write_config(50));
        let (_, content) = loaded(&host, repo)?;
        let hooks = host.task_hooks();
        let run = crate::runs::RunTab {
            host: host.tasks(),
            hooks: &hooks,
            content: &content,
        };
        let ask = crate::runs::scoped::ScopedAsk::new(
            "branch".to_string(),
            vec!["src/b.rs".to_string()],
            vec!["general".to_string()],
            None,
        )
        .map_err(|error| anyhow::anyhow!(error.message))?;
        if let Err(error) = crate::runs::scoped::scoped(&run, ask) {
            refused = error.message;
        }
        for row in host.tasks().rows() {
            host.tasks().stop(&row.id);
        }
        crate::test_support::open_gate(&agent.first);
        crate::test_support::open_gate(&agent.second);
        Ok(())
    })?;
    assert_eq!(refused, "No diff for selected files");
    Ok(())
}
