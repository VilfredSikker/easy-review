use er_core::arbiter::ArbiterReview;

use crate::layout::{read_found, store};
use crate::{ArtifactKey, Loaded, Scope};

pub fn load_arbiter_review(er_dir: &str) -> Option<ArbiterReview> {
    read_found::<ArbiterReview>(er_dir, ())
}

pub fn arbiter_overlay_stamp(er_dir: &str) -> Option<Vec<u8>> {
    let scope = Scope::dir(er_dir).ok()?;
    let key = ArtifactKey::<ArbiterReview>::new(scope, ()).ok()?;
    match store().snapshot(&key).ok()? {
        Loaded::Found(stored) => Some(stored.value.bytes().to_vec()),
        _ => None,
    }
}

pub fn write_arbiter_review(er_dir: &str, review: &ArbiterReview) -> anyhow::Result<()> {
    let store = store();
    let scope = Scope::dir(er_dir)?;
    let key = ArtifactKey::<ArbiterReview>::new(scope, ())?;
    store.write(&key, review)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::root::with_test_storage_root;
    use crate::test_support::write_sidecar_json;
    use er_core::arbiter::{ArbiterRuling, ArbiterVerdict};
    use er_core::identity::finding_key;

    const HASH: &str = "diff-hash";
    const TITLE: &str = "unchecked user input";

    fn verdict(ruling: ArbiterRuling) -> ArbiterVerdict {
        ArbiterVerdict {
            id: finding_key("src/a.rs", Some(10), None, TITLE),
            file: "src/a.rs".to_string(),
            verdict: ruling,
            confidence: None,
            merged_into: None,
            rationale: "Reproduced against the diff.".to_string(),
            raised_by: Vec::new(),
            providers: Vec::new(),
            origin: None,
        }
    }

    fn arbiter(diff_hash: &str, verdicts: Vec<ArbiterVerdict>) -> ArbiterReview {
        ArbiterReview {
            version: 1,
            diff_hash: diff_hash.to_string(),
            created_at: String::new(),
            run_id: "arena-1".to_string(),
            verdicts,
        }
    }

    #[test]
    fn write_arbiter_review_writes_an_envelope() {
        let dir = tempfile::TempDir::new().unwrap();
        with_test_storage_root(dir.path(), || {
            let review = arbiter(HASH, vec![verdict(ArbiterRuling::Kept)]);

            write_arbiter_review(dir.path().to_str().unwrap(), &review).unwrap();

            let raw: serde_json::Value = serde_json::from_str(
                &std::fs::read_to_string(dir.path().join("arbiter.json")).unwrap(),
            )
            .unwrap();
            assert_eq!(raw["kind"], "arbiter");
            assert_eq!(raw["version"], <ArbiterReview as crate::Artifact>::VERSION);
            assert_eq!(raw["payload"], serde_json::to_value(&review).unwrap());
            let loaded =
                load_arbiter_review(dir.path().to_str().unwrap()).expect("the written file");
            assert_eq!(loaded.diff_hash, HASH);
            assert_eq!(loaded.verdicts.len(), 1);
        });
    }

    #[test]
    fn arbiter_file_written_by_an_agent_loads() {
        let dir = tempfile::TempDir::new().unwrap();
        with_test_storage_root(dir.path(), || {
            write_sidecar_json::<ArbiterReview>(
                dir.path(),
                serde_json::json!({"version":1,"diff_hash":"hash","verdicts":[{"id":"v1","verdict":"kept","rationale":"checked"}]}),
            );

            let loaded =
                load_arbiter_review(dir.path().to_str().unwrap()).expect("the agent's file");

            assert_eq!(loaded.diff_hash, "hash");
            assert_eq!(loaded.verdicts.len(), 1);
            assert_eq!(loaded.verdicts[0].verdict, ArbiterRuling::Kept);
        });
    }
}
