use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::path::Path;
use std::time::SystemTime;

use crate::diff::DiffFileHeader;
use crate::tab_identity::DiffMode;

pub fn supports_preview(path: &str) -> bool {
    Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| {
            matches!(
                e.to_ascii_lowercase().as_str(),
                "md" | "markdown" | "mdown" | "mkd" | "mkdn" | "txt" | "text"
            )
        })
}

pub fn image_mime(path: &str) -> Option<&'static str> {
    let extension = Path::new(path).extension()?.to_str()?.to_ascii_lowercase();
    Some(match extension.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "bmp" => "image/bmp",
        "ico" => "image/x-icon",
        "svg" => "image/svg+xml",
        _ => return None,
    })
}

pub fn has_preview(path: &str) -> bool {
    supports_preview(path) || image_mime(path).is_some()
}

fn fingerprint(value: impl Hash) -> String {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    value.hash(&mut h);
    format!("{:016x}", h.finish())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DiskStat {
    pub modified: SystemTime,
    pub size: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PreviewStamps {
    pub mtimes: HashMap<String, SystemTime>,
    pub blob_ids: HashMap<String, String>,
    pub on_disk: HashMap<String, DiskStat>,
}

pub struct StampSource<'a> {
    pub repo_root: &'a str,
    pub checkout_root: Option<&'a str>,
    pub is_remote: bool,
    pub mode: DiffMode,
    pub committed_unpushed: bool,
    pub revision: Option<&'a str>,
}

#[derive(Clone, Copy)]
pub struct PreviewKeyInputs<'a> {
    pub repo_root: &'a str,
    pub remote_repo: Option<&'a str>,
    pub mode: DiffMode,
    pub checkout_root: Option<&'a str>,
    pub preview_head_oid: Option<&'a str>,
    pub history_commit: Option<&'a str>,
    pub raw: Option<&'a str>,
    pub diff_hash: &'a str,
    pub headers: &'a [DiffFileHeader],
    pub mtimes: &'a HashMap<String, SystemTime>,
    pub blob_ids: &'a HashMap<String, String>,
}

impl<'a> PreviewKeyInputs<'a> {
    fn history(&self) -> bool {
        self.mode == DiffMode::History
    }

    pub fn section(&self, path: &str) -> Option<&'a str> {
        let raw = self.raw?;
        let h = self.headers.iter().find(|h| h.path == path)?;
        raw.get(h.byte_offset..h.byte_offset + h.byte_length)
    }
}

pub fn preview_context_key(inputs: &PreviewKeyInputs<'_>) -> String {
    let history = inputs.history();
    let mut blobs: Vec<_> = if history {
        Vec::new()
    } else {
        inputs.blob_ids.iter().collect()
    };
    blobs.sort_by_key(|(path, _)| *path);
    fingerprint((
        inputs.repo_root,
        inputs.remote_repo,
        inputs.mode.git_mode(),
        inputs.checkout_root,
        inputs.preview_head_oid,
        inputs.history_commit,
        if history { None } else { inputs.raw },
        if history { "" } else { inputs.diff_hash },
        blobs,
    ))
}

pub fn file_preview_key(inputs: &PreviewKeyInputs<'_>, path: &str) -> String {
    if !has_preview(path) {
        return String::new();
    }
    file_text_key(inputs, path)
}

pub fn file_text_key(inputs: &PreviewKeyInputs<'_>, path: &str) -> String {
    let history = inputs.history();
    fingerprint((
        inputs.repo_root,
        inputs.remote_repo,
        inputs.mode.git_mode(),
        inputs.preview_head_oid,
        inputs.checkout_root,
        inputs.history_commit,
        path,
        if history {
            None
        } else {
            inputs.blob_ids.get(path)
        },
        if history { None } else { inputs.section(path) },
        if history {
            None
        } else {
            inputs.mtimes.get(path)
        },
    ))
}

pub const MIN_BLOB_ID_LEN: usize = 7;

pub fn valid_oid(oid: &str) -> bool {
    !oid.is_empty() && oid.bytes().all(|b| b.is_ascii_hexdigit()) && !oid.bytes().all(|b| b == b'0')
}

pub fn same_blob(saved: &str, current: &str) -> bool {
    let saved = saved.to_ascii_lowercase();
    let current = current.to_ascii_lowercase();
    matches!(saved.len(), 40 | 64)
        && valid_oid(&saved)
        && valid_oid(&current)
        && saved.len().min(current.len()) >= MIN_BLOB_ID_LEN
        && (saved.starts_with(&current) || current.starts_with(&saved))
}

