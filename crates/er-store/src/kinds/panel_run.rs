use crate::{ArtifactKey, ArtifactStore, Loaded, Scope};

pub use er_core::panel::{Agreement, PanelReviewer, PanelRun};

pub fn save(store: &ArtifactStore, scope: &Scope, record: &PanelRun) -> anyhow::Result<()> {
    let key = ArtifactKey::<PanelRun>::new(scope.clone(), ())?;
    store.write_durable(&key, record)?;
    Ok(())
}

pub fn load(store: &ArtifactStore, scope: &Scope) -> Option<PanelRun> {
    let key = ArtifactKey::<PanelRun>::new(scope.clone(), ()).ok()?;
    match store.read(&key).ok()? {
        Loaded::Found(stored) => Some(stored.value),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn record_json() -> serde_json::Value {
        json!({
            "version": 1,
            "run_id": "run-1",
            "diff_hash": "hash",
            "started_at": "t0",
            "rounds": 2,
            "reviewers": [{
                "id": "general::p-m",
                "provider_id": "p",
                "model_id": "m",
                "round1_findings": 1,
                "round2_votes": 1
            }],
            "round1_quorum": {"confirmed": []},
            "round2_quorum": {"confirmed": ["f"]},
            "quorum_changed": true
        })
    }

    #[test]
    fn panel_run_schema_requires_the_proxy() {
        let parsed: PanelRun = serde_json::from_value(record_json()).expect("the full record");
        assert!(parsed.quorum_changed);

        let mut missing = record_json();
        missing.as_object_mut().unwrap().remove("quorum_changed");
        assert!(
            serde_json::from_value::<PanelRun>(missing).is_err(),
            "a panel record without the proxy must not parse"
        );
    }

    #[test]
    fn panel_run_round_trips_through_the_store() {
        let dir = tempfile::tempdir().unwrap();
        crate::root::with_test_storage_root(dir.path(), || {
            let store = crate::layout::store();
            let scope = Scope::dir(dir.path().to_str().unwrap()).unwrap();
            let record: PanelRun = serde_json::from_value(record_json()).unwrap();
            save(&store, &scope, &record).unwrap();

            let loaded = load(&store, &scope).expect("the saved panel record");
            assert_eq!(loaded, record);
        });
    }
}
