use serde::{Deserialize, Serialize};
use std::collections::HashMap;

use crate::artifact::Artifact;
use crate::place::{Place, Placement};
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
    #[schemars(description = "Per-file diff hashes for incremental staleness detection")]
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

pub fn lenient_code<'de, D>(deserializer: D) -> Result<Option<String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = Option::<serde_json::Value>::deserialize(deserializer)?;
    Ok(match value {
        Some(serde_json::Value::String(code)) => Some(code),
        _ => None,
    })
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
    #[schemars(
        description = "Default: no signal. Also where an unrecognised value lands — see `lenient_risk_level`."
    )]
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

#[derive(
    Debug, Clone, Copy, Serialize, Deserialize, Default, PartialEq, Eq, schemars::JsonSchema,
)]
#[schemars(description = "Confidence in a finding, set by the AI based on what it could verify.")]
#[serde(rename_all = "lowercase")]
pub enum Confidence {
    #[schemars(
        description = "Default for older review.json files. Review pass uses this when a finding couldn't be verified within the read budget. Validate pass should resolve."
    )]
    #[default]
    Tentative,
    #[schemars(description = "Evidence supports the finding; the reviewer should act on it.")]
    Confirmed,
    #[schemars(description = "Real, but low-impact relative to this PR. Optional fix.")]
    Informational,
    #[schemars(
        description = "Validate disproved the concern. Kept for audit trail; rendered dimmed."
    )]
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

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
#[schemars(description = "One read or grep result the AI used to justify (or revise) a finding.")]
pub struct EvidenceItem {
    pub file: String,
    #[serde(default, deserialize_with = "lenient_line_anchor")]
    pub line_start: Option<usize>,
    #[serde(default, deserialize_with = "lenient_line_anchor")]
    pub line_end: Option<usize>,
    #[schemars(description = "What the agent learned from this file/range.")]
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
    #[schemars(
        description = "Who produced this finding — an expert id, or `general` / `professor` / `arbiter`. Set at load time by whichever merge path owns the sidecar, so a producer never writes it. See CONTEXT.md, \"Lens\". Empty on sidecars written before the field existed; backfilled from the finding id prefix."
    )]
    #[serde(default)]
    pub lens: String,
    #[schemars(
        description = "What kind of defect this finding describes (`correctness`, …). Orthogonal to `lens` — the security lens can raise a correctness finding."
    )]
    #[serde(default)]
    pub category: String,
    #[schemars(
        description = "Every lens that raised this claim. `lens` names the one it is filed under; this is the full set, so a claim several experts independently found reads as such. Empty on sidecars written before it existed, and treated as `[lens]` when read."
    )]
    #[serde(default)]
    pub raised_by: Vec<String>,
    #[schemars(
        description = "Host-derived provider IDs. Producers cannot persist or author this field."
    )]
    #[serde(default, skip_serializing)]
    pub providers: Vec<String>,
    pub title: String,
    #[serde(default)]
    pub description: String,
    #[schemars(description = "0-based index into the file's hunks")]
    #[serde(default, deserialize_with = "lenient_line_anchor")]
    pub hunk_index: Option<usize>,
    #[serde(default, deserialize_with = "lenient_line_anchor")]
    pub line_start: Option<usize>,
    #[serde(default, deserialize_with = "lenient_line_anchor")]
    pub line_end: Option<usize>,
    #[schemars(
        description = "Text of the line this finding anchors to, as it was when the finding was written. Mirrors the comment types. Empty for file- and hunk-level findings, which cannot go stale individually."
    )]
    #[serde(default)]
    pub line_content: String,
    #[schemars(skip)]
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub context_before: Vec<String>,
    #[schemars(skip)]
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub context_after: Vec<String>,
    #[serde(skip)]
    pub place: Place,
    #[serde(default)]
    pub suggestion: String,
    #[schemars(
        description = "Up to 10 consecutive lines copied verbatim from the new side of the diff, starting at `line_start`, without line tags or +/- prefixes. Omit when the fix is not a local edit."
    )]
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "lenient_code"
    )]
    pub existing_code: Option<String>,
    #[schemars(
        description = "The full replacement for `existing_code`, with the same indentation. Empty deletes the lines."
    )]
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "lenient_code"
    )]
    pub improved_code: Option<String>,
    #[serde(skip)]
    pub fix_anchor: FixAnchor,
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
    #[schemars(
        description = "AI's confidence in this finding. Set by review (mostly confirmed/informational/tentative) and refined by validate (confirmed/informational/dropped)."
    )]
    #[serde(default)]
    pub confidence: Confidence,
    #[schemars(
        description = "One-line description of what would resolve a Tentative finding — what file/symbol/test the validate pass should read or grep."
    )]
    #[serde(default)]
    pub verification_plan: String,
    #[schemars(description = "Files/ranges the AI actually read while evaluating this finding.")]
    #[serde(default)]
    pub evidence: Vec<EvidenceItem>,
    #[serde(default)]
    pub responses: Vec<AiResponse>,
    #[schemars(
        description = "User has fixed (or otherwise addressed) this finding. Set by validate when the issue is no longer present in the current diff/file. Orthogonal to `confidence` — a Confirmed finding can become resolved."
    )]
    #[serde(default)]
    pub resolved: bool,
    #[schemars(
        description = "One-line summary of what changed that resolved the finding (e.g. \"line 42 now has the null check\", \"function deleted\")."
    )]
    #[serde(default)]
    pub resolved_note: String,
    #[schemars(
        description = "ISO 8601 timestamp when validate marked this resolved. Empty otherwise."
    )]
    #[serde(default)]
    pub resolved_at: String,
    #[schemars(
        description = "ID of the GitHub comment this finding was promoted to (if any). Populated from a sibling `.er/finding-promotions.json` mapping at load time to avoid writing into AI-owned `.er/review.json`."
    )]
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
    #[serde(skip)]
    pub earlier_review: bool,
    #[serde(skip)]
    pub checked_line: Option<CheckedLine>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CheckedLine {
    pub line: usize,
    pub exact: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum FixAnchor {
    #[default]
    NoFix,
    Unchecked,
    Matches,
    Mismatch,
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

    pub fn placed(&self) -> Option<Placement> {
        self.place.placement(self.checked_placement())
    }

    // ADR 0142
    fn checked_placement(&self) -> Placement {
        let stored = Placement {
            hunk_index: self.hunk_index,
            line_start: self.line_start,
            line_end: self.line_end,
        };
        match self.checked_line {
            Some(checked) if self.line_start != Some(checked.line) => Placement {
                hunk_index: None,
                line_start: Some(checked.line),
                line_end: self
                    .line_end
                    .zip(self.line_start)
                    .map(|(end, start)| checked.line + end.saturating_sub(start)),
            },
            _ => stored,
        }
    }

    pub fn current_hunk(&self) -> Option<usize> {
        self.placed()
            .unwrap_or_else(|| self.checked_placement())
            .hunk_index
    }

    pub fn current_lines(&self) -> (Option<usize>, Option<usize>) {
        let at = self.placed().unwrap_or_else(|| self.checked_placement());
        (at.line_start, at.line_end)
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
    fn fix_fields_are_omitted_when_none() {
        let plain = finding(GENERAL_LENS, "high", false);
        assert_eq!(plain.existing_code, None);
        assert_eq!(plain.improved_code, None);
        assert_eq!(plain.fix_anchor, FixAnchor::NoFix);
        let written = serde_json::to_value(&plain).unwrap();
        assert!(written.get("existing_code").is_none());
        assert!(written.get("improved_code").is_none());
        assert!(written.get("fix_anchor").is_none());

        let mut fixed = plain;
        fixed.existing_code = Some("let a = b[i];".to_string());
        fixed.improved_code = Some(String::new());
        fixed.fix_anchor = FixAnchor::Matches;
        let written = serde_json::to_value(&fixed).unwrap();
        assert_eq!(written["existing_code"], "let a = b[i];");
        assert_eq!(written["improved_code"], "");
        assert!(written.get("fix_anchor").is_none());
        let back: Finding = serde_json::from_value(written).unwrap();
        assert_eq!(back.existing_code.as_deref(), Some("let a = b[i];"));
        assert_eq!(back.improved_code.as_deref(), Some(""));
        assert_eq!(back.fix_anchor, FixAnchor::NoFix);
    }

    #[test]
    fn old_finding_json_reads_without_fix_fields() {
        let old = serde_json::json!({
            "version": 1,
            "diff_hash": "h",
            "files": {
                "src/a.rs": {
                    "risk": "high",
                    "findings": [{
                        "id": "f1", "severity": "high", "title": "t",
                        "line_start": 3, "suggestion": "check the bound"
                    }]
                }
            }
        });
        let review: ErReview = serde_json::from_value(old).unwrap();
        let finding = &review.files["src/a.rs"].findings[0];
        assert_eq!(finding.suggestion, "check the bound");
        assert_eq!(finding.existing_code, None);
        assert_eq!(finding.improved_code, None);
        assert_eq!(finding.fix_anchor, FixAnchor::NoFix);
        let written = serde_json::to_value(&review).unwrap();
        let written = &written["files"]["src/a.rs"]["findings"][0];
        assert!(written.get("existing_code").is_none());
        assert!(written.get("improved_code").is_none());
        assert!(written.get("fix_anchor").is_none());
    }

    #[test]
    fn a_non_string_fix_field_drops_only_the_fix() {
        let file: ErFileReview = serde_json::from_value(serde_json::json!({
            "risk": "medium",
            "findings": [
                {
                    "id": "lines", "severity": "medium", "title": "t",
                    "suggestion": "bound the index",
                    "existing_code": ["let a = b[i];"],
                    "improved_code": "let a = b.get(i);"
                },
                {
                    "id": "number", "severity": "low", "title": "u",
                    "existing_code": "x",
                    "improved_code": 7
                },
                {
                    "id": "null", "severity": "low", "title": "v",
                    "existing_code": null,
                    "improved_code": {"code": "y"}
                }
            ]
        }))
        .unwrap();
        let ids: Vec<&str> = file.findings.iter().map(|f| f.id.as_str()).collect();
        assert_eq!(ids, ["lines", "number", "null"]);
        let lines = &file.findings[0];
        assert_eq!(lines.suggestion, "bound the index");
        assert_eq!(lines.existing_code, None);
        assert_eq!(lines.improved_code.as_deref(), Some("let a = b.get(i);"));
        assert_eq!(file.findings[1].existing_code.as_deref(), Some("x"));
        assert_eq!(file.findings[1].improved_code, None);
        assert_eq!(file.findings[2].existing_code, None);
        assert_eq!(file.findings[2].improved_code, None);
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
