use crate::memory::{entry_id, MemoryEntry, MemoryOrigin, MemorySource};
use crate::repo_profile::InstructionFile;
use std::collections::BTreeSet;

pub const SETUP_DIGEST_JSON_BEGIN: &str = "===SETUP_DIGEST_JSON_BEGIN===";
pub const SETUP_DIGEST_JSON_END: &str = "===SETUP_DIGEST_JSON_END===";
pub const MAX_SETUP_ENTRIES: usize = 60;
pub const MAX_SETUP_TEXT_CHARS: usize = 300;
pub const MAX_RULE_KEY_CHARS: usize = 64;
pub const MAX_DIGEST_REPLY_BYTES: usize = 512 * 1024;
pub const MAX_DIGEST_INPUT_BYTES: usize = 2 * 1024 * 1024;

const HIDDEN: &[(u32, u32)] = &[
    (0x00AD, 0x00AD),
    (0x034F, 0x034F),
    (0x0600, 0x0605),
    (0x061C, 0x061C),
    (0x06DD, 0x06DD),
    (0x070F, 0x070F),
    (0x0890, 0x0891),
    (0x08E2, 0x08E2),
    (0x115F, 0x1160),
    (0x17B4, 0x17B5),
    (0x180B, 0x180F),
    (0x200B, 0x200F),
    (0x2028, 0x202E),
    (0x2060, 0x2064),
    (0x2066, 0x206F),
    (0x3164, 0x3164),
    (0xFE00, 0xFE0E),
    (0xFEFF, 0xFEFF),
    (0xFFA0, 0xFFA0),
    (0xFFF9, 0xFFFB),
    (0x110BD, 0x110BD),
    (0x110CD, 0x110CD),
    (0x13430, 0x1343F),
    (0x1BCA0, 0x1BCA3),
    (0x1D173, 0x1D17A),
    (0xE0000, 0xE007F),
    (0xE0100, 0xE01EF),
];

fn hidden(c: char) -> bool {
    let code = u32::from(c);
    c.is_control()
        || HIDDEN
            .iter()
            .any(|&(low, high)| (low..=high).contains(&code))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetupDigest {
    pub entries: Vec<MemoryEntry>,
    pub offered: usize,
    pub dropped: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DigestError {
    TooLarge,
    NoBlock,
    NotJson,
    NoEntryList,
    NoneValid { offered: usize },
}

impl std::fmt::Display for DigestError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TooLarge => write!(f, "the digest reply is over {MAX_DIGEST_REPLY_BYTES} bytes"),
            Self::NoBlock => write!(f, "the digest reply has no {SETUP_DIGEST_JSON_BEGIN} block"),
            Self::NotJson => write!(f, "the digest block is not a JSON object"),
            Self::NoEntryList => write!(f, "the digest block has no `entries` list"),
            Self::NoneValid { offered } => {
                write!(f, "none of the {offered} digest entries was valid")
            }
        }
    }
}

impl std::error::Error for DigestError {}

pub fn setup_entry_id(file: &str, rule_key: &str) -> String {
    entry_id(&MemorySource::Setup, &format!("{file}\0{rule_key}"))
}

pub fn parse_setup_digest(
    reply: &str,
    files: &[InstructionFile],
    now: &str,
) -> Result<SetupDigest, DigestError> {
    if reply.len() > MAX_DIGEST_REPLY_BYTES {
        return Err(DigestError::TooLarge);
    }
    let (_, rest) = reply
        .rsplit_once(SETUP_DIGEST_JSON_BEGIN)
        .ok_or(DigestError::NoBlock)?;
    let (body, _) = rest
        .split_once(SETUP_DIGEST_JSON_END)
        .ok_or(DigestError::NoBlock)?;
    let value: serde_json::Value =
        serde_json::from_str(body.trim()).map_err(|_| DigestError::NotJson)?;
    let object = value.as_object().ok_or(DigestError::NotJson)?;
    let offered = object
        .get("entries")
        .and_then(serde_json::Value::as_array)
        .ok_or(DigestError::NoEntryList)?;
    let mut seen = BTreeSet::new();
    let mut entries = Vec::new();
    for raw in offered {
        if entries.len() >= MAX_SETUP_ENTRIES {
            break;
        }
        let Some(entry) = accepted(raw, files, now) else {
            continue;
        };
        if seen.insert(entry.id.clone()) {
            entries.push(entry);
        }
    }
    if entries.is_empty() && !offered.is_empty() {
        return Err(DigestError::NoneValid {
            offered: offered.len(),
        });
    }
    Ok(SetupDigest {
        offered: offered.len(),
        dropped: offered.len() - entries.len(),
        entries,
    })
}

