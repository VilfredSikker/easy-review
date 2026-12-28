use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};

pub use er_core::projects_pins::{ProjectRecord, ProjectsFile, SavedPrEntry};

pub mod pins;

const MAX_PR_HISTORY: usize = 50;

pub fn normalize_remote_slug(remote: &str) -> String {
    er_github::RepoSlug::parse(remote)
        .map(|slug| slug.key())
        .unwrap_or_else(|| remote_slug_as_written(remote).to_ascii_lowercase())
}

pub fn remote_slug_as_written(remote: &str) -> String {
    er_github::RepoSlug::parse(remote)
        .map(|slug| slug.to_string())
        .unwrap_or_else(|| remote.trim().to_string())
}

pub fn remote_owner_repo(remote: &str) -> Option<(String, String)> {
    er_github::RepoSlug::parse(remote).map(|slug| (slug.owner, slug.repo))
}

fn valid_remote_slug(remote: &str) -> Option<String> {
    er_github::RepoSlug::parse(remote).map(|slug| slug.key())
}

fn remote_project_id(remote: &str) -> String {
    format!("remote-{}", sanitize_id(remote))
}

fn ensure_remote_project_in_file(file: &mut ProjectsFile, remote: &str) -> anyhow::Result<String> {
    let remote = valid_remote_slug(remote)
        .ok_or_else(|| anyhow::anyhow!("Invalid GitHub remote slug: {remote}"))?;
    if let Some(existing) = file.projects.iter().find(|p| {
        p.remote
            .as_deref()
            .and_then(valid_remote_slug)
            .is_some_and(|existing| existing == remote)
    }) {
        return Ok(existing.id.clone());
    }

    let base_id = remote_project_id(&remote);
    let mut unique_id = base_id.clone();
    let mut n = 2;
    while file.projects.iter().any(|p| p.id == unique_id) {
        unique_id = format!("{}-{}", base_id, n);
        n += 1;
    }

    let record = ProjectRecord {
        id: unique_id.clone(),
        name: remote.clone(),
        root_path: String::new(),
        remote: Some(remote),
        dismissed_prs: Vec::new(),
        tracked_prs: Vec::new(),
        tracked_branches: Vec::new(),
        dismissed_branches: Vec::new(),
        recent_prs: Vec::new(),
        saved_prs: Vec::new(),
        auto_triage_max_diff_kb: 0,
        review_ignore_globs: Vec::new(),
        extra: Default::default(),
    };
    file.projects.push(record);
    Ok(unique_id)
}

pub(crate) fn ensure_remote_project(remote: &str) -> anyhow::Result<String> {
    let mut project_id = None;
    update_file(|file| {
        let before = file.projects.len();
        project_id = Some(ensure_remote_project_in_file(file, remote)?);
        Ok(file.projects.len() != before)
    })?;
    project_id.ok_or_else(|| anyhow::anyhow!("project id missing after register"))
}

fn delete_project_in_file(file: &mut ProjectsFile, project_id: &str) -> anyhow::Result<()> {
    let before = file.projects.len();
    file.projects.retain(|p| p.id != project_id);
    if file.projects.len() == before {
        return Err(anyhow::anyhow!("Project not found: {project_id}"));
    }
    if file.active_id.as_deref() == Some(project_id) {
        file.active_id = file.projects.first().map(|p| p.id.clone());
    }
    Ok(())
}

pub(crate) fn delete_project(project_id: &str) -> anyhow::Result<()> {
    update_file(|file| {
        delete_project_in_file(file, project_id)?;
        Ok(true)
    })
}

pub(crate) fn reorder_projects(ordered_ids: &[String]) -> anyhow::Result<()> {
    update_file(|file| Ok(reorder_projects_in_file(file, ordered_ids)))
}

fn reorder_projects_in_file(file: &mut ProjectsFile, ordered_ids: &[String]) -> bool {
    if ordered_ids.is_empty() {
        return false;
    }
    let original: Vec<String> = file.projects.iter().map(|p| p.id.clone()).collect();
    let mut by_id: HashMap<String, ProjectRecord> = HashMap::new();
    for project in file.projects.drain(..) {
        by_id.insert(project.id.clone(), project);
    }
    let mut new_list = Vec::with_capacity(by_id.len());
    for id in ordered_ids {
        if let Some(project) = by_id.remove(id) {
            new_list.push(project);
        }
    }
    for id in &original {
        if let Some(project) = by_id.remove(id) {
            new_list.push(project);
        }
    }
    let changed = new_list
        .iter()
        .map(|p| p.id.as_str())
        .ne(original.iter().map(String::as_str));
    file.projects = new_list;
    changed
}

pub(crate) fn save_pr(project_id: &str, pr_number: u64, title: &str) -> anyhow::Result<()> {
    save_pr_entry(project_id, pr_number, title).map(|_| ())
}

fn save_pr_entry(project_id: &str, pr_number: u64, title: &str) -> anyhow::Result<SavedPrEntry> {
    let entry = saved_entry(pr_number, title);
    update_file(|file| {
        save_in(file, project_id, &entry)?;
        Ok(true)
    })?;
    Ok(entry)
}

fn saved_entry(number: u64, title: &str) -> SavedPrEntry {
    SavedPrEntry {
        number,
        saved_at_ms: er_core::clock::now_epoch_ms(),
        title: title.to_string(),
    }
}

fn save_in(file: &mut ProjectsFile, project_id: &str, entry: &SavedPrEntry) -> anyhow::Result<()> {
    let proj = file
        .projects
        .iter_mut()
        .find(|p| p.id == project_id)
        .ok_or_else(|| anyhow::anyhow!("Project not found: {project_id}"))?;
    proj.saved_prs.retain(|e| e.number != entry.number);
    proj.saved_prs.insert(0, entry.clone());
    proj.saved_prs.truncate(MAX_PR_HISTORY);
    Ok(())
}

