use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::artifact::Artifact;
use crate::dispositions::{DispositionKind, FindingDispositions};
use crate::identity::no_repeat_key;
use crate::review::{Confidence, ErReview, Finding, FindingMark};
use crate::review_flow::FlowDepth;

pub const ROUND_CAP: usize = 3;

#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum RoundKind {
    #[default]
    Full,
    ChangesOnly,
    FullByHand,
}

impl RoundKind {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Full => "full",
            Self::ChangesOnly => "changes only",
            Self::FullByHand => "full, by hand",
        }
    }
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde's skip_serializing_if passes the field by reference"
)]
const fn is_zero(value: &u32) -> bool {
    *value == 0
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct ReviewRound {
    #[serde(default)]
    pub n: u32,
    #[serde(default)]
    pub kind: RoundKind,
    #[serde(default)]
    pub depth: FlowDepth,
    #[serde(default)]
    pub diff_hash: String,
    #[serde(default)]
    pub file_hashes: BTreeMap<String, String>,
    #[serde(default)]
    pub started_at: String,
    #[serde(default)]
    pub finished_at: String,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub raised: BTreeSet<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub patterns: Vec<String>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub blocking_open: u32,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub passed: bool,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub not_posted: u32,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub late_accepted: BTreeSet<String>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub late_raised: BTreeSet<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum LedgerState {
    Raised,
    Fixed,
    Promoted,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct LedgerEntry {
    pub state: LedgerState,
    #[serde(default)]
    pub pattern: String,
    #[serde(default)]
    pub round: u32,
    #[serde(default)]
    pub recurring: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub at: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct StepBack {
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub after_round: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub patterns: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct PendingRound {
    #[serde(default)]
    pub kind: RoundKind,
    #[serde(default)]
    pub diff_hash: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub file_hashes: BTreeMap<String, String>,
    #[serde(default)]
    pub started_at: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[schemars(
    description = "The review rounds er counted for one view, and what became of each finding key across them."
)]
pub struct ReviewRounds {
    #[serde(default)]
    pub rounds: Vec<ReviewRound>,
    #[serde(default)]
    pub ledger: BTreeMap<String, LedgerEntry>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rounds_to_pass: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step_back: Option<StepBack>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending: Option<PendingRound>,
}

impl Artifact for ReviewRounds {
    const KIND: &'static str = "review-rounds";
    const VERSION: u32 = 1;
    const FILE: &'static str = "review-rounds.json";
    type Slot = ();
}

impl ReviewRounds {
    pub fn rounds_started(&self) -> u32 {
        let started = self.rounds.len() + usize::from(self.pending.is_some());
        u32::try_from(started).unwrap_or(u32::MAX)
    }

    pub fn rounds_started_by(&self, at: &str) -> u32 {
        let recorded = self
            .rounds
            .iter()
            .filter(|round| round.started_at.as_str() <= at)
            .count();
        let pending = self
            .pending
            .as_ref()
            .is_some_and(|pending| pending.started_at.as_str() <= at);
        u32::try_from(recorded + usize::from(pending)).unwrap_or(u32::MAX)
    }

    fn earlier_generation(&self, entry: &LedgerEntry, started: u32) -> bool {
        if entry.at.is_empty() {
            entry.round < started
        } else {
            self.rounds_started_by(&entry.at) < started
        }
    }

    pub fn last_round(&self) -> Option<&ReviewRound> {
        self.rounds.last()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dismissal {
    pub key: String,
    pub fixed: bool,
    pub recorded_at: String,
}

pub fn dismissals(held: &FindingDispositions) -> Vec<Dismissal> {
    held.dispositions
        .iter()
        .map(|record| Dismissal {
            key: if record.repeat_key.is_empty() {
                no_repeat_key(&record.file, &record.title)
            } else {
                record.repeat_key.clone()
            },
            fixed: record.kind == DispositionKind::Fixed,
            recorded_at: record.recorded_at.clone(),
        })
        .collect()
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RepeatEffect {
    pub not_posted: usize,
    pub recurring: usize,
}

// ADR 0107
pub fn apply_no_repeat(
    review: &mut ErReview,
    rounds: &ReviewRounds,
    dismissed: &[Dismissal],
) -> RepeatEffect {
    let mut effect = RepeatEffect::default();
    let started = rounds.rounds_started();
    if started == 0 {
        return effect;
    }
    let before_this_round =
        |dismissal: &Dismissal| rounds.rounds_started_by(&dismissal.recorded_at) < started;
    for (path, file_review) in &mut review.files {
        for finding in &mut file_review.findings {
            if !finding.is_active() {
                continue;
            }
            let key = no_repeat_key(path, &finding.title);
            let entry = rounds.ledger.get(&key);
            let came_back = entry.is_some_and(|entry| entry.recurring);
            let ledger = entry.filter(|entry| rounds.earlier_generation(entry, started));
            let answered = |fixed: bool| {
                dismissed
                    .iter()
                    .any(|d| d.key == key && d.fixed == fixed && before_this_round(d))
            };
            if ledger.is_some_and(|entry| entry.state == LedgerState::Promoted) || answered(false) {
                finding.confidence = Confidence::Dropped;
                effect.not_posted += 1;
            } else if came_back
                || ledger.is_some_and(|entry| entry.state == LedgerState::Fixed)
                || answered(true)
            {
                finding.recurring = true;
                effect.recurring += 1;
            }
        }
    }
    effect
}

// ADR 0107
pub fn mark_promoted(rounds: &mut ReviewRounds, file: &str, finding: &Finding, now: &str) {
    let round = rounds.rounds_started_by(now);
    let key = no_repeat_key(file, &finding.title);
    let prior = rounds.ledger.get(&key);
    let pattern = if finding.pattern.is_empty() {
        prior.map(|entry| entry.pattern.clone()).unwrap_or_default()
    } else {
        finding.pattern.clone()
    };
    let recurring = prior.is_some_and(|entry| entry.recurring);
    rounds.ledger.insert(
        key,
        LedgerEntry {
            state: LedgerState::Promoted,
            pattern,
            round,
            recurring,
            at: now.to_string(),
        },
    );
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RoundPlan {
    Full,
    FullByHand,
    ChangesOnly { paths: Vec<String> },
    StepBack(StepBack),
    NothingChanged,
}

pub fn is_blocking(finding: &Finding) -> bool {
    finding.is_active() && finding.mark() == Some(FindingMark::Important)
}

pub fn pattern_label(finding: &Finding) -> String {
    let pattern = finding.pattern.trim();
    if pattern.is_empty() {
        finding.title.trim().to_string()
    } else {
        pattern.to_string()
    }
}

fn cap_reached(rounds: &ReviewRounds) -> bool {
    rounds.rounds.len() >= ROUND_CAP
        && rounds.rounds[rounds.rounds.len() - ROUND_CAP..]
            .iter()
            .all(|round| !round.passed)
}

fn step_back_patterns(rounds: &ReviewRounds) -> Vec<String> {
    let recent = &rounds.rounds[rounds.rounds.len().saturating_sub(ROUND_CAP)..];
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for pattern in recent.iter().flat_map(|round| &round.patterns) {
        *counts.entry(pattern.as_str()).or_default() += 1;
    }
    let mut patterns: Vec<(&str, usize)> = counts.into_iter().collect();
    patterns.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));
    patterns
        .into_iter()
        .map(|(pattern, _)| pattern.to_string())
        .collect()
}

pub fn plan_next_round(
    rounds: &ReviewRounds,
    diff_hash: &str,
    file_hashes: &BTreeMap<String, String>,
    by_hand: bool,
    now: &str,
) -> RoundPlan {
    if by_hand {
        return RoundPlan::FullByHand;
    }
    let Some(last) = rounds.last_round() else {
        return RoundPlan::Full;
    };
    if cap_reached(rounds) {
        let kept = rounds
            .step_back
            .clone()
            .filter(|step_back| step_back.after_round == last.n);
        return RoundPlan::StepBack(kept.unwrap_or_else(|| StepBack {
            created_at: now.to_string(),
            after_round: last.n,
            patterns: step_back_patterns(rounds),
        }));
    }
    if last.diff_hash == diff_hash {
        return RoundPlan::NothingChanged;
    }
    if last.file_hashes.is_empty() {
        return RoundPlan::Full;
    }
    let paths: BTreeSet<&String> = last
        .file_hashes
        .keys()
        .chain(file_hashes.keys())
        .filter(|path| last.file_hashes.get(*path) != file_hashes.get(*path))
        .collect();
    if paths.is_empty() {
        return RoundPlan::NothingChanged;
    }
    RoundPlan::ChangesOnly {
        paths: paths.into_iter().cloned().collect(),
    }
}

pub const fn changes_only_depth(depth: FlowDepth) -> FlowDepth {
    match depth {
        FlowDepth::Deep => FlowDepth::Standard,
        other => other,
    }
}

pub fn start_round(rounds: &mut ReviewRounds, pending: PendingRound) -> Option<StepBack> {
    rounds.pending = Some(pending);
    rounds.step_back.take()
}

pub fn abandon_round(
    rounds: &mut ReviewRounds,
    pending: &PendingRound,
    step_back: Option<StepBack>,
) {
    if rounds.pending.as_ref() != Some(pending) {
        return;
    }
    rounds.pending = None;
    if rounds.step_back.is_none() {
        rounds.step_back = step_back;
    }
}

pub fn last_round_start(rounds: &ReviewRounds) -> Option<(PendingRound, FlowDepth)> {
    rounds.last_round().map(|round| {
        (
            PendingRound {
                kind: round.kind,
                diff_hash: round.diff_hash.clone(),
                file_hashes: round.file_hashes.clone(),
                started_at: round.started_at.clone(),
            },
            round.depth,
        )
    })
}

struct Outcome {
    raised: BTreeMap<String, String>,
    seen: BTreeSet<String>,
    patterns: BTreeSet<String>,
    blocking_open: usize,
}

fn outcome(review: Option<&ErReview>, late: &BTreeSet<String>) -> Outcome {
    let mut outcome = Outcome {
        raised: BTreeMap::new(),
        seen: BTreeSet::new(),
        patterns: BTreeSet::new(),
        blocking_open: 0,
    };
    let rows = review
        .into_iter()
        .flat_map(|review| &review.files)
        .flat_map(|(path, file)| file.findings.iter().map(move |row| (path, row)));
    for (path, row) in rows {
        let key = no_repeat_key(path, &row.title);
        outcome.seen.insert(key.clone());
        if !row.is_active() || late.contains(&row.id) {
            continue;
        }
        if is_blocking(row) {
            outcome.blocking_open += 1;
            outcome.patterns.insert(pattern_label(row));
        }
        outcome.raised.insert(key, row.pattern.clone());
    }
    outcome
}

// ADR 0107
pub fn record_round(
    rounds: &mut ReviewRounds,
    start: &PendingRound,
    depth: FlowDepth,
    review: Option<&ErReview>,
    not_posted: usize,
    now: &str,
) -> u32 {
    record_round_without(
        rounds,
        start,
        depth,
        review,
        &BTreeSet::new(),
        not_posted,
        now,
    )
}

// ADR 0141
pub fn record_round_without(
    rounds: &mut ReviewRounds,
    start: &PendingRound,
    depth: FlowDepth,
    review: Option<&ErReview>,
    late: &BTreeSet<String>,
    not_posted: usize,
    now: &str,
) -> u32 {
    let replaces = rounds
        .last_round()
        .is_some_and(|last| last.diff_hash == start.diff_hash);
    let index = if replaces {
        rounds.rounds.len() - 1
    } else {
        rounds.rounds.len()
    };
    let n = u32::try_from(index + 1).unwrap_or(u32::MAX);
    let previous_raised = index
        .checked_sub(1)
        .and_then(|before| rounds.rounds.get(before))
        .map(|round| &round.raised - &round.late_raised)
        .unwrap_or_default();
    let outcome = outcome(review, late);

    for (key, pattern) in &outcome.raised {
        let prior = rounds.ledger.get(key);
        if prior.is_some_and(|entry| entry.state == LedgerState::Promoted) {
            continue;
        }
        let fixed_earlier = prior.is_some_and(|entry| {
            entry.state == LedgerState::Fixed && !(replaces && entry.round == n)
        });
        let recurring = fixed_earlier || prior.is_some_and(|entry| entry.recurring);
        rounds.ledger.insert(
            key.clone(),
            LedgerEntry {
                state: LedgerState::Raised,
                pattern: pattern.clone(),
                round: n,
                recurring,
                at: start.started_at.clone(),
            },
        );
    }
    for key in previous_raised.iter() {
        if outcome.seen.contains(key) {
            continue;
        }
        let entry = rounds.ledger.entry(key.clone()).or_insert(LedgerEntry {
            state: LedgerState::Raised,
            pattern: String::new(),
            round: n,
            recurring: false,
            at: String::new(),
        });
        if entry.state == LedgerState::Promoted {
            continue;
        }
        entry.state = LedgerState::Fixed;
        entry.round = n;
        entry.at.clone_from(&start.started_at);
    }

    let passed = outcome.blocking_open == 0;
    let round = ReviewRound {
        n,
        kind: start.kind,
        depth,
        diff_hash: start.diff_hash.clone(),
        file_hashes: start.file_hashes.clone(),
        started_at: start.started_at.clone(),
        finished_at: now.to_string(),
        raised: outcome.raised.into_keys().collect(),
        patterns: outcome.patterns.into_iter().collect(),
        blocking_open: u32::try_from(outcome.blocking_open).unwrap_or(u32::MAX),
        passed,
        not_posted: u32::try_from(not_posted).unwrap_or(u32::MAX),
        late_accepted: BTreeSet::new(),
        late_raised: BTreeSet::new(),
    };
    if replaces {
        rounds.rounds[index] = round;
    } else {
        rounds.rounds.push(round);
    }
    rounds.rounds_to_pass = first_passing_round(rounds);
    if rounds.pending.as_ref() == Some(start) {
        rounds.pending = None;
    }
    n
}

// ADR 0141
pub fn round_of_run<'a>(
    rounds: &'a ReviewRounds,
    diff_hash: &str,
    run_started_at: &str,
) -> Option<&'a ReviewRound> {
    let mut on_diff = rounds
        .rounds
        .iter()
        .filter(|round| round.diff_hash == diff_hash);
    let started = |round: &&ReviewRound| round.started_at.as_str() <= run_started_at;
    on_diff
        .clone()
        .rev()
        .find(started)
        .or_else(|| on_diff.next())
}

// ADR 0141
pub fn add_late_findings(
    rounds: &mut ReviewRounds,
    n: u32,
    review: Option<&ErReview>,
    late: &BTreeSet<String>,
) {
    let Some(round) = rounds.rounds.iter_mut().find(|round| round.n == n) else {
        return;
    };
    let rows = review
        .into_iter()
        .flat_map(|review| &review.files)
        .flat_map(|(path, file)| file.findings.iter().map(move |row| (path, row)))
        .filter(|(_, row)| row.is_active() && late.contains(&row.id));
    for (path, row) in rows {
        let key = no_repeat_key(path, &row.title);
        if round.raised.insert(key.clone()) {
            round.late_raised.insert(key);
        }
        if !round.late_accepted.insert(row.id.clone()) || !is_blocking(row) {
            continue;
        }
        round.blocking_open = round.blocking_open.saturating_add(1);
        round.passed = false;
        let pattern = pattern_label(row);
        if !round.patterns.contains(&pattern) {
            round.patterns.push(pattern);
            round.patterns.sort();
        }
    }
    rounds.rounds_to_pass = first_passing_round(rounds);
}

fn first_passing_round(rounds: &ReviewRounds) -> Option<u32> {
    rounds
        .rounds
        .iter()
        .find(|round| round.passed)
        .map(|round| round.n)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::review::ErFileReview;
    use std::collections::HashMap;

    fn finding(title: &str, line: usize) -> Finding {
        serde_json::from_value(serde_json::json!({
            "id": format!("f-{line}"),
            "severity": "high",
            "title": title,
            "line_start": line,
            "confidence": "confirmed",
        }))
        .unwrap()
    }

    fn review(rows: Vec<Finding>) -> ErReview {
        ErReview {
            version: 1,
            diff_hash: "h2".to_string(),
            created_at: String::new(),
            base_branch: String::new(),
            head_branch: String::new(),
            files: HashMap::from([(
                "src/a.rs".to_string(),
                ErFileReview {
                    risk: crate::review::RiskLevel::High,
                    risk_reason: String::new(),
                    summary: String::new(),
                    findings: rows,
                },
            )]),
            file_hashes: HashMap::new(),
        }
    }

    fn round(n: u32, started_at: &str) -> ReviewRound {
        ReviewRound {
            n,
            started_at: started_at.to_string(),
            ..ReviewRound::default()
        }
    }

    fn rounds(started: &[&str]) -> ReviewRounds {
        ReviewRounds {
            rounds: started
                .iter()
                .zip(1..)
                .map(|(at, n)| round(n, at))
                .collect(),
            ..ReviewRounds::default()
        }
    }

    fn dismissal(title: &str, fixed: bool, recorded_at: &str) -> Dismissal {
        Dismissal {
            key: no_repeat_key("src/a.rs", title),
            fixed,
            recorded_at: recorded_at.to_string(),
        }
    }

    fn rows(review: &ErReview) -> &[Finding] {
        &review.files["src/a.rs"].findings
    }

    #[test]
    fn no_repeat_key_ignores_line() {
        let mut review = review(vec![finding("Missing null check", 400)]);
        let effect = apply_no_repeat(
            &mut review,
            &rounds(&["2026-12-01T00:00:00Z", "2026-12-03T00:00:00Z"]),
            &[dismissal(
                "missing  NULL check",
                false,
                "2026-12-02T00:00:00Z",
            )],
        );
        assert_eq!(effect.not_posted, 1);
        assert_eq!(rows(&review)[0].confidence, Confidence::Dropped);
    }

    #[test]
    fn dismissed_key_hidden_and_counted() {
        let mut review = review(vec![finding("claim", 1), finding("other", 2)]);
        let effect = apply_no_repeat(
            &mut review,
            &rounds(&["2026-12-01T00:00:00Z", "2026-12-03T00:00:00Z"]),
            &[dismissal("claim", false, "2026-12-02T00:00:00Z")],
        );
        assert_eq!(
            effect,
            RepeatEffect {
                not_posted: 1,
                recurring: 0
            }
        );
        let rows = rows(&review);
        assert!(!rows[0].is_active());
        assert!(rows[1].is_active());
        assert!(!rows[0].recurring);
    }

    #[test]
    fn a_dismissal_in_the_latest_round_hides_nothing() {
        let mut review = review(vec![finding("claim", 7)]);
        let effect = apply_no_repeat(
            &mut review,
            &rounds(&["2026-12-01T00:00:00Z"]),
            &[
                dismissal("claim", false, "2026-12-02T00:00:00Z"),
                dismissal("claim", true, "2026-12-02T00:00:00Z"),
            ],
        );
        assert_eq!(effect, RepeatEffect::default());
        assert!(rows(&review)[0].is_active());
        assert!(!rows(&review)[0].recurring);
    }

    #[test]
    fn without_a_counted_round_nothing_is_hidden() {
        let mut review = review(vec![finding("claim", 1)]);
        let effect = apply_no_repeat(
            &mut review,
            &ReviewRounds::default(),
            &[dismissal("claim", false, "")],
        );
        assert_eq!(effect, RepeatEffect::default());
        assert!(rows(&review)[0].is_active());
    }

    #[test]
    fn promoted_key_hidden() {
        let mut held = rounds(&["2026-12-01T00:00:00Z"]);
        mark_promoted(
            &mut held,
            "src/a.rs",
            &finding("claim", 3),
            "2026-12-02T00:00:00Z",
        );
        assert_eq!(held.ledger.values().next().map(|e| e.round), Some(1));

        let mut same_round = review(vec![finding("claim", 9)]);
        assert_eq!(
            apply_no_repeat(&mut same_round, &held, &[]),
            RepeatEffect::default()
        );

        held.rounds.push(round(2, "2026-12-03T00:00:00Z"));
        let mut later = review(vec![finding("claim", 9)]);
        let effect = apply_no_repeat(&mut later, &held, &[]);
        assert_eq!(effect.not_posted, 1);
        assert_eq!(rows(&later)[0].confidence, Confidence::Dropped);
    }

    fn running_second_round() -> ReviewRounds {
        let mut held = rounds(&["2026-12-01T00:00:00Z", "2026-12-03T00:00:00Z"]);
        held.rounds[0].finished_at = "2026-12-01T01:00:00Z".to_string();
        held
    }

    fn hidden(held: &ReviewRounds, dismissed: &[Dismissal]) -> bool {
        let mut review = review(vec![finding("claim", 9)]);
        let effect = apply_no_repeat(&mut review, held, dismissed);
        let row = &rows(&review)[0];
        assert_eq!(effect.not_posted == 1, !row.is_active());
        !row.is_active()
    }

    #[test]
    fn a_dismissal_before_a_round_started_hides_the_claim_while_that_round_runs() {
        let held = running_second_round();
        assert!(held.rounds[1].finished_at.is_empty());
        assert!(hidden(
            &held,
            &[dismissal("claim", false, "2026-12-02T00:00:00Z")]
        ));
    }

    #[test]
    fn a_dismissal_after_a_round_started_leaves_that_rounds_rows_alone() {
        assert!(!hidden(
            &running_second_round(),
            &[dismissal("claim", false, "2026-12-03T00:00:01Z")]
        ));
    }

    #[test]
    fn a_dismissal_in_the_second_a_round_started_shows_the_claim_once_more() {
        let held = running_second_round();
        assert!(!hidden(
            &held,
            &[dismissal("claim", false, "2026-12-03T00:00:00Z")]
        ));
        let mut next = held;
        next.rounds.push(round(3, "2026-12-04T00:00:00Z"));
        assert!(hidden(
            &next,
            &[dismissal("claim", false, "2026-12-03T00:00:00Z")]
        ));
    }

    fn promoted_at(at: &str) -> ReviewRounds {
        let mut held = running_second_round();
        mark_promoted(&mut held, "src/a.rs", &finding("claim", 3), at);
        held
    }

    #[test]
    fn a_promotion_before_a_round_started_hides_the_claim_while_that_round_runs() {
        assert!(hidden(&promoted_at("2026-12-02T00:00:00Z"), &[]));
    }

    #[test]
    fn a_promotion_after_a_round_started_leaves_that_rounds_rows_alone() {
        assert!(!hidden(&promoted_at("2026-12-03T00:00:01Z"), &[]));
    }

    #[test]
    fn a_promotion_in_the_second_a_round_started_shows_the_claim_once_more() {
        let held = promoted_at("2026-12-03T00:00:00Z");
        assert_eq!(held.ledger.values().next().map(|e| e.round), Some(2));
        assert!(!hidden(&held, &[]));
    }

    #[test]
    fn fixed_outcome_returns_as_recurring() {
        let mut review = review(vec![finding("claim", 5)]);
        let effect = apply_no_repeat(
            &mut review,
            &rounds(&["2026-12-01T00:00:00Z", "2026-12-03T00:00:00Z"]),
            &[dismissal("claim", true, "2026-12-02T00:00:00Z")],
        );
        assert_eq!(
            effect,
            RepeatEffect {
                not_posted: 0,
                recurring: 1
            }
        );
        let row = &rows(&review)[0];
        assert!(row.is_active());
        assert!(row.recurring);
    }

    #[test]
    fn a_fixed_ledger_key_that_returns_is_recurring() {
        let mut held = rounds(&["2026-12-01T00:00:00Z", "2026-12-03T00:00:00Z"]);
        held.ledger.insert(
            no_repeat_key("src/a.rs", "claim"),
            LedgerEntry {
                state: LedgerState::Fixed,
                pattern: String::new(),
                round: 1,
                recurring: false,
                at: String::new(),
            },
        );
        let mut review = review(vec![finding("claim", 5)]);
        assert_eq!(apply_no_repeat(&mut review, &held, &[]).recurring, 1);
    }

    #[test]
    fn a_dropped_or_resolved_row_is_left_alone() {
        let mut dropped = finding("claim", 1);
        dropped.confidence = Confidence::Dropped;
        let mut resolved = finding("claim", 2);
        resolved.resolved = true;
        let mut review = review(vec![dropped, resolved]);
        let effect = apply_no_repeat(
            &mut review,
            &rounds(&["2026-12-01T00:00:00Z", "2026-12-03T00:00:00Z"]),
            &[
                dismissal("claim", false, "2026-12-02T00:00:00Z"),
                dismissal("claim", true, "2026-12-02T00:00:00Z"),
            ],
        );
        assert_eq!(effect, RepeatEffect::default());
        assert!(rows(&review)[1].resolved);
        assert!(!rows(&review)[1].recurring);
    }

    #[test]
    fn dismissals_read_the_repeat_key_and_fall_back_to_file_and_title() {
        let held: FindingDispositions = serde_json::from_value(serde_json::json!({
            "dispositions": [
                {"key": "k1", "file": "src/a.rs", "title": "Claim", "kind": "wrong", "recorded_at": "t1"},
                {"key": "k2", "repeat_key": "rk", "file": "src/a.rs", "title": "x", "kind": "fixed"}
            ]
        }))
        .unwrap();
        assert_eq!(
            dismissals(&held),
            [
                Dismissal {
                    key: no_repeat_key("src/a.rs", "claim"),
                    fixed: false,
                    recorded_at: "t1".to_string(),
                },
                Dismissal {
                    key: "rk".to_string(),
                    fixed: true,
                    recorded_at: String::new(),
                },
            ]
        );
    }

    #[test]
    fn an_empty_record_reads_and_writes_in_key_order() {
        let held: ReviewRounds = serde_json::from_value(serde_json::json!({})).unwrap();
        assert_eq!(held, ReviewRounds::default());
        let mut held = rounds(&["2026-12-01T00:00:00Z"]);
        mark_promoted(
            &mut held,
            "src/b.rs",
            &finding("b", 1),
            "2026-12-02T00:00:00Z",
        );
        mark_promoted(
            &mut held,
            "src/a.rs",
            &finding("a", 1),
            "2026-12-02T00:00:00Z",
        );
        let text = serde_json::to_string(&held).unwrap();
        let back: ReviewRounds = serde_json::from_str(&text).unwrap();
        assert_eq!(back, held);
        assert!(text.contains(r#""kind":"full""#));
        assert!(text.contains(r#""depth":"standard""#));
        assert!(text.contains(r#""state":"promoted""#));
    }

    fn hashes(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(path, hash)| ((*path).to_string(), (*hash).to_string()))
            .collect()
    }

    fn pending(kind: RoundKind, diff_hash: &str, started_at: &str) -> PendingRound {
        PendingRound {
            kind,
            diff_hash: diff_hash.to_string(),
            file_hashes: hashes(&[("src/a.rs", diff_hash)]),
            started_at: started_at.to_string(),
        }
    }

    fn recorded(
        held: &mut ReviewRounds,
        diff_hash: &str,
        started_at: &str,
        rows: Vec<Finding>,
    ) -> u32 {
        let start = pending(RoundKind::Full, diff_hash, started_at);
        start_round(held, start.clone());
        record_round(
            held,
            &start,
            FlowDepth::Standard,
            Some(&review(rows)),
            0,
            started_at,
        )
    }

    fn severity(title: &str, level: crate::review::RiskLevel) -> Finding {
        let mut row = finding(title, 1);
        row.severity = level;
        row
    }

    fn failed_rounds(count: usize) -> ReviewRounds {
        let mut held = ReviewRounds::default();
        for n in 0..count {
            let mut row = finding("unchecked index", 1);
            row.pattern = "unchecked index".to_string();
            recorded(
                &mut held,
                &format!("h{n}"),
                &format!("2026-12-0{}T00:00:00Z", n + 1),
                vec![row],
            );
        }
        held
    }

    #[test]
    fn is_blocking_skips_pre_existing_low_resolved_dropped() {
        use crate::review::RiskLevel;
        assert!(is_blocking(&severity("a", RiskLevel::High)));
        assert!(is_blocking(&severity("a", RiskLevel::Medium)));
        assert!(!is_blocking(&severity("a", RiskLevel::Low)));
        assert!(!is_blocking(&severity("a", RiskLevel::Info)));
        let mut pre_existing = finding("a", 1);
        pre_existing.pre_existing = true;
        assert!(!is_blocking(&pre_existing));
        let mut resolved = finding("a", 1);
        resolved.resolved = true;
        assert!(!is_blocking(&resolved));
        let mut dropped = finding("a", 1);
        dropped.confidence = Confidence::Dropped;
        assert!(!is_blocking(&dropped));
        let mut professor = finding("a", 1);
        professor.lens = crate::review::MENTORSHIP_LENS.to_string();
        assert!(!is_blocking(&professor));
    }

    #[test]
    fn pattern_label_prefers_the_pattern_over_the_title() {
        let mut row = finding("Index not checked", 1);
        assert_eq!(pattern_label(&row), "Index not checked");
        row.pattern = "  unchecked index ".to_string();
        assert_eq!(pattern_label(&row), "unchecked index");
    }

    #[test]
    fn record_appends_new_hash_replaces_same_hash() {
        let mut held = ReviewRounds::default();
        assert_eq!(
            recorded(
                &mut held,
                "h1",
                "2026-12-01T00:00:00Z",
                vec![finding("a", 1)]
            ),
            1
        );
        assert_eq!(
            recorded(
                &mut held,
                "h2",
                "2026-12-02T00:00:00Z",
                vec![finding("a", 1)]
            ),
            2
        );
        assert_eq!(recorded(&mut held, "h2", "2026-12-03T00:00:00Z", vec![]), 2);
        assert_eq!(held.rounds.len(), 2);
        let last = &held.rounds[1];
        assert_eq!(last.n, 2);
        assert_eq!(last.started_at, "2026-12-03T00:00:00Z");
        assert_eq!(last.finished_at, "2026-12-03T00:00:00Z");
        assert!(last.passed);
        assert_eq!(held.pending, None);
        assert_eq!(
            recorded(&mut held, "h1", "2026-12-04T00:00:00Z", vec![]),
            3,
            "only the latest round is replaced"
        );
    }

    #[test]
    fn a_recorded_round_counts_what_it_left_open() {
        use crate::review::RiskLevel;
        let mut held = ReviewRounds::default();
        let mut patterned = finding("Index not checked", 1);
        patterned.pattern = "unchecked index".to_string();
        let start = pending(RoundKind::FullByHand, "h1", "2026-12-01T00:00:00Z");
        start_round(&mut held, start.clone());
        record_round(
            &mut held,
            &start,
            FlowDepth::Deep,
            Some(&review(vec![
                patterned,
                finding("Leaked handle", 2),
                severity("nit", RiskLevel::Low),
            ])),
            2,
            "2026-12-01T01:00:00Z",
        );
        let round = &held.rounds[0];
        assert_eq!(round.kind, RoundKind::FullByHand);
        assert_eq!(round.depth, FlowDepth::Deep);
        assert_eq!(round.blocking_open, 2);
        assert!(!round.passed);
        assert_eq!(round.not_posted, 2);
        assert_eq!(round.raised.len(), 3);
        assert_eq!(round.patterns, ["Leaked handle", "unchecked index"]);
        assert_eq!(round.file_hashes, start.file_hashes);
        assert_eq!(held.rounds_to_pass, None);
    }

    #[test]
    fn only_pre_existing_round_passes() {
        let mut held = ReviewRounds::default();
        let mut old = finding("old bug", 1);
        old.pre_existing = true;
        recorded(&mut held, "h1", "2026-12-01T00:00:00Z", vec![old]);
        assert!(held.rounds[0].passed);
        assert_eq!(held.rounds[0].blocking_open, 0);
    }

    #[test]
    fn rounds_to_pass_first_pass() {
        let mut held = failed_rounds(2);
        assert_eq!(held.rounds_to_pass, None);
        recorded(&mut held, "h3", "2026-12-05T00:00:00Z", vec![]);
        assert_eq!(held.rounds_to_pass, Some(3));
        recorded(&mut held, "h4", "2026-12-06T00:00:00Z", vec![]);
        assert_eq!(held.rounds_to_pass, Some(3));
    }

    #[test]
    fn absent_raised_key_marked_fixed() {
        let mut held = ReviewRounds::default();
        recorded(
            &mut held,
            "h1",
            "2026-12-01T00:00:00Z",
            vec![finding("gone", 1), finding("stays", 2)],
        );
        recorded(
            &mut held,
            "h2",
            "2026-12-02T00:00:00Z",
            vec![finding("stays", 2)],
        );
        let gone = &held.ledger[&no_repeat_key("src/a.rs", "gone")];
        assert_eq!(gone.state, LedgerState::Fixed);
        assert_eq!(gone.round, 2);
        let stays = &held.ledger[&no_repeat_key("src/a.rs", "stays")];
        assert_eq!(stays.state, LedgerState::Raised);

        let start = pending(RoundKind::Full, "h3", "2026-12-03T00:00:00Z");
        start_round(&mut held, start.clone());
        let mut back = review(vec![finding("gone", 9)]);
        assert_eq!(apply_no_repeat(&mut back, &held, &[]).recurring, 1);
        record_round(
            &mut held,
            &start,
            FlowDepth::Standard,
            Some(&back),
            0,
            "2026-12-03T01:00:00Z",
        );
        let gone = &held.ledger[&no_repeat_key("src/a.rs", "gone")];
        assert_eq!(gone.state, LedgerState::Raised);
        assert!(gone.recurring);
        let mut still_back = review(vec![finding("gone", 9)]);
        assert_eq!(apply_no_repeat(&mut still_back, &held, &[]).recurring, 1);
    }

    #[test]
    fn rerecording_a_round_does_not_make_its_own_fixed_keys_recurring() {
        let mut held = ReviewRounds::default();
        recorded(
            &mut held,
            "h1",
            "2026-12-01T00:00:00Z",
            vec![finding("claim", 1)],
        );
        let start = pending(RoundKind::Full, "h2", "2026-12-02T00:00:00Z");
        start_round(&mut held, start.clone());
        record_round(
            &mut held,
            &start,
            FlowDepth::Deep,
            Some(&review(vec![])),
            0,
            "t1",
        );
        assert_eq!(
            held.ledger[&no_repeat_key("src/a.rs", "claim")].state,
            LedgerState::Fixed
        );
        record_round(
            &mut held,
            &start,
            FlowDepth::Deep,
            Some(&review(vec![finding("claim", 1)])),
            0,
            "t2",
        );
        let entry = &held.ledger[&no_repeat_key("src/a.rs", "claim")];
        assert_eq!(entry.state, LedgerState::Raised);
        assert!(!entry.recurring);
        assert_eq!(held.rounds.len(), 2);
    }

    #[test]
    fn promoted_outranks_raised_and_fixed() {
        let mut held = ReviewRounds::default();
        recorded(
            &mut held,
            "h1",
            "2026-12-01T00:00:00Z",
            vec![finding("raised", 1), finding("fixed", 2)],
        );
        recorded(
            &mut held,
            "h2",
            "2026-12-02T00:00:00Z",
            vec![finding("raised", 1)],
        );
        for title in ["raised", "fixed"] {
            mark_promoted(
                &mut held,
                "src/a.rs",
                &finding(title, 1),
                "2026-12-02T01:00:00Z",
            );
            let entry = &held.ledger[&no_repeat_key("src/a.rs", title)];
            assert_eq!(entry.state, LedgerState::Promoted);
            assert_eq!(entry.at, "2026-12-02T01:00:00Z");
        }
        recorded(
            &mut held,
            "h3",
            "2026-12-03T00:00:00Z",
            vec![finding("fixed", 2)],
        );
        for title in ["raised", "fixed"] {
            assert_eq!(
                held.ledger[&no_repeat_key("src/a.rs", title)].state,
                LedgerState::Promoted,
                "{title}"
            );
        }
    }

    #[test]
    fn a_pending_round_counts_as_started() {
        let mut held = rounds(&["2026-12-01T00:00:00Z"]);
        start_round(
            &mut held,
            pending(RoundKind::Full, "h2", "2026-12-03T00:00:00Z"),
        );
        assert_eq!(held.rounds_started(), 2);
        assert_eq!(held.rounds_started_by("2026-12-02T00:00:00Z"), 1);
        assert_eq!(held.rounds_started_by("2026-12-03T00:00:00Z"), 2);
    }

    #[test]
    fn a_claim_dismissed_before_a_pending_round_started_is_hidden_while_it_runs() {
        let mut held = ReviewRounds::default();
        start_round(
            &mut held,
            pending(RoundKind::Full, "h1", "2026-12-03T00:00:00Z"),
        );
        assert!(hidden(
            &held,
            &[dismissal("claim", false, "2026-12-02T00:00:00Z")]
        ));
        assert!(!hidden(
            &held,
            &[dismissal("claim", false, "2026-12-03T00:00:01Z")]
        ));
    }

    #[test]
    fn a_promotion_stays_hidden_after_its_round_is_replaced() {
        let mut held = ReviewRounds::default();
        recorded(&mut held, "h1", "2026-12-01T00:00:00Z", vec![]);
        mark_promoted(
            &mut held,
            "src/a.rs",
            &finding("claim", 1),
            "2026-12-02T00:00:00Z",
        );
        let start = pending(RoundKind::FullByHand, "h1", "2026-12-03T00:00:00Z");
        start_round(&mut held, start.clone());
        assert!(hidden(&held, &[]));
        record_round(
            &mut held,
            &start,
            FlowDepth::Standard,
            Some(&review(vec![])),
            0,
            "t",
        );
        assert_eq!(held.rounds.len(), 1);
        assert!(hidden(&held, &[]));
    }

    #[test]
    fn starting_a_round_clears_the_step_back() {
        let mut held = failed_rounds(3);
        held.step_back = Some(StepBack::default());
        start_round(
            &mut held,
            pending(RoundKind::FullByHand, "h9", "2026-12-09T00:00:00Z"),
        );
        assert_eq!(held.step_back, None);
        assert!(held.pending.is_some());
    }

    #[test]
    fn plan_full_without_rounds() {
        assert_eq!(
            plan_next_round(&ReviewRounds::default(), "h1", &hashes(&[]), false, "now"),
            RoundPlan::Full
        );
    }

    #[test]
    fn plan_step_back_after_three_failed() {
        let held = failed_rounds(3);
        let RoundPlan::StepBack(step_back) =
            plan_next_round(&held, "h9", &hashes(&[]), false, "2026-12-09T00:00:00Z")
        else {
            panic!("the cap should stop the review");
        };
        assert_eq!(step_back.after_round, 3);
        assert_eq!(step_back.created_at, "2026-12-09T00:00:00Z");
        assert_eq!(step_back.patterns, ["unchecked index"]);
        assert!(matches!(
            plan_next_round(&failed_rounds(2), "h9", &hashes(&[]), false, "now"),
            RoundPlan::Full | RoundPlan::ChangesOnly { .. }
        ));
    }

    #[test]
    fn plan_keeps_the_step_back_already_shown() {
        let mut held = failed_rounds(3);
        held.step_back = Some(StepBack {
            created_at: "earlier".to_string(),
            after_round: 3,
            patterns: vec!["unchecked index".to_string()],
        });
        let RoundPlan::StepBack(step_back) =
            plan_next_round(&held, "h9", &hashes(&[]), false, "later")
        else {
            panic!("the cap should stop the review");
        };
        assert_eq!(step_back.created_at, "earlier");
    }

    #[test]
    fn plan_not_step_back_when_one_of_last_three_passed() {
        let mut held = failed_rounds(2);
        recorded(&mut held, "h2", "2026-12-04T00:00:00Z", vec![]);
        let mut row = finding("unchecked index", 1);
        row.pattern = "unchecked index".to_string();
        recorded(&mut held, "h3", "2026-12-05T00:00:00Z", vec![row]);
        assert_eq!(held.rounds.len(), 4);
        assert!(!matches!(
            plan_next_round(&held, "h9", &hashes(&[]), false, "now"),
            RoundPlan::StepBack(_)
        ));
    }

    #[test]
    fn plan_by_hand_ignores_cap() {
        let held = failed_rounds(3);
        let last = held.rounds[2].diff_hash.clone();
        assert_eq!(
            plan_next_round(&held, "h9", &hashes(&[]), true, "now"),
            RoundPlan::FullByHand
        );
        assert_eq!(
            plan_next_round(&held, &last, &hashes(&[]), true, "now"),
            RoundPlan::FullByHand
        );
    }

    #[test]
    fn plan_changes_only_lists_moved_files() {
        let mut held = ReviewRounds::default();
        let start = PendingRound {
            kind: RoundKind::Full,
            diff_hash: "h1".to_string(),
            file_hashes: hashes(&[("a.rs", "1"), ("b.rs", "1"), ("gone.rs", "1")]),
            started_at: "2026-12-01T00:00:00Z".to_string(),
        };
        start_round(&mut held, start.clone());
        record_round(&mut held, &start, FlowDepth::Standard, None, 0, "t");
        let now = hashes(&[("a.rs", "1"), ("b.rs", "2"), ("new.rs", "1")]);
        assert_eq!(
            plan_next_round(&held, "h2", &now, false, "now"),
            RoundPlan::ChangesOnly {
                paths: vec![
                    "b.rs".to_string(),
                    "gone.rs".to_string(),
                    "new.rs".to_string()
                ]
            }
        );
    }

    #[test]
    fn a_changes_only_round_runs_at_most_standard() {
        assert_eq!(changes_only_depth(FlowDepth::Quick), FlowDepth::Quick);
        assert_eq!(changes_only_depth(FlowDepth::Standard), FlowDepth::Standard);
        assert_eq!(changes_only_depth(FlowDepth::Deep), FlowDepth::Standard);
    }

    #[test]
    fn plan_nothing_changed() {
        let mut held = ReviewRounds::default();
        recorded(
            &mut held,
            "h1",
            "2026-12-01T00:00:00Z",
            vec![finding("a", 1)],
        );
        assert_eq!(
            plan_next_round(&held, "h1", &hashes(&[("src/a.rs", "h1")]), false, "now"),
            RoundPlan::NothingChanged
        );
    }

    #[test]
    fn new_round_fields_are_skipped_when_empty() {
        let held: ReviewRounds = serde_json::from_value(serde_json::json!({
            "rounds": [{"n": 1, "started_at": "t"}],
            "ledger": {"k": {"state": "promoted", "round": 1}}
        }))
        .unwrap();
        assert_eq!(held.rounds[0].raised, BTreeSet::new());
        assert!(!held.rounds[0].passed);
        assert_eq!(held.pending, None);
        let text = serde_json::to_string(&held).unwrap();
        for absent in [
            "raised",
            "patterns",
            "blocking_open",
            "passed",
            "not_posted",
            "rounds_to_pass",
            "step_back",
            "pending",
            r#""at""#,
        ] {
            assert!(!text.contains(absent), "{absent} in {text}");
        }
    }

    #[test]
    fn rounds_to_pass_follows_a_round_that_is_recorded_again() {
        let mut held = ReviewRounds::default();
        let start = pending(RoundKind::Full, "h1", "2026-12-01T00:00:00Z");
        start_round(&mut held, start.clone());
        record_round(&mut held, &start, FlowDepth::Deep, None, 0, "t1");
        assert_eq!(held.rounds_to_pass, Some(1));
        record_round(
            &mut held,
            &start,
            FlowDepth::Deep,
            Some(&review(vec![finding("accepted", 1)])),
            0,
            "t2",
        );
        assert!(!held.rounds[0].passed);
        assert_eq!(held.rounds_to_pass, None);
        recorded(&mut held, "h2", "2026-12-02T00:00:00Z", vec![]);
        assert_eq!(held.rounds_to_pass, Some(2));
    }

    #[test]
    fn a_recurring_key_stays_recurring_while_it_keeps_being_raised() {
        let mut held = ReviewRounds::default();
        let key = no_repeat_key("src/a.rs", "claim");
        recorded(
            &mut held,
            "h1",
            "2026-12-01T00:00:00Z",
            vec![finding("claim", 1)],
        );
        recorded(&mut held, "h2", "2026-12-02T00:00:00Z", vec![]);
        recorded(
            &mut held,
            "h3",
            "2026-12-03T00:00:00Z",
            vec![finding("claim", 1)],
        );
        assert!(held.ledger[&key].recurring);
        recorded(
            &mut held,
            "h4",
            "2026-12-04T00:00:00Z",
            vec![finding("claim", 1)],
        );
        assert_eq!(held.ledger[&key].state, LedgerState::Raised);
        assert!(held.ledger[&key].recurring, "recurring is sticky");
    }

    #[test]
    fn abandoning_a_round_clears_pending_and_restores_the_step_back() {
        let mut held = failed_rounds(3);
        let shown = StepBack {
            created_at: "earlier".to_string(),
            after_round: 3,
            patterns: vec!["unchecked index".to_string()],
        };
        held.step_back = Some(shown.clone());
        let start = pending(RoundKind::FullByHand, "h9", "2026-12-09T00:00:00Z");
        let prior = start_round(&mut held, start.clone());
        assert_eq!(prior, Some(shown.clone()));
        assert_eq!(held.step_back, None);

        abandon_round(&mut held, &start, prior);

        assert_eq!(held.pending, None);
        assert_eq!(held.step_back, Some(shown));
        assert_eq!(held.rounds.len(), 3);
    }

    #[test]
    fn abandoning_leaves_a_later_start_alone() {
        let mut held = ReviewRounds::default();
        let first = pending(RoundKind::Full, "h1", "2026-12-01T00:00:00Z");
        start_round(&mut held, first.clone());
        let second = pending(RoundKind::Full, "h1", "2026-12-02T00:00:00Z");
        start_round(&mut held, second.clone());
        abandon_round(&mut held, &first, Some(StepBack::default()));
        assert_eq!(held.pending, Some(second));
        assert_eq!(held.step_back, None);
    }

    #[test]
    fn a_late_acceptance_updates_the_round_it_started_in_and_no_other() {
        let mut held = rounds(&["2026-12-01T00:00:00Z", "2026-12-03T00:00:00Z"]);
        held.rounds[0].diff_hash = "h1".to_string();
        held.rounds[1].diff_hash = "h2".to_string();
        for round in &mut held.rounds {
            round.passed = true;
        }
        held.rounds_to_pass = Some(1);
        let last = held.rounds[1].clone();
        let mut late = finding("late claim", 3);
        late.earlier_review = true;
        let newer = finding("from the newer review", 9);
        let shown = review(vec![late, newer]);
        let ids = BTreeSet::from(["f-3".to_string()]);
        for _ in 0..2 {
            add_late_findings(&mut held, 1, Some(&shown), &ids);
            assert_eq!(held.rounds[0].blocking_open, 1);
        }
        assert!(!held.rounds[0].passed);
        assert_eq!(held.rounds[0].patterns, ["late claim"]);
        assert_eq!(held.rounds[1], last);
        assert_eq!(held.rounds_to_pass, Some(2));
        assert!(held.ledger.is_empty());
    }

    #[test]
    fn a_late_accepted_row_counts_beside_a_mild_one_with_its_title() {
        let mut held = rounds(&["2026-12-01T00:00:00Z", "2026-12-03T00:00:00Z"]);
        held.rounds[0].passed = true;
        held.rounds[0]
            .raised
            .insert(no_repeat_key("src/a.rs", "late claim"));
        let shown = review(vec![finding("late claim", 3)]);
        let ids = BTreeSet::from(["f-3".to_string()]);
        add_late_findings(&mut held, 1, Some(&shown), &ids);
        assert_eq!(held.rounds[0].blocking_open, 1);
        assert!(!held.rounds[0].passed);
    }

    #[test]
    fn a_mild_late_finding_is_remembered_by_its_id() {
        let mut held = rounds(&["2026-12-01T00:00:00Z", "2026-12-03T00:00:00Z"]);
        let mut mild = finding("late claim", 3);
        mild.severity = crate::review::RiskLevel::Low;
        let ids = BTreeSet::from(["f-3".to_string()]);
        add_late_findings(&mut held, 1, Some(&review(vec![mild])), &ids);
        assert_eq!(held.rounds[0].late_accepted, ids);
        assert_eq!(held.rounds[0].blocking_open, 0);
    }

    #[test]
    fn a_late_finding_is_not_marked_fixed_by_the_next_recording() {
        let mut held = rounds(&["2026-12-01T00:00:00Z", "2026-12-03T00:00:00Z"]);
        held.rounds[1].diff_hash = "h2".to_string();
        let shown = review(vec![finding("late claim", 3)]);
        let ids = BTreeSet::from(["f-3".to_string()]);
        add_late_findings(&mut held, 1, Some(&shown), &ids);
        let (start, depth) = last_round_start(&held).unwrap();
        record_round(&mut held, &start, depth, None, 0, "2026-12-03T00:02:00Z");
        assert!(held.ledger.is_empty(), "{:?}", held.ledger);
    }

    #[test]
    fn a_run_belongs_to_the_round_it_started_in_when_a_diff_comes_back() {
        let mut held = rounds(&[
            "2026-12-01T00:00:00Z",
            "2026-12-03T00:00:00Z",
            "2026-12-05T00:00:00Z",
        ]);
        for (round, hash) in held.rounds.iter_mut().zip(["h1", "h2", "h1"]) {
            round.diff_hash = hash.to_string();
        }
        let round = |hash, at| round_of_run(&held, hash, at).map(|round| round.n);
        assert_eq!(round("h1", "2026-12-01T00:00:05Z"), Some(1));
        assert_eq!(round("h1", "2026-12-05T00:00:05Z"), Some(3));
        assert_eq!(round("h1", "2026-11-30T00:00:00Z"), Some(1));
        assert_eq!(round("gone", "2026-12-05T00:00:05Z"), None);
    }

    #[test]
    fn re_recording_the_last_round_leaves_out_rows_accepted_late() {
        let mut held = rounds(&["2026-12-01T00:00:00Z", "2026-12-03T00:00:00Z"]);
        held.rounds[1].diff_hash = "h2".to_string();
        let late = finding("late claim", 3);
        held.rounds[0]
            .raised
            .insert(no_repeat_key("src/a.rs", "late claim"));
        let shown = review(vec![late]);
        let (start, depth) = last_round_start(&held).unwrap();
        let ids = BTreeSet::from(["f-3".to_string()]);
        record_round_without(&mut held, &start, depth, Some(&shown), &ids, 0, "t");
        assert_eq!(held.rounds.len(), 2);
        assert!(held.rounds[1].passed);
        assert!(held.rounds[1].raised.is_empty());
        assert!(held.ledger.is_empty(), "{:?}", held.ledger);
    }
}
