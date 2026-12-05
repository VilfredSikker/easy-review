pub use er_core::ai_state::{
    min_trust_for, project_visible_findings, strip_diff_links, AiState, OrderedHint, PanelContent,
    ReviewFocus,
};
pub use er_core::review::{
    lenient_findings, lenient_line_anchor, lenient_risk_level, lenient_verdicts, AiResponse,
    Confidence, ErFileReview, ErReview, EvidenceItem, Finding, InlineLayers, RiskLevel,
    GENERAL_LENS,
};

fn review_key(er_dir: &str) -> Option<er_store::ArtifactKey<ErReview>> {
    let scope = er_store::Scope::dir(er_dir).ok()?;
    er_store::ArtifactKey::<ErReview>::new(scope, ()).ok()
}

/// The store handle for a bucket the caller already holds. A directory scope
/// ignores the managed root, so this one never resolves it.
fn bucket_store(er_dir: &str) -> er_store::ArtifactStore {
    er_store::ArtifactStore::new(er_dir)
}

pub fn load_review(er_dir: &str) -> Option<ErReview> {
    let key = review_key(er_dir)?;
    match bucket_store(er_dir).read(&key).ok()? {
        er_store::Loaded::Found(stored) => Some(stored.value),
        _ => None,
    }
}

pub fn review_file_exists(er_dir: &str) -> bool {
    let Some(key) = review_key(er_dir) else {
        return false;
    };
    bucket_store(er_dir).exists(&key)
}

pub use er_core::checklist::{ChecklistItem, ErChecklist, ErOrder, OrderEntry, OrderGroup};
pub use er_core::tour::{ErTour, TourFile, TourPillar, TourRelatedFile};

#[cfg(test)]
mod tests {
    use super::*;

    /// The two desktop loaders disagree on a malformed file by design: the
    /// batch validate target exists, but there is no review to load. This test
    /// deliberately runs with no storage-root override, so the store guard
    /// proves neither helper resolves the managed root on its own.
    #[test]
    fn load_review_and_review_file_exists_treat_a_malformed_file_differently() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("review.json"), b"not json").unwrap();
        let er_dir = dir.path().to_str().unwrap();
        assert!(
            review_file_exists(er_dir),
            "the batch validate target still exists"
        );
        assert!(load_review(er_dir).is_none(), "there is no review to load");

        let store = er_store::ArtifactStore::new(dir.path());
        let scope = er_store::Scope::dir(dir.path()).unwrap();
        let key = er_store::ArtifactKey::<ErReview>::new(scope, ()).unwrap();
        let review: ErReview = serde_json::from_value(
            serde_json::json!({"version": 1, "diff_hash": "hash", "files": {}}),
        )
        .unwrap();
        store.write(&key, &review).unwrap();
        assert!(load_review(er_dir).is_some());
        assert!(review_file_exists(er_dir));
    }

    /// A pre-1.0 payload or a direct agent write has no envelope. It stays on
    /// disk (so it can be inspected or replaced) but never reads as a review.
    #[test]
    fn a_bare_review_on_disk_reads_as_unreadable() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("review.json"),
            br#"{"version":1,"diff_hash":"hash","files":{}}"#,
        )
        .unwrap();
        let er_dir = dir.path().to_str().unwrap();
        assert!(review_file_exists(er_dir));
        assert!(load_review(er_dir).is_none());

        let store = er_store::ArtifactStore::new(dir.path());
        let key =
            er_store::ArtifactKey::<ErReview>::new(er_store::Scope::dir(dir.path()).unwrap(), ())
                .unwrap();
        match store.read(&key).unwrap() {
            er_store::Loaded::Unreadable(er_store::Unreadable::Malformed(reason)) => {
                assert!(
                    reason.contains("missing envelope"),
                    "the reason names the missing envelope: {reason}"
                );
            }
            other => panic!("expected a malformed read, got {other:?}"),
        }
    }
}
