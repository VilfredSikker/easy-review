use er_core::ai_state::AiState;
use er_core::file_rows::finding_is_escalated;
use er_core::open_findings::OpenFindings;
use er_core::review::Finding;
use er_protocol as wire;

use super::{count, projected_findings};

pub fn open_findings(ai: &AiState) -> (OpenFindings, bool) {
    let (active, _, _) = projected_findings(ai);
    let open = OpenFindings::of(active, |path, finding| {
        finding_is_escalated(ai, path, finding)
    });
    let all_answered = ai.review.is_some() && !ai.is_stale && open.is_empty();
    (open, all_answered)
}

pub(crate) fn open_rows(ai: &AiState) -> Vec<(&str, &Finding)> {
    let (active, _, _) = projected_findings(ai);
    active
        .into_iter()
        .filter(|(path, finding)| {
            er_core::open_findings::is_open(finding, finding_is_escalated(ai, path, finding))
                && finding.mark().is_some()
        })
        .collect()
}

pub(crate) fn open_must_fix(ai: &AiState) -> Vec<(&str, &Finding)> {
    let (active, _, _) = projected_findings(ai);
    er_core::open_findings::must_fix(active, |path, finding| {
        finding_is_escalated(ai, path, finding)
    })
}

pub(super) fn open_counts(ai: &AiState) -> wire::OpenFindingCounts {
    let (open, all_answered) = open_findings(ai);
    wire::OpenFindingCounts {
        must_fix: count(open.must_fix),
        nits: count(open.nits),
        pre_existing: count(open.pre_existing),
        all_answered,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn state(findings: serde_json::Value) -> AiState {
        let review = serde_json::from_value(json!({
            "version": 1, "diff_hash": "h",
            "files": { "a.rs": { "risk": "high", "findings": findings } },
        }))
        .unwrap();
        let mut ai = AiState::default();
        ai.review = Some(review);
        ai
    }

    #[test]
    fn open_counts_collapsed_duplicates_once() {
        let mut ai = state(json!([
            { "id": "g-1", "severity": "high", "title": "Leak", "line_start": 3, "confidence": "confirmed" },
            { "id": "s-1", "severity": "high", "title": "Leak", "line_start": 3, "lens": "security" },
            { "id": "n-1", "severity": "low", "title": "Name", "line_start": 9 },
        ]));
        let (open, _) = open_findings(&ai);
        assert_eq!(
            (open.must_fix, open.nits),
            (2, 1),
            "ungraded rows stand apart"
        );
        ai.arbiter_graded_keys
            .insert(er_core::identity::finding_key(
                "a.rs",
                Some(3),
                None,
                "Leak",
            ));
        let (open, _) = open_findings(&ai);
        assert_eq!((open.must_fix, open.nits), (1, 1));
        assert_eq!(open_must_fix(&ai).len(), 1);
    }

    #[test]
    fn all_answered_needs_a_fresh_review() {
        assert!(!open_findings(&AiState::default()).1, "no review");
        let mut ai = state(json!([
            { "id": "f-1", "severity": "high", "title": "Fixed", "resolved": true },
            { "id": "f-2", "severity": "medium", "title": "Wrong", "confidence": "dropped" },
        ]));
        assert!(open_findings(&ai).1);
        ai.is_stale = true;
        assert!(!open_findings(&ai).1, "a stale review answers nothing");
        let open = state(json!([{ "id": "n-1", "severity": "info", "title": "Nit" }]));
        assert!(!open_findings(&open).1, "an open nit is not answered");
    }
}
