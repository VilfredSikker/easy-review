pub fn approval_covers_older_commit(
    state: &str,
    commit_oid: Option<&str>,
    head_oid: Option<&str>,
) -> bool {
    match (present(commit_oid), present(head_oid)) {
        (Some(commit), Some(head)) => state == "APPROVED" && !commit.eq_ignore_ascii_case(head),
        _ => false,
    }
}

fn present(oid: Option<&str>) -> Option<&str> {
    oid.map(str::trim).filter(|oid| !oid.is_empty())
}

pub fn short_oid(oid: &str) -> String {
    oid.chars().take(7).collect()
}

pub fn older_approval_note(commit_oid: &str, head_oid: &str) -> String {
    format!(
        "approved {} · PR now at {}",
        short_oid(commit_oid),
        short_oid(head_oid)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const OLD: &str = "abc1234aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const HEAD: &str = "def5678bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    const HEAD_UPPER: &str = "DEF5678BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB";

    #[test]
    fn approval_covers_older_commit_rule_table() {
        let cases: &[(&str, Option<&str>, Option<&str>, bool)] = &[
            ("APPROVED", Some(OLD), Some(HEAD), true),
            ("APPROVED", Some(HEAD), Some(HEAD), false),
            ("APPROVED", Some(HEAD_UPPER), Some(HEAD), false),
            ("APPROVED", None, Some(HEAD), false),
            ("APPROVED", Some(OLD), None, false),
            ("APPROVED", Some(""), Some(HEAD), false),
            ("APPROVED", Some(OLD), Some(""), false),
            ("DISMISSED", Some(OLD), Some(HEAD), false),
            ("COMMENTED", Some(OLD), Some(HEAD), false),
            ("CHANGES_REQUESTED", Some(OLD), Some(HEAD), false),
            ("PENDING", Some(OLD), Some(HEAD), false),
            ("", Some(OLD), Some(HEAD), false),
        ];
        for (state, commit, head, want) in cases {
            assert_eq!(
                approval_covers_older_commit(state, *commit, *head),
                *want,
                "{state} {commit:?} {head:?}"
            );
        }
    }

    #[test]
    fn older_approval_note_names_both_short_oids() {
        assert_eq!(
            older_approval_note(OLD, HEAD),
            "approved abc1234 · PR now at def5678"
        );
    }

    #[test]
    fn short_oid_keeps_a_short_value_whole() {
        assert_eq!(short_oid("abc"), "abc");
        assert_eq!(short_oid(OLD), "abc1234");
    }
}
