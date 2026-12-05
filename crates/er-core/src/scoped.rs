use crate::artifact::Artifact;
use crate::experts::ExpertFileReview;
use crate::professor::ProfessorFileReview;
use crate::review::ErFileReview;
use crate::slot::ExpertId;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct ScopedReview {
    pub version: u32,
    #[serde(default)]
    pub diff_hash: String,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub base_branch: String,
    #[serde(default)]
    pub head_branch: String,
    #[serde(default)]
    pub files: HashMap<String, ErFileReview>,
    #[serde(default)]
    pub file_hashes: HashMap<String, String>,
    #[serde(default)]
    pub scope_paths: Vec<String>,
    #[schemars(description = "The base file's `diff_hash` and `created_at` at run start.")]
    #[serde(default)]
    pub base_diff_hash: String,
    #[serde(default)]
    pub base_created_at: String,
    #[schemars(
        description = "A completed-run marker, set only by `stamp_scoped_overlay`. It tells a\nfinished run from a crash leftover; it is not a forgery guard."
    )]
    #[serde(default)]
    pub host_stamped: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct ScopedProfessorReview {
    pub version: u32,
    #[serde(default)]
    pub diff_hash: String,
    #[serde(default)]
    pub diff_scope: String,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub focus_prompt: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub files: HashMap<String, ProfessorFileReview>,
    #[serde(default)]
    pub scope_paths: Vec<String>,
    #[serde(default)]
    pub base_diff_hash: String,
    #[serde(default)]
    pub base_created_at: String,
    #[serde(default)]
    pub host_stamped: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct ScopedExpertReview {
    pub version: u32,
    pub expert_id: String,
    #[serde(default)]
    pub diff_hash: String,
    #[serde(default)]
    pub diff_scope: String,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub files: HashMap<String, ExpertFileReview>,
    #[serde(default)]
    pub scope_paths: Vec<String>,
    #[serde(default)]
    pub base_diff_hash: String,
    #[serde(default)]
    pub base_created_at: String,
    #[serde(default)]
    pub host_stamped: bool,
}

impl Artifact for ScopedReview {
    const KIND: &'static str = "scoped-general";
    const VERSION: u32 = 1;
    const FILE: &'static str = "scoped/general.json";
    type Slot = ();

    fn diff_hash(&self) -> Option<&str> {
        Some(&self.diff_hash)
    }
}

impl Artifact for ScopedProfessorReview {
    const KIND: &'static str = "scoped-professor";
    const VERSION: u32 = 1;
    const FILE: &'static str = "scoped/professor.json";
    type Slot = ();

    fn diff_hash(&self) -> Option<&str> {
        Some(&self.diff_hash)
    }
}

impl Artifact for ScopedExpertReview {
    const KIND: &'static str = "scoped-expert";
    const VERSION: u32 = 1;
    const FILE: &'static str = "scoped/experts/{slot}.json";
    type Slot = ExpertId;

    fn diff_hash(&self) -> Option<&str> {
        Some(&self.diff_hash)
    }
}
