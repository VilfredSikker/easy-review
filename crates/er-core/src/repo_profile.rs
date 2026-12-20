use crate::artifact::Artifact;
use schemars::JsonSchema;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize};
use sha2::{Digest, Sha256};

mod detect;
mod manifests;
mod staleness;

pub use detect::{assemble, classify, plan_scan, ProfileFile, ScanPlan};
pub use manifests::ManifestKind;
pub use staleness::{setup_staleness, SetupStaleness, StaleFiles};

pub const MAX_DEPTH: usize = 8;
pub const MAX_FILE_BYTES: u64 = 256 * 1024;
pub const MAX_MANIFESTS: usize = 200;
pub const MAX_INSTRUCTION_FILES: usize = 1000;
pub const MAX_COMMANDS: usize = 40;
pub const TREE_LISTING_MAX_BYTES: usize = 32 * 1024 * 1024;

type Extra = serde_json::Map<String, serde_json::Value>;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum InstructionKind {
    Review,
    Claude,
    Agents,
    Context,
    Adr,
    CursorRule,
    #[serde(untagged)]
    Unknown(serde_json::Value),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct InstructionFile {
    pub path: String,
    pub kind: InstructionKind,
    pub hash: String,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ProfileCommand {
    pub command: String,
    pub source: String,
    #[serde(flatten)]
    pub extra: Extra,
}

impl ProfileCommand {
    pub fn new(command: impl Into<String>, source: impl Into<String>) -> Self {
        Self {
            command: command.into(),
            source: source.into(),
            extra: Extra::new(),
        }
    }

    fn same(&self, other: &ProfileCommand) -> bool {
        self.command == other.command && self.source == other.source
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RepoProfile {
    pub repo: String,
    #[serde(default, deserialize_with = "lenient_list")]
    pub languages: Vec<String>,
    #[serde(default, deserialize_with = "lenient_list")]
    pub frameworks: Vec<String>,
    #[serde(default, deserialize_with = "lenient_list")]
    pub build_commands: Vec<ProfileCommand>,
    #[serde(default, deserialize_with = "lenient_list")]
    pub test_commands: Vec<ProfileCommand>,
    #[serde(default, deserialize_with = "lenient_list")]
    pub instruction_files: Vec<InstructionFile>,
    #[serde(flatten)]
    pub extra: Extra,
}

impl Artifact for RepoProfile {
    const KIND: &'static str = "repo-profile";
    const VERSION: u32 = 1;
    const FILE: &'static str = "repo-profile.json";
    type Slot = ();
}

impl RepoProfile {
    pub fn keep_unknown_from(&mut self, held: &RepoProfile) {
        merge_extra(&mut self.extra, &held.extra);
        for file in &mut self.instruction_files {
            if let Some(old) = held.instruction_files.iter().find(|o| o.path == file.path) {
                merge_extra(&mut file.extra, &old.extra);
            }
        }
        for (new, old) in [
            (&mut self.build_commands, &held.build_commands),
            (&mut self.test_commands, &held.test_commands),
        ] {
            for command in new.iter_mut() {
                if let Some(prior) = old.iter().find(|o| o.same(command)) {
                    merge_extra(&mut command.extra, &prior.extra);
                }
            }
        }
    }
}

fn merge_extra(into: &mut Extra, from: &Extra) {
    for (key, value) in from {
        into.entry(key.clone()).or_insert_with(|| value.clone());
    }
}

pub fn content_hash(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn lenient_list<'de, D, T>(deserializer: D) -> Result<Vec<T>, D::Error>
where
    D: Deserializer<'de>,
    T: DeserializeOwned,
{
    let raw = Vec::<serde_json::Value>::deserialize(deserializer)?;
    Ok(raw
        .into_iter()
        .filter_map(|value| serde_json::from_value(value).ok())
        .collect())
}

#[cfg(test)]
mod tests;
