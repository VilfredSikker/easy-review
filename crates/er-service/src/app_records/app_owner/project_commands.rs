//! The owner's project and branch commands, and the sidebar triage requests
//! built from the projects record and the PR cache. Each write goes through
//! the owner's own writers, which publish after.

use er_engine::git::Git;

use super::{lock, AppOwner};
use crate::app_records::auto_triage::{self, AutoTriageContext, AutoTriageRequest};
use crate::app_records::projects::{self, normalize_remote_slug, ProjectRecord};
use crate::app_records::sidebar::PrInfo;

#[cfg(test)]
mod tests;

/// The project `id` names, or the error a command answers with.
fn project(id: &str) -> Result<ProjectRecord, String> {
    projects::load()
        .projects
        .into_iter()
        .find(|p| p.id == id)
        .ok_or_else(|| format!("Project not found: {id}"))
}

/// The project a triage request names, or the error it answers with.
fn triage_project(id: &str) -> Result<(ProjectRecord, String), String> {
    let file = projects::load();
    let project = file
        .projects
        .into_iter()
        .find(|p| p.id == id)
        .ok_or_else(|| "Project not found".to_string())?;
    let remote = project
        .remote
        .clone()
        .ok_or_else(|| "Project has no GitHub remote".to_string())?;
    Ok((project, remote))
}

impl AppOwner {
    /// Tracks `name` under its project once git confirms the branch exists
    /// locally, then refreshes the project's metadata so its branch rows
    /// follow.
    pub fn track_branch(&self, git: &dyn Git, project_id: &str, name: &str) -> Result<(), String> {
        let proj = project(project_id)?;
        let exists = git
            .show_ref_verify(&proj.root_path, &format!("refs/heads/{name}"))
            .map_err(|e| format!("git show-ref failed: {e}"))?;
        if !exists {
            return Err(format!("Branch '{name}' does not exist locally"));
        }
        self.add_tracked_branch(project_id, name)
            .map_err(|e| e.to_string())?;
        self.refresh_project_meta(git, project_id);
        Ok(())
    }

    /// Hides `name` from its project's list, then refreshes the project's
    /// metadata so its branch rows follow; the checked-out branch stays.
    pub fn untrack_branch(
        &self,
        git: &dyn Git,
        project_id: &str,
        name: &str,
    ) -> Result<(), String> {
        let proj = project(project_id)?;
        let current = git.current_branch_show(&proj.root_path).unwrap_or_default();
        if !current.is_empty() && current == name {
            return Err(
                "Cannot remove the currently-checked-out branch from view; switch first."
                    .to_string(),
            );
        }
        self.remove_tracked_branch(project_id, name)
            .map_err(|e| e.to_string())?;
        self.refresh_project_meta(git, project_id);
        Ok(())
    }

    /// The project's local branches neither checked out nor tracked.
    pub fn available_branches(
        &self,
        git: &dyn Git,
        project_id: &str,
    ) -> Result<Vec<String>, String> {
        let proj = project(project_id)?;
        available_branches(git, &proj.root_path, &proj.tracked_branches)
    }

    /// Deletes the project, and the cached PRs of its remote when no other
    /// project shares it.
    pub fn delete_project_and_its_prs(&self, project_id: &str) -> Result<(), String> {
        let deleted_remote = projects::load()
            .projects
            .iter()
            .find(|p| p.id == project_id)
            .and_then(|p| p.remote.clone());
        self.delete_project(project_id).map_err(|e| e.to_string())?;
        if let Some(remote) = deleted_remote {
            let target = normalize_remote_slug(&remote);
            let remote_still_used = projects::load().projects.iter().any(|p| {
                p.remote
                    .as_ref()
                    .is_some_and(|r| normalize_remote_slug(r) == target)
            });
            if !remote_still_used {
                self.forget_remote_prs(&remote);
            }
        }
        Ok(())
    }

    /// The title a saved PR keeps: `title` when it has text, else the cached
    /// PR's, else `PR #<number>`.
    pub fn pr_title_for_project(
        &self,
        project_id: &str,
        pr_number: u64,
        title: Option<String>,
    ) -> Result<String, String> {
        if let Some(t) = title {
            let trimmed = t.trim().to_string();
            if !trimmed.is_empty() {
                return Ok(trimmed);
            }
        }
        let proj = project(project_id)?;
        let cached = proj
            .remote
            .as_deref()
            .and_then(|remote| self.cached_pr(remote, |pr| pr.number == pr_number));
        Ok(cached
            .map(|pr| pr.title)
            .filter(|title| !title.is_empty())
            .unwrap_or_else(|| format!("PR #{pr_number}")))
    }

