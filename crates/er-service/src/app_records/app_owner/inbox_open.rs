//! What an inbox item opens, resolved from the projects record and the PR
//! cache the way the sidebar picks its command, so a notification open and
//! a sidebar click take the same path. The front end runs the open.

use std::collections::HashMap;

use super::{lock, AppOwner};
use crate::app_records::inbox::InboxTarget;
use crate::app_records::projects::{self, normalize_remote_slug, ProjectsFile};
use crate::app_records::sidebar::PrInfo;

#[cfg(test)]
mod tests;

/// What an inbox item opens.
#[derive(Debug)]
pub enum InboxOpenTarget {
    LocalPr {
        project_id: String,
        pr_number: u64,
        /// The cached PR, when it carries the refs and head an open hint
        /// needs; without it the open takes the no-hint path.
        hint: Option<Box<PrInfo>>,
    },
    /// A remote-only project has no clone for `open_pr_review` to run in.
    RemotePr {
        owner: String,
        repo: String,
        number: u64,
    },
    Branch {
        project_id: String,
        branch: String,
    },
}

impl AppOwner {
    /// What `target` opens; none when no project holds it.
    pub fn inbox_open_target(&self, target: InboxTarget) -> Option<InboxOpenTarget> {
        let file = projects::load();
        let cache = lock(&self.pr_cache);
        inbox_open_target_in(&file, &cache, target)
    }
}

fn inbox_open_target_in(
    file: &ProjectsFile,
    cache: &HashMap<String, Vec<PrInfo>>,
    target: InboxTarget,
) -> Option<InboxOpenTarget> {
    // Always re-resolve: a stored id can name a project that no longer exists,
    // and an unchecked id makes the open a hard "Project not found" error.
    let project_id = projects::resolve_inbox_project_in_file(
        file,
        target.project_id.as_deref(),
        target.repo_root.as_deref(),
        target.remote.as_deref(),
    )?;
    let Some(pr_number) = target.pr_number else {
        return target
            .branch
            .map(|branch| InboxOpenTarget::Branch { project_id, branch });
    };
    let proj = file.projects.iter().find(|p| p.id == project_id)?;
    if proj.root_path.is_empty() {
        let remote = proj.remote.as_deref().or(target.remote.as_deref())?;
        let (owner, repo) = projects::remote_owner_repo(remote)?;
        return Some(InboxOpenTarget::RemotePr {
            owner,
            repo,
            number: pr_number,
        });
    }
    let hint = target
        .remote
        .as_deref()
        .or(proj.remote.as_deref())
        .and_then(|remote| inbox_pr_hint_from_cache(cache, pr_number, remote));
    Some(InboxOpenTarget::LocalPr {
        project_id,
        pr_number,
        hint,
    })
}

/// The cached PR an inbox PR open takes its hint from. None if the PR is not
/// cached or a required field is missing; the open then falls back to the
/// no-hint (async-miss) path.
///
/// The cache is keyed by each project's `remote` as written in projects.json
/// (`VilfredSikker/easy-review`), while inbox targets carry the lowercased
/// slug, so the key has to be matched after normalizing both sides.
fn inbox_pr_hint_from_cache(
    cache: &HashMap<String, Vec<PrInfo>>,
    pr_number: u64,
    remote: &str,
) -> Option<Box<PrInfo>> {
    let slug = normalize_remote_slug(remote);
    let pr = cache
        .iter()
        .filter(|(key, _)| normalize_remote_slug(key) == slug)
        .find_map(|(_, prs)| prs.iter().find(|p| p.number == pr_number))?;
    let complete = [&pr.base_ref, &pr.head_ref, &pr.head_oid]
        .iter()
        .all(|field| !field.trim().is_empty());
    complete.then(|| Box::new(pr.clone()))
}
