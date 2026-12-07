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
