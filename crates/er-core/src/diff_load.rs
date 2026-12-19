use crate::diff::{self as git, CompactionConfig, DiffFile, DiffFileHeader};
use crate::hash;
use std::collections::{HashMap, HashSet};

pub const LAZY_PARSE_BYTES: usize = 200_000;

pub struct ParsedDiff {
    pub files: Vec<DiffFile>,
    pub headers: Vec<DiffFileHeader>,
    pub lazy: bool,
}

pub fn parse_raw(
    raw: &str,
    compaction: &CompactionConfig,
    is_expanded: impl Fn(&str) -> bool,
) -> ParsedDiff {
    if raw.len() > LAZY_PARSE_BYTES {
        let headers = git::parse_diff_headers(raw);
        let files = git::lazy_files_with_compaction(raw, &headers, compaction, is_expanded);
        ParsedDiff {
            files,
            headers,
            lazy: true,
        }
    } else {
        let mut files = git::parse_diff(raw);
        let headers = git::parse_diff_headers(raw);
        git::compact_files(&mut files, compaction);
        ParsedDiff {
            files,
            headers,
            lazy: false,
        }
    }
}

pub fn diff_hash(raw: &str, full: bool) -> String {
    if full {
        hash::compute_diff_hash(raw)
    } else {
        format!("{:016x}", hash::compute_diff_hash_fast(raw))
    }
}

pub fn reviewed_file_hashes(
    raw: &str,
    reviewed: &HashMap<String, String>,
) -> HashMap<String, String> {
    let wanted: HashSet<String> = reviewed.keys().cloned().collect();
    hash::compute_per_file_hashes_for(raw, &wanted)
}

pub fn changed_reviewed(
    reviewed: &HashMap<String, String>,
    hashes: &HashMap<String, String>,
) -> Vec<String> {
    reviewed
        .iter()
        .filter_map(|(path, stored_hash)| {
            if stored_hash.is_empty() {
                return None;
            }
            match hashes.get(path) {
                Some(h) if h == stored_hash => None,
                _ => Some(path.clone()),
            }
        })
        .collect()
}

pub fn orphaned_reviewed(
    reviewed: &HashMap<String, String>,
    active: &[impl std::borrow::Borrow<DiffFile>],
) -> Vec<String> {
    let active: HashSet<&str> = active.iter().map(|f| f.borrow().path.as_str()).collect();
    reviewed
        .keys()
        .filter(|p| !active.contains(p.as_str()))
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const RAW: &str = "diff --git a/a.rs b/a.rs\n--- a/a.rs\n+++ b/a.rs\n@@ -1 +1 @@\n-a\n+b\n";
    const RENAME: &str = "diff --git a/old.rs b/new.rs\nsimilarity index 90%\nrename from old.rs\nrename to new.rs\n--- a/old.rs\n+++ b/new.rs\n@@ -1,1 +1,2 @@\n a\n+b\n";

    fn marks(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    #[test]
    fn a_diff_over_the_byte_limit_parses_headers_only() {
        let mut raw = RAW.to_string();
        raw.push_str(&"x".repeat(LAZY_PARSE_BYTES));
        let lazy = parse_raw(&raw, &CompactionConfig::default(), |_| false);
        assert!(lazy.lazy);
        let eager = parse_raw(RAW, &CompactionConfig::default(), |_| false);
        assert!(!eager.lazy);
        assert_eq!(eager.files[0].path, "a.rs");
        assert!(!eager.files[0].hunks.is_empty());
    }

    #[test]
    fn the_full_hash_is_sha256_and_the_quick_hash_is_sixteen_hex_digits() {
        assert_eq!(diff_hash(RAW, true), hash::compute_diff_hash(RAW));
        let quick = diff_hash(RAW, false);
        assert_eq!(quick.len(), 16);
        assert_eq!(quick, format!("{:016x}", hash::compute_diff_hash_fast(RAW)));
    }

    #[test]
    fn a_mark_with_no_stored_hash_stays_and_a_missing_or_moved_hash_changes() {
        let reviewed = marks(&[("legacy.rs", ""), ("same.rs", "h1"), ("moved.rs", "h2")]);
        let hashes = marks(&[("same.rs", "h1"), ("moved.rs", "other")]);
        assert_eq!(changed_reviewed(&reviewed, &hashes), ["moved.rs"]);

        let gone = marks(&[("gone.rs", "h3")]);
        assert_eq!(changed_reviewed(&gone, &HashMap::new()), ["gone.rs"]);
    }

    #[test]
    fn reviewed_paths_absent_from_the_diff_are_orphans() {
        let files = parse_raw(RAW, &CompactionConfig::default(), |_| false).files;
        let reviewed = marks(&[("a.rs", "h"), ("elsewhere.rs", "h")]);
        assert_eq!(orphaned_reviewed(&reviewed, &files), ["elsewhere.rs"]);
    }

    #[test]
    fn a_reviewed_rename_reads_stale_after_its_content_changes() {
        let mut stored = HashMap::new();
        stored.insert(
            "new.rs".to_string(),
            hash::compute_per_file_hash(RENAME, "new.rs").unwrap_or_default(),
        );
        let v2 = RENAME.replace("+b", "+c");
        assert_eq!(
            changed_reviewed(&stored, &reviewed_file_hashes(&v2, &stored)),
            ["new.rs"]
        );
    }

    #[test]
    fn reviewed_hashes_cover_only_the_reviewed_paths() {
        let reviewed = marks(&[("a.rs", "stale")]);
        let hashes = reviewed_file_hashes(RAW, &reviewed);
        assert_eq!(hashes.len(), 1);
        assert!(hashes.contains_key("a.rs"));
    }
}
