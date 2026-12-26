use std::path::{Path, PathBuf};

use er_core::accepted_findings::AcceptedFindings;
use er_core::annotations::{ErGithubComments, ErNotes, ErQuestions};
use er_core::config::ErConfig;
use er_core::experts::ExpertReview;
use er_core::professor::ProfessorReview;
use er_core::review::{ErReview, FixAnchor};
use er_protocol as wire;
use er_store::sidecar_fixtures::{write_sidecar_json, write_sidecar_json_slot};
use serde_json::{json, Value};

use super::*;

mod dismissed;
mod documents;
mod validation;

const AFTER: &str = "\
diff --git a/src/a.rs b/src/a.rs
--- a/src/a.rs
+++ b/src/a.rs
@@ -1,4 +1,9 @@
 fn one() {}
+// 1
+// 2
+// 3
+// 4
+// 5
 fn two() {}
-let old = 0;
+let anchored = 1;
 fn tail() {}
";

const ANCHORED: &str = "let anchored = 1;";
const OLD_LINE: u64 = 3;
const NEW_LINE: u64 = 8;
const OLD_HEAD: &str = "old-head";

fn finding_row(id: &str, line: u64, content: &str) -> Value {
    json!({ "id": id, "severity": "medium", "title": id, "description": "d",
        "hunk_index": 0, "line_start": line, "line_content": content })
}

fn write_review(er_dir: &Path, hash: &str, findings: Vec<Value>) {
    write_sidecar_json::<ErReview>(
        er_dir,
        json!({ "version": 1, "diff_hash": hash, "created_at": "t0",
            "files": { "src/a.rs": { "risk": "medium", "findings": findings } } }),
    );
}

fn write_expert(er_dir: &Path, hash: &str) {
    write_sidecar_json_slot::<ExpertReview>(
        er_dir,
        er_store::ExpertId::new("security").unwrap(),
        json!({ "version": 1, "expert_id": "security", "diff_hash": hash,
            "files": { "src/a.rs": { "findings": [finding_row("1", OLD_LINE, ANCHORED)] } } }),
    );
}

fn write_professor(er_dir: &Path, hash: &str) {
    write_sidecar_json::<ProfessorReview>(
        er_dir,
        json!({ "version": 1, "diff_hash": hash,
            "files": { "src/a.rs": { "findings": [finding_row("1", OLD_LINE, ANCHORED)] } } }),
    );
}

fn write_accepted(er_dir: &Path, line: u64) {
    write_sidecar_json::<AcceptedFindings>(
        er_dir,
        json!({ "version": 1, "findings": [{
            "file": "src/a.rs", "run_finding_id": "f1", "run_id": "run-1",
            "run_diff_hash": OLD_HEAD, "accepted_at": "now",
            "finding": { "id": "arena-run-1-f1", "severity": "high", "title": "deep",
                "line_start": line, "lens": "general", "raised_by": ["general"] }
        }] }),
    );
}

fn private_row(id: &str, line: u64, content: &str) -> Value {
    json!({ "id": id, "file": "src/a.rs", "hunk_index": 0, "line_start": line,
        "line_content": content, "text": id, "relocated_at_hash": OLD_HEAD })
}

fn write_questions(er_dir: &Path, rows: Vec<Value>) {
    write_sidecar_json::<ErQuestions>(
        er_dir,
        json!({ "version": 1, "diff_hash": OLD_HEAD, "questions": rows }),
    );
}

fn write_notes(er_dir: &Path, rows: Vec<Value>) {
    write_sidecar_json::<ErNotes>(
        er_dir,
        json!({ "version": 1, "diff_hash": OLD_HEAD, "notes": rows }),
    );
}

fn comment_row(id: &str, line: u64, content: &str, source: &str) -> Value {
    let mut row = json!({ "id": id, "file": "src/a.rs", "hunk_index": 0, "line_start": line,
        "line_end": null, "line_content": content, "comment": id, "source": source,
        "author": "someone", "relocated_at_hash": OLD_HEAD });
    if source == "github" {
        row["github_id"] = json!(1);
    }
    row
}

fn write_comments(dir: &Path, rows: Vec<Value>) {
    write_sidecar_json::<ErGithubComments>(
        dir,
        json!({ "version": 1, "diff_hash": OLD_HEAD, "comments": rows }),
    );
}

fn write_every_kind(er_dir: &Path) {
    write_review(
        er_dir,
        OLD_HEAD,
        vec![finding_row("general", OLD_LINE, ANCHORED)],
    );
    write_expert(er_dir, OLD_HEAD);
    write_professor(er_dir, OLD_HEAD);
    write_accepted(er_dir, OLD_LINE);
    write_questions(er_dir, vec![private_row("q-1", OLD_LINE, ANCHORED)]);
    write_notes(er_dir, vec![private_row("n-1", OLD_LINE, ANCHORED)]);
    write_comments(
        er_dir,
        vec![
            comment_row("gh-1", OLD_LINE, ANCHORED, "github"),
            comment_row("c-1", OLD_LINE, ANCHORED, "local"),
        ],
    );
}

fn wire_of(content: &crate::TabContent) -> wire::AiAnnotations {
    crate::annotations_resource(content, &ErConfig::default()).ai
}

fn finding_lines(ai: &wire::AiAnnotations) -> Vec<(String, Option<u64>, String)> {
    let mut lines: Vec<_> = ai
        .findings
        .iter()
        .map(|f| (f.id.clone(), f.line, f.place.clone()))
        .collect();
    lines.sort();
    lines
}

fn thread_lines(ai: &wire::AiAnnotations) -> Vec<(String, u64, bool)> {
    let mut lines: Vec<_> = ai
        .threads
        .iter()
        .map(|t| (t.id.clone(), t.line, t.detached))
        .collect();
    lines.sort();
    lines
}

fn moved(id: &str) -> (String, Option<u64>, String) {
    (id.to_string(), Some(NEW_LINE), "moved".to_string())
}

fn assert_every_kind_moved(content: &crate::TabContent) {
    let ai = wire_of(content);
    let deep = ai
        .findings
        .iter()
        .find(|f| f.id == "arena-run-1-f1")
        .expect("the Deep-accepted row is shown");
    assert_eq!(deep.place, "unverified", "no line text: drawn and tagged");
    let lines: Vec<_> = finding_lines(&ai)
        .into_iter()
        .filter(|(id, _, _)| id != "arena-run-1-f1")
        .collect();
    assert_eq!(lines, [moved("general"), moved("prof-1"), moved("sec-1")]);
    let threads = thread_lines(&ai);
    let at_new = |id: &str| (id.to_string(), NEW_LINE, false);
    assert_eq!(
        threads,
        [at_new("c-1"), at_new("gh-1"), at_new("n-1"), at_new("q-1")]
    );
    assert!(ai.detached.is_empty(), "{:?}", ai.detached);
}

