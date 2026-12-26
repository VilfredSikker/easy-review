use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::artifact::Artifact;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TabKind {
    Working,
    LocalBranch,
    RemotePr,
    #[schemars(description = "Local clone + fetched PR ref; never runs `gh pr checkout`.")]
    LocalPr,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, JsonSchema)]
pub struct TabDescriptor {
    pub kind: TabKind,
    pub repo_root: String,
    #[serde(default)]
    pub branch: Option<String>,
    #[serde(default)]
    pub pr_owner: Option<String>,
    #[serde(default)]
    pub pr_repo: Option<String>,
    #[serde(default)]
    pub pr_number: Option<u64>,
    #[serde(default)]
    #[schemars(description = "For `LocalPr` tabs: the fetched local ref (`refs/er/pr/<n>/head`).")]
    pub pr_head_ref: Option<String>,
    #[serde(default)]
    #[schemars(description = "For `LocalPr` tabs: the resolved base ref used for the diff.")]
    pub base_ref: Option<String>,
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

impl TabDescriptor {
    pub fn workspace_key(&self) -> String {
        let remote = match (&self.pr_owner, &self.pr_repo) {
            (Some(owner), Some(repo)) => format!("{owner}/{repo}"),
            _ => String::new(),
        };
        let root = (self.kind != TabKind::RemotePr).then_some(self.repo_root.as_str());
        crate::tab_identity::workspace_key(root, &remote)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, JsonSchema)]
pub struct TabsFile {
    pub tabs: Vec<TabDescriptor>,
    #[serde(default)]
    pub active_idx: usize,
}

impl Artifact for TabsFile {
    const KIND: &'static str = "tabs";
    const VERSION: u32 = 1;
    const FILE: &'static str = "tabs.json";
    type Slot = ();
}
