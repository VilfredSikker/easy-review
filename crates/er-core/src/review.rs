use serde::{Deserialize, Serialize};
use std::collections::HashMap;

use super::relocate::{relocate_comment, CommentAnchor, RelocationResult};
use crate::artifact::Artifact;
use crate::diff::DiffFile;
use crate::professor::PROFESSOR_ID;

#[derive(Debug, Clone)]
pub struct InlineLayers {
    pub show_questions: bool,
    pub show_github_comments: bool,
    pub show_ai_findings: bool,
    pub hide_resolved: bool,
    pub min_trust: Confidence,
    pub min_trust_pinned: bool,
    pub show_dropped: bool,
}

impl Default for InlineLayers {
    fn default() -> Self {
        Self {
            show_questions: true,
            show_github_comments: true,
            show_ai_findings: true,
            hide_resolved: false,
            min_trust: Confidence::Informational,
            min_trust_pinned: false,
            show_dropped: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct ErReview {
    pub version: u32,
    pub diff_hash: String,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub base_branch: String,
    #[serde(default)]
    pub head_branch: String,
    #[serde(default)]
    pub files: HashMap<String, ErFileReview>,
    /// Per-file diff hashes for incremental staleness detection
    #[serde(default)]
    pub file_hashes: HashMap<String, String>,
}

impl Artifact for ErReview {
    const KIND: &'static str = "review";
    const VERSION: u32 = 1;
    const FILE: &'static str = "review.json";
    type Slot = ();

    fn diff_hash(&self) -> Option<&str> {
        Some(&self.diff_hash)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct ErFileReview {
    pub risk: RiskLevel,
    #[serde(default)]
    pub risk_reason: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default, deserialize_with = "lenient_findings")]
    pub findings: Vec<Finding>,
}

pub fn lenient_line_anchor<'de, D>(deserializer: D) -> Result<Option<usize>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = Option::<serde_json::Value>::deserialize(deserializer)?;
    Ok(value
        .as_ref()
        .and_then(serde_json::Value::as_i64)
        .and_then(|n| usize::try_from(n).ok()))
}

pub fn lenient_findings<'de, D>(deserializer: D) -> Result<Vec<Finding>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let raw = Vec::<serde_json::Value>::deserialize(deserializer)?;
    Ok(raw
        .into_iter()
        .filter_map(|v| serde_json::from_value(v).ok())
        .collect())
}

pub fn lenient_verdicts<'de, D>(
    deserializer: D,
) -> Result<Vec<super::arbiter::ArbiterVerdict>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let raw = Vec::<serde_json::Value>::deserialize(deserializer)?;
    Ok(raw
        .into_iter()
        .filter_map(|v| serde_json::from_value(v).ok())
        .collect())
}

pub fn lenient_risk_level<'de, D>(deserializer: D) -> Result<RiskLevel, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = Option::<serde_json::Value>::deserialize(deserializer)?;
    Ok(value
        .and_then(|v| serde_json::from_value::<RiskLevel>(v).ok())
        .unwrap_or(RiskLevel::Info))
}

#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "lowercase")]
pub enum RiskLevel {
    High,
    Medium,
    Low,
    /// Default: no signal. Also where an unrecognised value lands — see
    /// `lenient_risk_level`.
    #[default]
    Info,
}

impl RiskLevel {
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::High => "high",
            Self::Medium => "medium",
            Self::Low => "low",
            Self::Info => "info",
        }
    }

    pub const fn symbol(&self) -> &'static str {
        match self {
            Self::High => "●",
            Self::Medium => "●",
            Self::Low => "●",
            Self::Info => "○",
        }
    }
}

