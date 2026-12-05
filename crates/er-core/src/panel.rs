use crate::artifact::Artifact;
use serde::{Deserialize, Serialize};

/// The claims a round backs with a quorum: two or more distinct reviewers
/// agreeing the claim is real.
///
/// The equality of two `Agreement`s is the whole of the free round-two
/// measurement: when the cross round leaves the same claims confirmed as
/// round one did, that round bought nothing and the panel can say so without
/// asking the arbiter again.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Agreement {
    /// Finding ids with at least two distinct backers, sorted.
    pub confirmed: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct PanelReviewer {
    pub id: String,
    pub provider_id: String,
    pub model_id: String,
    pub round1_findings: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub round1_error: Option<String>,
    pub round2_votes: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct PanelRun {
    pub version: u32,
    pub run_id: String,
    pub diff_hash: String,
    pub started_at: String,
    pub rounds: u8,
    pub reviewers: Vec<PanelReviewer>,
    pub round1_quorum: Agreement,
    pub round2_quorum: Option<Agreement>,
    pub quorum_changed: bool,
}

impl Artifact for PanelRun {
    const KIND: &'static str = "panel-run";
    const VERSION: u32 = 1;
    const FILE: &'static str = "panel-run.json";
    type Slot = ();

    fn diff_hash(&self) -> Option<&str> {
        Some(&self.diff_hash)
    }
}
