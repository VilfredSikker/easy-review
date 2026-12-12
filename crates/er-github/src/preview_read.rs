use std::io::Read;
use std::path::{Component, Path};
use std::sync::Arc;

use anyhow::{bail, Context, Result};

use er_core::preview_key::{
    blob_id_of, file_preview_key, image_mime, preview_context_key, supports_preview, valid_oid,
    PreviewKeyInputs,
};
use er_core::status::FileStatus;
use er_core::tab_identity::DiffMode;

pub const MAX_PREVIEW_BYTES: usize = 1024 * 1024;
pub const MAX_IMAGE_PREVIEW_BYTES: usize = 8 * 1024 * 1024;

#[derive(Debug, Clone)]
pub(crate) enum Source {
    Diff(String, bool),
    Blob(String, String),
    Checkout(String, Option<std::time::SystemTime>),
    Remote(String, String, bool, Option<String>),
}

#[derive(Clone)]
pub struct FilePreviewRequest {
    pub path: String,
    pub preview_context_key: String,
    pub preview_key: String,
    pub(crate) source: Source,
    pub(crate) github: Arc<dyn crate::GitHub>,
}

impl std::fmt::Debug for FilePreviewRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FilePreviewRequest")
            .field("path", &self.path)
            .field("preview_context_key", &self.preview_context_key)
            .field("preview_key", &self.preview_key)
            .finish_non_exhaustive()
    }
}

pub struct PreviewSource<'a> {
    pub keys: PreviewKeyInputs<'a>,
    pub is_remote: bool,
    pub pr_number: Option<u64>,
    pub branch_view: bool,
    pub tour_is_pr: bool,
    pub github: Arc<dyn crate::GitHub>,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct SourceRule {
    pub is_remote: bool,
    pub pr_number: Option<u64>,
    pub branch_view: bool,
    pub tour_is_pr: bool,
}

impl PreviewSource<'_> {
    const fn rule(&self) -> SourceRule {
        SourceRule {
            is_remote: self.is_remote,
            pr_number: self.pr_number,
            branch_view: self.branch_view,
            tour_is_pr: self.tour_is_pr,
        }
    }
}

struct Picked {
    source: Source,
    status: FileStatus,
    blob: Option<String>,
    named: bool,
}

pub fn named_blob_id(
    keys: &PreviewKeyInputs<'_>,
    rule: SourceRule,
    path: &str,
    status: Option<FileStatus>,
) -> Option<String> {
    pick(keys, rule, path, status)
        .ok()
        .filter(|picked| picked.named)?
        .blob
}

pub fn text_blob_id(
    keys: &PreviewKeyInputs<'_>,
    rule: SourceRule,
    path: &str,
    status: Option<FileStatus>,
    text: &[u8],
) -> Option<String> {
    blob_id_of(text, &pick(keys, rule, path, status).ok()?.blob?)
}

pub fn diff_text_blob_id(raw: &str, path: &str, deleted: bool, text: &[u8]) -> Option<String> {
    let headers = er_core::diff::parse_diff_headers(raw);
    let header = headers.iter().find(|header| header.path == path)?;
    let section = raw.get(header.byte_offset..header.byte_offset + header.byte_length)?;
    let (old, new) = index_oids(section)?;
    blob_id_of(text, if deleted { old } else { new })
}

pub fn capture_file_preview(
    src: &PreviewSource<'_>,
    path: &str,
    status: Option<FileStatus>,
) -> Result<FilePreviewRequest> {
    if !supports_preview(path) {
        bail!("This file does not support document preview");
    }
    capture(src, path, status).map(|(request, _)| request)
}

pub fn capture_file_text(
    src: &PreviewSource<'_>,
    path: &str,
    status: Option<FileStatus>,
) -> Result<FilePreviewRequest> {
    capture(src, path, status).map(|(request, _)| request)
}

