//! The review the annotations resources show: the projection that
//! copies as JSON, and the one revision a bucket holds.

#[derive(Debug, Clone, serde::Serialize)]
pub(super) struct ReviewRevisionSummary {
    pub(super) revision_id: String,
    pub(super) created_at: String,
    pub(super) scope: String,
    pub(super) diff_hash: String,
    pub(super) active: bool,
    pub(super) agents: Vec<String>,
}

/// The one revision a bucket with a review holds; none without one.
pub(super) fn review_revisions(
    repo_root: &str,
    er_dir: &str,
    branch_diff_hash: &str,
) -> Vec<ReviewRevisionSummary> {
    if repo_root.is_empty() || !er_service::front_end::ai::review_file_exists(er_dir) {
        return Vec::new();
    }
    vec![ReviewRevisionSummary {
        revision_id: "current".to_string(),
        created_at: String::new(),
        scope: String::new(),
        diff_hash: branch_diff_hash.to_string(),
        active: true,
        agents: vec!["claude".to_string()],
    }]
}

/// [`projected_review_json`], with none for a bucket that holds no review.
pub(super) fn review_projection(
    er_dir: &str,
    branch_diff_hash: &str,
    branch_scope: Option<&str>,
) -> Result<Option<String>, String> {
    let overlay = er_service::front_end::ai::arbiter_overlay_stamp(er_dir);
    let ai = er_service::front_end::ai::load_ai_state_with_arbiter(
        er_dir,
        branch_diff_hash,
        branch_scope,
        overlay.as_deref(),
    );
    let Some(review) = ai.review else {
        return Ok(None);
    };
    // Collapse the duplicate rows the display hides, so the copy matches what
    // the reviewer sees; active, resolved and dropped rows all stay.
    let mut visible = review.clone();
    visible.files = review
        .files
        .iter()
        .map(|(path, file)| {
            let rows = er_service::front_end::ai::project_visible_findings(
                file.findings.iter().map(|finding| (path.as_str(), finding)),
                &ai.arbiter_graded_keys,
            );
            (
                path.clone(),
                er_service::front_end::ai::ErFileReview {
                    risk: file.risk,
                    risk_reason: file.risk_reason.clone(),
                    summary: file.summary.clone(),
                    findings: rows
                        .into_iter()
                        .map(|(_, finding)| finding.clone())
                        .collect(),
                },
            )
        })
        .collect();
    serde_json::to_string_pretty(&visible)
        .map(Some)
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::review_projection;

    #[test]
    fn read_review_json_returns_the_projection() {
        let dir = tempfile::tempdir().unwrap();
        er_engine::storage::with_test_storage_root(dir.path(), || {
            let bucket = dir.path().join("bucket");
            er_engine::test_support::write_sidecar_json::<er_engine::ai::ErReview>(
                &bucket,
                serde_json::json!({
                    "version": 1, "diff_hash": "hash", "created_at": "t0",
                    "files": { "src/a.rs": { "risk": "medium", "findings": [
                        { "id": "a1", "severity": "medium", "title": "Old A", "line_start": 1 }
                    ] },
                    "src/b.rs": { "risk": "medium", "findings": [
                        { "id": "b1", "severity": "medium", "title": "Resolved B", "line_start": 2 }
                    ] }
                }
                }),
            );
            er_engine::test_support::write_sidecar_json::<er_engine::ai::ScopedReview>(
                &bucket,
                serde_json::json!({
                    "version": 1, "diff_hash": "hash", "created_at": "t1",
                    "files": { "src/a.rs": { "risk": "medium", "findings": [
                        { "id": "n1", "severity": "medium", "title": "New A", "line_start": 5 }
                    ] } },
                    "scope_paths": ["src/a.rs"],
                    "base_diff_hash": "hash",
                    "base_created_at": "t0",
                    "host_stamped": true
                }),
            );
            let key = er_engine::ai::identity::finding_key("src/b.rs", Some(2), "Resolved B");
            er_engine::test_support::write_sidecar_json::<er_engine::ai::ValidationReview>(
                &bucket,
                serde_json::json!({
                    "version": 1, "diff_hash": "hash", "review_created_at": "t0",
                    "created_at": "t1",
                    "outcomes": [{ "key": key, "file": "src/b.rs", "result": "resolved" }]
                }),
            );

            let er_dir = bucket.to_string_lossy().to_string();
            let json = review_projection(&er_dir, "hash", None).unwrap().unwrap();
            let review: er_engine::ai::ErReview = serde_json::from_str(&json).unwrap();
            let a_titles: Vec<&str> = review.files["src/a.rs"]
                .findings
                .iter()
                .map(|finding| finding.title.as_str())
                .collect();
            assert_eq!(a_titles, ["New A"], "the overlay replaced its path");
            assert_eq!(
                review.files["src/b.rs"].findings[0].confidence,
                er_engine::ai::Confidence::Dropped,
                "the validation was applied"
            );
        });
    }
}
