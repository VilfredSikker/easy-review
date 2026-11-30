use schemars::JsonSchema;
use serde::de::DeserializeOwned;
use serde::Serialize;

use crate::slot::SlotName;

pub trait Artifact: Serialize + DeserializeOwned + JsonSchema {
    const KIND: &'static str;
    const VERSION: u32;
    const FILE: &'static str;
    type Slot: SlotName;

    fn diff_hash(&self) -> Option<&str> {
        None
    }

    fn migrate(from: u32, _raw: serde_json::Value) -> Result<serde_json::Value, MigrateError> {
        Err(MigrateError::UnsupportedVersion { found: from })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MigrateError {
    UnsupportedVersion { found: u32 },
    Failed { reason: String },
}

impl std::fmt::Display for MigrateError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnsupportedVersion { found } => {
                write!(f, "no migration from artifact version {found}")
            }
            Self::Failed { reason } => write!(f, "artifact migration failed: {reason}"),
        }
    }
}

impl std::error::Error for MigrateError {}
