use er_core::experts::ExpertReview;

use crate::layout::{read_found, store};
use crate::Scope;

pub fn load_expert_reviews(er_dir: &str) -> Vec<ExpertReview> {
    if er_dir.is_empty() {
        return Vec::new();
    }
    let store = store();
    let Ok(scope) = Scope::dir(er_dir) else {
        return Vec::new();
    };
    let Ok(slots) = store.list::<ExpertReview>(&scope) else {
        return Vec::new();
    };
    slots
        .into_iter()
        .filter_map(|slot| read_found::<ExpertReview>(er_dir, slot))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::root::with_test_storage_root;
    use crate::test_support::write_sidecar_json_slot;
    use crate::ExpertId;

    #[test]
    fn expert_files_are_listed_sorted_and_hidden_or_foreign_files_are_skipped() {
        let dir = tempfile::TempDir::new().unwrap();
        with_test_storage_root(dir.path(), || {
            let experts = dir.path().join("experts");
            std::fs::create_dir_all(&experts).unwrap();
            for (slot, hash) in [("security", "hash-security"), ("api", "hash-api")] {
                write_sidecar_json_slot::<ExpertReview>(
                    dir.path(),
                    ExpertId::new(slot).unwrap(),
                    serde_json::json!({"version":1,"expert_id":"x","diff_hash":hash,"files":{}}),
                );
            }
            for (name, hash) in [
                (".hidden.json", "hash-hidden"),
                ("security.prev.json", "hash-prev"),
                ("notes.txt", "hash-text"),
                (".security.json.tmp", "hash-temp"),
            ] {
                std::fs::write(
                    experts.join(name),
                    format!(r#"{{"version":1,"expert_id":"x","diff_hash":"{hash}","files":{{}}}}"#),
                )
                .unwrap();
            }

            let loaded = load_expert_reviews(dir.path().to_str().unwrap());

            let hashes: Vec<&str> = loaded
                .iter()
                .map(|expert| expert.diff_hash.as_str())
                .collect();
            assert_eq!(
                hashes,
                ["hash-api", "hash-security"],
                "only expert ids load, sorted by slot"
            );
        });
    }

    #[test]
    fn expert_file_written_by_an_agent_loads() {
        let dir = tempfile::TempDir::new().unwrap();
        with_test_storage_root(dir.path(), || {
            write_sidecar_json_slot::<ExpertReview>(
                dir.path(),
                ExpertId::new("security").unwrap(),
                serde_json::json!({"version":1,"expert_id":"security","diff_hash":"hash","summary":"lens view","files":{"a.rs":{"findings":[{"id":"1","title":"t","severity":"medium","hunk_index":0}]}}}),
            );

            let loaded = load_expert_reviews(dir.path().to_str().unwrap());

            assert_eq!(loaded.len(), 1);
            assert_eq!(loaded[0].expert_id, "security");
            assert_eq!(loaded[0].files["a.rs"].findings.len(), 1);
        });
    }
}