pub(crate) fn unsave_pr(project_id: &str, pr_number: u64) -> anyhow::Result<()> {
    unsave_pr_entry(project_id, pr_number).map(|_| ())
}

fn unsave_pr_entry(project_id: &str, pr_number: u64) -> anyhow::Result<bool> {
    let mut removed = false;
    update_file(|file| {
        let proj = file
            .projects
            .iter_mut()
            .find(|p| p.id == project_id)
            .ok_or_else(|| anyhow::anyhow!("Project not found: {project_id}"))?;
        let before = proj.saved_prs.len();
        proj.saved_prs.retain(|e| e.number != pr_number);
        removed = proj.saved_prs.len() != before;
        Ok(removed)
    })?;
    Ok(removed)
}

pub fn find_project(
    project_id: Option<&str>,
    owner: &str,
    repo: &str,
) -> anyhow::Result<Option<(String, String)>> {
    project_in(&load(), project_id, owner, repo)
}

fn project_in(
    file: &ProjectsFile,
    project_id: Option<&str>,
    owner: &str,
    repo: &str,
) -> anyhow::Result<Option<(String, String)>> {
    if let Some(id) = project_id {
        let project = file
            .projects
            .iter()
            .find(|p| p.id == id)
            .ok_or_else(|| anyhow::anyhow!("Project not found: {id}"))?;
        return Ok(Some((project.id.clone(), project.name.clone())));
    }
    let remote = valid_remote_slug(&format!("{owner}/{repo}"))
        .ok_or_else(|| anyhow::anyhow!("invalid GitHub remote slug: {owner}/{repo}"))?;
    let Some(project) = file.projects.iter().find(|p| {
        p.remote.as_deref().and_then(valid_remote_slug).as_deref() == Some(remote.as_str())
    }) else {
        return Ok(None);
    };
    if project.id.is_empty() {
        anyhow::bail!("project for {remote} has empty id");
    }
    let name = if project.name.is_empty() {
        remote
    } else {
        project.name.clone()
    };
    Ok(Some((project.id.clone(), name)))
}

pub fn pin_pr_for_mcp(
    project_id: Option<&str>,
    owner: &str,
    repo: &str,
    number: u64,
    title: &str,
) -> anyhow::Result<(String, String, SavedPrEntry)> {
    let entry = saved_entry(number, title);
    let mut pinned = None;
    update_file(|file| {
        let (id, name) = match project_in(file, project_id, owner, repo)? {
            Some(found) => found,
            None => {
                let remote = format!("{owner}/{repo}");
                let id = ensure_remote_project_in_file(file, &remote)?;
                (id, valid_remote_slug(&remote).unwrap_or(remote))
            }
        };
        save_in(file, &id, &entry)?;
        pinned = Some((id, name));
        Ok(true)
    })?;
    let (id, name) = pinned.ok_or_else(|| anyhow::anyhow!("the pin wrote nothing"))?;
    Ok((id, name, entry))
}

pub fn unpin_pr_for_mcp(project_id: &str, number: u64) -> anyhow::Result<bool> {
    unsave_pr_entry(project_id, number)
}

pub fn saved_prs(project_id: &str) -> anyhow::Result<Vec<SavedPrEntry>> {
    load()
        .projects
        .into_iter()
        .find(|p| p.id == project_id)
        .map(|p| p.saved_prs)
        .ok_or_else(|| anyhow::anyhow!("Project not found: {project_id}"))
}

use std::sync::Mutex;

type LoadCache = Option<(
    Option<std::path::PathBuf>,
    er_store::layout::FileFingerprint,
    ProjectsFile,
)>;

static PROJECTS_LOAD_CACHE: Mutex<LoadCache> = Mutex::new(None);
static PROJECTS_CONTENT_GEN: AtomicU64 = AtomicU64::new(0);
static PROJECTS_IO: Mutex<()> = Mutex::new(());

pub fn invalidate_load_cache() {
    if let Ok(mut guard) = PROJECTS_LOAD_CACHE.lock() {
        *guard = None;
    }
}

pub fn load() -> ProjectsFile {
    let path = er_store::kinds::projects_pins::projects_artifact_path();
    let fingerprint = er_store::kinds::projects_pins::fingerprint();
    if let (Some(fingerprint), Ok(guard)) = (fingerprint, PROJECTS_LOAD_CACHE.lock()) {
        if let Some((cached_path, cached_fingerprint, cached_file)) = guard.as_ref() {
            if *cached_fingerprint == fingerprint && *cached_path == path {
                return cached_file.clone();
            }
        }
    }
    let parsed = er_store::kinds::projects_pins::load();
    if let (Some(fingerprint), Ok(mut guard)) = (fingerprint, PROJECTS_LOAD_CACHE.lock()) {
        *guard = Some((path, fingerprint, parsed.clone()));
    }
    parsed
}

fn update_file(op: impl FnOnce(&mut ProjectsFile) -> anyhow::Result<bool>) -> anyhow::Result<()> {
    let _guard = PROJECTS_IO.lock().unwrap_or_else(|e| e.into_inner());
    er_store::kinds::projects_pins::update(op)?;
    invalidate_load_cache();
    PROJECTS_CONTENT_GEN.fetch_add(1, Ordering::Relaxed);
    Ok(())
}

