use std::sync::Arc;

use er_core::identity::no_repeat_key;
use er_core::pr_bot_post::{PrBotFindingInput, SUMMARY_MARKER};
use er_core::relocate::Side;
use er_core::review::FindingMark;
use er_git::{FakeGit, GitError};
use er_github::ports::Ports;
use er_github::{CreatedComment, FakeGitHub, GitHubComment, GitHubUser, IssueComment};

use super::*;

const BOT: &str = "github-actions[bot]";
const HEAD: &str = "abc123";
const DIFF: &str = "diff --git a/src/a.rs b/src/a.rs\n--- a/src/a.rs\n+++ b/src/a.rs\n@@ -1,2 +1,4 @@\n one\n+two\n+three\n four\n";

fn target() -> PrTarget {
    PrTarget {
        repo_root: "/repo".into(),
        owner: "acme".into(),
        repo: "app".into(),
        pr: 7,
    }
}

fn finding(title: &str, line: usize, mark: FindingMark, body: &str) -> PrBotFindingInput {
    PrBotFindingInput {
        file: "src/a.rs".into(),
        line_start: Some(line),
        line_end: None,
        side: Side::New,
        title: title.into(),
        body: body.into(),
        mark,
        lens: "security".to_string(),
        category: "bug".to_string(),
    }
}

fn marked(title: &str, body: &str) -> String {
    format!(
        "**Important** {title}\n\n{body}\n\n<!-- er-finding:v2:{}:security:bug -->",
        no_repeat_key("src/a.rs", title)
    )
}

fn review_comment(id: u64, author: &str, body: &str) -> GitHubComment {
    GitHubComment {
        id,
        body: body.into(),
        path: Some("src/a.rs".into()),
        line: Some(2),
        start_line: None,
        original_line: Some(2),
        original_start_line: None,
        side: Some("RIGHT".into()),
        in_reply_to_id: None,
        user: GitHubUser {
            login: author.into(),
        },
        created_at: String::new(),
        updated_at: String::new(),
        diff_hunk: None,
        outdated: false,
        reactions: None,
        author_association: None,
    }
}

fn issue_comment(id: u64, author: &str, body: &str) -> IssueComment {
    IssueComment {
        id,
        body: body.into(),
        user: GitHubUser {
            login: author.into(),
        },
        created_at: String::new(),
    }
}

fn github(review: Vec<GitHubComment>, issues: Vec<IssueComment>) -> FakeGitHub {
    FakeGitHub::default()
        .with_pr_comments_remote(Ok(review))
        .with_issue_comments(Ok(issues))
        .with_pr_head_oid_remote(Ok(HEAD.into()))
        .with_submit_review_remote(Ok(()))
        .with_update_review_comment(Ok(()))
        .with_delete_comment(Ok(()))
        .with_post_general(Ok(CreatedComment {
            id: 900,
            created_at: String::new(),
            author: BOT.into(),
        }))
        .with_update_issue_comment(Ok(()))
        .with_delete_issue_comment(Ok(()))
}

fn ports(github: &Arc<FakeGitHub>, head: &str) -> Ports {
    Ports {
        git: Arc::new(FakeGit::default().with_rev_parse_commit(Ok(head.into()))),
        github: Arc::clone(github) as Arc<dyn er_github::GitHub>,
    }
}

fn inputs(complete: bool, findings: &[PrBotFindingInput]) -> PostInputs<'_> {
    PostInputs {
        complete,
        findings,
        notes: Vec::new(),
        diff: DIFF,
        bot_login: BOT,
    }
}

fn calls_named(github: &FakeGitHub, name: &str) -> Vec<String> {
    github
        .calls()
        .into_iter()
        .filter(|call| call.starts_with(&format!("{name}(")))
        .collect()
}