    /// The project's cached PRs that no sidebar list shows: not dismissed,
    /// not tracked, and not the login's own, assigned or requested.
    pub fn available_prs(&self, project_id: &str) -> Result<Vec<PrInfo>, String> {
        let proj = project(project_id)?;
        let Some(remote) = proj.remote.as_ref() else {
            return Ok(Vec::new());
        };
        let cache_prs = lock(&self.pr_cache)
            .get(remote)
            .cloned()
            .unwrap_or_default();
        let me = lock(&self.gh_user).clone();
        let shown_to_me = |pr: &PrInfo| {
            me.as_ref().is_some_and(|login| {
                &pr.author == login
                    || pr.assignees.iter().any(|a| a == login)
                    || pr.reviewers.iter().any(|r| r == login)
            })
        };
        let avail = cache_prs
            .into_iter()
            .filter(|pr| !proj.dismissed_prs.contains(&pr.number))
            .filter(|pr| !proj.tracked_prs.contains(&pr.number))
            .filter(|pr| !shown_to_me(pr))
            .collect();
        Ok(avail)
    }

    /// The root of the project `id` names.
    pub fn project_root(&self, id: &str) -> Result<String, String> {
        project(id).map(|p| p.root_path)
    }

    /// Queues triage of one project's PR on `ctx`.
    pub fn pr_triage(
        &self,
        ctx: &AutoTriageContext,
        project_id: &str,
        pr_number: u64,
    ) -> Result<(), String> {
        let (project, remote) = triage_project(project_id)?;
        let pr = self
            .cached_pr(&remote, |p| p.number == pr_number)
            .ok_or_else(|| format!("PR #{pr_number} not in cache — try Sync first"))?;
        let req = AutoTriageRequest {
            project_id: project.id.clone(),
            remote,
            repo_root: project.root_path.clone(),
            pr_number: pr.number,
            head_oid: pr.head_oid.clone(),
            base_ref: pr.base_ref.clone(),
            review_ignore_globs: project.review_ignore_globs.clone(),
            auto_triage_max_diff_kb: project.auto_triage_max_diff_kb,
        };
        auto_triage::dispatch_auto_triage(ctx, vec![req]);
        Ok(())
    }

    /// Queues triage of one project's branch on `ctx`: its open PR when it
    /// has one, else the branch diff.
    pub fn branch_triage(
        &self,
        ctx: &AutoTriageContext,
        project_id: &str,
        branch: &str,
    ) -> Result<(), String> {
        let (project, remote) = triage_project(project_id)?;
        let open = |p: &PrInfo| p.state == "OPEN" && !p.is_draft && p.head_ref == branch;
        if let Some(pr) = self.cached_pr(&remote, open) {
            return self.pr_triage(ctx, project_id, pr.number);
        }
        auto_triage::dispatch_branch_triage(
            ctx,
            &project.id,
            &remote,
            &project.root_path,
            branch,
            &project.review_ignore_globs,
        );
        Ok(())
    }

    /// The first cached PR of `remote` that `matches`.
    fn cached_pr(&self, remote: &str, matches: impl Fn(&PrInfo) -> bool) -> Option<PrInfo> {
        let cache = lock(&self.pr_cache);
        let prs = cache.get(remote)?;
        prs.iter().find(|pr| matches(pr)).cloned()
    }
}

/// Branch names not checked out and not already tracked.
fn available_branches(
    git: &dyn Git,
    root_path: &str,
    tracked: &[String],
) -> Result<Vec<String>, String> {
    // `GitError` already words a failed call, context included; adding the
    // context again here would print it twice.
    let text = git
        .for_each_ref(root_path, "%(refname:short)", None, "refs/heads/")
        .map_err(|e| e.to_string())?;
    let current = git.current_branch_show(root_path).unwrap_or_default();
    let names = text
        .lines()
        .map(|l| l.trim().to_string())
        .filter(|n| !n.is_empty())
        .filter(|n| n != &current && !tracked.iter().any(|t| t == n))
        .collect();
    Ok(names)
}
