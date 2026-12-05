pub use er_store::layout::ErRoot;

pub fn unresolved_root(repo_root: &str, git: &dyn er_git::Git) -> ErRoot {
    let dir = crate::storage::storage_root().join("unresolved");
    if repo_root.is_empty() {
        return ErRoot::managed(dir.to_string_lossy().into_owned());
    }
    ErRoot::managed(
        dir.join(crate::storage::repo_storage_slug_from_root(git, repo_root))
            .to_string_lossy()
            .into_owned(),
    )
}