fn loaded_bucket(handle: &WorkspaceHandle, key: TabKey) -> anyhow::Result<PathBuf> {
    Ok(PathBuf::from(
        &content_of(&handle.view(), key)?.context.er_dir,
    ))
}

#[test]
fn refresh_diff_reattaches_every_kind() -> anyhow::Result<()> {
    with_root(|repo| {
        let handle = actor_over(git(AFTER));
        let key = TabKey::next();
        load(&handle, key, repo)?;
        write_every_kind(&loaded_bucket(&handle, key)?);

        handle.send_and_wait_with(refresh(key), WAIT)?;

        assert_every_kind_moved(&*content_of(&handle.view(), key)?);
        Ok(())
    })
}

#[test]
fn stale_sync_with_adopted_head_reattaches_every_kind() -> anyhow::Result<()> {
    with_root(|repo| {
        let handle = actor_over(git(AFTER));
        let key = TabKey::next();
        load(&handle, key, repo)?;
        let er_dir = loaded_bucket(&handle, key)?;
        write_every_kind(&er_dir);
        std::fs::remove_file(er_dir.join("review.json"))?;

        let sync = Command::RefreshDiff {
            key,
            force: true,
            adopt_head_oid: Some("a".repeat(40)),
            background: false,
        };
        handle.send_and_wait_with(sync, WAIT)?;

        let content = content_of(&handle.view(), key)?;
        let ai = wire_of(&content);
        let lines: Vec<_> = finding_lines(&ai)
            .into_iter()
            .filter(|(id, _, _)| id != "arena-run-1-f1")
            .collect();
        assert_eq!(lines, [moved("prof-1"), moved("sec-1")], "expert-only");
        let earlier: Vec<bool> = ai.findings.iter().map(|f| f.earlier_review).collect();
        assert!(earlier.iter().any(|&e| e), "{earlier:?}");
        assert!(ai.findings.iter().any(|f| f.id == "arena-run-1-f1"));
        let threads = thread_lines(&ai);
        assert!(
            threads.iter().all(|(_, line, _)| *line == NEW_LINE),
            "{threads:?}"
        );
        Ok(())
    })
}

const BEFORE: &str = "\
diff --git a/src/a.rs b/src/a.rs
--- a/src/a.rs
+++ b/src/a.rs
@@ -1,4 +1,4 @@
 fn one() {}
 fn two() {}
-let old = 0;
+let anchored = 1;
 fn tail() {}
";

fn accept_from_a_run_on_the_old_head(er_dir: &Path) -> anyhow::Result<()> {
    let run: er_core::arena::model::ArenaRun = serde_json::from_value(json!({
        "id": "run-1", "branch_ref": "feature", "base_branch": "main", "scope": "branch",
        "diff_hash": er_core::hash::compute_diff_hash(BEFORE),
        "created_at": "now", "status": "complete", "reviewers": [],
        "findings": [{
            "id": "f1", "file": "src/a.rs", "line": OLD_LINE, "hunk_index": 0,
            "title": "deep", "body": "body", "severity_by_round": { "1": "high" },
            "raised_by": [], "verdict": "kept", "confidence": 0.9,
            "rationale": "supported", "rounds": []
        }],
        "cost_estimate": { "tokens_in": 0, "tokens_out": 0, "usd": 0.0 },
        "config": {
            "reviewers": [], "rounds": 1,
            "arbiter": { "provider_id": "arbiter", "model_id": "model" },
            "auto_accept_threshold": 0.75, "scope": "branch"
        }
    }))?;
    let paths = er_store::arena_runs::ArenaPaths::for_run(er_dir, "run-1");
    er_store::arena_runs::save_run(&paths, &run)?;
    er_store::arena_runs::save_diff_patch(&paths, BEFORE)?;
    let accepted = crate::review_flow::arena::accept_findings(er_dir, "run-1", None, |_| false)?;
    assert_eq!(accepted, 1);
    Ok(())
}

#[test]
fn a_deep_accepted_row_stamped_at_acceptance_follows_the_head() -> anyhow::Result<()> {
    with_root(|repo| {
        let handle = actor_over(git(AFTER));
        let key = TabKey::next();
        load(&handle, key, repo)?;
        let er_dir = loaded_bucket(&handle, key)?;
        accept_from_a_run_on_the_old_head(&er_dir)?;

        handle.send_and_wait_with(refresh(key), WAIT)?;

        let ai = wire_of(&*content_of(&handle.view(), key)?);
        assert_eq!(finding_lines(&ai), [moved("arena-run-1-f1")]);
        assert!(ai.detached.is_empty(), "{:?}", ai.detached);
        Ok(())
    })
}

#[test]
fn a_shifted_check_places_a_lost_accepted_row_and_leaves_the_acceptance_alone() -> anyhow::Result<()>
{
    use er_core::accepted_validation::{merge_draft, AcceptedValidation};
    with_root(|repo| {
        let handle = actor_over(git(AFTER));
        let key = TabKey::next();
        load(&handle, key, repo)?;
        let er_dir = loaded_bucket(&handle, key)?;
        write_accepted(&er_dir, OLD_LINE);
        let accepted_file = er_dir.join("accepted-findings.json");
        let mut held: AcceptedFindings = er_store::sidecar_fixtures::read_sidecar(&er_dir);
        held.findings[0].finding.line_content = "edited away".into();
        write_sidecar_json::<AcceptedFindings>(&er_dir, serde_json::to_value(&held)?);
        let written = std::fs::read(&accepted_file)?;
        handle.send_and_wait_with(refresh(key), WAIT)?;
        let content = content_of(&handle.view(), key)?;
        let lost = crate::annotations_resource(&content, &ErConfig::default());
        assert_eq!(lost.ai.detached.len(), 1, "{:?}", lost.ai.detached);
        assert_eq!(lost.ai.accepted_to_validate, 1);

        let draft = serde_json::from_value(json!({ "version": 1,
            "diff_hash": er_core::hash::compute_diff_hash(AFTER),
            "outcomes": [{ "id": "arena-run-1-f1", "accepted_at": "now",
                "result": "shifted", "line_start": NEW_LINE }] }))?;
        let (merged, _) = merge_draft(Vec::new(), draft, &held, AFTER, "later");
        write_sidecar_json::<AcceptedValidation>(&er_dir, serde_json::to_value(&merged)?);
        handle.send_and_wait_with(refresh(key), WAIT)?;

        let content = content_of(&handle.view(), key)?;
        let found = crate::annotations_resource(&content, &ErConfig::default());
        assert!(found.ai.detached.is_empty(), "{:?}", found.ai.detached);
        assert_eq!(finding_lines(&found.ai)[0].1, Some(NEW_LINE));
        assert_eq!(found.ai.accepted_to_validate, 0);
        assert_eq!(std::fs::read(&accepted_file)?, written);
        Ok(())
    })
}

