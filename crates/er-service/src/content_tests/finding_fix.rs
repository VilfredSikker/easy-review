use std::path::Path;

use er_core::dispositions::{DispositionKind, FindingDispositions};
use er_core::review::{ErReview, FixAnchor};
use er_protocol::TaskJob;
use er_store::sidecar_fixtures::write_sidecar_json;
use serde_json::json;

use super::*;
use crate::finding_fix::apply_command;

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
    let file = Path::new(repo).join("src/b.rs");
    std::fs::create_dir_all(Path::new(repo).join("src"))?;
    std::fs::write(&file, working)?;
    let handle = actor_over(git(MOVED));
    let key = TabKey::next();
    load(&handle, key, repo)?;
    let content = content_of(&handle.view(), key)?;
    let (er_dir, hash) = (&content.context.er_dir, &content.context.branch_diff_hash);
    write_fixes(Path::new(er_dir), hash);
    handle.send_and_wait_with(Command::ReloadSidecars { key }, WAIT)?;
    Ok(Loaded { handle, key, file })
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
