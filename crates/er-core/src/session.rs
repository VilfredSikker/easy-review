use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::artifact::Artifact;

/// Serializable session state for restoring review progress across restarts.
/// Keyed by diff hash — only restored when the diff hasn't changed.
#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct SessionState {
    /// SHA-256 hash of the diff this session was saved against
    pub diff_hash: String,

    /// Current branch name (for sanity check on restore)
    #[serde(default)]
    pub branch: String,

    /// Index of the selected file
    #[serde(default)]
    pub selected_file: usize,

    /// Current hunk index
    #[serde(default)]
    pub current_hunk: usize,

    /// Current line index within hunk (None = hunk-level)
    #[serde(default)]
    pub current_line: Option<usize>,

    /// Vertical scroll offset in diff view
    #[serde(default)]
    pub diff_scroll: u16,

    /// Horizontal scroll offset
    #[serde(default)]
    pub h_scroll: u16,

    /// Active diff viewing mode
    #[serde(default)]
    pub diff_mode: String,

    /// Active filter expression
    #[serde(default)]
    pub filter_expr: String,

    /// Filter history (most recent first)
    #[serde(default)]
    pub filter_history: Vec<String>,

    /// Whether showing only unreviewed files
    #[serde(default)]
    pub show_unreviewed_only: bool,

    /// Whether sorting by mtime
    #[serde(default)]
    pub sort_by_mtime: bool,

    /// In-progress comment draft text (empty if none)
    #[serde(default)]
    pub comment_draft: String,

    /// Comment draft target file
    #[serde(default)]
    pub comment_draft_file: String,

    /// Comment draft target hunk
    #[serde(default)]
    pub comment_draft_hunk: usize,

    /// Comment draft target line
    #[serde(default)]
    pub comment_draft_line: Option<usize>,

    /// Comment draft type ("question" or "github")
    #[serde(default)]
    pub comment_draft_type: String,

    /// Comment draft reply target, so a restored reply is still a reply.
    #[serde(default)]
    pub comment_draft_reply_to: Option<String>,

    /// Finding the draft replies to. Without it a restored finding reply would
    /// post as a public line comment.
    #[serde(default)]
    pub comment_draft_finding_ref: Option<String>,

    /// Comment being edited, so a restored edit stays an edit.
    #[serde(default)]
    pub comment_draft_edit_id: Option<String>,

    /// Review side of the draft ("LEFT" / "RIGHT").
    #[serde(default)]
    pub comment_draft_side: Option<String>,

    /// Inclusive end line of a multi-line draft.
    #[serde(default)]
    pub comment_draft_line_end: Option<usize>,

    /// Client id of the draft's GitHub post, reused by a retry.
    #[serde(default)]
    pub comment_draft_client_id: Option<String>,
}

impl Artifact for SessionState {
    const KIND: &'static str = "session";
    const VERSION: u32 = 1;
    const FILE: &'static str = "session.json";
    type Slot = ();
}

/// The reviewed marks as one envelope: path to the per-file hash it was marked at.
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