fn sanitize_id(name: &str) -> String {
    let s: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    let trimmed = s.trim_matches('-').to_string();
    if trimmed.is_empty() {
        "project".to_string()
    } else {
        trimmed
    }
}

fn current_branch(git: &dyn er_git::Git, root_path: &str) -> Option<String> {
    let s = git.current_branch_show(root_path).ok()?;
    if s.is_empty() {
        None
    } else {
        Some(s)
    }
}

fn query_remote(github: &dyn er_github::GitHub, root_path: &str) -> Option<String> {
    let s = github.repo_name_with_owner(root_path).ok()?;
    let s = s.trim().to_string();
    if s.is_empty() {
        None
    } else {
        Some(s)
    }
}

pub fn slug_from_remote_url(url: &str) -> Option<String> {
    er_github::RepoSlug::parse_github_com(url).map(|slug| slug.to_string())
}

fn local_remote_url(git: &dyn er_git::Git, root_path: &str) -> Option<String> {
    let stdout = git
        .config_get_regexp(root_path, r"^remote\..*\.url$")
        .ok()?;

    let mut urls: Vec<(String, String)> = Vec::new();
    for line in stdout.lines() {
        let Some((key, value)) = line.split_once(' ') else {
            continue;
        };
        let Some(name) = key
            .strip_prefix("remote.")
            .and_then(|k| k.strip_suffix(".url"))
        else {
            continue;
        };
        let value = value.trim();
        if !value.is_empty() {
            urls.push((name.to_string(), value.to_string()));
        }
    }

    for preferred in ["origin", "upstream"] {
        if let Some((_, url)) = urls.iter().find(|(n, _)| n == preferred) {
            return Some(url.clone());
        }
    }
    urls.into_iter().next().map(|(_, url)| url)
}

