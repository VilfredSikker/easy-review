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
