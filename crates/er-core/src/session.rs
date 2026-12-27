use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::artifact::Artifact;

// ADR 0068
#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct SessionState {
    pub diff_hash: String,

    #[serde(default)]
    pub branch: String,

    #[serde(default)]
    pub selected_file: usize,

    #[serde(default)]
    pub current_hunk: usize,

    #[serde(default)]
    pub current_line: Option<usize>,

    #[serde(default)]
    pub diff_scroll: u16,

    #[serde(default)]
    pub h_scroll: u16,

    #[serde(default)]
    pub diff_mode: String,

    #[serde(default)]
    pub filter_expr: String,

    #[serde(default)]
    pub filter_history: Vec<String>,

    #[serde(default)]
    pub show_unreviewed_only: bool,

    #[serde(default)]
    pub sort_by_mtime: bool,

    #[serde(default)]
    pub comment_draft: String,

    #[serde(default)]
    pub comment_draft_file: String,

    #[serde(default)]
    pub comment_draft_hunk: usize,

    #[serde(default)]
    pub comment_draft_line: Option<usize>,

    #[serde(default)]
    pub comment_draft_type: String,

    #[serde(default)]
    pub comment_draft_reply_to: Option<String>,

    #[serde(default)]
    pub comment_draft_finding_ref: Option<String>,

    #[serde(default)]
    pub comment_draft_edit_id: Option<String>,

    #[serde(default)]
    pub comment_draft_side: Option<String>,

    #[serde(default)]
    pub comment_draft_line_end: Option<usize>,

    #[serde(default)]
    pub comment_draft_client_id: Option<String>,
}

impl Artifact for SessionState {
    const KIND: &'static str = "session";
    const VERSION: u32 = 1;
    const FILE: &'static str = "session.json";
    type Slot = ();
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, schemars::JsonSchema)]
pub struct ReviewedFiles {
    #[serde(default)]
    pub files: HashMap<String, String>,
}

impl Artifact for ReviewedFiles {
    const KIND: &'static str = "reviewed";
    const VERSION: u32 = 1;
    const FILE: &'static str = "reviewed.json";
    type Slot = ();
}
