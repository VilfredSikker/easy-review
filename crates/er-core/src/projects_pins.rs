use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::artifact::Artifact;

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
#[schemars(description = "The app's project list, as one store artifact.")]
pub struct ProjectsFile {
    #[serde(default)]
    pub projects: Vec<ProjectRecord>,
    #[serde(default)]
    pub active_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[schemars(
    description = "One project row. Every field is optional on read so a record written by an\nolder build loads; `extra` keeps fields this build does not know."
)]
pub struct ProjectRecord {
    pub id: String,
    pub name: String,
    pub root_path: String,
    #[serde(default)]
    pub remote: Option<String>,
    #[serde(default)]
    pub dismissed_prs: Vec<u64>,
    #[serde(default)]
    #[schemars(
        description = "PR numbers the user has explicitly chosen to surface in the sidebar\neven if they don't naturally pass the author/assignee/reviewer filter."
    )]
    pub tracked_prs: Vec<u64>,
    #[serde(default)]
    #[schemars(
        description = "Names of branches the user has chosen to surface in the sidebar.\nEmpty means \"current only\"."
    )]
    pub tracked_branches: Vec<String>,
    #[serde(default)]
    #[schemars(description = "Branches hidden from the sidebar via \"Remove from view\".")]
    pub dismissed_branches: Vec<String>,
    #[serde(default)]
    #[schemars(
        description = "PRs the user has opened for review, most recent first (max 50 persisted)."
    )]
    pub recent_prs: Vec<RecentPrEntry>,
    #[serde(default)]
    #[schemars(description = "PRs the user has manually bookmarked (max 50 persisted).")]
    pub saved_prs: Vec<SavedPrEntry>,
    #[serde(default)]
    #[schemars(
        description = "Skip triage when the filtered diff exceeds this size (KB). `0` = no limit."
    )]
    pub auto_triage_max_diff_kb: u32,
    #[serde(default)]
    pub review_ignore_globs: Vec<String>,
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

impl Default for ProjectRecord {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            root_path: String::new(),
            remote: None,
            dismissed_prs: Vec::new(),
            tracked_prs: Vec::new(),
            tracked_branches: Vec::new(),
            dismissed_branches: Vec::new(),
            recent_prs: Vec::new(),
            saved_prs: Vec::new(),
            auto_triage_max_diff_kb: 0,
            review_ignore_globs: Vec::new(),
            extra: serde_json::Map::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct RecentPrEntry {
    pub number: u64,
    pub viewed_at_ms: u64,
    #[serde(default)]
    pub title: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SavedPrEntry {
    pub number: u64,
    pub saved_at_ms: u64,
    #[serde(default)]
    pub title: String,
}

impl Artifact for ProjectsFile {
    const KIND: &'static str = "projects";
    const VERSION: u32 = 1;
    const FILE: &'static str = "projects.json";
    type Slot = ();
}