fn sidecar_bytes(er_dir: &Path) -> anyhow::Result<Vec<(PathBuf, Vec<u8>)>> {
    let mut files = Vec::new();
    for entry in walk(er_dir)? {
        files.push((entry.clone(), std::fs::read(&entry)?));
    }
    files.sort();
    Ok(files)
}

fn walk(dir: &Path) -> anyhow::Result<Vec<PathBuf>> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(dir)? {
        let path = entry?.path();
        if path.is_dir() {
            out.extend(walk(&path)?);
        } else if path.extension().is_some_and(|ext| ext == "json") {
            out.push(path);
        }
    }
    Ok(out)
}

#[test]
fn reload_ai_reattaches_a_review_written_against_the_old_head() -> anyhow::Result<()> {
    with_root(|repo| {
        let handle = actor_over(git(AFTER));
        let key = TabKey::next();
        load(&handle, key, repo)?;
        write_every_kind(&loaded_bucket(&handle, key)?);

        handle.send_and_wait_with(Command::ReloadSidecars { key }, WAIT)?;

        assert_every_kind_moved(&*content_of(&handle.view(), key)?);
        Ok(())
    })
}

#[test]
fn reload_ai_writes_no_sidecar() -> anyhow::Result<()> {
    with_root(|repo| {
        let handle = actor_over(git(AFTER));
        let key = TabKey::next();
        load(&handle, key, repo)?;
        let er_dir = loaded_bucket(&handle, key)?;
        write_every_kind(&er_dir);
        let written = sidecar_bytes(&er_dir)?;

        handle.send_and_wait_with(Command::ReloadSidecars { key }, WAIT)?;

        assert_eq!(sidecar_bytes(&er_dir)?, written);
        Ok(())
    })
}

#[test]
fn the_full_load_writes_back_comment_anchors_and_never_a_finding() -> anyhow::Result<()> {
    with_root(|repo| {
        let handle = actor_over(git(AFTER));
        let key = TabKey::next();
        load(&handle, key, repo)?;
        let er_dir = loaded_bucket(&handle, key)?;
        write_every_kind(&er_dir);
        let review = std::fs::read(er_dir.join("review.json"))?;

        handle.send_and_wait_with(refresh(key), WAIT)?;

        assert_eq!(std::fs::read(er_dir.join("review.json"))?, review);
        let questions: ErQuestions = er_store::sidecar_fixtures::read_sidecar(&er_dir);
        let q = &questions.questions[0];
        assert_eq!(q.line_start, Some(8));
        assert_eq!(q.anchor_status, "relocated");
        let comments: ErGithubComments = er_store::sidecar_fixtures::read_sidecar(&er_dir);
        assert!(comments.comments.iter().all(|c| c.line_start == Some(8)));
        Ok(())
    })
}

const LAZY_FILES: usize = 501;

fn lazy_raw() -> String {
    let mut raw = AFTER.to_string();
    let filler = "x".repeat(420);
    for i in 0..LAZY_FILES {
        raw.push_str(&format!(
            "diff --git a/pad/{i}.rs b/pad/{i}.rs\n--- a/pad/{i}.rs\n+++ b/pad/{i}.rs\n@@ -1 +1 @@\n-{filler}\n+{filler}{i}\n"
        ));
    }
    raw
}

#[test]
fn parse_files_reattaches_the_parsed_file() -> anyhow::Result<()> {
    with_root(|repo| {
        let raw = lazy_raw();
        let handle = actor_over(git(&raw));
        let key = TabKey::next();
        load(&handle, key, repo)?;
        let er_dir = loaded_bucket(&handle, key)?;
        write_every_kind(&er_dir);
        let mut fixed = finding_row("general", OLD_LINE, ANCHORED);
        fixed["existing_code"] = json!(ANCHORED);
        fixed["improved_code"] = json!("let anchored = 2;");
        write_review(&er_dir, OLD_HEAD, vec![fixed]);
        handle.send_and_wait_with(refresh(key), WAIT)?;
        let content = content_of(&handle.view(), key)?;
        assert!(content.diff.meta.lazy);
        assert_eq!(general_fix(&content), Some(FixAnchor::Unchecked));
        let unparsed = wire_of(&content);
        let general = unparsed.findings.iter().find(|f| f.id == "general");
        assert_eq!(
            general.map(|f| (f.line, f.place.as_str())),
            Some((Some(OLD_LINE), "original")),
            "an unparsed stub leaves the place untouched"
        );

        let parse = Command::ParseFiles {
            key,
            paths: vec!["src/a.rs".to_string()],
            expand: false,
        };
        handle.send_and_wait_with(parse, WAIT)?;

        let parsed = content_of(&handle.view(), key)?;
        assert_eq!(
            parsed.ai.revision, parsed.diff.revision,
            "one revision moves"
        );
        assert_every_kind_moved(&parsed);
        assert_eq!(general_fix(&parsed), Some(FixAnchor::Matches));
        Ok(())
    })
}

#[test]
fn parsing_a_file_nothing_annotates_leaves_the_ai_revision() -> anyhow::Result<()> {
    with_root(|repo| {
        let handle = actor_over(git(&lazy_raw()));
        let key = TabKey::next();
        load(&handle, key, repo)?;
        write_every_kind(&loaded_bucket(&handle, key)?);
        handle.send_and_wait_with(refresh(key), WAIT)?;
        let before = content_of(&handle.view(), key)?;

        let parse = Command::ParseFiles {
            key,
            paths: vec!["pad/0.rs".to_string()],
            expand: false,
        };
        handle.send_and_wait_with(parse, WAIT)?;

        let parsed = content_of(&handle.view(), key)?;
        assert!(parsed.diff.revision > before.diff.revision);
        assert_eq!(parsed.ai.revision, before.ai.revision);
        Ok(())
    })
}

fn general_fix(content: &crate::TabContent) -> Option<FixAnchor> {
    let review = content.ai.state.review.as_ref()?;
    review.files["src/a.rs"]
        .findings
        .iter()
        .find(|finding| finding.id == "general")
        .map(|finding| finding.fix_anchor)
}

