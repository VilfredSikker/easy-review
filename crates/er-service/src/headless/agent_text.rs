use anyhow::{bail, Result};

pub const MAX_REPLY_CHARS: usize = 16_000;
pub const MAX_AUTHOR_CHARS: usize = 64;
pub const MAX_ID_CHARS: usize = 128;
const SHOWN_CHARS: usize = 40;

pub fn reply_text(text: &str) -> Result<String> {
    let cleaned = cleaned(text);
    if cleaned.trim().is_empty() {
        bail!("reply text must be non-empty");
    }
    let chars = cleaned.chars().count();
    if chars > MAX_REPLY_CHARS {
        bail!("reply text is {chars} characters; the limit is {MAX_REPLY_CHARS}");
    }
    Ok(cleaned)
}

pub fn author(raw: Option<&str>) -> Result<String> {
    let name = cleaned(raw.unwrap_or_default())
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if name.is_empty() {
        return Ok("agent".to_string());
    }
    let chars = name.chars().count();
    if chars > MAX_AUTHOR_CHARS {
        bail!("author is {chars} characters; the limit is {MAX_AUTHOR_CHARS}");
    }
    Ok(name)
}

pub fn item_id(raw: &str) -> Result<&str> {
    let id = raw.trim();
    if id.is_empty() {
        bail!("id must be non-empty");
    }
    if id.chars().count() > MAX_ID_CHARS || id.chars().any(|c| !kept(c) || c.is_whitespace()) {
        bail!("id {} is not an item id", shown(id));
    }
    Ok(id)
}

pub fn shown(raw: &str) -> String {
    let mut text: String = raw.chars().filter(|c| kept(*c)).take(SHOWN_CHARS).collect();
    if raw.chars().count() > SHOWN_CHARS {
        text.push('…');
    }
    format!("'{text}'")
}

fn cleaned(text: &str) -> String {
    text.replace("\r\n", "\n")
        .chars()
        .filter(|c| kept(*c))
        .collect()
}

fn kept(c: char) -> bool {
    if matches!(c, '\n' | '\t') {
        return true;
    }
    !c.is_control()
        && !matches!(
            c,
            '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}'
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reply_drops_control_and_direction_characters_and_keeps_lines() {
        let text = reply_text("ok\u{1b}[31m red\r\nnext\u{202E}line\tend\u{0}").unwrap();
        assert_eq!(text, "ok[31m red\nnextline\tend");
    }

    #[test]
    fn a_reply_of_only_control_characters_is_empty() {
        assert!(reply_text("\u{7}\u{1b} \n").is_err());
    }

    #[test]
    fn a_reply_over_the_limit_is_refused_not_cut() {
        assert!(reply_text(&"a".repeat(MAX_REPLY_CHARS)).is_ok());
        let error = reply_text(&"a".repeat(MAX_REPLY_CHARS + 1)).unwrap_err();
        assert!(error.to_string().contains("limit"));
    }

    #[test]
    fn an_author_is_one_line_and_defaults_to_agent() {
        assert_eq!(author(None).unwrap(), "agent");
        assert_eq!(author(Some(" \u{1b} ")).unwrap(), "agent");
        assert_eq!(author(Some("code\nbot\u{202E}")).unwrap(), "code bot");
        assert!(author(Some(&"a".repeat(MAX_AUTHOR_CHARS + 1))).is_err());
    }

    #[test]
    fn an_item_id_is_bounded_and_echoed_short() {
        assert_eq!(item_id(" q-1 ").unwrap(), "q-1");
        assert!(item_id("").is_err());
        assert!(item_id("q 1").is_err());
        assert!(item_id("q-\u{1b}").is_err());
        let error = item_id(&"x".repeat(MAX_ID_CHARS + 1)).unwrap_err();
        assert!(error.to_string().len() < 80);
    }
}
