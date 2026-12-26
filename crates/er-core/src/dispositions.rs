use serde::{Deserialize, Serialize};

use crate::artifact::Artifact;
use crate::identity::{finding_key, no_repeat_key};
use crate::review::{Confidence, Finding, RiskLevel};

pub const MAX_DISPOSITION_REASON_CHARS: usize = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum DispositionKind {
    Fixed,
    Wrong,
    Intentional,
    DoesNotMatter,
}

impl DispositionKind {
    pub const fn keeps_finding(self) -> bool {
        matches!(self, Self::Fixed)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct FindingDisposition {
    pub key: String,
    #[serde(default)]
    pub repeat_key: String,
    #[serde(default)]
    pub finding_id: String,
    pub file: String,
    #[serde(default)]
    pub line_start: Option<usize>,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub lens: String,
    #[serde(default)]
    pub raised_by: Vec<String>,
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub severity: RiskLevel,
    #[serde(default)]
    pub confidence: Confidence,
    #[serde(default)]
    pub outside_diff: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pre_existing: bool,
    pub kind: DispositionKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default)]
    pub finding_kept: bool,
    #[serde(default)]
    pub diff_hash: String,
    #[serde(default)]
    pub recorded_at: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Answer<'a> {
    pub kind: DispositionKind,
    pub reason: Option<&'a str>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stamp<'a> {
    pub diff_hash: &'a str,
    pub recorded_at: &'a str,
}

pub fn from_finding(
    file: &str,
    finding: &Finding,
    answer: Answer<'_>,
    stamp: Stamp<'_>,
) -> FindingDisposition {
    FindingDisposition {
        key: finding_key(file, finding.line_start, finding.hunk_index, &finding.title),
        repeat_key: no_repeat_key(file, &finding.title),
        finding_id: finding.id.clone(),
        file: file.to_string(),
        line_start: finding.line_start,
        title: finding.title.clone(),
        lens: finding.lens.clone(),
        raised_by: finding.raised_by.clone(),
        category: finding.category.clone(),
        severity: finding.severity,
        confidence: finding.confidence,
        outside_diff: finding.outside_diff,
        pre_existing: finding.pre_existing,
        kind: answer.kind,
        reason: answer.reason.and_then(capped_reason),
        finding_kept: answer.kind.keeps_finding(),
        diff_hash: stamp.diff_hash.to_string(),
        recorded_at: stamp.recorded_at.to_string(),
    }
}

fn capped_reason(reason: &str) -> Option<String> {
    let trimmed = reason.trim();
    (!trimmed.is_empty()).then(|| {
        trimmed
            .chars()
            .take(MAX_DISPOSITION_REASON_CHARS)
            .collect::<String>()
            .trim_end()
            .to_string()
    })
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[schemars(description = "How a person answered each finding they dismissed or resolved.")]
pub struct FindingDispositions {
    #[serde(default, deserialize_with = "lenient_dispositions")]
    pub dispositions: Vec<FindingDisposition>,
}

impl FindingDispositions {
    pub fn upsert(&mut self, record: FindingDisposition) {
        match self
            .dispositions
            .iter()
            .position(|held| held.key == record.key && held.diff_hash == record.diff_hash)
        {
            Some(index) => self.dispositions[index] = record,
            None => self.dispositions.push(record),
        }
    }

    pub fn holds_fixed(&self, key: &str, finding_ids: &[String]) -> bool {
        self.dispositions
            .iter()
            .any(|held| is_fixed(held, key, finding_ids))
    }

    pub fn retract_fixed(&mut self, key: &str, finding_ids: &[String]) -> bool {
        let before = self.dispositions.len();
        self.dispositions
            .retain(|held| !is_fixed(held, key, finding_ids));
        self.dispositions.len() < before
    }
}

fn is_fixed(held: &FindingDisposition, key: &str, finding_ids: &[String]) -> bool {
    held.kind == DispositionKind::Fixed && held.key == key && finding_ids.contains(&held.finding_id)
}

impl Artifact for FindingDispositions {
    const KIND: &'static str = "finding-dispositions";
    const VERSION: u32 = 1;
    const FILE: &'static str = "finding-dispositions.json";
    type Slot = ();
}

fn lenient_dispositions<'de, D>(deserializer: D) -> Result<Vec<FindingDisposition>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let raw = Vec::<serde_json::Value>::deserialize(deserializer)?;
    Ok(raw
        .into_iter()
        .filter_map(|value| serde_json::from_value(value).ok())
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn finding(title: &str, line: usize) -> Finding {
        serde_json::from_value(serde_json::json!({
            "id": "f-1",
            "severity": "high",
            "lens": "security",
            "category": "correctness",
            "raised_by": ["security", "general"],
            "title": title,
            "line_start": line,
            "confidence": "confirmed",
            "outside_diff": true,
        }))
        .unwrap()
    }

    fn record(kind: DispositionKind, diff_hash: &str) -> FindingDisposition {
        from_finding(
            "src/a.rs",
            &finding("Missing null check", 10),
            Answer { kind, reason: None },
            Stamp {
                diff_hash,
                recorded_at: "2026-12-05T00:00:00Z",
            },
        )
    }

    #[test]
    fn from_finding_keeps_both_keys_and_the_finding_facts() {
        let held = record(DispositionKind::Wrong, "h1");
        assert_eq!(
            held.key,
            finding_key("src/a.rs", Some(10), None, "Missing null check")
        );
        assert_eq!(
            held.repeat_key,
            no_repeat_key("src/a.rs", "Missing null check")
        );
        assert_eq!(held.finding_id, "f-1");
        assert_eq!(held.file, "src/a.rs");
        assert_eq!(held.lens, "security");
        assert_eq!(held.category, "correctness");
        assert_eq!(held.raised_by, ["security", "general"]);
        assert_eq!(held.severity, RiskLevel::High);
        assert_eq!(held.confidence, Confidence::Confirmed);
        assert!(held.outside_diff);
        assert!(!held.finding_kept);
        assert!(record(DispositionKind::Fixed, "h1").finding_kept);
    }

    #[test]
    fn a_disposition_carries_pre_existing_and_writes_no_key_when_false() {
        let mut old = finding("Old bug", 3);
        old.pre_existing = true;
        let stamp = Stamp {
            diff_hash: "h1",
            recorded_at: "2026-12-05T00:00:00Z",
        };
        let answer = Answer {
            kind: DispositionKind::Wrong,
            reason: None,
        };
        let held = from_finding("src/a.rs", &old, answer, stamp);
        assert!(held.pre_existing);
        let written = serde_json::to_value(&held).unwrap();
        assert_eq!(written["pre_existing"], serde_json::json!(true));

        let fresh = record(DispositionKind::Wrong, "h1");
        assert!(!fresh.pre_existing);
        let written = serde_json::to_value(&fresh).unwrap();
        assert!(written.get("pre_existing").is_none(), "{written}");
        let loaded: FindingDisposition = serde_json::from_value(written).unwrap();
        assert!(!loaded.pre_existing);
    }

    #[test]
    fn upsert_same_key_and_hash_replaces() {
        let mut held = FindingDispositions::default();
        held.upsert(record(DispositionKind::Wrong, "h1"));
        held.upsert(record(DispositionKind::Intentional, "h1"));
        assert_eq!(held.dispositions.len(), 1);
        assert_eq!(held.dispositions[0].kind, DispositionKind::Intentional);
    }

    #[test]
    fn upsert_new_hash_appends() {
        let mut held = FindingDispositions::default();
        held.upsert(record(DispositionKind::Wrong, "h1"));
        held.upsert(record(DispositionKind::Wrong, "h2"));
        assert_eq!(held.dispositions.len(), 2);
    }

    #[test]
    fn retract_fixed_leaves_other_kinds() {
        let mut held = FindingDispositions::default();
        held.upsert(record(DispositionKind::Fixed, "h1"));
        held.upsert(record(DispositionKind::Wrong, "h2"));
        held.upsert(record(DispositionKind::Fixed, "h3"));
        let mut other = record(DispositionKind::Fixed, "h4");
        other.finding_id = "f-2".to_string();
        held.upsert(other);
        let key = held.dispositions[0].key.clone();
        let ids = ["f-1".to_string()];
        assert!(held.holds_fixed(&key, &ids));
        assert!(held.retract_fixed(&key, &ids));
        assert!(!held.retract_fixed(&key, &ids));
        assert!(!held.holds_fixed("other-key", &["f-2".to_string()]));
        let kinds: Vec<_> = held
            .dispositions
            .iter()
            .map(|d| (d.kind, d.diff_hash.as_str()))
            .collect();
        assert_eq!(
            kinds,
            [
                (DispositionKind::Wrong, "h2"),
                (DispositionKind::Fixed, "h4")
            ]
        );
    }

    #[test]
    fn one_bad_row_keeps_the_rest() {
        let good = serde_json::to_value(record(DispositionKind::Wrong, "h1")).unwrap();
        let held: FindingDispositions = serde_json::from_value(serde_json::json!({
            "dispositions": [good, {"key": "k", "file": "a.rs", "kind": "shrug"}, {"key": "k"}]
        }))
        .unwrap();
        assert_eq!(held.dispositions.len(), 1);
        assert_eq!(held.dispositions[0].kind, DispositionKind::Wrong);
    }

    #[test]
    fn a_row_needs_only_key_kind_and_file() {
        let held: FindingDisposition = serde_json::from_value(serde_json::json!({
            "key": "k", "file": "a.rs", "kind": "does_not_matter"
        }))
        .unwrap();
        assert_eq!(held.kind, DispositionKind::DoesNotMatter);
        assert_eq!(held.reason, None);
    }

    #[test]
    fn from_finding_caps_reason_by_chars() {
        let reason = "é".repeat(600);
        let held = from_finding(
            "a.rs",
            &finding("t", 1),
            Answer {
                kind: DispositionKind::Wrong,
                reason: Some(&reason),
            },
            Stamp {
                diff_hash: "h",
                recorded_at: "now",
            },
        );
        assert_eq!(
            held.reason.as_deref().map(|r| r.chars().count()),
            Some(MAX_DISPOSITION_REASON_CHARS)
        );
    }

    #[test]
    fn a_blank_reason_is_none_and_a_reason_is_trimmed() {
        let with = |reason: &str| {
            from_finding(
                "a.rs",
                &finding("t", 1),
                Answer {
                    kind: DispositionKind::Wrong,
                    reason: Some(reason),
                },
                Stamp {
                    diff_hash: "h",
                    recorded_at: "now",
                },
            )
            .reason
        };
        assert_eq!(with("   "), None);
        assert_eq!(with("  not a bug \n").as_deref(), Some("not a bug"));
    }

    #[test]
    fn kind_serializes_snake_case() {
        let names: Vec<_> = [
            DispositionKind::Fixed,
            DispositionKind::Wrong,
            DispositionKind::Intentional,
            DispositionKind::DoesNotMatter,
        ]
        .into_iter()
        .map(|kind| serde_json::to_value(kind).unwrap())
        .collect();
        assert_eq!(
            names,
            ["fixed", "wrong", "intentional", "does_not_matter"].map(serde_json::Value::from)
        );
    }
}
