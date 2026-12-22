use er_git::Git;

pub fn memory_section(git: &dyn Git, repo_root: &str, remote_repo: Option<&str>) -> Option<String> {
    let (owner, repo) = owner_repo(git, repo_root, remote_repo)?;
    let store = er_store::ArtifactStore::new(er_store::root::storage_root());
    let memory = er_store::kinds::memory::load_memory(&owner, &repo, &store)?;
    er_core::memory::render_memory_section(&memory.entries)
}

pub(crate) fn owner_repo(
    git: &dyn Git,
    repo_root: &str,
    remote_repo: Option<&str>,
) -> Option<(String, String)> {
    if let Some(slug) = remote_repo
        .map(str::trim)
        .filter(|remote| !remote.is_empty())
        .and_then(er_github::RepoSlug::parse)
    {
        return Some((slug.owner, slug.repo));
    }
    if repo_root.is_empty() {
        return None;
    }
    er_github::parse_origin_remote(git, repo_root)
}

#[cfg(test)]
mod tests {
    use super::*;
    use er_core::memory::{MemoryEntry, MemoryOrigin, MemorySource};

    fn entry(id: &str, text: &str, enabled: bool) -> MemoryEntry {
        MemoryEntry {
            id: id.to_string(),
            text: text.to_string(),
            source: MemorySource::User,
            origin: MemoryOrigin::User,
            evidence: Vec::new(),
            enabled,
            created_at: "2026-12-01T00:00:00Z".to_string(),
            updated_at: "2026-12-01T00:00:00Z".to_string(),
            edited: false,
            extra: serde_json::Map::new(),
        }
    }

    fn remember(entries: Vec<MemoryEntry>) {
        let store = er_store::ArtifactStore::new(er_store::root::storage_root());
        er_store::kinds::memory::update_memory("acme", "widgets", &store, |held| {
            *held = entries;
        })
        .unwrap();
    }

    #[test]
    fn a_repo_with_no_memory_file_has_no_memory_section() {
        let root = tempfile::TempDir::new().unwrap();
        er_store::root::with_test_storage_root(root.path(), || {
            assert_eq!(
                memory_section(&er_git::CliGit, "", Some("acme/widgets")),
                None
            );
        });
    }

    #[test]
    fn the_memory_section_carries_only_the_repos_enabled_entries() {
        let root = tempfile::TempDir::new().unwrap();
        er_store::root::with_test_storage_root(root.path(), || {
            remember(vec![
                entry("on", "kept convention", true),
                entry("off", "switched off", false),
            ]);
            let section = memory_section(&er_git::CliGit, "", Some("acme/widgets")).unwrap();
            assert!(section.contains("kept convention"));
            assert!(!section.contains("switched off"));
            assert_eq!(
                memory_section(&er_git::CliGit, "", Some("other/widgets")),
                None
            );
        });
    }

    #[test]
    fn a_local_repo_finds_its_memory_through_the_origin_remote() {
        let root = tempfile::TempDir::new().unwrap();
        let repo = tempfile::TempDir::new().unwrap();
        for args in [
            &["init", "-q", "-b", "main"][..],
            &["remote", "add", "origin", "git@github.com:Acme/Widgets.git"][..],
        ] {
            let out = std::process::Command::new("git")
                .args(args)
                .current_dir(repo.path())
                .output()
                .unwrap();
            assert!(out.status.success(), "git {args:?}: {out:?}");
        }
        let repo_root = repo.path().to_str().unwrap();
        er_store::root::with_test_storage_root(root.path(), || {
            remember(vec![entry("on", "kept convention", true)]);
            let section = memory_section(&er_git::CliGit, repo_root, None).unwrap();
            assert!(section.contains("kept convention"));
        });
    }

    #[test]
    fn only_disabled_entries_give_no_memory_section() {
        let root = tempfile::TempDir::new().unwrap();
        er_store::root::with_test_storage_root(root.path(), || {
            remember(vec![entry("off", "switched off", false)]);
            assert_eq!(
                memory_section(&er_git::CliGit, "", Some("acme/widgets")),
                None
            );
        });
    }
}