fn branch_tab(repo: &str, pr_number: Option<u64>) -> TabDescriptor {
    let mut tab = working_tab(repo);
    tab.kind = TabKind::LocalBranch;
    tab.branch = Some("feature".to_string());
    tab.pr_number = pr_number;
    tab
}

fn branch_git(raw: &str) -> Arc<FakeGit> {
    Arc::new(
        FakeGit::default()
            .with_is_merge_in_progress(false)
            .with_current_branch(Ok("feature".to_string()))
            .with_diff_shortstat((0, 0, 0))
            .with_diff_raw(Ok(raw.to_string()))
            .with_diff_checkout_against_base(Ok(raw.to_string()))
            .with_diff_against_branch(Ok(raw.to_string()))
            .with_remote_url(Ok("git@github.com:acme/widgets.git".to_string()))
            .with_fetch(Ok(())),
    )
}

#[test]
fn branch_view_reattaches_without_writing_sidecars() -> anyhow::Result<()> {
    with_root(|repo| {
        let handle = actor_over(branch_git(AFTER));
        let key = TabKey::next();
        let tab = branch_tab(repo, None);
        handle.send_and_wait_with(
            Command::LoadTab {
                key,
                tab,
                mode: None,
            },
            WAIT,
        )?;
        let er_dir = loaded_bucket(&handle, key)?;
        write_every_kind(&er_dir);
        let written = sidecar_bytes(&er_dir)?;

        handle.send_and_wait_with(refresh(key), WAIT)?;

        assert_every_kind_moved(&*content_of(&handle.view(), key)?);
        assert_eq!(sidecar_bytes(&er_dir)?, written);
        Ok(())
    })
}

fn pr_bucket() -> PathBuf {
    let slug = er_core::slug::repo_storage_slug("acme", "widgets");
    er_store::layout::pr_bucket_dir(&slug, 9)
}

fn pr_actor() -> WorkspaceHandle {
    let github = FakeGitHub::default()
        .with_pr_base_branch_and_commits(Ok(("main".to_string(), Vec::new())))
        .with_fetch_pr_base_ref(Ok("origin/main".to_string()))
        .with_pr_diff(Ok(AFTER.to_string()));
    spawn(WorkspaceDeps::new(Ports {
        git: branch_git(AFTER),
        github: Arc::new(github),
    }))
}

fn write_pr_comments() -> anyhow::Result<PathBuf> {
    let bucket = pr_bucket();
    std::fs::create_dir_all(&bucket)?;
    write_comments(
        &bucket,
        vec![
            comment_row("gh-1", OLD_LINE, ANCHORED, "github"),
            comment_row("gh-2", OLD_LINE, "not in this diff", "github"),
        ],
    );
    Ok(bucket)
}

fn comment_threads(content: &crate::TabContent) -> Vec<(String, u64, bool, bool)> {
    let ai = wire_of(content);
    let mut threads: Vec<_> = ai
        .threads
        .iter()
        .filter(|t| t.kind == "comment")
        .map(|t| (t.id.clone(), t.line, t.detached, t.unverified))
        .collect();
    threads.sort();
    threads
}

fn assert_drawn_not_detached(content: &crate::TabContent, view: &str) {
    assert_eq!(
        comment_threads(content),
        [
            ("gh-1".to_string(), NEW_LINE, false, false),
            ("gh-2".to_string(), OLD_LINE, false, true),
        ],
        "{view}"
    );
    assert_no_detached_comment(content, view);
}

fn assert_no_detached_comment(content: &crate::TabContent, view: &str) {
    let ai = wire_of(content);
    assert!(
        ai.detached.iter().all(|item| item.kind != "comment"),
        "{view}: {:?}",
        ai.detached
    );
}

#[test]
fn unstaged_view_does_not_rewrite_pr_comment_anchors() -> anyhow::Result<()> {
    with_root(|repo| {
        let bucket = write_pr_comments()?;
        let written = sidecar_bytes(&bucket)?;
        let handle = pr_actor();
        let key = TabKey::next();
        load(&handle, key, repo)?;
        let to_unstaged = Command::SetDiffMode {
            key,
            mode: DiffMode::Unstaged,
            pr_number: Some(9),
        };
        handle.send_and_wait_with(to_unstaged, WAIT)?;
        let content = content_of(&handle.view(), key)?;
        assert_eq!(Path::new(&content.context.comments_dir), bucket.as_path());
        assert_ne!(content.context.er_dir, content.context.comments_dir);

        handle.send_and_wait_with(refresh(key), WAIT)?;

        assert_no_detached_comment(&*content_of(&handle.view(), key)?, "unstaged");
        assert_eq!(sidecar_bytes(&bucket)?, written);
        Ok(())
    })
}

#[test]
fn unstaged_view_does_not_list_an_attached_pr_comment_as_detached() -> anyhow::Result<()> {
    with_root(|repo| {
        write_pr_comments()?;
        let handle = pr_actor();
        let key = TabKey::next();
        load(&handle, key, repo)?;
        let to_unstaged = Command::SetDiffMode {
            key,
            mode: DiffMode::Unstaged,
            pr_number: Some(9),
        };
        handle.send_and_wait_with(to_unstaged, WAIT)?;
        handle.send_and_wait_with(Command::ReloadSidecars { key }, WAIT)?;

        assert_no_detached_comment(&*content_of(&handle.view(), key)?, "unstaged re-read");
        Ok(())
    })
}

#[test]
fn branch_view_of_a_local_pr_tab_does_not_rewrite_pr_comment_anchors() -> anyhow::Result<()> {
    with_root(|repo| {
        let bucket = write_pr_comments()?;
        let written = sidecar_bytes(&bucket)?;
        let handle = pr_actor();
        let key = TabKey::next();
        let mut tab = branch_tab(repo, Some(9));
        tab.kind = TabKind::LocalPr;
        tab.branch = None;
        let mode = Some(DiffMode::Branch);
        handle.send_and_wait_with(Command::LoadTab { key, tab, mode }, WAIT)?;
        let content = content_of(&handle.view(), key)?;
        assert_eq!(Path::new(&content.context.comments_dir), bucket.as_path());
        assert_ne!(content.context.er_dir, content.context.comments_dir);

        handle.send_and_wait_with(refresh(key), WAIT)?;

        assert_drawn_not_detached(&*content_of(&handle.view(), key)?, "branch view");
        assert_eq!(sidecar_bytes(&bucket)?, written);
        Ok(())
    })
}