pub fn capture_image_preview(
    src: &PreviewSource<'_>,
    path: &str,
    status: Option<FileStatus>,
) -> Result<ImagePreviewRequest> {
    if image_mime(path).is_none() {
        bail!("This file is not an image");
    }
    let (request, status) = capture(src, path, status)?;
    if status == FileStatus::Deleted {
        return Ok(ImagePreviewRequest {
            before: Some(request),
            after: None,
        });
    }
    let keys = &src.keys;
    let before = if status == FileStatus::Added || src.is_remote {
        None
    } else if keys.mode == DiffMode::History {
        let commit = keys.history_commit.context("Commit is unavailable")?;
        let old_path = match &status {
            FileStatus::Renamed(old) => old.as_str(),
            _ => path,
        };
        Some(format!("{commit}^1:{old_path}"))
    } else {
        keys.section(path)
            .and_then(|section| index_oids(section).map(|(old, _)| old.to_string()))
            .filter(|oid| valid_oid(oid))
    }
    .map(|spec| FilePreviewRequest {
        source: Source::Blob(keys.repo_root.to_string(), spec),
        ..request.clone()
    });
    Ok(ImagePreviewRequest {
        before,
        after: Some(request),
    })
}

fn capture(
    src: &PreviewSource<'_>,
    path: &str,
    status: Option<FileStatus>,
) -> Result<(FilePreviewRequest, FileStatus)> {
    let picked = pick(&src.keys, src.rule(), path, status)?;
    let keys = &src.keys;
    let request = FilePreviewRequest {
        path: path.to_string(),
        preview_context_key: preview_context_key(keys),
        preview_key: file_preview_key(keys, path),
        source: picked.source,
        github: Arc::clone(&src.github),
    };
    Ok((request, picked.status))
}

fn pick(
    keys: &PreviewKeyInputs<'_>,
    rule: SourceRule,
    path: &str,
    status: Option<FileStatus>,
) -> Result<Picked> {
    validate_path(path)?;
    let status = status.context("File is no longer in this review")?;
    let root = || keys.repo_root.to_string();
    let checkout = || keys.checkout_root.unwrap_or(keys.repo_root).to_string();
    let deleted = status == FileStatus::Deleted;
    let section_blob = keys
        .section(path)
        .and_then(index_oids)
        .map(|(old, new)| if deleted { old } else { new })
        .filter(|oid| valid_oid(oid));
    let mut blob = section_blob.map(str::to_string);
    let source = if keys.mode == DiffMode::History {
        let commit = keys.history_commit.context("Commit is unavailable")?;
        if let Some(repo) = keys.remote_repo.filter(|_| rule.is_remote) {
            Source::Remote(repo.to_string(), commit.to_string(), deleted, None)
        } else {
            let revision = if deleted {
                format!("{commit}^1")
            } else {
                commit.to_string()
            };
            Source::Blob(root(), format!("{revision}:{path}"))
        }
    } else {
        let section = keys
            .section(path)
            .context("Document source is unavailable")?;
        if matches!(status, FileStatus::Added | FileStatus::Deleted)
            && (image_mime(path).is_none() || !is_binary(section))
        {
            Source::Diff(section.to_string(), deleted)
        } else if let (true, false, Some(oid)) = (deleted, rule.is_remote, section_blob) {
            Source::Blob(root(), oid.to_string())
        } else if let Some(repo) = keys.remote_repo.filter(|_| {
            rule.is_remote
                || keys.mode == DiffMode::PrDiff
                || (keys.mode == DiffMode::Tour && rule.tour_is_pr)
                || (rule.pr_number.is_some() && rule.branch_view && keys.checkout_root.is_none())
        }) {
            Source::Remote(
                repo.to_string(),
                keys.preview_head_oid
                    .map(str::to_string)
                    .context("PR commit is unavailable")?,
                deleted,
                section_blob.map(str::to_string),
            )
        } else if !deleted
            && (keys.mode == DiffMode::Unstaged
                || (keys.checkout_root.is_some()
                    && (keys.mode == DiffMode::Branch
                        || (keys.mode == DiffMode::Tour && !rule.tour_is_pr))))
        {
            Source::Checkout(checkout(), keys.mtimes.get(path).copied())
        } else {
            match section_blob {
                Some(oid) => Source::Blob(root(), oid.to_string()),
                None => match keys.blob_ids.get(path) {
                    Some(oid) => {
                        blob = Some(oid.clone()).filter(|oid| valid_oid(oid));
                        Source::Blob(root(), oid.clone())
                    }
                    None => Source::Checkout(checkout(), keys.mtimes.get(path).copied()),
                },
            }
        }
    };
    let named = !matches!(source, Source::Checkout(..)) || keys.mode == DiffMode::Unstaged;
    Ok(Picked {
        source,
        status,
        blob,
        named,
    })
}

