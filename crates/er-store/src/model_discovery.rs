use anyhow::Result;
use er_core::model_discovery::ModelCache;
use std::path::PathBuf;

fn cache_dir() -> PathBuf {
    crate::root::storage_root().join("model-cache")
}

fn cache_path(provider_id: &str) -> PathBuf {
    let safe: String = provider_id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    cache_dir().join(format!("{safe}.json"))
}

pub fn load_cache(provider_id: &str) -> Option<ModelCache> {
    let path = cache_path(provider_id);
    let content = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&content).ok()
}

pub fn save_cache(provider_id: &str, cache: &ModelCache) -> Result<()> {
    let path = cache_path(provider_id);
    let json = serde_json::to_string_pretty(cache)?;
    crate::atomic::write_atomic(&path, json.as_bytes())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use er_core::model_discovery::DiscoveredModel;
    use tempfile::TempDir;

    fn cache() -> ModelCache {
        ModelCache {
            version: 1,
            command: vec!["agent".into(), "--list-models".into()],
            fetched_at: "2026-01-02T03:04:05Z".into(),
            fetched_at_unix: 1_767_323_045,
            models: vec![DiscoveredModel {
                id: "m1".into(),
                label: "M1".into(),
                effort_levels: vec!["low".into()],
            }],
        }
    }

    #[test]
    fn a_saved_cache_loads_back_and_its_bytes_are_the_pretty_json() {
        let tmp = TempDir::new().unwrap();
        crate::root::with_test_storage_root(tmp.path(), || {
            save_cache("cursor", &cache()).unwrap();
            let loaded = load_cache("cursor").unwrap();
            assert_eq!(loaded.command, cache().command);
            assert_eq!(loaded.models, cache().models);

            let on_disk =
                std::fs::read_to_string(tmp.path().join("model-cache/cursor.json")).unwrap();
            assert_eq!(on_disk, serde_json::to_string_pretty(&cache()).unwrap());
            assert!(on_disk.starts_with("{\n  \"version\": 1,\n  \"command\": ["));
        });
    }

    #[test]
    fn a_provider_id_with_path_characters_is_one_file_in_the_cache_directory() {
        let tmp = TempDir::new().unwrap();
        crate::root::with_test_storage_root(tmp.path(), || {
            save_cache("../evil/id", &cache()).unwrap();
            assert!(tmp.path().join("model-cache/___evil_id.json").exists());
            assert!(load_cache("../evil/id").is_some());
            assert!(load_cache("other").is_none());
        });
    }
}
