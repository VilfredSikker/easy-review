//! ADR 0142

use std::collections::{HashMap, HashSet};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::accepted_findings::{AcceptedFinding, AcceptedFindings};
use crate::ai_state::AiState;
use crate::artifact::Artifact;
use crate::diff::parse::parse_diff;
use crate::finding_context::{anchor_at, AnchorText};
use crate::place::{DetachReason, Place};
use crate::review::{CheckedLine, Confidence, EvidenceItem, Finding};
use crate::validation::ValidationResult;

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct AcceptedPatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suggestion: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confidence: Option<Confidence>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evidence: Option<Vec<EvidenceItem>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct AcceptedOutcome {
    #[schemars(description = "The accepted row's finding id.")]
    pub id: String,
    #[schemars(
        description = "The acceptance this outcome is for; a row accepted again starts without one."
    )]
    pub accepted_at: String,
    pub file: String,
    #[schemars(description = "The diff the row was checked against.")]
    pub diff_hash: String,
    #[serde(default)]
    pub checked_at: String,
    pub result: ValidationResult,
    #[serde(default)]
    pub patch: AcceptedPatch,
    #[schemars(
        description = "When the patched confidence was set, if an earlier check than this one set it."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confidence_at: Option<String>,
    #[schemars(description = "The code the row is about now, stamped by the host.")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor: Option<AnchorText>,
}

impl AcceptedPatch {
    pub fn is_empty(&self) -> bool {
        self.description.is_none()
            && self.suggestion.is_none()
            && self.confidence.is_none()
            && self.evidence.is_none()
    }

    fn over(self, earlier: Option<&Self>) -> Self {
        let Some(earlier) = earlier.cloned() else {
            return self;
        };
        Self {
            description: self.description.or(earlier.description),
            suggestion: self.suggestion.or(earlier.suggestion),
            confidence: self.confidence.or(earlier.confidence),
            evidence: self.evidence.or(earlier.evidence),
        }
    }
}

impl AcceptedOutcome {
    fn is_for(&self, row: &AcceptedFinding) -> bool {
        self.id == row.finding.id && self.accepted_at == row.accepted_at
    }

    pub fn is_resolved(&self) -> bool {
        self.result == ValidationResult::Resolved
    }

    pub fn graded_at(&self) -> &str {
        self.confidence_at.as_deref().unwrap_or(&self.checked_at)
    }

    pub fn apply(&self, finding: &mut Finding, current_diff_hash: &str) {
        if self.is_resolved() {
            finding.confidence = Confidence::Dropped;
            return;
        }
        if let Some(confidence) = self.patch.confidence {
            finding.confidence = confidence;
        }
        if let Some(description) = &self.patch.description {
            finding.description.clone_from(description);
        }
        if let Some(suggestion) = &self.patch.suggestion {
            finding.suggestion.clone_from(suggestion);
        }
        if let Some(evidence) = &self.patch.evidence {
            finding.evidence.clone_from(evidence);
        }
        if let Some(anchor) = &self.anchor {
            finding.line_content.clone_from(&anchor.line_content);
            finding.context_before.clone_from(&anchor.context_before);
            finding.context_after.clone_from(&anchor.context_after);
            finding.checked_line = Some(CheckedLine {
                line: anchor.line_start,
                exact: self.result == ValidationResult::Shifted
                    && self.diff_hash == current_diff_hash,
            });
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
#[schemars(
    description = "What re-checking the accepted findings found. Only er writes it; the accepted rows stay as accepted."
)]
pub struct AcceptedValidation {
    pub version: u32,
    #[serde(default)]
    pub outcomes: Vec<AcceptedOutcome>,
}

impl Artifact for AcceptedValidation {
    const KIND: &'static str = "accepted-validation";
    const VERSION: u32 = 1;
    const FILE: &'static str = "accepted-validation.json";
    type Slot = ();
}

pub fn outcome_for<'a>(
    outcomes: &'a [AcceptedOutcome],
    row: &AcceptedFinding,
) -> Option<&'a AcceptedOutcome> {
    outcomes.iter().find(|outcome| outcome.is_for(row))
}