pub(crate) fn validate_path(path: &str) -> Result<()> {
    if path.is_empty()
        || Path::new(path)
            .components()
            .any(|c| !matches!(c, Component::Normal(_)))
    {
        bail!("Document path must stay inside the reviewed checkout");
    }
    Ok(())
}

pub(crate) fn index_oids(section: &str) -> Option<(&str, &str)> {
    section
        .lines()
        .find_map(|line| line.strip_prefix("index "))
        .and_then(|line| line.split_whitespace().next())
        .and_then(|line| line.split_once(".."))
}

pub(crate) fn is_binary(section: &str) -> bool {
    section
        .lines()
        .any(|line| line.starts_with("Binary files ") || line == "GIT binary patch")
}

pub(crate) fn too_large(limit: usize) -> anyhow::Error {
    anyhow::anyhow!(
        "File exceeds the {} MiB preview limit",
        limit / (1024 * 1024)
    )
}

#[cfg(unix)]
pub(crate) fn open_checkout_file(root: &str, path: &str) -> Result<std::fs::File> {
    use std::os::fd::{AsRawFd, FromRawFd};
    use std::os::unix::ffi::OsStrExt;
    validate_path(path)?;
    let mut directory = std::fs::File::open(Path::new(root).canonicalize()?)?;
    let components: Vec<_> = Path::new(path).components().collect();
    for (i, component) in components.iter().enumerate() {
        let name = std::ffi::CString::new(component.as_os_str().as_bytes())?;
        let flags = libc::O_RDONLY
            | libc::O_CLOEXEC
            | libc::O_NOFOLLOW
            | libc::O_NONBLOCK
            | if i + 1 < components.len() {
                libc::O_DIRECTORY
            } else {
                0
            };
        // SAFETY: directory owns a live descriptor and name is a valid CString.
        let fd = unsafe { libc::openat(directory.as_raw_fd(), name.as_ptr(), flags) };
        if fd < 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        // SAFETY: fd is a new successful openat descriptor with no other owner.
        directory = unsafe { std::fs::File::from_raw_fd(fd) };
    }
    Ok(directory)
}

#[cfg(not(unix))]
pub(crate) fn open_checkout_file(root: &str, path: &str) -> Result<std::fs::File> {
    validate_path(path)?;
    let root = Path::new(root).canonicalize()?;
    let path = root.join(path).canonicalize()?;
    if !path.starts_with(root) {
        bail!("Document path escapes the reviewed checkout");
    }
    Ok(std::fs::File::open(path)?)
}

pub(crate) fn bounded_read(reader: impl Read, limit: usize) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    reader.take((limit + 1) as u64).read_to_end(&mut bytes)?;
    if bytes.len() > limit {
        return Err(too_large(limit));
    }
    Ok(bytes)
}

pub(crate) fn gh_read_error(error: crate::GhError, limit: usize) -> anyhow::Error {
    match error {
        crate::GhError::TooLarge { .. } => too_large(limit),
        error => anyhow::anyhow!("Document source could not be read: {error}"),
    }
}

pub(crate) fn reconstruct(section: &str, deleted: bool, limit: usize) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    let prefix = if deleted { b'-' } else { b'+' };
    let mut in_hunk = false;
    for line in section.split_inclusive('\n') {
        if line.starts_with("@@ ") {
            in_hunk = true;
            continue;
        }
        if !in_hunk {
            continue;
        }
        if line.starts_with("\\ No newline at end of file") {
            if bytes.last() == Some(&b'\n') {
                bytes.pop();
            }
        } else if line.as_bytes().first() == Some(&prefix) {
            bytes.extend_from_slice(&line.as_bytes()[1..]);
            if bytes.len() > limit {
                return Err(too_large(limit));
            }
        }
    }
    if is_binary(section) {
        bail!("Binary document cannot be previewed");
    }
    let expected = index_oids(section)
        .map(|(old, new)| if deleted { old } else { new })
        .filter(|oid| valid_oid(oid));
    if let Some(expected) = expected {
        verify_blob(&bytes, expected)?;
    } else if section.contains('\u{fffd}') {
        bail!("Document text encoding is unavailable");
    }
    Ok(bytes)
}

