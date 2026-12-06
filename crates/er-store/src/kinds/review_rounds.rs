use crate::{ArtifactKey, Scope, StoreError, UpdateError, DEFAULT_LOCK_TIMEOUT};

pub use er_core::review_rounds::ReviewRounds;

pub fn load_review_rounds(er_dir: &str) -> Option<ReviewRounds> {
    crate::layout::read_found::<ReviewRounds>(er_dir, ())
}

pub fn update_review_rounds(
    er_dir: &str,
    edit: impl FnOnce(&mut ReviewRounds),
) -> Result<(), StoreError> {
    let key = ArtifactKey::<ReviewRounds>::new(Scope::dir(er_dir)?, ())?;
    crate::layout::store()
        .update(&key, DEFAULT_LOCK_TIMEOUT, |current| {
            let mut rounds = current.unwrap_or_default();
            edit(&mut rounds);
            Ok::<_, std::convert::Infallible>(rounds)
        })
        .map(|_| ())
        .map_err(|error| match error {
            UpdateError::Store(error) => error,
            UpdateError::Apply(never) => match never {},
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use er_core::review_rounds::{mark_promoted, ReviewRound};

    fn promoted(er_dir: &str) {
        let finding: er_core::review::Finding = serde_json::from_value(serde_json::json!({
            "id": "f-1", "severity": "high", "title": "claim"
        }))
        .unwrap();
        update_review_rounds(er_dir, |rounds| {
            rounds.rounds.push(ReviewRound {
                n: 1,
                started_at: "2026-12-01T00:00:00Z".to_string(),
                ..ReviewRound::default()
            });
            mark_promoted(rounds, "src/a.rs", &finding, "2026-12-02T00:00:00Z");
        })
        .unwrap();
    }

    #[test]
    fn update_creates_then_edits_the_record() {
        let dir = tempfile::tempdir().unwrap();
        crate::root::with_test_storage_root(dir.path(), || {
            let er_dir = dir.path().join("bucket");
            std::fs::create_dir_all(&er_dir).unwrap();
            let er_dir = er_dir.to_str().unwrap();
            assert!(load_review_rounds(er_dir).is_none());
            promoted(er_dir);
            promoted(er_dir);
            let held = load_review_rounds(er_dir).expect("the record");
            assert_eq!(held.rounds.len(), 2);
            assert_eq!(held.ledger.len(), 1);
        });
    }

    #[test]
    fn review_rounds_survive_cleanup_review_artifacts() {
        let dir = tempfile::tempdir().unwrap();
        crate::root::with_test_storage_root(dir.path(), || {
            let er_dir = dir.path().join("bucket");
            std::fs::create_dir_all(&er_dir).unwrap();
            let er_dir = er_dir.to_str().unwrap();
            promoted(er_dir);
            crate::test_support::write_sidecar_json::<er_core::review::ErReview>(
                std::path::Path::new(er_dir),
                serde_json::json!({"version": 1, "diff_hash": "h", "files": {}}),
            );
            assert!(crate::layout::read_found::<er_core::review::ErReview>(er_dir, ()).is_some());
            super::super::review_cleanup::cleanup_review_artifacts(er_dir).unwrap();
            assert!(crate::layout::read_found::<er_core::review::ErReview>(er_dir, ()).is_none());
            assert_eq!(load_review_rounds(er_dir).map(|r| r.ledger.len()), Some(1));
        });
    }
}
