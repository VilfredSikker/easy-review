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
#[schemars(description = "One reviewer's part in the panel.")]
pub struct PanelReviewer {
    #[schemars(description = "The arena's reviewer id (`general::provider-model`).")]
    pub id: String,
    pub provider_id: String,
    pub model_id: String,
    #[schemars(description = "Distinct findings the reviewer proposed in round 1.")]
    pub round1_findings: usize,
    #[schemars(description = "Why round 1 failed, when it did.")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub round1_error: Option<String>,
    #[schemars(description = "Ballots the reviewer cast in the first cross round.")]
    pub round2_votes: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[schemars(description = "The durable result of one panel run.")]
pub struct PanelRun {
    pub version: u32,
    #[schemars(description = "The arena run whose reviewer stage this record describes.")]
    pub run_id: String,
    pub diff_hash: String,
    pub started_at: String,
    #[schemars(description = "Rounds the panel actually ran.")]
    pub rounds: u8,
    pub reviewers: Vec<PanelReviewer>,
    #[schemars(description = "`quorum()` over the round-1 proposals.")]
    pub round1_quorum: Agreement,
    #[schemars(
        description = "`quorum()` over the first cross round's ballots; `None` when the panel\nran a single round."
    )]
    pub round2_quorum: Option<Agreement>,
    #[schemars(
        description = "Whether round two changed the quorum outcome. The field is required:\na record that lost it cannot answer the question it exists for."
    )]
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
