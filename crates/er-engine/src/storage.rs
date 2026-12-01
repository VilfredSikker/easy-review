use std::path::{Path, PathBuf};

use crate::ErRoot;

pub fn storage_root() -> PathBuf {
    if let Ok(override_path) = std::env::var("ER_STORAGE_ROOT") {
        if !override_path.is_empty() {
            return PathBuf::from(override_path);
        }
    }
    dirs::data_dir()
        .unwrap_or_else(|| {
            dirs::home_dir()
                .unwrap_or_else(|| PathBuf::from("."))
                .join(".local")
                .join("share")
        })
        .join("easy-review")
}

pub fn slugify(s: &str) -> String {
    s.chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '.' {
                c
            } else {
                '-'
            }
        })
        .collect::<String>()
        .trim_matches('-')
        .to_string()
}

pub fn rules_key(repo_root: &str, remote_repo: Option<&str>) -> String {
    match remote_repo.map(str::trim).filter(|r| !r.is_empty()) {
        Some(remote) => {
            let name = remote.rsplit('/').next().unwrap_or(remote);
            slugify(name.trim_end_matches(".git"))
        }
        None => slug_repo(repo_root),
    }
}

pub fn slug_repo(repo_root: &str) -> String {
    if let Ok(out) = std::process::Command::new("git")
        .args(["remote", "get-url", "origin"])
        .current_dir(repo_root)
        .output()
    {
        if out.status.success() {
            let url = String::from_utf8_lossy(&out.stdout).trim().to_string();
            let url = url.trim_end_matches(".git").to_string();
            let name = url
                .rsplit('/')
                .next()
                .or_else(|| url.rsplit(':').next())
                .unwrap_or(&url)
                .to_string();
            if !name.is_empty() {
                return slugify(&name);
            }
        }
    }
    std::path::Path::new(repo_root)
        .file_name()
        .and_then(|s| s.to_str())
        .map(slugify)
        .unwrap_or_else(|| "repo".to_string())
}

pub fn slug_branch(branch: &str) -> String {
    slugify(&branch.replace('/', "-"))
}

pub fn pr_placeholder_branch(pr_number: u64) -> String {
    format!("pr/{pr_number}")
}