pub(crate) fn verify_blob(bytes: &[u8], expected: &str) -> Result<()> {
    use sha1::{Digest, Sha1};
    let header = format!("blob {}\0", bytes.len());
    let sha1_matches = if expected.len() <= 40 {
        let mut hasher = Sha1::new();
        hasher.update(&header);
        hasher.update(bytes);
        format!("{:x}", hasher.finalize()).starts_with(expected)
    } else {
        false
    };
    let sha256_matches = if expected.len() <= 64 {
        let mut hasher = sha2::Sha256::new();
        hasher.update(&header);
        hasher.update(bytes);
        format!("{:x}", hasher.finalize()).starts_with(expected)
    } else {
        false
    };
    if expected.is_empty()
        || !expected.bytes().all(|b| b.is_ascii_hexdigit())
        || !(sha1_matches || sha256_matches)
    {
        bail!("Document does not match the retained diff. Refresh the review");
    }
    Ok(())
}

impl FilePreviewRequest {
    #[must_use]
    pub fn local_only(self, repo_root: &str) -> Option<Self> {
        let source = match self.source {
            Source::Remote(_, _, _, Some(blob)) => Source::Blob(repo_root.to_string(), blob),
            Source::Remote(_, _, _, None) => return None,
            source => source,
        };
        Some(Self { source, ..self })
    }

    pub fn read(&self, git: &dyn er_git::Git) -> Result<String> {
        text(self.read_bytes(git, MAX_PREVIEW_BYTES)?)
    }

    pub fn read_local(&self, git: &dyn er_git::Git) -> Result<String> {
        let bytes = match &self.source {
            Source::Blob(root, oid) => git.read_local_blob(root, oid, MAX_PREVIEW_BYTES)?,
            Source::Remote(..) => bail!("Document text is only on GitHub"),
            _ => self.read_bytes(git, MAX_PREVIEW_BYTES)?,
        };
        text(bytes)
    }

    pub fn read_bytes(&self, git: &dyn er_git::Git, limit: usize) -> Result<Vec<u8>> {
        Ok(match &self.source {
            Source::Diff(section, deleted) => reconstruct(section, *deleted, limit)?,
            Source::Blob(root, oid) => git.read_blob(root, oid, limit)?,
            Source::Checkout(root, expected_mtime) => {
                let file = open_checkout_file(root, &self.path)?;
                let before = file.metadata()?;
                if !before.is_file() {
                    bail!("Document is not a regular file");
                }
                if before.len() > limit as u64 {
                    return Err(too_large(limit));
                }
                if expected_mtime.is_some_and(|m| before.modified().ok() != Some(m)) {
                    bail!("Document changed. Refresh the diff before previewing");
                }
                let bytes = bounded_read(&file, limit)?;
                let after = file.metadata()?;
                if before.modified().ok() != after.modified().ok() || before.len() != after.len() {
                    bail!("Document changed while reading");
                }
                bytes
            }
            Source::Remote(repo, commit, deleted, expected_blob) => {
                if !commit.bytes().all(|b| b.is_ascii_hexdigit()) || commit.len() != 40 {
                    bail!("PR commit is unavailable");
                }
                let parent;
                let commit = if *deleted {
                    let bytes = self
                        .github
                        .api_get_bounded(
                            &format!("repos/{repo}/git/commits/{commit}"),
                            MAX_PREVIEW_BYTES,
                        )
                        .map_err(|error| gh_read_error(error, MAX_PREVIEW_BYTES))?;
                    let metadata: serde_json::Value = serde_json::from_slice(&bytes)?;
                    parent = metadata["parents"][0]["sha"]
                        .as_str()
                        .context("Commit parent is unavailable")?
                        .to_string();
                    &parent
                } else {
                    commit
                };
                let path = self
                    .path
                    .bytes()
                    .map(|b| {
                        if b.is_ascii_alphanumeric() || matches!(b, b'/' | b'-' | b'_' | b'.') {
                            (b as char).to_string()
                        } else {
                            format!("%{b:02X}")
                        }
                    })
                    .collect::<String>();
                let bytes = self
                    .github
                    .api_get_bounded(&format!("repos/{repo}/contents/{path}?ref={commit}"), limit)
                    .map_err(|error| gh_read_error(error, limit))?;
                if let Some(expected) = expected_blob {
                    verify_blob(&bytes, expected)?;
                }
                bytes
            }
        })
    }
}

