use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ProjectsFile {
    #[serde(default)]
    pub projects: Vec<ProjectRecord>,
    #[serde(default)]
    pub active_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectRecord {
    pub id: String,
    pub name: String,
    pub root_path: String,
    #[serde(default)]
    pub remote: Option<String>,
    #[serde(default)]
    pub dismissed_prs: Vec<u64>,
    #[serde(default)]
    pub tracked_prs: Vec<u64>,
    #[serde(default)]
    pub tracked_branches: Vec<String>,
    #[serde(default)]
    pub dismissed_branches: Vec<String>,
    #[serde(default)]
    pub recent_prs: Vec<RecentPrEntry>,
    #[serde(default)]
    pub saved_prs: Vec<SavedPrEntry>,
    #[serde(default)]
    pub auto_triage: bool,
    #[serde(default)]
    pub auto_triage_own_prs: bool,
    #[serde(default = "default_auto_triage_when")]
    pub auto_triage_when: String,
    #[serde(default)]
    pub auto_triage_max_diff_kb: u32,
    #[serde(default)]
    pub review_ignore_globs: Vec<String>,
}

fn default_auto_triage_when() -> String {
    "new-and-push".to_string()
}

pub const AUTO_TRIAGE_WHEN_OPTIONS: &[&str] = &["new-and-push", "new-only", "review-requested"];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecentPrEntry {
    pub number: u64,
    pub viewed_at_ms: u64,
    #[serde(default)]
    pub title: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SavedPrEntry {
    pub number: u64,
    pub saved_at_ms: u64,
    #[serde(default)]
    pub title: String,
}

const MAX_PR_HISTORY: usize = 50;

fn now_epoch_ms() -> u64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub fn record_recent_pr(project_id: &str, pr_number: u64, title: &str) -> anyhow::Result<()> {
    let mut file = load();
    let proj = file
        .projects
        .iter_mut()
        .find(|p| p.id == project_id)
        .ok_or_else(|| anyhow::anyhow!("Project not found: {project_id}"))?;
    record_recent_pr_on_project(proj, pr_number, title);
    save(&file)
}

fn record_recent_pr_on_project(proj: &mut ProjectRecord, pr_number: u64, title: &str) {
    let now = now_epoch_ms();
    proj.recent_prs.retain(|e| e.number != pr_number);
    proj.recent_prs.insert(
        0,
        RecentPrEntry {
            number: pr_number,
            viewed_at_ms: now,
            title: title.to_string(),
        },
    );
    proj.recent_prs.truncate(MAX_PR_HISTORY);
}

pub fn normalize_remote_slug(remote: &str) -> String {
    remote_slug_as_written(remote).to_ascii_lowercase()
}

pub fn remote_slug_as_written(remote: &str) -> &str {
    let trimmed = remote.trim();
    trimmed
        .strip_prefix("https://github.com/")
        .or_else(|| trimmed.strip_prefix("http://github.com/"))
        .unwrap_or(trimmed)
        .trim_end_matches(".git")
        .trim_matches('/')
}

fn valid_remote_slug(remote: &str) -> Option<String> {
    let slug = normalize_remote_slug(remote);
    if !slug.is_empty() && slug.split('/').count() == 2 {
        Some(slug)
    } else {
        None
    }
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
        auto_triage: false,
        auto_triage_own_prs: false,
        auto_triage_when: default_auto_triage_when(),
        auto_triage_max_diff_kb: 0,
        review_ignore_globs: Vec::new(),
    };
    file.projects.push(record);
    Ok(unique_id)
}

pub fn ensure_remote_project(remote: &str) -> anyhow::Result<String> {
    let mut file = load();
    let before = file.projects.len();
    let project_id = ensure_remote_project_in_file(&mut file, remote)?;
    if file.projects.len() != before {
        save(&file)?;
    }
    Ok(project_id)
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

pub fn delete_project(project_id: &str) -> anyhow::Result<()> {
    let mut file = load();
    delete_project_in_file(&mut file, project_id)?;
    save(&file)
}

pub fn reorder_projects(ordered_ids: &[String]) -> anyhow::Result<()> {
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

pub fn save_pr(project_id: &str, pr_number: u64, title: &str) -> anyhow::Result<()> {
    update_file(|file| {
        let proj = file
            .projects
            .iter_mut()
            .find(|p| p.id == project_id)
            .ok_or_else(|| anyhow::anyhow!("Project not found: {project_id}"))?;
        let now = now_epoch_ms();
        proj.saved_prs.retain(|e| e.number != pr_number);
        proj.saved_prs.insert(
            0,
            SavedPrEntry {
                number: pr_number,
                saved_at_ms: now,
                title: title.to_string(),
            },
        );
        proj.saved_prs.truncate(MAX_PR_HISTORY);
        Ok(true)
    })
}

pub fn unsave_pr(project_id: &str, pr_number: u64) -> anyhow::Result<()> {
    update_file(|file| {
        let proj = file
            .projects
            .iter_mut()
            .find(|p| p.id == project_id)
            .ok_or_else(|| anyhow::anyhow!("Project not found: {project_id}"))?;
        let before = proj.saved_prs.len();
        proj.saved_prs.retain(|e| e.number != pr_number);
        Ok(proj.saved_prs.len() != before)
    })
}

pub fn config_path() -> PathBuf {
    let base = dirs::config_dir().unwrap_or_else(|| PathBuf::from("."));
    base.join("er").join("projects.json")
}

use std::sync::Mutex;

static PROJECTS_LOAD_CACHE: Mutex<Option<(std::time::SystemTime, ProjectsFile)>> = Mutex::new(None);
static PROJECTS_CONTENT_GEN: AtomicU64 = AtomicU64::new(0);
static PROJECTS_IO: Mutex<()> = Mutex::new(());

pub fn invalidate_load_cache() {
    if let Ok(mut guard) = PROJECTS_LOAD_CACHE.lock() {
        *guard = None;
    }
}

pub fn content_generation() -> u64 {
    PROJECTS_CONTENT_GEN.load(Ordering::Relaxed)
}

pub fn load() -> ProjectsFile {
    let path = config_path();
    let mtime = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
    if let (Some(mtime), Ok(guard)) = (mtime, PROJECTS_LOAD_CACHE.lock()) {
        if let Some((cached_mtime, cached_file)) = guard.as_ref() {
            if *cached_mtime == mtime {
                return cached_file.clone();
            }
        }
    }
    let Ok(bytes) = std::fs::read(&path) else {
        return ProjectsFile::default();
    };
    let parsed: ProjectsFile = match serde_json::from_slice(&bytes) {
        Ok(p) => p,
        Err(e) => {
            log::warn!("projects.json parse failed ({}): {e}", path.display());
            return ProjectsFile::default();
        }
    };
    if let (Some(mtime), Ok(mut guard)) = (mtime, PROJECTS_LOAD_CACHE.lock()) {
        *guard = Some((mtime, parsed.clone()));
    }
    parsed
}

pub fn save(file: &ProjectsFile) -> anyhow::Result<()> {
    save_unlocked(file)
}

fn save_unlocked(file: &ProjectsFile) -> anyhow::Result<()> {
    let path = config_path();
    crate::persist::save_json_atomic(&path, file)?;
    invalidate_load_cache();
    PROJECTS_CONTENT_GEN.fetch_add(1, Ordering::Relaxed);
    Ok(())
}

fn update_file(op: impl FnOnce(&mut ProjectsFile) -> anyhow::Result<bool>) -> anyhow::Result<()> {
    let _guard = PROJECTS_IO.lock().unwrap_or_else(|e| e.into_inner());
    let mut file = load();
    if op(&mut file)? {
        save_unlocked(&file)?;
    }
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

fn current_branch(root_path: &str) -> Option<String> {
    let out = std::process::Command::new("git")
        .args(["branch", "--show-current"])
        .current_dir(root_path)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if s.is_empty() {
        None
    } else {
        Some(s)
    }
}

fn query_remote(root_path: &str) -> Option<String> {
    let mut cmd = std::process::Command::new("gh");
    cmd.args([
        "repo",
        "view",
        "--json",
        "nameWithOwner",
        "--jq",
        ".nameWithOwner",
    ])
    .current_dir(root_path);
    let out = er_engine::proc::run_with_timeout(&mut cmd, er_engine::proc::GH_TIMEOUT).ok()?;
    if !out.status.success() {
        return None;
    }
    let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if s.is_empty() {
        None
    } else {
        Some(s)
    }
}

pub fn slug_from_remote_url(url: &str) -> Option<String> {
    let url = url.trim();
    if url.is_empty() {
        return None;
    }

    let (host, path) = match url.split_once("://") {
        Some((_, rest)) => {
            let (authority, path) = rest.split_once('/')?;
            let host = authority
                .rsplit_once('@')
                .map(|(_, h)| h)
                .unwrap_or(authority);
            let host = host.split_once(':').map(|(h, _)| h).unwrap_or(host);
            (host, path)
        }
        None => {
            let after_user = url.split_once('@').map(|(_, r)| r).unwrap_or(url);
            let (host, path) = after_user.split_once(':')?;
            if host.contains('/') {
                return None;
            }
            (host, path)
        }
    };

    if !host.eq_ignore_ascii_case("github.com") {
        return None;
    }

    let path = path.trim_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path);
    let path = path.trim_matches('/');

    let parts: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
    if parts.len() != 2 {
        return None;
    }
    Some(format!("{}/{}", parts[0], parts[1]))
}

fn local_remote_url(root_path: &str) -> Option<String> {
    let out = std::process::Command::new("git")
        .args(["config", "--local", "--get-regexp", r"^remote\..*\.url$"])
        .current_dir(root_path)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }

    let stdout = String::from_utf8_lossy(&out.stdout);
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

pub fn resolve_repo_remote(root_path: &str) -> Option<String> {
    if let Some(slug) = local_remote_url(root_path).and_then(|u| slug_from_remote_url(&u)) {
        return Some(slug);
    }
    query_remote(root_path).filter(|s| !s.is_empty())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TabProjectRef {
    pub repo_root: String,
    pub remote: Option<String>,
}

impl TabProjectRef {
    pub fn from_tab(tab: &er_engine::app::TabState) -> Self {
        Self {
            repo_root: tab.repo_root.clone(),
            remote: tab.remote_repo.clone(),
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
        auto_triage: false,
        auto_triage_own_prs: false,
        auto_triage_when: default_auto_triage_when(),
        auto_triage_max_diff_kb: 0,
        review_ignore_globs: Vec::new(),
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

pub fn sync_projects_from_tabs(tabs: &[er_engine::app::TabState]) {
    if tabs.is_empty() {
        return;
    }
    use std::collections::HashSet;
    let refs: Vec<TabProjectRef> = tabs.iter().map(TabProjectRef::from_tab).collect();
    let mut seen_roots = HashSet::new();
    for r in &refs {
        if !r.repo_root.is_empty() && seen_roots.insert(r.repo_root.clone()) {
            let _ = auto_register(&r.repo_root);
        }
    }
    let mut seen_remotes = HashSet::new();
    for r in &refs {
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

fn project_root_for(path: &str) -> Option<String> {
    let root = er_engine::git::get_repo_root_at(path).ok()?;
    Some(root).filter(|r| !r.is_empty())
}

pub fn auto_register(root_path: &str) -> Option<ProjectRecord> {
    let root_path = project_root_for(root_path)?;
    let root_path = root_path.as_str();
    let mut file = load();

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
    let remote = query_remote(root_path);

    if let Some(existing) = file.projects.iter_mut().find(|p| p.root_path == root_path) {
        let changed = if existing.remote.is_none() && remote.is_some() {
            existing.remote = remote;
            true
        } else {
            false
        };
        let record = existing.clone();
        if changed {
            let _ = save(&file);
        }
        return Some(record);
    }

    let mut unique_id = id.clone();
    let mut n = 2;
    while file.projects.iter().any(|p| p.id == unique_id) {
        unique_id = format!("{}-{}", id, n);
        n += 1;
    }

    let tracked_branches = current_branch(root_path)
        .map(|b| vec![b])
        .unwrap_or_default();

    let record = ProjectRecord {
        id: unique_id,
        name: folder,
        root_path: root_path.to_string(),
        remote,
        dismissed_prs: Vec::new(),
        tracked_prs: Vec::new(),
        tracked_branches,
        dismissed_branches: Vec::new(),
        recent_prs: Vec::new(),
        saved_prs: Vec::new(),
        auto_triage: false,
        auto_triage_own_prs: false,
        auto_triage_when: default_auto_triage_when(),
        auto_triage_max_diff_kb: 0,
        review_ignore_globs: Vec::new(),
    };
    file.projects.push(record.clone());
    if file.active_id.is_none() {
        file.active_id = Some(record.id.clone());
    }
    let _ = save(&file);
    Some(record)
}

pub fn dismiss_pr(project_id: &str, pr_number: u64) {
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

pub fn undismiss_pr(project_id: &str, pr_number: u64) -> anyhow::Result<()> {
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

pub fn track_pr(project_id: &str, pr_number: u64) -> anyhow::Result<()> {
    let mut file = load();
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
    if changed {
        save(&file)?;
    }
    Ok(())
}

pub fn untrack_pr(project_id: &str, pr_number: u64) -> anyhow::Result<()> {
    let mut file = load();
    let proj = file
        .projects
        .iter_mut()
        .find(|p| p.id == project_id)
        .ok_or_else(|| anyhow::anyhow!("Project not found: {project_id}"))?;
    let before = proj.tracked_prs.len();
    proj.tracked_prs.retain(|n| n != &pr_number);
    if proj.tracked_prs.len() != before {
        save(&file)?;
    }
    Ok(())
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

pub fn add_tracked_branch(project_id: &str, name: &str) -> anyhow::Result<()> {
    let mut file = load();
    let proj = file
        .projects
        .iter_mut()
        .find(|p| p.id == project_id)
        .ok_or_else(|| anyhow::anyhow!("Project not found: {project_id}"))?;
    if add_tracked_branch_on_project(proj, name) {
        save(&file)?;
    }
    Ok(())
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

pub fn remove_tracked_branch(project_id: &str, name: &str) -> anyhow::Result<()> {
    let mut file = load();
    let proj = file
        .projects
        .iter_mut()
        .find(|p| p.id == project_id)
        .ok_or_else(|| anyhow::anyhow!("Project not found: {project_id}"))?;
    if remove_tracked_branch_on_project(proj, name) {
        save(&file)?;
    }
    Ok(())
}

pub fn set_active(id: &str) {
    let mut file = load();
    if file.projects.iter().any(|p| p.id == id) {
        file.active_id = Some(id.to_string());
        let _ = save(&file);
    }
}

pub fn set_auto_triage(project_id: &str, enabled: bool) -> anyhow::Result<()> {
    patch_project_review_settings(
        project_id,
        ProjectReviewSettingsPatch {
            auto_triage: Some(enabled),
            ..Default::default()
        },
    )
}

pub fn set_auto_triage_own_prs(project_id: &str, enabled: bool) -> anyhow::Result<()> {
    patch_project_review_settings(
        project_id,
        ProjectReviewSettingsPatch {
            auto_triage_own_prs: Some(enabled),
            ..Default::default()
        },
    )
}

#[derive(Debug, Clone, Default, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectReviewSettingsPatch {
    pub auto_triage: Option<bool>,
    pub auto_triage_own_prs: Option<bool>,
    pub auto_triage_when: Option<String>,
    pub auto_triage_max_diff_kb: Option<u32>,
    pub review_ignore_glob_add: Option<String>,
    pub review_ignore_glob_remove: Option<usize>,
}

pub fn patch_project_review_settings(
    project_id: &str,
    patch: ProjectReviewSettingsPatch,
) -> anyhow::Result<()> {
    let mut file = load();
    let proj = file
        .projects
        .iter_mut()
        .find(|p| p.id == project_id)
        .ok_or_else(|| anyhow::anyhow!("Project not found: {project_id}"))?;
    let mut changed = false;

    if let Some(enabled) = patch.auto_triage {
        if proj.auto_triage != enabled {
            proj.auto_triage = enabled;
            changed = true;
        }
        if !enabled && proj.auto_triage_own_prs {
            proj.auto_triage_own_prs = false;
            changed = true;
        }
    }
    if let Some(enabled) = patch.auto_triage_own_prs {
        if enabled && !proj.auto_triage {
            anyhow::bail!("Enable auto-triage before including your own PRs");
        }
        if proj.auto_triage_own_prs != enabled {
            proj.auto_triage_own_prs = enabled;
            changed = true;
        }
    }
    if let Some(when) = patch.auto_triage_when {
        if !AUTO_TRIAGE_WHEN_OPTIONS.contains(&when.as_str()) {
            anyhow::bail!("Invalid auto_triage_when: {when}");
        }
        if proj.auto_triage_when != when {
            proj.auto_triage_when = when;
            changed = true;
        }
    }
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

    if changed {
        save(&file)?;
    }
    Ok(())
}

pub fn resolve_project_id_for_inbox(
    stored_id: Option<&str>,
    repo_root: Option<&str>,
    remote: Option<&str>,
) -> Option<String> {
    resolve_inbox_project_in_file(&load(), stored_id, repo_root, remote)
}

pub(crate) fn resolve_inbox_project_in_file(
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
            auto_triage: false,
            auto_triage_own_prs: false,
            auto_triage_when: default_auto_triage_when(),
            auto_triage_max_diff_kb: 0,
            review_ignore_globs: Vec::new(),
        }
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
    fn record_recent_pr_moves_duplicate_to_top() {
        let mut project = local_project("remote-owner-repo", Some("owner/repo"));

        record_recent_pr_on_project(&mut project, 1, "first");
        record_recent_pr_on_project(&mut project, 2, "second");
        record_recent_pr_on_project(&mut project, 1, "first updated");

        let numbers: Vec<u64> = project
            .recent_prs
            .iter()
            .map(|entry| entry.number)
            .collect();
        assert_eq!(numbers, vec![1, 2]);
        assert_eq!(project.recent_prs[0].title, "first updated");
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

        let top = project_root_for(repo.to_str().unwrap()).expect("repo root resolves");
        let from_subdir = project_root_for(repo.join("crates/er-desktop").to_str().unwrap());
        assert_eq!(
            from_subdir,
            Some(top),
            "a subdirectory must register as its repository, not as its own project"
        );
    }

    #[test]
    fn project_root_for_rejects_a_path_outside_any_repository() {
        assert_eq!(
            project_root_for("/nonexistent-path-for-er-project-test"),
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

    #[test]
    fn slug_from_remote_url_rejects_anything_that_is_not_owner_and_repo() {
        for url in [
            "",
            "   ",
            "git@github.com",
            "git@github.com:onlyowner.git",
            "https://github.com/a/b/c.git",
            "https://github.com/VilfredSikker/easy-review/issues",
            "/local/path/to/repo",
            "git@ghe.corp.example.com:team/service.git",
            "https://gitlab.com/team/app.git",
            "https://bitbucket.org/team/app.git",
        ] {
            assert_eq!(
                slug_from_remote_url(url),
                None,
                "{url} must not reduce to a slug"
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
        let url = local_remote_url(root.to_str().unwrap()).expect("a local remote");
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
        assert_eq!(local_remote_url(root.to_str().unwrap()), None);
    }

    #[test]
    fn resolve_repo_remote_answers_from_local_git_config() {
        let tmp = repo_with_remotes(&[(
            "origin",
            "git@github.com:er-test-no-such-org-zz9/no-such-repo.git",
        )]);
        let root = tmp.path().join("repo");
        assert_eq!(
            resolve_repo_remote(root.to_str().unwrap()).as_deref(),
            Some("er-test-no-such-org-zz9/no-such-repo")
        );
    }
}