pub fn is_pr_placeholder_branch(name: &str) -> bool {
    name.strip_prefix("pr/")
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

pub fn branch_dir(repo_slug: &str, branch_slug: &str) -> PathBuf {
    storage_root()
        .join("repos")
        .join(repo_slug)
        .join("branches")
        .join(branch_slug)
}

pub fn resolve_managed_root_from_slugs(repo_slug: &str, branch_slug: &str) -> ErRoot {
    let branch_path = branch_dir(repo_slug, branch_slug);
    if std::fs::create_dir_all(&branch_path).is_err() {
        return ErRoot::RepoLocal(String::new());
    }
    let path_str = branch_path.to_string_lossy().into_owned();
    ErRoot::Managed {
        agent_dir: path_str.clone(),
        session_dir: path_str,
    }
}

pub fn view_bucket_dir(repo_slug: &str, branch_slug: &str, bucket: &str) -> PathBuf {
    storage_root()
        .join("repos")
        .join(repo_slug)
        .join("branches")
        .join(branch_slug)
        .join("view-buckets")
        .join(bucket)
}

pub fn local_branch_bucket_dir(repo_root: &str, branch: &str) -> PathBuf {
    if use_repo_local_storage() {
        return Path::new(repo_root).join(".er");
    }

    view_bucket_dir(&slug_repo(repo_root), &slug_branch(branch), "branch")
}

pub fn pr_bucket_dir(owner_repo_slug: &str, pr_number: u64) -> PathBuf {
    storage_root()
        .join("repos")
        .join(owner_repo_slug)
        .join("prs")
        .join(format!("pr-{pr_number}"))
}

pub fn resolve_managed_root_for_view_bucket(
    repo_slug: &str,
    branch_slug: &str,
    bucket: &str,
) -> ErRoot {
    let dir = view_bucket_dir(repo_slug, branch_slug, bucket);
    if std::fs::create_dir_all(&dir).is_err() {
        return ErRoot::RepoLocal(String::new());
    }
    let path_str = dir.to_string_lossy().into_owned();
    ErRoot::Managed {
        agent_dir: path_str.clone(),
        session_dir: path_str,
    }
}

pub fn resolve_managed_root_for_pr_bucket(owner_repo_slug: &str, pr_number: u64) -> ErRoot {
    let dir = pr_bucket_dir(owner_repo_slug, pr_number);
    if std::fs::create_dir_all(&dir).is_err() {
        return ErRoot::RepoLocal(String::new());
    }
    let path_str = dir.to_string_lossy().into_owned();
    ErRoot::Managed {
        agent_dir: path_str.clone(),
        session_dir: path_str,
    }
}

pub fn use_repo_local_storage() -> bool {
    std::env::var("ER_REPO_LOCAL").as_deref() == Ok("1")
}

#[cfg(test)]
pub static STORAGE_TEST_ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn pr_placeholder_branch_round_trips_and_rejects_real_branches() {
        assert_eq!(pr_placeholder_branch(1560), "pr/1560");
        assert!(is_pr_placeholder_branch("pr/1560"));
        assert!(!is_pr_placeholder_branch("pr/"));
        assert!(!is_pr_placeholder_branch("pr/1560-fix"));
        assert!(!is_pr_placeholder_branch("fix/superviewer-manager"));
        assert!(!is_pr_placeholder_branch("unknown"));
        assert!(!is_pr_placeholder_branch(""));
    }

    #[test]
    fn slug_branch_replaces_slashes() {
        assert_eq!(slug_branch("feature/foo"), "feature-foo");
    }

    #[test]
    fn resolve_managed_root_creates_branch_dir() {
        let _guard = STORAGE_TEST_ENV_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let tmp = TempDir::new().unwrap();
        std::env::set_var("ER_STORAGE_ROOT", tmp.path());
        let root = resolve_managed_root_from_slugs("test-repo", "feature-branch");
        std::env::remove_var("ER_STORAGE_ROOT");
        let crate::ErRoot::Managed {
            agent_dir,
            session_dir,
        } = root
        else {
            panic!("expected Managed root");
        };
        assert_eq!(agent_dir, session_dir);
        assert!(agent_dir.contains("test-repo"));
        assert!(agent_dir.contains("feature-branch"));
    }

    #[test]
    fn view_bucket_dir_contains_expected_components() {
        let dir = view_bucket_dir("my-repo", "feature-branch", "unstaged");
        let s = dir.to_string_lossy();
        assert!(s.contains("my-repo"), "missing repo slug: {s}");
        assert!(s.contains("feature-branch"), "missing branch slug: {s}");
        assert!(
            s.contains("view-buckets/unstaged"),
            "missing bucket path: {s}"
        );
    }

    #[test]
    fn local_branch_bucket_dir_uses_branch_view_bucket() {
        let dir = local_branch_bucket_dir("/tmp/example-repo", "feature/foo");
        let s = dir.to_string_lossy();
        assert!(s.contains("repos/example-repo/branches/feature-foo/view-buckets/branch"));
    }

    #[test]
    fn pr_bucket_dir_contains_expected_components() {
        let dir = pr_bucket_dir("myorg-myrepo", 42);
        let s = dir.to_string_lossy();
        assert!(s.contains("myorg-myrepo"), "missing owner-repo slug: {s}");
        assert!(s.contains("prs/pr-42"), "missing pr path: {s}");
    }

    #[test]
    fn resolve_managed_root_for_view_bucket_creates_dir() {
        let _guard = STORAGE_TEST_ENV_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let tmp = TempDir::new().unwrap();
        std::env::set_var("ER_STORAGE_ROOT", tmp.path());
        let root = resolve_managed_root_for_view_bucket("test-repo", "main", "branch");
        std::env::remove_var("ER_STORAGE_ROOT");
        let crate::ErRoot::Managed {
            agent_dir,
            session_dir,
        } = root
        else {
            panic!("expected Managed root");
        };
        assert_eq!(agent_dir, session_dir);
        assert!(
            agent_dir.contains("view-buckets/branch"),
            "unexpected path: {agent_dir}"
        );
        assert!(
            agent_dir.contains("test-repo"),
            "missing repo slug: {agent_dir}"
        );
    }

    #[test]
    fn resolve_managed_root_for_pr_bucket_creates_dir() {
        let _guard = STORAGE_TEST_ENV_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let tmp = TempDir::new().unwrap();
        std::env::set_var("ER_STORAGE_ROOT", tmp.path());
        let root = resolve_managed_root_for_pr_bucket("myorg-myrepo", 7);
        std::env::remove_var("ER_STORAGE_ROOT");
        let crate::ErRoot::Managed {
            agent_dir,
            session_dir,
        } = root
        else {
            panic!("expected Managed root");
        };
        assert_eq!(agent_dir, session_dir);
        assert!(
            agent_dir.contains("prs/pr-7"),
            "unexpected path: {agent_dir}"
        );
        assert!(
            agent_dir.contains("myorg-myrepo"),
            "missing slug: {agent_dir}"
        );
    }
}
