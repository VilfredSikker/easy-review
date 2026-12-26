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
    #[schemars(
        description = "The view's whole diff when the run started. Absent when the run read all of it."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub view_diff_hash: Option<String>,
    pub accepted_at: String,
    /// Host-derived provider ids. `Finding.providers` never serializes, so the
    /// row keeps them and the projection restores them after the provenance
    /// clear.
    #[serde(default)]
    pub providers: Vec<String>,
    pub finding: Finding,
}

impl AcceptedFinding {
    pub fn raised_on(&self, diff_hash: &str) -> bool {
        self.run_diff_hash == diff_hash || self.view_diff_hash.as_deref() == Some(diff_hash)
    }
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

impl AcceptedFindings {
    pub fn remove_ids(&mut self, ids: &[String]) -> bool {
        let before = self.findings.len();
        self.findings.retain(|row| !ids.contains(&row.finding.id));
        self.findings.len() < before
    }

    pub fn set_resolved(&mut self, id: &str, resolved: bool, resolved_at: &str) -> bool {
        let mut found = false;
        for row in self.findings.iter_mut().filter(|row| row.finding.id == id) {
            found = true;
            row.finding.set_resolution(resolved, resolved_at);
        }
        found
    }
}

impl Artifact for AcceptedFindings {
    const KIND: &'static str = "accepted-findings";
    const VERSION: u32 = 1;
    const FILE: &'static str = "accepted-findings.json";
    type Slot = ();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(ids: &[&str]) -> AcceptedFindings {
        let mut accepted = AcceptedFindings::empty();
        accepted.extend(ids.iter().map(|id| {
            serde_json::from_value(serde_json::json!({
                "file": "a.rs", "run_finding_id": id, "run_id": "r", "run_diff_hash": "h",
                "accepted_at": "now", "finding": {"id": id, "severity": "low", "title": "t"},
            }))
            .unwrap()
        }));
        accepted
    }

    #[test]
    fn remove_ids_drops_only_the_named_rows() {
        let mut accepted = rows(&["a", "b", "c"]);
        assert!(accepted.remove_ids(&["a".to_string(), "c".to_string()]));
        assert!(!accepted.remove_ids(&["z".to_string()]));
        let left: Vec<_> = accepted
            .findings
            .iter()
            .map(|row| row.finding.id.as_str())
            .collect();
        assert_eq!(left, ["b"]);
    }

    #[test]
    fn set_resolved_moves_only_the_status_fields() {
        let mut accepted = rows(&["a"]);
        assert!(accepted.set_resolved("a", true, "then"));
        assert!(accepted.findings[0].finding.resolved);
        assert_eq!(accepted.findings[0].finding.resolved_at, "then");
        assert!(accepted.set_resolved("a", false, "later"));
        assert!(!accepted.findings[0].finding.resolved);
        assert!(accepted.findings[0].finding.resolved_at.is_empty());
        assert!(!accepted.set_resolved("z", true, "then"));
    }
}
