use std::collections::{BTreeMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::clock::{now_rfc3339, parse_rfc3339_secs};
use crate::dispositions::DispositionKind;
use crate::memory::{
    entry_id, is_invisible_format, upsert, MemoryEntry, MemoryEvidence, MemoryOrigin, MemorySource,
};
use crate::memory_feedback::{FeedbackEvent, FeedbackKind, FeedbackScope, Trust};

pub const MEMORY_CONDENSE_JSON_BEGIN: &str = "===MEMORY_CONDENSE_JSON_BEGIN===";
pub const MEMORY_CONDENSE_JSON_END: &str = "===MEMORY_CONDENSE_JSON_END===";
pub const CONDENSE_MIN_DISMISSALS: usize = 3;
pub const CONDENSE_WINDOW_DAYS: i64 = 90;
pub const CONDENSE_WINDOW_SECS: i64 = CONDENSE_WINDOW_DAYS * 86_400;
pub const CONDENSE_MAX_GROUPS: usize = 40;
pub const CONDENSE_MAX_INPUT_BYTES: usize = 24 * 1024;
pub const CONDENSE_MAX_REPLY_BYTES: usize = 64 * 1024;
pub const CONDENSE_MAX_PROPOSALS: usize = 10;
pub const CONDENSE_MAX_TEXT_CHARS: usize = 300;
pub const CONDENSE_MAX_REASONS: usize = 3;
pub const CONDENSE_MAX_REASON_CHARS: usize = 80;
pub const CONDENSE_MAX_EVIDENCE: usize = 20;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CondenseGroup {
    pub repeat_key: String,
    pub file: String,
    pub title: String,
    pub lens: String,
    pub category: String,
    pub dismissed: usize,
    pub fixed: usize,
    pub accepted: usize,
    pub reasons: Vec<String>,
    #[serde(skip)]
    pub newest: i64,
    #[serde(skip)]
    pub evidence: Vec<MemoryEvidence>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CondenseProposal {
    pub repeat_key: String,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CondenseOutcome {
    pub rewordings: Vec<CondenseProposal>,
    pub dropped: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RuleOutcome {
    pub created: Vec<String>,
    pub changed: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReplyRefusal {
    TooLarge,
    NoBlock,
    Unparseable,
    TooManyProposals,
}

impl std::fmt::Display for ReplyRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TooLarge => write!(
                f,
                "the agent's reply is over {} KiB, so it was not read",
                CONDENSE_MAX_REPLY_BYTES / 1024
            ),
            Self::NoBlock => f.write_str("the agent printed no memory proposal block"),
            Self::Unparseable => f.write_str("the agent's memory proposal block does not parse"),
            Self::TooManyProposals => write!(
                f,
                "the agent proposed more than {CONDENSE_MAX_PROPOSALS} rewordings"
            ),
        }
    }
}

impl std::error::Error for ReplyRefusal {}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawReply {
    proposals: Vec<RawProposal>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawProposal {
    repeat_key: String,
    text: String,
}

struct Counted<'a> {
    event: &'a FeedbackEvent,
    kind: DispositionKind,
    at: i64,
}

pub fn rule_groups(events: &[FeedbackEvent], now_secs: i64) -> Vec<CondenseGroup> {
    let mut by_key: BTreeMap<&str, Vec<&FeedbackEvent>> = BTreeMap::new();
    for event in events {
        if event.trust == Trust::Local && !event.repeat_key.is_empty() {
            by_key
                .entry(event.repeat_key.as_str())
                .or_default()
                .push(event);
        }
    }
    let mut groups: Vec<CondenseGroup> = by_key
        .into_iter()
        .filter_map(|(repeat_key, events)| group(repeat_key, &events, now_secs))
        .collect();
    groups.sort_by(|a, b| {
        b.dismissed
            .cmp(&a.dismissed)
            .then_with(|| b.newest.cmp(&a.newest))
            .then_with(|| a.repeat_key.cmp(&b.repeat_key))
    });
    groups
}

pub fn condense_groups(events: &[FeedbackEvent], now_secs: i64) -> Vec<CondenseGroup> {
    cap_groups(rule_groups(events, now_secs))
}

pub fn cap_groups(mut groups: Vec<CondenseGroup>) -> Vec<CondenseGroup> {
    groups.truncate(CONDENSE_MAX_GROUPS);
    while !groups.is_empty() && render_groups(&groups).len() > CONDENSE_MAX_INPUT_BYTES {
        groups.pop();
    }
    groups
}

pub fn render_groups(groups: &[CondenseGroup]) -> String {
    let mut rendered = serde_json::to_string_pretty(groups).unwrap_or_else(|_| "[]".to_string());
    loop {
        let stripped = rendered
            .replace(MEMORY_CONDENSE_JSON_BEGIN, "")
            .replace(MEMORY_CONDENSE_JSON_END, "");
        if stripped == rendered {
            return rendered;
        }
        rendered = stripped;
    }
}

fn refused_char(c: char) -> bool {
    c.is_control()
        || is_invisible_format(c)
        || matches!(
            c,
            '\u{FE00}'..='\u{FE0E}'
                | '\u{E0100}'..='\u{E01EF}'
                | '\u{115F}'
                | '\u{1160}'
                | '\u{3164}'
                | '\u{FFA0}'
        )
}

fn group(repeat_key: &str, events: &[&FeedbackEvent], now_secs: i64) -> Option<CondenseGroup> {
    let mut seen = HashSet::new();
    let mut counted: Vec<Counted<'_>> = Vec::new();
    for event in events {
        let Some(facts) = &event.disposition else {
            continue;
        };
        if !matches!(
            facts.kind,
            DispositionKind::Wrong | DispositionKind::DoesNotMatter
        ) {
            continue;
        }
        let Some(at) = recent(event, now_secs) else {
            continue;
        };
        if seen.insert((&event.scope, &facts.key, &facts.diff_hash)) {
            counted.push(Counted {
                event,
                kind: facts.kind,
                at,
            });
        }
    }
    if counted.len() < CONDENSE_MIN_DISMISSALS {
        return None;
    }
    counted.sort_by_key(|c| std::cmp::Reverse(c.at));
    let newest = counted.first()?;
    let facts = newest.event.disposition.as_ref()?;
    let mut reasons: Vec<String> = Vec::new();
    for reason in counted.iter().filter_map(|c| c.event.reason.as_deref()) {
        let reason: String = reason
            .trim()
            .chars()
            .take(CONDENSE_MAX_REASON_CHARS)
            .collect();
        if !reason.is_empty() && !reasons.contains(&reason) && reasons.len() < CONDENSE_MAX_REASONS
        {
            reasons.push(reason);
        }
    }
    let in_window: Vec<&FeedbackEvent> = events
        .iter()
        .copied()
        .filter(|event| recent(event, now_secs).is_some())
        .collect();
    let accepted = in_window
        .iter()
        .filter(|event| event.kind == FeedbackKind::Accepted)
        .count();
    let fixed = in_window
        .iter()
        .filter(|event| {
            event.kind == FeedbackKind::Resolved
                && event
                    .disposition
                    .as_ref()
                    .is_none_or(|facts| facts.kind == DispositionKind::Fixed)
        })
        .count();
    Some(CondenseGroup {
        repeat_key: repeat_key.to_string(),
        file: newest.event.file.clone(),
        title: newest.event.excerpt.clone(),
        lens: facts.lens.clone(),
        category: facts.category.clone(),
        dismissed: counted.len(),
        fixed,
        accepted,
        reasons,
        newest: newest.at,
        evidence: counted
            .iter()
            .take(CONDENSE_MAX_EVIDENCE)
            .map(|c| MemoryEvidence {
                pr: match c.event.scope {
                    FeedbackScope::Pr { number } => Some(number),
                    FeedbackScope::Branch { .. } => None,
                },
                repeat_key: repeat_key.to_string(),
                kind: c.kind,
                recorded_at: c.event.at.clone(),
            })
            .collect(),
    })
}

fn recent(event: &FeedbackEvent, now_secs: i64) -> Option<i64> {
    let at = parse_rfc3339_secs(&event.at)?;
    (at <= now_secs && now_secs - at <= CONDENSE_WINDOW_SECS).then_some(at)
}

pub fn proposals_from_reply(reply: &str) -> Result<Vec<CondenseProposal>, ReplyRefusal> {
    if reply.len() > CONDENSE_MAX_REPLY_BYTES {
        return Err(ReplyRefusal::TooLarge);
    }
    let body = crate::marked_block::last_marked_block(
        reply,
        MEMORY_CONDENSE_JSON_BEGIN,
        MEMORY_CONDENSE_JSON_END,
    )
    .ok_or(ReplyRefusal::NoBlock)?;
    let parsed: RawReply =
        serde_json::from_str(body.trim()).map_err(|_| ReplyRefusal::Unparseable)?;
    if parsed.proposals.len() > CONDENSE_MAX_PROPOSALS {
        return Err(ReplyRefusal::TooManyProposals);
    }
    Ok(parsed
        .proposals
        .into_iter()
        .map(|raw| CondenseProposal {
            repeat_key: raw.repeat_key,
            text: raw.text,
        })
        .collect())
}

pub fn validate_proposals(
    proposals: Vec<CondenseProposal>,
    groups: &[CondenseGroup],
) -> CondenseOutcome {
    let mut outcome = CondenseOutcome::default();
    let mut taken = HashSet::new();
    for proposal in proposals {
        let known = groups
            .iter()
            .any(|group| group.repeat_key == proposal.repeat_key);
        let text = proposal.text.trim();
        let valid = known
            && !text.is_empty()
            && text.chars().count() <= CONDENSE_MAX_TEXT_CHARS
            && !text.chars().any(refused_char)
            && taken.insert(proposal.repeat_key.clone());
        if valid {
            outcome.rewordings.push(CondenseProposal {
                repeat_key: proposal.repeat_key.clone(),
                text: text.to_string(),
            });
        } else {
            outcome.dropped += 1;
        }
    }
    outcome
}

pub fn rule_text(group: &CondenseGroup) -> String {
    let mut text = format!(
        "Do not report \"{}\" in {}: dismissed {} times as wrong or not worth changing.",
        group.title, group.file, group.dismissed
    );
    if !group.reasons.is_empty() {
        text.push_str(" Reasons given: ");
        text.push_str(&group.reasons.join("; "));
        text.push('.');
    }
    text.chars().take(CONDENSE_MAX_TEXT_CHARS).collect()
}

pub fn learned_id(repeat_key: &str) -> String {
    entry_id(&MemorySource::Learned, repeat_key)
}

pub fn rule_entry(group: &CondenseGroup, now: &str) -> MemoryEntry {
    MemoryEntry {
        id: learned_id(&group.repeat_key),
        text: rule_text(group),
        source: MemorySource::Learned,
        origin: MemoryOrigin::Learned {
            repeat_key: group.repeat_key.clone(),
            lens: group.lens.clone(),
            category: group.category.clone(),
        },
        evidence: group.evidence.clone(),
        enabled: false,
        created_at: now.to_string(),
        updated_at: now.to_string(),
        edited: false,
        extra: serde_json::Map::new(),
    }
}

pub fn apply_rule(
    entries: &mut Vec<MemoryEntry>,
    groups: &[CondenseGroup],
    now: &str,
) -> RuleOutcome {
    let mut outcome = RuleOutcome::default();
    for group in groups {
        let entry = rule_entry(group, now);
        let Some(held) = entries.iter().find(|held| held.id == entry.id) else {
            outcome.created.push(group.title.clone());
            entries.push(entry);
            continue;
        };
        let unchanged = held.source == entry.source
            && held.origin == entry.origin
            && held.evidence == entry.evidence;
        if !held.edited && !unchanged && upsert(entries, entry) {
            outcome.changed += 1;
        }
    }
    outcome
}

pub fn reword(entries: &mut [MemoryEntry], rewordings: &[CondenseProposal]) -> usize {
    let mut changed = 0;
    for rewording in rewordings {
        let id = learned_id(&rewording.repeat_key);
        let Some(held) = entries.iter_mut().find(|held| held.id == id) else {
            continue;
        };
        if held.edited || held.enabled || held.text == rewording.text {
            continue;
        }
        held.text.clone_from(&rewording.text);
        held.updated_at = now_rfc3339();
        changed += 1;
    }
    changed
}

#[cfg(test)]
mod tests;
