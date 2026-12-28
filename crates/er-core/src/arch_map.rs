use crate::agent_text;
use crate::arch::{ArchFacts, FORMAT};
use crate::artifact::Artifact;
use crate::knowledge::is_commit;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::fmt;

pub const MAX_RUNS: usize = 4;
pub const MAX_CACHE_BYTES: usize = 9_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ArchSource {
    Extract,
    Import,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ArchRun {
    pub commit: String,
    pub extractor: String,
    pub source: ArchSource,
    pub at: String,
    pub warnings: usize,
    pub map: String,
}

// ADR 0158
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ArchMapCache {
    pub repo: String,
    #[serde(default)]
    pub runs: Vec<ArchRun>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Artifact for ArchMapCache {
    const KIND: &'static str = "arch-map";
    const VERSION: u32 = 1;
    const FILE: &'static str = "arch-map.json";
    type Slot = ();
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArchMapError {
    Json(String),
    Format,
    NoCommit,
    NoExtractor,
    WrongCommit { expected: String, found: String },
}

impl fmt::Display for ArchMapError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Json(reason) => write!(f, "the map is not JSON: {reason}"),
            Self::Format => write!(f, "the map is not a {FORMAT} file from er-arch-extract"),
            Self::NoCommit => write!(f, "the map names no commit"),
            Self::NoExtractor => write!(f, "the map names no extractor"),
            Self::WrongCommit { expected, found } => write!(
                f,
                "the map is of commit {}, not {}",
                agent_text::shown(found),
                agent_text::shown(expected)
            ),
        }
    }
}

impl std::error::Error for ArchMapError {}

impl ArchRun {
    pub fn parse(text: &str, source: ArchSource, at: String) -> Result<Self, ArchMapError> {
        ArchFacts::parse(text).map_err(|error| match error {
            crate::arch::ArchError::Json(reason) => ArchMapError::Json(reason),
            crate::arch::ArchError::Format => ArchMapError::Format,
        })?;
        let map: Value =
            serde_json::from_str(text).map_err(|error| ArchMapError::Json(error.to_string()))?;
        if map.get("format").and_then(Value::as_str) != Some(FORMAT) {
            return Err(ArchMapError::Format);
        }
        let commit = map
            .pointer("/repo/commit")
            .and_then(Value::as_str)
            .filter(|commit| is_commit(commit))
            .ok_or(ArchMapError::NoCommit)?
            .to_string();
        let extractor = map
            .pointer("/extractor/sha")
            .and_then(Value::as_str)
            .and_then(|sha| agent_text::item_id(sha).ok())
            .ok_or(ArchMapError::NoExtractor)?
            .to_string();
        let warnings = map
            .get("warnings")
            .and_then(Value::as_array)
            .map_or(0, Vec::len);
        Ok(Self {
            commit,
            extractor,
            source,
            at,
            warnings,
            map: map.to_string(),
        })
    }

    pub fn expect_commit(self, commit: &str) -> Result<Self, ArchMapError> {
        if self.commit == commit {
            Ok(self)
        } else {
            Err(ArchMapError::WrongCommit {
                expected: commit.to_string(),
                found: self.commit,
            })
        }
    }
}

impl ArchMapCache {
    pub fn empty(repo: impl Into<String>) -> Self {
        Self {
            repo: repo.into(),
            runs: Vec::new(),
            extra: Map::new(),
        }
    }

    pub fn find(&self, commit: &str, extractor: &str) -> Option<&ArchRun> {
        self.runs
            .iter()
            .find(|run| run.commit == commit && run.extractor == extractor)
    }

    pub fn latest(&self) -> Option<&ArchRun> {
        self.runs.first()
    }

    pub fn put(&mut self, run: ArchRun) {
        self.runs
            .retain(|held| !(held.commit == run.commit && held.extractor == run.extractor));
        self.runs.insert(0, run);
        self.runs.truncate(MAX_RUNS);
        while self.runs.len() > 1 && self.stored_bytes() > MAX_CACHE_BYTES {
            self.runs.pop();
        }
    }

    pub fn stored_bytes(&self) -> usize {
        let mut counter = ByteCount(0);
        if serde_json::to_writer_pretty(&mut counter, self).is_err() {
            return usize::MAX;
        }
        counter.0
    }
}

struct ByteCount(usize);

impl std::io::Write for ByteCount {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0 += bytes.len();
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests;
