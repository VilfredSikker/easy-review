use crate::review::{Confidence, Finding, FindingMark};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct OpenFindings {
    pub must_fix: usize,
    pub nits: usize,
    pub pre_existing: usize,
}

impl OpenFindings {
    pub fn of<'a>(
        rows: impl IntoIterator<Item = (&'a str, &'a Finding)>,
        escalated: impl Fn(&str, &Finding) -> bool,
    ) -> Self {
        let mut open = Self::default();
        for (path, finding) in rows {
            if !is_open(finding, escalated(path, finding)) {
                continue;
            }
            match finding.mark() {
                Some(FindingMark::Important) => open.must_fix += 1,
                Some(FindingMark::Nit) => open.nits += 1,
                Some(FindingMark::PreExisting) => open.pre_existing += 1,
                None => {}
            }
        }
        open
    }

    pub const fn is_empty(&self) -> bool {
        self.must_fix == 0 && self.nits == 0 && self.pre_existing == 0
    }
}

pub fn is_open(finding: &Finding, escalated: bool) -> bool {
    !finding.resolved && (escalated || !matches!(finding.confidence, Confidence::Dropped))
}

pub fn must_fix<'a>(
    rows: impl IntoIterator<Item = (&'a str, &'a Finding)>,
    escalated: impl Fn(&str, &Finding) -> bool,
) -> Vec<(&'a str, &'a Finding)> {
    rows.into_iter()
        .filter(|(path, finding)| {
            is_open(finding, escalated(path, finding))
                && finding.mark() == Some(FindingMark::Important)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn finding(id: &str, severity: &str, extra: serde_json::Value) -> Finding {
        let mut row = serde_json::json!({ "id": id, "severity": severity, "title": id });
        if let (Some(row), Some(extra)) = (row.as_object_mut(), extra.as_object()) {
            row.extend(extra.clone());
        }
        serde_json::from_value(row).unwrap()
    }

    fn count(findings: &[Finding]) -> OpenFindings {
        OpenFindings::of(findings.iter().map(|f| ("a.rs", f)), |_, _| false)
    }

    #[test]
    fn splits_must_fix_nits_and_pre_existing() {
        let none = serde_json::json!({});
        let findings = [
            finding("h", "high", none.clone()),
            finding("m", "medium", none.clone()),
            finding("l", "low", none.clone()),
            finding("i", "info", none.clone()),
            finding("p", "high", serde_json::json!({ "pre_existing": true })),
            finding("prof", "high", serde_json::json!({ "lens": "professor" })),
        ];
        assert_eq!(
            count(&findings),
            OpenFindings {
                must_fix: 2,
                nits: 2,
                pre_existing: 1,
            }
        );
    }

    #[test]
    fn resolved_and_dropped_are_not_open() {
        let findings = [
            finding("r", "high", serde_json::json!({ "resolved": true })),
            finding("d", "high", serde_json::json!({ "confidence": "dropped" })),
        ];
        assert!(count(&findings).is_empty());
        let escalated = OpenFindings::of(findings.iter().map(|f| ("a.rs", f)), |_, f| f.id == "d");
        assert_eq!(escalated.must_fix, 1, "an escalated drop stays open");
    }

    #[test]
    fn count_ignores_the_gate() {
        let findings = [
            finding(
                "t",
                "high",
                serde_json::json!({ "confidence": "tentative" }),
            ),
            finding(
                "n",
                "high",
                serde_json::json!({ "confidence": "informational" }),
            ),
            finding(
                "c",
                "high",
                serde_json::json!({ "confidence": "confirmed" }),
            ),
        ];
        assert_eq!(count(&findings).must_fix, 3);
    }

    #[test]
    fn must_fix_keeps_only_open_important_rows() {
        let findings = [
            finding("h", "high", serde_json::json!({})),
            finding("l", "low", serde_json::json!({})),
            finding("p", "high", serde_json::json!({ "pre_existing": true })),
            finding("r", "high", serde_json::json!({ "resolved": true })),
        ];
        let ids: Vec<_> = must_fix(findings.iter().map(|f| ("a.rs", f)), |_, _| false)
            .into_iter()
            .map(|(_, f)| f.id.as_str())
            .collect();
        assert_eq!(ids, ["h"]);
    }
}