#[test]
fn a_planted_marker_from_another_author_does_not_silence_a_finding() {
    let github = Arc::new(github(
        vec![review_comment(5, "author", &marked("Bug", "planted"))],
        vec![issue_comment(
            6,
            "author",
            &format!("fake\n\n{SUMMARY_MARKER}"),
        )],
    ));
    let findings = [finding("Bug", 2, FindingMark::Important, "real")];
    let counts = post_findings(&ports(&github, HEAD), &target(), inputs(true, &findings)).unwrap();

    assert_eq!(counts.created, 1);
    assert_eq!(counts.updated, 0);
    assert_eq!(counts.summary, "created");
    let submitted = calls_named(&github, "submit_review_remote");
    assert_eq!(
        submitted.len(),
        1,
        "one review carries every new line comment"
    );
    assert!(
        submitted[0].contains("commit_id=\"abc123\""),
        "{}",
        submitted[0]
    );
    assert!(
        submitted[0].contains("event=\"COMMENT\""),
        "{}",
        submitted[0]
    );
    assert!(calls_named(&github, "update_review_comment").is_empty());
    assert!(calls_named(&github, "update_issue_comment").is_empty());
    assert!(calls_named(&github, "delete_issue_comment").is_empty());
    assert_eq!(calls_named(&github, "post_general").len(), 1);
}

#[test]
fn the_bots_comments_are_edited_and_its_duplicates_deleted() {
    let github = Arc::new(github(
        vec![
            review_comment(10, BOT, &marked("Bug", "old")),
            review_comment(11, BOT, &marked("Bug", "old")),
            review_comment(12, BOT, &marked("Same", "same")),
        ],
        vec![
            issue_comment(20, BOT, &format!("old\n\n{SUMMARY_MARKER}")),
            issue_comment(21, BOT, &format!("old\n\n{SUMMARY_MARKER}")),
        ],
    ));
    let findings = [
        finding("Bug", 2, FindingMark::Important, "new"),
        finding("Same", 3, FindingMark::Important, "same"),
        finding("Tidy", 3, FindingMark::Nit, "nit"),
    ];
    let counts = post_findings(&ports(&github, HEAD), &target(), inputs(true, &findings)).unwrap();

    assert_eq!(counts.created, 0);
    assert_eq!(counts.updated, 1);
    assert_eq!(counts.unchanged, 1);
    assert_eq!(counts.duplicates_deleted, 2);
    assert_eq!(counts.summary, "updated");
    assert!(calls_named(&github, "submit_review_remote").is_empty());
    assert_eq!(calls_named(&github, "pr_head_oid_remote").len(), 1);
    let updated = calls_named(&github, "update_review_comment");
    assert_eq!(updated.len(), 1);
    assert!(updated[0].contains("comment_id=10"), "{}", updated[0]);
    let deleted = calls_named(&github, "delete_comment");
    assert_eq!(deleted.len(), 1);
    assert!(deleted[0].contains("comment_id=11"), "{}", deleted[0]);
    let summary = calls_named(&github, "update_issue_comment");
    assert!(summary[0].contains("comment_id=20"), "{}", summary[0]);
    assert!(summary[0].contains("1 nit"), "{}", summary[0]);
    let dropped = calls_named(&github, "delete_issue_comment");
    assert!(dropped[0].contains("comment_id=21"), "{}", dropped[0]);
}

#[test]
fn a_refused_review_still_updates_the_summary_and_reports_the_refusal() {
    let github = Arc::new(
        github(
            vec![review_comment(10, BOT, &marked("Old", "old"))],
            Vec::new(),
        )
        .with_submit_review_remote(Err(er_github::GhError::Unprocessable {
            message: "Validation Failed".into(),
        })),
    );
    let findings = [
        finding("Bug", 2, FindingMark::Important, "new"),
        finding("Old", 3, FindingMark::Important, "edited"),
    ];
    let error =
        post_findings(&ports(&github, HEAD), &target(), inputs(true, &findings)).unwrap_err();

    assert!(
        format!("{error:#}").contains("Validation Failed"),
        "{error:#}"
    );
    assert_eq!(calls_named(&github, "update_review_comment").len(), 1);
    let summary = calls_named(&github, "post_general");
    assert_eq!(summary.len(), 1);
    assert!(
        summary[0].contains("line comments could not be posted"),
        "{summary:?}"
    );
}

