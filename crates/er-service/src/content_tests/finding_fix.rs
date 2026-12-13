use std::path::Path;

use er_core::dispositions::{DispositionKind, FindingDispositions};
use er_core::review::{ErReview, FixAnchor};
use er_core::tab_identity::DiffMode;
use er_protocol::TaskJob;
use er_store::sidecar_fixtures::write_sidecar_json;
use serde_json::json;

use super::*;
use crate::finding_fix::{apply_command, FixEdit};

const MOVED: &str = "\
diff --git a/src/b.rs b/src/b.rs
--- a/src/b.rs
+++ b/src/b.rs
@@ -1,3 +1,4 @@
 b-one
+b-inserted
-b-old
+b-new
 b-three
";

const WORKING: &str = "b-one\nb-inserted\nb-new\nb-three\n";

const BLOCKS: &str = "\
diff --git a/src/b.rs b/src/b.rs
--- a/src/b.rs
+++ b/src/b.rs
@@ -1,3 +1,4 @@
 fn a() {
+}
 fn b() {
 }
";

const BLOCKS_WORKING: &str = "fn a() {\n}\nfn b() {\n}\n";

fn write_brace_fix(er_dir: &Path, hash: &str) {
    write_sidecar_json::<ErReview>(
        er_dir,
        json!({
            "version": 1, "diff_hash": hash, "created_at": "t0",
            "files": { "src/b.rs": { "risk": "medium", "findings": [
                { "id": "brace", "severity": "medium", "title": "brace", "suggestion": "prose",
                  "line_start": 2, "line_content": "}",
                  "existing_code": "}", "improved_code": "} // a" },
            ] } }
        }),
    );
}

fn write_fixes(er_dir: &Path, hash: &str) {
    let row = |id: &str, line: usize, content: &str, existing: &str| {
        json!({ "id": id, "severity": "medium", "title": id, "suggestion": "prose",
            "line_start": line, "line_content": content,
            "existing_code": existing, "improved_code": "b-fixed" })
    };
    write_sidecar_json::<ErReview>(
        er_dir,
        json!({
            "version": 1, "diff_hash": hash, "created_at": "t0",
            "files": { "src/b.rs": { "risk": "medium", "findings": [
                row("moved", 2, "b-new", "b-new\nb-three"),
                row("matches", 1, "b-one", "b-one\nb-inserted"),
                row("mismatch", 1, "b-one", "b-uno"),
            ] } }
        }),
    );
}

struct Loaded {
    handle: WorkspaceHandle,
    key: TabKey,
    file: std::path::PathBuf,
}

fn loaded(repo: &str, working: &str) -> anyhow::Result<Loaded> {
    loaded_over(repo, MOVED, working, write_fixes)
}

fn loaded_over(
    repo: &str,
    diff: &str,
    working: &str,
    findings: fn(&Path, &str),
) -> anyhow::Result<Loaded> {
    let file = Path::new(repo).join("src/b.rs");
    std::fs::create_dir_all(Path::new(repo).join("src"))?;
    std::fs::write(&file, working)?;
    let handle = actor_over(git(diff));
    let key = TabKey::next();
    let (tab, mode) = (working_tab(repo), Some(DiffMode::Unstaged));
    handle.send_and_wait_with(Command::LoadTab { key, tab, mode }, WAIT)?;
    let content = content_of(&handle.view(), key)?;
    let (er_dir, hash) = (&content.context.er_dir, &content.context.branch_diff_hash);
    std::fs::create_dir_all(er_dir)?;
    findings(Path::new(er_dir), hash);
    handle.send_and_wait_with(Command::ReloadSidecars { key }, WAIT)?;
    Ok(Loaded { handle, key, file })
}

fn edit_of(command: Command) -> anyhow::Result<(crate::protocol::TabContext, FixEdit)> {
    match command {
        Command::ApplyFindingFix { context, edit, .. } => Ok((context, edit)),
        _ => anyhow::bail!("not an apply"),
    }
}

