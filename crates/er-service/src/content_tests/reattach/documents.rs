use std::collections::BTreeSet;
use std::time::SystemTime;

use er_core::preview_key::{file_preview_key, file_text_key};

use super::*;

mod changed_since;

const DOC: &str = "docs/a.md";

const DOC_DIFF: &str = "\
diff --git a/docs/a.md b/docs/a.md
index 1111111..2222222 100644
--- a/docs/a.md
+++ b/docs/a.md
@@ -1,1 +1,1 @@
-# Old title
+# Title
";

const SENTENCE: &str = "the anchored sentence";

const MOVED_TEXT: &str =
    "# Title\nadded 1\nadded 2\nadded 3\nadded 4\nadded 5\nintro\nthe anchored sentence\noutro\n";

const EDITED_TEXT: &str =
    "# Title\nadded 1\nadded 2\nadded 3\nadded 4\nadded 5\nintro\nthe edited sentence\noutro\n";

fn doc_raw() -> String {
    format!("{AFTER}{DOC_DIFF}")
}

fn document_row(id: &str, status: &str) -> Value {
    json!({ "id": id, "file": DOC, "hunk_index": null, "line_start": OLD_LINE,
        "line_content": SENTENCE, "text": id, "anchor_status": status,
        "relocated_at_hash": OLD_HEAD })
}

fn write_document_rows(er_dir: &Path, status: &str) {
    let mut reply = document_row("q-r", "");
    reply["in_reply_to"] = json!("q-d");
    write_questions(er_dir, vec![document_row("q-d", status), reply]);
}

fn write_doc(repo: &str, text: &str) -> anyhow::Result<()> {
    let path = Path::new(repo).join(DOC);
    std::fs::create_dir_all(path.parent().unwrap_or(Path::new(repo)))?;
    std::fs::write(path, text)?;
    Ok(())
}

fn set_doc_mtime(repo: &str, at: SystemTime) -> anyhow::Result<()> {
    std::fs::File::options()
        .write(true)
        .open(Path::new(repo).join(DOC))?
        .set_modified(at)?;
    Ok(())
}

fn doc_mtime(repo: &str) -> anyhow::Result<SystemTime> {
    Ok(std::fs::metadata(Path::new(repo).join(DOC))?.modified()?)
}

fn document_threads(content: &crate::TabContent) -> Vec<(String, u64, bool, bool)> {
    let ai = wire_of(content);
    let mut threads: Vec<_> = ai
        .threads
        .iter()
        .filter(|t| t.file == DOC)
        .map(|t| (t.id.clone(), t.line, t.detached, t.unverified))
        .collect();
    threads.sort();
    threads
}

fn placed_at(line: u64) -> Vec<(String, u64, bool, bool)> {
    vec![("q-d".to_string(), line, false, false)]
}

fn unverified_at(line: u64) -> Vec<(String, u64, bool, bool)> {
    vec![("q-d".to_string(), line, false, true)]
}

fn detached_reasons(content: &crate::TabContent) -> Vec<(String, String)> {
    wire_of(content)
        .detached
        .iter()
        .map(|item| (item.id.clone(), item.reason.clone()))
        .collect()
}

fn stored_document(er_dir: &Path) -> (Option<usize>, Option<usize>, String, String) {
    let questions: ErQuestions = er_store::sidecar_fixtures::read_sidecar(er_dir);
    let row = questions
        .questions
        .iter()
        .find(|q| q.id == "q-d")
        .expect("the document row is kept");
    (
        row.hunk_index,
        row.line_start,
        row.anchor_status.clone(),
        row.relocated_at_hash.clone(),
    )
}

fn loaded_with_rows(
    handle: &WorkspaceHandle,
    repo: &str,
    status: &str,
) -> anyhow::Result<(TabKey, PathBuf)> {
    let key = TabKey::next();
    load(handle, key, repo)?;
    let er_dir = loaded_bucket(handle, key)?;
    write_document_rows(&er_dir, status);
    Ok((key, er_dir))
}

#[test]
fn refresh_diff_moves_a_document_anchor_with_its_text() -> anyhow::Result<()> {
    with_root(|repo| {
        write_doc(repo, MOVED_TEXT)?;
        let handle = actor_over(git(&doc_raw()));
        let (key, er_dir) = loaded_with_rows(&handle, repo, "")?;

        handle.send_and_wait_with(refresh(key), WAIT)?;

        let content = content_of(&handle.view(), key)?;
        assert_eq!(document_threads(&content), placed_at(NEW_LINE));
        let (hunk, line, status, _) = stored_document(&er_dir);
        assert_eq!((hunk, line, status.as_str()), (None, Some(8), "relocated"));
        let questions: ErQuestions = er_store::sidecar_fixtures::read_sidecar(&er_dir);
        let reply = questions.questions.iter().find(|q| q.id == "q-r");
        assert_eq!(
            reply.map(|q| (q.hunk_index, q.line_start)),
            Some((None, Some(8)))
        );
        Ok(())
    })
}

