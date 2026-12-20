pub(crate) fn checked_out(content: &crate::content::TabContent) -> Option<&str> {
    let resolved = &content.tab;
    if resolved.pr_number.is_some() || resolved.local_branch_view.is_some() {
        resolved.checkout_root.as_deref()
    } else {
        Some(resolved.repo_root.as_str())
    }
}

pub(crate) const TREE_EDITORS: [&str; 1] = [super::fix::FIX_FINDINGS_COMMAND];

pub(crate) fn tree_conflicts(name: &str) -> &'static [&'static str] {
    if TREE_EDITORS.contains(&name) {
        &TREE_EDITORS
    } else {
        &[]
    }
}

pub(crate) fn tree_busy_message(_kind: &str) -> String {
    "An agent is already fixing findings in this tab. Wait for it to finish.".into()
}

pub(crate) fn tree_busy(rows: &[er_protocol::TaskJob], er_dir: &str) -> Option<String> {
    TREE_EDITORS
        .into_iter()
        .find(|kind| {
            rows.iter()
                .any(|row| row.kind == *kind && row.er_dir == er_dir && row.status == "running")
        })
        .map(tree_busy_message)
}

pub(crate) fn tree_edit_blocked(
    action: &str,
    is_remote: bool,
    checked_out: Option<&str>,
    repo_root: &str,
) -> Result<(), String> {
    if is_remote {
        return Err(format!(
            "{action} edits the working tree, so it is off on a remote PR tab. Check the PR out locally to use it."
        ));
    }
    match checked_out {
        Some(root) if root == repo_root => Ok(()),
        Some(root) => Err(format!(
            "This branch is checked out at {root}. Open that worktree to hand work to an agent."
        )),
        None => Err(
            "This branch is not checked out, so there is no working tree for an agent to edit."
                .to_string(),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_edit_needs_the_viewed_branch_checked_out_here() {
        let blocked = |remote, checked_out, root| {
            tree_edit_blocked("Fix open findings", remote, checked_out, root)
        };
        assert_eq!(blocked(false, Some("/repo"), "/repo"), Ok(()));
        assert!(blocked(true, Some("/repo"), "/repo")
            .unwrap_err()
            .contains("remote PR"));
        assert!(blocked(false, None, "/repo")
            .unwrap_err()
            .contains("not checked out"));
        assert!(blocked(false, Some("/repo-wt"), "/repo")
            .unwrap_err()
            .contains("/repo-wt"));
    }
}
