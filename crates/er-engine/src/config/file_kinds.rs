use super::path_rules;
use crate::git::{classify_path, FileKind};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct FileKindsConfig {
    #[serde(flatten)]
    pub items: BTreeMap<String, FileKindRepoConfig>,
}

#[derive(Debug, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct FileKindRepoConfig {
    #[serde(flatten)]
    rules: BTreeMap<String, String>,
    #[serde(skip)]
    kinds: std::sync::Mutex<std::collections::HashMap<String, FileKind>>,
}

impl Clone for FileKindRepoConfig {
    fn clone(&self) -> Self {
        Self::new(self.rules.clone())
    }
}

impl PartialEq for FileKindRepoConfig {
    fn eq(&self, other: &Self) -> bool {
        self.rules == other.rules
    }
}

impl Eq for FileKindRepoConfig {}

impl FileKindsConfig {
    pub fn repo(&self, repo: &str) -> Option<&FileKindRepoConfig> {
        self.items.get(repo)
    }
}

const KIND_CACHE_CAP: usize = 50_000;

impl FileKindRepoConfig {
    pub fn new(rules: BTreeMap<String, String>) -> Self {
        Self {
            rules,
            kinds: Default::default(),
        }
    }

    pub fn classify(&self, path: &str) -> FileKind {
        let mut kinds = self.kinds.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(kind) = kinds.get(path) {
            return *kind;
        }
        let kind = path_rules::matching_rule(&self.rules, path, FileKind::parse)
            .map_or_else(|| classify_path(path), |(_, kind)| kind);
        if kinds.len() >= KIND_CACHE_CAP {
            kinds.clear();
        }
        kinds.insert(path.to_string(), kind);
        kind
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rules(pairs: &[(&str, &str)]) -> FileKindRepoConfig {
        FileKindRepoConfig::new(
            pairs
                .iter()
                .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
                .collect(),
        )
    }

    #[test]
    fn no_overrides_falls_back_to_conventions() {
        let table = FileKindRepoConfig::default();
        assert_eq!(table.classify("src/lib.rs"), FileKind::Production);
        assert_eq!(table.classify("Cargo.lock"), FileKind::Generated);
    }

    #[test]
    fn override_reclassifies_project_paths() {
        let table = rules(&[("src/api/schema/**", "generated"), ("e2e/**", "test")]);
        assert_eq!(
            table.classify("src/api/schema/types.ts"),
            FileKind::Generated
        );
        assert_eq!(table.classify("e2e/login.ts"), FileKind::Test);
        assert_eq!(table.classify("src/api/client.ts"), FileKind::Production);
    }

    #[test]
    fn override_can_promote_a_convention_back_to_production() {
        let table = rules(&[("packages/cli/dist/**", "production")]);
        assert_eq!(
            table.classify("packages/cli/dist/run.js"),
            FileKind::Production
        );
        assert_eq!(
            table.classify("packages/web/dist/run.js"),
            FileKind::Generated
        );
    }

    #[test]
    fn file_type_rule_matches_basename() {
        let table = rules(&[("*.gen.ts", "generated")]);
        assert_eq!(table.classify("deep/dir/a.gen.ts"), FileKind::Generated);
    }

    #[test]
    fn unreadable_kind_falls_through_to_conventions() {
        let table = rules(&[("src/**", "genrated")]);
        assert_eq!(table.classify("src/lib.rs"), FileKind::Production);
    }

    #[test]
    fn parses_from_toml_under_repo_key() {
        let config: FileKindsConfig =
            toml::from_str("[my-service]\n\"e2e/**\" = \"test\"\n").unwrap();
        let table = config.repo("my-service").unwrap();
        assert_eq!(table.classify("e2e/a.ts"), FileKind::Test);
    }

    #[test]
    fn overrides_survive_a_config_save_round_trip() {
        let text = "[file_kinds.my-service]\n\"src/api/schema/**\" = \"generated\"\n\"*.gen.ts\" = \"generated\"\n\n[display]\ntheme = \"slate\"\n";
        let config: crate::config::ErConfig = toml::from_str(text).unwrap();
        let saved = toml::to_string_pretty(&config).unwrap();
        let reloaded: crate::config::ErConfig = toml::from_str(&saved).unwrap();
        let table = reloaded.file_kinds.repo("my-service").unwrap();
        assert_eq!(table, config.file_kinds.repo("my-service").unwrap());
        assert_eq!(table.classify("src/api/schema/a.ts"), FileKind::Generated);
        assert_eq!(table.classify("lib/x.gen.ts"), FileKind::Generated);
    }
}