#[test]
fn document_anchor_on_an_edited_line_is_listed_as_detached_and_stored_lost() -> anyhow::Result<()> {
    with_root(|repo| {
        write_doc(repo, EDITED_TEXT)?;
        let handle = actor_over(git(&doc_raw()));
        let (key, er_dir) = loaded_with_rows(&handle, repo, "")?;

        handle.send_and_wait_with(refresh(key), WAIT)?;

        let content = content_of(&handle.view(), key)?;
        assert_eq!(
            detached_reasons(&content),
            [("q-d".to_string(), "line_gone".to_string())]
        );
        let (hunk, line, status, _) = stored_document(&er_dir);
        assert_eq!((hunk, line, status.as_str()), (None, Some(3), "lost"));
        Ok(())
    })
}

#[test]
fn document_anchor_whose_file_left_the_diff_is_detached() -> anyhow::Result<()> {
    with_root(|repo| {
        write_doc(repo, EDITED_TEXT)?;
        let handle = actor_over(git(AFTER));
        let (key, er_dir) = loaded_with_rows(&handle, repo, "relocated")?;
        let questions = std::fs::read(er_dir.join("questions.json"))?;

        handle.send_and_wait_with(refresh(key), WAIT)?;

        let content = content_of(&handle.view(), key)?;
        assert_eq!(
            detached_reasons(&content),
            [("q-d".to_string(), "file_left_diff".to_string())]
        );
        let (hunk, line, status, hash) = stored_document(&er_dir);
        assert_eq!(
            (hunk, line, status.as_str(), hash.as_str()),
            (None, usize::try_from(OLD_LINE).ok(), "relocated", OLD_HEAD)
        );
        assert_eq!(std::fs::read(er_dir.join("questions.json"))?, questions);
        Ok(())
    })
}

#[test]
fn reload_ai_reads_no_file_for_a_document_anchor_whose_preview_key_did_not_move(
) -> anyhow::Result<()> {
    with_root(|repo| {
        write_doc(repo, MOVED_TEXT)?;
        let handle = actor_over(git(&doc_raw()));
        let (key, er_dir) = loaded_with_rows(&handle, repo, "")?;
        handle.send_and_wait_with(refresh(key), WAIT)?;
        let at = doc_mtime(repo)?;
        write_doc(repo, EDITED_TEXT)?;
        set_doc_mtime(repo, at)?;
        write_notes(&er_dir, vec![private_row("n-1", OLD_LINE, ANCHORED)]);

        handle.send_and_wait_with(Command::ReloadSidecars { key }, WAIT)?;

        let content = content_of(&handle.view(), key)?;
        assert!(content.ai.state.notes.is_some(), "the sidecars were read");
        assert_eq!(document_threads(&content), placed_at(NEW_LINE));
        Ok(())
    })
}

#[test]
fn a_failed_document_read_is_not_retried_until_the_key_moves() -> anyhow::Result<()> {
    with_root(|repo| {
        let handle = actor_over(git(&doc_raw()));
        let (key, er_dir) = loaded_with_rows(&handle, repo, "")?;
        handle.send_and_wait_with(refresh(key), WAIT)?;
        assert_eq!(
            document_threads(&*content_of(&handle.view(), key)?),
            unverified_at(OLD_LINE)
        );
        write_doc(repo, MOVED_TEXT)?;
        set_doc_mtime(repo, SystemTime::UNIX_EPOCH)?;
        write_notes(&er_dir, vec![private_row("n-1", OLD_LINE, ANCHORED)]);

        handle.send_and_wait_with(Command::ReloadSidecars { key }, WAIT)?;
        assert_eq!(
            document_threads(&*content_of(&handle.view(), key)?),
            unverified_at(OLD_LINE),
            "the failed read is kept under its key"
        );

        set_doc_mtime(repo, SystemTime::now())?;
        handle.send_and_wait_with(refresh(key), WAIT)?;
        assert_eq!(
            document_threads(&*content_of(&handle.view(), key)?),
            placed_at(NEW_LINE)
        );
        Ok(())
    })
}

#[test]
fn an_unverified_document_row_keeps_its_relocated_at_hash() -> anyhow::Result<()> {
    with_root(|repo| {
        let handle = actor_over(git(&doc_raw()));
        let (key, er_dir) = loaded_with_rows(&handle, repo, "")?;
        let written = sidecar_bytes(&er_dir)?;

        handle.send_and_wait_with(refresh(key), WAIT)?;

        assert_eq!(
            document_threads(&*content_of(&handle.view(), key)?),
            unverified_at(OLD_LINE)
        );
        assert_eq!(stored_document(&er_dir).3, OLD_HEAD);
        assert_eq!(sidecar_bytes(&er_dir)?, written);
        Ok(())
    })
}

#[test]
fn branch_view_places_document_anchors_without_writing() -> anyhow::Result<()> {
    with_root(|repo| {
        write_doc(repo, MOVED_TEXT)?;
        let handle = actor_over(branch_git(&doc_raw()));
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
        write_document_rows(&er_dir, "");
        let written = sidecar_bytes(&er_dir)?;

        handle.send_and_wait_with(refresh(key), WAIT)?;

        assert_eq!(
            document_threads(&*content_of(&handle.view(), key)?),
            placed_at(NEW_LINE)
        );
        assert_eq!(sidecar_bytes(&er_dir)?, written);
        Ok(())
    })
}