/// Confidence in a finding, set by the AI based on what it could verify.
#[derive(
    Debug, Clone, Copy, Serialize, Deserialize, Default, PartialEq, Eq, schemars::JsonSchema,
)]
#[serde(rename_all = "lowercase")]
pub enum Confidence {
    /// Default for older review.json files. Review pass uses this when a finding
    /// couldn't be verified within the read budget. Validate pass should resolve.
    #[default]
    Tentative,
    /// Evidence supports the finding; the reviewer should act on it.
    Confirmed,
    #[schemars(description = "Real, but low-impact relative to this PR. Optional fix.")]
    Informational,
    /// Validate disproved the concern. Kept for audit trail; rendered dimmed.
    Dropped,
}

impl Confidence {
    pub const fn score(self) -> f32 {
        match self {
            Self::Confirmed => 0.9,
            Self::Tentative => 0.6,
            Self::Informational => 0.3,
            Self::Dropped => 0.0,
        }
    }

    pub const fn from_score(score: f32) -> Self {
        if score >= 0.75 {
            Self::Confirmed
        } else if score >= 0.5 {
            Self::Tentative
        } else {
            Self::Informational
        }
    }

    pub const fn trust_rank(self) -> u8 {
        match self {
            Self::Confirmed => 0,
            Self::Tentative => 1,
            Self::Informational => 2,
            Self::Dropped => 3,
        }
    }
}

/// One read or grep result the AI used to justify (or revise) a finding.
#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct EvidenceItem {
    pub file: String,
    #[serde(default, deserialize_with = "lenient_line_anchor")]
    pub line_start: Option<usize>,
    #[serde(default, deserialize_with = "lenient_line_anchor")]
    pub line_end: Option<usize>,
    /// What the agent learned from this file/range.
    pub note: String,
}

pub const GENERAL_LENS: &str = "general";
pub const MENTORSHIP_LENS: &str = "mentorship";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FindingMark {
    Important,
    Nit,
    PreExisting,
}

impl FindingMark {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Important => "important",
            Self::Nit => "nit",
            Self::PreExisting => "pre-existing",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Important => "Important",
            Self::Nit => "Nit",
            Self::PreExisting => "Pre-existing",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Finding {
    pub id: String,
    pub severity: RiskLevel,
    /// Who produced this finding — an expert id, or `general` / `professor` /
    /// `arbiter`. Set at load time by whichever merge path owns the sidecar, so
    /// a producer never writes it. See CONTEXT.md, "Lens". Empty on sidecars
    /// written before the field existed; backfilled from the finding id prefix.
    #[serde(default)]
    pub lens: String,
    /// What kind of defect this finding describes (`correctness`, …). Orthogonal
    /// to `lens` — the security lens can raise a correctness finding.
    #[serde(default)]
    pub category: String,
    /// Every lens that raised this claim. `lens` names the one it is filed
    /// under; this is the full set, so a claim several experts independently
    /// found reads as such. Empty on sidecars written before it existed, and
    /// treated as `[lens]` when read.
    #[serde(default)]
    pub raised_by: Vec<String>,
    /// Host-derived provider IDs. Producers cannot persist or author this field.
    #[serde(default, skip_serializing)]
    pub providers: Vec<String>,
    pub title: String,
    #[serde(default)]
    pub description: String,
    /// 0-based index into the file's hunks
    #[serde(default, deserialize_with = "lenient_line_anchor")]
    pub hunk_index: Option<usize>,
    #[serde(default, deserialize_with = "lenient_line_anchor")]
    pub line_start: Option<usize>,
    #[serde(default, deserialize_with = "lenient_line_anchor")]
    pub line_end: Option<usize>,
    /// Text of the line this finding anchors to, as it was when the finding was
    /// written. Mirrors the comment types. Empty for file- and hunk-level
    /// findings, which cannot go stale individually.
    #[serde(default)]
    pub line_content: String,
    /// Runtime-only: the anchored line is no longer in the diff. Recomputed on
    /// each refresh from `line_content`; never persisted.
    #[serde(skip)]
    pub stale: bool,
    #[serde(default)]
    pub suggestion: String,
    #[serde(default)]
    pub related_files: Vec<String>,
    #[schemars(
        description = "True when the referenced code lies outside the diff hunks. It describes where the finding is anchored, not who wrote the bug: use `pre_existing` for that."
    )]
    #[serde(default)]
    pub outside_diff: bool,
    #[schemars(
        description = "True when the bug is real but this change did not introduce it, such as a finding on a context line inside a hunk. It records who wrote the bug, not how sure the reviewer is, and never changes the finding's severity or confidence."
    )]
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pre_existing: bool,
    /// AI's confidence in this finding. Set by review (mostly confirmed/informational/tentative)
    /// and refined by validate (confirmed/informational/dropped).
    #[serde(default)]
    pub confidence: Confidence,
    /// One-line description of what would resolve a Tentative finding —
    /// what file/symbol/test the validate pass should read or grep.
    #[serde(default)]
    pub verification_plan: String,
    /// Files/ranges the AI actually read while evaluating this finding.
    #[serde(default)]
    pub evidence: Vec<EvidenceItem>,
    #[serde(default)]
    pub responses: Vec<AiResponse>,
    /// User has fixed (or otherwise addressed) this finding. Set by validate
    /// when the issue is no longer present in the current diff/file. Orthogonal
    /// to `confidence` — a Confirmed finding can become resolved.
    #[serde(default)]
    pub resolved: bool,
    /// One-line summary of what changed that resolved the finding (e.g.
    /// "line 42 now has the null check", "function deleted").
    #[serde(default)]
    pub resolved_note: String,
    /// ISO 8601 timestamp when validate marked this resolved. Empty otherwise.
    #[serde(default)]
    pub resolved_at: String,
    /// ID of the GitHub comment this finding was promoted to (if any).
    /// Populated from a sibling `.er/finding-promotions.json` mapping at load time
    /// to avoid writing into AI-owned `.er/review.json`.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[serde(default)]
    pub promoted_to: Option<String>,
    #[schemars(
        description = "The defect pattern this finding is one instance of, in a few words, so the same mistake made in several places reads as one claim."
    )]
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub pattern: String,
    #[schemars(
        description = "Every other place the same defect pattern occurs, beyond the line this finding anchors to."
    )]
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sites: Vec<FindingSite>,
    #[serde(skip)]
    pub recurring: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct FindingSite {
    pub file: String,
    #[serde(default, deserialize_with = "lenient_line_anchor")]
    pub line_start: Option<usize>,
}