fn anchor_of(content: &crate::TabContent, id: &str) -> Option<FixAnchor> {
    let review = content.ai.state.review.as_ref()?;
    let findings = &review.files.get("src/b.rs")?.findings;
    Some(findings.iter().find(|finding| finding.id == id)?.fix_anchor)
}

fn running(kind: &str, er_dir: &str) -> TaskJob {
    TaskJob {
        id: format!("{kind}-1"),
        kind: kind.into(),
        label: String::new(),
        target_label: String::new(),
        scope: String::new(),
        repo_root: "/repo".into(),
        branch_label: String::new(),
        pr_number: None,
        remote_repo: None,
        er_dir: er_dir.into(),
        status: "running".into(),
        error: None,
        started_at_ms: 0,
        finished_at_ms: None,
    }
}

fn apply(at: &Loaded, id: &str) -> anyhow::Result<Reply> {
    let content = content_of(&at.handle.view(), at.key)?;
    let command = apply_command(&content, &[], id.to_string()).map_err(anyhow::Error::msg)?;
    Ok(at.handle.send_and_wait_with(command, WAIT)?)
}

#[test]
fn apply_writes_the_fix_at_the_reattached_line() -> anyhow::Result<()> {
    with_root(|repo| {
        let at = loaded(repo, WORKING)?;
        let content = content_of(&at.handle.view(), at.key)?;
        assert_eq!(anchor_of(&content, "moved"), Some(FixAnchor::Matches));

        apply(&at, "moved")?;

        assert_eq!(
            std::fs::read_to_string(&at.file)?,
            "b-one\nb-inserted\nb-fixed\n"
        );
        Ok(())
    })
}

#[test]
fn apply_records_fixed() -> anyhow::Result<()> {
    with_root(|repo| {
        let at = loaded(repo, WORKING)?;
        let er_dir = content_of(&at.handle.view(), at.key)?
            .context
            .er_dir
            .clone();

        apply(&at, "matches")?;

        assert_eq!(
            std::fs::read_to_string(&at.file)?,
            "b-fixed\nb-new\nb-three\n"
        );
        let held = er_store::layout::read_found::<FindingDispositions>(&er_dir, ())
            .ok_or_else(|| anyhow::anyhow!("no dispositions"))?;
        let fixed = held
            .dispositions
            .iter()
            .find(|row| row.finding_id == "matches")
            .ok_or_else(|| anyhow::anyhow!("no disposition for the finding"))?;
        assert_eq!(fixed.kind, DispositionKind::Fixed);
        let content = content_of(&at.handle.view(), at.key)?;
        let review = content.ai.state.review.as_ref();
        let findings = &review.ok_or_else(|| anyhow::anyhow!("no review"))?.files["src/b.rs"];
        let finding = findings.findings.iter().find(|f| f.id == "matches");
        assert!(finding.is_some_and(|f| f.resolved), "{finding:?}");
        Ok(())
    })
}

#[test]
fn apply_refuses_a_mismatched_fix() -> anyhow::Result<()> {
    with_root(|repo| {
        let at = loaded(repo, WORKING)?;
        let content = content_of(&at.handle.view(), at.key)?;
        assert_eq!(anchor_of(&content, "mismatch"), Some(FixAnchor::Mismatch));

        let refused = apply_command(&content, &[], "mismatch".into()).unwrap_err();

        assert!(refused.contains("does not match"), "{refused}");
        assert_eq!(std::fs::read_to_string(&at.file)?, WORKING);
        Ok(())
    })
}

