use std::collections::{BTreeMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::clock::parse_rfc3339_secs;
use crate::dispositions::DispositionKind;
use crate::memory::{
    entry_id, is_invisible_format, upsert, MemoryEntry, MemoryEvidence, MemoryOrigin, MemorySource,
};
use crate::memory_feedback::{FeedbackEvent, FeedbackKind, FeedbackScope, Trust};

pub const MEMORY_CONDENSE_JSON_BEGIN: &str = "===MEMORY_CONDENSE_JSON_BEGIN===";
pub const MEMORY_CONDENSE_JSON_END: &str = "===MEMORY_CONDENSE_JSON_END===";
pub const CONDENSE_MIN_DISMISSALS: usize = 3;
pub const CONDENSE_WINDOW_SECS: i64 = 90 * 86_400;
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
    pub entries: Vec<MemoryEntry>,
    pub dropped: usize,
}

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

pub fn condense_groups(events: &[FeedbackEvent], now_secs: i64) -> Vec<CondenseGroup> {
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
        let reason: String = reason.chars().take(CONDENSE_MAX_REASON_CHARS).collect();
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

pub fn proposals_from_reply(reply: &str) -> Option<Vec<CondenseProposal>> {
    if reply.len() > CONDENSE_MAX_REPLY_BYTES {
        return None;
    }
    let body = crate::marked_block::last_marked_block(
        reply,
        MEMORY_CONDENSE_JSON_BEGIN,
        MEMORY_CONDENSE_JSON_END,
    )?;
    let parsed: RawReply = serde_json::from_str(body.trim()).ok()?;
    if parsed.proposals.len() > CONDENSE_MAX_PROPOSALS {
        return None;
    }
    Some(
        parsed
            .proposals
            .into_iter()
            .map(|raw| CondenseProposal {
                repeat_key: raw.repeat_key,
                text: raw.text,
            })
            .collect(),
    )
}

pub fn validate_proposals(
    proposals: Vec<CondenseProposal>,
    groups: &[CondenseGroup],
    now: &str,
) -> CondenseOutcome {
    let mut outcome = CondenseOutcome::default();
    let mut taken = HashSet::new();
    for proposal in proposals {
        let group = groups
            .iter()
            .find(|group| group.repeat_key == proposal.repeat_key);
        let text = proposal.text.trim();
        let valid = group.is_some()
            && !text.is_empty()
            && text.chars().count() <= CONDENSE_MAX_TEXT_CHARS
            && !text.chars().any(refused_char)
            && taken.insert(proposal.repeat_key.clone());
        match group.filter(|_| valid) {
            Some(group) => outcome.entries.push(learned_entry(group, text, now)),
            None => outcome.dropped += 1,
        }
    }
    outcome
}

fn learned_entry(group: &CondenseGroup, text: &str, now: &str) -> MemoryEntry {
    MemoryEntry {
        id: entry_id(&MemorySource::Learned, &group.repeat_key),
        text: text.to_string(),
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

pub fn merge_learned(entries: &mut Vec<MemoryEntry>, incoming: Vec<MemoryEntry>) -> usize {
    let mut changed = 0;
    for entry in incoming {
        let locked = entries
            .iter()
            .any(|held| held.id == entry.id && (held.edited || held.enabled));
        if !locked && upsert(entries, entry) {
            changed += 1;
        }
    }
    changed
}

#[cfg(test)]
mod tests;