impl Finding {
    pub fn mark(&self) -> Option<FindingMark> {
        if matches!(self.lens.as_str(), PROFESSOR_ID | MENTORSHIP_LENS) {
            return None;
        }
        if self.pre_existing {
            return Some(FindingMark::PreExisting);
        }
        Some(match self.severity {
            RiskLevel::High | RiskLevel::Medium => FindingMark::Important,
            RiskLevel::Low | RiskLevel::Info => FindingMark::Nit,
        })
    }

    pub fn is_security_stage(&self) -> bool {
        self.raisers().contains(&"security")
    }

    pub const fn is_active(&self) -> bool {
        !self.resolved && !matches!(self.confidence, Confidence::Dropped)
    }

    pub fn set_resolution(&mut self, resolved: bool, resolved_at: &str) -> bool {
        if self.resolved == resolved {
            return false;
        }
        self.resolved = resolved;
        self.resolved_at = if resolved {
            resolved_at.to_string()
        } else {
            String::new()
        };
        if !resolved {
            self.resolved_note.clear();
        }
        true
    }

    pub fn passes(&self, layers: &InlineLayers) -> bool {
        self.is_active() && self.confidence.trust_rank() <= layers.min_trust.trust_rank()
    }

    pub fn refresh_stale(&mut self, diff_file: Option<&DiffFile>) {
        if self.line_content.is_empty() || self.line_start.is_none() {
            self.stale = false;
            return;
        }
        let Some(diff_file) = diff_file else {
            self.stale = true;
            return;
        };
        let anchor = CommentAnchor {
            hunk_index: self.hunk_index,
            line_start: self.line_start,
            line_content: self.line_content.clone(),
            context_before: Vec::new(),
            context_after: Vec::new(),
            old_line_start: None,
            hunk_header: String::new(),
        };
        self.stale = matches!(relocate_comment(&anchor, diff_file), RelocationResult::Lost);
    }