fn text(bytes: Vec<u8>) -> Result<String> {
    if bytes.contains(&0) {
        bail!("Binary document cannot be previewed");
    }
    String::from_utf8(bytes).context("Document is not UTF-8 text")
}

#[derive(Debug, Clone)]
pub struct ImagePreviewRequest {
    pub before: Option<FilePreviewRequest>,
    pub after: Option<FilePreviewRequest>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn remote_request(blob: Option<&str>) -> FilePreviewRequest {
        FilePreviewRequest {
            path: "docs/a.md".to_string(),
            preview_context_key: String::new(),
            preview_key: String::new(),
            source: Source::Remote(
                "o/r".to_string(),
                "c".repeat(40),
                false,
                blob.map(str::to_string),
            ),
            github: Arc::new(crate::fake::FakeGitHub::default()),
        }
    }

    #[test]
    fn a_local_only_request_reads_a_remote_file_from_its_local_blob_or_not_at_all() {
        let local = remote_request(Some("e69de29")).local_only("/repo");
        assert!(matches!(
            local.map(|request| request.source),
            Some(Source::Blob(root, oid)) if root == "/repo" && oid == "e69de29"
        ));
        assert!(remote_request(None).local_only("/repo").is_none());
    }

    #[test]
    fn a_local_read_reads_a_blob_without_a_lazy_fetch_and_never_reads_github() -> Result<()> {
        let git = er_git::FakeGit::default().with_read_blob(Ok(b"text\n".to_vec()));
        let local = remote_request(Some("e69de29")).local_only("/repo");
        let local = local.context("a local blob")?;
        assert_eq!(local.read_local(&git)?, "text\n");
        let calls = git.calls();
        assert!(
            calls
                .iter()
                .all(|call| call.starts_with("read_local_blob(")),
            "{calls:?}"
        );
        assert!(remote_request(Some("e69de29")).read_local(&git).is_err());
        Ok(())
    }