#[test]
fn apply_refuses_remote_and_unchecked_out() -> anyhow::Result<()> {
    with_root(|repo| {
        let at = loaded(repo, WORKING)?;
        let content = content_of(&at.handle.view(), at.key)?;
        assert!(crate::finding_fix::fix_applies(&content));

        let mut remote = (*content).clone();
        remote.context.is_remote = true;
        let refused = apply_command(&remote, &[], "matches".into()).unwrap_err();
        assert!(refused.contains("remote PR"), "{refused}");
        assert!(!crate::finding_fix::fix_applies(&remote));

        let mut unchecked = (*content).clone();
        unchecked.tab.pr_number = Some(7);
        unchecked.tab.checkout_root = None;
        let refused = apply_command(&unchecked, &[], "matches".into()).unwrap_err();
        assert!(refused.contains("not checked out"), "{refused}");
        assert!(!crate::finding_fix::fix_applies(&unchecked));
        assert!(crate::finding_fix::applicable_fix(&unchecked, "matches").is_none());

        assert_eq!(std::fs::read_to_string(&at.file)?, WORKING);
        Ok(())
    })
}

#[test]
fn apply_refuses_while_an_agent_holds_the_tree() -> anyhow::Result<()> {
    with_root(|repo| {
        let at = loaded(repo, WORKING)?;
        let content = content_of(&at.handle.view(), at.key)?;
        let er_dir = content.context.er_dir.as_str();
        for kind in [
            crate::runs::note::SEND_NOTE_COMMAND,
            crate::runs::fix::FIX_FINDINGS_COMMAND,
        ] {
            let rows = [running(kind, er_dir)];
            let refused = apply_command(&content, &rows, "matches".into()).unwrap_err();
            assert!(refused.contains("already"), "{kind}: {refused}");
        }
        let elsewhere = [running(crate::runs::note::SEND_NOTE_COMMAND, "/other")];
        assert!(apply_command(&content, &elsewhere, "matches".into()).is_ok());
        assert_eq!(std::fs::read_to_string(&at.file)?, WORKING);
        Ok(())
    })
}

#[test]
fn apply_rechecks_the_working_file_and_refuses_on_drift() -> anyhow::Result<()> {
    with_root(|repo| {
        let at = loaded(repo, WORKING)?;
        let drifted = "b-one\nb-edited\nb-new\nb-three\n";
        std::fs::write(&at.file, drifted)?;

        let refused = apply(&at, "matches").unwrap_err().to_string();

        assert!(refused.contains("line 1 changed"), "{refused}");
        assert_eq!(std::fs::read_to_string(&at.file)?, drifted);
        let content = content_of(&at.handle.view(), at.key)?;
        let review = content.ai.state.review.as_ref();
        let findings = &review.ok_or_else(|| anyhow::anyhow!("no review"))?.files["src/b.rs"];
        assert!(findings.findings.iter().all(|f| !f.resolved));
        Ok(())
    })
}

#[test]
fn apply_keeps_crlf_and_file_mode() -> anyhow::Result<()> {
    with_root(|repo| {
        let at = loaded(repo, &WORKING.replace('\n', "\r\n"))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&at.file, std::fs::Permissions::from_mode(0o755))?;
        }

        apply(&at, "matches")?;

        assert_eq!(
            std::fs::read_to_string(&at.file)?,
            "b-fixed\r\nb-new\r\nb-three\r\n"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&at.file)?.permissions().mode();
            assert_eq!(mode & 0o777, 0o755);
        }
        Ok(())
    })
}

#[test]
fn fix_reaches_the_wire_only_when_it_matches() -> anyhow::Result<()> {
    with_root(|repo| {
        let at = loaded(repo, WORKING)?;
        let content = content_of(&at.handle.view(), at.key)?;
        let config = er_core::config::ErConfig::default();
        let fix_of = |content: &crate::TabContent, id: &str| {
            let ai = crate::annotations_resource(content, &config).ai;
            ai.findings
                .into_iter()
                .find(|finding| finding.id == id)
                .map(|finding| finding.fix)
        };

        let fix = fix_of(&content, "moved").flatten();
        assert_eq!(
            fix,
            Some(er_protocol::FindingFix {
                existing_code: "b-new\nb-three".into(),
                improved_code: "b-fixed".into(),
                applies: true,
            })
        );
        assert_eq!(fix_of(&content, "mismatch"), Some(None));

        let mut remote = (*content).clone();
        remote.context.is_remote = true;
        let fix = fix_of(&remote, "moved").flatten();
        assert_eq!(fix.map(|fix| fix.applies), Some(false));
        Ok(())
    })
}