#[test]
fn mentions_are_broken_before_they_reach_github() {
    let github = Arc::new(github(Vec::new(), Vec::new()));
    let findings = [finding(
        "Ask @octocat",
        2,
        FindingMark::Important,
        "cc @acme/team",
    )];
    post_findings(&ports(&github, HEAD), &target(), inputs(true, &findings)).unwrap();

    let submitted = calls_named(&github, "submit_review_remote").join("\n");
    assert!(!submitted.contains("@octocat"), "{submitted}");
    assert!(!submitted.contains("@acme"), "{submitted}");
    let summary = calls_named(&github, "post_general").join("\n");
    assert!(!summary.contains("@octocat"), "{summary}");
}

#[test]
fn an_incomplete_review_posts_only_its_summary() {
    let github = Arc::new(github(
        vec![review_comment(10, BOT, &marked("Bug", "old"))],
        Vec::new(),
    ));
    let findings = [finding("Bug", 2, FindingMark::Important, "new")];
    let counts = post_findings(&ports(&github, HEAD), &target(), inputs(false, &findings)).unwrap();

    assert_eq!(counts.summary, "created");
    assert_eq!(counts.no_longer_raised, 0);
    assert!(calls_named(&github, "pr_comments_remote").is_empty());
    assert!(calls_named(&github, "submit_review_remote").is_empty());
    assert!(calls_named(&github, "update_review_comment").is_empty());
    let summary = calls_named(&github, "post_general").join("\n");
    assert!(summary.contains("incomplete"), "{summary}");
}

#[test]
fn a_checkout_off_the_pull_requests_head_posts_nothing() {
    let github = Arc::new(github(Vec::new(), Vec::new()));
    let findings = [finding("Bug", 2, FindingMark::Important, "new")];
    let error =
        post_findings(&ports(&github, "other"), &target(), inputs(true, &findings)).unwrap_err();

    assert!(format!("{error:#}").contains("head"), "{error:#}");
    assert!(calls_named(&github, "submit_review_remote").is_empty());
    assert!(calls_named(&github, "post_general").is_empty());
}

#[test]
fn a_stored_credential_in_any_config_scope_refuses_the_review() {
    let with = |config: Result<String, GitError>| Ports {
        git: Arc::new(FakeGit::default().with_config_list_all(config)),
        github: Arc::new(FakeGitHub::default()),
    };
    let header = with(Ok(
        "local\0http.https://github.com/.extraheader\nAUTHORIZATION: basic SECRET\0".into(),
    ));
    let error = refuse_stored_credential(&header, "/repo", false).unwrap_err();
    assert!(error.to_string().contains("persist-credentials"), "{error}");
    assert!(!error.to_string().contains("SECRET"), "{error}");

    let url = with(Ok(
        "local\0remote.origin.url\nhttps://x-access-token:SECRET@github.com/acme/app\0".into(),
    ));
    let error = refuse_stored_credential(&url, "/repo", false).unwrap_err();
    assert!(
        error.to_string().contains("URL with credentials"),
        "{error}"
    );
    assert!(!error.to_string().contains("SECRET"), "{error}");

    let helper = || with(Ok("global\0credential.helper\nstore\0".into()));
    refuse_stored_credential(&helper(), "/repo", false).unwrap();
    assert!(refuse_stored_credential(&helper(), "/repo", true).is_err());

    let clean = with(Ok(
        "local\0remote.origin.url\nhttps://github.com/acme/app\0".into(),
    ));
    refuse_stored_credential(&clean, "/repo", true).unwrap();

    let broken = with(Err(GitError::Failed {
        context: "git config --list failed".into(),
        stderr: String::new(),
    }));
    assert!(refuse_stored_credential(&broken, "/repo", false).is_err());
}

#[test]
fn a_real_checkout_with_an_included_credential_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q"]);
    let included = dir.path().join("credentials.cfg");
    std::fs::write(
        &included,
        "[http \"https://github.com/\"]\n\textraheader = AUTHORIZATION: basic x\n",
    )
    .unwrap();
    let key = format!("includeIf.gitdir:{}/.git.path", repo.display());
    git(&repo, &["config", &key, included.to_str().unwrap()]);
    let root = repo.to_string_lossy().into_owned();
    assert!(refuse_stored_credential(&Ports::cli(), &root, false).is_err());
}

fn vars(pairs: &[(&str, &str)]) -> EnvVars {
    EnvVars::new(
        pairs
            .iter()
            .map(|(name, value)| ((*name).to_string(), (*value).to_string()))
            .collect(),
    )
}

