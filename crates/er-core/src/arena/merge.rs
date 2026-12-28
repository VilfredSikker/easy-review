use super::model::ArenaFinding;
use crate::review::RiskLevel;
use std::collections::{BTreeMap, BTreeSet};

const LINE_PROXIMITY: isize = 5;
const TITLE_JACCARD_THRESHOLD: f64 = 0.78;

pub fn propose_merge_candidates(findings: &mut [ArenaFinding]) {
    let n = findings.len();
    for i in 0..n {
        for j in (i + 1)..n {
            if should_propose_merge(&findings[i], &findings[j]) {
                if !findings[i].merge_candidates.contains(&findings[j].id) {
                    findings[i].merge_candidates.push(findings[j].id.clone());
                }
                if !findings[j].merge_candidates.contains(&findings[i].id) {
                    findings[j].merge_candidates.push(findings[i].id.clone());
                }
            }
        }
    }
}

fn should_propose_merge(a: &ArenaFinding, b: &ArenaFinding) -> bool {
    if a.file != b.file {
        return false;
    }
    if !lines_close(a.line, b.line) {
        return false;
    }
    if a.line.is_none() && b.line.is_none() && a.hunk_index != b.hunk_index {
        return false;
    }
    title_jaccard(&a.title, &b.title) >= TITLE_JACCARD_THRESHOLD
}

const fn lines_close(a: Option<usize>, b: Option<usize>) -> bool {
    match (a, b) {
        (Some(la), Some(lb)) => {
            let d = la.abs_diff(lb);
            d <= LINE_PROXIMITY as usize
        }
        (None, None) => true,
        _ => false,
    }
}

fn title_trigrams(s: &str) -> BTreeSet<String> {
    let lower: String = s.to_lowercase();
    let chars: Vec<char> = lower.chars().collect();
    if chars.len() < 3 {
        return BTreeSet::from([lower]);
    }
    chars
        .windows(3)
        .map(|w| w.iter().collect::<String>())
        .collect()
}

fn title_jaccard(a: &str, b: &str) -> f64 {
    let ta = title_trigrams(a);
    let tb = title_trigrams(b);
    if ta.is_empty() && tb.is_empty() {
        return 1.0;
    }
    let inter = ta.intersection(&tb).count() as f64;
    let union = ta.union(&tb).count() as f64;
    if union == 0.0 {
        1.0
    } else {
        inter / union
    }
}

pub fn findings_from_round1(
    proposals: &[(String, super::schema::Round1Output)],
) -> Vec<ArenaFinding> {
    let mut out: Vec<ArenaFinding> = Vec::new();
    for (reviewer_id, round) in proposals {
        for f in &round.findings {
            let id = super::identity::finding_id(&f.file, "", &f.title);
            let sev = super::schema::parse_severity(&f.severity).unwrap_or(RiskLevel::Medium);
            if let Some(existing) = out.iter_mut().find(|x| x.id == id) {
                if !existing.raised_by.contains(reviewer_id) {
                    existing.raised_by.push(reviewer_id.clone());
                    if let Some(log) = existing.rounds.iter_mut().find(|r| r.n == 1) {
                        log.log.push(super::model::Ballot {
                            reviewer: reviewer_id.clone(),
                            vote: super::model::Vote::Propose,
                            note: f.body.clone(),
                            merge_target: None,
                        });
                    }
                }
                existing.pre_existing &= f.pre_existing;
                raise_severity(existing, 1, sev);
            } else {
                let mut severity_by_round = BTreeMap::new();
                severity_by_round.insert(1, sev);
                out.push(ArenaFinding {
                    id,
                    file: f.file.clone(),
                    line: f.line,
                    hunk_index: f.hunk_index,
                    title: f.title.clone(),
                    body: f.body.clone(),
                    severity_by_round,
                    raised_by: vec![reviewer_id.clone()],
                    verdict: super::model::Verdict::Pending,
                    confidence: f.confidence.unwrap_or(0.5),
                    rationale: String::new(),
                    rounds: vec![super::model::RoundLog {
                        n: 1,
                        log: vec![super::model::Ballot {
                            reviewer: reviewer_id.clone(),
                            vote: super::model::Vote::Propose,
                            note: f.body.clone(),
                            merge_target: None,
                        }],
                    }],
                    merge_candidates: vec![],
                    merged_children: vec![],
                    evidence: vec![],
                    override_: None,
                    accepted_at: None,
                    pre_existing: f.pre_existing,
                });
            }
        }
    }
    propose_merge_candidates(&mut out);
    out
}

