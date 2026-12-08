use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use crate::tab_key::TabKey;
use er_agent::card_ai_context::HeadOnDisk;
use er_core::tab_identity::{DiffMode, ResolvedTab};
use er_core::tabs_record::{TabDescriptor, TabKind};
use er_github::ports::Ports;

use super::context::{
    content_ask_tab, finding_ask, reviewed_head, AskContext, AskHead, AskRev, AskTab,
};
use super::run::{parsed_for_finding, AskHooks, AskedTab};
use crate::actor::WorkspaceDeps;
use crate::protocol::Command;
use crate::{TabContent, WorkspaceHandle};

const HEAD: &str = "\
diff --git a/src/a.rs b/src/a.rs
--- a/src/a.rs
+++ b/src/a.rs
@@ -1,3 +1,3 @@
 a-one
-a-old
+a-new
 a-three
";

/// The newest commit's diff, which History shows first.
const COMMIT: &str = "\
diff --git a/src/c.rs b/src/c.rs
--- a/src/c.rs
+++ b/src/c.rs
@@ -1 +1 @@
-c-old
+c-new
";

fn lazy_raw() -> String {
    let mut raw = HEAD.to_string();
    let filler = "x".repeat(120);
    for n in 0..2000 {
        let _ = write!(
            raw,
            "diff --git a/gen/f{n}.rs b/gen/f{n}.rs\n--- a/gen/f{n}.rs\n+++ b/gen/f{n}.rs\n\
             @@ -1,2 +1,2 @@\n-old {filler}\n+new {filler}\n {filler}\n"
        );
    }
    raw
}

fn logged(hash: &str) -> er_git::CommitInfo {
    er_git::CommitInfo {
        hash: hash.to_string(),
        short_hash: hash.to_string(),
        subject: format!("subject {hash}"),
        author: "you".to_string(),
        date: "2026-11-01T00:00:00Z".to_string(),
        relative_date: String::new(),
        file_count: 0,
        adds: 1,
        dels: 1,
        is_merge: false,
        diffstat_known: true,
    }
}

fn ports(raw: &str) -> Ports {
    let git: Arc<dyn er_git::Git> = Arc::new(
        er_git::FakeGit::default()
            .with_current_branch(Ok("feature".to_string()))
            .with_detect_base_branch(Ok("main".to_string()))
            .with_diff_shortstat((1, 1, 1))
            .with_commit_shortstats(HashMap::new())
            .with_diff_raw(Ok(raw.to_string()))
            .with_diff_against_branch(Ok(raw.to_string()))
            .with_log_range(Ok(vec![logged("c2"), logged("c1")]))
            .with_diff_commit(Ok(COMMIT.to_string()))
            .with_unpushed_shas(["c2".to_string()].into_iter().collect())
            .with_rev_parse_verify(Ok(Some("b".repeat(40))))
            .with_blob_oid(Ok("b".repeat(40)))
            .with_is_merge_in_progress(false),
    );
    Ports::with_git(git)
}

fn with_storage(test: impl FnOnce(&Path)) {
    let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    er_store::root::with_process_test_storage_root(dir.path().join("storage"), || {
        test(dir.path());
    });
}

fn repo(dir: &Path) -> String {
    let root = dir.join("repo");
    std::fs::create_dir_all(&root).unwrap_or_else(|e| panic!("repo: {e}"));
    root.to_string_lossy().into_owned()
}

fn tab_of(kind: TabKind, repo: &str) -> TabDescriptor {
    TabDescriptor {
        kind,
        repo_root: repo.to_string(),
        branch: None,
        pr_owner: None,
        pr_repo: None,
        pr_number: None,
        pr_head_ref: None,
        base_ref: None,
        extra: serde_json::Map::new(),
    }
}

fn branch_view(repo: &str) -> TabDescriptor {
    TabDescriptor {
        branch: Some("topic".to_string()),
        ..tab_of(TabKind::LocalBranch, repo)
    }
}