pub fn blob_id_of(bytes: &[u8], expected: &str) -> Option<String> {
    use sha1::Digest;
    if !valid_oid(expected) {
        return None;
    }
    let expected = expected.to_ascii_lowercase();
    let header = format!("blob {}\0", bytes.len());
    let sha1 = {
        let mut hasher = sha1::Sha1::new();
        hasher.update(&header);
        hasher.update(bytes);
        format!("{:x}", hasher.finalize())
    };
    if sha1.starts_with(&expected) {
        return Some(sha1);
    }
    let sha256 = {
        let mut hasher = sha2::Sha256::new();
        hasher.update(&header);
        hasher.update(bytes);
        format!("{:x}", hasher.finalize())
    };
    sha256.starts_with(&expected).then_some(sha256)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diff::parse_diff_headers;

    const RAW: &str = "diff --git a/docs/a.md b/docs/a.md\nindex 1111111..2222222 100644\n--- a/docs/a.md\n+++ b/docs/a.md\n@@ -1 +1 @@\n-a\n+b\n";

    fn keys(mode: DiffMode) -> (String, String, String) {
        let headers = parse_diff_headers(RAW);
        let mut mtimes = HashMap::new();
        mtimes.insert(
            "docs/a.md".to_string(),
            SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000),
        );
        let mut blobs = HashMap::new();
        blobs.insert("docs/a.md".to_string(), "abc123".to_string());
        let inputs = PreviewKeyInputs {
            repo_root: "/repo",
            remote_repo: Some("o/r"),
            mode,
            checkout_root: Some("/wt"),
            preview_head_oid: Some("deadbeef"),
            history_commit: Some("c0ffee"),
            raw: Some(RAW),
            diff_hash: "hash1",
            headers: &headers,
            mtimes: &mtimes,
            blob_ids: &blobs,
        };
        (
            preview_context_key(&inputs),
            file_preview_key(&inputs, "docs/a.md"),
            file_preview_key(&inputs, "src/a.rs"),
        )
    }

    #[test]
    fn preview_keys_are_pinned_because_they_key_caches() {
        assert_eq!(
            keys(DiffMode::Branch),
            (
                "7638e3b4f17c90bb".into(),
                "3e6ad243da96743d".into(),
                String::new()
            )
        );
        assert_eq!(
            keys(DiffMode::History),
            (
                "4dd51532376c27fa".into(),
                "53b22057a41652db".into(),
                String::new()
            )
        );
        assert_eq!(
            keys(DiffMode::PrDiff),
            (
                "8f23eeed011b2df2".into(),
                "132c9af972504573".into(),
                String::new()
            )
        );
    }

    #[test]
    fn a_history_key_ignores_the_diff_and_the_blobs() {
        let headers = parse_diff_headers(RAW);
        let no_mtimes: HashMap<String, SystemTime> = HashMap::new();
        let no_blobs: HashMap<String, String> = HashMap::new();
        let inputs = |raw: Option<&'static str>, hash: &'static str| PreviewKeyInputs {
            repo_root: "/repo",
            remote_repo: None,
            mode: DiffMode::History,
            checkout_root: None,
            preview_head_oid: None,
            history_commit: Some("c0ffee"),
            raw,
            diff_hash: hash,
            headers: &headers,
            mtimes: &no_mtimes,
            blob_ids: &no_blobs,
        };
        assert_eq!(
            preview_context_key(&inputs(Some(RAW), "a")),
            preview_context_key(&inputs(None, "b"))
        );
    }

    #[test]
    fn a_text_key_keys_every_path_and_equals_the_preview_key_of_a_document() {
        let headers = parse_diff_headers(RAW);
        let no_mtimes: HashMap<String, SystemTime> = HashMap::new();
        let no_blobs: HashMap<String, String> = HashMap::new();
        let inputs = PreviewKeyInputs {
            repo_root: "/repo",
            remote_repo: None,
            mode: DiffMode::Branch,
            checkout_root: None,
            preview_head_oid: None,
            history_commit: None,
            raw: Some(RAW),
            diff_hash: "a",
            headers: &headers,
            mtimes: &no_mtimes,
            blob_ids: &no_blobs,
        };
        assert_eq!(
            file_text_key(&inputs, "docs/a.md"),
            file_preview_key(&inputs, "docs/a.md")
        );
        assert!(!file_text_key(&inputs, "src/a.rs").is_empty());
        assert_ne!(
            file_text_key(&inputs, "src/a.rs"),
            file_text_key(&inputs, "src/b.rs")
        );
    }

    const MOVED_TEXT: &[u8] =
        b"# Title\nadded 1\nadded 2\nadded 3\nadded 4\nadded 5\nintro\nthe anchored sentence\noutro\n";
    const MOVED_BLOB: &str = "c5c51333dd61fa192211ca0cb991306cfa11bf13";

    #[test]
    fn a_saved_blob_id_matches_a_short_id_by_its_prefix() {
        assert!(same_blob(MOVED_BLOB, "c5c5133"));
        assert!(
            !same_blob("c5c5133", MOVED_BLOB),
            "the saved side is a full id"
        );
        assert!(!same_blob("c5c51333dd", "c5c5133"));
        assert!(same_blob(MOVED_BLOB, "C5C51333DD"));
        assert!(same_blob(MOVED_BLOB, MOVED_BLOB));
        assert!(!same_blob(MOVED_BLOB, "c5c5134"));
        assert!(!same_blob(MOVED_BLOB, "c5c513"), "shorter than seven");
        assert!(!same_blob("not-hex-at-all", "not-hex"));
        assert!(!same_blob("0000000000", "0000000"));
        assert!(!same_blob("", MOVED_BLOB));
    }

    #[test]
    fn a_text_gets_its_full_blob_id_only_when_it_is_the_named_blob() {
        assert_eq!(
            blob_id_of(MOVED_TEXT, "c5c5133").as_deref(),
            Some(MOVED_BLOB)
        );
        assert_eq!(blob_id_of(MOVED_TEXT, "2222222"), None);
        assert_eq!(blob_id_of(MOVED_TEXT, "zzzzzzz"), None);
        assert_eq!(blob_id_of(MOVED_TEXT, ""), None);
    }

    #[test]
    fn only_text_and_image_paths_have_a_preview() {
        assert!(supports_preview("README.MD"));
        assert!(!supports_preview("src/a.rs"));
        assert_eq!(image_mime("logo.SVG"), Some("image/svg+xml"));
        assert!(has_preview("notes.txt") && has_preview("a.png"));
        assert!(!has_preview("a.rs"));
    }
}
