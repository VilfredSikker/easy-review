//! `review_json(tab)` from the loaded AI section answers what the desktop
//! used to read from the bucket on each fetch.

use std::path::Path;

use er_core::review::ErFileReview;
use er_engine::ai::{self};
use er_engine::test_support::write_sidecar_json;
use serde_json::json;

use super::*;
use crate::review_json_resource;

/// The projection the desktop built from the bucket before the service did.
fn read_from_bucket(er_dir: &str, branch_diff_hash: &str) -> Option<String> {
    let overlay = ai::arbiter_overlay_stamp(er_dir);
    let state = ai::load_ai_state_with_arbiter(er_dir, branch_diff_hash, None, overlay.as_deref());
    let review = state.review?;
    let mut visible = review.clone();
    visible.files = review
        .files
        .iter()
        .map(|(path, file)| {
            let rows = ai::project_visible_findings(
                file.findings.iter().map(|finding| (path.as_str(), finding)),
                &state.arbiter_graded_keys,
            );
            let file = ErFileReview {
                risk: file.risk,
                risk_reason: file.risk_reason.clone(),
                summary: file.summary.clone(),
                findings: rows.into_iter().map(|(_, row)| row.clone()).collect(),
            };
            (path.clone(), file)
        })
        .collect();
    serde_json::to_string_pretty(&visible).ok()
}

/// Two producers' rows for one claim, which a kept arbiter verdict collapses,
/// a scoped overlay over `src/a.rs`, and a validation that drops `src/b.rs`'s
/// finding.
fn write_review(er_dir: &Path, hash: &str) {
    let row = |id: &str, lens: &str| {
        json!({ "id": id, "severity": "high", "title": "same claim", "line_start": 2,
            "lens": lens, "raised_by": [lens] })
    };
    write_sidecar_json::<ai::ErReview>(
        er_dir,
        json!({
            "version": 1, "diff_hash": hash, "created_at": "t0",
            "files": {
                "src/a.rs": { "risk": "medium", "findings": [
                    { "id": "a1", "severity": "medium", "title": "Old A", "line_start": 1 }
                ] },
                "src/b.rs": { "risk": "high", "findings": [
                    row("general-row", "general"), row("security-row", "security"),
                    { "id": "b1", "severity": "medium", "title": "Resolved B", "line_start": 3 }
                ] }
            }
        }),
    );
    write_sidecar_json::<ai::ScopedReview>(
        er_dir,
        json!({
            "version": 1, "diff_hash": hash, "created_at": "t1",
            "files": { "src/a.rs": { "risk": "medium", "findings": [
                { "id": "n1", "severity": "medium", "title": "New A", "line_start": 5 }
            ] } },
            "scope_paths": ["src/a.rs"],
            "base_diff_hash": hash,
            "base_created_at": "t0",
            "host_stamped": true
        }),
    );
    let resolved = ai::identity::finding_key("src/b.rs", Some(3), "Resolved B");
    write_sidecar_json::<ai::ValidationReview>(
        er_dir,
        json!({
            "version": 1, "diff_hash": hash, "review_created_at": "t0", "created_at": "t1",
            "outcomes": [{ "key": resolved, "file": "src/b.rs", "result": "resolved" }]
        }),
    );
    let claim = ai::identity::finding_key("src/b.rs", Some(2), "same claim");
    write_sidecar_json::<ai::arbiter::ArbiterReview>(
        er_dir,
        json!({
            "version": 1, "diff_hash": hash, "run_id": "run-1",
            "verdicts": [{ "id": claim, "file": "src/b.rs", "verdict": "kept",
                "confidence": "confirmed", "raised_by": ["general", "security"],
                "providers": ["provider-a"] }]
        }),
    );
}

#[test]
fn the_review_json_from_the_loaded_section_matches_the_bucket_read() -> anyhow::Result<()> {
    with_root(|repo| {
        let handle = actor_over(git(RAW));
        let key = TabKey::next();
        load(&handle, key, repo)?;
        let loaded = content_of(&handle.view(), key)?;
        assert_eq!(review_json_resource(&loaded), Ok(None), "no review yet");
        let (er_dir, hash) = (&loaded.context.er_dir, &loaded.context.branch_diff_hash);
        write_review(Path::new(er_dir), hash);
        handle.send_and_wait_with(Command::ReloadSidecars { key }, WAIT)?;
        let content = content_of(&handle.view(), key)?;

        let json = review_json_resource(&content).map_err(anyhow::Error::msg)?;
        let json = json.ok_or_else(|| anyhow::anyhow!("no review"))?;
        let old = read_from_bucket(er_dir, hash).ok_or_else(|| anyhow::anyhow!("no read"))?;
        // Parsed, since `files` is a hash map and two serialize in their own order.
        let parsed = |text: &str| serde_json::from_str::<serde_json::Value>(text);
        assert_eq!(parsed(&json)?, parsed(&old)?);
        let review: ai::ErReview = serde_json::from_str(&json)?;
        let titles = |path: &str| -> Vec<String> {
            review.files[path]
                .findings
                .iter()
                .map(|finding| finding.title.clone())
                .collect()
        };
        assert_eq!(titles("src/a.rs"), ["New A"], "the scoped overlay");
        assert_eq!(
            titles("src/b.rs"),
            ["same claim", "Resolved B"],
            "the arbiter collapses the claim's two rows"
        );
        Ok(())
    })
}
