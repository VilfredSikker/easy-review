use std::collections::HashMap;
use std::hash::Hasher;
use std::sync::Mutex;

use crate::app_records::projects;
use crate::app_records::sidebar::{BranchInfo, ChangeHook, MetaCache, ProjectMeta, WorktreeRecord};

pub(crate) fn refresh_meta_cache(
    git: &dyn er_git::Git,
    active_root: &str,
    cache: &MetaCache,
    on_change: &ChangeHook,
) -> bool {
    refresh_meta_cache_filtered(git, active_root, cache, None, on_change)
}

pub(crate) fn refresh_meta_cache_for_project(
    git: &dyn er_git::Git,
    project_id: &str,
    cache: &MetaCache,
    on_change: &ChangeHook,
) -> bool {
    refresh_meta_cache_filtered(git, "", cache, Some(project_id), on_change)
}

fn meta_cache_fingerprint(cache: &MetaCache) -> u64 {
    use std::hash::Hash;
    let Ok(g) = cache.lock() else {
        return 0;
    };
    let mut h = std::collections::hash_map::DefaultHasher::new();
    g.len().hash(&mut h);
    for (id, m) in g.iter() {
        id.hash(&mut h);
        m.current_branch.hash(&mut h);
        m.local_branches.len().hash(&mut h);
        m.auto_branches.len().hash(&mut h);
    }
    h.finish()
}

fn refresh_meta_cache_filtered(
    git: &dyn er_git::Git,
    active_root: &str,
    cache: &MetaCache,
    only_project_id: Option<&str>,
    on_change: &ChangeHook,
) -> bool {
    let t0 = std::time::Instant::now();
    let fp_before = meta_cache_fingerprint(cache);
    let file = projects::load();
    let updates: Vec<(String, ProjectMeta)> = file
        .projects
        .iter()
        .filter(|p| !p.root_path.is_empty())
        .filter(|p| only_project_id.is_none_or(|id| p.id == id))
        .map(|p| {
            let current_branch = detect_current_branch(git, &p.root_path);
            let base_branch = detect_base_branch(git, &p.root_path);
            let raw_worktrees = git.list_worktrees(&p.root_path).unwrap_or_default();
            let local_branches = build_tracked_branches(
                git,
                &p.root_path,
                &base_branch,
                &current_branch,
                &p.tracked_branches,
                &p.dismissed_branches,
                &raw_worktrees,
            );
            let auto_branches = build_auto_branches(
                git,
                &p.root_path,
                &base_branch,
                &current_branch,
                &p.tracked_branches,
                &p.dismissed_branches,
                10,
                &raw_worktrees,
            );
            (
                p.id.clone(),
                ProjectMeta {
                    current_branch,
                    local_branches,
                    auto_branches,
                },
            )
        })
        .collect();
    let _ = active_root;
    if let Ok(mut g) = cache.lock() {
        if only_project_id.is_some() {
            for (id, meta) in updates {
                g.insert(id, meta);
            }
        } else {
            let mut next: HashMap<String, ProjectMeta> = HashMap::new();
            for (id, meta) in updates {
                next.insert(id, meta);
            }
            *g = next;
        }
    }
    let fp_after = meta_cache_fingerprint(cache);
    let projects_count = file
        .projects
        .iter()
        .filter(|p| !p.root_path.is_empty())
        .filter(|p| only_project_id.is_none_or(|id| p.id == id))
        .count();
    on_change(
        "meta_refresh",
        &[
            ("refresh_ms", t0.elapsed().as_millis().to_string()),
            ("projects", projects_count.to_string()),
            (
                "changed",
                if fp_before != fp_after {
                    "1".to_string()
                } else {
                    "0".to_string()
                },
            ),
            (
                "full_sweep",
                if only_project_id.is_none() {
                    "1".to_string()
                } else {
                    "0".to_string()
                },
            ),
        ],
    );
    fp_before != fp_after
}

#[derive(PartialEq, Eq)]
struct WorktreesMetaKey {
    repo_root: String,
    base_branch: String,
    fingerprint: u64,
}

type WorktreeMetaMap = HashMap<String, (bool, Option<u64>, bool, Option<String>)>;