pub fn resolve_repo_remote(
    github: &dyn er_github::GitHub,
    git: &dyn er_git::Git,
    root_path: &str,
) -> Option<String> {
    if let Some(slug) = local_remote_url(git, root_path).and_then(|u| slug_from_remote_url(&u)) {
        return Some(slug);
    }
    query_remote(github, root_path).filter(|s| !s.is_empty())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TabProjectRef {
    pub repo_root: String,
    pub remote: Option<String>,
}

impl TabProjectRef {
    pub fn from_descriptor(tab: &er_core::tabs_record::TabDescriptor) -> Self {
        let remote = match (&tab.pr_owner, &tab.pr_repo) {
            (Some(owner), Some(repo)) => Some(format!("{owner}/{repo}")),
            _ => None,
        };
        Self {
            repo_root: tab.repo_root.clone(),
            remote,
        }
    }
}

#[cfg(test)]
fn register_local_root_in_file(file: &mut ProjectsFile, root_path: &str) -> bool {
    if root_path.is_empty() {
        return false;
    }
    if file.projects.iter().any(|p| p.root_path == root_path) {
        return false;
    }
    let folder = std::path::Path::new(root_path)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("project")
        .to_string();
    let id = sanitize_id(&folder);
    let mut unique_id = id.clone();
    let mut n = 2;
    while file.projects.iter().any(|p| p.id == unique_id) {
        unique_id = format!("{}-{}", id, n);
        n += 1;
    }
    file.projects.push(ProjectRecord {
        id: unique_id.clone(),
        name: folder,
        root_path: root_path.to_string(),
        remote: None,
        dismissed_prs: Vec::new(),
        tracked_prs: Vec::new(),
        tracked_branches: Vec::new(),
        dismissed_branches: Vec::new(),
        recent_prs: Vec::new(),
        saved_prs: Vec::new(),
        auto_triage_max_diff_kb: 0,
        review_ignore_globs: Vec::new(),
        extra: Default::default(),
    });
    if file.active_id.is_none() {
        file.active_id = Some(unique_id);
    }
    true
}

#[cfg(test)]
fn sync_project_refs_in_file(file: &mut ProjectsFile, refs: &[TabProjectRef]) -> bool {
    use std::collections::HashSet;
    let mut changed = false;
    let mut seen_roots = HashSet::new();
    let mut seen_remotes = HashSet::new();
    for r in refs {
        if !r.repo_root.is_empty()
            && seen_roots.insert(r.repo_root.clone())
            && register_local_root_in_file(file, &r.repo_root)
        {
            changed = true;
        }
        if let Some(ref remote) = r.remote {
            if seen_remotes.insert(remote.clone())
                && ensure_remote_project_in_file(file, remote).is_ok()
            {
                changed = true;
            }
        }
    }
    changed
}

pub(crate) fn sync_projects_from_refs(
    github: &dyn er_github::GitHub,
    git: &dyn er_git::Git,
    refs: &[TabProjectRef],
) {
    use std::collections::HashSet;
    let mut seen_roots = HashSet::new();
    for r in refs {
        if !r.repo_root.is_empty() && seen_roots.insert(r.repo_root.clone()) {
            let _ = auto_register(github, git, &r.repo_root);
        }
    }
    let mut seen_remotes = HashSet::new();
    for r in refs {
        if let Some(ref remote) = r.remote {
            if seen_remotes.insert(remote.clone()) {
                let _ = ensure_remote_project(remote);
            }
        }
    }
}

fn needs_remote_query(file: &ProjectsFile, root_path: &str) -> bool {
    match file.projects.iter().find(|p| p.root_path == root_path) {
        Some(existing) => existing.remote.is_none(),
        None => true,
    }
}

fn project_root_for(git: &dyn er_git::Git, path: &str) -> Option<String> {
    let root = git.repo_root_at(path).ok()?;
    Some(root).filter(|r| !r.is_empty())
}

// ADR 0196
pub(crate) fn auto_register(
    github: &dyn er_github::GitHub,
    git: &dyn er_git::Git,
    root_path: &str,
) -> Option<ProjectRecord> {
    let root_path = project_root_for(git, root_path)?;
    let root_path = root_path.as_str();
    let file = load();

    if !needs_remote_query(&file, root_path) {
        if let Some(existing) = file.projects.iter().find(|p| p.root_path == root_path) {
            return Some(existing.clone());
        }
    }

    let folder = std::path::Path::new(root_path)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("project")
        .to_string();
    let id = sanitize_id(&folder);
    let remote = query_remote(github, root_path);
    let tracked_branches = current_branch(git, root_path)
        .map(|b| vec![b])
        .unwrap_or_default();

    let mut record = None;
    let _ = update_file(|file| {
        if let Some(existing) = file.projects.iter_mut().find(|p| p.root_path == root_path) {
            let changed = if existing.remote.is_none() && remote.is_some() {
                existing.remote = remote.clone();
                true
            } else {
                false
            };
            record = Some(existing.clone());
            return Ok(changed);
        }

        let mut unique_id = id.clone();
        let mut n = 2;
        while file.projects.iter().any(|p| p.id == unique_id) {
            unique_id = format!("{}-{}", id, n);
            n += 1;
        }
        let created = ProjectRecord {
            id: unique_id,
            name: folder.clone(),
            root_path: root_path.to_string(),
            remote: remote.clone(),
            tracked_branches: tracked_branches.clone(),
            ..Default::default()
        };
        file.projects.push(created.clone());
        if file.active_id.is_none() {
            file.active_id = Some(created.id.clone());
        }
        record = Some(created);
        Ok(true)
    });
    record
}

pub(crate) fn dismiss_pr(project_id: &str, pr_number: u64) {
    let _ = update_file(|file| {
        let Some(p) = file.projects.iter_mut().find(|p| p.id == project_id) else {
            return Ok(false);
        };
        if p.dismissed_prs.contains(&pr_number) {
            return Ok(false);
        }
        p.dismissed_prs.push(pr_number);
        Ok(true)
    });
}

pub(crate) fn undismiss_pr(project_id: &str, pr_number: u64) -> anyhow::Result<()> {
    update_file(|file| {
        let proj = file
            .projects
            .iter_mut()
            .find(|p| p.id == project_id)
            .ok_or_else(|| anyhow::anyhow!("Project not found: {project_id}"))?;
        let before = proj.dismissed_prs.len();
        proj.dismissed_prs.retain(|n| n != &pr_number);
        Ok(proj.dismissed_prs.len() != before)
    })
}

pub(crate) fn track_pr(project_id: &str, pr_number: u64) -> anyhow::Result<()> {
    update_file(|file| {
        let proj = file
            .projects
            .iter_mut()
            .find(|p| p.id == project_id)
            .ok_or_else(|| anyhow::anyhow!("Project not found: {project_id}"))?;
        let mut changed = if !proj.tracked_prs.contains(&pr_number) {
            proj.tracked_prs.push(pr_number);
            true
        } else {
            false
        };
        let before = proj.dismissed_prs.len();
        proj.dismissed_prs.retain(|n| n != &pr_number);
        if proj.dismissed_prs.len() != before {
            changed = true;
        }
        Ok(changed)
    })
}

pub(crate) fn untrack_pr(project_id: &str, pr_number: u64) -> anyhow::Result<()> {
    update_file(|file| {
        let proj = file
            .projects
            .iter_mut()
            .find(|p| p.id == project_id)
            .ok_or_else(|| anyhow::anyhow!("Project not found: {project_id}"))?;
        let before = proj.tracked_prs.len();
        proj.tracked_prs.retain(|n| n != &pr_number);
        Ok(proj.tracked_prs.len() != before)
    })
}

fn add_tracked_branch_on_project(proj: &mut ProjectRecord, name: &str) -> bool {
    let mut changed = if !proj.tracked_branches.iter().any(|n| n == name) {
        proj.tracked_branches.push(name.to_string());
        true
    } else {
        false
    };
    let before = proj.dismissed_branches.len();
    proj.dismissed_branches.retain(|n| n != name);
    if proj.dismissed_branches.len() != before {
        changed = true;
    }
    changed
}

pub(crate) fn add_tracked_branch(project_id: &str, name: &str) -> anyhow::Result<()> {
    update_file(|file| {
        let proj = file
            .projects
            .iter_mut()
            .find(|p| p.id == project_id)
            .ok_or_else(|| anyhow::anyhow!("Project not found: {project_id}"))?;
        Ok(add_tracked_branch_on_project(proj, name))
    })
}

fn remove_tracked_branch_on_project(proj: &mut ProjectRecord, name: &str) -> bool {
    let mut changed = false;
    let before_tracked = proj.tracked_branches.len();
    proj.tracked_branches.retain(|n| n != name);
    if proj.tracked_branches.len() != before_tracked {
        changed = true;
    }
    if !proj.dismissed_branches.iter().any(|n| n == name) {
        proj.dismissed_branches.push(name.to_string());
        changed = true;
    }
    changed
}

pub(crate) fn remove_tracked_branch(project_id: &str, name: &str) -> anyhow::Result<()> {
    update_file(|file| {
        let proj = file
            .projects
            .iter_mut()
            .find(|p| p.id == project_id)
            .ok_or_else(|| anyhow::anyhow!("Project not found: {project_id}"))?;
        Ok(remove_tracked_branch_on_project(proj, name))
    })
}

pub(crate) fn set_active(id: &str) {
    let _ = update_file(|file| {
        if file.projects.iter().any(|p| p.id == id) {
            file.active_id = Some(id.to_string());
            Ok(true)
        } else {
            Ok(false)
        }
    });
}

#[derive(Debug, Clone, Default, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectReviewSettingsPatch {
    pub auto_triage_max_diff_kb: Option<u32>,
    pub review_ignore_glob_add: Option<String>,
    pub review_ignore_glob_remove: Option<usize>,
}

