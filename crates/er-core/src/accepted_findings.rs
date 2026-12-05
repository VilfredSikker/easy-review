use crate::artifact::Artifact;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::review::Finding;

/// One finding the user accepted from an arena run.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct AcceptedFinding {
    /// The review file the row belongs to; `Finding` carries no path.
    pub file: String,
    /// The run finding id (`kept`), for the run's own accept bookkeeping.
    pub run_finding_id: String,
    pub run_id: String,
    pub run_diff_hash: String,
    pub accepted_at: String,
    /// Host-derived provider ids. `Finding.providers` never serializes, so the
    /// row keeps them and the projection restores them after the provenance
    /// clear.
    #[serde(default)]
    pub providers: Vec<String>,
    pub finding: Finding,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[schemars(description = "The bucket's accepted findings, in acceptance order.")]
pub struct AcceptedFindings {
    pub version: u32,
    #[serde(default)]
    pub findings: Vec<AcceptedFinding>,
}

impl AcceptedFindings {
    pub fn empty() -> Self {
        Self {
            version: Self::VERSION,
            findings: Vec::new(),
        }
    }

    pub fn extend(&mut self, rows: impl IntoIterator<Item = AcceptedFinding>) {
        for row in rows {
            match self
                .findings
                .iter()
                .position(|existing| existing.finding.id == row.finding.id)
            {
                Some(index) => self.findings[index] = row,
                None => self.findings.push(row),
            }
        }
    }
}

impl Artifact for AcceptedFindings {
    const KIND: &'static str = "accepted-findings";
    const VERSION: u32 = 1;
    const FILE: &'static str = "accepted-findings.json";
    type Slot = ();
}