#[test]
fn pr_view_of_a_local_pr_tab_writes_back_pr_comment_anchors() -> anyhow::Result<()> {
    with_root(|repo| {
        let bucket = write_pr_comments()?;
        let handle = pr_actor();
        let key = TabKey::next();
        let mut tab = branch_tab(repo, Some(9));
        tab.kind = TabKind::LocalPr;
        tab.branch = None;
        let mode = Some(DiffMode::PrDiff);
        handle.send_and_wait_with(Command::LoadTab { key, tab, mode }, WAIT)?;
        let content = content_of(&handle.view(), key)?;
        assert_eq!(content.tab.mode, DiffMode::PrDiff);
        assert_eq!(Path::new(&content.context.comments_dir), bucket.as_path());

        handle.send_and_wait_with(refresh(key), WAIT)?;

        let comments: ErGithubComments = er_store::sidecar_fixtures::read_sidecar(&bucket);
        let gh = comments.comments.iter().find(|c| c.id == "gh-1");
        assert_eq!(
            gh.map(|c| (c.line_start, c.anchor_status.as_str())),
            Some((Some(8), "relocated"))
        );
        Ok(())
    })
}

#[test]
fn a_thread_write_keeps_reattached_positions() -> anyhow::Result<()> {
    with_root(|repo| {
        let handle = actor_over(branch_git(AFTER));
        let key = TabKey::next();
        let tab = branch_tab(repo, None);
        handle.send_and_wait_with(
            Command::LoadTab {
                key,
                tab,
                mode: None,
            },
            WAIT,
        )?;
        let er_dir = loaded_bucket(&handle, key)?;
        write_questions(
            &er_dir,
            vec![
                private_row("q-1", OLD_LINE, ANCHORED),
                private_row("q-2", OLD_LINE, ANCHORED),
            ],
        );
        handle.send_and_wait_with(refresh(key), WAIT)?;
        let context = content_of(&handle.view(), key)?.context.clone();

        let resolve = Command::ResolveThread {
            context,
            id: "q-2".to_string(),
        };
        handle.send_and_wait_with(resolve, WAIT)?;

        let content = content_of(&handle.view(), key)?;
        let ai = wire_of(&content);
        let q1 = ai.threads.iter().find(|t| t.id == "q-1");
        assert_eq!(
            q1.map(|t| t.line),
            Some(NEW_LINE),
            "the write dropped the plan"
        );
        let stored: ErQuestions = er_store::sidecar_fixtures::read_sidecar(&er_dir);
        assert_eq!(
            stored.questions[0].line_start,
            Some(3),
            "a branch view wrote"
        );
        Ok(())
    })
}

#[test]
fn wire_finding_line_is_the_reattached_line_and_original_line_is_kept() -> anyhow::Result<()> {
    with_root(|repo| {
        let handle = actor_over(git(AFTER));
        let key = TabKey::next();
        load(&handle, key, repo)?;
        let er_dir = loaded_bucket(&handle, key)?;
        write_review(
            &er_dir,
            OLD_HEAD,
            vec![finding_row("general", OLD_LINE, ANCHORED)],
        );

        handle.send_and_wait_with(refresh(key), WAIT)?;

        let content = content_of(&handle.view(), key)?;
        let ai = wire_of(&content);
        let f = &ai.findings[0];
        assert_eq!(
            (f.line, f.hunk_index, f.original_line, f.place.as_str()),
            (Some(NEW_LINE), Some(0), Some(OLD_LINE), "moved")
        );
        let stored = &content.ai.state.review.as_ref().unwrap().files["src/a.rs"].findings[0];
        assert_eq!(stored.line_start, Some(3), "the stored key stays");
        Ok(())
    })
}

fn write_detached(er_dir: &Path) {
    write_review(
        er_dir,
        OLD_HEAD,
        vec![finding_row("gone", OLD_LINE, "edited away")],
    );
    write_questions(er_dir, vec![private_row("q-gone", OLD_LINE, "edited away")]);
    write_notes(er_dir, vec![private_row("n-gone", OLD_LINE, "edited away")]);
    write_comments(
        er_dir,
        vec![comment_row("gh-gone", OLD_LINE, "edited away", "github")],
    );
}

#[test]
fn detached_items_reach_the_wire_and_survive_hide_filters() -> anyhow::Result<()> {
    with_root(|repo| {
        let handle = actor_over(git(AFTER));
        let key = TabKey::next();
        load(&handle, key, repo)?;
        write_detached(&loaded_bucket(&handle, key)?);

        handle.send_and_wait_with(refresh(key), WAIT)?;

        let ai = wire_of(&*content_of(&handle.view(), key)?);
        let listed: Vec<(&str, &str, Option<u64>, &str)> = ai
            .detached
            .iter()
            .map(|item| {
                (
                    item.kind.as_str(),
                    item.id.as_str(),
                    item.original_line,
                    item.reason.as_str(),
                )
            })
            .collect();
        assert_eq!(
            listed,
            [
                ("finding", "gone", Some(OLD_LINE), "line_gone"),
                ("question", "q-gone", Some(OLD_LINE), "line_gone"),
                ("note", "n-gone", Some(OLD_LINE), "line_gone"),
                ("comment", "gh-gone", Some(OLD_LINE), "line_gone"),
            ]
        );
        let gone = ai.threads.iter().find(|t| t.id == "gh-gone");
        assert_eq!(gone.map(|t| (t.stale, t.detached)), Some((true, true)));
        let finding = ai.findings.iter().find(|f| f.id == "gone");
        assert_eq!(
            finding.map(|f| (f.line, f.place.as_str())),
            Some((None, "detached"))
        );
        Ok(())
    })
}

#[test]
fn closing_a_detached_question_resolves_it() -> anyhow::Result<()> {
    with_root(|repo| {
        let handle = actor_over(git(AFTER));
        let key = TabKey::next();
        load(&handle, key, repo)?;
        let er_dir = loaded_bucket(&handle, key)?;
        write_detached(&er_dir);
        handle.send_and_wait_with(refresh(key), WAIT)?;
        let context = content_of(&handle.view(), key)?.context.clone();

        let close = Command::ResolveThread {
            context,
            id: "q-gone".to_string(),
        };
        handle.send_and_wait_with(close, WAIT)?;

        let ai = wire_of(&*content_of(&handle.view(), key)?);
        assert!(ai.detached.iter().all(|item| item.id != "q-gone"));
        let stored: ErQuestions = er_store::sidecar_fixtures::read_sidecar(&er_dir);
        assert!(stored.questions[0].resolved);
        Ok(())
    })
}