fn accepted(raw: &serde_json::Value, files: &[InstructionFile], now: &str) -> Option<MemoryEntry> {
    let object = raw.as_object()?;
    if object.len() != 3 {
        return None;
    }
    let field = |name: &str| object.get(name).and_then(serde_json::Value::as_str);
    let (path, rule_key, text) = (field("file")?, field("rule_key")?, field("text")?);
    let file = files.iter().find(|file| file.path == path)?;
    if !valid_rule_key(rule_key) {
        return None;
    }
    if text
        .chars()
        .any(|c| hidden(c) && !matches!(c, '\t' | '\n' | '\r'))
    {
        return None;
    }
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.is_empty() || text.chars().count() > MAX_SETUP_TEXT_CHARS {
        return None;
    }
    Some(MemoryEntry {
        id: setup_entry_id(&file.path, rule_key),
        text,
        source: MemorySource::Setup,
        origin: MemoryOrigin::Setup {
            file: file.path.clone(),
            hash: file.hash.clone(),
            rule_key: rule_key.to_string(),
        },
        evidence: Vec::new(),
        enabled: true,
        created_at: now.to_string(),
        updated_at: now.to_string(),
        edited: false,
        extra: serde_json::Map::new(),
    })
}

fn valid_rule_key(key: &str) -> bool {
    let mut chars = key.chars();
    chars
        .next()
        .is_some_and(|first| first.is_ascii_lowercase() || first.is_ascii_digit())
        && key.chars().count() <= MAX_RULE_KEY_CHARS
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::repo_profile::InstructionKind;
    use serde_json::json;

    const NOW: &str = "2026-12-20T00:00:00Z";

    fn files() -> Vec<InstructionFile> {
        ["CLAUDE.md", "docs/adr/0001-why.md"]
            .iter()
            .map(|path| InstructionFile {
                path: (*path).to_string(),
                kind: InstructionKind::Claude,
                hash: format!("hash-of-{path}"),
                extra: serde_json::Map::new(),
            })
            .collect()
    }

    fn reply(body: &serde_json::Value) -> String {
        format!("Read both.\n{SETUP_DIGEST_JSON_BEGIN}\n{body}\n{SETUP_DIGEST_JSON_END}\n")
    }

    fn entry(file: &str, key: &str, text: &str) -> serde_json::Value {
        json!({"file": file, "rule_key": key, "text": text})
    }

    #[test]
    fn a_valid_entry_is_a_setup_entry_linked_to_its_file() {
        let digest = parse_setup_digest(
            &reply(&json!({"entries": [entry("CLAUDE.md", "no-comments", "Code carries\n no   comments.")]})),
            &files(),
            NOW,
        )
        .unwrap();
        assert_eq!(digest.dropped, 0);
        let held = &digest.entries[0];
        assert_eq!(held.id, setup_entry_id("CLAUDE.md", "no-comments"));
        assert_eq!(held.text, "Code carries no comments.");
        assert_eq!(held.source, MemorySource::Setup);
        assert_eq!(
            held.origin,
            MemoryOrigin::Setup {
                file: "CLAUDE.md".into(),
                hash: "hash-of-CLAUDE.md".into(),
                rule_key: "no-comments".into(),
            }
        );
        assert!(held.enabled && !held.edited);
        assert_eq!(held.created_at, NOW);
    }

    #[test]
    fn invalid_entries_are_dropped_one_by_one() {
        let long = "x".repeat(MAX_SETUP_TEXT_CHARS + 1);
        let at_cap = "é".repeat(MAX_SETUP_TEXT_CHARS);
        let digest = parse_setup_digest(
            &reply(&json!({"entries": [
                entry("CLAUDE.md", "kept", "A rule."),
                entry("README.md", "unknown-file", "A rule."),
                entry("../CLAUDE.md", "escape", "A rule."),
                entry("CLAUDE.md", "Upper", "A rule."),
                entry("CLAUDE.md", "-lead", "A rule."),
                entry("CLAUDE.md", "", "A rule."),
                entry("CLAUDE.md", &"k".repeat(MAX_RULE_KEY_CHARS + 1), "A rule."),
                entry("CLAUDE.md", "empty", "   "),
                entry("CLAUDE.md", "long", &long),
                entry("CLAUDE.md", "at-cap", &at_cap),
                entry("CLAUDE.md", "bell", "ring\u{7}"),
                entry("CLAUDE.md", "bidi", "admin\u{202e}txt"),
                entry("CLAUDE.md", "kept", "A second text for one key."),
                {"file": "CLAUDE.md", "rule_key": "extra", "text": "x", "enabled": false},
                {"file": "CLAUDE.md", "rule_key": 3, "text": "x"},
                "not an object",
            ]})),
            &files(),
            NOW,
        )
        .unwrap();
        let keys: Vec<&str> = digest
            .entries
            .iter()
            .map(|e| match &e.origin {
                MemoryOrigin::Setup { rule_key, .. } => rule_key.as_str(),
                _ => "",
            })
            .collect();
        assert_eq!(keys, ["kept", "at-cap"]);
        assert_eq!(digest.entries[0].text, "A rule.");
        assert_eq!((digest.offered, digest.dropped), (16, 14));
    }

    #[test]
    fn text_with_an_invisible_or_bidi_character_is_dropped() {
        let hidden = [
            '\u{ad}',
            '\u{34f}',
            '\u{600}',
            '\u{61c}',
            '\u{6dd}',
            '\u{70f}',
            '\u{890}',
            '\u{8e2}',
            '\u{115f}',
            '\u{1160}',
            '\u{17b4}',
            '\u{17b5}',
            '\u{180b}',
            '\u{180d}',
            '\u{180e}',
            '\u{180f}',
            '\u{200b}',
            '\u{200f}',
            '\u{2028}',
            '\u{2029}',
            '\u{202a}',
            '\u{202e}',
            '\u{2060}',
            '\u{2064}',
            '\u{2066}',
            '\u{206f}',
            '\u{3164}',
            '\u{fe00}',
            '\u{fe0e}',
            '\u{feff}',
            '\u{ffa0}',
            '\u{fff9}',
            '\u{fffb}',
            '\u{110bd}',
            '\u{110cd}',
            '\u{13430}',
            '\u{1343f}',
            '\u{1bca0}',
            '\u{1d173}',
            '\u{1d17a}',
            '\u{e0000}',
            '\u{e007f}',
            '\u{e0100}',
            '\u{e01ef}',
        ];
        let mut offered = vec![entry(
            "CLAUDE.md",
            "kept",
            "A rule with a visible \u{fe0f} emoji.",
        )];
        offered.extend(
            hidden
                .iter()
                .enumerate()
                .map(|(n, c)| entry("CLAUDE.md", &format!("hidden-{n}"), &format!("A{c}rule."))),
        );
        let digest =
            parse_setup_digest(&reply(&json!({ "entries": offered })), &files(), NOW).unwrap();
        assert_eq!(digest.entries.len(), 1, "{:#?}", digest.entries);
        assert_eq!(digest.dropped, hidden.len());
    }

    #[test]
    fn entries_past_the_cap_are_dropped() {
        let many: Vec<_> = (0..MAX_SETUP_ENTRIES + 5)
            .map(|n| entry("CLAUDE.md", &format!("rule-{n}"), "A rule."))
            .collect();
        let digest =
            parse_setup_digest(&reply(&json!({ "entries": many })), &files(), NOW).unwrap();
        assert_eq!(digest.entries.len(), MAX_SETUP_ENTRIES);
        assert_eq!(digest.dropped, 5);
    }

    #[test]
    fn a_reply_without_a_valid_block_is_refused() {
        let files = files();
        assert_eq!(
            parse_setup_digest("I could not read them.", &files, NOW),
            Err(DigestError::NoBlock)
        );
        assert_eq!(
            parse_setup_digest(&format!("{SETUP_DIGEST_JSON_BEGIN} {{"), &files, NOW),
            Err(DigestError::NoBlock)
        );
        assert_eq!(
            parse_setup_digest(&reply(&json!(["a"])), &files, NOW),
            Err(DigestError::NotJson)
        );
        assert_eq!(
            parse_setup_digest(&reply(&json!({"entries": {}})), &files, NOW),
            Err(DigestError::NoEntryList)
        );
        assert_eq!(
            parse_setup_digest(
                &reply(&json!({"entries": [entry("README.md", "a", "b")]})),
                &files,
                NOW
            ),
            Err(DigestError::NoneValid { offered: 1 })
        );
        let huge = format!(
            "{}{}",
            " ".repeat(MAX_DIGEST_REPLY_BYTES),
            reply(&json!({"entries": []}))
        );
        assert_eq!(
            parse_setup_digest(&huge, &files, NOW),
            Err(DigestError::TooLarge)
        );
    }

    #[test]
    fn an_empty_list_is_a_digest_with_nothing_to_remember() {
        let digest = parse_setup_digest(&reply(&json!({"entries": []})), &files(), NOW).unwrap();
        assert!(digest.entries.is_empty());
    }

    #[test]
    fn the_last_block_wins_over_an_echoed_example() {
        let echoed = format!(
            "{}{}",
            reply(&json!({"entries": [entry("CLAUDE.md", "example", "Example.")]})),
            reply(&json!({"entries": [entry("CLAUDE.md", "real", "Real.")]}))
        );
        let digest = parse_setup_digest(&echoed, &files(), NOW).unwrap();
        assert_eq!(digest.entries.len(), 1);
        assert_eq!(digest.entries[0].text, "Real.");
    }
}