#[test]
fn a_review_step_in_actions_refuses_a_github_token() {
    let error = refuse_token_in_ci(&vars(&[("GITHUB_ACTIONS", "true"), ("GITHUB_TOKEN", "t")]))
        .unwrap_err();
    assert!(error.to_string().contains("GITHUB_TOKEN"), "{error}");
    let error = refuse_token_in_ci(&vars(&[
        ("GITHUB_ACTIONS", "true"),
        ("INPUT_SECRET", "ghs_SECRETVALUE0123456789"),
    ]))
    .unwrap_err();
    assert!(error.to_string().contains("INPUT_SECRET"), "{error}");
    assert!(!error.to_string().contains("SECRETVALUE"), "{error}");
    refuse_token_in_ci(&vars(&[("GITHUB_ACTIONS", "true")])).unwrap();
    refuse_token_in_ci(&vars(&[("GH_TOKEN", "t")])).unwrap();
}

#[test]
fn any_ci_counts_as_strict_and_refuses_an_askpass_program() {
    assert!(vars(&[("CI", "true")]).in_ci());
    assert!(vars(&[("CI", "1")]).in_ci());
    assert!(vars(&[("GITHUB_ACTIONS", "TRUE")]).in_ci());
    assert!(!vars(&[("CI", "false")]).in_ci());
    let error = refuse_token_in_ci(&vars(&[("CI", "true"), ("GITHUB_TOKEN", "t")])).unwrap_err();
    assert!(error.to_string().contains("GITHUB_TOKEN"), "{error}");
    let error =
        refuse_token_in_ci(&vars(&[("CI", "true"), ("GIT_ASKPASS", "/usr/bin/ask")])).unwrap_err();
    assert!(error.to_string().contains("GIT_ASKPASS"), "{error}");
    assert!(!error.to_string().contains("/usr/bin/ask"), "{error}");
    refuse_token_in_ci(&vars(&[("GIT_ASKPASS", "/usr/bin/ask")])).unwrap();
}

#[test]
fn a_head_mismatch_stops_edits_and_the_summary_too() {
    let github = Arc::new(github(
        vec![review_comment(10, BOT, &marked("Bug", "old"))],
        vec![issue_comment(20, BOT, &format!("old\n\n{SUMMARY_MARKER}"))],
    ));
    let findings = [finding("Bug", 2, FindingMark::Important, "new")];
    let error =
        post_findings(&ports(&github, "other"), &target(), inputs(true, &findings)).unwrap_err();
    assert!(format!("{error:#}").contains("head"), "{error:#}");
    for write in [
        "submit_review_remote",
        "update_review_comment",
        "delete_comment",
        "post_general",
        "update_issue_comment",
        "delete_issue_comment",
    ] {
        assert!(calls_named(&github, write).is_empty(), "{write} ran");
    }
}

#[cfg(test)]
fn git(repo: &std::path::Path, args: &[&str]) {
    let status = std::process::Command::new("git")
        .args(args)
        .current_dir(repo)
        .status()
        .unwrap();
    assert!(status.success(), "git {args:?}");
}

fn fake_agents(bucket: &str) -> ErConfig {
    use er_core::config::{AiHubConfig, AiModelConfig, AiProviderConfig};
    use er_core::config::{ReviewModelGroups, ReviewModelRef};
    let script = er_agent::test_support::staged_script(
        &"case \"$1\" in\n\
         *triage.json*) __PREAMBLE__; printf '{\"version\":1,\"diff_hash\":\"%s\",\"verdict\":{\"primary\":\"arena\",\"experts\":[\"security\"]}}' \"$h\" > \"$out/triage.json\" ;;\n\
         *experts/security.json*) __PREAMBLE__; mkdir -p \"$out/experts\"; printf '{\"version\":1,\"expert_id\":\"security\",\"diff_hash\":\"%s\",\"files\":{}}' \"$h\" > \"$out/experts/security.json\" ;;\n\
         *review.json*) __PREAMBLE__; __REVIEW__ ;;\n\
         *) echo \"unexpected prompt\" >&2; exit 2 ;;\n\
         esac"
            .replace("__PREAMBLE__", er_agent::test_support::STAGING_PREAMBLE)
            .replace("__REVIEW__", er_agent::test_support::WRITE_REVIEW_SIDECARS),
        bucket,
    );
    let provider = AiProviderConfig {
        command: "/bin/sh".into(),
        args: vec!["-c".into(), script, "fake-flow".into(), "{prompt}".into()],
        models: vec![AiModelConfig {
            id: "fake-model".into(),
            ..Default::default()
        }],
        ..Default::default()
    };
    let model = || ReviewModelRef {
        provider_id: "fake".into(),
        model_id: "fake-model".into(),
    };
    ErConfig {
        ai_hub: AiHubConfig {
            default_provider: Some("fake".into()),
            providers: [("fake".into(), provider)].into(),
            review_models: ReviewModelGroups {
                fast: vec![model()],
                standard: vec![model()],
                advanced: vec![model()],
            },
            max_concurrent_reviews: 16,
            max_concurrent_arena_reviews: 16,
            max_concurrent_agents: 16,
            ..Default::default()
        },
        ..Default::default()
    }
}