#[test]
fn removing_a_detached_note_deletes_it() -> anyhow::Result<()> {
    with_root(|repo| {
        let handle = actor_over(git(AFTER));
        let key = TabKey::next();
        load(&handle, key, repo)?;
        let er_dir = loaded_bucket(&handle, key)?;
        write_detached(&er_dir);
        handle.send_and_wait_with(refresh(key), WAIT)?;
        let context = content_of(&handle.view(), key)?.context.clone();

        let remove = Command::DeleteThread {
            context,
            id: "n-gone".to_string(),
        };
        handle.send_and_wait_with(remove, WAIT)?;

        let ai = wire_of(&*content_of(&handle.view(), key)?);
        assert!(ai.detached.iter().all(|item| item.id != "n-gone"));
        let stored: ErNotes = er_store::sidecar_fixtures::read_sidecar(&er_dir);
        assert!(stored.notes.is_empty());
        Ok(())
    })
}

#[test]
fn earlier_review_findings_reach_the_wire_marked_and_reattached() -> anyhow::Result<()> {
    with_root(|repo| {
        let handle = actor_over(git(AFTER));
        let key = TabKey::next();
        load(&handle, key, repo)?;
        let er_dir = loaded_bucket(&handle, key)?;
        let current = content_of(&handle.view(), key)?
            .context
            .branch_diff_hash
            .clone();
        write_review(&er_dir, &current, Vec::new());
        write_expert(&er_dir, OLD_HEAD);
        write_professor(&er_dir, &current);

        handle.send_and_wait_with(refresh(key), WAIT)?;

        let ai = wire_of(&*content_of(&handle.view(), key)?);
        let mut marked: Vec<(&str, Option<u64>, bool)> = ai
            .findings
            .iter()
            .map(|f| (f.id.as_str(), f.line, f.earlier_review))
            .collect();
        marked.sort_unstable();
        assert_eq!(
            marked,
            [
                ("prof-1", Some(NEW_LINE), false),
                ("sec-1", Some(NEW_LINE), true)
            ]
        );
        Ok(())
    })
}

#[test]
fn github_outdated_comment_that_reattaches_is_not_stale_on_the_wire() -> anyhow::Result<()> {
    with_root(|repo| {
        let handle = actor_over(git(AFTER));
        let key = TabKey::next();
        load(&handle, key, repo)?;
        let er_dir = loaded_bucket(&handle, key)?;
        let mut row = comment_row("gh-1", OLD_LINE, ANCHORED, "github");
        row["outdated"] = json!(true);
        row["stale"] = json!(true);
        write_comments(&er_dir, vec![row]);

        handle.send_and_wait_with(refresh(key), WAIT)?;

        let ai = wire_of(&*content_of(&handle.view(), key)?);
        let thread = &ai.threads[0];
        assert_eq!(
            (thread.line, thread.stale, thread.detached),
            (NEW_LINE, false, false)
        );
        assert!(ai.detached.is_empty());
        Ok(())
    })
}

#[test]
fn github_outdated_comment_er_cannot_place_is_stale_and_listed_as_detached() -> anyhow::Result<()> {
    with_root(|repo| {
        let handle = actor_over(git(AFTER));
        let key = TabKey::next();
        load(&handle, key, repo)?;
        let er_dir = loaded_bucket(&handle, key)?;
        let mut row = comment_row("gh-1", OLD_LINE, "edited away", "github");
        row["outdated"] = json!(true);
        write_comments(&er_dir, vec![row]);

        handle.send_and_wait_with(refresh(key), WAIT)?;

        let ai = wire_of(&*content_of(&handle.view(), key)?);
        let thread = &ai.threads[0];
        assert!(thread.stale && thread.detached);
        assert_eq!(ai.detached.len(), 1);
        assert_eq!(ai.detached[0].id, "gh-1");
        Ok(())
    })
}

#[test]
fn dismissing_a_detached_finding_records_its_disposition_by_stored_key() -> anyhow::Result<()> {
    with_root(|repo| {
        let handle = actor_over(git(AFTER));
        let key = TabKey::next();
        load(&handle, key, repo)?;
        let er_dir = loaded_bucket(&handle, key)?;
        write_detached(&er_dir);
        handle.send_and_wait_with(refresh(key), WAIT)?;
        let context = content_of(&handle.view(), key)?.context.clone();

        let dismiss = Command::DismissFinding {
            context,
            finding_id: "gone".to_string(),
            disposition: er_core::dispositions::DispositionKind::Wrong,
            reason: None,
            remember: false,
        };
        handle.send_and_wait_with(dismiss, WAIT)?;

        let held = er_store::layout::read_found::<er_core::dispositions::FindingDispositions>(
            er_dir.to_str().unwrap_or_default(),
            (),
        )
        .map(|held| held.dispositions)
        .unwrap_or_default();
        assert_eq!(held.len(), 1);
        assert_eq!(held[0].line_start, Some(3), "keyed by the stored line");
        assert_eq!(
            held[0].key,
            er_core::identity::finding_key("src/a.rs", Some(3), None, "gone")
        );
        let ai = wire_of(&*content_of(&handle.view(), key)?);
        assert!(ai.detached.iter().all(|item| item.id != "gone"));
        Ok(())
    })
}

fn promoting_actor(raw: &str) -> (WorkspaceHandle, Arc<FakeGitHub>) {
    let github = Arc::new(
        FakeGitHub::default()
            .with_pr_base_branch_and_commits(Ok(("main".to_string(), Vec::new())))
            .with_fetch_pr_base_ref(Ok("origin/main".to_string()))
            .with_pr_diff(Ok(raw.to_string()))
            .with_viewer_login(Ok("you".to_string()))
            .with_get_repo_info(Ok(("acme".to_string(), "widgets".to_string())))
            .with_pr_diff_remote(Ok(raw.to_string()))
            .with_pr_head_oid(Ok("abc123".to_string()))
            .with_post_line_comment(Ok(er_github::CreatedComment {
                id: 77,
                created_at: "2026-01-01T00:00:00Z".to_string(),
                author: "you".to_string(),
            })),
    );
    let handle = spawn(WorkspaceDeps::new(Ports {
        git: branch_git(raw),
        github: github.clone(),
    }));
    (handle, github)
}