#[test]
fn apply_refuses_a_shifted_repeated_block() -> anyhow::Result<()> {
    with_root(|repo| {
        let at = loaded_over(repo, BLOCKS, BLOCKS_WORKING, write_brace_fix)?;
        let content = content_of(&at.handle.view(), at.key)?;
        assert_eq!(
            anchor_of(&content, "brace"),
            Some(FixAnchor::Matches),
            "{:?}",
            content.ai.state.review
        );
        let shifted = "fn z() {\n}\nfn a() {\n};\nfn b() {\n}\n";
        std::fs::write(&at.file, shifted)?;

        let refused = apply(&at, "brace").unwrap_err().to_string();

        assert!(refused.contains("line 2 changed"), "{refused}");
        assert_eq!(std::fs::read_to_string(&at.file)?, shifted);
        Ok(())
    })
}

#[test]
fn apply_carries_the_hunk_context() -> anyhow::Result<()> {
    with_root(|repo| {
        let at = loaded(repo, WORKING)?;
        let content = content_of(&at.handle.view(), at.key)?;
        let (_, edit) =
            edit_of(apply_command(&content, &[], "moved".into()).map_err(anyhow::Error::msg)?)?;
        assert_eq!(edit.before, ["b-one", "b-inserted"]);
        assert!(edit.after.is_empty(), "{:?}", edit.after);
        let (_, edit) =
            edit_of(apply_command(&content, &[], "matches".into()).map_err(anyhow::Error::msg)?)?;
        assert!(edit.before.is_empty(), "{:?}", edit.before);
        assert_eq!(edit.after, ["b-new", "b-three"]);
        Ok(())
    })
}

#[test]
fn only_a_view_of_the_working_tree_applies() -> anyhow::Result<()> {
    with_root(|repo| {
        let at = loaded(repo, WORKING)?;
        let content = content_of(&at.handle.view(), at.key)?;
        assert!(crate::finding_fix::fix_applies(&content));
        let config = er_core::config::ErConfig::default();
        for mode in [
            DiffMode::Staged,
            DiffMode::History,
            DiffMode::Branch,
            DiffMode::PrDiff,
        ] {
            let mut view = (*content).clone();
            view.tab.mode = mode;
            assert!(!crate::finding_fix::fix_applies(&view), "{mode:?}");
            assert!(crate::finding_fix::applicable_fix(&view, "matches").is_none());
            let wire = crate::annotations_resource(&view, &config).ai;
            let fix = wire
                .findings
                .iter()
                .find(|finding| finding.id == "matches")
                .and_then(|finding| finding.fix.as_ref());
            assert_eq!(fix.map(|fix| fix.applies), Some(false), "{mode:?}");
            let refused = apply_command(&view, &[], "matches".into()).unwrap_err();
            assert!(refused.contains("unstaged view"), "{mode:?}: {refused}");
        }
        assert_eq!(std::fs::read_to_string(&at.file)?, WORKING);
        Ok(())
    })
}

#[test]
fn apply_rechecks_the_live_tasks_under_its_lock() -> anyhow::Result<()> {
    with_root(|repo| {
        let at = loaded(repo, WORKING)?;
        let content = content_of(&at.handle.view(), at.key)?;
        let (ctx, edit) =
            edit_of(apply_command(&content, &[], "matches".into()).map_err(anyhow::Error::msg)?)?;
        let er_dir = ctx.er_dir.clone();

        let refused = crate::finding_fix::apply(&ctx, "matches", &edit, || {
            vec![running(crate::runs::fix::FIX_FINDINGS_COMMAND, &er_dir)]
        })
        .unwrap_err()
        .to_string();

        assert!(refused.contains("already"), "{refused}");
        assert_eq!(std::fs::read_to_string(&at.file)?, WORKING);
        Ok(())
    })
}

