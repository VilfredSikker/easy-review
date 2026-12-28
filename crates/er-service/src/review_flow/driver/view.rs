use anyhow::{bail, Result};

use super::ReviewFlowInputs;
use crate::review_flow::arena::ArenaScope;
use er_core::change_facts::OwnedRepoRules;
use er_core::review_md::ReviewMdSource;
use er_core::tab_identity::{DiffMode, TabIdentity};
use er_core::task_target::BackgroundTaskTarget;
use er_github::ports::Ports;

pub trait ReviewedTab {
    fn identity(&self) -> TabIdentity<'_>;
    fn er_dir(&self) -> String;
    fn raw_diff(&self, scope: &str) -> Result<String>;
    fn owned_rules(&self) -> OwnedRepoRules;
    fn review_md_source(&self) -> ReviewMdSource;
}

pub fn cached_diff_matches_scope(id: &TabIdentity<'_>, scope: &str) -> bool {
    if id.remote_repo.is_some() {
        return true;
    }
    if id.local_branch_view.is_some() && id.checkout_root.is_none() {
        return true;
    }
    match scope {
        "unstaged" => id.mode == DiffMode::Unstaged,
        "staged" => id.mode == DiffMode::Staged,
        _ => matches!(
            id.mode,
            DiffMode::Branch | DiffMode::PrDiff | DiffMode::Tour
        ),
    }
}

fn checkout_root<'a>(id: &TabIdentity<'a>) -> Option<&'a str> {
    if id.is_remote() {
        return None;
    }
    if id.local_branch_view.is_some() {
        return id.checkout_root;
    }
    Some(id.repo_root)
}

pub(crate) fn branch_execution_root(
    id: &TabIdentity<'_>,
) -> (String, Option<er_agent::prompts::ReviewedRef>) {
    match checkout_root(id) {
        Some(root) => (root.to_owned(), None),
        None => (
            id.repo_root.to_owned(),
            Some(er_agent::prompts::ReviewedRef::new(
                id.pr_head_ref.unwrap_or(id.branch_ref()),
                id.pr_number,
            )),
        ),
    }
}

pub fn filtered_review_diff(raw: &str, ignore_globs: &[String]) -> String {
    er_core::diff::filter_raw_diff_exclude_globs(raw, ignore_globs)
}

// ADR 0166
pub fn review_flow_inputs(
    tab: &dyn ReviewedTab,
    scope: &str,
    ignore_globs: &[String],
) -> Result<ReviewFlowInputs> {
    let id = tab.identity();
    let arena_scope = match (scope, id.mode) {
        ("branch", DiffMode::Branch | DiffMode::PrDiff | DiffMode::Tour) => ArenaScope::Branch,
        ("unstaged", DiffMode::Unstaged) => ArenaScope::Unstaged,
        ("staged", DiffMode::Staged) => ArenaScope::Staged,
        _ => bail!("Review requires the active branch, staged, or unstaged diff"),
    };
    if id.repo_root.trim().is_empty() || id.is_remote() {
        bail!("Review requires a local repository view");
    }
    let branch_ref = id.branch_ref().to_owned();
    let (execution_root, reviewed_ref_note) = branch_execution_root(&id);
    if reviewed_ref_note.is_some() && arena_scope != ArenaScope::Branch {
        bail!("Review of staged or unstaged changes requires a checkout of the viewed branch")
    }
    let raw = tab.raw_diff(scope)?;
    let filtered = filtered_review_diff(&raw, ignore_globs);
    if filtered.trim().is_empty() {
        bail!("Nothing to review after ignored files are removed");
    }
    let target = BackgroundTaskTarget {
        repo_root: id.repo_root.to_owned(),
        er_dir: tab.er_dir(),
        branch_label: branch_ref.clone(),
        base_branch: id.base_branch.to_owned(),
        scope: scope.to_owned(),
        pr_number: id.pr_number,
        remote_repo: id.remote_repo.map(str::to_owned),
        managed_local: id.remote_repo.is_none(),
    };
    Ok(ReviewFlowInputs {
        target,
        arena_scope,
        repo_root: execution_root,
        reviewed_ref_note,
        branch_ref,
        base_branch: id.base_branch.to_owned(),
        raw_diff: filtered,
        view_diff_hash: er_core::hash::compute_diff_hash(&raw),
        owned_rules: tab.owned_rules(),
        review_md_source: tab.review_md_source(),
        proposals: super::ProposalHandling::Commit,
    })
}

pub fn shows_target(id: &TabIdentity<'_>, er_dir: &str, target: &BackgroundTaskTarget) -> bool {
    let scope_matches = match target.scope.as_str() {
        "branch" => matches!(
            id.mode,
            DiffMode::Branch | DiffMode::PrDiff | DiffMode::Tour
        ),
        "staged" => id.mode == DiffMode::Staged,
        "unstaged" => id.mode == DiffMode::Unstaged,
        _ => false,
    };
    id.repo_root == target.repo_root
        && er_dir == target.er_dir
        && id.branch_ref() == target.branch_label
        && id.base_branch == target.base_branch
        && id.pr_number == target.pr_number
        && id.remote_repo == target.remote_repo.as_deref()
        && id.is_remote() == (target.remote_repo.is_some() && id.local_branch_view.is_none())
        && scope_matches
}

pub fn review_md_source(ports: &Ports, id: &TabIdentity<'_>) -> ReviewMdSource {
    if id.base_branch.is_empty() {
        return ReviewMdSource::None;
    }
    if !id.is_remote() {
        return ReviewMdSource::Git {
            repo_root: id.repo_root.to_owned(),
            base_ref: id.base_branch.to_owned(),
        };
    }
    match id.remote_repo {
        Some(slug) => match ports
            .github
            .local_checkout_for_repo(&*ports.git, id.repo_root, slug)
        {
            Some(path) => ReviewMdSource::Git {
                repo_root: path,
                base_ref: format!("origin/{}", id.base_branch),
            },
            None => ReviewMdSource::Gh {
                repo_slug: slug.to_owned(),
                base_ref: id.base_branch.to_owned(),
            },
        },
        None => ReviewMdSource::None,
    }
}
