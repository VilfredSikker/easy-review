pub use er_core::change_facts::{render_change_facts, OwnedRepoRules, RepoRules};
pub use er_core::triage::CHANGE_FACTS_FILE;

/// Write `change-facts.md` under `er_dir` for `raw`.
///
/// Written on every call, unlike `diff-tmp`: the facts depend on the repo's
/// rule tables as well as the diff, so an unchanged diff after a
/// `[file_kinds]` or `[risk]` edit still needs a fresh file.
pub fn write_change_facts(er_dir: &str, raw: &str, rules: RepoRules<'_>) -> Result<(), String> {
    let facts = render_change_facts(&crate::git::parse_diff_headers(raw), rules);
    super::prepared_diff::atomic_write(std::path::Path::new(er_dir), CHANGE_FACTS_FILE, &facts)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::FileKindRepoConfig;

    #[test]
    fn write_change_facts_rewrites_on_every_call() {
        let dir = tempfile::tempdir().unwrap();
        let er_dir = dir.path().to_str().unwrap();
        let raw = "diff --git a/src/a.rs b/src/a.rs\n--- a/src/a.rs\n+++ b/src/a.rs\n@@ -1,1 +1,2 @@\n a\n+b\n";
        let kinds = FileKindRepoConfig::default();
        write_change_facts(
            er_dir,
            raw,
            RepoRules {
                file_kinds: &kinds,
                risk: None,
            },
        )
        .unwrap();
        let first = std::fs::read_to_string(dir.path().join(CHANGE_FACTS_FILE)).unwrap();
        assert!(first.contains("undeclared"));

        let risk = crate::config::test_support::risk_rules(&[], Some("low"));
        write_change_facts(
            er_dir,
            raw,
            RepoRules {
                file_kinds: &kinds,
                risk: Some(&risk),
            },
        )
        .unwrap();
        let second = std::fs::read_to_string(dir.path().join(CHANGE_FACTS_FILE)).unwrap();
        assert!(second.contains("low (default)"), "{second}");
    }
}
