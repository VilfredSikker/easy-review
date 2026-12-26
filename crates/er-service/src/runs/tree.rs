use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, LazyLock, Mutex, PoisonError};

pub(crate) fn checked_out(content: &crate::content::TabContent) -> Option<&str> {
    let resolved = &content.tab;
    if resolved.pr_number.is_some() || resolved.local_branch_view.is_some() {
        resolved.checkout_root.as_deref()
    } else {
        Some(resolved.repo_root.as_str())
    }
}

pub const FIX_FINDINGS_COMMAND: &str = "fix-findings";

pub(crate) const TREE_EDITORS: [&str; 1] = [FIX_FINDINGS_COMMAND];

pub(crate) fn tree_conflicts(name: &str) -> &'static [&'static str] {
    if TREE_EDITORS.contains(&name) {
        &TREE_EDITORS
    } else {
        &[]
    }
}

pub(crate) fn tree_busy_message() -> String {
    "An agent is already fixing findings in this checkout. Wait for it to finish.".into()
}

pub(crate) fn tree_busy(rows: &[er_protocol::TaskJob], repo_root: &str) -> Option<String> {
    let checkout = checkout_key(repo_root);
    rows.iter()
        .any(|row| {
            TREE_EDITORS.contains(&row.kind.as_str())
                && row.status == "running"
                && checkout_key(&row.repo_root) == checkout
        })
        .then(tree_busy_message)
}

pub(crate) fn checkout_key(repo_root: &str) -> PathBuf {
    er_git::canonical_dir(repo_root).unwrap_or_else(|_| PathBuf::from(repo_root))
}

static CHECKOUT_LOCKS: LazyLock<Mutex<HashMap<PathBuf, Arc<Mutex<()>>>>> =
    LazyLock::new(Mutex::default);

pub(crate) fn holding_checkout<T>(repo_root: &str, f: impl FnOnce() -> T) -> T {
    let lock = {
        let mut locks = CHECKOUT_LOCKS
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        Arc::clone(locks.entry(checkout_key(repo_root)).or_default())
    };
    let _held = lock.lock().unwrap_or_else(PoisonError::into_inner);
    f()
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