static WORKTREES_META_CACHE: Mutex<Vec<(WorktreesMetaKey, std::time::Instant, WorktreeMetaMap)>> =
    Mutex::new(Vec::new());

const WORKTREES_META_CACHE_CAP: usize = 8;

const WORKTREES_META_TTL: std::time::Duration = std::time::Duration::from_secs(300);

// ADR 0199
fn worktrees_meta_cached(
    key: WorktreesMetaKey,
    compute: impl FnOnce() -> WorktreeMetaMap,
) -> WorktreeMetaMap {
    if let Ok(mut guard) = WORKTREES_META_CACHE.lock() {
        if let Some(idx) = guard.iter().position(|(cached_key, computed_at, _)| {
            *cached_key == key && computed_at.elapsed() < WORKTREES_META_TTL
        }) {
            let entry = guard.remove(idx);
            let value = entry.2.clone();
            guard.push(entry);
            return value;
        }
    }
    let value = compute();
    if let Ok(mut guard) = WORKTREES_META_CACHE.lock() {
        guard.retain(|(cached_key, _, _)| *cached_key != key);
        guard.push((key, std::time::Instant::now(), value.clone()));
        while guard.len() > WORKTREES_META_CACHE_CAP {
            guard.remove(0);
        }
    }
    value
}

fn worktrees_list_and_key(
    git: &dyn er_git::Git,
    repo_root: &str,
    base_branch: &str,
) -> (Vec<er_git::Worktree>, WorktreesMetaKey) {
    let wts = git.list_worktrees(repo_root).unwrap_or_default();

    let fingerprint = {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        for wt in &wts {
            wt.path.hash(&mut h);
            wt.branch.hash(&mut h);
            wt.head.hash(&mut h);
        }
        h.finish()
    };
    let key = WorktreesMetaKey {
        repo_root: repo_root.to_string(),
        base_branch: base_branch.to_string(),
        fingerprint,
    };
    (wts, key)
}

fn compute_worktrees_meta(
    github: &dyn er_github::GitHub,
    git: &dyn er_git::Git,
    wts: &[er_git::Worktree],
    repo_root: &str,
    base_branch: &str,
) -> WorktreeMetaMap {
    let repo_remote = projects::resolve_repo_remote(github, git, repo_root);
    let merges = pr_branch_merges(git, repo_root);
    let merged = merged_branches(git, repo_root, base_branch, wts.len());
    wts.iter()
        .map(|wt| {
            let (is_pr, pr_number, is_merged) =
                detect_pr_meta(&merges, &merged, &wt.branch, base_branch);
            (
                wt.path.clone(),
                (is_pr, pr_number, is_merged, repo_remote.clone()),
            )
        })
        .collect()
}

// ADR 0199
pub fn build_worktrees(
    github: &dyn er_github::GitHub,
    git: &dyn er_git::Git,
    repo_root: &str,
    base_branch: &str,
    current_root: &str,
) -> Vec<WorktreeRecord> {
    let (wts, key) = worktrees_list_and_key(git, repo_root, base_branch);

    let meta = worktrees_meta_cached(key, || {
        compute_worktrees_meta(github, git, &wts, repo_root, base_branch)
    });

    wts.into_iter()
        .map(|wt| {
            let (is_pr, pr_number, is_merged, remote) = meta
                .get(&wt.path)
                .cloned()
                .unwrap_or((false, None, false, None));
            WorktreeRecord {
                is_current: wt.path == current_root,
                branch: wt.branch,
                path: wt.path,
                is_pr,
                pr_number,
                is_merged,
                remote,
            }
        })
        .collect()
}

