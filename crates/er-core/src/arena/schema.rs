use crate::review::RiskLevel;
use anyhow::{bail, Context, Result};
use serde::Deserialize;
use serde_json::Value;

#[derive(Debug, Clone, Deserialize)]
pub struct Round1Finding {
    pub file: String,
    #[serde(default)]
    pub line: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hunk_index: Option<usize>,
    pub title: String,
    pub body: String,
    pub severity: String,
    #[serde(default)]
    pub confidence: Option<f32>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub pre_existing: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Round1Output {
    pub findings: Vec<Round1Finding>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Round2Ballot {
    pub finding_id: String,
    pub vote: String,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub merge_target: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Round2Output {
    pub ballots: Vec<Round2Ballot>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Round3Verdict {
    pub finding_id: String,
    pub verdict: String,
    pub confidence: f32,
    pub rationale: String,
    #[serde(default)]
    pub merged_into: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Round3Output {
    pub verdicts: Vec<Round3Verdict>,
}

pub fn parse_round1(value: &Value) -> Result<Round1Output> {
    serde_json::from_value(value.clone()).context("round-1 schema")
}

pub fn parse_round2(value: &Value) -> Result<Round2Output> {
    serde_json::from_value(value.clone()).context("round-2 schema")
}

pub fn parse_round3(value: &Value) -> Result<Round3Output> {
    serde_json::from_value(value.clone()).context("round-3 schema")
}

pub fn validate_round1_output(value: &Value) -> Result<Round1Output> {
    let out = parse_round1(value)?;
    for (i, f) in out.findings.iter().enumerate() {
        if f.file.trim().is_empty() {
            bail!("finding[{i}]: file is required");
        }
        if f.title.trim().is_empty() || f.body.trim().is_empty() {
            bail!("finding[{i}]: title and body are required");
        }
        parse_severity(&f.severity).with_context(|| format!("finding[{i}]: invalid severity"))?;
    }
    Ok(out)
}

pub fn validate_round2_output(value: &Value) -> Result<Round2Output> {
    let out = parse_round2(value)?;
    for (i, b) in out.ballots.iter().enumerate() {
        if b.finding_id.trim().is_empty() {
            bail!("ballot[{i}]: finding_id is required");
        }
        parse_vote(&b.vote).with_context(|| format!("ballot[{i}]: invalid vote"))?;
        if b.note.trim().is_empty() && !b.vote.eq_ignore_ascii_case("abstain") {
            bail!("ballot[{i}]: note is required (grounding)");
        }
    }
    Ok(out)
}

pub fn validate_round3_output(value: &Value) -> Result<Round3Output> {
    let out = parse_round3(value)?;
    for (i, v) in out.verdicts.iter().enumerate() {
        if v.finding_id.trim().is_empty() {
            bail!("verdict[{i}]: finding_id is required");
        }
        parse_verdict(&v.verdict).with_context(|| format!("verdict[{i}]: invalid verdict"))?;
        if !(0.0..=1.0).contains(&v.confidence) {
            bail!("verdict[{i}]: confidence must be 0..1");
        }
        if v.rationale.trim().is_empty() {
            bail!("verdict[{i}]: rationale is required");
        }
    }
    Ok(out)
}

pub fn parse_severity(s: &str) -> Result<RiskLevel> {
    match s.to_ascii_lowercase().as_str() {
        "high" => Ok(RiskLevel::High),
        "med" | "medium" => Ok(RiskLevel::Medium),
        "low" => Ok(RiskLevel::Low),
        "info" => Ok(RiskLevel::Info),
        other => bail!("unknown severity: {other}"),
    }
}

pub fn parse_vote(s: &str) -> Result<()> {
    match s.to_ascii_lowercase().as_str() {
        "propose" | "keep" | "drop" | "merge" | "escalate" | "lower" | "abstain" | "flag" => Ok(()),
        other => bail!("unknown vote: {other}"),
    }
}

pub fn parse_verdict(s: &str) -> Result<()> {
    match s.to_ascii_lowercase().as_str() {
        "kept" | "escalated" | "merged" | "dropped" | "pending" => Ok(()),
        other => bail!("unknown verdict: {other}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn an_abstain_ballot_needs_no_note_whatever_its_case() {
        for vote in ["abstain", "Abstain", "ABSTAIN"] {
            let v = json!({ "ballots": [{ "finding_id": "f", "vote": vote, "note": "" }] });
            assert!(validate_round2_output(&v).is_ok(), "{vote}");
        }
        let v = json!({ "ballots": [{ "finding_id": "f", "vote": "Keep", "note": "" }] });
        assert!(validate_round2_output(&v).is_err());
    }

    #[test]
    fn rejects_round1_without_body() {
        let v = json!({ "findings": [{ "file": "a.rs", "title": "t", "body": "", "severity": "high" }] });
        assert!(validate_round1_output(&v).is_err());
    }

    #[test]
    fn accepts_med_severity_alias() {
        let v = json!({ "findings": [{ "file": "a.rs", "title": "t", "body": "b", "severity": "med" }] });
        assert!(validate_round1_output(&v).is_ok());
    }

    #[test]
    fn accepts_round1_payload_shaped_like_the_prompt_example() {
        let v = json!({
            "findings": [{
                "file": "src/lib.rs",
                "title": "Handle empty input",
                "body": "`src/lib.rs:42` indexes the first item without checking for an empty list.",
                "severity": "high",
                "confidence": 0.8,
                "tags": []
            }]
        });
        let parsed = validate_round1_output(&v).expect("omitted line is valid for a deleted line");
        assert_eq!(parsed.findings[0].line, None);
        assert_eq!(parsed.findings[0].confidence, Some(0.8));
    }

    #[test]
    fn round1_payload_with_pre_existing_parses() {
        let v = json!({"findings": [
            { "file": "a.rs", "line": 2, "title": "t", "body": "b", "severity": "high", "pre_existing": true },
            { "file": "a.rs", "line": 9, "title": "u", "body": "b", "severity": "low" }
        ]});
        let parsed = validate_round1_output(&v).unwrap();
        assert!(parsed.findings[0].pre_existing);
        assert!(!parsed.findings[1].pre_existing);
    }

    #[test]
    fn round1_payload_with_hunk_index_parses() {
        let v = json!({"findings": [
            { "file": "a.rs", "hunk_index": 1, "title": "t", "body": "b", "severity": "high" },
            { "file": "a.rs", "line": 9, "title": "u", "body": "b", "severity": "low" }
        ]});
        let parsed = validate_round1_output(&v).unwrap();
        assert_eq!(parsed.findings[0].hunk_index, Some(1));
        assert_eq!(parsed.findings[0].line, None);
        assert_eq!(parsed.findings[1].hunk_index, None);
    }

    #[test]
    fn rejects_negative_round1_line() {
        let v = json!({"findings": [{
            "file": "a.rs", "line": -2, "title": "t", "body": "b", "severity": "high"
        }]});
        assert!(parse_round1(&v).is_err());
    }

    #[test]
    fn rejects_string_round1_confidence() {
        let v = json!({"findings": [{
            "file": "a.rs", "line": 2, "title": "t", "body": "b", "severity": "high",
            "confidence": "0.8"
        }]});
        assert!(parse_round1(&v).is_err());
    }
}