pub(crate) fn patch_project_review_settings(
    project_id: &str,
    patch: ProjectReviewSettingsPatch,
) -> anyhow::Result<()> {
    update_file(|file| {
        let proj = file
            .projects
            .iter_mut()
            .find(|p| p.id == project_id)
            .ok_or_else(|| anyhow::anyhow!("Project not found: {project_id}"))?;
        let mut changed = false;

        if let Some(max_kb) = patch.auto_triage_max_diff_kb {
            if proj.auto_triage_max_diff_kb != max_kb {
                proj.auto_triage_max_diff_kb = max_kb;
                changed = true;
            }
        }
        if let Some(glob) = patch.review_ignore_glob_add {
            let glob = glob.trim().to_string();
            if !glob.is_empty() && !proj.review_ignore_globs.iter().any(|g| g == &glob) {
                proj.review_ignore_globs.push(glob);
                changed = true;
            }
        }
        if let Some(index) = patch.review_ignore_glob_remove {
            if index < proj.review_ignore_globs.len() {
                proj.review_ignore_globs.remove(index);
                changed = true;
            }
        }
        Ok(changed)
    })
}

pub fn resolve_project_id_for_inbox(
    stored_id: Option<&str>,
    repo_root: Option<&str>,
    remote: Option<&str>,
) -> Option<String> {
    resolve_inbox_project_in_file(&load(), stored_id, repo_root, remote)
}