#[test]
fn promote_posts_at_the_reattached_line_and_refuses_a_detached_finding() -> anyhow::Result<()> {
    with_root(|repo| {
        let (handle, github) = promoting_actor(AFTER);
        let key = TabKey::next();
        load(&handle, key, repo)?;
        let to_pr = Command::SetDiffMode {
            key,
            mode: DiffMode::PrDiff,
            pr_number: Some(9),
        };
        handle.send_and_wait_with(to_pr, WAIT)?;
        let content = content_of(&handle.view(), key)?;
        let er_dir = PathBuf::from(&content.context.er_dir);
        write_review(
            &er_dir,
            OLD_HEAD,
            vec![
                finding_row("moved", OLD_LINE, ANCHORED),
                finding_row("gone", OLD_LINE, "edited away"),
            ],
        );
        let promote = |id: &str| Command::PromoteFindingToComment {
            context: content.context.clone(),
            finding_id: id.to_string(),
            body: None,
        };

        let refused = handle.send_and_wait_with(promote("gone"), WAIT);
        assert!(refused.is_err(), "{refused:?}");
        handle.send_and_wait_with(promote("moved"), WAIT)?;

        let posts: Vec<String> = github
            .calls()
            .into_iter()
            .filter(|call| call.starts_with("post_line_comment("))
            .collect();
        assert_eq!(posts.len(), 1, "{posts:?}");
        assert!(posts[0].contains("line_start: 8,"), "{posts:?}");
        Ok(())
    })
}

fn questions_state(ids: &[&str]) -> AiState {
    let rows: Vec<Value> = ids
        .iter()
        .map(|id| private_row(id, OLD_LINE, ANCHORED))
        .collect();
    let mut state = AiState::default();
    state.questions = Some(
        serde_json::from_value(json!({ "version": 1, "diff_hash": OLD_HEAD, "questions": rows }))
            .unwrap_or_else(|e| panic!("{e}")),
    );
    state
}

fn parsed_after() -> Vec<(usize, er_core::diff::DiffFile)> {
    er_core::diff::parse::parse_diff(AFTER)
        .into_iter()
        .take(1)
        .map(|file| (0, file))
        .collect()
}

fn lazy_state(ai: AiState) -> anyhow::Result<(WorkspaceState, TabKey)> {
    let mut loaded = loaded_tab("/repo");
    let mut stub = er_core::diff::parse::parse_diff(AFTER)
        .into_iter()
        .next()
        .ok_or_else(|| anyhow::anyhow!("no file"))?;
    stub.hunks.clear();
    loaded.diff.set_files(vec![stub]);
    loaded.diff.meta_mut().lazy = true;
    loaded.diff.meta_mut().raw = AFTER.to_string();
    loaded.context.diff_hash = "new".to_string();
    loaded.ai = ai;
    let mut state = WorkspaceState::new();
    let key = TabKey::next();
    state
        .apply_patch(ContentPatch::Loaded {
            key,
            since: None,
            loaded,
        })
        .map_err(|refused| anyhow::anyhow!("{refused}"))?;
    Ok((state, key))
}

fn reload_patch(key: TabKey, content: &crate::TabContent, ids: &[&str]) -> ContentPatch {
    ContentPatch::Ai {
        key,
        since: content.ai.revision,
        ai: Box::new(crate::content::ReloadedAi {
            state: questions_state(ids),
            reattachment: Default::default(),
            stamp: Default::default(),
            extras: Default::default(),
            diff_revision: content.diff.revision,
        }),
    }
}

fn parse_patch(key: TabKey, content: &crate::TabContent) -> ContentPatch {
    let files = parsed_after();
    let ports = Ports {
        git: branch_git(AFTER),
        github: Arc::new(FakeGitHub::default()),
    };
    ContentPatch::Parsed {
        key,
        since: content.diff.revision,
        ai: content.parsed_ai(&files, &ports),
        files,
        expanded: Vec::new(),
    }
}

fn question_lines(state: &WorkspaceState, key: TabKey) -> Vec<(String, u64, bool)> {
    thread_lines(&wire_of(&state.view().tabs[&key]))
}

fn apply(state: &mut WorkspaceState, patch: ContentPatch) -> anyhow::Result<()> {
    state
        .apply_patch(patch)
        .map(|_| ())
        .map_err(|refused| anyhow::anyhow!("{refused}"))
}

fn at_new(ids: &[&str]) -> Vec<(String, u64, bool)> {
    ids.iter()
        .map(|id| (id.to_string(), NEW_LINE, false))
        .collect()
}

#[test]
fn a_parse_over_a_newer_reload_keeps_its_rows_and_places_the_parsed_file() -> anyhow::Result<()> {
    let (mut state, key) = lazy_state(questions_state(&["q-1"]))?;
    let snapshot = state.view().tabs[&key].clone();
    let parse = parse_patch(key, &snapshot);
    apply(&mut state, reload_patch(key, &snapshot, &["q-1", "q-2"]))?;

    apply(&mut state, parse)?;

    assert_eq!(question_lines(&state, key), at_new(&["q-1", "q-2"]));
    Ok(())
}

#[test]
fn a_parse_dispatched_before_any_annotation_places_rows_a_reload_brought() -> anyhow::Result<()> {
    let (mut state, key) = lazy_state(AiState::default())?;
    let snapshot = state.view().tabs[&key].clone();
    let parse = parse_patch(key, &snapshot);
    apply(&mut state, reload_patch(key, &snapshot, &["q-1"]))?;

    apply(&mut state, parse)?;

    assert_eq!(question_lines(&state, key), at_new(&["q-1"]));
    Ok(())
}

#[test]
fn a_reload_read_before_a_parse_is_placed_against_the_parsed_file() -> anyhow::Result<()> {
    let (mut state, key) = lazy_state(AiState::default())?;
    let snapshot = state.view().tabs[&key].clone();
    let reload = reload_patch(key, &snapshot, &["q-1"]);
    apply(&mut state, parse_patch(key, &snapshot))?;

    apply(&mut state, reload)?;

    assert_eq!(question_lines(&state, key), at_new(&["q-1"]));
    Ok(())
}

#[test]
fn a_kept_tour_switch_places_a_finding_on_a_file_parsed_while_it_loaded() -> anyhow::Result<()> {
    let mut ai = AiState::default();
    ai.review = Some(serde_json::from_value(json!({
        "version": 1, "diff_hash": OLD_HEAD, "created_at": "t0",
        "files": { "src/a.rs": { "risk": "medium",
            "findings": [finding_row("f", OLD_LINE, ANCHORED)] } } }))?);
    let (mut state, key) = lazy_state(ai)?;
    let snapshot = state.view().tabs[&key].clone();
    apply(&mut state, parse_patch(key, &snapshot))?;
    assert_eq!(
        finding_lines(&wire_of(&state.view().tabs[&key])),
        vec![moved("f")]
    );

    let over_stubs = snapshot.reattached_at(&std::collections::BTreeSet::new(), None);
    let mut loaded = loaded_tab("/repo");
    loaded.tab.mode = DiffMode::Tour;
    loaded.diff = LoadedDiff::Kept(Arc::clone(&snapshot.diff));
    loaded.context.diff_hash = "new".to_string();
    loaded.ai = over_stubs.state;
    loaded.reattachment = over_stubs.reattachment;
    let switch = ContentPatch::Loaded {
        key,
        since: Some(snapshot.generation()),
        loaded,
    };
    apply(&mut state, switch)?;

    let toured = &state.view().tabs[&key];
    assert_eq!(toured.tab.mode, DiffMode::Tour);
    assert_eq!(finding_lines(&wire_of(toured)), vec![moved("f")]);
    Ok(())
}