    #[test]
    fn a_document_path_must_stay_inside_the_checkout() {
        assert!(validate_path("docs/a.md").is_ok());
        for bad in ["", "../a.md", "/etc/passwd", "docs/../../a.md", "./a.md"] {
            assert!(validate_path(bad).is_err(), "{bad}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_checkout_read_refuses_a_symlink_in_any_component() {
        let dir = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        std::fs::write(outside.path().join("secret.md"), "secret").unwrap();
        std::fs::create_dir(dir.path().join("docs")).unwrap();
        std::fs::write(dir.path().join("docs/a.md"), "ok").unwrap();
        std::os::unix::fs::symlink(
            outside.path().join("secret.md"),
            dir.path().join("docs/link.md"),
        )
        .unwrap();
        std::os::unix::fs::symlink(outside.path(), dir.path().join("linked")).unwrap();
        let root = dir.path().to_str().unwrap();

        assert!(open_checkout_file(root, "docs/a.md").is_ok());
        assert!(open_checkout_file(root, "docs/link.md").is_err());
        assert!(open_checkout_file(root, "linked/secret.md").is_err());
    }

    #[test]
    fn a_diff_section_rebuilds_the_added_side_and_checks_it_against_the_index_line() {
        let section = "diff --git a/a.md b/a.md\nnew file mode 100644\nindex 0000000..e69de29\n--- /dev/null\n+++ b/a.md\n@@ -0,0 +1 @@\n+x\n";
        assert!(reconstruct(section, false, 1024).is_err());
        let no_index = "diff --git a/a.md b/a.md\n--- /dev/null\n+++ b/a.md\n@@ -0,0 +1 @@\n+x\n";
        assert_eq!(reconstruct(no_index, false, 1024).unwrap(), b"x\n");
        assert!(reconstruct(no_index, false, 1).is_err());
    }

    #[test]
    fn an_all_zero_index_id_is_not_a_blob() {
        assert!(!valid_oid("0000000"));
        assert!(!valid_oid(""));
        assert!(!valid_oid("xyz"));
        assert!(valid_oid("e69de29"));
        let section = "index 0000000..e69de29 100644\n";
        assert_eq!(index_oids(section), Some(("0000000", "e69de29")));
    }

    #[test]
    fn a_blob_must_hash_to_the_expected_prefix() {
        assert!(verify_blob(b"", "e69de29").is_ok());
        assert!(verify_blob(b"x", "e69de29").is_err());
        assert!(verify_blob(b"", "").is_err());
        assert!(verify_blob(b"", "zz").is_err());
    }

    #[test]
    fn a_raw_index_id_is_abbreviated_even_in_sha256_repos_so_both_algorithms_are_checked() {
        assert!(verify_blob(b"", "473a0f4").is_ok());
        assert!(verify_blob(b"x", "473a0f4").is_err());
    }

    const MOVED: &[u8] = b"# Title\nadded 1\nadded 2\nadded 3\nadded 4\nadded 5\nintro\nthe anchored sentence\noutro\n";
    const MOVED_BLOB: &str = "c5c51333dd61fa192211ca0cb991306cfa11bf13";
    const NAMED_RAW: &str = "diff --git a/docs/a.md b/docs/a.md\nindex 1111111..c5c5133 100644\n--- a/docs/a.md\n+++ b/docs/a.md\n@@ -1 +1 @@\n-a\n+b\n";

    fn blob_ids_in(mode: DiffMode, checkout: Option<&str>, rule: SourceRule) -> Option<String> {
        let headers = er_core::diff::parse_diff_headers(NAMED_RAW);
        let mtimes = std::collections::HashMap::new();
        let blobs = std::collections::HashMap::new();
        let keys = PreviewKeyInputs {
            repo_root: "/repo",
            remote_repo: Some("o/r"),
            mode,
            checkout_root: checkout,
            preview_head_oid: Some("deadbeef"),
            history_commit: None,
            raw: Some(NAMED_RAW),
            diff_hash: "h",
            headers: &headers,
            mtimes: &mtimes,
            blob_ids: &blobs,
        };
        named_blob_id(&keys, rule, "docs/a.md", Some(FileStatus::Modified))
    }

    #[test]
    fn a_blob_id_is_named_without_a_read_only_where_the_diff_names_the_text() {
        let local = SourceRule::default();
        let remote = SourceRule {
            is_remote: true,
            ..SourceRule::default()
        };
        assert_eq!(
            blob_ids_in(DiffMode::Unstaged, None, local).as_deref(),
            Some("c5c5133")
        );
        assert_eq!(
            blob_ids_in(DiffMode::Staged, None, local).as_deref(),
            Some("c5c5133")
        );
        assert_eq!(
            blob_ids_in(DiffMode::PrDiff, Some("/wt"), local).as_deref(),
            Some("c5c5133")
        );
        assert_eq!(
            blob_ids_in(DiffMode::Branch, None, remote).as_deref(),
            Some("c5c5133")
        );
        assert_eq!(
            blob_ids_in(DiffMode::Branch, Some("/wt"), local),
            None,
            "the branch view reads the checkout, which the diff does not name"
        );
    }

    #[test]
    fn a_read_text_gets_its_full_id_only_when_it_is_the_diffs_text() {
        assert_eq!(
            diff_text_blob_id(NAMED_RAW, "docs/a.md", false, MOVED).as_deref(),
            Some(MOVED_BLOB)
        );
        assert_eq!(
            diff_text_blob_id(NAMED_RAW, "docs/a.md", false, b"a dirty working file\n"),
            None
        );
        assert_eq!(
            diff_text_blob_id(NAMED_RAW, "docs/b.md", false, MOVED),
            None
        );
    }
}
