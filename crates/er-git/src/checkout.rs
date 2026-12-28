use crate::Git;

pub fn resolve_head_checkout(git: &dyn Git, repo_root: &str, branch: &str) -> Option<String> {
    if branch.is_empty() {
        return None;
    }
    let head = git.current_branch(repo_root).ok();
    if head.as_deref() == Some(branch) {
        return Some(repo_root.to_string());
    }
    let worktrees = git.list_worktrees(repo_root).ok()?;
    let wt = worktrees.into_iter().find(|w| w.branch == branch)?;
    Some(wt.path)
}

pub fn watched_branch(
    is_remote: bool,
    branch_view: Option<&str>,
    current_branch: &str,
) -> Option<String> {
    if is_remote {
        return None;
    }
    let branch = branch_view.unwrap_or(current_branch);
    (!branch.is_empty()).then(|| branch.to_string())
}