fn merged_into_base(
    git: &dyn er_git::Git,
    repo_root: &str,
    base_branch: &str,
) -> std::collections::HashSet<String> {
    if base_branch.is_empty() {
        return std::collections::HashSet::new();
    }
    git.branch_merged(repo_root, base_branch)
        .map(|stdout| {
            stdout
                .lines()
                .map(|line| line.trim().to_string())
                .filter(|line| !line.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

const MAX_WORKTREES_FOR_MERGED_CHECK: usize = 10;

// ADR 0199
fn merged_branches(
    git: &dyn er_git::Git,
    repo_root: &str,
    base_branch: &str,
    worktree_count: usize,
) -> std::collections::HashSet<String> {
    if worktree_count > MAX_WORKTREES_FOR_MERGED_CHECK {
        return std::collections::HashSet::new();
    }
    merged_into_base(git, repo_root, base_branch)
}

fn build_tracked_branches(
    git: &dyn er_git::Git,
    repo_root: &str,
    base_branch: &str,
    current_branch: &str,
    tracked: &[String],
    dismissed: &[String],
    worktrees: &[er_git::Worktree],
) -> Vec<BranchInfo> {
    let Ok(text) = git.for_each_ref(
        repo_root,
        "%(refname:short)|%(upstream:short)",
        None,
        "refs/heads/",
    ) else {
        return Vec::new();
    };

    let merged = merged_branches(git, repo_root, base_branch, worktrees.len());

    let all: Vec<BranchInfo> = text
        .lines()
        .filter_map(|line| {
            let mut parts = line.splitn(2, '|');
            let name = parts.next()?.trim().to_string();
            if name.is_empty() {
                return None;
            }
            let upstream_raw = parts.next().unwrap_or("").trim().to_string();
            let upstream = if upstream_raw.is_empty() {
                None
            } else {
                Some(upstream_raw)
            };
            let is_current = name == current_branch;
            let is_merged = name != base_branch && merged.contains(&name);
            let worktree_path = worktrees
                .iter()
                .find(|w| w.branch == name)
                .map(|w| w.path.clone());
            Some(BranchInfo {
                name,
                upstream,
                is_current,
                is_merged,
                worktree_path,
                pr_number: None,
            })
        })
        .collect();

    let worktree_branches: std::collections::HashSet<&str> =
        worktrees.iter().map(|w| w.branch.as_str()).collect();
    let dismissed_set: std::collections::HashSet<&str> =
        dismissed.iter().map(|s| s.as_str()).collect();

    let mut visible: Vec<BranchInfo> = Vec::new();
    let mut seen = std::collections::HashSet::<String>::new();

    if let Some(cur) = all.iter().find(|b| b.is_current) {
        visible.push(cur.clone());
        seen.insert(cur.name.clone());
    }
    for b in &all {
        if seen.contains(&b.name) {
            continue;
        }
        if dismissed_set.contains(b.name.as_str()) {
            continue;
        }
        let in_tracked = tracked.iter().any(|t| t == &b.name);
        let has_worktree = worktree_branches.contains(b.name.as_str());
        if in_tracked || has_worktree {
            visible.push(b.clone());
            seen.insert(b.name.clone());
        }
    }
    visible
}

#[expect(
    clippy::too_many_arguments,
    reason = "one argument per branch-list input"
)]
fn build_auto_branches(
    git: &dyn er_git::Git,
    repo_root: &str,
    base_branch: &str,
    current_branch: &str,
    tracked: &[String],
    dismissed: &[String],
    limit: usize,
    worktrees: &[er_git::Worktree],
) -> Vec<BranchInfo> {
    let Ok(text) = git.for_each_ref(
        repo_root,
        "%(refname:short)|%(upstream:short)",
        Some("-committerdate"),
        "refs/heads/",
    ) else {
        return Vec::new();
    };

    let merged = merged_branches(git, repo_root, base_branch, worktrees.len());

    let tracked_set: std::collections::HashSet<&str> = tracked.iter().map(|s| s.as_str()).collect();
    let dismissed_set: std::collections::HashSet<&str> =
        dismissed.iter().map(|s| s.as_str()).collect();

    let mut result: Vec<BranchInfo> = Vec::new();
    for line in text.lines() {
        if result.len() >= limit {
            break;
        }
        let mut parts = line.splitn(2, '|');
        let Some(name) = parts.next().map(|s| s.trim().to_string()) else {
            continue;
        };
        if name.is_empty() {
            continue;
        }
        if name == current_branch {
            continue;
        }
        if dismissed_set.contains(name.as_str()) {
            continue;
        }
        if tracked_set.contains(name.as_str()) {
            continue;
        }
        let upstream_raw = parts.next().unwrap_or("").trim().to_string();
        let upstream = if upstream_raw.is_empty() {
            None
        } else {
            Some(upstream_raw)
        };
        let is_merged = name != base_branch && merged.contains(&name);
        let worktree_path = worktrees
            .iter()
            .find(|w| w.branch == name)
            .map(|w| w.path.clone());
        result.push(BranchInfo {
            name,
            upstream,
            is_current: false,
            is_merged,
            worktree_path,
            pr_number: None,
        });
    }
    result
}

fn detect_current_branch(git: &dyn er_git::Git, repo_root: &str) -> String {
    git.current_branch(repo_root).unwrap_or_default()
}

fn detect_base_branch(git: &dyn er_git::Git, repo_root: &str) -> String {
    for candidate in ["main", "master", "develop", "dev"] {
        let spec = format!("refs/heads/{candidate}");
        if git
            .rev_parse_verify(repo_root, &spec)
            .is_ok_and(|oid| oid.is_some())
        {
            return candidate.to_string();
        }
    }
    String::new()
}

fn pr_branch_merges(git: &dyn er_git::Git, repo_root: &str) -> HashMap<String, String> {
    let Ok(stdout) = git.config_get_regexp(repo_root, r"^branch\..*\.merge$") else {
        return HashMap::new();
    };
    stdout
        .lines()
        .filter_map(|line| {
            let (key, value) = line.split_once(' ')?;
            let name = key.strip_prefix("branch.")?.strip_suffix(".merge")?;
            Some((name.to_string(), value.trim().to_string()))
        })
        .collect()
}

fn detect_pr_meta(
    merges: &HashMap<String, String>,
    merged: &std::collections::HashSet<String>,
    branch: &str,
    base: &str,
) -> (bool, Option<u64>, bool) {
    let pr_number = merges
        .get(branch)
        .and_then(|val| val.strip_prefix("refs/pull/"))
        .and_then(|rest| rest.strip_suffix("/head"))
        .and_then(|n| n.parse::<u64>().ok());

    let is_merged = !base.is_empty() && branch != base && merged.contains(branch);

    (pr_number.is_some(), pr_number, is_merged)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run_git(dir: &std::path::Path, args: &[&str]) -> String {
        let output = std::process::Command::new("git")
            .args(args)
            .current_dir(dir)
            .output()
            .unwrap_or_else(|e| panic!("failed to run git {args:?}: {e}"));
        assert!(
            output.status.success(),
            "git {:?} failed: {}",
            args,
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).trim().to_string()
    }

    #[test]
    fn worktrees_meta_cache_recomputes_only_on_key_change() {
        use std::cell::Cell;

        let calls = Cell::new(0u32);
        let compute = || {
            calls.set(calls.get() + 1);
            let mut m = HashMap::new();
            m.insert("/wt".to_string(), (true, Some(7u64), false, None));
            m
        };
        let key = || WorktreesMetaKey {
            repo_root: "/repo".to_string(),
            base_branch: "main".to_string(),
            fingerprint: 0xDEAD_BEEF,
        };

        let v1 = worktrees_meta_cached(key(), compute);
        assert_eq!(calls.get(), 1);
        assert_eq!(v1.get("/wt").cloned(), Some((true, Some(7), false, None)));

        let v2 = worktrees_meta_cached(key(), compute);
        assert_eq!(
            calls.get(),
            1,
            "same worktree set within TTL must reuse cached meta, not respawn git subprocesses"
        );
        assert_eq!(v2.get("/wt").cloned(), Some((true, Some(7), false, None)));

        let changed = WorktreesMetaKey {
            repo_root: "/repo".to_string(),
            base_branch: "main".to_string(),
            fingerprint: 0xFEED_FACE,
        };
        let _ = worktrees_meta_cached(changed, compute);
        assert_eq!(
            calls.get(),
            2,
            "a changed worktree set must invalidate the cache and recompute"
        );
    }

    #[test]
    fn worktrees_meta_cache_holds_entries_for_different_base_branches() {
        use std::cell::Cell;

        let calls = Cell::new(0u32);
        let key_for = |base: &str| WorktreesMetaKey {
            repo_root: "/two-base-repo".to_string(),
            base_branch: base.to_string(),
            fingerprint: 0x0BAD_F00D,
        };

        let _ = worktrees_meta_cached(key_for("main"), || {
            calls.set(calls.get() + 1);
            HashMap::from([("/wt".to_string(), (false, None, false, None))])
        });
        let _ = worktrees_meta_cached(key_for("release/v1"), || {
            calls.set(calls.get() + 1);
            HashMap::from([("/wt".to_string(), (false, None, false, None))])
        });
        assert_eq!(calls.get(), 2);

        let _ = worktrees_meta_cached(key_for("main"), || {
            calls.set(calls.get() + 1);
            HashMap::new()
        });
        let _ = worktrees_meta_cached(key_for("release/v1"), || {
            calls.set(calls.get() + 1);
            HashMap::new()
        });
        assert_eq!(
            calls.get(),
            2,
            "switching between two base branches must not rebuild either entry"
        );
    }

    fn init_repo_with_a_merged_and_an_open_branch() -> tempfile::TempDir {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        run_git(root, &["init", "-b", "main"]);
        run_git(root, &["config", "user.email", "t@example.com"]);
        run_git(root, &["config", "user.name", "t"]);
        run_git(root, &["config", "commit.gpgsign", "false"]);
        std::fs::write(root.join("f.txt"), "one\n").unwrap();
        run_git(root, &["add", "f.txt"]);
        run_git(root, &["commit", "-qm", "base"]);

        run_git(root, &["checkout", "-q", "-b", "merged-branch"]);
        run_git(
            root,
            &["commit", "-q", "--allow-empty", "-m", "merged work"],
        );
        run_git(root, &["checkout", "-q", "main"]);
        run_git(
            root,
            &["merge", "-q", "--no-ff", "-m", "merge", "merged-branch"],
        );

        run_git(root, &["checkout", "-q", "-b", "open-branch"]);
        run_git(root, &["commit", "-q", "--allow-empty", "-m", "open work"]);
        run_git(root, &["checkout", "-q", "main"]);
        tmp
    }

    #[test]
    fn merged_into_base_lists_only_merged_branches() {
        let dir = init_repo_with_a_merged_and_an_open_branch();
        let root = dir.path().to_string_lossy().to_string();

        let merged = merged_into_base(&*er_github::ports::Ports::cli().git, &root, "main");
        assert!(merged.contains("merged-branch"), "got {merged:?}");
        assert!(merged.contains("main"), "the base is merged into itself");
        assert!(
            !merged.contains("open-branch"),
            "an unmerged branch must not be listed: {merged:?}"
        );

        let git = &*er_github::ports::Ports::cli().git;
        assert!(merged_into_base(git, &root, "no-such-base").is_empty());
        assert!(merged_into_base(git, &root, "").is_empty());
    }

    #[test]
    fn merged_branches_skips_the_check_above_the_worktree_threshold() {
        let dir = init_repo_with_a_merged_and_an_open_branch();
        let root = dir.path().to_string_lossy().to_string();

        let git = &*er_github::ports::Ports::cli().git;
        let at_limit = merged_branches(git, &root, "main", MAX_WORKTREES_FOR_MERGED_CHECK);
        assert!(
            at_limit.contains("merged-branch"),
            "at the threshold the check still runs: {at_limit:?}"
        );

        let over_limit = merged_branches(git, &root, "main", MAX_WORKTREES_FOR_MERGED_CHECK + 1);
        assert!(
            over_limit.is_empty(),
            "past the threshold the check is skipped: {over_limit:?}"
        );
        assert!(
            merged_branches(git, &root, "", 0).is_empty(),
            "an empty base has nothing to compare against"
        );
    }

    #[test]
    fn detect_current_branch_reads_head_through_the_handle() {
        let fake = std::sync::Arc::new(
            er_git::FakeGit::default().with_current_branch(Ok("feature".into())),
        );
        let ports = er_github::ports::Ports::with_git(fake.clone());

        let branch = detect_current_branch(&*ports.git, "/nonexistent-repo");

        assert_eq!(branch, "feature");
        assert!(
            fake.calls()
                .iter()
                .any(|call| call.contains("current_branch")),
            "the helper must read HEAD through the handle: {:?}",
            fake.calls()
        );
    }
}
