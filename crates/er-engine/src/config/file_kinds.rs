//! `[file_kinds.<repo>]` — per-repo corrections to how a path is classified.
//!
//! [`classify_path`] knows the common conventions (lockfiles, `dist/`, `*.test.ts`)
//! but not a project's own codegen directory or e2e folder. A repo names those
//! here, keyed the same way as `[risk.<repo>]` and for the same reason:
//! there is no repo-local config (ADR 0005).
//!
//! ```toml
//! [file_kinds.my-service]
//! "src/api/schema/**" = "generated"
//! "e2e/**" = "test"
//! "scripts/**" = "production"
//! ```

pub use er_core::file_kinds::FileKindRepoConfig;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct FileKindsConfig {
    #[serde(flatten)]
    pub items: BTreeMap<String, FileKindRepoConfig>,
}

impl FileKindsConfig {
    /// The overrides declared for `repo`, if there are any.
    pub fn repo(&self, repo: &str) -> Option<&FileKindRepoConfig> {
        self.items.get(repo)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::FileKind;

    #[test]
    fn parses_from_toml_under_repo_key() {
        let config: FileKindsConfig =
            toml::from_str("[my-service]\n\"e2e/**\" = \"test\"\n").unwrap();
        let table = config.repo("my-service").unwrap();
        assert_eq!(table.classify("e2e/a.ts"), FileKind::Test);
    }

    /// The desktop rewrites the whole config on every settings save, and the
    /// overrides are hand-written, so a save must carry them through intact.
    #[test]
    fn overrides_survive_a_config_save_round_trip() {
        let text = "[file_kinds.my-service]\n\"src/api/schema/**\" = \"generated\"\n\"*.gen.ts\" = \"generated\"\n\n[display]\ntheme = \"slate\"\n";
        let config: crate::config::ErConfig = toml::from_str(text).unwrap();
        // Same serializer `save_config` uses.
        let saved = toml::to_string_pretty(&config).unwrap();
        let reloaded: crate::config::ErConfig = toml::from_str(&saved).unwrap();
        let table = reloaded.file_kinds.repo("my-service").unwrap();
        assert_eq!(table, config.file_kinds.repo("my-service").unwrap());
        assert_eq!(table.classify("src/api/schema/a.ts"), FileKind::Generated);
        assert_eq!(table.classify("lib/x.gen.ts"), FileKind::Generated);
    }
}
