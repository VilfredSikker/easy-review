use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};

pub fn compute_diff_hash(raw_diff: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(raw_diff.as_bytes());
    format!("{:x}", hasher.finalize())
}

pub fn compute_diff_hash_fast(raw_diff: &str) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    raw_diff.hash(&mut hasher);
    hasher.finish()
}

pub fn compute_per_file_hashes(raw_diff: &str) -> HashMap<String, String> {
    section_hashes(raw_diff, None)
}

pub fn compute_per_file_hashes_for(
    raw_diff: &str,
    wanted: &HashSet<String>,
) -> HashMap<String, String> {
    section_hashes(raw_diff, Some(wanted))
}

pub fn stamp_file_hashes(map: &mut HashMap<String, String>, diff: &str) {
    *map = compute_per_file_hashes(diff);
}

pub fn moved_files(
    recorded: &HashMap<String, String>,
    current: &HashMap<String, String>,
) -> HashSet<String> {
    recorded
        .iter()
        .filter(|(path, hash)| current.get(*path) != Some(*hash))
        .map(|(path, _)| path.clone())
        .collect()
}

pub fn compute_per_file_hash(raw_diff: &str, path: &str) -> Option<String> {
    let mut wanted = HashSet::new();
    wanted.insert(path.to_string());
    section_hashes(raw_diff, Some(&wanted)).remove(path)
}

fn section_hashes(raw_diff: &str, wanted: Option<&HashSet<String>>) -> HashMap<String, String> {
    let mut hashes = HashMap::new();
    if matches!(wanted, Some(w) if w.is_empty()) {
        return hashes;
    }
    let mut current_file: Option<String> = None;
    let mut current_section = String::new();
    let mut current_wanted = false;

    for line in raw_diff.lines() {
        if line.starts_with("diff --git a/") {
            if let Some(file) = current_file.take() {
                if current_wanted {
                    hashes.insert(file, compute_diff_hash(&current_section));
                }
            }
            let path = line
                .strip_prefix("diff --git a/")
                .and_then(|rest| rest.split(" b/").next())
                .unwrap_or("")
                .to_string();
            current_wanted = wanted.is_none_or(|w| w.contains(&path));
            current_file = Some(path);
            current_section.clear();
            if current_wanted {
                current_section.push_str(line);
                current_section.push('\n');
            }
        } else if current_file.is_some() && current_wanted {
            current_section.push_str(line);
            current_section.push('\n');
        }
    }

    if let Some(file) = current_file {
        if current_wanted {
            hashes.insert(file, compute_diff_hash(&current_section));
        }
    }

    hashes
}

#[cfg(test)]
mod tests {
    use super::*;

    const MULTI_DIFF: &str = concat!(
        "diff --git a/foo.rs b/foo.rs\n",
        "index abc..def 100644\n",
        "--- a/foo.rs\n",
        "+++ b/foo.rs\n",
        "@@ -1,2 +1,3 @@\n",
        "+line1\n",
        " context\n",
        "diff --git a/bar.rs b/bar.rs\n",
        "index 111..222 100644\n",
        "+line2\n",
        "diff --git a/baz.rs b/baz.rs\n",
        "+line3\n",
    );

    const RENAME: &str = "diff --git a/old.rs b/new.rs\nsimilarity index 90%\nrename from old.rs\nrename to new.rs\n--- a/old.rs\n+++ b/new.rs\n@@ -1,1 +1,2 @@\n a\n+b\n";

    #[test]
    fn a_rename_is_keyed_by_its_new_path() {
        let hashes = compute_per_file_hashes(RENAME);
        let mut keys: Vec<&str> = hashes.keys().map(String::as_str).collect();
        keys.sort_unstable();
        assert_eq!(keys, vec!["new.rs"]);
        assert!(compute_per_file_hash(RENAME, "new.rs").is_some());
    }

    #[test]
    fn a_rename_and_a_new_file_at_the_old_path_keep_two_hashes() {
        let diff = format!(
            "{RENAME}diff --git a/old.rs b/old.rs\nnew file mode 100644\n--- /dev/null\n+++ b/old.rs\n@@ -0,0 +1 @@\n+fresh\n"
        );
        let hashes = compute_per_file_hashes(&diff);
        assert_eq!(hashes.len(), 2);
        let mut keys: Vec<&str> = hashes.keys().map(String::as_str).collect();
        keys.sort_unstable();
        assert_eq!(keys, vec!["new.rs", "old.rs"]);
        assert_ne!(hashes["new.rs"], hashes["old.rs"]);
    }

