use er_core::review::ErReview;

use crate::{ArtifactKey, ArtifactStore, Loaded, Scope};

fn review_key(er_dir: &str) -> Option<ArtifactKey<ErReview>> {
    let scope = Scope::dir(er_dir).ok()?;
    ArtifactKey::<ErReview>::new(scope, ()).ok()
}

fn bucket_store(er_dir: &str) -> ArtifactStore {
    ArtifactStore::new(er_dir)
}

pub fn load_review(er_dir: &str) -> Option<ErReview> {
    let key = review_key(er_dir)?;
    match bucket_store(er_dir).read(&key).ok()? {
        Loaded::Found(stored) => Some(stored.value),
        _ => None,
    }
}

pub fn review_file_exists(er_dir: &str) -> bool {
    let Some(key) = review_key(er_dir) else {
        return false;
    };
    bucket_store(er_dir).exists(&key)
}

#[cfg(test)]
mod tests {
    use super::*;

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

        let store = ArtifactStore::new(dir.path());
        let scope = Scope::dir(dir.path()).unwrap();
        let key = ArtifactKey::<ErReview>::new(scope, ()).unwrap();
        let review: ErReview = serde_json::from_value(
            serde_json::json!({"version": 1, "diff_hash": "hash", "files": {}}),
        )
        .unwrap();
        store.write(&key, &review).unwrap();
        assert!(load_review(er_dir).is_some());
        assert!(review_file_exists(er_dir));
    }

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

        let store = ArtifactStore::new(dir.path());
        let key = ArtifactKey::<ErReview>::new(Scope::dir(dir.path()).unwrap(), ()).unwrap();
        match store.read(&key).unwrap() {
            Loaded::Unreadable(crate::Unreadable::Malformed(reason)) => {
                assert!(
                    reason.contains("missing envelope"),
                    "the reason names the missing envelope: {reason}"
                );
            }
            other => panic!("expected a malformed read, got {other:?}"),
        }
    }
}
