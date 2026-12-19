//! ADR 0035

use sha1::{Digest, Sha1};

pub fn canonical_finding_text(text: &str) -> String {
    let collapsed: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    collapsed.to_lowercase()
}

pub fn finding_key(file: &str, line: Option<usize>, hunk: Option<usize>, text: &str) -> String {
    let canonical = canonical_finding_text(text);
    let anchor = match (line, hunk) {
        (Some(line), _) => line.to_string(),
        (None, Some(hunk)) => format!("h{hunk}"),
        (None, None) => String::new(),
    };
    let payload = format!("{file}\0{anchor}\0{canonical}");
    let digest = Sha1::digest(payload.as_bytes());
    format!("{digest:x}")
}

pub fn no_repeat_key(file: &str, text: &str) -> String {
    let canonical = canonical_finding_text(text);
    let payload = format!("{file}\0{canonical}");
    let digest = Sha1::digest(payload.as_bytes());
    format!("{digest:x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finding_key_separates_same_title_different_line() {
        let at_ten = finding_key("src/a.rs", Some(10), None, "missing null check");
        let at_four_hundred = finding_key("src/a.rs", Some(400), None, "missing null check");
        assert_ne!(at_ten, at_four_hundred);
        assert_ne!(
            at_ten,
            finding_key("src/b.rs", Some(10), None, "missing null check")
        );
    }

    #[test]
    fn finding_key_is_stable_and_normalises_text() {
        let a = finding_key("src/a.rs", Some(10), None, "  Missing   Null Check ");
        let b = finding_key("src/a.rs", Some(10), None, "missing null check");
        assert_eq!(a, b);
        assert_eq!(a.len(), 40);
    }

    #[test]
    fn finding_key_without_a_line_separates_hunks() {
        assert_ne!(
            finding_key("src/a.rs", None, Some(0), "issue"),
            finding_key("src/a.rs", None, Some(3), "issue")
        );
    }

    #[test]
    fn finding_key_hunk_anchor_never_equals_a_line() {
        assert_ne!(
            finding_key("src/a.rs", None, Some(1), "issue"),
            finding_key("src/a.rs", Some(1), None, "issue")
        );
    }

    #[test]
    fn no_repeat_key_ignores_the_line_and_normalises_text() {
        assert_eq!(
            no_repeat_key("src/a.rs", "  Missing   Null Check "),
            no_repeat_key("src/a.rs", "missing null check")
        );
        assert_ne!(
            no_repeat_key("src/a.rs", "missing null check"),
            no_repeat_key("src/b.rs", "missing null check")
        );
        assert_ne!(
            no_repeat_key("src/a.rs", "issue"),
            finding_key("src/a.rs", None, None, "issue")
        );
    }

    #[test]
    fn finding_key_keeps_stored_keys() {
        assert_eq!(
            finding_key("src/a.rs", Some(10), None, "missing null check"),
            "a4407a7565482317e67db71999288b58f88699ee"
        );
        assert_eq!(
            finding_key("src/a.rs", None, None, "issue"),
            "edd88a3a58fbcfb9ac2875f242e23f7f46315b23"
        );
    }

    #[test]
    fn finding_key_without_a_line_differs_from_line_one() {
        assert_ne!(
            finding_key("src/a.rs", None, None, "issue"),
            finding_key("src/a.rs", Some(1), None, "issue")
        );
    }
}