#[derive(Debug, Clone, Deserialize)]
pub struct AcceptedValidationDraft {
    pub version: u32,
    #[serde(default)]
    pub diff_hash: String,
    #[serde(deserialize_with = "crate::validation::lenient_outcomes")]
    pub outcomes: Vec<DraftOutcome>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct DraftOutcome {
    pub id: String,
    pub accepted_at: String,
    pub result: ValidationResult,
    #[serde(default)]
    pub line_start: Option<usize>,
    #[serde(default, deserialize_with = "lenient_patch")]
    pub patch: AcceptedPatch,
}

fn lenient_patch<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<AcceptedPatch, D::Error> {
    fn field<T: serde::de::DeserializeOwned>(patch: &serde_json::Value, name: &str) -> Option<T> {
        serde_json::from_value(patch.get(name)?.clone()).ok()
    }
    let patch = serde_json::Value::deserialize(deserializer)?;
    Ok(AcceptedPatch {
        description: field(&patch, "description"),
        suggestion: field(&patch, "suggestion"),
        confidence: field(&patch, "confidence"),
        evidence: field(&patch, "evidence"),
    })
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RecheckTally {
    pub resolved: usize,
    pub persists: usize,
    pub reanchored: usize,
    pub unplaced: usize,
    pub unanswered: usize,
}

pub const ASKED_FILE: &str = "accepted-to-check.json";

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct AskedRow {
    pub id: String,
    pub accepted_at: String,
}

impl AcceptedValidationDraft {
    pub fn only_asked(&mut self, asked: &[AskedRow]) -> usize {
        let mut open: HashSet<AskedRow> = asked.iter().cloned().collect();
        self.outcomes.retain(|outcome| {
            open.remove(&AskedRow {
                id: outcome.id.clone(),
                accepted_at: outcome.accepted_at.clone(),
            })
        });
        open.len()
    }
}

const TALLY_PREFIX: &str = "Accepted findings re-checked:";

pub fn tally_in(summary: &str) -> Option<&str> {
    summary
        .lines()
        .rev()
        .find(|line| line.starts_with(TALLY_PREFIX))
}

pub fn without_tally(summary: &str) -> String {
    summary
        .split_inclusive('\n')
        .filter(|line| !line.starts_with(TALLY_PREFIX))
        .collect()
}

pub fn with_tally(summary: &str, tally: &str) -> String {
    match without_tally(summary).trim_end() {
        "" => format!("{tally}\n"),
        kept => format!("{kept}\n\n{tally}\n"),
    }
}

impl RecheckTally {
    pub fn answered(self) -> usize {
        self.resolved + self.persists + self.reanchored + self.unplaced
    }

    pub fn line(self) -> String {
        let mut line = format!(
            "{TALLY_PREFIX} {} resolved, {} still apply, {} re-anchored",
            self.resolved, self.persists, self.reanchored
        );
        if self.unplaced > 0 {
            line.push_str(&format!(
                ", {} not placed (the named line is not in the diff)",
                self.unplaced
            ));
        }
        if self.unanswered > 0 {
            line.push_str(&format!(", {} not answered", self.unanswered));
        }
        line.push('.');
        line
    }
}

pub fn merge_draft(
    held: Vec<AcceptedOutcome>,
    draft: AcceptedValidationDraft,
    accepted: &AcceptedFindings,
    raw_diff: &str,
    now: &str,
) -> (AcceptedValidation, RecheckTally) {
    let files = parse_diff(raw_diff);
    let mut tally = RecheckTally::default();
    let mut outcomes: Vec<AcceptedOutcome> = held
        .into_iter()
        .filter(|outcome| accepted.findings.iter().any(|row| outcome.is_for(row)))
        .collect();
    for checked in draft.outcomes {
        let Some(row) = accepted
            .findings
            .iter()
            .find(|row| checked.id == row.finding.id && checked.accepted_at == row.accepted_at)
        else {
            continue;
        };
        let earlier = outcomes.iter().find(|outcome| outcome.is_for(row));
        let anchor = match checked.result {
            ValidationResult::Resolved => {
                tally.resolved += 1;
                None
            }
            ValidationResult::Persists => {
                tally.persists += 1;
                earlier.and_then(|outcome| outcome.anchor.clone())
            }
            ValidationResult::Shifted => {
                let stamped = checked.line_start.and_then(|line| {
                    let path = crate::attach::placed_path(&files, &row.file)?;
                    let file = files.iter().find(|file| file.path == path)?;
                    anchor_at(file, line)
                });
                if stamped.is_none() {
                    tally.unplaced += 1;
                    continue;
                }
                tally.reanchored += 1;
                stamped
            }
        };
        let confidence_at = earlier
            .filter(|_| checked.patch.confidence.is_none())
            .filter(|outcome| outcome.patch.confidence.is_some())
            .map(|outcome| outcome.graded_at().to_string());
        let outcome = AcceptedOutcome {
            confidence_at,
            id: checked.id,
            accepted_at: checked.accepted_at,
            file: row.file.clone(),
            diff_hash: draft.diff_hash.clone(),
            checked_at: now.to_string(),
            result: checked.result,
            patch: checked.patch.over(earlier.map(|outcome| &outcome.patch)),
            anchor,
        };
        match outcomes.iter_mut().find(|held| held.is_for(row)) {
            Some(held) => *held = outcome,
            None => outcomes.push(outcome),
        }
    }
    let merged = AcceptedValidation {
        version: AcceptedValidation::VERSION,
        outcomes,
    };
    (merged, tally)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowToCheck {
    pub id: String,
    pub accepted_at: String,
    pub file: String,
    pub line: Option<usize>,
    pub title: String,
    pub place: String,
}

fn place_label(finding: &Finding) -> String {
    match finding.place {
        Place::Original => "in place".to_string(),
        Place::Moved { line_start, .. } => format!("moved to line {line_start}"),
        Place::OutsideHunks { line_start } => format!("line {line_start}, outside the diff"),
        Place::Unverified => "unverified".to_string(),
        Place::Detached { reason } => match reason {
            DetachReason::FileLeftDiff => "lost: the file left the diff".to_string(),
            DetachReason::LineGone => "lost: the line is gone".to_string(),
            DetachReason::Ambiguous { near: Some(near) } => {
                format!("lost: the line repeats, one copy near {near}")
            }
            DetachReason::Ambiguous { near: None } => "lost: the line repeats".to_string(),
            DetachReason::HunkGone => "lost: the hunk is gone".to_string(),
        },
    }
}

fn needs_check(finding: &Finding) -> bool {
    finding.is_active()
        && !finding.resolved
        && (finding.earlier_review
            || finding.place == Place::Unverified
            || finding.place.is_detached())
}

pub fn unchecked_ids(
    rows: &[AcceptedFinding],
    outcomes: &[AcceptedOutcome],
    current_diff_hash: &str,
) -> HashMap<String, String> {
    rows.iter()
        .filter(|row| {
            outcome_for(outcomes, row).is_none_or(|outcome| outcome.diff_hash != current_diff_hash)
        })
        .map(|row| (row.finding.id.clone(), row.accepted_at.clone()))
        .collect()
}

pub fn rows_to_check(ai: &AiState) -> Vec<RowToCheck> {
    let mut rows: Vec<RowToCheck> = ai
        .review
        .iter()
        .flat_map(|review| &review.files)
        .flat_map(|(path, file)| file.findings.iter().map(move |finding| (path, finding)))
        .filter(|(_, finding)| needs_check(finding))
        .filter_map(|(path, finding)| {
            Some(RowToCheck {
                id: finding.id.clone(),
                accepted_at: ai.unchecked_accepted.get(&finding.id)?.clone(),
                file: path.clone(),
                line: finding.line_start,
                title: finding.title.clone(),
                place: place_label(finding),
            })
        })
        .collect();
    rows.sort_by(|a, b| (&a.file, a.line, &a.id).cmp(&(&b.file, b.line, &b.id)));
    rows
}

#[cfg(test)]
mod tests;