#[test]
fn promoting_a_moved_document_anchor_to_github_is_still_refused() -> anyhow::Result<()> {
    with_root(|repo| {
        write_doc(repo, MOVED_TEXT)?;
        let handle = actor_over(git(&doc_raw()));
        let (key, _) = loaded_with_rows(&handle, repo, "")?;
        handle.send_and_wait_with(refresh(key), WAIT)?;
        let content = content_of(&handle.view(), key)?;
        assert_eq!(document_threads(&content), placed_at(NEW_LINE));

        let promote = Command::PromoteToComment {
            context: content.context.clone(),
            id: "q-d".to_string(),
            body: None,
        };

        assert!(handle.send_and_wait_with(promote, WAIT).is_err());
        Ok(())
    })
}

#[test]
fn reload_ai_and_the_full_load_agree_on_an_outside_hunk_line() -> anyhow::Result<()> {
    with_root(|repo| {
        let source = Path::new(repo).join("src/a.rs");
        std::fs::create_dir_all(Path::new(repo).join("src"))?;
        let mut text = "// line\n".repeat(20);
        text.push_str("fn hidden() {}\n");
        std::fs::write(source, text)?;
        let handle = actor_over(git(AFTER));
        let key = TabKey::next();
        load(&handle, key, repo)?;
        let er_dir = loaded_bucket(&handle, key)?;
        write_questions(
            &er_dir,
            vec![private_row("q-h", OLD_LINE, "fn hidden() {}")],
        );

        handle.send_and_wait_with(refresh(key), WAIT)?;
        let loaded = thread_lines(&wire_of(&*content_of(&handle.view(), key)?));
        write_notes(&er_dir, vec![private_row("n-1", OLD_LINE, ANCHORED)]);
        handle.send_and_wait_with(Command::ReloadSidecars { key }, WAIT)?;
        let reloaded = thread_lines(&wire_of(&*content_of(&handle.view(), key)?));

        let hidden =
            |lines: &[(String, u64, bool)]| lines.iter().find(|(id, _, _)| id == "q-h").cloned();
        assert_eq!(hidden(&loaded), Some(("q-h".to_string(), 21, false)));
        assert_eq!(hidden(&reloaded), hidden(&loaded));
        Ok(())
    })
}

fn remote_handle(raw: &str) -> (WorkspaceHandle, Arc<FakeGit>, Arc<FakeGitHub>) {
    let github = Arc::new(
        FakeGitHub::default()
            .with_pr_diff_remote(Ok(raw.to_string()))
            .with_pr_head_oid_remote(Ok("h1".to_string()))
            .with_overview_remote(Ok(None))
            .with_commits_remote(Ok(Vec::new())),
    );
    let git = git(raw);
    let handle = spawn(WorkspaceDeps::new(Ports {
        git: git.clone(),
        github: github.clone(),
    }));
    (handle, git, github)
}

fn remote_handle_moving_to_h2(
    raw: &str,
    h1_answers: usize,
) -> (WorkspaceHandle, Arc<FakeGit>, Arc<FakeGitHub>) {
    let github = Arc::new(
        FakeGitHub::default()
            .with_pr_diff_remote(Ok(raw.to_string()))
            .with_pr_head_oid_remote_answers(vec![Ok("h1".to_string()); h1_answers])
            .with_pr_head_oid_remote(Ok("h2".to_string()))
            .with_overview_remote(Ok(None))
            .with_commits_remote(Ok(Vec::new())),
    );
    let git = git(raw);
    let handle = spawn(WorkspaceDeps::new(Ports {
        git: git.clone(),
        github: github.clone(),
    }));
    (handle, git, github)
}

fn remote_tab() -> TabDescriptor {
    TabDescriptor {
        kind: TabKind::RemotePr,
        repo_root: String::new(),
        pr_owner: Some("acme".to_string()),
        pr_repo: Some("widgets".to_string()),
        pr_number: Some(7),
        ..working_tab("")
    }
}

fn load_remote(handle: &WorkspaceHandle, status: &str) -> anyhow::Result<(TabKey, PathBuf)> {
    let key = TabKey::next();
    let tab = remote_tab();
    handle.send_and_wait_with(
        Command::LoadTab {
            key,
            tab,
            mode: None,
        },
        WAIT,
    )?;
    let er_dir = loaded_bucket(handle, key)?;
    std::fs::create_dir_all(&er_dir)?;
    write_document_rows(&er_dir, status);
    handle.send_and_wait_with(refresh(key), WAIT)?;
    Ok((key, er_dir))
}

fn reads(git: &FakeGit, github: &FakeGitHub) -> Vec<String> {
    git.calls()
        .into_iter()
        .chain(github.calls())
        .filter(|call| {
            ["read_blob(", "read_local_blob(", "api_get_bounded("]
                .iter()
                .any(|read| call.starts_with(read))
        })
        .collect()
}

