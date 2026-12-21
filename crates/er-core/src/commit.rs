#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct CommitInfo {
    pub hash: String,
    pub short_hash: String,
    pub subject: String,
    pub author: String,
    pub date: String,
    pub relative_date: String,
    pub file_count: usize,
    pub adds: usize,
    pub dels: usize,
    pub is_merge: bool,
    /// Whether `file_count`/`adds`/`dels` came from a real diffstat. `git log
    /// --shortstat` always gives one; `gh pr view --json commits` never does,
    /// and its zeros mean unknown, not an empty commit.
    #[serde(default)]
    pub diffstat_known: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub er_items: Vec<String>,
}

pub const ER_ITEM_TRAILER: &str = "Er-Item";

pub const ER_ITEM_SEPARATOR: char = '\x1f';

pub fn er_items_from_field(field: &str) -> Vec<String> {
    let mut items: Vec<String> = Vec::new();
    for value in field.split(ER_ITEM_SEPARATOR) {
        if let Some(id) = item_id(value) {
            if !items.iter().any(|held| held == id) {
                items.push(id.to_string());
            }
        }
    }
    items
}

pub fn er_items_from_body(body: &str) -> Vec<String> {
    let normalized = body.replace("\r\n", "\n");
    let Some(block) = normalized
        .trim_end()
        .rsplit("\n\n")
        .next()
        .filter(|block| !block.trim().is_empty())
    else {
        return Vec::new();
    };
    let mut values = Vec::new();
    for line in block.lines() {
        let Some((key, value)) = trailer(line) else {
            return Vec::new();
        };
        if key.eq_ignore_ascii_case(ER_ITEM_TRAILER) {
            values.push(value);
        }
    }
    let joined = values.join(&ER_ITEM_SEPARATOR.to_string());
    er_items_from_field(&joined)
}

fn trailer(line: &str) -> Option<(&str, &str)> {
    let (key, value) = line.split_once(':')?;
    let token = !key.is_empty() && key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
    token.then_some((key, value))
}

fn item_id(raw: &str) -> Option<&str> {
    let id = raw.trim();
    let shaped = !id.is_empty()
        && id.chars().count() <= 128
        && id.chars().all(|c| !c.is_whitespace() && !c.is_control());
    shaped.then_some(id)
}

pub fn full_sha(raw: &str) -> Option<String> {
    let sha = raw.trim();
    let full = matches!(sha.len(), 40 | 64) && sha.bytes().all(|b| b.is_ascii_hexdigit());
    full.then(|| sha.to_ascii_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_trailer_block_names_each_item_once() {
        let body = "Why it changed.\n\nEr-Item: q-1-0\ner-item: n-2-1\nCo-Authored-By: A <a@b>\nEr-Item: q-1-0\n";
        assert_eq!(er_items_from_body(body), ["q-1-0", "n-2-1"]);
    }

    #[test]
    fn only_the_last_paragraph_is_read_and_only_when_every_line_is_a_trailer() {
        assert!(er_items_from_body("Er-Item: q-1\n\nPlain closing words.").is_empty());
        assert!(er_items_from_body("Body.\n\nEr-Item: q-1\nnot a trailer line").is_empty());
        assert!(er_items_from_body("Body.\n\nEr-Item: q-1\n  folded").is_empty());
        assert!(er_items_from_body("Er-Item q-1").is_empty());
        assert_eq!(er_items_from_body("Er-Item: q-1\r\n"), ["q-1"]);
    }

    #[test]
    fn a_value_that_is_not_one_id_is_dropped() {
        assert!(er_items_from_body("Body.\n\nEr-Item: q-1 and q-2").is_empty());
        assert!(er_items_from_body("Body.\n\nEr-Item:   ").is_empty());
        let long = "x".repeat(129);
        assert!(er_items_from_field(&long).is_empty());
        assert_eq!(er_items_from_field("q-1\x1f\x1fn-2"), ["q-1", "n-2"]);
    }

    #[test]
    fn only_a_whole_sha_reads_as_a_commit() {
        let sha = "A".repeat(40);
        assert_eq!(full_sha(&sha), Some("a".repeat(40)));
        assert_eq!(full_sha(&"b".repeat(64)), Some("b".repeat(64)));
        assert_eq!(full_sha("abc1234"), None);
        assert_eq!(full_sha(&"g".repeat(40)), None);
        assert_eq!(full_sha(&"a".repeat(41)), None);
    }
}
