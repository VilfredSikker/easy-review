use std::time::SystemTime;

use er_core::preview_key::file_preview_key;

use super::*;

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
        write_doc(repo, MOVED_TEXT)?;
        let handle = actor_over(git(AFTER));
        let (key, _) = loaded_with_rows(&handle, repo, "")?;

        handle.send_and_wait_with(refresh(key), WAIT)?;

        let content = content_of(&handle.view(), key)?;
        assert_eq!(
            detached_reasons(&content),
            [("q-d".to_string(), "file_left_diff".to_string())]
        );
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
        .filter(|call| call.starts_with("read_blob(") || call.starts_with("api_get_bounded("))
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

        assert!(refused.is_err(), "{refused:?}");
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
            reads.iter().all(|call| call.contains("spec=\"2222222\"")),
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