#[test]
fn remote_tab_document_anchor_is_unverified_and_no_blob_is_fetched() -> anyhow::Result<()> {
    with_root(|_| {
        let (handle, git, github) = remote_handle(&doc_raw());
        let (key, _) = load_remote(&handle, "")?;

        let content = content_of(&handle.view(), key)?;
        assert_eq!(document_threads(&content), unverified_at(OLD_LINE));
        assert!(content.needs_document_text(DOC));
        assert_eq!(reads(&git, &github), Vec::<String>::new());
        Ok(())
    })
}

#[test]
fn remote_tab_keeps_a_stored_lost_document_anchor_detached() -> anyhow::Result<()> {
    with_root(|_| {
        let (handle, _, _) = remote_handle(&doc_raw());
        let (key, _) = load_remote(&handle, "lost")?;

        let content = content_of(&handle.view(), key)?;
        assert_eq!(
            detached_reasons(&content),
            [("q-d".to_string(), "line_gone".to_string())]
        );
        Ok(())
    })
}

fn place(content: &crate::TabContent, preview_key: String) -> Command {
    Command::PlaceDocumentThreads {
        context: content.context.clone(),
        file: DOC.to_string(),
        preview_key,
        source: MOVED_TEXT.to_string(),
    }
}

fn preview_key_of(content: &crate::TabContent) -> String {
    file_preview_key(&content.preview_key_inputs(), DOC)
}

const MOVED_AGAIN_TEXT: &str =
    "# Title\nadded 0\nadded 00\nadded 1\nadded 2\nadded 3\nadded 4\nadded 5\nintro\nthe anchored sentence\noutro\n";

#[test]
fn a_head_move_after_a_handed_text_asks_for_the_text_again() -> anyhow::Result<()> {
    with_root(|_| {
        let (probe, _, probed) = remote_handle(&doc_raw());
        load_remote(&probe, "")?;
        let heads_at_load = probed
            .calls()
            .iter()
            .filter(|call| call.starts_with("pr_head_oid_remote("))
            .count();
        let (handle, _, _) = remote_handle_moving_to_h2(&doc_raw(), heads_at_load);
        let (key, _) = load_remote(&handle, "")?;
        let content = content_of(&handle.view(), key)?;
        handle.send_and_wait_with(place(&content, preview_key_of(&content)), WAIT)?;
        let placed = content_of(&handle.view(), key)?;
        assert_eq!(document_threads(&placed), placed_at(NEW_LINE));
        assert!(!placed.needs_document_text(DOC));

        let sync = Command::RefreshDiff {
            key,
            force: true,
            adopt_head_oid: Some("h2".to_string()),
            background: false,
        };
        handle.send_and_wait_with(sync, WAIT)?;
        let moved = content_of(&handle.view(), key)?;
        assert_ne!(
            file_text_key(&moved.preview_key_inputs(), DOC),
            file_text_key(&placed.preview_key_inputs(), DOC),
            "the sync did not move the text key"
        );
        assert!(moved.needs_document_text(DOC));

        let again = Command::PlaceDocumentThreads {
            context: moved.context.clone(),
            file: DOC.to_string(),
            preview_key: preview_key_of(&moved),
            source: MOVED_AGAIN_TEXT.to_string(),
        };
        handle.send_and_wait_with(again, WAIT)?;
        let replaced = content_of(&handle.view(), key)?;
        assert_eq!(document_threads(&replaced), placed_at(NEW_LINE + 2));
        assert!(!replaced.needs_document_text(DOC));
        Ok(())
    })
}

#[test]
fn place_document_threads_moves_the_anchor_from_the_handed_text() -> anyhow::Result<()> {
    with_root(|_| {
        let (handle, _, _) = remote_handle(&doc_raw());
        let (key, er_dir) = load_remote(&handle, "")?;
        let written = sidecar_bytes(&er_dir)?;
        let content = content_of(&handle.view(), key)?;

        handle.send_and_wait_with(place(&content, preview_key_of(&content)), WAIT)?;

        let placed = content_of(&handle.view(), key)?;
        assert_eq!(document_threads(&placed), placed_at(NEW_LINE));
        assert!(placed.ai.revision > content.ai.revision);
        assert!(!placed.needs_document_text(DOC));
        assert_eq!(
            sidecar_bytes(&er_dir)?,
            written,
            "only the full load writes"
        );
        Ok(())
    })
}

#[test]
fn place_document_threads_is_refused_when_the_preview_key_moved() -> anyhow::Result<()> {
    with_root(|_| {
        let (handle, _, _) = remote_handle(&doc_raw());
        let (key, _) = load_remote(&handle, "")?;
        let content = content_of(&handle.view(), key)?;

        let refused = handle.send_and_wait_with(place(&content, "moved".to_string()), WAIT);

        assert!(
            matches!(refused, Err(crate::WorkspaceError::Stale(_))),
            "{refused:?}"
        );
        assert_eq!(
            document_threads(&*content_of(&handle.view(), key)?),
            unverified_at(OLD_LINE)
        );
        Ok(())
    })
}

