use crate::clock::now_rfc3339;
use crate::dispositions::{DispositionKind, FindingDisposition};
use crate::invisible::is_invisible;
use crate::memory::{
    entry_id, fresh_user_entry_id, upsert, MemoryEntry, MemoryEvidence, MemoryOrigin, MemorySource,
    MEMORY_PROMPT_MAX_BYTES,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MemoryEdit {
    Add { text: String },
    Edit { id: String, text: String },
    SetEnabled { id: String, enabled: bool },
    Delete { id: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditRefused {
    EmptyText,
    TooLong,
    NoEntry(String),
}

impl std::fmt::Display for EditRefused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::EmptyText => write!(f, "A memory entry needs some text"),
            Self::TooLong => write!(
                f,
                "A memory entry is limited to {MEMORY_PROMPT_MAX_BYTES} bytes, the most a prompt carries"
            ),
            Self::NoEntry(id) => write!(f, "No memory entry has the id {id}"),
        }
    }
}

impl std::error::Error for EditRefused {}

pub fn visible_text(text: &str) -> String {
    text.chars()
        .filter(|ch| !is_invisible(*ch))
        .map(|ch| {
            if ch.is_control() && ch != '\n' {
                ' '
            } else {
                ch
            }
        })
        .collect()
}

pub fn entry_text(text: &str) -> Result<String, EditRefused> {
    let text = visible_text(text);
    let text = text.trim();
    if text.is_empty() {
        return Err(EditRefused::EmptyText);
    }
    if text.len() > MEMORY_PROMPT_MAX_BYTES {
        return Err(EditRefused::TooLong);
    }
    Ok(text.to_string())
}

pub fn apply(entries: &mut Vec<MemoryEntry>, edit: MemoryEdit) -> Result<(), EditRefused> {
    match edit {
        MemoryEdit::Add { text } => {
            let text = entry_text(&text)?;
            entries.push(user_entry(fresh_user_entry_id(), text, Vec::new()));
        }
        MemoryEdit::Edit { id, text } => {
            let text = entry_text(&text)?;
            let entry = find(entries, &id)?;
            if entry.text != text {
                entry.text = text;
                entry.edited = true;
                entry.updated_at = now_rfc3339();
            }
        }
        MemoryEdit::SetEnabled { id, enabled } => {
            let entry = find(entries, &id)?;
            if entry.enabled != enabled {
                entry.enabled = enabled;
                if !enabled && matches!(entry.source, MemorySource::Learned | MemorySource::User) {
                    entry.edited = true;
                }
                entry.updated_at = now_rfc3339();
            }
        }
        MemoryEdit::Delete { id } => {
            let before = entries.len();
            entries.retain(|entry| entry.id != id);
            if entries.len() == before {
                return Err(EditRefused::NoEntry(id));
            }
        }
    }
    Ok(())
}

fn find<'a>(entries: &'a mut [MemoryEntry], id: &str) -> Result<&'a mut MemoryEntry, EditRefused> {
    entries
        .iter_mut()
        .find(|entry| entry.id == id)
        .ok_or_else(|| EditRefused::NoEntry(id.to_string()))
}

fn user_entry(id: String, text: String, evidence: Vec<MemoryEvidence>) -> MemoryEntry {
    let now = now_rfc3339();
    MemoryEntry {
        id,
        text,
        source: MemorySource::User,
        origin: MemoryOrigin::User,
        evidence,
        enabled: true,
        created_at: now.clone(),
        updated_at: now,
        edited: false,
        scope: None,
        kind: None,
        proposal: None,
        extra: serde_json::Map::new(),
    }
}

pub fn remembered_text(record: &FindingDisposition, reason: &str) -> String {
    let answer = match record.kind {
        DispositionKind::Wrong => "dismissed as wrong",
        DispositionKind::Intentional => "dismissed as intentional",
        DispositionKind::DoesNotMatter | DispositionKind::Fixed => {
            "dismissed as not worth changing"
        }
    };
    let text = format!(
        "Do not report \"{}\" in {}: {answer}. Reason given: {}",
        visible_text(&record.title).trim(),
        visible_text(&record.file).trim(),
        visible_text(reason).trim()
    );
    cut_to_bytes(&text, MEMORY_PROMPT_MAX_BYTES)
}

fn cut_to_bytes(text: &str, max: usize) -> String {
    if text.len() <= max {
        return text.to_string();
    }
    text.char_indices()
        .take_while(|(at, letter)| at + letter.len_utf8() <= max)
        .map(|(_, letter)| letter)
        .collect()
}

pub(crate) fn folder_scope(file: &str) -> Option<String> {
    let file = visible_text(file);
    let file = file.trim().trim_start_matches("./");
    let (folder, _) = file.rsplit_once('/')?;
    let folder = folder.trim_matches('/');
    if folder.is_empty() || folder.contains(['*', '?', '[', ']', '{', '}', '!', '\\']) {
        return None;
    }
    let scope = format!("{folder}/**");
    crate::routes::validate(&scope).ok()?;
    Some(scope)
}

pub fn remember_dismissal(
    entries: &mut Vec<MemoryEntry>,
    record: &FindingDisposition,
    pr: Option<u64>,
) -> Result<bool, EditRefused> {
    let reason = record
        .reason
        .as_deref()
        .map(visible_text)
        .filter(|reason| !reason.trim().is_empty())
        .ok_or(EditRefused::EmptyText)?;
    let id = if record.repeat_key.is_empty() {
        fresh_user_entry_id()
    } else {
        entry_id(&MemorySource::User, &record.repeat_key)
    };
    let evidence = vec![MemoryEvidence {
        pr,
        repeat_key: record.repeat_key.clone(),
        kind: record.kind,
        recorded_at: record.recorded_at.clone(),
    }];
    let mut entry = user_entry(id.clone(), remembered_text(record, &reason), evidence);
    entry.scope = folder_scope(&record.file);
    let mut changed = upsert(entries, entry);
    if let Some(held) = entries
        .iter_mut()
        .find(|held| held.id == id && !held.enabled)
    {
        held.enabled = true;
        held.updated_at = now_rfc3339();
        changed = true;
    }
    Ok(changed)
}

#[cfg(test)]
mod tests;