    pub fn raisers(&self) -> Vec<&str> {
        if self.raised_by.is_empty() {
            if self.lens.is_empty() {
                Vec::new()
            } else {
                vec![self.lens.as_str()]
            }
        } else {
            self.raised_by.iter().map(String::as_str).collect()
        }
    }

    pub fn named_raisers(&self) -> Vec<&str> {
        self.raisers()
            .into_iter()
            .filter(|raiser| *raiser != GENERAL_LENS)
            .collect()
    }

    pub fn lens_category_tag(&self) -> String {
        let producers = self.named_raisers().join(", ");
        let collapsed = if self.lens == self.category {
            ""
        } else {
            self.category.as_str()
        };
        match (producers.is_empty(), collapsed.is_empty()) {
            (false, false) => format!("{producers} · {collapsed}"),
            (false, true) => producers,
            (true, false) => collapsed.to_string(),
            (true, true) => String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct AiResponse {
    pub id: String,
    #[serde(default)]
    pub in_reply_to: String,
    #[serde(default)]
    pub timestamp: String,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub new_findings: Vec<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn finding(lens: &str, severity: &str, pre_existing: bool) -> Finding {
        serde_json::from_value(serde_json::json!({
            "id": "f", "severity": severity, "lens": lens, "title": "t",
            "pre_existing": pre_existing
        }))
        .unwrap()
    }

    #[test]
    fn finding_mark_follows_pre_existing_then_severity() {
        let mark = |severity: &str, pre_existing: bool| {
            finding(GENERAL_LENS, severity, pre_existing).mark()
        };
        assert_eq!(mark("high", false), Some(FindingMark::Important));
        assert_eq!(mark("medium", false), Some(FindingMark::Important));
        assert_eq!(mark("low", false), Some(FindingMark::Nit));
        assert_eq!(mark("info", false), Some(FindingMark::Nit));
        assert_eq!(mark("high", true), Some(FindingMark::PreExisting));
        assert_eq!(mark("info", true), Some(FindingMark::PreExisting));
        assert_eq!(
            finding("security", "low", false).mark(),
            Some(FindingMark::Nit)
        );
    }

    #[test]
    fn finding_mark_is_none_for_professor_and_mentorship() {
        assert_eq!(finding(PROFESSOR_ID, "high", false).mark(), None);
        assert_eq!(finding(MENTORSHIP_LENS, "info", false).mark(), None);
        assert_eq!(finding(MENTORSHIP_LENS, "high", true).mark(), None);
    }

    #[test]
    fn old_finding_json_reads_without_pattern_or_sites() {
        let old = finding(GENERAL_LENS, "high", false);
        assert!(old.pattern.is_empty());
        assert!(old.sites.is_empty());
        assert!(!old.recurring);
        let written = serde_json::to_value(&old).unwrap();
        assert!(written.get("pattern").is_none());
        assert!(written.get("sites").is_none());
        assert!(written.get("recurring").is_none());

        let mut new = old;
        new.pattern = "unchecked index".to_string();
        new.sites = vec![FindingSite {
            file: "src/b.rs".to_string(),
            line_start: Some(4),
        }];
        new.recurring = true;
        let back: Finding = serde_json::from_value(serde_json::to_value(&new).unwrap()).unwrap();
        assert_eq!(back.pattern, "unchecked index");
        assert_eq!(back.sites, new.sites);
        assert!(!back.recurring);
    }

    #[test]
    fn finding_mark_strings() {
        let marks = [
            FindingMark::Important,
            FindingMark::Nit,
            FindingMark::PreExisting,
        ];
        assert_eq!(
            marks.map(FindingMark::as_str),
            ["important", "nit", "pre-existing"]
        );
        assert_eq!(
            marks.map(FindingMark::label),
            ["Important", "Nit", "Pre-existing"]
        );
    }
}
