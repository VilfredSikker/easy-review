use std::path::Path;

use er_core::attach::Place;
use er_core::review::{ErReview, FixAnchor};
use er_store::sidecar_fixtures::write_sidecar_json;
use serde_json::json;

use super::*;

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

fn write_fixes(er_dir: &Path, hash: &str) {
    let row = |id: &str, line: usize, content: &str, existing: Option<&str>| {
        let mut row = json!({ "id": id, "severity": "medium", "title": id,
            "suggestion": "prose stays", "line_start": line, "line_content": content });
        if let Some(existing) = existing {
            row["existing_code"] = json!(existing);
            row["improved_code"] = json!("b-fixed");
        }
        row
    };
    write_sidecar_json::<ErReview>(
        er_dir,
        json!({
            "version": 1, "diff_hash": hash, "created_at": "t0",
            "files": { "src/b.rs": { "risk": "medium", "findings": [
                row("moved", 2, "b-new", Some("b-new\nb-three")),
                row("detached", 2, "b-vanished", Some("b-vanished")),
                row("matches", 1, "b-one", Some("b-one\nb-inserted")),
                row("mismatch", 1, "b-one", Some("b-uno")),
                row("prose", 1, "b-one", None),
            ] } }
        }),
    );
}

fn anchors(content: &crate::TabContent) -> anyhow::Result<Vec<(String, FixAnchor)>> {
    let review = content.ai.state.review.as_ref();
    let review = review.ok_or_else(|| anyhow::anyhow!("no review"))?;
    Ok(review.files["src/b.rs"]
        .findings
        .iter()
        .map(|finding| (finding.id.clone(), finding.fix_anchor))
        .collect())
}

fn expected() -> Vec<(String, FixAnchor)> {
    [
        ("moved", FixAnchor::Matches),
        ("detached", FixAnchor::Unchecked),
        ("matches", FixAnchor::Matches),
        ("mismatch", FixAnchor::Mismatch),
        ("prose", FixAnchor::NoFix),
    ]
    .map(|(id, anchor)| (id.to_string(), anchor))
    .to_vec()
}

fn assert_checked(content: &crate::TabContent) -> anyhow::Result<()> {
    assert_eq!(anchors(content)?, expected());
    let review = content.ai.state.review.as_ref();
    let findings = &review.ok_or_else(|| anyhow::anyhow!("no review"))?.files["src/b.rs"].findings;
    assert!(matches!(
        findings[0].place,
        Place::Moved { line_start: 3, .. }
    ));
    assert_eq!(findings[0].line_start, Some(2), "the stored line stays");
    assert!(findings[1].place.is_detached());
    assert!(findings.iter().all(|f| f.suggestion == "prose stays"));
    Ok(())
}

#[test]
fn reload_checks_fix_anchors() -> anyhow::Result<()> {
    with_root(|repo| {
        let handle = actor_over(git(MOVED));
        let key = TabKey::next();
        load(&handle, key, repo)?;
        let loaded = content_of(&handle.view(), key)?;
        let (er_dir, hash) = (&loaded.context.er_dir, &loaded.context.branch_diff_hash);
        write_fixes(Path::new(er_dir), hash);
        let review_path = Path::new(er_dir).join("review.json");
        let written = std::fs::read(&review_path)?;

        handle.send_and_wait_with(Command::ReloadSidecars { key }, WAIT)?;

        assert_checked(&*content_of(&handle.view(), key)?)?;
        assert_eq!(std::fs::read(&review_path)?, written, "the re-read wrote");
        Ok(())
    })
}

#[test]
fn full_load_checks_fix_anchors_at_the_reattached_line() -> anyhow::Result<()> {
    with_root(|repo| {
        let handle = actor_over(git(MOVED));
        let key = TabKey::next();
        load(&handle, key, repo)?;
        let loaded = content_of(&handle.view(), key)?;
        let (er_dir, hash) = (&loaded.context.er_dir, &loaded.context.branch_diff_hash);
        write_fixes(Path::new(er_dir), hash);

        handle.send_and_wait_with(refresh(key), WAIT)?;

        assert_checked(&*content_of(&handle.view(), key)?)
    })
}