fn renamed_questions(rows: &[(&str, &str)]) -> AiState {
    let rows: Vec<Value> = rows
        .iter()
        .map(|(id, file)| {
            let mut row = private_row(id, OLD_LINE, ANCHORED);
            row["file"] = json!(file);
            row
        })
        .collect();
    let mut state = AiState::default();
    state.questions = Some(
        serde_json::from_value(json!({ "version": 1, "diff_hash": OLD_HEAD, "questions": rows }))
            .unwrap_or_else(|e| panic!("{e}")),
    );
    state
}

fn renamed_lazy_state(ai: AiState) -> anyhow::Result<(WorkspaceState, TabKey)> {
    let mut loaded = loaded_tab("/repo");
    let mut stub = er_core::diff::parse::parse_diff(RENAMED)
        .into_iter()
        .next()
        .ok_or_else(|| anyhow::anyhow!("no file"))?;
    stub.hunks.clear();
    loaded.diff.set_files(vec![stub]);
    loaded.diff.meta_mut().lazy = true;
    loaded.diff.meta_mut().raw = RENAMED.to_string();
    loaded.context.diff_hash = "new".to_string();
    loaded.ai = ai;
    let mut state = WorkspaceState::new();
    let key = TabKey::next();
    state
        .apply_patch(ContentPatch::Loaded {
            key,
            since: None,
            loaded,
        })
        .map_err(|refused| anyhow::anyhow!("{refused}"))?;
    Ok((state, key))
}

fn renamed_parse_patch(key: TabKey, content: &crate::TabContent) -> ContentPatch {
    let files: Vec<(usize, er_core::diff::DiffFile)> = er_core::diff::parse::parse_diff(RENAMED)
        .into_iter()
        .take(1)
        .map(|file| (0, file))
        .collect();
    let ports = Ports {
        git: branch_git(RENAMED),
        github: Arc::new(FakeGitHub::default()),
    };
    ContentPatch::Parsed {
        key,
        since: content.diff.revision,
        ai: content.parsed_ai(&files, &ports),
        files,
        expanded: Vec::new(),
    }
}

fn kept_switch_over_a_renamed_parse(
    rows: &[(&str, &str)],
) -> anyhow::Result<Vec<(String, u64, bool)>> {
    let (mut state, key) = renamed_lazy_state(renamed_questions(rows))?;
    let snapshot = state.view().tabs[&key].clone();
    apply(&mut state, renamed_parse_patch(key, &snapshot))?;

    let over_stubs = snapshot.reattached_at(&std::collections::BTreeSet::new(), None);
    let mut loaded = loaded_tab("/repo");
    loaded.tab.mode = DiffMode::Tour;
    loaded.diff = LoadedDiff::Kept(Arc::clone(&snapshot.diff));
    loaded.context.diff_hash = "new".to_string();
    loaded.ai = over_stubs.state;
    loaded.reattachment = over_stubs.reattachment;
    let switch = ContentPatch::Loaded {
        key,
        since: Some(snapshot.generation()),
        loaded,
    };
    apply(&mut state, switch)?;
    Ok(question_lines(&state, key))
}

#[test]
fn a_kept_tour_switch_places_a_question_filed_under_a_renamed_files_old_path() -> anyhow::Result<()>
{
    let lines = kept_switch_over_a_renamed_parse(&[("q-old", "src/old.rs")])?;
    assert_eq!(lines, at_new(&["q-old"]));
    Ok(())
}

#[test]
fn a_kept_tour_switch_places_a_question_filed_under_a_renamed_files_new_path() -> anyhow::Result<()>
{
    let lines = kept_switch_over_a_renamed_parse(&[("q-new", "src/a.rs")])?;
    assert_eq!(lines, at_new(&["q-new"]));
    Ok(())
}

const RENAMED: &str = "\
diff --git a/src/old.rs b/src/a.rs
similarity index 90%
rename from src/old.rs
rename to src/a.rs
--- a/src/old.rs
+++ b/src/a.rs
@@ -1,4 +1,9 @@
 fn one() {}
+// 1
+// 2
+// 3
+// 4
+// 5
 fn two() {}
-let old = 0;
+let anchored = 1;
 fn tail() {}
";

fn promote_refusal(raw: &str, file: &str) -> anyhow::Result<(String, usize)> {
    let mut refusal = String::new();
    let mut posts = 0;
    with_root(|repo| {
        let (handle, github) = promoting_actor(raw);
        let key = TabKey::next();
        load(&handle, key, repo)?;
        let to_pr = Command::SetDiffMode {
            key,
            mode: DiffMode::PrDiff,
            pr_number: Some(9),
        };
        handle.send_and_wait_with(to_pr, WAIT)?;
        let content = content_of(&handle.view(), key)?;
        let er_dir = PathBuf::from(&content.context.er_dir);
        write_sidecar_json::<ErReview>(
            &er_dir,
            json!({ "version": 1, "diff_hash": OLD_HEAD, "created_at": "t0",
                "files": { file: { "risk": "medium",
                    "findings": [finding_row("f", OLD_LINE, ANCHORED)] } } }),
        );
        let promote = Command::PromoteFindingToComment {
            context: content.context.clone(),
            finding_id: "f".to_string(),
            body: None,
        };
        refusal = match handle.send_and_wait_with(promote, WAIT) {
            Ok(reply) => format!("posted: {reply:?}"),
            Err(error) => error.to_string(),
        };
        posts = github
            .calls()
            .iter()
            .filter(|call| call.starts_with("post_line_comment("))
            .count();
        Ok(())
    })?;
    Ok((refusal, posts))
}

#[test]
fn promoting_a_finding_on_a_renamed_file_is_refused() -> anyhow::Result<()> {
    let (refusal, posts) = promote_refusal(RENAMED, "src/old.rs")?;
    assert!(refusal.contains("was renamed in this diff"), "{refusal}");
    assert_eq!(posts, 0);
    Ok(())
}

#[test]
fn promoting_a_finding_on_an_unparsed_lazy_file_is_refused() -> anyhow::Result<()> {
    let (refusal, posts) = promote_refusal(&lazy_raw(), "src/a.rs")?;
    assert!(refusal.contains("is not parsed yet"), "{refusal}");
    assert_eq!(posts, 0);
    Ok(())
}