    #[test]
    fn compute_diff_hash_empty_string_returns_known_sha256() {
        let hash = compute_diff_hash("");
        assert_eq!(
            hash,
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
    }

    #[test]
    fn compute_diff_hash_is_deterministic() {
        let input = "diff --git a/foo.rs b/foo.rs\n+let x = 1;";
        let first = compute_diff_hash(input);
        let second = compute_diff_hash(input);
        assert_eq!(first, second);
    }

    #[test]
    fn compute_diff_hash_different_inputs_produce_different_hashes() {
        let hash_a = compute_diff_hash("input a");
        let hash_b = compute_diff_hash("input b");
        assert_ne!(hash_a, hash_b);
    }

    #[test]
    fn compute_diff_hash_non_empty_produces_64_char_hex() {
        let hash = compute_diff_hash("some diff content");
        assert_eq!(
            hash,
            "b5949b4e084b58626df729a9e6df634b3dbe207d8234f62cec3f368b3b6b99f6"
        );
    }

    #[test]
    fn per_file_hashes_empty_diff_returns_empty() {
        let hashes = compute_per_file_hashes("");
        assert!(hashes.is_empty());
    }

    #[test]
    fn per_file_hashes_single_file() {
        let diff = "diff --git a/src/main.rs b/src/main.rs\nindex abc..def 100644\n--- a/src/main.rs\n+++ b/src/main.rs\n@@ -1,3 +1,4 @@\n+use std::io;\n fn main() {\n }\n";
        let hashes = compute_per_file_hashes(diff);
        assert_eq!(hashes.len(), 1);
        assert_eq!(
            hashes["src/main.rs"],
            "9792f1716d22c5c9c79af1d08e346e85ebd1970883114f21021ce834019ddf79"
        );
    }

    #[test]
    fn per_file_hashes_multiple_files() {
        let diff = "diff --git a/foo.rs b/foo.rs\n+line1\ndiff --git a/bar.rs b/bar.rs\n+line2\n";
        let hashes = compute_per_file_hashes(diff);
        assert_eq!(hashes.len(), 2);
        assert!(hashes.contains_key("foo.rs"));
        assert!(hashes.contains_key("bar.rs"));
        assert_ne!(hashes["foo.rs"], hashes["bar.rs"]);
    }

    #[test]
    fn per_file_hashes_deterministic() {
        let diff = "diff --git a/x.rs b/x.rs\n+hello\n";
        let first = compute_per_file_hashes(diff);
        let second = compute_per_file_hashes(diff);
        assert_eq!(first, second);
    }

    #[test]
    fn per_file_hashes_changed_content_changes_hash() {
        let diff_v1 = "diff --git a/x.rs b/x.rs\n+version1\n";
        let diff_v2 = "diff --git a/x.rs b/x.rs\n+version2\n";
        let h1 = compute_per_file_hashes(diff_v1);
        let h2 = compute_per_file_hashes(diff_v2);
        assert_ne!(h1["x.rs"], h2["x.rs"]);
    }

    #[test]
    fn targeted_hashes_match_the_full_pass_exactly() {
        let full = compute_per_file_hashes(MULTI_DIFF);

        for wanted in [
            vec!["foo.rs"],
            vec!["bar.rs"],
            vec!["baz.rs"],
            vec!["foo.rs", "baz.rs"],
            vec!["bar.rs", "baz.rs"],
            vec!["foo.rs", "bar.rs", "baz.rs"],
        ] {
            let set: std::collections::HashSet<String> =
                wanted.iter().map(|s| s.to_string()).collect();
            let targeted = compute_per_file_hashes_for(MULTI_DIFF, &set);
            assert_eq!(
                targeted.len(),
                wanted.len(),
                "only wanted files are returned for {wanted:?}"
            );
            for path in &wanted {
                assert_eq!(
                    targeted[*path], full[*path],
                    "hash for {path} must match the full pass"
                );
            }
        }
    }

    #[test]
    fn targeted_hashes_omit_unwanted_files() {
        let wanted: std::collections::HashSet<String> =
            ["foo.rs".to_string()].into_iter().collect();
        let hashes = compute_per_file_hashes_for(MULTI_DIFF, &wanted);
        assert_eq!(hashes.len(), 1);
        assert!(hashes.contains_key("foo.rs"));
        assert!(!hashes.contains_key("bar.rs"));
        assert!(!hashes.contains_key("baz.rs"));
    }

    #[test]
    fn targeted_hashes_empty_wanted_is_empty() {
        let hashes = compute_per_file_hashes_for(MULTI_DIFF, &std::collections::HashSet::new());
        assert!(hashes.is_empty());
    }

    #[test]
    fn stamp_file_hashes_covers_every_file_in_the_diff() {
        let mut map = HashMap::new();
        stamp_file_hashes(&mut map, MULTI_DIFF);
        assert_eq!(map, compute_per_file_hashes(MULTI_DIFF));
        let mut keys: Vec<&str> = map.keys().map(String::as_str).collect();
        keys.sort_unstable();
        assert_eq!(keys, vec!["bar.rs", "baz.rs", "foo.rs"]);
    }

    #[test]
    fn stamp_file_hashes_replaces_what_the_agent_wrote() {
        let mut map = HashMap::new();
        map.insert("foo.rs".to_string(), "agent guess".to_string());
        map.insert("not-in-diff.rs".to_string(), "agent guess".to_string());
        stamp_file_hashes(&mut map, MULTI_DIFF);
        assert_eq!(map, compute_per_file_hashes(MULTI_DIFF));
    }

    #[test]
    fn moved_files_are_the_recorded_paths_whose_hash_changed_or_left() {
        let recorded = compute_per_file_hashes(MULTI_DIFF);
        let current = compute_per_file_hashes(concat!(
            "diff --git a/foo.rs b/foo.rs\n",
            "+changed\n",
            "diff --git a/bar.rs b/bar.rs\n",
            "index 111..222 100644\n",
            "+line2\n",
            "diff --git a/new.rs b/new.rs\n",
            "+new\n",
        ));
        let mut moved: Vec<String> = moved_files(&recorded, &current).into_iter().collect();
        moved.sort_unstable();
        assert_eq!(moved, vec!["baz.rs", "foo.rs"]);
    }

    #[test]
    fn single_file_hash_matches_the_full_pass() {
        let full = compute_per_file_hashes(MULTI_DIFF);
        assert_eq!(
            compute_per_file_hash(MULTI_DIFF, "bar.rs").unwrap(),
            full["bar.rs"]
        );
        assert!(
            compute_per_file_hash(MULTI_DIFF, "absent.rs").is_none(),
            "a path absent from the diff has no hash"
        );
    }
}
