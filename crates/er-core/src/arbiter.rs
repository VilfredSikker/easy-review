use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

use crate::artifact::Artifact;
use crate::review::{AiResponse, Confidence, ErReview, Finding};

/// `.er/arbiter.json`
#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct ArbiterReview {
    pub version: u32,
    pub diff_hash: String,
    #[serde(default)]
    pub created_at: String,
    /// The arena run these verdicts came from, when there was one.
    #[serde(default)]
    pub run_id: String,
    #[serde(default, deserialize_with = "super::review::lenient_verdicts")]
    pub verdicts: Vec<ArbiterVerdict>,
}

/// What the arbiter decided about one finding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum ArbiterRuling {
    Kept,
    Escalated,
    /// Folded into another finding, which carries the claim from here on.
    Merged,
    /// The arbiter could not substantiate it.
    Dropped,
}

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct ArbiterVerdict {
    /// Content-addressed, so a verdict cannot attach to a different claim
    /// wearing a recycled positional id.
    pub id: String,
    #[serde(default)]
    pub file: String,
    pub verdict: ArbiterRuling,
    /// The arbiter's own grade, replacing the producer's self-report.
    #[serde(default)]
    pub confidence: Option<Confidence>,
    /// The surviving finding, when this one was merged away.
    #[serde(default)]
    pub merged_into: Option<String>,
    #[serde(default)]
    pub rationale: String,
    /// Every lens that raised this claim, so a finding several experts found
    /// reads as one row from all of them rather than one row from the first.
    #[serde(default)]
    pub raised_by: Vec<String>,
    /// Host-derived providers responsible for the surviving finding.
    #[serde(default)]
    pub providers: Vec<String>,
}

impl Artifact for ArbiterReview {
    const KIND: &'static str = "arbiter";
    const VERSION: u32 = 1;
    const FILE: &'static str = "arbiter.json";
    type Slot = ();

    fn diff_hash(&self) -> Option<&str> {
        Some(&self.diff_hash)
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ArbiterEffect {
    pub dropped: usize,
    pub merged: usize,
    pub regraded: usize,
    pub kept: usize,
    pub unmatched: usize,
}

impl ArbiterEffect {
    pub const fn hidden(&self) -> usize {
        self.dropped + self.merged
    }

    pub const fn graded(&self) -> bool {
        self.dropped + self.merged + self.regraded + self.kept > 0
    }
}

pub fn is_arbiter_ruling(response: &AiResponse) -> bool {
    response.id.starts_with("arbiter-")
}

pub fn merge_arbiter_into_review(review: &mut ErReview, arbiter: &ArbiterReview) -> ArbiterEffect {
    let mut effect = ArbiterEffect::default();
    if arbiter.diff_hash != review.diff_hash {
        effect.unmatched = arbiter.verdicts.len();
        return effect;
    }

    let by_id: HashMap<&str, &ArbiterVerdict> = arbiter
        .verdicts
        .iter()
        .map(|v| (v.id.as_str(), v))
        .collect();

    let mut matched: HashSet<&str> = HashSet::new();
    for (path, file_review) in review.files.iter_mut() {
        for finding in &mut file_review.findings {
            let id = super::identity::finding_key(path, finding.line_start, &finding.title);
            let Some(verdict) = by_id.get(id.as_str()) else {
                continue;
            };
            let first_application = matched.insert(verdict.id.as_str());
            apply_verdict(finding, verdict, &mut effect, first_application);
        }
    }
    effect.unmatched = arbiter
        .verdicts
        .iter()
        .filter(|v| !matched.contains(v.id.as_str()))
        .count();
    effect
}

fn apply_verdict(
    finding: &mut Finding,
    verdict: &ArbiterVerdict,
    effect: &mut ArbiterEffect,
    first_application: bool,
) {
    if !verdict.raised_by.is_empty() {
        finding.raised_by = verdict.raised_by.clone();
        if let Some(primary) = verdict.raised_by.first() {
            if !verdict.raised_by.contains(&finding.lens) {
                finding.lens = primary.clone();
            }
        }
    }
    if !verdict.providers.is_empty() {
        finding.providers = verdict.providers.clone();
    }

    match verdict.verdict {
        ArbiterRuling::Dropped => {
            finding.confidence = Confidence::Dropped;
            if first_application {
                effect.dropped += 1;
            }
            return;
        }
        ArbiterRuling::Merged => {
            finding.confidence = Confidence::Dropped;
            if first_application {
                effect.merged += 1;
            }
            return;
        }
        ArbiterRuling::Kept | ArbiterRuling::Escalated => {
            if first_application {
                effect.kept += 1;
            }
        }
    }

    if let Some(confidence) = verdict.confidence {
        if confidence != finding.confidence {
            finding
                .responses
                .push(regrade_response(finding, confidence, verdict));
            finding.confidence = confidence;
            if first_application {
                effect.regraded += 1;
            }
        }
    }
}

// ADR 0035
pub fn regrade_response(
    finding: &Finding,
    confidence: Confidence,
    verdict: &ArbiterVerdict,
) -> AiResponse {
    let mut text = format!(
        "Arbiter regraded this from {} to {}",
        confidence_name(finding.confidence),
        confidence_name(confidence)
    );
    if !verdict.rationale.trim().is_empty() {
        text.push_str(": ");
        text.push_str(verdict.rationale.trim());
    }
    AiResponse {
        id: format!("arbiter-{}", finding.responses.len() + 1),
        in_reply_to: String::new(),
        timestamp: String::new(),
        text,
        new_findings: Vec::new(),
    }
}

const fn confidence_name(confidence: Confidence) -> &'static str {
    match confidence {
        Confidence::Confirmed => "confirmed",
        Confidence::Tentative => "tentative",
        Confidence::Informational => "informational",
        Confidence::Dropped => "dropped",
    }
}