fn write_unplaced(er_dir: &Path, hash: &str) {
    let row = |id: &str, line: usize, existing: &str| {
        json!({ "id": id, "severity": "medium", "title": id, "suggestion": "prose stays",
            "line_start": line, "line_content": "b-new",
            "existing_code": existing, "improved_code": "b-fixed" })
    };
    write_sidecar_json::<ErReview>(
        er_dir,
        json!({
            "version": 1, "diff_hash": hash, "created_at": "t0",
            "files": { "src/b.rs": { "risk": "medium", "findings": [
                row("moved", 2, "b-new\nb-three"),
                row("stored", 3, "b-new"),
                { "id": "prose", "severity": "low", "title": "prose", "line_start": 1 },
            ] } }
        }),
    );
}

fn assert_checked_in(content: &crate::TabContent, view: &str) -> anyhow::Result<()> {
    let review = content.ai.state.review.as_ref();
    let findings = &review.ok_or_else(|| anyhow::anyhow!("no review"))?.files["src/b.rs"].findings;
    let anchors: Vec<(&str, FixAnchor, Place)> = findings
        .iter()
        .map(|f| (f.id.as_str(), f.fix_anchor, f.place))
        .collect();
    let moved = Place::Moved {
        hunk_index: Some(0),
        line_start: 3,
        line_end: None,
    };
    assert_eq!(
        anchors,
        [
            ("moved", FixAnchor::Matches, moved),
            ("stored", FixAnchor::Matches, Place::Original),
            ("prose", FixAnchor::NoFix, Place::Original),
        ],
        "{view}"
    );
    assert_eq!(
        findings[0].line_start,
        Some(2),
        "{view}: the stored line stays"
    );
    Ok(())
}

fn branch_git() -> Arc<FakeGit> {
    Arc::new(
        FakeGit::default()
            .with_is_merge_in_progress(false)
            .with_current_branch(Ok("feature".to_string()))
            .with_diff_shortstat((0, 0, 0))
            .with_diff_raw(Ok(MOVED.to_string()))
            .with_diff_checkout_against_base(Ok(MOVED.to_string()))
            .with_diff_against_branch(Ok(MOVED.to_string())),
    )
}

fn history_git() -> Arc<FakeGit> {
    let commit = |hash: &str| er_git::CommitInfo {
        hash: hash.to_string(),
        short_hash: hash.to_string(),
        subject: String::new(),
        author: String::new(),
        date: String::new(),
        relative_date: String::new(),
        file_count: 0,
        adds: 0,
        dels: 0,
        is_merge: false,
        diffstat_known: false,
        er_items: Vec::new(),
    };
    Arc::new(
        FakeGit::default()
            .with_is_merge_in_progress(false)
            .with_current_branch(Ok("feature".to_string()))
            .with_diff_shortstat((0, 0, 0))
            .with_diff_raw(Ok(MOVED.to_string()))
            .with_log_range(Ok(vec![commit("c2"), commit("c1")]))
            .with_commit_shortstats(HashMap::new())
            .with_unpushed_shas(std::collections::HashSet::new())
            .with_diff_commit(Ok(MOVED.to_string())),
    )
}

#[test]
fn branch_and_history_views_check_fixes_at_the_reattached_line() -> anyhow::Result<()> {
    with_root(|repo| {
        let mut branch = working_tab(repo);
        branch.kind = TabKind::LocalBranch;
        branch.branch = Some("feature".to_string());
        let views = [
            ("branch view", branch_git(), branch, None),
            (
                "history",
                history_git(),
                working_tab(repo),
                Some(DiffMode::History),
            ),
        ];
        for (view, git, tab, mode) in views {
            let handle = actor_over(git);
            let key = TabKey::next();
            handle.send_and_wait_with(Command::LoadTab { key, tab, mode }, WAIT)?;
            let loaded = content_of(&handle.view(), key)?;
            assert_eq!(paths_of(&loaded), ["src/b.rs"], "{view}");
            let (er_dir, hash) = (&loaded.context.er_dir, &loaded.context.branch_diff_hash);
            write_unplaced(Path::new(er_dir), hash);

            handle.send_and_wait_with(Command::ReloadSidecars { key }, WAIT)?;
            assert_checked_in(&*content_of(&handle.view(), key)?, view)?;

            handle.send_and_wait_with(refresh(key), WAIT)?;
            assert_checked_in(&*content_of(&handle.view(), key)?, view)?;
        }
        Ok(())
    })
}

fn paths_of(content: &crate::TabContent) -> Vec<&str> {
    content.diff.files.iter().map(|f| f.path.as_str()).collect()
}