#[test]
fn the_next_full_load_writes_back_a_handed_plan() -> anyhow::Result<()> {
    with_root(|_| {
        let (handle, _, _) = remote_handle(&doc_raw());
        let (key, er_dir) = load_remote(&handle, "")?;
        let content = content_of(&handle.view(), key)?;
        handle.send_and_wait_with(place(&content, preview_key_of(&content)), WAIT)?;

        handle.send_and_wait_with(refresh(key), WAIT)?;

        let (hunk, line, status, _) = stored_document(&er_dir);
        assert_eq!((hunk, line, status.as_str()), (None, Some(8), "relocated"));
        assert_eq!(
            document_threads(&*content_of(&handle.view(), key)?),
            placed_at(NEW_LINE)
        );
        Ok(())
    })
}

fn pr_view(git: Arc<FakeGit>) -> (WorkspaceHandle, Arc<FakeGitHub>) {
    let github = Arc::new(
        FakeGitHub::default()
            .with_pr_base_branch_and_commits(Ok(("main".to_string(), Vec::new())))
            .with_fetch_pr_base_ref(Ok("origin/main".to_string()))
            .with_pr_diff(Ok(doc_raw()))
            .with_get_repo_info(Ok(("acme".to_string(), "widgets".to_string())))
            .with_pr_diff_remote(Ok(doc_raw()))
            .with_pr_head_oid(Ok("a".repeat(40))),
    );
    let handle = spawn(WorkspaceDeps::new(Ports {
        git,
        github: github.clone(),
    }));
    (handle, github)
}

fn load_pr_view(handle: &WorkspaceHandle, repo: &str) -> anyhow::Result<(TabKey, PathBuf)> {
    let key = TabKey::next();
    load(handle, key, repo)?;
    let to_pr = Command::SetDiffMode {
        key,
        mode: DiffMode::PrDiff,
        pr_number: Some(9),
    };
    handle.send_and_wait_with(to_pr, WAIT)?;
    let er_dir = loaded_bucket(handle, key)?;
    write_document_rows(&er_dir, "");
    handle.send_and_wait_with(refresh(key), WAIT)?;
    Ok((key, er_dir))
}

#[test]
fn pr_view_of_a_local_tab_places_a_document_anchor_from_the_local_blob() -> anyhow::Result<()> {
    with_root(|repo| {
        let raw = doc_raw();
        let git = Arc::new(
            FakeGit::default()
                .with_is_merge_in_progress(false)
                .with_current_branch(Ok("feature".to_string()))
                .with_diff_shortstat((0, 0, 0))
                .with_diff_raw(Ok(raw.clone()))
                .with_diff_checkout_against_base(Ok(raw.clone()))
                .with_diff_against_branch(Ok(raw))
                .with_remote_url(Ok("git@github.com:acme/widgets.git".to_string()))
                .with_fetch(Ok(()))
                .with_read_blob(Ok(MOVED_TEXT.as_bytes().to_vec())),
        );
        let (handle, github) = pr_view(git.clone());
        let (key, _) = load_pr_view(&handle, repo)?;

        let content = content_of(&handle.view(), key)?;
        assert_eq!(content.tab.mode, DiffMode::PrDiff);
        assert_eq!(document_threads(&content), placed_at(NEW_LINE));
        let reads = reads(&git, &github);
        assert!(!reads.is_empty(), "the local blob is read");
        assert!(
            reads
                .iter()
                .all(|call| call.starts_with("read_local_blob(")
                    && call.contains("spec=\"2222222\"")),
            "{reads:?}"
        );
        Ok(())
    })
}

#[test]
fn pr_view_of_a_local_tab_does_no_remote_read_for_a_document_anchor() -> anyhow::Result<()> {
    with_root(|repo| {
        let git = branch_git(&doc_raw());
        let (handle, github) = pr_view(git.clone());
        let (key, _) = load_pr_view(&handle, repo)?;

        let content = content_of(&handle.view(), key)?;
        assert_eq!(document_threads(&content), unverified_at(OLD_LINE));
        let remote: Vec<String> = github
            .calls()
            .into_iter()
            .filter(|call| call.starts_with("api_get_bounded("))
            .collect();
        assert_eq!(remote, Vec::<String>::new());
        Ok(())
    })
}

fn write_hidden(repo: &str) -> anyhow::Result<()> {
    std::fs::create_dir_all(Path::new(repo).join("src"))?;
    let mut text = "// line\n".repeat(20);
    text.push_str("fn hidden() {}\n");
    std::fs::write(Path::new(repo).join("src/a.rs"), text)?;
    Ok(())
}

fn hidden_line(content: &crate::TabContent) -> Option<(u64, bool)> {
    wire_of(content)
        .threads
        .iter()
        .find(|t| t.id == "q-h")
        .map(|t| (t.line, t.unverified))
}

fn lazy_with_hidden(repo: &str) -> anyhow::Result<(WorkspaceHandle, Arc<FakeGit>, TabKey)> {
    write_hidden(repo)?;
    let git = git(&lazy_raw());
    let handle = actor_over(git.clone());
    let key = TabKey::next();
    load(&handle, key, repo)?;
    let er_dir = loaded_bucket(&handle, key)?;
    write_questions(
        &er_dir,
        vec![private_row("q-h", OLD_LINE, "fn hidden() {}")],
    );
    let mut pad = private_row("n-pad", 1, "nothing");
    pad["file"] = json!("pad/0.rs");
    write_notes(&er_dir, vec![pad]);
    handle.send_and_wait_with(refresh(key), WAIT)?;
    Ok((handle, git, key))
}