#[test]
fn a_deep_triage_runs_standard_headlessly_and_the_stored_review_says_so() {
    let _serial = er_agent::agent_slots::test_serial();
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    std::fs::create_dir_all(repo.join("src")).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    git(&repo, &["config", "user.name", "Test"]);
    git(&repo, &["config", "user.email", "test@example.invalid"]);
    std::fs::write(repo.join("src/lib.rs"), "fn a() {}\n").unwrap();
    git(&repo, &["add", "."]);
    git(
        &repo,
        &["-c", "commit.gpgsign=false", "commit", "-qm", "seed"],
    );
    git(&repo, &["checkout", "-q", "-b", "feature"]);
    std::fs::write(repo.join("src/lib.rs"), "fn a() {}\nfn b() {}\n").unwrap();
    git(
        &repo,
        &["-c", "commit.gpgsign=false", "commit", "-qam", "change"],
    );

    er_store::root::with_process_test_storage_root(dir.path(), || {
        let target = PrTarget {
            repo_root: repo.to_string_lossy().into_owned(),
            owner: "acme".into(),
            repo: "app".into(),
            pr: 7,
        };
        let config = fake_agents(&target.bucket());
        let ports = Ports::cli();
        refuse_stored_credential(&ports, &target.repo_root, false).unwrap();
        preflight_agents(&config, &EnvVars::default()).unwrap();
        run_review(&ports, &config, &target, "main").unwrap();

        let stored = read_review(&target, false).unwrap();
        assert!(stored.outcome.complete, "{:?}", stored.outcome);
        assert!(stored.outcome.capped_from_deep, "{:?}", stored.outcome);
        assert_eq!(
            stored.outcome.depth,
            Some(er_core::workflow::WorkflowKind::Standard)
        );
        assert!(stored.findings.is_empty());
        assert!(stored.diff.contains("fn b()"), "{}", stored.diff);
        let report = report(&target, &stored);
        assert_eq!(report.exit_code(), EXIT_CLEAN);
        assert_eq!(report.depth, Some("standard"));
    });
}

#[test]
fn a_post_before_any_review_posts_an_incomplete_summary() {
    let dir = tempfile::tempdir().unwrap();
    er_store::root::with_test_storage_root(dir.path(), || {
        let error = read_review(&target(), false).err().unwrap();
        assert!(error.to_string().contains("er review --pr 7"), "{error}");

        let stored = read_review(&target(), true).unwrap();
        assert!(!stored.outcome.recorded && !stored.outcome.complete);
        assert_eq!(report(&target(), &stored).exit_code(), EXIT_ERROR);

        let github = Arc::new(github(Vec::new(), Vec::new()));
        post_findings(
            &ports(&github, HEAD),
            &target(),
            PostInputs {
                complete: stored.outcome.complete,
                findings: &stored.findings,
                notes: stored.notes.clone(),
                diff: &stored.diff,
                bot_login: BOT,
            },
        )
        .unwrap();
        let summary = calls_named(&github, "post_general").join("\n");
        assert!(summary.contains("incomplete"), "{summary}");
        assert!(summary.contains("recorded no review"), "{summary}");
    });
}