#[test]
fn two_concurrent_applies_never_lose_an_edit() -> anyhow::Result<()> {
    with_root(|repo| {
        let at = loaded(repo, WORKING)?;
        let content = content_of(&at.handle.view(), at.key)?;
        let edits = ["matches", "moved"].map(|id| {
            edit_of(apply_command(&content, &[], id.into()).map_err(anyhow::Error::msg)?)
                .map(|edit| (id, edit))
        });
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(2));
        let mut threads = Vec::new();
        for edit in edits {
            let (id, (ctx, edit)) = edit?;
            let barrier = std::sync::Arc::clone(&barrier);
            threads.push(std::thread::spawn(move || {
                barrier.wait();
                (
                    id,
                    crate::finding_fix::apply(&ctx, id, &edit, Vec::new).is_ok(),
                )
            }));
        }
        let landed: Vec<&str> = threads
            .into_iter()
            .filter_map(|thread| thread.join().ok())
            .filter_map(|(id, ok)| ok.then_some(id))
            .collect();

        let file = std::fs::read_to_string(&at.file)?;
        match landed.as_slice() {
            ["matches"] => assert_eq!(file, "b-fixed\nb-new\nb-three\n"),
            ["moved"] => assert_eq!(file, "b-one\nb-inserted\nb-fixed\n"),
            both => panic!("{both:?} reported success; the file is {file:?}"),
        }
        Ok(())
    })
}

#[test]
fn a_fix_whose_record_fails_reports_it_was_applied() -> anyhow::Result<()> {
    with_root(|repo| {
        let at = loaded(repo, WORKING)?;
        let content = content_of(&at.handle.view(), at.key)?;
        let (ctx, edit) =
            edit_of(apply_command(&content, &[], "matches".into()).map_err(anyhow::Error::msg)?)?;

        let error = crate::finding_fix::apply(&ctx, "gone", &edit, Vec::new)
            .unwrap_err()
            .to_string();

        assert!(error.contains("applied, but not recorded"), "{error}");
        assert_eq!(
            std::fs::read_to_string(&at.file)?,
            "b-fixed\nb-new\nb-three\n"
        );
        Ok(())
    })
}

#[test]
fn a_renamed_file_applies_at_its_working_path() -> anyhow::Result<()> {
    with_root(|repo| {
        let at = loaded(repo, WORKING)?;
        let mut content = (*content_of(&at.handle.view(), at.key)?).clone();
        let files = content
            .diff
            .files
            .iter()
            .map(|file| {
                let mut file = (**file).clone();
                if file.path == "src/b.rs" {
                    file.path = "src/renamed.rs".into();
                    file.status = er_core::status::FileStatus::Renamed("src/b.rs".into());
                }
                std::sync::Arc::new(file)
            })
            .collect();
        content.diff = std::sync::Arc::new(crate::content::DiffSection {
            revision: content.diff.revision,
            load_revision: content.diff.load_revision,
            files,
            meta: std::sync::Arc::clone(&content.diff.meta),
            expanded: content.diff.expanded.clone(),
            context: content.diff.context.clone(),
        });

        let (_, edit) =
            edit_of(apply_command(&content, &[], "matches".into()).map_err(anyhow::Error::msg)?)?;

        assert_eq!(edit.path, "src/renamed.rs");
        assert_eq!(
            crate::finding_fix::applicable_fix(&content, "matches"),
            Some(("src/renamed.rs", 1))
        );
        Ok(())
    })
}