pub fn raise_severity(finding: &mut ArenaFinding, round: u8, severity: RiskLevel) {
    let worse = finding
        .severity_by_round
        .get(&round)
        .is_none_or(|current| severity_rank(*current) < severity_rank(severity));
    if worse {
        finding.severity_by_round.insert(round, severity);
    }
}

pub const fn severity_rank(s: RiskLevel) -> u8 {
    match s {
        RiskLevel::High => 3,
        RiskLevel::Medium => 2,
        RiskLevel::Low => 1,
        RiskLevel::Info => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proposes_candidates_for_similar_titles_same_file() {
        let mut findings = vec![
            ArenaFinding {
                id: "a".into(),
                file: "x.rs".into(),
                line: Some(10),
                hunk_index: None,
                title: "User input in map key".into(),
                body: "b1".into(),
                severity_by_round: BTreeMap::new(),
                raised_by: vec![],
                verdict: super::super::model::Verdict::Pending,
                confidence: 0.5,
                rationale: String::new(),
                rounds: vec![],
                merge_candidates: vec![],
                merged_children: vec![],
                evidence: vec![],
                override_: None,
                accepted_at: None,
                pre_existing: false,
            },
            ArenaFinding {
                id: "b".into(),
                file: "x.rs".into(),
                line: Some(12),
                hunk_index: None,
                title: "User input in map key".into(),
                body: "b2".into(),
                severity_by_round: BTreeMap::new(),
                raised_by: vec![],
                verdict: super::super::model::Verdict::Pending,
                confidence: 0.5,
                rationale: String::new(),
                rounds: vec![],
                merge_candidates: vec![],
                merged_children: vec![],
                evidence: vec![],
                override_: None,
                accepted_at: None,
                pre_existing: false,
            },
        ];
        propose_merge_candidates(&mut findings);
        assert!(findings[0].merge_candidates.contains(&"b".to_string()));
    }

    fn deleted_line_finding(id: &str, hunk_index: Option<usize>) -> ArenaFinding {
        ArenaFinding {
            id: id.into(),
            file: "x.rs".into(),
            line: None,
            hunk_index,
            title: "removed guard".into(),
            body: "b".into(),
            severity_by_round: BTreeMap::new(),
            raised_by: vec![],
            verdict: super::super::model::Verdict::Pending,
            confidence: 0.5,
            rationale: String::new(),
            rounds: vec![],
            merge_candidates: vec![],
            merged_children: vec![],
            evidence: vec![],
            override_: None,
            accepted_at: None,
            pre_existing: false,
        }
    }

    #[test]
    fn deleted_line_findings_in_different_hunks_are_not_merge_candidates() {
        let mut findings = vec![
            deleted_line_finding("a", Some(0)),
            deleted_line_finding("b", Some(2)),
        ];
        propose_merge_candidates(&mut findings);
        assert!(findings.iter().all(|f| f.merge_candidates.is_empty()));
    }

    #[test]
    fn deleted_line_findings_in_the_same_hunk_still_propose_merge() {
        let mut findings = vec![
            deleted_line_finding("a", Some(1)),
            deleted_line_finding("b", Some(1)),
        ];
        propose_merge_candidates(&mut findings);
        assert!(findings[0].merge_candidates.contains(&"b".to_string()));
    }

    #[test]
    fn merged_round1_claim_is_pre_existing_only_when_every_raiser_says_so() {
        use super::super::schema::{Round1Finding, Round1Output};
        let claim = |title: &str, pre_existing: bool| Round1Finding {
            file: "x.rs".into(),
            line: Some(4),
            hunk_index: None,
            title: title.into(),
            body: "b".into(),
            severity: "high".into(),
            confidence: None,
            tags: vec![],
            pre_existing,
        };
        let round = |claims: Vec<Round1Finding>| Round1Output { findings: claims };
        let proposals = vec![
            (
                "r1".to_string(),
                round(vec![claim("Shared", true), claim("Agreed", true)]),
            ),
            (
                "r2".to_string(),
                round(vec![claim("Shared", false), claim("Agreed", true)]),
            ),
            ("r3".to_string(), round(vec![claim("Shared", true)])),
        ];

        let merged = findings_from_round1(&proposals);
        let flag = |title: &str| {
            merged
                .iter()
                .find(|f| f.title == title)
                .map(|f| (f.raised_by.len(), f.pre_existing))
        };

        assert_eq!(
            flag("Shared"),
            Some((3, false)),
            "one raiser tied it to the change"
        );
        assert_eq!(
            flag("Agreed"),
            Some((2, true)),
            "every raiser called it old"
        );
    }

    #[test]
    fn a_claim_two_reviewers_propose_is_confirmed_by_the_round1_quorum() {
        use super::super::schema::{Round1Finding, Round1Output};
        let claim = || Round1Finding {
            file: "f.rs".into(),
            line: Some(4),
            hunk_index: None,
            title: "Unchecked index".into(),
            body: "b".into(),
            severity: "high".into(),
            confidence: None,
            tags: vec![],
            pre_existing: false,
        };
        let round = || Round1Output {
            findings: vec![claim(), claim()],
        };
        let proposals = vec![("a".to_string(), round()), ("b".to_string(), round())];

        let merged = findings_from_round1(&proposals);
        let quorum = super::super::voting::quorum_from_findings(&merged, 1);

        assert_eq!(merged.len(), 1);
        assert_eq!(quorum.confirmed.len(), 1);
        let reviewers: Vec<&str> = merged[0].rounds[0]
            .log
            .iter()
            .map(|b| b.reviewer.as_str())
            .collect();
        assert_eq!(reviewers, ["a", "b"], "one Propose ballot per reviewer");
    }

    #[test]
    fn merged_round1_claim_keeps_the_first_raisers_hunk_index() {
        use super::super::schema::{Round1Finding, Round1Output};
        let claim = |title: &str, hunk_index: Option<usize>| Round1Finding {
            file: "x.rs".into(),
            line: None,
            hunk_index,
            title: title.into(),
            body: "b".into(),
            severity: "high".into(),
            confidence: None,
            tags: vec![],
            pre_existing: false,
        };
        let round = |claims: Vec<Round1Finding>| Round1Output { findings: claims };
        let proposals = vec![
            (
                "r1".to_string(),
                round(vec![claim("Disagree", Some(2)), claim("Late", None)]),
            ),
            (
                "r2".to_string(),
                round(vec![claim("Disagree", Some(5)), claim("Late", Some(3))]),
            ),
            ("r3".to_string(), round(vec![claim("Alone", Some(1))])),
        ];

        let merged = findings_from_round1(&proposals);
        let hunk = |title: &str| {
            merged
                .iter()
                .find(|f| f.title == title)
                .map(|f| f.hunk_index)
        };

        assert_eq!(
            hunk("Disagree"),
            Some(Some(2)),
            "the first raiser's hunk wins"
        );
        assert_eq!(hunk("Late"), Some(None), "a later raiser never fills it in");
        assert_eq!(hunk("Alone"), Some(Some(1)));
    }
}
