use anyhow::Result;
use er_agent::models_command::run_models_command;
use er_core::model_discovery::{
    cache_command_matches, parse_models_output, DiscoveredModel, ModelCache, CACHE_VERSION,
};
use er_store::model_discovery::{load_cache, save_cache};

pub fn discover_and_cache(provider_id: &str, command: &[String]) -> Result<Vec<DiscoveredModel>> {
    let stdout = run_models_command(command)?;
    let models = parse_models_output(&stdout);
    let now = er_core::clock::now_epoch_secs();
    let cache = ModelCache {
        version: CACHE_VERSION,
        command: command.to_vec(),
        fetched_at: er_core::clock::now_rfc3339(),
        fetched_at_unix: now,
        models: models.clone(),
    };
    save_cache(provider_id, &cache)?;
    Ok(models)
}

pub fn load_valid_cache(provider_id: &str, command: &[String]) -> Option<ModelCache> {
    let cache = load_cache(provider_id)?;
    if !cache_command_matches(&cache, command) {
        return None;
    }
    Some(cache)
}

#[cfg(test)]
mod tests {
    use super::*;
    use er_core::model_discovery::{cache_is_fresh, MODEL_CACHE_TTL};
    use tempfile::TempDir;

    #[test]
    fn cache_roundtrip_and_command_mismatch() {
        let tmp = TempDir::new().unwrap();
        er_store::root::with_test_storage_root(tmp.path(), || {
            let cmd = vec!["agent".into(), "--list-models".into()];
            let cache = ModelCache {
                version: 1,
                command: cmd.clone(),
                fetched_at: er_core::clock::now_rfc3339(),
                fetched_at_unix: er_core::clock::now_epoch_secs(),
                models: vec![DiscoveredModel {
                    id: "m1".into(),
                    label: "M1".into(),
                    ..Default::default()
                }],
            };
            save_cache("cursor", &cache).unwrap();
            let loaded = load_valid_cache("cursor", &cmd).unwrap();
            assert!(cache_is_fresh(&loaded));
            assert_eq!(loaded.models.len(), 1);

            let other = vec!["agent".into(), "--other".into()];
            assert!(load_valid_cache("cursor", &other).is_none());
        });
    }

    #[test]
    fn ttl_expired_cache_still_served_but_not_fresh() {
        let tmp = TempDir::new().unwrap();
        er_store::root::with_test_storage_root(tmp.path(), || {
            let cmd = vec!["agent".into(), "--list-models".into()];
            let expired =
                er_core::clock::now_epoch_secs().saturating_sub(MODEL_CACHE_TTL.as_secs() + 60);
            let cache = ModelCache {
                version: 1,
                command: cmd.clone(),
                fetched_at: "2020-01-01T00:00:00Z".into(),
                fetched_at_unix: expired,
                models: vec![DiscoveredModel {
                    id: "stale-m".into(),
                    label: "Stale".into(),
                    ..Default::default()
                }],
            };
            save_cache("cursor", &cache).unwrap();

            let loaded = load_valid_cache("cursor", &cmd).expect("stale cache still loadable");
            assert!(!cache_is_fresh(&loaded));
            assert_eq!(loaded.models[0].id, "stale-m");

            let no_unix = ModelCache {
                fetched_at_unix: 0,
                ..cache
            };
            assert!(!cache_is_fresh(&no_unix));
        });
    }

    #[test]
    fn discovery_parses_the_command_output_and_caches_it_for_that_command() {
        let tmp = TempDir::new().unwrap();
        er_store::root::with_test_storage_root(tmp.path(), || {
            let cmd: Vec<String> = ["sh", "-c", "printf 'm1 - Model One\\nm2 - Model Two\\n'"]
                .iter()
                .map(ToString::to_string)
                .collect();
            let models = discover_and_cache("cursor", &cmd).unwrap();
            assert_eq!(models.len(), 2);
            let cached = load_valid_cache("cursor", &cmd).unwrap();
            assert_eq!(cached.version, CACHE_VERSION);
            assert_eq!(cached.models, models);
            assert!(cache_is_fresh(&cached));
        });
    }
}
