use std::path::{Path, PathBuf};

use er_core::annotations::{ErGithubComments, ErQuestions};
use er_core::config::ErConfig;
use er_store::sidecar_fixtures::write_sidecar_json;
use serde_json::{json, Value};

use super::*;

const LATER: &str = "\
diff --git a/src/a.rs b/src/a.rs
--- a/src/a.rs
+++ b/src/a.rs
@@ -1,3 +1,5 @@
 fn one() {}
+let x = 1;
+let y = 20;
+let z = 3;
 fn tail() {}
";

const GONE_COMMIT: &str = "0000000000000000000000000000000000000000";

fn question(id: &str, line_text: &[&str]) -> Value {
    json!({ "id": id, "file": "src/a.rs", "hunk_index": 0, "line_start": 2,
        "line_end": 4, "line_content": "let x = 1;", "line_text": line_text,
        "commit": GONE_COMMIT, "text": id })
}

fn bucket(handle: &WorkspaceHandle, key: TabKey) -> anyhow::Result<PathBuf> {
    Ok(PathBuf::from(
        &content_of(&handle.view(), key)?.context.er_dir,
    ))
}

fn write_rows(er_dir: &Path, questions: Vec<Value>, comments: Vec<Value>) {
    write_sidecar_json::<ErQuestions>(
        er_dir,
        json!({ "version": 1, "diff_hash": "", "questions": questions }),
    );
    write_sidecar_json::<ErGithubComments>(
        er_dir,
        json!({ "version": 1, "diff_hash": "", "comments": comments }),
    );
}

fn changed(handle: &WorkspaceHandle, key: TabKey) -> anyhow::Result<Vec<(String, bool, bool)>> {
    let content = content_of(&handle.view(), key)?;
    let ai = crate::annotations_resource(&content, &ErConfig::default()).ai;
    let mut rows: Vec<_> = ai
        .threads
        .iter()
        .map(|t| (t.id.clone(), t.changed_since, t.detached))
        .collect();
    rows.sort();
    Ok(rows)
}

#[test]
fn a_thread_whose_own_lines_moved_on_reads_changed_since() -> anyhow::Result<()> {
    with_root(|repo| {
        let handle = actor_over(git(LATER));
        let key = TabKey::next();
        load(&handle, key, repo)?;
        let reply = json!({ "id": "q-reply", "file": "src/a.rs", "hunk_index": 0,
            "line_start": 2, "line_content": "other", "text": "r", "in_reply_to": "q-same" });
        write_rows(
            &bucket(&handle, key)?,
            vec![
                question("q-same", &["let x = 1;", "let y = 20;  ", "let z = 3;"]),
                question("q-moved", &["let x = 1;", "let y = 2;", "let z = 3;"]),
                question("q-old", &[]),
                reply,
            ],
            vec![
                json!({ "id": "c-1", "file": "src/a.rs", "hunk_index": 0,
                    "line_start": 2, "line_end": 3, "line_content": "let x = 1;",
                    "line_text": ["let x = 1;", "let y = 2;"], "comment": "c",
                    "source": "local", "author": "You" }),
                json!({ "id": "c-gone", "file": "src/a.rs", "hunk_index": 0,
                    "line_start": 3, "line_content": "let y = 2;",
                    "line_text": ["let y = 2;"], "comment": "c",
                    "source": "local", "author": "You" }),
            ],
        );

        handle.send_and_wait_with(refresh(key), WAIT)?;

        assert_eq!(
            changed(&handle, key)?,
            [
                ("c-1".to_string(), true, false),
                ("c-gone".to_string(), false, true),
                ("q-moved".to_string(), true, false),
                ("q-old".to_string(), false, false),
                ("q-same".to_string(), false, false),
            ]
        );
        Ok(())
    })
}

const RENAMED: &str = "\
diff --git a/src/old.rs b/src/new.rs
similarity index 80%
rename from src/old.rs
rename to src/new.rs
--- a/src/old.rs
+++ b/src/new.rs
@@ -1,3 +1,5 @@
 fn one() {}
+let x = 1;
+let y = 20;
+let z = 3;
 fn tail() {}
";

#[test]
fn a_thread_under_a_renamed_files_old_path_reads_the_new_path() -> anyhow::Result<()> {
    with_root(|repo| {
        let handle = actor_over(git(RENAMED));
        let key = TabKey::next();
        load(&handle, key, repo)?;
        let on_old_path = |id: &str, line_text: &[&str]| {
            let mut row = question(id, line_text);
            row["file"] = json!("src/old.rs");
            row
        };
        write_rows(
            &bucket(&handle, key)?,
            vec![
                on_old_path("q-same", &["let x = 1;", "let y = 20;", "let z = 3;"]),
                on_old_path("q-moved", &["let x = 1;", "let y = 2;", "let z = 3;"]),
            ],
            Vec::new(),
        );

        handle.send_and_wait_with(refresh(key), WAIT)?;

        assert_eq!(
            changed(&handle, key)?,
            [
                ("q-moved".to_string(), true, false),
                ("q-same".to_string(), false, false),
            ]
        );
        Ok(())
    })
}

fn log_statuses(
    handle: &WorkspaceHandle,
    key: TabKey,
) -> anyhow::Result<
    Vec<(
        String,
        er_protocol::LogStatus,
        Vec<er_protocol::LogEventKind>,
    )>,
> {
    let content = content_of(&handle.view(), key)?;
    let mut rows: Vec<_> = crate::log_resource(&content)
        .entries
        .into_iter()
        .filter_map(|entry| match entry {
            er_protocol::LogEntry::Item(item) => Some((
                item.id,
                item.status,
                item.events.into_iter().map(|event| event.kind).collect(),
            )),
            er_protocol::LogEntry::Commit(_) => None,
        })
        .collect();
    rows.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(rows)
}

#[test]
fn the_log_marks_an_item_changed_since_or_detached_from_its_own_lines() -> anyhow::Result<()> {
    use er_protocol::{LogEventKind, LogStatus};
    with_root(|repo| {
        let handle = actor_over(git(LATER));
        let key = TabKey::next();
        load(&handle, key, repo)?;
        write_rows(
            &bucket(&handle, key)?,
            vec![
                question("q-same", &["let x = 1;", "let y = 20;", "let z = 3;"]),
                question("q-moved", &["let x = 1;", "let y = 2;", "let z = 3;"]),
            ],
            vec![json!({ "id": "c-gone", "file": "src/a.rs", "hunk_index": 0,
                "line_start": 3, "line_content": "let y = 2;",
                "line_text": ["let y = 2;"], "comment": "c",
                "source": "local", "author": "You" })],
        );
        let before = crate::log_version(&*content_of(&handle.view(), key)?);

        handle.send_and_wait_with(refresh(key), WAIT)?;

        assert!(crate::log_version(&*content_of(&handle.view(), key)?) > before);
        assert_eq!(
            log_statuses(&handle, key)?,
            [
                ("c-gone".to_string(), LogStatus::Detached, Vec::new()),
                (
                    "q-moved".to_string(),
                    LogStatus::ChangedSince,
                    vec![LogEventKind::LinesChanged]
                ),
                ("q-same".to_string(), LogStatus::Open, Vec::new()),
            ]
        );
        Ok(())
    })
}