fn content_tab(
    ports: &Ports,
    descriptor: &TabDescriptor,
    mode: Option<DiffMode>,
) -> (WorkspaceHandle, TabKey, Arc<TabContent>) {
    let handle = crate::spawn(WorkspaceDeps::new(ports.clone()));
    let key = TabKey::next();
    let load = Command::LoadTab {
        key,
        tab: descriptor.clone(),
        mode: None,
    };
    let loaded = handle.send_and_wait_with(load, Duration::from_secs(10));
    assert!(loaded.is_ok(), "{loaded:?}");
    if let Some(mode) = mode {
        let switch = Command::SetDiffMode {
            key,
            mode,
            pr_number: None,
        };
        let moved = handle.send_and_wait_with(switch, Duration::from_secs(10));
        assert!(moved.is_ok(), "{moved:?}");
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        while handle.view().tab(key).is_none_or(|c| c.tab.mode != mode) {
            assert!(
                std::time::Instant::now() < deadline,
                "the switch to {mode:?}"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    let content = handle
        .view()
        .tab(key)
        .cloned()
        .unwrap_or_else(|| panic!("no content"));
    (handle, key, content)
}

fn hooks(handle: &WorkspaceHandle, ports: &Ports) -> AskHooks {
    let (sender, reader) = (handle.clone(), handle.clone());
    AskHooks {
        ports: ports.clone(),
        config: Arc::default(),
        send: Arc::new(move |_, command| {
            sender.send_and_wait_with(command, Duration::from_secs(10))
        }),
        content: Arc::new(move |key, _| reader.view().tab(key).cloned()),
        notify: Arc::new(|_| {}),
        landed: Arc::new(|_| {}),
    }
}

fn shown(tab: &AskTab<'_>) -> (String, String, String, String, Option<String>) {
    (
        tab.repo_root.to_string(),
        tab.base_branch.to_string(),
        tab.current_branch.to_string(),
        tab.work_dir.clone(),
        tab.raw_diff.clone(),
    )
}

/// On a plain local tab in History, with the newest commit shown, the ask
/// reads no raw diff: the fetch refuses History. The content holds the
/// commit's diff, which a step with no guard would answer.
#[test]
fn a_history_ask_reads_no_raw_diff() {
    with_storage(|dir| {
        let ports = ports(HEAD);
        let repo = repo(dir);
        let descriptor = tab_of(TabKind::Working, &repo);
        let (_, _, content) = content_tab(&ports, &descriptor, Some(DiffMode::History));
        assert!(
            !content.diff.meta.raw.is_empty(),
            "the content shows no commit"
        );

        let on = shown(&content_ask_tab(&ports, &content));
        assert_eq!(on.0, repo);
        assert_eq!(on.4, None);
    });
}

/// A branch view whose branch is checked out nowhere matches the review rule
/// in every view, so in History only the view skip keeps the ask off the
/// content's diff, the commit's; the fetch refuses History.
#[test]
fn a_history_ask_on_an_unchecked_out_branch_reads_no_diff() {
    with_storage(|dir| {
        let ports = ports(HEAD);
        let repo = repo(dir);
        let descriptor = branch_view(&repo);
        let (_, _, content) = content_tab(&ports, &descriptor, Some(DiffMode::History));
        let id = content.tab.identity();
        assert!(id.checkout_root.is_none(), "the branch has a checkout");
        assert!(crate::review_flow::driver::cached_diff_matches_scope(
            &id, "branch"
        ));
        assert!(!content.diff.meta.branch_diff_hash.is_empty(), "no hash");
        assert!(
            !content.diff.meta.raw.is_empty(),
            "the content shows no commit"
        );

        assert_eq!(crate::ask_raw_diff(&ports, &content), None);
    });
}

#[test]
fn a_finding_ask_on_a_stub_reads_its_line_content() {
    with_storage(|dir| {
        let raw = lazy_raw();
        assert!(raw.len() > 200_000, "the fixture is not lazy");
        let ports = ports(&raw);
        let repo = repo(dir);
        let descriptor = tab_of(TabKind::Working, &repo);
        let bucket =
            crate::descriptor_bucket(&*ports.git, &descriptor).unwrap_or_else(|e| panic!("{e}"));
        write_review(Path::new(&bucket), &raw);
        let path = "gen/f300.rs";

        let (handle, key, content) = content_tab(&ports, &descriptor, None);
        assert!(content.diff.meta.lazy, "the content is not lazy");
        assert!(
            content
                .diff
                .files
                .iter()
                .any(|f| f.path == path && f.hunks.is_empty()),
            "the finding's file is not a stub"
        );
        let first = content.diff.files[0].path.clone();
        let parse = Command::ParseFiles {
            key,
            paths: vec![first],
            expand: false,
        };
        let parsed = handle.send_and_wait_with(parse, Duration::from_secs(10));
        assert!(parsed.is_ok(), "{parsed:?}");
        let tab = AskedTab {
            key,
            workspace: String::new(),
            descriptor: descriptor.clone(),
            content: handle
                .view()
                .tab(key)
                .cloned()
                .unwrap_or_else(|| panic!("no content")),
        };
        let content = parsed_for_finding(&hooks(&handle, &ports), &tab, "f-1");
        let on =
            finding_ask(content_ask_tab(&ports, &content), "f-1").unwrap_or_else(|e| panic!("{e}"));

        assert!(on.line_content.is_some(), "the ask read no line content");
    });
}

/// A working tab loaded straight into its unstaged view, with no AI data, has
/// no branch hash, so the ask fetches the diff again rather than trust the
/// content's, which the working tree has moved past since.
#[test]
fn an_unhashed_diff_is_fetched_again() {
    with_storage(|dir| {
        let repo = dir.join("live");
        std::fs::create_dir_all(&repo).unwrap_or_else(|e| panic!("{e}"));
        for args in [
            &["init", "-q", "-b", "main"][..],
            &["config", "user.name", "Ask Test"],
            &["config", "user.email", "ask-test@example.invalid"],
            &["config", "commit.gpgsign", "false"],
        ] {
            git(&repo, args);
        }
        std::fs::write(repo.join("tracked.rs"), "one\n").unwrap_or_else(|e| panic!("{e}"));
        git(&repo, &["add", "tracked.rs"]);
        git(&repo, &["commit", "-qm", "baseline"]);
        std::fs::write(repo.join("tracked.rs"), "two\n").unwrap_or_else(|e| panic!("{e}"));

        let ports = Ports::cli();
        let descriptor = tab_of(TabKind::Working, &repo.to_string_lossy());
        let handle = crate::spawn(WorkspaceDeps::new(ports.clone()));
        let key = TabKey::next();
        let load = Command::LoadTab {
            key,
            tab: descriptor,
            mode: Some(DiffMode::Unstaged),
        };
        let loaded = handle.send_and_wait_with(load, std::time::Duration::from_secs(10));
        assert!(loaded.is_ok(), "{loaded:?}");
        let content = handle
            .view()
            .tab(key)
            .cloned()
            .unwrap_or_else(|| panic!("no content"));
        let meta = &content.diff.meta;
        assert!(
            meta.branch_diff_hash.is_empty(),
            "the view has a branch hash"
        );
        assert!(meta.raw.contains("+two"), "{}", meta.raw);
        let id = content.tab.identity();
        assert!(crate::review_flow::driver::cached_diff_matches_scope(
            &id, "unstaged"
        ));

        std::fs::write(repo.join("tracked.rs"), "three\n").unwrap_or_else(|e| panic!("{e}"));
        let fresh =
            er_github::diff_load::fetch_raw(&*ports.git, &*ports.github, &id, "unstaged", false)
                .ok();
        assert!(
            fresh.as_deref().is_some_and(|raw| raw.contains("+three")),
            "{fresh:?}"
        );

        assert_eq!(crate::ask_raw_diff(&ports, &content), fresh);
    });
}

// A fixture repo the test spawns git in, as a test may.
#[cfg(test)]
fn git(repo: &Path, args: &[&str]) {
    let output = std::process::Command::new("git")
        .args(args)
        .current_dir(repo)
        .output()
        .unwrap_or_else(|e| panic!("git: {e}"));
    assert!(output.status.success(), "git {args:?}: {output:?}");
}

fn write_review(bucket: &Path, raw: &str) {
    er_store::sidecar_fixtures::write_sidecar_json::<er_core::review::ErReview>(
        bucket,
        serde_json::json!({
            "version": 1,
            "diff_hash": er_core::hash::compute_diff_hash(raw),
            "files": {
                "gen/f300.rs": {
                    "risk": "low",
                    "findings": [{
                        "id": "f-1",
                        "severity": "low",
                        "title": "A defect",
                        "description": "It breaks.",
                        "hunk_index": 0,
                        "line_start": 1
                    }]
                }
            }
        }),
    );
}

#[cfg(test)]
fn git_out(repo: &Path, args: &[&str]) -> String {
    let output = std::process::Command::new("git")
        .args(args)
        .current_dir(repo)
        .output()
        .unwrap_or_else(|e| panic!("git: {e}"));
    assert!(output.status.success(), "git {args:?}: {output:?}");
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

fn pr_fixture(dir: &Path) -> (String, String, String) {
    let repo = dir.join("widgets");
    std::fs::create_dir_all(&repo).unwrap_or_else(|e| panic!("{e}"));
    for args in [
        &["init", "-q", "-b", "trunk"][..],
        &["config", "user.name", "Ask Test"],
        &["config", "user.email", "ask-test@example.invalid"],
        &["config", "commit.gpgsign", "false"],
    ] {
        git(&repo, args);
    }
    std::fs::write(repo.join("deploy.yml"), "key: from-variable\n")
        .unwrap_or_else(|e| panic!("{e}"));
    git(&repo, &["add", "deploy.yml"]);
    git(&repo, &["commit", "-qm", "baseline"]);
    let base = git_out(&repo, &["rev-parse", "HEAD"]);
    git(&repo, &["checkout", "-qb", "pr-topic"]);
    std::fs::write(repo.join("deploy.yml"), "key: hardcoded\n").unwrap_or_else(|e| panic!("{e}"));
    git(&repo, &["commit", "-qam", "hardcode"]);
    let head = git_out(&repo, &["rev-parse", "HEAD"]);
    git(&repo, &["checkout", "-q", "trunk"]);
    (repo.to_string_lossy().into_owned(), base, head)
}

fn local_tab(repo: &str, mode: DiffMode, pr_number: Option<u64>) -> ResolvedTab {
    ResolvedTab {
        repo_root: repo.to_string(),
        current_branch: "trunk".to_string(),
        base_branch: "trunk".to_string(),
        mode,
        tour_is_pr: false,
        remote_repo: None,
        pr_number,
        local_branch_view: None,
        pr_head_ref: None,
        checkout_root: Some(repo.to_string()),
    }
}

fn ask_with(repo: &str, head: Option<AskHead>) -> AskContext {
    AskContext {
        repo_root: repo.to_string(),
        base_branch: "trunk".to_string(),
        current_branch: "trunk".to_string(),
        work_dir: repo.to_string(),
        head,
        files: Vec::new(),
        raw_diff: Some(
            "diff --git a/deploy.yml b/deploy.yml\n--- a/deploy.yml\n+++ b/deploy.yml\n\
             @@ -1 +1 @@\n-key: from-variable\n+key: hardcoded\n"
                .to_string(),
        ),
        file: "deploy.yml".to_string(),
        hunk_index: 0,
        line_start: Some(1),
        line_content: None,
        thread_body: "Is the key still read from a variable?".to_string(),
        finding_title: None,
        finding_description: None,
    }
}

#[test]
fn a_pr_diff_ask_whose_head_is_local_reads_it_with_git_show() {
    let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let (repo, _, head) = pr_fixture(dir.path());
    let tab = local_tab(&repo, DiffMode::PrDiff, Some(7));

    let found = reviewed_head(&er_git::CliGit, &tab, Some(&head), &repo);
    assert_eq!(
        found,
        Some(AskHead {
            rev: AskRev::PrHead(Some(head.clone())),
            on_disk: HeadOnDisk::InRepository,
        })
    );
    let system = ask_with(&repo, found).system_prompt();
    assert!(
        system.contains(&format!("- **PR head:** `{head}`")),
        "{system}"
    );
    assert!(system.contains("It is **not** the PR head"), "{system}");
    assert!(
        system.contains(&format!("`git show {head}:<path>`")),
        "{system}"
    );
}

#[test]
fn a_pr_diff_ask_whose_head_is_absent_judges_from_the_diff() {
    let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let (repo, _, _) = pr_fixture(dir.path());
    let tab = local_tab(&repo, DiffMode::PrDiff, Some(7));
    let absent = "f".repeat(40);

    let found = reviewed_head(&er_git::CliGit, &tab, Some(&absent), &repo);
    assert_eq!(
        found,
        Some(AskHead {
            rev: AskRev::PrHead(Some(absent.clone())),
            on_disk: HeadOnDisk::Missing,
        })
    );
    let system = ask_with(&repo, found).system_prompt();
    assert!(
        system.contains("is not in the local repository"),
        "{system}"
    );
    assert!(system.contains("Files on disk show `trunk`"), "{system}");
    assert!(!system.contains("git show"), "{system}");
}

#[test]
fn a_pr_diff_ask_on_the_checked_out_head_reads_disk() {
    let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let (repo, base, _) = pr_fixture(dir.path());
    let tab = local_tab(&repo, DiffMode::PrDiff, Some(7));

    let found = reviewed_head(&er_git::CliGit, &tab, Some(&base), &repo);
    assert_eq!(found.map(|head| head.on_disk), Some(HeadOnDisk::CheckedOut));
}

#[test]
fn a_working_tree_ask_names_no_other_revision() {
    let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let (repo, _, head) = pr_fixture(dir.path());
    for mode in [DiffMode::Branch, DiffMode::Unstaged, DiffMode::Staged] {
        let tab = local_tab(&repo, mode, Some(7));
        assert_eq!(
            reviewed_head(&er_git::CliGit, &tab, Some(&head), &repo),
            None
        );
    }
    let system = ask_with(&repo, None).system_prompt();
    assert!(!system.contains("Revision under review"), "{system}");
    assert!(!system.contains("PR head"), "{system}");
}

#[test]
fn a_branch_viewed_without_a_checkout_is_read_from_its_ref() {
    let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let (repo, _, _) = pr_fixture(dir.path());
    let tab = ResolvedTab {
        local_branch_view: Some("pr-topic".to_string()),
        checkout_root: None,
        ..local_tab(&repo, DiffMode::Branch, None)
    };

    let found = reviewed_head(&er_git::CliGit, &tab, None, &repo);
    assert_eq!(
        found,
        Some(AskHead {
            rev: AskRev::Branch("pr-topic".to_string()),
            on_disk: HeadOnDisk::InRepository,
        })
    );
    let system = ask_with(&repo, found).system_prompt();
    assert!(system.contains("`git show pr-topic:<path>`"), "{system}");
}