// ADR 0196
pub fn resolve_inbox_project_in_file(
    file: &ProjectsFile,
    stored_id: Option<&str>,
    repo_root: Option<&str>,
    remote: Option<&str>,
) -> Option<String> {
    if let Some(id) = stored_id.filter(|id| !id.is_empty()) {
        if file.projects.iter().any(|p| p.id == id) {
            return Some(id.to_string());
        }
    }
    if let Some(root) = repo_root.filter(|r| !r.is_empty()) {
        if let Some(p) = file.projects.iter().find(|p| p.root_path == root) {
            return Some(p.id.clone());
        }
    }
    if let Some(slug) = remote.and_then(valid_remote_slug) {
        if let Some(p) = file.projects.iter().find(|p| {
            p.remote
                .as_deref()
                .and_then(valid_remote_slug)
                .is_some_and(|r| r == slug)
        }) {
            return Some(p.id.clone());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn local_project(id: &str, remote: Option<&str>) -> ProjectRecord {
        ProjectRecord {
            id: id.to_string(),
            name: id.to_string(),
            root_path: format!("/tmp/{id}"),
            remote: remote.map(|r| r.to_string()),
            dismissed_prs: Vec::new(),
            tracked_prs: Vec::new(),
            tracked_branches: Vec::new(),
            dismissed_branches: Vec::new(),
            recent_prs: Vec::new(),
            saved_prs: Vec::new(),
            auto_triage_max_diff_kb: 0,
            review_ignore_globs: Vec::new(),
            extra: Default::default(),
        }
    }

    #[test]
    fn projects_written_by_mcp_pin_are_read_by_desktop_load() {
        let tmp = tempfile::tempdir().unwrap();
        er_store::root::with_test_storage_root(tmp.path(), || {
            let mut record = local_project("local", Some("owner/repo"));
            record.tracked_prs = vec![99];
            let key = er_store::layout::app_key::<ProjectsFile>().unwrap();
            er_store::layout::store()
                .write_durable(
                    &key,
                    &ProjectsFile {
                        projects: vec![record],
                        active_id: Some("local".into()),
                    },
                )
                .unwrap();

            let pinned = pins::pin_pr("local", 5, "Pinned").unwrap();
            assert_eq!(pinned.number, 5);

            let file = load();
            let project = file
                .projects
                .iter()
                .find(|p| p.id == "local")
                .expect("the project survives the pin");
            assert_eq!(project.tracked_prs, vec![99]);
            assert_eq!(project.saved_prs.len(), 1);
            assert_eq!(project.saved_prs[0].number, 5);
            assert_eq!(project.saved_prs[0].title, "Pinned");
        });
    }

    #[test]
    fn records_with_one_mtime_under_two_roots_load_apart() {
        let stamp = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
        let roots = [tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap()];
        for (root, id) in roots.iter().zip(["one", "two"]) {
            er_store::root::with_test_storage_root(root.path(), || {
                let key = er_store::layout::app_key::<ProjectsFile>().unwrap();
                er_store::layout::store()
                    .write_durable(
                        &key,
                        &ProjectsFile {
                            projects: vec![local_project(id, None)],
                            active_id: None,
                        },
                    )
                    .unwrap();
                let path = er_store::kinds::projects_pins::projects_artifact_path().unwrap();
                let file = std::fs::File::options().write(true).open(path).unwrap();
                file.set_modified(stamp).unwrap();
            });
        }
        invalidate_load_cache();
        for (root, id) in roots.iter().zip(["one", "two"]) {
            let loaded = er_store::root::with_test_storage_root(root.path(), load);
            let ids: Vec<String> = loaded.projects.into_iter().map(|p| p.id).collect();
            assert_eq!(ids, [id]);
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_second_write_with_the_same_mtime_is_not_served_from_the_cache() {
        let stamp = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
        let root = tempfile::tempdir().unwrap();
        er_store::root::with_test_storage_root(root.path(), || {
            let key = er_store::layout::app_key::<ProjectsFile>().unwrap();
            let path = er_store::kinds::projects_pins::projects_artifact_path().unwrap();
            let write = |ids: &[&str]| {
                er_store::layout::store()
                    .write_durable(
                        &key,
                        &ProjectsFile {
                            projects: ids.iter().map(|id| local_project(id, None)).collect(),
                            active_id: None,
                        },
                    )
                    .unwrap();
                let file = std::fs::File::options().write(true).open(&path).unwrap();
                file.set_modified(stamp).unwrap();
            };
            let ids = || -> Vec<String> { load().projects.into_iter().map(|p| p.id).collect() };

            invalidate_load_cache();
            write(&["one"]);
            assert_eq!(ids(), ["one"]);
            write(&["two"]);
            assert_eq!(ids(), ["two"]);
        });
    }

    #[test]
    fn needs_remote_query_skips_when_remote_known() {
        let file = ProjectsFile {
            projects: vec![local_project("local", Some("owner/repo"))],
            active_id: None,
        };
        assert!(
            !needs_remote_query(&file, "/tmp/local"),
            "registered project with a known remote must not re-query gh"
        );
    }

    #[test]
    fn needs_remote_query_runs_for_new_or_unresolved() {
        let mut file = ProjectsFile {
            projects: vec![local_project("local", None)],
            active_id: None,
        };
        assert!(
            needs_remote_query(&file, "/tmp/unknown"),
            "unregistered root must query gh"
        );
        assert!(
            needs_remote_query(&file, "/tmp/local"),
            "registered root with no remote must query gh to backfill"
        );
        file.projects[0].remote = Some("owner/repo".to_string());
        assert!(!needs_remote_query(&file, "/tmp/local"));
    }

    #[test]
    fn ensure_remote_project_creates_one_record_per_normalized_remote() {
        let mut file = ProjectsFile::default();
        let first = ensure_remote_project_in_file(&mut file, "Owner/Repo").unwrap();
        let second =
            ensure_remote_project_in_file(&mut file, "https://github.com/owner/repo.git").unwrap();

        assert_eq!(first, second);
        assert_eq!(file.projects.len(), 1);
        assert_eq!(file.projects[0].root_path, "");
        assert_eq!(file.projects[0].remote.as_deref(), Some("owner/repo"));
        assert_eq!(file.projects[0].name, "owner/repo");
    }

    #[test]
    fn remote_owner_repo_keeps_spelling_and_strips_url() {
        assert_eq!(
            remote_owner_repo("https://github.com/ReshapeBiotech/ai-models.git"),
            Some(("ReshapeBiotech".to_string(), "ai-models".to_string()))
        );
        assert_eq!(remote_owner_repo("owner"), None);
        assert_eq!(remote_owner_repo("a/b/c"), None);
    }

    #[test]
    fn ensure_remote_project_reuses_existing_local_project() {
        let mut file = ProjectsFile {
            projects: vec![local_project("local", Some("Owner/Repo"))],
            active_id: None,
        };

        let project_id = ensure_remote_project_in_file(&mut file, "owner/repo").unwrap();

        assert_eq!(project_id, "local");
        assert_eq!(file.projects.len(), 1);
        assert_eq!(file.projects[0].root_path, "/tmp/local");
    }

    #[test]
    fn remove_tracked_branch_dismisses_even_when_not_tracked() {
        let mut project = local_project("bun", Some("oven-sh/bun"));
        project.tracked_branches.clear();

        assert!(remove_tracked_branch_on_project(&mut project, "feature-a"));

        assert!(project.tracked_branches.is_empty());
        assert_eq!(project.dismissed_branches, vec!["feature-a"]);
    }

    #[test]
    fn add_tracked_branch_clears_prior_dismiss() {
        let mut project = local_project("bun", Some("oven-sh/bun"));
        project.dismissed_branches.push("feature-a".to_string());

        assert!(add_tracked_branch_on_project(&mut project, "feature-a"));

        assert_eq!(project.dismissed_branches, Vec::<String>::new());
        assert_eq!(project.tracked_branches, vec!["feature-a".to_string()]);
    }

    #[test]
    fn delete_project_removes_record_and_updates_active_id() {
        let mut file = ProjectsFile {
            projects: vec![
                local_project("first", Some("owner/first")),
                local_project("second", Some("owner/second")),
            ],
            active_id: Some("first".to_string()),
        };

        delete_project_in_file(&mut file, "first").unwrap();

        assert_eq!(file.projects.len(), 1);
        assert_eq!(file.projects[0].id, "second");
        assert_eq!(file.active_id.as_deref(), Some("second"));
    }

    #[test]
    fn sync_project_refs_registers_multiple_roots() {
        let mut file = ProjectsFile::default();
        let refs = vec![
            TabProjectRef {
                repo_root: "/tmp/easy-review".to_string(),
                remote: None,
            },
            TabProjectRef {
                repo_root: "/tmp/discovery".to_string(),
                remote: None,
            },
            TabProjectRef {
                repo_root: "/tmp/inkbooking".to_string(),
                remote: None,
            },
        ];

        assert!(sync_project_refs_in_file(&mut file, &refs));
        assert_eq!(file.projects.len(), 3);
        let roots: Vec<&str> = file.projects.iter().map(|p| p.root_path.as_str()).collect();
        assert!(roots.contains(&"/tmp/easy-review"));
        assert!(roots.contains(&"/tmp/discovery"));
        assert!(roots.contains(&"/tmp/inkbooking"));

        assert!(!sync_project_refs_in_file(&mut file, &refs));
        assert_eq!(file.projects.len(), 3);
    }

    fn ids(file: &ProjectsFile) -> Vec<&str> {
        file.projects.iter().map(|p| p.id.as_str()).collect()
    }

    fn three() -> ProjectsFile {
        ProjectsFile {
            projects: vec![
                local_project("alpha", None),
                local_project("beta", None),
                local_project("gamma", None),
            ],
            active_id: None,
        }
    }

    #[test]
    fn reorder_projects_moves_first_to_last() {
        let mut file = three();
        assert!(reorder_projects_in_file(
            &mut file,
            &["beta".into(), "gamma".into(), "alpha".into()]
        ));
        assert_eq!(ids(&file), vec!["beta", "gamma", "alpha"]);
    }

    #[test]
    fn reorder_projects_moves_last_to_first() {
        let mut file = three();
        assert!(reorder_projects_in_file(
            &mut file,
            &["gamma".into(), "alpha".into(), "beta".into()]
        ));
        assert_eq!(ids(&file), vec!["gamma", "alpha", "beta"]);
    }

    #[test]
    fn reorder_projects_ignores_unknown_ids_and_appends_omitted() {
        let mut file = three();
        assert!(reorder_projects_in_file(
            &mut file,
            &["beta".into(), "alpha".into(), "ghost".into()]
        ));
        assert_eq!(ids(&file), vec!["beta", "alpha", "gamma"]);
    }

    #[test]
    fn reorder_projects_noop_when_empty_or_unchanged() {
        let mut file = three();
        assert!(!reorder_projects_in_file(&mut file, &[]));
        assert!(!reorder_projects_in_file(
            &mut file,
            &["alpha".into(), "beta".into(), "gamma".into()]
        ));
        assert_eq!(ids(&file), vec!["alpha", "beta", "gamma"]);
    }

    #[test]
    fn inbox_resolve_prefers_a_stored_id_that_still_exists() {
        let file = ProjectsFile {
            projects: vec![
                local_project("easy-review", Some("owner/repo")),
                local_project("other", Some("owner/repo")),
            ],
            active_id: None,
        };
        assert_eq!(
            resolve_inbox_project_in_file(
                &file,
                Some("other"),
                Some("/tmp/easy-review"),
                Some("owner/repo")
            ),
            Some("other".to_string())
        );
    }

    #[test]
    fn inbox_resolve_falls_back_when_the_stored_project_is_gone() {
        let file = ProjectsFile {
            projects: vec![local_project(
                "easy-review",
                Some("VilfredSikker/easy-review"),
            )],
            active_id: None,
        };
        assert_eq!(
            resolve_inbox_project_in_file(
                &file,
                Some("er-desktop"),
                Some("/Users/me/Projects/easy-review/crates/er-desktop"),
                Some("vilfredsikker/easy-review"),
            ),
            Some("easy-review".to_string())
        );
    }

    #[test]
    fn inbox_resolve_gives_up_when_nothing_matches() {
        let file = ProjectsFile {
            projects: vec![local_project("easy-review", Some("owner/repo"))],
            active_id: None,
        };
        assert_eq!(
            resolve_inbox_project_in_file(
                &file,
                Some("er-desktop"),
                Some("/nowhere"),
                Some("someone/else")
            ),
            None
        );
        assert_eq!(resolve_inbox_project_in_file(&file, None, None, None), None);
    }

    #[test]
    fn project_root_for_normalizes_a_subdirectory_to_the_repository_root() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let repo = tmp.path().join("repo");
        std::fs::create_dir_all(repo.join("crates/er-desktop")).expect("mkdir");
        let status = std::process::Command::new("git")
            .args(["init", "--quiet"])
            .current_dir(&repo)
            .status()
            .expect("git init");
        assert!(status.success(), "git init failed");

        let git = &*er_github::ports::Ports::cli().git;
        let top = project_root_for(git, repo.to_str().unwrap()).expect("repo root resolves");
        let from_subdir = project_root_for(git, repo.join("crates/er-desktop").to_str().unwrap());
        assert_eq!(
            from_subdir,
            Some(top),
            "a subdirectory must register as its repository, not as its own project"
        );
    }

    #[test]
    fn project_root_for_rejects_a_path_outside_any_repository() {
        assert_eq!(
            project_root_for(
                &*er_github::ports::Ports::cli().git,
                "/nonexistent-path-for-er-project-test"
            ),
            None
        );
    }

    #[test]
    fn slug_from_remote_url_covers_every_form_git_writes() {
        for (url, expected) in [
            (
                "git@github.com:VilfredSikker/easy-review.git",
                "VilfredSikker/easy-review",
            ),
            (
                "git@github.com:VilfredSikker/easy-review",
                "VilfredSikker/easy-review",
            ),
            (
                "ssh://git@github.com/VilfredSikker/easy-review.git",
                "VilfredSikker/easy-review",
            ),
            (
                "https://github.com/VilfredSikker/easy-review.git",
                "VilfredSikker/easy-review",
            ),
            (
                "https://github.com/VilfredSikker/easy-review",
                "VilfredSikker/easy-review",
            ),
            (
                "http://github.com/VilfredSikker/easy-review.git",
                "VilfredSikker/easy-review",
            ),
            (
                "git://github.com/VilfredSikker/easy-review.git",
                "VilfredSikker/easy-review",
            ),
            (
                "https://github.com/VilfredSikker/easy-review/",
                "VilfredSikker/easy-review",
            ),
            (
                "ssh://git@github.com:22/VilfredSikker/easy-review.git",
                "VilfredSikker/easy-review",
            ),
        ] {
            assert_eq!(
                slug_from_remote_url(url).as_deref(),
                Some(expected),
                "{url} must reduce to {expected}"
            );
        }
    }

    fn repo_with_remotes(remotes: &[(&str, &str)]) -> tempfile::TempDir {
        let tmp = tempfile::tempdir().expect("tempdir");
        let repo = tmp.path().join("repo");
        std::fs::create_dir_all(&repo).expect("mkdir");
        let git = |args: &[&str]| {
            let status = std::process::Command::new("git")
                .args(args)
                .current_dir(&repo)
                .status()
                .expect("git");
            assert!(status.success(), "git {args:?} failed");
        };
        git(&["init", "--quiet"]);
        for (name, url) in remotes {
            git(&["remote", "add", name, url]);
        }
        tmp
    }

    #[test]
    fn local_remote_url_prefers_origin_over_other_remotes() {
        let tmp = repo_with_remotes(&[
            ("upstream", "git@github.com:other/upstream-repo.git"),
            ("origin", "git@github.com:VilfredSikker/easy-review.git"),
        ]);
        let root = tmp.path().join("repo");
        let url = local_remote_url(&*er_github::ports::Ports::cli().git, root.to_str().unwrap())
            .expect("a local remote");
        assert_eq!(url, "git@github.com:VilfredSikker/easy-review.git");
        assert_eq!(
            slug_from_remote_url(&url).as_deref(),
            Some("VilfredSikker/easy-review"),
            "the local read must reduce to the slug gh would have reported"
        );
    }

    #[test]
    fn local_remote_url_is_none_when_the_repo_has_no_remote() {
        let tmp = repo_with_remotes(&[]);
        let root = tmp.path().join("repo");
        assert_eq!(
            local_remote_url(&*er_github::ports::Ports::cli().git, root.to_str().unwrap()),
            None
        );
    }

    #[test]
    fn resolve_repo_remote_answers_from_local_git_config() {
        let tmp = repo_with_remotes(&[(
            "origin",
            "git@github.com:er-test-no-such-org-zz9/no-such-repo.git",
        )]);
        let root = tmp.path().join("repo");
        let ports = er_github::ports::Ports::cli();
        assert_eq!(
            resolve_repo_remote(&*ports.github, &*ports.git, root.to_str().unwrap()).as_deref(),
            Some("er-test-no-such-org-zz9/no-such-repo")
        );
    }

    #[test]
    fn mcp_pin_names_the_project_a_writer_made_while_it_waited() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().to_path_buf();
        let writer = PROJECTS_IO.lock().unwrap_or_else(|e| e.into_inner());
        let pin_root = root.clone();
        let pin = std::thread::spawn(move || {
            er_store::root::with_test_storage_root(pin_root.as_path(), || {
                pin_pr_for_mcp(None, "owner", "repo", 7, "Pinned").unwrap()
            })
        });
        std::thread::sleep(std::time::Duration::from_millis(300));
        er_store::root::with_test_storage_root(root.as_path(), || {
            let mut mine = local_project("mine", Some("owner/repo"));
            mine.name = "Mine".to_string();
            let key = er_store::layout::app_key::<ProjectsFile>().unwrap();
            er_store::layout::store()
                .write_durable(
                    &key,
                    &ProjectsFile {
                        projects: vec![mine],
                        active_id: None,
                    },
                )
                .unwrap();
        });
        invalidate_load_cache();
        drop(writer);

        let (id, name, entry) = pin.join().unwrap();
        assert_eq!((id.as_str(), name.as_str()), ("mine", "Mine"));
        assert_eq!(entry.number, 7);
        er_store::root::with_test_storage_root(root.as_path(), || {
            let file = load();
            let ids: Vec<&str> = file.projects.iter().map(|p| p.id.as_str()).collect();
            assert_eq!(ids, ["mine"]);
            assert_eq!(file.projects[0].saved_prs[0].number, 7);
        });
    }

    #[test]
    fn a_pin_landing_during_a_desktop_update_survives() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().to_path_buf();
        er_store::root::with_test_storage_root(root.as_path(), || {
            let mut file = ProjectsFile::default();
            file.projects
                .push(local_project("target", Some("owner/repo")));
            for i in 0..300 {
                let mut filler = local_project(&format!("filler-{i}"), None);
                filler.name = "x".repeat(120);
                file.projects.push(filler);
            }
            let key = er_store::layout::app_key::<ProjectsFile>().unwrap();
            er_store::layout::store()
                .write_durable(&key, &file)
                .unwrap();
        });

        for round in 0..50u64 {
            let track_root = root.clone();
            let track = std::thread::spawn(move || {
                er_store::root::with_test_storage_root(track_root.as_path(), || {
                    track_pr("target", round).unwrap();
                });
            });
            let pin_root = root.clone();
            let pin = std::thread::spawn(move || {
                er_store::root::with_test_storage_root(pin_root.as_path(), || {
                    pins::pin_pr("target", 10_000 + round, "Pinned").unwrap();
                });
            });
            track.join().unwrap();
            pin.join().unwrap();

            er_store::root::with_test_storage_root(root.as_path(), || {
                let file = load();
                let project = file
                    .projects
                    .iter()
                    .find(|p| p.id == "target")
                    .expect("the target project survives");
                assert!(
                    project.tracked_prs.contains(&round),
                    "round {round}: the tracked PR was lost"
                );
                assert!(
                    project
                        .saved_prs
                        .iter()
                        .any(|entry| entry.number == 10_000 + round),
                    "round {round}: the MCP pin was overwritten"
                );
            });
        }
    }
}
