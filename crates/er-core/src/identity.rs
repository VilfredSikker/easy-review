//! ADR 0035

use sha1::{Digest, Sha1};

pub fn canonical_finding_text(text: &str) -> String {
    let collapsed: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    collapsed.to_lowercase()
}

pub fn finding_key(file: &str, line: Option<usize>, text: &str) -> String {
    let canonical = canonical_finding_text(text);
    let anchor = line.map(|l| l.to_string()).unwrap_or_default();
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
        let at_ten = finding_key("src/a.rs", Some(10), "missing null check");
        let at_four_hundred = finding_key("src/a.rs", Some(400), "missing null check");
        assert_ne!(at_ten, at_four_hundred);
        assert_ne!(
            at_ten,
            finding_key("src/b.rs", Some(10), "missing null check")
        );
    }

    #[test]
    fn finding_key_is_stable_and_normalises_text() {
        let a = finding_key("src/a.rs", Some(10), "  Missing   Null Check ");
        let b = finding_key("src/a.rs", Some(10), "missing null check");
        assert_eq!(a, b);
        assert_eq!(a.len(), 40);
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
            finding_key("src/a.rs", None, "issue")
        );
    }

    #[test]
    fn finding_key_without_a_line_differs_from_line_one() {
        assert_ne!(
            finding_key("src/a.rs", None, "issue"),
            finding_key("src/a.rs", Some(1), "issue")
        );
    }
}