#[test]
fn a_text_the_unported_attach_never_read_is_read_by_the_next_reload() -> anyhow::Result<()> {
    with_root(|repo| {
        let (handle, git, key) = lazy_with_hidden(repo)?;
        let content = content_of(&handle.view(), key)?;
        let github: Arc<dyn er_github::GitHub> = Arc::new(FakeGitHub::default());
        let git: Arc<dyn er_git::Git> = git;
        let deps = WorkspaceDeps::new(Ports { git, github });
        let paths = vec!["src/a.rs".to_string()];
        let (files, _) =
            crate::effect::parse_files(&deps, &content.tab, &content.diff, &paths, false);
        let parsed = content.with_parsed(files, &[], content.diff.revision + 1);

        let unported = parsed.reattached_at(&BTreeSet::from(["src/a.rs".to_string()]), None);
        assert!(
            !unported.reattachment.texts.contains_key("src/a.rs"),
            "a text never read is not kept as a failed read"
        );
        let next = parsed.with_ai(unported, parsed.ai.revision + 1);
        let reloaded = crate::effect::reload_ai(&deps, &next, true)
            .ok_or_else(|| anyhow::anyhow!("no reload"))?;
        let read = reloaded.reattachment.texts.get("src/a.rs");
        assert!(read.is_some_and(|kept| kept.text.is_some()), "{read:?}");
        let placed = next.with_ai(reloaded, next.ai.revision + 1);
        assert_eq!(hidden_line(&placed), Some((21, false)));
        Ok(())
    })
}

#[test]
fn a_partial_parse_keeps_the_texts_of_the_other_files() -> anyhow::Result<()> {
    with_root(|repo| {
        let (handle, _, key) = lazy_with_hidden(repo)?;
        let parse = |path: &str| Command::ParseFiles {
            key,
            paths: vec![path.to_string()],
            expand: false,
        };
        handle.send_and_wait_with(parse("src/a.rs"), WAIT)?;
        let first = content_of(&handle.view(), key)?;
        assert!(first.ai.reattachment.texts.contains_key("src/a.rs"));
        assert_eq!(hidden_line(&first), Some((21, false)));

        handle.send_and_wait_with(parse("pad/0.rs"), WAIT)?;

        let second = content_of(&handle.view(), key)?;
        assert!(
            second.ai.revision > first.ai.revision,
            "the note's file parsed"
        );
        assert!(second.ai.reattachment.texts.contains_key("src/a.rs"));
        assert_eq!(hidden_line(&second), Some((21, false)));
        Ok(())
    })
}

#[test]
fn place_document_threads_refuses_a_text_over_the_preview_cap() -> anyhow::Result<()> {
    with_root(|_| {
        let (handle, _, _) = remote_handle(&doc_raw());
        let (key, _) = load_remote(&handle, "")?;
        let content = content_of(&handle.view(), key)?;
        let mut command = place(&content, preview_key_of(&content));
        if let Command::PlaceDocumentThreads { source, .. } = &mut command {
            *source = "x".repeat(er_github::preview_read::MAX_PREVIEW_BYTES + 1);
        }

        let refused = handle.send_and_wait_with(command, WAIT);

        assert!(refused.is_err(), "{refused:?}");
        assert_eq!(
            document_threads(&*content_of(&handle.view(), key)?),
            unverified_at(OLD_LINE)
        );
        Ok(())
    })
}

const RENAMED_DOC_DIFF: &str = "\
diff --git a/docs/old.md b/docs/a.md
similarity index 90%
rename from docs/old.md
rename to docs/a.md
index 1111111..2222222 100644
--- a/docs/old.md
+++ b/docs/a.md
@@ -1,1 +1,1 @@
-# Old title
+# Title
";

#[test]
fn a_document_row_under_a_renamed_files_old_path_asks_for_its_text() -> anyhow::Result<()> {
    with_root(|_| {
        let (handle, _, _) = remote_handle(&format!("{AFTER}{RENAMED_DOC_DIFF}"));
        let key = TabKey::next();
        let tab = remote_tab();
        handle.send_and_wait_with(
            Command::LoadTab {
                key,
                tab,
                mode: None,
            },
            WAIT,
        )?;
        let er_dir = loaded_bucket(&handle, key)?;
        std::fs::create_dir_all(&er_dir)?;
        let mut row = document_row("q-d", "");
        row["file"] = json!("docs/old.md");
        write_questions(&er_dir, vec![row]);
        handle.send_and_wait_with(refresh(key), WAIT)?;

        let content = content_of(&handle.view(), key)?;
        assert!(content.needs_document_text(DOC));
        Ok(())
    })
}

const MOVED_BLOB: &str = "c5c51333dd61fa192211ca0cb991306cfa11bf13";
const EDITED_BLOB: &str = "50006c94e8be4ceafbfe5d1a00472310e9cc78f1";

fn named_raw() -> String {
    format!(
        "{AFTER}{}",
        DOC_DIFF.replace("1111111..2222222", "1111111..c5c5133")
    )
}

fn write_saved_rows(er_dir: &Path, status: &str, blob: Option<&str>) {
    let mut row = document_row("q-d", status);
    if let Some(blob) = blob {
        row["blob_id"] = json!(blob);
    }
    let mut reply = document_row("q-r", "");
    reply["in_reply_to"] = json!("q-d");
    write_questions(er_dir, vec![row, reply]);
}

fn stored_blob(er_dir: &Path) -> Option<String> {
    let questions: ErQuestions = er_store::sidecar_fixtures::read_sidecar(er_dir);
    questions
        .questions
        .into_iter()
        .find(|q| q.id == "q-d")
        .and_then(|q| q.blob_id)
}

fn pr_view_reading(text: &str) -> (WorkspaceHandle, Arc<FakeGit>, Arc<FakeGitHub>) {
    let raw = named_raw();
    let git = Arc::new(
        FakeGit::default()
            .with_is_merge_in_progress(false)
            .with_current_branch(Ok("feature".to_string()))
            .with_diff_shortstat((0, 0, 0))
            .with_diff_raw(Ok(raw.clone()))
            .with_diff_checkout_against_base(Ok(raw.clone()))
            .with_diff_against_branch(Ok(raw.clone()))
            .with_remote_url(Ok("git@github.com:acme/widgets.git".to_string()))
            .with_fetch(Ok(()))
            .with_read_blob(Ok(text.as_bytes().to_vec())),
    );
    let github = Arc::new(
        FakeGitHub::default()
            .with_pr_base_branch_and_commits(Ok(("main".to_string(), Vec::new())))
            .with_fetch_pr_base_ref(Ok("origin/main".to_string()))
            .with_pr_diff(Ok(raw.clone()))
            .with_get_repo_info(Ok(("acme".to_string(), "widgets".to_string())))
            .with_pr_diff_remote(Ok(raw))
            .with_pr_head_oid(Ok("a".repeat(40))),
    );
    let handle = spawn(WorkspaceDeps::new(Ports {
        git: git.clone(),
        github: github.clone(),
    }));
    (handle, git, github)
}

fn load_pr_view_saved(
    handle: &WorkspaceHandle,
    repo: &str,
    blob: Option<&str>,
) -> anyhow::Result<(TabKey, PathBuf)> {
    let key = TabKey::next();
    load(handle, key, repo)?;
    let to_pr = Command::SetDiffMode {
        key,
        mode: DiffMode::PrDiff,
        pr_number: Some(9),
    };
    handle.send_and_wait_with(to_pr, WAIT)?;
    let er_dir = loaded_bucket(handle, key)?;
    write_saved_rows(&er_dir, "", blob);
    handle.send_and_wait_with(refresh(key), WAIT)?;
    Ok((key, er_dir))
}

#[test]
fn an_equal_blob_id_places_a_document_row_with_no_read() -> anyhow::Result<()> {
    with_root(|repo| {
        let (handle, git, github) = pr_view_reading(MOVED_TEXT);
        let (key, er_dir) = load_pr_view_saved(&handle, repo, Some(MOVED_BLOB))?;
        let written = sidecar_bytes(&er_dir)?;

        let content = content_of(&handle.view(), key)?;
        assert_eq!(content.tab.mode, DiffMode::PrDiff);
        assert_eq!(document_threads(&content), placed_at(OLD_LINE));
        assert_eq!(reads(&git, &github), Vec::<String>::new());
        assert_eq!(sidecar_bytes(&er_dir)?, written);
        Ok(())
    })
}

#[test]
fn a_different_blob_id_reads_the_text_places_the_row_and_saves_the_texts_id() -> anyhow::Result<()>
{
    with_root(|repo| {
        let (handle, git, github) = pr_view_reading(MOVED_TEXT);
        let (key, er_dir) = load_pr_view_saved(&handle, repo, Some(EDITED_BLOB))?;

        let content = content_of(&handle.view(), key)?;
        assert_eq!(document_threads(&content), placed_at(NEW_LINE));
        assert!(!reads(&git, &github).is_empty(), "the text is read");
        assert_eq!(stored_blob(&er_dir).as_deref(), Some(MOVED_BLOB));
        let (hunk, line, status, _) = stored_document(&er_dir);
        assert_eq!((hunk, line, status.as_str()), (None, Some(8), "relocated"));
        Ok(())
    })
}

fn load_unstaged(handle: &WorkspaceHandle, repo: &str) -> anyhow::Result<TabKey> {
    let key = TabKey::next();
    handle.send_and_wait_with(
        Command::LoadTab {
            key,
            tab: working_tab(repo),
            mode: Some(DiffMode::Unstaged),
        },
        WAIT,
    )?;
    Ok(key)
}

#[test]
fn an_unstaged_row_saves_its_blob_id_and_the_next_session_reads_no_text() -> anyhow::Result<()> {
    with_root(|repo| {
        write_doc(repo, MOVED_TEXT)?;
        let handle = actor_over(git(&named_raw()));
        let key = load_unstaged(&handle, repo)?;
        let er_dir = loaded_bucket(&handle, key)?;
        write_document_rows(&er_dir, "");
        handle.send_and_wait_with(refresh(key), WAIT)?;
        assert_eq!(
            content_of(&handle.view(), key)?.tab.mode,
            DiffMode::Unstaged
        );
        assert_eq!(stored_blob(&er_dir).as_deref(), Some(MOVED_BLOB));
        drop(handle);
        std::fs::remove_file(Path::new(repo).join(DOC))?;

        let next = actor_over(git(&named_raw()));
        let key = load_unstaged(&next, repo)?;
        next.send_and_wait_with(refresh(key), WAIT)?;

        let content = content_of(&next.view(), key)?;
        assert_eq!(document_threads(&content), placed_at(NEW_LINE));
        assert!(!content.ai.reattachment.texts.contains_key(DOC), "no read");
        Ok(())
    })
}

#[test]
fn a_dirty_checkout_saves_no_id_and_clears_a_stale_one() -> anyhow::Result<()> {
    with_root(|repo| {
        write_doc(repo, MOVED_AGAIN_TEXT)?;
        let handle = actor_over(git(&named_raw()));
        let key = TabKey::next();
        load(&handle, key, repo)?;
        let er_dir = loaded_bucket(&handle, key)?;
        write_saved_rows(&er_dir, "", Some(EDITED_BLOB));

        handle.send_and_wait_with(refresh(key), WAIT)?;

        let content = content_of(&handle.view(), key)?;
        assert_eq!(document_threads(&content), placed_at(NEW_LINE + 2));
        assert_eq!(stored_blob(&er_dir), None);
        Ok(())
    })
}

#[test]
fn a_branch_view_reads_its_checkout_and_writes_no_blob_id() -> anyhow::Result<()> {
    with_root(|repo| {
        write_doc(repo, MOVED_AGAIN_TEXT)?;
        let handle = actor_over(branch_git(&named_raw()));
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
        write_saved_rows(&er_dir, "", Some(MOVED_BLOB));
        let written = sidecar_bytes(&er_dir)?;

        handle.send_and_wait_with(refresh(key), WAIT)?;

        assert_eq!(
            document_threads(&*content_of(&handle.view(), key)?),
            placed_at(NEW_LINE + 2),
            "the edited checkout is read, not the committed blob's id"
        );
        assert_eq!(sidecar_bytes(&er_dir)?, written);
        Ok(())
    })
}

#[test]
fn remote_tab_places_a_row_whose_blob_id_the_diff_names_with_no_read() -> anyhow::Result<()> {
    with_root(|_| {
        let (handle, git, github) = remote_handle(&named_raw());
        let key = TabKey::next();
        handle.send_and_wait_with(
            Command::LoadTab {
                key,
                tab: remote_tab(),
                mode: None,
            },
            WAIT,
        )?;
        let er_dir = loaded_bucket(&handle, key)?;
        std::fs::create_dir_all(&er_dir)?;
        write_saved_rows(&er_dir, "", Some(MOVED_BLOB));
        handle.send_and_wait_with(refresh(key), WAIT)?;

        let content = content_of(&handle.view(), key)?;
        assert_eq!(document_threads(&content), placed_at(OLD_LINE));
        assert_eq!(reads(&git, &github), Vec::<String>::new());
        Ok(())
    })
}

#[test]
fn a_handed_text_that_the_diff_names_is_saved_with_its_blob_id() -> anyhow::Result<()> {
    with_root(|_| {
        let (handle, _, _) = remote_handle(&named_raw());
        let (key, er_dir) = load_remote(&handle, "")?;
        let content = content_of(&handle.view(), key)?;
        handle.send_and_wait_with(place(&content, preview_key_of(&content)), WAIT)?;

        handle.send_and_wait_with(refresh(key), WAIT)?;

        assert_eq!(stored_blob(&er_dir).as_deref(), Some(MOVED_BLOB));
        assert_eq!(
            document_threads(&*content_of(&handle.view(), key)?),
            placed_at(NEW_LINE)
        );
        Ok(())
    })
}

#[test]
fn a_lost_row_whose_blob_id_matches_stays_detached_and_its_reply_reads_nothing(
) -> anyhow::Result<()> {
    with_root(|repo| {
        let (handle, git, github) = pr_view_reading(MOVED_TEXT);
        let key = TabKey::next();
        load(&handle, key, repo)?;
        let to_pr = Command::SetDiffMode {
            key,
            mode: DiffMode::PrDiff,
            pr_number: Some(9),
        };
        handle.send_and_wait_with(to_pr, WAIT)?;
        let er_dir = loaded_bucket(&handle, key)?;
        write_saved_rows(&er_dir, "lost", Some(MOVED_BLOB));

        handle.send_and_wait_with(refresh(key), WAIT)?;

        let content = content_of(&handle.view(), key)?;
        assert_eq!(
            detached_reasons(&content),
            [("q-d".to_string(), "line_gone".to_string())]
        );
        assert_eq!(reads(&git, &github), Vec::<String>::new());
        Ok(())
    })
}
