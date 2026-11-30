use crate::error::{failed, invalid, spawn_error, GitError};
use crate::proc::CommandTimeoutExt;
use anyhow::{Context, Result};
use std::path::Path;
use std::process::Command;
use std::time::SystemTime;

pub use er_core::commit::CommitInfo;

/// A git worktree entry
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Worktree {
    pub path: String,
    pub branch: String,
    /// The commit this worktree has checked out, from the `HEAD <oid>` line of
    /// `git worktree list --porcelain`. Carried so callers that cache worktree
    /// metadata have a change signal to key on, instead of a timer: a commit,
    /// a rebase, or a branch switch all move it.
    pub head: String,
}

pub use er_core::status::FileStatus;

// ── Repo Info ──

/// Get the repository root directory
pub(crate) fn get_repo_root() -> Result<String, GitError> {
    let output = Command::new("git")
        .args(["rev-parse", "--show-toplevel"])
        .output()
        .map_err(|e| spawn_error("Failed to run git", e))?;

    if !output.status.success() {
        return Err(GitError::NotARepo { path: None });
    }

    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

/// Get the repository root directory for a specific path
pub(crate) fn get_repo_root_in(dir: &str) -> Result<String, GitError> {
    let output = Command::new("git")
        .args(["rev-parse", "--show-toplevel"])
        .current_dir(dir)
        .output()
        .map_err(|e| spawn_error(format!("Failed to run git in '{dir}'"), e))?;

    if !output.status.success() {
        return Err(GitError::NotARepo {
            path: Some(dir.to_string()),
        });
    }

    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

/// Get the repository root for a path inside a worktree (file or directory).
pub(crate) fn get_repo_root_at(path: &str) -> Result<String, GitError> {
    let output = Command::new("git")
        .args(["-C", path, "rev-parse", "--show-toplevel"])
        .output()
        .map_err(|e| spawn_error(format!("Failed to run git at '{path}'"), e))?;

    if !output.status.success() {
        return Err(GitError::NotARepo {
            path: Some(path.to_string()),
        });
    }

    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

/// Get current branch for a specific repo root
pub(crate) fn get_current_branch_in(repo_root: &str) -> Result<String, GitError> {
    let output = Command::new("git")
        .args(["rev-parse", "--abbrev-ref", "HEAD"])
        .current_dir(repo_root)
        .output()
        .map_err(|e| spawn_error("Failed to get current branch", e))?;

    if !output.status.success() {
        return Err(GitError::Failed {
            context: "Failed to determine current branch".into(),
            stderr: String::new(),
        });
    }

    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

/// Auto-detect base branch for a specific repo root
pub(crate) fn detect_base_branch_in(repo_root: &str) -> Result<String, GitError> {
    detect_base_branch_impl(Some(repo_root))
}

#[expect(
    clippy::literal_string_with_formatting_args,
    reason = "\"@{upstream}\" is a literal git refspec, not a format arg"
)]
fn detect_base_branch_impl(repo_root: Option<&str>) -> Result<String, GitError> {
    // Helper: run a git command and return trimmed stdout on success
    let run = |args: &[&str]| -> Option<String> {
        let mut cmd = Command::new("git");
        cmd.args(args);
        if let Some(root) = repo_root {
            cmd.current_dir(root);
            // Isolate git to this repo: clear inherited GIT_* env vars
            // (e.g., from git hooks or worktrees) that would leak refs
            // from the parent repo into this context
            cmd.env_remove("GIT_DIR");
            cmd.env_remove("GIT_WORK_TREE");
            cmd.env_remove("GIT_COMMON_DIR");
            cmd.env_remove("GIT_OBJECT_DIRECTORY");
            cmd.env_remove("GIT_ALTERNATE_OBJECT_DIRECTORIES");
            cmd.env_remove("GIT_INDEX_FILE");
            if let Some(parent) = std::path::Path::new(root).parent() {
                cmd.env("GIT_CEILING_DIRECTORIES", parent);
            }
        }
        let out = cmd.output().ok()?;
        if out.status.success() {
            Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
        } else {
            None
        }
    };

    // Targeted `rev-parse` probes, not a `for-each-ref` enumeration: enumerating
    // every local and remote-tracking ref costs more on a large repo than the
    // few names this chain asks about, and `for-each-ref` does not populate
    // `%(HEAD)`, so the current-branch exclusion has to come from somewhere else.
    let current = run(&["rev-parse", "--abbrev-ref", "HEAD"]).unwrap_or_default();

    // Try upstream tracking branch
    if let Some(upstream) = run(&["rev-parse", "--abbrev-ref", "@{upstream}"]) {
        // Strip remote name prefix (first component) to get the branch name.
        // e.g. "origin/stack/foo" → "stack/foo", "origin/main" → "main"
        let branch = upstream
            .split_once('/')
            .map_or(upstream.as_str(), |(_, branch)| branch);
        if branch != current && !branch.is_empty() {
            // Verify the short name is a valid revision
            if run(&["rev-parse", "--verify", branch]).is_some() {
                return Ok(branch.to_string());
            }
            // Fall back to the full upstream ref (e.g. origin/main)
            if run(&["rev-parse", "--verify", &upstream]).is_some() {
                return Ok(upstream);
            }
        }
    }

    // Common local branch names (prefer main/master over develop/dev)
    for candidate in &["main", "master"] {
        if *candidate != current && run(&["rev-parse", "--verify", candidate]).is_some() {
            return Ok(candidate.to_string());
        }
    }
    for candidate in &["develop", "dev"] {
        if *candidate != current && run(&["rev-parse", "--verify", candidate]).is_some() {
            return Ok(candidate.to_string());
        }
    }

    // Remote-tracking branches as last resort
    for candidate in &["origin/main", "origin/master", "origin/develop"] {
        if run(&["rev-parse", "--verify", candidate]).is_some() {
            return Ok(candidate.to_string());
        }
    }

    Ok("main".to_string())
}

// ── Diff ──

/// Get the raw diff output from git for a given mode.
/// `head_ref` overrides the "HEAD" ref used in branch diffs (for no-checkout PR review).
pub(crate) fn git_diff_raw(
    mode: &str,
    base: &str,
    repo_root: &str,
    head_ref: Option<&str>,
) -> Result<String, GitError> {
    if base.starts_with('-') {
        return Err(invalid(format!("Invalid base branch: {base}")));
    }
    let head = head_ref.unwrap_or("HEAD");
    let merge_base_ref = format!("{}...{}", base, head);
    let unified_arg = format!("--unified={}", crate::DEFAULT_CONTEXT_LINES);
    let args: Vec<&str> = match mode {
        "branch" => vec![
            "diff",
            &merge_base_ref,
            &unified_arg,
            "--no-color",
            "--no-ext-diff",
        ],
        "unstaged" => vec!["diff", &unified_arg, "--no-color", "--no-ext-diff"],
        "staged" => vec![
            "diff",
            "--staged",
            &unified_arg,
            "--no-color",
            "--no-ext-diff",
        ],
        _ => return Err(invalid(format!("Unknown diff mode: {mode}"))),
    };

    let output = Command::new("git")
        .args(&args)
        .current_dir(repo_root)
        .output()
        .map_err(|e| spawn_error("Failed to run git diff", e))?;

    let stdout = String::from_utf8_lossy(&output.stdout).to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).to_string();

    if std::env::var("ER_DEBUG").is_ok() {
        let debug = format!(
            "cmd: git {}\ncwd: {}\nexit: {:?}\nstdout_len: {}\nstderr: {}\nstdout_first_200: {}\n",
            args.join(" "),
            repo_root,
            output.status.code(),
            stdout.len(),
            stderr,
            byte_prefix(&stdout, 200),
        );
        write_debug_log(&std::env::temp_dir().join("er_debug.log"), &debug);
    }

    if !stderr.is_empty() && !output.status.success() {
        return Err(failed("git diff failed", &stderr));
    }

    if mode == "unstaged" {
        return append_untracked_synthetic_diffs(repo_root, stdout);
    }

    Ok(stdout)
}

/// Get the raw diff output for a single file.
///
/// `context_lines` overrides the default context (pass `None` for `DEFAULT_CONTEXT_LINES`).
/// `head_ref` overrides the "HEAD" ref used in branch diffs (for no-checkout PR review).
pub(crate) fn git_diff_raw_file(
    mode: &str,
    base: &str,
    repo_root: &str,
    path: &str,
    context_lines: Option<usize>,
    head_ref: Option<&str>,
) -> Result<String, GitError> {
    let head = head_ref.unwrap_or("HEAD");
    let merge_base_ref = format!("{}...{}", base, head);
    let unified_arg = format!(
        "--unified={}",
        context_lines.unwrap_or(crate::DEFAULT_CONTEXT_LINES)
    );
    let mut args: Vec<&str> = match mode {
        "branch" => vec![
            "diff",
            &merge_base_ref,
            &unified_arg,
            "--no-color",
            "--no-ext-diff",
            "--",
        ],
        "unstaged" => vec!["diff", &unified_arg, "--no-color", "--no-ext-diff", "--"],
        "staged" => vec![
            "diff",
            "--staged",
            &unified_arg,
            "--no-color",
            "--no-ext-diff",
            "--",
        ],
        _ => return Err(invalid(format!("Unknown diff mode: {mode}"))),
    };
    args.push(path);

    let output = Command::new("git")
        .args(&args)
        .current_dir(repo_root)
        .output()
        .map_err(|e| spawn_error("Failed to run git diff for single file", e))?;

    let stdout = String::from_utf8_lossy(&output.stdout).to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).to_string();

    if !stderr.is_empty() && !output.status.success() {
        return Err(failed(format!("git diff failed for {path}"), &stderr));
    }

    Ok(stdout)
}

/// Append synthetic unified diffs for untracked text files to `combined`.
pub(crate) fn append_untracked_synthetic_diffs(
    repo_root: &str,
    combined: String,
) -> Result<String, GitError> {
    let untracked = untracked_files(repo_root)?;
    if untracked.is_empty() {
        return Ok(combined);
    }
    let mut combined = combined;
    for path in untracked {
        if let Ok(content) = std::fs::read_to_string(std::path::Path::new(repo_root).join(&path)) {
            combined.push_str(&synthetic_new_file_diff(&path, &content));
        }
    }
    Ok(combined)
}

/// List untracked files (excluding gitignored)
fn untracked_files(repo_root: &str) -> Result<Vec<String>, GitError> {
    let output = Command::new("git")
        .args(["ls-files", "--others", "--exclude-standard"])
        .current_dir(repo_root)
        .output()
        .map_err(|e| spawn_error("Failed to list untracked files", e))?;

    let stdout = String::from_utf8_lossy(&output.stdout);
    Ok(stdout
        .lines()
        .filter(|l| !l.is_empty())
        .map(String::from)
        .collect())
}

/// Build a unified diff for a new untracked file
fn synthetic_new_file_diff(path: &str, content: &str) -> String {
    let lines: Vec<&str> = content.lines().collect();
    let count = lines.len();
    let mut diff = String::new();
    diff.push_str(&format!("diff --git a/{path} b/{path}\n"));
    diff.push_str("new file mode 100644\n");
    diff.push_str("--- /dev/null\n");
    diff.push_str(&format!("+++ b/{path}\n"));
    diff.push_str(&format!("@@ -0,0 +1,{count} @@\n"));
    for line in &lines {
        diff.push_str(&format!("+{line}\n"));
    }
    diff
}

// ── Conflicts ──

/// List files with unresolved merge conflicts
pub(crate) fn unmerged_files(repo_root: &str) -> Result<Vec<String>, GitError> {
    let output = Command::new("git")
        .args(["diff", "--name-only", "--diff-filter=U"])
        .current_dir(repo_root)
        .output()
        .map_err(|e| spawn_error("Failed to list unmerged files", e))?;

    let stdout = String::from_utf8_lossy(&output.stdout);
    Ok(stdout
        .lines()
        .filter(|l| !l.is_empty())
        .map(String::from)
        .collect())
}

/// Check if a merge is currently in progress (MERGE_HEAD exists)
pub(crate) fn is_merge_in_progress(repo_root: &str) -> bool {
    // Use git rev-parse --git-dir to find the correct .git directory (handles worktrees)
    let output = Command::new("git")
        .args(["rev-parse", "--git-dir"])
        .current_dir(repo_root)
        .output();
    let git_dir = match output {
        Ok(out) if out.status.success() => String::from_utf8_lossy(&out.stdout).trim().to_string(),
        _ => return false,
    };

    // git_dir may be relative to repo_root
    let git_dir_path = if std::path::Path::new(&git_dir).is_absolute() {
        std::path::PathBuf::from(&git_dir)
    } else {
        std::path::Path::new(repo_root).join(&git_dir)
    };

    git_dir_path.join("MERGE_HEAD").exists()
}

/// Get a combined unified diff representing the full merge changeset.
///
/// Combines:
/// 1. Staged changes (resolved/auto-merged files) via `git diff --cached HEAD`
/// 2. Working-tree changes for each unmerged file via `git diff HEAD -- <file>`
///
/// This ensures the Conflicts view shows the complete picture — not just files
/// that still have conflict markers.
pub(crate) fn git_diff_conflicts(repo_root: &str) -> Result<String, GitError> {
    let mut combined = String::new();
    let unified_arg = format!("--unified={}", crate::DEFAULT_CONTEXT_LINES);

    // Part 1: staged changes (resolved and auto-merged files)
    let staged_output = Command::new("git")
        .args([
            "diff",
            "--cached",
            "HEAD",
            &unified_arg,
            "--no-color",
            "--no-ext-diff",
        ])
        .current_dir(repo_root)
        .output()
        .map_err(|e| spawn_error("Failed to run git diff --cached HEAD", e))?;

    let staged_stderr = String::from_utf8_lossy(&staged_output.stderr);
    if !staged_stderr.is_empty() && !staged_output.status.success() {
        return Err(failed("git diff --cached HEAD failed", &staged_stderr));
    }
    combined.push_str(&String::from_utf8_lossy(&staged_output.stdout));

    // Part 2: working-tree diff for each unmerged (conflict) file
    let unmerged = unmerged_files(repo_root)?;
    for file in &unmerged {
        let output = Command::new("git")
            .args([
                "diff",
                "HEAD",
                &unified_arg,
                "--no-color",
                "--no-ext-diff",
                "--",
                file,
            ])
            .current_dir(repo_root)
            .output()
            .map_err(|e| {
                spawn_error(
                    format!("Failed to run git diff HEAD for conflict file: {file}"),
                    e,
                )
            })?;

        let stderr = String::from_utf8_lossy(&output.stderr);
        if !stderr.is_empty() && !output.status.success() {
            return Err(failed(format!("git diff HEAD failed for {file}"), &stderr));
        }
        combined.push_str(&String::from_utf8_lossy(&output.stdout));
    }

    Ok(combined)
}

// ── Worktrees ──

/// List all git worktrees for the repo
pub(crate) fn list_worktrees(repo_root: &str) -> Result<Vec<Worktree>, GitError> {
    let output = Command::new("git")
        .args(["worktree", "list", "--porcelain"])
        .current_dir(repo_root)
        .output()
        .map_err(|e| spawn_error("Failed to list worktrees", e))?;

    if !output.status.success() {
        return Err(GitError::Failed {
            context: "git worktree list failed".into(),
            stderr: String::new(),
        });
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut worktrees = Vec::new();
    let mut current_path = String::new();
    let mut current_branch = String::new();
    let mut current_head = String::new();

    for line in stdout.lines() {
        if let Some(path) = line.strip_prefix("worktree ") {
            // Save previous entry
            if !current_path.is_empty() {
                worktrees.push(Worktree {
                    path: current_path.clone(),
                    branch: if current_branch.is_empty() {
                        "(detached)".to_string()
                    } else {
                        current_branch.clone()
                    },
                    head: current_head.clone(),
                });
            }
            current_path = path.to_string();
            current_branch.clear();
            current_head.clear();
        } else if let Some(branch) = line.strip_prefix("branch refs/heads/") {
            current_branch = branch.to_string();
        } else if let Some(oid) = line.strip_prefix("HEAD ") {
            current_head = oid.trim().to_string();
        } else if line == "detached" {
            current_branch = "(detached)".to_string();
        }
    }

    // Don't forget the last entry
    if !current_path.is_empty() {
        worktrees.push(Worktree {
            path: current_path,
            branch: if current_branch.is_empty() {
                "(detached)".to_string()
            } else {
                current_branch
            },
            head: current_head,
        });
    }

    Ok(worktrees)
}

// ── Staging ──

/// Stage a single file
pub(crate) fn git_stage_file(repo_root: &str, file_path: &str) -> Result<(), GitError> {
    let output = Command::new("git")
        .args(["add", "--", file_path])
        .current_dir(repo_root)
        .output()
        .map_err(|e| spawn_error("Failed to stage file", e))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(failed("git add failed", &stderr));
    }
    Ok(())
}

/// Unstage a single file
pub(crate) fn git_unstage_file(repo_root: &str, file_path: &str) -> Result<(), GitError> {
    let output = Command::new("git")
        .args(["reset", "HEAD", "--", file_path])
        .current_dir(repo_root)
        .output()
        .map_err(|e| spawn_error("Failed to unstage file", e))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(failed("git reset failed", &stderr));
    }
    Ok(())
}

/// At most `max` bytes of `s`, backed off to a char boundary.
fn byte_prefix(s: &str, max: usize) -> &str {
    let end = (0..=max.min(s.len()))
        .rev()
        .find(|&i| s.is_char_boundary(i))
        .unwrap_or(0);
    s.get(..end).unwrap_or_default()
}

/// Stage all files
pub(crate) fn git_stage_all(repo_root: &str) -> Result<(), GitError> {
    let output = Command::new("git")
        .args(["add", "-A"])
        .current_dir(repo_root)
        .output()
        .map_err(|e| spawn_error("Failed to stage all", e))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(failed("git add -A failed", &stderr));
    }
    Ok(())
}

/// Push current branch to remote, returning trimmed stderr output on success
pub(crate) fn git_push(repo_root: &str) -> Result<String, GitError> {
    let output = Command::new("git")
        .args(["push"])
        .current_dir(repo_root)
        .output_timed(crate::proc::GIT_FETCH_TIMEOUT)
        .map_err(|e| spawn_error("Failed to run git push", e))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(failed("git push failed", &stderr));
    }

    Ok(String::from_utf8_lossy(&output.stderr).trim().to_string())
}

/// Get raw diff output between two refs (e.g. "HEAD~1" and "HEAD")
pub(crate) fn git_diff_raw_range(
    from: &str,
    to: &str,
    repo_root: &str,
) -> Result<String, GitError> {
    let range = format!("{}..{}", from, to);
    let unified_arg = format!("--unified={}", crate::DEFAULT_CONTEXT_LINES);
    let output = Command::new("git")
        .args(["diff", &range, &unified_arg, "--no-color", "--no-ext-diff"])
        .current_dir(repo_root)
        .output()
        .map_err(|e| spawn_error("Failed to run git diff for range", e))?;

    let stdout = String::from_utf8_lossy(&output.stdout).to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).to_string();

    if !stderr.is_empty() && !output.status.success() {
        return Err(failed(format!("git diff {range} failed"), &stderr));
    }

    Ok(stdout)
}

/// Diff the working tree of `root` (a checked-out branch) against its merge
///
/// base with `base`. Includes committed changes plus staged/unstaged tracked
/// edits, so live edits in the checked-out branch surface immediately.
/// Read-only; never mutates the working tree.
pub(crate) fn git_diff_checkout_against_base(root: &str, base: &str) -> Result<String, GitError> {
    if base.starts_with('-') {
        return Err(invalid(format!("Invalid base branch: {base}")));
    }
    let merge_base_out = Command::new("git")
        .args(["merge-base", base, "HEAD"])
        .current_dir(root)
        .output()
        .map_err(|e| spawn_error("failed to run git merge-base", e))?;
    if !merge_base_out.status.success() {
        let stderr = String::from_utf8_lossy(&merge_base_out.stderr);
        return Err(failed("git merge-base failed", &stderr));
    }
    let merge_base = String::from_utf8_lossy(&merge_base_out.stdout)
        .trim()
        .to_string();

    let unified_arg = format!("--unified={}", crate::DEFAULT_CONTEXT_LINES);
    let output = Command::new("git")
        .args([
            "diff",
            &merge_base,
            &unified_arg,
            "--no-color",
            "--no-ext-diff",
        ])
        .current_dir(root)
        .output()
        .map_err(|e| spawn_error("failed to run git diff <merge-base>", e))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(failed("git diff failed", &stderr));
    }
    let stdout = String::from_utf8_lossy(&output.stdout).to_string();
    append_untracked_synthetic_diffs(root, stdout)
}

/// Get raw diff output between a base branch and a target branch using the
///
/// symmetric-difference range `base...branch` (everything on `branch` since
/// it diverged from `base`). Read-only; never mutates the working tree.
pub(crate) fn git_diff_against_branch(
    root: &str,
    base: &str,
    branch: &str,
) -> Result<String, GitError> {
    let spec = format!("{base}...{branch}");
    let output = Command::new("git")
        .args(["diff", "--no-color", "--no-ext-diff", &spec])
        .current_dir(root)
        .output()
        .map_err(|e| spawn_error("failed to run git diff <base>...<branch>", e))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(failed("git diff failed", &stderr));
    }
    Ok(String::from_utf8_lossy(&output.stdout).to_string())
}

/// Commit staged changes with the given message
pub(crate) fn git_commit(repo_root: &str, message: &str) -> Result<(), GitError> {
    let output = Command::new("git")
        .args(["commit", "-m", message])
        .current_dir(repo_root)
        .output()
        .map_err(|e| spawn_error("Failed to run git commit", e))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(failed("git commit failed", &stderr));
    }
    Ok(())
}

// ── History (commit log + commit diffs) ──

/// Get commit log for the branch (relative to base), skipping `skip` commits.
pub fn git_log_branch(
    base: &str,
    repo_root: &str,
    limit: usize,
    skip: usize,
) -> Result<Vec<CommitInfo>> {
    // If the ranged `git log` fails (e.g. unknown base ref), this falls back to an
    // unranged log — the caller gets full repo history instead of branch commits.
    let range = format!("{}..HEAD", base);
    let limit_str = format!("--max-count={}", limit);
    let skip_str = format!("--skip={}", skip);

    let output = Command::new("git")
        .args([
            "log",
            &range,
            &limit_str,
            &skip_str,
            LOG_FORMAT,
            "--shortstat",
        ])
        .current_dir(repo_root)
        .output()
        .context("Failed to run git log")?;

    if !output.status.success() {
        // Might be on a detached HEAD or base doesn't exist — try without range
        let output = Command::new("git")
            .args(["log", &limit_str, &skip_str, LOG_FORMAT, "--shortstat"])
            .current_dir(repo_root)
            .output()
            .context("Failed to run git log")?;

        return parse_git_log(&String::from_utf8_lossy(&output.stdout));
    }

    parse_git_log(&String::from_utf8_lossy(&output.stdout))
}

/// Get the most recent commits on HEAD, no range filter. Used when the user is
///
/// sitting on the base branch itself (`base..HEAD` is empty) but we still want
/// to show recent history in the file viewer's commit scroller.
/// Log commits in the range `from..to` (e.g. `main..feature`). Used to list a
/// branch's own commits even when that branch is NOT the checked-out HEAD of
/// `repo_root` — pass the branch ref as `to`. On failure (ref missing), falls
/// back to logging just `to` so the scroller still shows the branch history.
pub(crate) fn git_log_range(
    from: &str,
    to: &str,
    repo_root: &str,
    limit: usize,
    skip: usize,
) -> Result<Vec<CommitInfo>, GitError> {
    let range = format!("{}..{}", from, to);
    let limit_str = format!("--max-count={}", limit);
    let skip_str = format!("--skip={}", skip);

    let output = Command::new("git")
        .args([
            "log",
            &range,
            &limit_str,
            &skip_str,
            LOG_FORMAT,
            "--shortstat",
        ])
        .current_dir(repo_root)
        .output()
        .map_err(|e| spawn_error("Failed to run git log", e))?;

    if !output.status.success() {
        // `from` or `to` may not exist locally — fall back to logging `to` alone.
        let output = Command::new("git")
            .args(["log", to, &limit_str, &skip_str, LOG_FORMAT, "--shortstat"])
            .current_dir(repo_root)
            .output()
            .map_err(|e| spawn_error("Failed to run git log", e))?;
        if !output.status.success() {
            return Ok(Vec::new());
        }
        return parse_git_log(&String::from_utf8_lossy(&output.stdout))
            .map_err(|e| invalid(e.to_string()));
    }

    parse_git_log(&String::from_utf8_lossy(&output.stdout)).map_err(|e| invalid(e.to_string()))
}

pub(crate) fn git_log_head(repo_root: &str, limit: usize) -> Result<Vec<CommitInfo>, GitError> {
    let limit_str = format!("--max-count={}", limit);

    let output = Command::new("git")
        .args(["log", &limit_str, LOG_FORMAT, "--shortstat"])
        .current_dir(repo_root)
        .output()
        .map_err(|e| spawn_error("Failed to run git log", e))?;

    parse_git_log(&String::from_utf8_lossy(&output.stdout)).map_err(|e| invalid(e.to_string()))
}

/// The `--format` every commit-listing `git log` passes, so one parser reads them all.
const LOG_FORMAT: &str = "--format=%H\x1e%h\x1e%s\x1e%an\x1e%aI\x1e%ar\x1e%P";

/// Parse the output of `git log --format=... --shortstat`
///
/// The format string uses `\x1e` (ASCII record separator) as the field delimiter,
/// so each commit's metadata appears on one line regardless of subject content.
/// `--shortstat` output follows on the next line(s), still newline-separated.
fn parse_git_log(output: &str) -> Result<Vec<CommitInfo>> {
    let mut commits = Vec::new();
    let mut lines = output.lines().peekable();

    while let Some(line) = lines.next() {
        // Format lines are identified by the \x1e delimiter we injected
        if !line.contains('\x1e') {
            continue;
        }

        let parts: Vec<&str> = line.split('\x1e').collect();
        if parts.len() < 7 {
            continue;
        }

        let hash = parts[0].to_string();
        let short_hash = parts[1].to_string();
        let subject = parts[2].to_string();
        let author = parts[3].to_string();
        let date = parts[4].to_string();
        let relative_date = parts[5].to_string();
        let parents = parts[6];
        let is_merge = parents.split_whitespace().count() > 1;

        // Git separates the format line from its --shortstat with a blank line;
        // the stat itself is absent for empty commits and merges.
        while lines.next_if(|next| next.trim().is_empty()).is_some() {}
        let (file_count, adds, dels) = lines
            .next_if(|next| !next.contains('\x1e'))
            .map_or((0, 0, 0), parse_shortstat);

        commits.push(CommitInfo {
            hash,
            short_hash,
            subject,
            author,
            date,
            relative_date,
            file_count,
            adds,
            dels,
            is_merge,
            diffstat_known: true,
        });
    }

    Ok(commits)
}

/// Diffstat of the commits named in `shas`, keyed by full hash, as
/// `(files, additions, deletions)`.
///
/// For commit lists that came from somewhere other than `git log` (the PR
/// commits `gh` returns carry no stats). A sha missing from the object DB is
/// skipped rather than failing the batch, so a PR whose head was never fetched
/// yields an empty map; merges map to zeros, as `--shortstat` prints nothing
/// for them.
pub(crate) fn git_commit_shortstats(
    repo_root: &str,
    shas: &[&str],
) -> std::collections::HashMap<String, (usize, usize, usize)> {
    if shas.is_empty() {
        return std::collections::HashMap::new();
    }
    let output = Command::new("git")
        .args([
            "log",
            "--no-color",
            "--no-walk=unsorted",
            "--ignore-missing",
            LOG_FORMAT,
            "--shortstat",
        ])
        .args(shas)
        .current_dir(repo_root)
        .output();
    let Ok(output) = output else {
        return std::collections::HashMap::new();
    };
    if !output.status.success() {
        return std::collections::HashMap::new();
    }
    parse_git_log(&String::from_utf8_lossy(&output.stdout))
        .unwrap_or_default()
        .into_iter()
        .map(|c| (c.hash, (c.file_count, c.adds, c.dels)))
        .collect()
}

/// Full hashes of up to `limit` commits reachable from `head` that no
/// remote-tracking ref (and none of `pushed_refs`) contains.
///
/// "Pushed" means present on some remote, not on this branch's upstream: a
/// branch never pushed has no upstream, yet its commits may already be on
/// `origin` under another name. `pushed_refs` covers heads fetched outside
/// `refs/remotes`, such as a PR's `refs/er/pr/<N>/head`; one that does not
/// exist is ignored. Any failure yields an empty set, so a commit is shown as
/// unpushed only when git positively says so.
pub(crate) fn git_unpushed_shas(
    repo_root: &str,
    head: &str,
    pushed_refs: &[&str],
    limit: usize,
) -> std::collections::HashSet<String> {
    let limit_str = format!("--max-count={limit}");
    let output = Command::new("git")
        .args([
            "rev-list",
            "--ignore-missing",
            &limit_str,
            head,
            "--not",
            "--remotes",
        ])
        .args(pushed_refs)
        .current_dir(repo_root)
        .output();
    match output {
        Ok(o) if o.status.success() => String::from_utf8_lossy(&o.stdout)
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(str::to_string)
            .collect(),
        _ => std::collections::HashSet::new(),
    }
}

/// `(files, additions, deletions)` for the working-tree (unstaged) or index
/// (staged) diff. Cheap `--shortstat` call; all zeros on any failure.
pub(crate) fn diff_shortstat(repo_root: &str, staged: bool) -> (usize, usize, usize) {
    let mut args: Vec<&str> = vec!["diff", "--no-color", "--no-ext-diff", "--shortstat"];
    if staged {
        args.push("--cached");
    }
    let output = match std::process::Command::new("git")
        .args(&args)
        .current_dir(repo_root)
        .output()
    {
        Ok(o) if o.status.success() => o,
        _ => return (0, 0, 0),
    };
    let text = String::from_utf8_lossy(&output.stdout);
    let line = text.lines().last().unwrap_or("");
    parse_shortstat(line)
}

/// Parse a --shortstat line like " 3 files changed, 45 insertions(+), 12 deletions(-)"
fn parse_shortstat(line: &str) -> (usize, usize, usize) {
    let mut file_count = 0;
    let mut adds = 0;
    let mut dels = 0;

    let parts: Vec<&str> = line.split(',').collect();
    for part in parts {
        let trimmed = part.trim();
        let tokens: Vec<&str> = trimmed.split_whitespace().collect();
        if tokens.len() >= 2 {
            if let Ok(n) = tokens[0].parse::<usize>() {
                if trimmed.contains("file") {
                    file_count = n;
                } else if trimmed.contains("insertion") {
                    adds = n;
                } else if trimmed.contains("deletion") {
                    dels = n;
                }
            }
        }
    }

    (file_count, adds, dels)
}

/// Get the diff for a single commit, handling merge commits and root commits
pub(crate) fn git_diff_commit(hash: &str, repo_root: &str) -> Result<String, GitError> {
    // `hash` must be the full %H hash from CommitInfo.hash, never short_hash —
    // ambiguous short prefixes make git fail.
    let unified_arg = format!("--unified={}", crate::DEFAULT_CONTEXT_LINES);
    // Try diff against first parent
    let output = Command::new("git")
        .args([
            "diff",
            &format!("{}^..{}", hash, hash),
            &unified_arg,
            "--no-color",
            "--no-ext-diff",
        ])
        .current_dir(repo_root)
        .output()
        .map_err(|e| spawn_error("Failed to run git diff for commit", e))?;

    if output.status.success() {
        return Ok(String::from_utf8_lossy(&output.stdout).to_string());
    }

    // Fallback: might be the initial commit (no parent) — use diff-tree --root
    let output = Command::new("git")
        .args([
            "diff-tree",
            "-p",
            "--root",
            &unified_arg,
            "--no-color",
            "--no-ext-diff",
            hash,
        ])
        .current_dir(repo_root)
        .output()
        .map_err(|e| spawn_error("Failed to run git diff-tree for root commit", e))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(failed(format!("git diff-tree failed for {hash}"), &stderr));
    }

    Ok(String::from_utf8_lossy(&output.stdout).to_string())
}

// ── Watched Files ──

/// A git-ignored file opted into visibility via the config's `[watched]` globs
#[derive(Debug, Clone)]
pub struct WatchedFile {
    pub path: String,
    pub modified: SystemTime,
    pub size: u64,
}

/// Join a watched-file relative path onto a root directory, rejecting paths
/// that would escape it (absolute paths or `..` components). `rel_path` comes
/// from user-configured `[watched]` glob patterns, so it is not
/// trusted to stay inside the repository.
fn join_within(root: &str, rel_path: &str) -> Result<std::path::PathBuf> {
    use std::path::Component;
    let rel = Path::new(rel_path);
    if rel.is_absolute()
        || rel
            .components()
            .any(|c| matches!(c, Component::ParentDir | Component::Prefix(_)))
    {
        anyhow::bail!("Watched file path escapes its root: {rel_path}");
    }
    Ok(Path::new(root).join(rel))
}

/// Discover watched files matching glob patterns relative to repo root
pub fn discover_watched_files(repo_root: &str, patterns: &[String]) -> Result<Vec<WatchedFile>> {
    let mut files = Vec::new();
    for pattern in patterns {
        // Normalize patterns so they match files recursively:
        // - "dir/**" → "dir/**/*" (glob's ** alone yields directories)
        // - "dir/*"  → "dir/**/*" (user likely wants all files under dir)
        let normalized = if pattern.ends_with("/**") {
            format!("{}/*", pattern)
        } else if pattern.ends_with("/*") {
            format!("{}*/*", pattern) // dir/* → dir/**/*
        } else if pattern.ends_with("**") {
            format!("{}/*", pattern)
        } else {
            pattern.clone()
        };
        let full_pattern = format!("{}/{}", repo_root, normalized);
        let entries = glob::glob(&full_pattern)
            .with_context(|| format!("Invalid glob pattern: {}", pattern))?;
        for entry in entries {
            let path = match entry {
                Ok(p) => p,
                Err(_) => continue,
            };
            if path.is_file() {
                // Only include files inside the repo — a pattern containing
                // `..` would otherwise expand to paths outside the root.
                let rel_path = match path.strip_prefix(repo_root) {
                    Ok(p)
                        if !p
                            .components()
                            .any(|c| matches!(c, std::path::Component::ParentDir)) =>
                    {
                        p.to_string_lossy().to_string()
                    }
                    _ => continue,
                };
                let metadata = match std::fs::metadata(&path) {
                    Ok(m) => m,
                    Err(_) => continue,
                };
                let modified = metadata.modified().unwrap_or(SystemTime::UNIX_EPOCH);
                let size = metadata.len();
                files.push(WatchedFile {
                    path: rel_path,
                    modified,
                    size,
                });
            }
        }
    }
    // Sort by modification time (most recent first)
    files.sort_by_key(|f| std::cmp::Reverse(f.modified));
    Ok(files)
}

/// Return the subset of `paths` that git treats as ignored, resolved in a single
///
/// `git check-ignore -z --stdin` call rather than one subprocess per path (the
/// former `verify_gitignored` spawned one `git` per watched file — ~15ms each, so
/// a dozen watched files cost ~200ms on every tab open).
///
/// `-z` makes both stdin and stdout NUL-delimited and disables path quoting, so
/// echoed paths match the inputs verbatim (no `core.quotePath` escaping on
/// non-ASCII paths). A spawn or I/O failure yields an empty set — i.e. "nothing
/// ignored" — matching the conservative fallback of the former per-path check.
pub(crate) fn gitignored_paths(
    repo_root: &str,
    paths: &[String],
) -> std::collections::HashSet<String> {
    use std::collections::HashSet;
    use std::io::Write;
    use std::process::Stdio;

    if paths.is_empty() {
        return HashSet::new();
    }
    let mut child = match Command::new("git")
        .args(["check-ignore", "-z", "--stdin"])
        .current_dir(repo_root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(c) => c,
        Err(_) => return HashSet::new(),
    };
    // Watched-file lists are tiny (well under the pipe buffer), so writing all
    // input before draining stdout can't deadlock. Dropping stdin signals EOF.
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(paths.join("\0").as_bytes());
    }
    let Ok(output) = child.wait_with_output() else {
        return HashSet::new();
    };
    String::from_utf8_lossy(&output.stdout)
        .split('\0')
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .collect()
}

/// Save a snapshot of a watched file for later diffing.
///
/// `snapshots_dir` is the absolute path to the snapshots directory (e.g. from
/// `tab.er_root.snapshots_dir()`).
pub fn save_snapshot(repo_root: &str, rel_path: &str, snapshots_dir: &str) -> Result<()> {
    let src = join_within(repo_root, rel_path)?;
    let dst = join_within(snapshots_dir, rel_path)?;
    if let Some(parent) = dst.parent() {
        std::fs::create_dir_all(parent)?;
    }
    // Copy via tmp + rename so a crash mid-copy can't leave a truncated
    // snapshot that would later produce a misleading diff. The temporary
    // carries the pid and a counter: two saves of one file must not share it.
    let tmp = snapshot_tmp_path(&dst);
    std::fs::copy(src, &tmp)?;
    if let Err(error) = std::fs::rename(&tmp, dst) {
        let _ = std::fs::remove_file(&tmp);
        return Err(error.into());
    }
    Ok(())
}

/// `<file>.tmp-snapshot.<pid>.<counter>` beside the destination.
fn snapshot_tmp_path(dst: &std::path::Path) -> std::path::PathBuf {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let nth = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let name = dst
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("snapshot");
    dst.with_file_name(format!("{name}.tmp-snapshot.{}.{nth}", std::process::id()))
}

/// Read the content of a watched file, returning None if binary
pub fn read_watched_file_content(repo_root: &str, rel_path: &str) -> Result<Option<String>> {
    let full_path = join_within(repo_root, rel_path)?;
    let bytes = std::fs::read(&full_path)
        .with_context(|| format!("Failed to read watched file: {}", rel_path))?;

    // Check for binary content (null bytes in first 8KB)
    let check_len = bytes.len().min(8192);
    if bytes[..check_len].contains(&0) {
        return Ok(None);
    }

    String::from_utf8(bytes)
        .map(Some)
        .map_err(|_| anyhow::anyhow!("Watched file is not valid UTF-8: {}", rel_path))
}

/// Delete a watched file. The path must stay inside the repo once links are
/// resolved, so a symlinked directory cannot carry the delete outside it.
pub fn delete_watched_file(repo_root: &str, rel_path: &str) -> Result<()> {
    let path = join_within(repo_root, rel_path)?;
    let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
        anyhow::bail!("Watched file path names no file: {rel_path}");
    };
    let root = std::fs::canonicalize(repo_root)?;
    let parent = std::fs::canonicalize(parent)?;
    if !parent.starts_with(&root) {
        anyhow::bail!("Watched file path escapes its root: {rel_path}");
    }
    std::fs::remove_file(parent.join(name))?;
    Ok(())
}

/// Diff a watched file against its snapshot, saving a snapshot when there
/// is none yet and answering `None` for it.
///
/// `snapshots_dir` is the absolute path to the snapshots directory (e.g. from
/// `tab.er_root.snapshots_dir()`).
pub(crate) fn diff_watched_file_snapshot(
    repo_root: &str,
    rel_path: &str,
    snapshots_dir: &str,
) -> Result<Option<String>, GitError> {
    let diff = read_watched_snapshot_diff(repo_root, rel_path, snapshots_dir)?;
    if diff.is_none() {
        save_snapshot(repo_root, rel_path, snapshots_dir).map_err(|e| invalid(e.to_string()))?;
    }
    Ok(diff)
}

/// Diff a watched file against its snapshot using `git diff --no-index`.
/// Writes nothing: with no snapshot yet it answers `None`.
pub fn read_watched_snapshot_diff(
    repo_root: &str,
    rel_path: &str,
    snapshots_dir: &str,
) -> Result<Option<String>, GitError> {
    let current_path = join_within(repo_root, rel_path).map_err(|e| invalid(e.to_string()))?;
    let snapshot_path = join_within(snapshots_dir, rel_path).map_err(|e| invalid(e.to_string()))?;
    if !snapshot_path.exists() {
        return Ok(None);
    }

    let unified_arg = format!("--unified={}", crate::DEFAULT_CONTEXT_LINES);
    let output = Command::new("git")
        .args([
            "diff",
            "--no-index",
            &unified_arg,
            "--no-color",
            "--no-ext-diff",
        ])
        .arg(&snapshot_path)
        .arg(&current_path)
        .current_dir(repo_root)
        .output()
        .map_err(|e| spawn_error("Failed to run git diff --no-index", e))?;

    let raw = String::from_utf8_lossy(&output.stdout).to_string();
    if raw.is_empty() {
        return Ok(Some(String::new())); // No changes since snapshot
    }

    Ok(Some(raw))
}

/// Resolve a retained file version without reading its contents.
pub(crate) fn git_blob_oid(root: &str, spec: &str) -> Result<String, GitError> {
    let output = crate::proc::run_with_bounded_stdout(
        Command::new("git")
            .current_dir(root)
            .args(["rev-parse", "--verify", spec]),
        std::time::Duration::from_secs(5),
        128,
    )
    .map_err(|e| spawn_error("", e))?;
    if !output.status.success() {
        return Err(GitError::Failed {
            context: "Document source could not be resolved".into(),
            stderr: String::new(),
        });
    }
    String::from_utf8(output.stdout)
        .map(|s| s.trim().to_string())
        .map_err(|e| invalid(e.to_string()))
}

/// Read a Git blob without buffering beyond the caller's content limit.
pub(crate) fn git_read_blob(root: &str, spec: &str, max_bytes: usize) -> Result<Vec<u8>, GitError> {
    let output = crate::proc::run_with_bounded_stdout(
        Command::new("git")
            .current_dir(root)
            .args(["cat-file", "blob", spec]),
        std::time::Duration::from_secs(5),
        max_bytes,
    )
    .map_err(|e| spawn_error("", e))?;
    if !output.status.success() {
        return Err(GitError::Failed {
            context: "Document source could not be read".into(),
            stderr: String::new(),
        });
    }
    Ok(output.stdout)
}

/// Which of `paths` exist as files at `rev`. One `git ls-tree` for all of
/// them; a path that is absent is simply not listed.
pub(crate) fn git_paths_present_at(
    root: &str,
    rev: &str,
    paths: &[String],
) -> Result<Vec<String>, GitError> {
    if rev.is_empty() || rev.starts_with('-') {
        return Err(invalid(format!("Invalid revision: {rev}")));
    }
    if paths.is_empty() {
        return Ok(Vec::new());
    }
    let output = crate::proc::run_with_bounded_stdout(
        Command::new("git")
            .current_dir(root)
            .args([
                "-c",
                "core.quotePath=false",
                "ls-tree",
                "--name-only",
                rev,
                "--",
            ])
            .args(paths),
        std::time::Duration::from_secs(5),
        64 * 1024,
    )
    .map_err(|e| spawn_error("", e))?;
    if !output.status.success() {
        return Err(GitError::Failed {
            context: "Revision could not be listed".into(),
            stderr: String::new(),
        });
    }
    Ok(String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(str::to_string)
        .collect())
}

/// Read a configured remote's URL, trimmed.
pub(crate) fn git_remote_url(root: &str, name: &str) -> Result<String, GitError> {
    let output = Command::new("git")
        .args(["remote", "get-url", name])
        .current_dir(root)
        .output()
        .map_err(|e| spawn_error("Failed to get git remote URL", e))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(failed("Failed to get git remote URL", &stderr));
    }

    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

/// Resolve a revision to its oid; `None` when it does not resolve.
pub(crate) fn git_rev_parse_verify(root: &str, rev: &str) -> Result<Option<String>, GitError> {
    let output = Command::new("git")
        .args(["rev-parse", "--verify", rev])
        .current_dir(root)
        .output()
        .map_err(|e| spawn_error("Failed to run git rev-parse", e))?;

    if !output.status.success() {
        return Ok(None);
    }
    let oid = String::from_utf8_lossy(&output.stdout).trim().to_string();
    Ok((!oid.is_empty()).then_some(oid))
}

/// Run `git fetch` with the given arguments under the fetch timeout.
pub(crate) fn git_fetch(root: &str, args: &[&str]) -> Result<(), GitError> {
    let output = Command::new("git")
        .arg("fetch")
        .args(args)
        .current_dir(root)
        .output_timed(crate::proc::GIT_FETCH_TIMEOUT)
        .map_err(|e| spawn_error("Failed to run git fetch", e))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(failed("git fetch failed", &stderr));
    }
    Ok(())
}

/// Point a ref at a commit.
pub(crate) fn git_update_ref(root: &str, name: &str, target: &str) -> Result<(), GitError> {
    let output = Command::new("git")
        .args(["update-ref", name, target])
        .current_dir(root)
        .output()
        .map_err(|e| spawn_error("Failed to run git update-ref", e))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(failed("git update-ref failed", &stderr));
    }
    Ok(())
}

/// Diff two revisions with the shared context width.
pub(crate) fn git_diff_revs(root: &str, revs: &[&str]) -> Result<String, GitError> {
    let unified_arg = format!("--unified={}", crate::DEFAULT_CONTEXT_LINES);
    let output = Command::new("git")
        .arg("diff")
        .args(revs)
        .args([&unified_arg, "--no-color", "--no-ext-diff"])
        .current_dir(root)
        .output()
        .map_err(|e| spawn_error("Failed to run git diff", e))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(failed("git diff failed", &stderr));
    }
    Ok(String::from_utf8_lossy(&output.stdout).to_string())
}

/// Clone a remote without a checkout, under the fetch timeout.
pub(crate) fn git_shallow_clone(url: &str, dest: &str) -> Result<(), GitError> {
    let output = Command::new("git")
        .args([
            "clone",
            "--depth=1",
            "--no-checkout",
            "--filter=blob:none",
            url,
            dest,
        ])
        .output_timed(crate::proc::GIT_FETCH_TIMEOUT)
        .map_err(|e| spawn_error("Failed to run git clone", e))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(failed("git clone failed", &stderr));
    }
    Ok(())
}

/// Whether a ref resolves, from `show-ref --verify --quiet`.
pub(crate) fn git_show_ref_verify(root: &str, refname: &str) -> Result<bool, GitError> {
    let output = Command::new("git")
        .args(["show-ref", "--verify", "--quiet", refname])
        .current_dir(root)
        .output()
        .map_err(|e| spawn_error("", e))?;
    Ok(output.status.success())
}

/// The checked-out branch from `branch --show-current` (empty on a detached HEAD).
pub(crate) fn git_current_branch_show(root: &str) -> Result<String, GitError> {
    let output = Command::new("git")
        .args(["branch", "--show-current"])
        .current_dir(root)
        .output()
        .map_err(|e| spawn_error("git branch --show-current failed", e))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(failed("git branch --show-current failed", &stderr));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

/// One `for-each-ref` query, optionally sorted.
pub(crate) fn git_for_each_ref(
    root: &str,
    format: &str,
    sort: Option<&str>,
    pattern: &str,
) -> Result<String, GitError> {
    let sort_arg = sort.map(|s| format!("--sort={s}"));
    let format_arg = format!("--format={format}");
    let mut args = vec!["for-each-ref"];
    if let Some(sort_arg) = sort_arg.as_deref() {
        args.push(sort_arg);
    }
    args.push(&format_arg);
    args.push(pattern);

    let output = Command::new("git")
        .args(&args)
        .current_dir(root)
        .output()
        .map_err(|e| spawn_error("git for-each-ref failed", e))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(failed("git for-each-ref failed", &stderr));
    }
    Ok(String::from_utf8_lossy(&output.stdout).to_string())
}

/// Ask a remote for one ref's oid under the fetch timeout.
pub(crate) fn git_ls_remote(root: &str, remote: &str, refname: &str) -> Result<String, GitError> {
    let output = Command::new("git")
        .args(["ls-remote", remote, refname])
        .current_dir(root)
        .output_timed(crate::proc::GIT_FETCH_TIMEOUT)
        .map_err(|e| spawn_error("git ls-remote failed", e))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(failed("git ls-remote failed", &stderr));
    }
    Ok(String::from_utf8_lossy(&output.stdout).to_string())
}

/// The local config entries matching a regexp, one line per match.
pub(crate) fn git_config_get_regexp(root: &str, pattern: &str) -> Result<String, GitError> {
    let output = Command::new("git")
        .args(["config", "--local", "--get-regexp", pattern])
        .current_dir(root)
        .output()
        .map_err(|e| spawn_error("git config --local --get-regexp failed", e))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(failed("git config --local --get-regexp failed", &stderr));
    }
    Ok(String::from_utf8_lossy(&output.stdout).to_string())
}

/// Commit count between two revs, without lazy-fetching in a partial clone.
pub(crate) fn git_rev_list_count(root: &str, range: &str) -> Result<String, GitError> {
    let output = Command::new("git")
        .args(["rev-list", "--count", range])
        .env("GIT_NO_LAZY_FETCH", "1")
        .current_dir(root)
        .output()
        .map_err(|e| spawn_error("git rev-list --count failed", e))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(failed("git rev-list --count failed", &stderr));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

/// Local branches merged into `base`, bare names.
pub(crate) fn git_branch_merged(root: &str, base: &str) -> Result<String, GitError> {
    let output = Command::new("git")
        .args(["branch", "--merged", base, "--format=%(refname:short)"])
        .current_dir(root)
        .output()
        .map_err(|e| spawn_error("git branch --merged failed", e))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(failed("git branch --merged failed", &stderr));
    }
    Ok(String::from_utf8_lossy(&output.stdout).to_string())
}

/// Write the `ER_DEBUG` log. A fixed name in a shared temp directory invites a
/// planted symlink, so the file is created 0600 and never follows a symlink at
/// the path. `mode` applies only on create, so on Unix the opened file is also
/// checked: a file that is not a regular file of ours with one link is left
/// alone, and a log of ours with group or other bits is tightened to 0600
/// before the old contents are dropped. Any failure is ignored, as before.
fn write_debug_log(path: &Path, contents: &str) {
    use std::io::Write;
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create(true);
    #[cfg(not(unix))]
    opts.truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600).custom_flags(libc::O_NOFOLLOW);
    }
    let Ok(mut f) = opts.open(path) else { return };
    #[cfg(unix)]
    if !debug_log_is_ours(&f) {
        return;
    }
    let _ = f.write_all(contents.as_bytes());
}

/// Check the open file, not the path, so nothing can be swapped in between.
/// Truncates only once the file is ours, which is why the open does not.
#[cfg(unix)]
fn debug_log_is_ours(f: &std::fs::File) -> bool {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    let Ok(meta) = f.metadata() else { return false };
    // SAFETY: geteuid has no preconditions and cannot fail.
    let euid = unsafe { libc::geteuid() };
    if !meta.is_file() || meta.uid() != euid || meta.nlink() != 1 {
        return false;
    }
    if meta.mode() & 0o077 != 0
        && f.set_permissions(std::fs::Permissions::from_mode(0o600))
            .is_err()
    {
        return false;
    }
    f.set_len(0).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn debug_log_does_not_follow_a_symlink() {
        let dir = tempfile::tempdir().unwrap();
        let victim = dir.path().join("victim");
        std::fs::write(&victim, "keep").unwrap();
        let log = dir.path().join("er_debug.log");
        std::os::unix::fs::symlink(&victim, &log).unwrap();
        write_debug_log(&log, "overwritten");
        assert_eq!(std::fs::read_to_string(&victim).unwrap(), "keep");
    }

    #[cfg(unix)]
    #[test]
    fn debug_log_is_written_private() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("er_debug.log");
        write_debug_log(&log, "one");
        write_debug_log(&log, "two");
        assert_eq!(std::fs::read_to_string(&log).unwrap(), "two");
        let mode = std::fs::metadata(&log).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    #[cfg(unix)]
    #[test]
    fn debug_log_of_ours_with_open_mode_is_tightened() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("er_debug.log");
        std::fs::write(&log, "old log from an older er").unwrap();
        std::fs::set_permissions(&log, std::fs::Permissions::from_mode(0o644)).unwrap();
        write_debug_log(&log, "new");
        assert_eq!(std::fs::read_to_string(&log).unwrap(), "new");
        let mode = std::fs::metadata(&log).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    #[cfg(unix)]
    #[test]
    fn debug_log_is_not_written_through_a_hardlink() {
        let dir = tempfile::tempdir().unwrap();
        let victim = dir.path().join("victim");
        std::fs::write(&victim, "keep").unwrap();
        let log = dir.path().join("er_debug.log");
        std::fs::hard_link(&victim, &log).unwrap();
        write_debug_log(&log, "overwritten");
        assert_eq!(std::fs::read_to_string(&victim).unwrap(), "keep");
    }

    /// Needs root to hand a file to another uid; CI runs non-root, so it is
    /// skipped there.
    #[cfg(unix)]
    #[test]
    fn debug_log_owned_by_another_user_is_not_written() {
        use std::os::unix::fs::PermissionsExt;
        // SAFETY: geteuid has no preconditions and cannot fail.
        if unsafe { libc::geteuid() } != 0 {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("er_debug.log");
        std::fs::write(&log, "theirs").unwrap();
        std::fs::set_permissions(&log, std::fs::Permissions::from_mode(0o666)).unwrap();
        std::os::unix::fs::chown(&log, Some(12345), Some(12345)).unwrap();
        write_debug_log(&log, "overwritten");
        assert_eq!(std::fs::read_to_string(&log).unwrap(), "theirs");
    }

    #[test]
    fn byte_prefix_backs_off_to_a_char_boundary() {
        // "é" is two bytes, so byte 2 falls inside the first one.
        assert_eq!(byte_prefix("aéé", 2), "a");
        assert_eq!(byte_prefix("aéé", 3), "aé");
        assert_eq!(byte_prefix("aéé", 200), "aéé");
    }

    /// The read-only diff saves no snapshot, where the port's read saves one.
    #[test]
    fn a_snapshot_read_writes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_string_lossy().into_owned();
        let snapshots = dir.path().join("snapshots");
        let snapshots = snapshots.to_string_lossy().into_owned();
        std::fs::write(dir.path().join("a.env"), "A=1\n").unwrap();
        let read = read_watched_snapshot_diff(&root, "a.env", &snapshots).unwrap();
        assert_eq!(read, None);
        assert!(
            !dir.path().join("snapshots/a.env").exists(),
            "the read saved"
        );
        assert_eq!(
            diff_watched_file_snapshot(&root, "a.env", &snapshots).unwrap(),
            None
        );
        assert!(dir.path().join("snapshots/a.env").exists());
    }

    // ── FileStatus::symbol ──

    #[test]
    fn file_status_symbol_added() {
        assert_eq!(FileStatus::Added.symbol(), "+");
    }

    #[test]
    fn file_status_symbol_modified() {
        assert_eq!(FileStatus::Modified.symbol(), "~");
    }

    #[test]
    fn file_status_symbol_deleted() {
        assert_eq!(FileStatus::Deleted.symbol(), "-");
    }

    #[test]
    fn file_status_symbol_renamed() {
        assert_eq!(FileStatus::Renamed("old.rs".to_string()).symbol(), "R");
    }

    #[test]
    fn file_status_symbol_copied() {
        assert_eq!(FileStatus::Copied("old.rs".to_string()).symbol(), "C");
    }

    #[test]
    fn file_status_symbol_unmerged() {
        assert_eq!(FileStatus::Unmerged.symbol(), "!");
    }

    // ── upstream branch name extraction (detect_base_branch) ──

    #[test]
    fn upstream_strip_simple_branch() {
        // "origin/main" → strip remote prefix → "main"
        let upstream = "origin/main";
        let branch = upstream
            .split_once('/')
            .map_or(upstream, |(_, branch)| branch);
        assert_eq!(branch, "main");
    }

    #[test]
    fn upstream_strip_slashed_branch() {
        // "origin/stack/foo-bar" → strip remote prefix → "stack/foo-bar"
        // This must match current branch "stack/foo-bar" to skip upstream detection
        let upstream = "origin/stack/foo-bar";
        let branch = upstream
            .split_once('/')
            .map_or(upstream, |(_, branch)| branch);
        assert_eq!(branch, "stack/foo-bar");
    }

    #[test]
    fn upstream_strip_deeply_nested_branch() {
        let upstream = "origin/user/feature/sub-task";
        let branch = upstream
            .split_once('/')
            .map_or(upstream, |(_, branch)| branch);
        assert_eq!(branch, "user/feature/sub-task");
    }

    #[test]
    fn detect_base_branch_in_uses_stripped_upstream() {
        // Integration test through the REAL detect_base_branch_in: a slashed
        // upstream ("origin/stack/foo-bar") must come back stripped.
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::process::Command::new("git")
            .args(["init", "-b", "feature"])
            .current_dir(root)
            .output()
            .unwrap();
        std::fs::write(root.join("f.txt"), "x\n").unwrap();
        std::process::Command::new("git")
            .args(["add", "f.txt"])
            .current_dir(root)
            .output()
            .unwrap();
        std::process::Command::new("git")
            .args(["commit", "-m", "init", "--no-gpg-sign"])
            .env("GIT_AUTHOR_NAME", "t")
            .env("GIT_AUTHOR_EMAIL", "t@t.com")
            .env("GIT_COMMITTER_NAME", "t")
            .env("GIT_COMMITTER_EMAIL", "t@t.com")
            .current_dir(root)
            .output()
            .unwrap();
        // The stripped short name must resolve as a revision for the strip path to
        // win (production requires it), so create the local branch too.
        std::process::Command::new("git")
            .args(["branch", "stack/foo-bar", "HEAD"])
            .current_dir(root)
            .output()
            .unwrap();
        // Real remote (provides the fetch refspec) + remote-tracking ref + upstream
        // config so `@{upstream}` resolves to origin/stack/foo-bar.
        std::process::Command::new("git")
            .args(["remote", "add", "origin", "git@github.com:x/y.git"])
            .current_dir(root)
            .output()
            .unwrap();
        std::process::Command::new("git")
            .args(["update-ref", "refs/remotes/origin/stack/foo-bar", "HEAD"])
            .current_dir(root)
            .output()
            .unwrap();
        std::process::Command::new("git")
            .args(["config", "branch.feature.remote", "origin"])
            .current_dir(root)
            .output()
            .unwrap();
        std::process::Command::new("git")
            .args(["config", "branch.feature.merge", "refs/heads/stack/foo-bar"])
            .current_dir(root)
            .output()
            .unwrap();

        let base = detect_base_branch_in(root.to_str().unwrap()).unwrap();
        assert_eq!(base, "stack/foo-bar");
    }

    /// A throwaway repo checked out on `branch`, carrying the given extra local
    /// branches and remote-tracking refs, all pointing at one commit.
    fn repo_with_refs(branch: &str, heads: &[&str], remotes: &[&str]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let git = |args: &[&str]| {
            let out = std::process::Command::new("git")
                .args(args)
                .current_dir(root)
                .env("GIT_AUTHOR_NAME", "t")
                .env("GIT_AUTHOR_EMAIL", "t@t.com")
                .env("GIT_COMMITTER_NAME", "t")
                .env("GIT_COMMITTER_EMAIL", "t@t.com")
                .output()
                .unwrap();
            assert!(out.status.success(), "git {args:?} failed");
        };
        git(&["init", "-b", branch, "--quiet"]);
        std::fs::write(root.join("f.txt"), "x\n").unwrap();
        git(&["add", "f.txt"]);
        git(&["commit", "-m", "init", "--no-gpg-sign"]);
        for head in heads {
            git(&["branch", head, "HEAD"]);
        }
        for remote in remotes {
            git(&["update-ref", &format!("refs/remotes/{remote}"), "HEAD"]);
        }
        dir
    }

    #[test]
    fn detect_base_branch_prefers_main_over_master() {
        let dir = repo_with_refs("feature", &["master", "main"], &[]);
        assert_eq!(
            detect_base_branch_in(dir.path().to_str().unwrap()).unwrap(),
            "main"
        );
    }

    #[test]
    fn detect_base_branch_skips_the_checked_out_branch() {
        // Checked out on `main` with only `develop` alongside: the answer must
        // not be `main`, because the branch being viewed is never its own base.
        let dir = repo_with_refs("main", &["develop"], &[]);
        assert_eq!(
            detect_base_branch_in(dir.path().to_str().unwrap()).unwrap(),
            "develop"
        );
    }

    #[test]
    fn detect_base_branch_falls_back_to_the_remote_tracking_branch() {
        let dir = repo_with_refs("feature", &[], &["origin/main"]);
        assert_eq!(
            detect_base_branch_in(dir.path().to_str().unwrap()).unwrap(),
            "origin/main"
        );
    }

    #[test]
    fn detect_base_branch_returns_main_when_nothing_matches() {
        // The documented last resort: no candidate branch of any kind exists.
        let dir = repo_with_refs("feature", &[], &[]);
        assert_eq!(
            detect_base_branch_in(dir.path().to_str().unwrap()).unwrap(),
            "main"
        );
    }

    /// Commit `content` to `file` in `root` and return the new full hash.
    fn commit_file(root: &std::path::Path, file: &str, content: &str) -> String {
        let git = |args: &[&str]| {
            let out = std::process::Command::new("git")
                .args(args)
                .current_dir(root)
                .env("GIT_AUTHOR_NAME", "t")
                .env("GIT_AUTHOR_EMAIL", "t@t.com")
                .env("GIT_COMMITTER_NAME", "t")
                .env("GIT_COMMITTER_EMAIL", "t@t.com")
                .output()
                .unwrap();
            assert!(out.status.success(), "git {args:?} failed");
            String::from_utf8_lossy(&out.stdout).trim().to_string()
        };
        std::fs::write(root.join(file), content).unwrap();
        git(&["add", file]);
        git(&["commit", "-m", file, "--no-gpg-sign", "--quiet"]);
        git(&["rev-parse", "HEAD"])
    }

    #[test]
    fn unpushed_shas_are_the_commits_no_remote_ref_contains() {
        let dir = repo_with_refs("feature", &[], &["origin/feature"]);
        let root = dir.path();
        let local = commit_file(root, "g.txt", "y\n");
        let unpushed = git_unpushed_shas(root.to_str().unwrap(), "HEAD", &[], 10);
        assert_eq!(unpushed, std::collections::HashSet::from([local]));
    }

    #[test]
    fn unpushed_shas_treat_an_extra_pushed_ref_as_pushed_and_ignore_a_missing_one() {
        let dir = repo_with_refs("feature", &[], &[]);
        let root = dir.path();
        let tip = commit_file(root, "g.txt", "y\n");
        let root_str = root.to_str().unwrap();
        // No remotes at all: everything on the branch is unpushed.
        assert_eq!(git_unpushed_shas(root_str, "HEAD", &[], 10).len(), 2);
        // A PR head fetched outside refs/remotes counts as pushed.
        std::process::Command::new("git")
            .args(["update-ref", "refs/er/pr/7/head", &tip])
            .current_dir(root)
            .output()
            .unwrap();
        assert!(git_unpushed_shas(root_str, "HEAD", &["refs/er/pr/7/head"], 10).is_empty());
        assert_eq!(
            git_unpushed_shas(root_str, "HEAD", &["refs/er/pr/8/head"], 10).len(),
            2
        );
    }

    #[test]
    fn commit_shortstats_reads_named_commits_and_skips_unknown_ones() {
        let dir = repo_with_refs("feature", &[], &[]);
        let root = dir.path();
        let sha = commit_file(root, "g.txt", "a\nb\nc\n");
        let missing = "0123456789abcdef0123456789abcdef01234567";
        let stats = git_commit_shortstats(root.to_str().unwrap(), &[sha.as_str(), missing]);
        assert_eq!(stats.len(), 1);
        assert_eq!(stats.get(&sha), Some(&(1, 3, 0)));
    }

    #[test]
    fn diff_shortstat_counts_files_and_lines() {
        let dir = repo_with_refs("feature", &[], &[]);
        let root = dir.path();
        std::fs::write(root.join("f.txt"), "x\ny\n").unwrap();
        assert_eq!(diff_shortstat(root.to_str().unwrap(), false), (1, 1, 0));
        assert_eq!(diff_shortstat(root.to_str().unwrap(), true), (0, 0, 0));
    }

    // ── parse_shortstat ──

    #[test]
    fn parse_shortstat_typical_output() {
        let (files, adds, dels) =
            parse_shortstat(" 3 files changed, 45 insertions(+), 12 deletions(-)");
        assert_eq!(files, 3);
        assert_eq!(adds, 45);
        assert_eq!(dels, 12);
    }

    #[test]
    fn parse_shortstat_only_insertions() {
        let (files, adds, dels) = parse_shortstat(" 1 file changed, 10 insertions(+)");
        assert_eq!(files, 1);
        assert_eq!(adds, 10);
        assert_eq!(dels, 0);
    }

    #[test]
    fn parse_shortstat_only_deletions() {
        let (files, adds, dels) = parse_shortstat(" 2 files changed, 5 deletions(-)");
        assert_eq!(files, 2);
        assert_eq!(adds, 0);
        assert_eq!(dels, 5);
    }

    #[test]
    fn parse_shortstat_empty_returns_zeros() {
        let (files, adds, dels) = parse_shortstat("");
        assert_eq!(files, 0);
        assert_eq!(adds, 0);
        assert_eq!(dels, 0);
    }

    // ── parse_git_log ──

    #[test]
    fn parse_git_log_single_commit() {
        let output = "abc1234def5678901234567890abcdef12345678\x1eabc1234\x1eFix token expiry bug\x1eWill\x1e2026-02-25T10:00:00+01:00\x1e2 hours ago\x1eparenthash1234567890abcdef12345678901234\n 3 files changed, 45 insertions(+), 12 deletions(-)\n";
        let commits = parse_git_log(output).unwrap();
        assert_eq!(commits.len(), 1);
        assert_eq!(commits[0].short_hash, "abc1234");
        assert_eq!(commits[0].subject, "Fix token expiry bug");
        assert_eq!(commits[0].author, "Will");
        assert_eq!(commits[0].relative_date, "2 hours ago");
        assert_eq!(commits[0].file_count, 3);
        assert_eq!(commits[0].adds, 45);
        assert_eq!(commits[0].dels, 12);
        assert!(!commits[0].is_merge);
    }

    #[test]
    fn parse_git_log_merge_commit_has_two_parents() {
        let output = "abc1234def5678901234567890abcdef12345678\x1eabc1234\x1eMerge branch 'feature'\x1eWill\x1e2026-02-25T10:00:00+01:00\x1e1 day ago\x1eparent1hash234567890abcdef1234567890123 parent2hash234567890abcdef1234567890123\n 5 files changed, 100 insertions(+), 50 deletions(-)\n";
        let commits = parse_git_log(output).unwrap();
        assert_eq!(commits.len(), 1);
        assert!(commits[0].is_merge);
    }

    #[test]
    fn parse_git_log_reads_the_stat_after_gits_blank_separator() {
        // Real `git log --format=... --shortstat` output: a blank line between
        // each format line and its stat, and none after a stat-less merge.
        let output = concat!(
            "aaaa1234567890abcdef1234567890abcdef1234\x1eaaaa123\x1eMerge\x1eAlice\x1e2026-02-25T10:00:00+01:00\x1e1 hour ago\x1ep1 p2\n",
            "bbbb1234567890abcdef1234567890abcdef1234\x1ebbbb123\x1eSecond\x1eBob\x1e2026-02-24T10:00:00+01:00\x1e1 day ago\x1ep1\n",
            "\n",
            " 2 files changed, 20 insertions(+), 5 deletions(-)\n",
        );
        let commits = parse_git_log(output).unwrap();
        assert_eq!(commits.len(), 2);
        assert_eq!(
            (commits[0].file_count, commits[0].adds, commits[0].dels),
            (0, 0, 0)
        );
        assert_eq!(
            (commits[1].file_count, commits[1].adds, commits[1].dels),
            (2, 20, 5)
        );
    }

    #[test]
    fn git_log_head_fills_commit_stats() {
        let dir = repo_with_refs("feature", &[], &[]);
        commit_file(dir.path(), "g.txt", "a\nb\n");
        let commits = git_log_head(dir.path().to_str().unwrap(), 10).unwrap();
        assert_eq!(commits.len(), 2);
        assert_eq!((commits[0].file_count, commits[0].adds), (1, 2));
        assert_eq!((commits[1].file_count, commits[1].adds), (1, 1));
    }

    #[test]
    fn parse_git_log_empty_input() {
        let commits = parse_git_log("").unwrap();
        assert!(commits.is_empty());
    }

    #[test]
    fn parse_git_log_multiple_commits() {
        let output = concat!(
            "aaaa1234567890abcdef1234567890abcdef1234\x1eaaaa123\x1eFirst commit\x1eAlice\x1e2026-02-25T10:00:00+01:00\x1e1 hour ago\x1eparenthash1234567890abcdef12345678901234\n",
            " 1 file changed, 10 insertions(+)\n",
            "\n",
            "bbbb1234567890abcdef1234567890abcdef1234\x1ebbbb123\x1eSecond commit\x1eBob\x1e2026-02-24T10:00:00+01:00\x1e1 day ago\x1eparenthash2234567890abcdef12345678901234\n",
            " 2 files changed, 20 insertions(+), 5 deletions(-)\n",
        );
        let commits = parse_git_log(output).unwrap();
        assert_eq!(commits.len(), 2);
        assert_eq!(commits[0].short_hash, "aaaa123");
        assert_eq!(commits[1].short_hash, "bbbb123");
    }

    // ── strip upstream remote logic (used in detect_base_branch) ──

    /// Helper to replicate the upstream branch name extraction logic from detect_base_branch_impl
    fn strip_upstream(upstream: &str) -> &str {
        upstream
            .split_once('/')
            .map_or(upstream, |(_, branch)| branch)
    }

    #[test]
    fn strip_upstream_no_slash() {
        assert_eq!(strip_upstream("main"), "main");
    }

    #[test]
    fn strip_upstream_multiple_slashes() {
        assert_eq!(
            strip_upstream("origin/feature/sub/task"),
            "feature/sub/task"
        );
    }

    #[test]
    fn strip_upstream_empty_after_slash() {
        // Edge case: "origin/" → empty string after slash
        assert_eq!(strip_upstream("origin/"), "");
    }

    #[test]
    fn synthetic_new_file_diff_formats_unified_diff() {
        let diff = synthetic_new_file_diff("src/new.rs", "line one\nline two");
        assert!(diff.contains("diff --git a/src/new.rs b/src/new.rs"));
        assert!(diff.contains("new file mode 100644"));
        assert!(diff.contains("+line one"));
        assert!(diff.contains("+line two"));
    }

    #[test]
    fn append_untracked_synthetic_diffs_adds_new_files() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::write(root.join("tracked.txt"), "old\n").unwrap();
        std::fs::write(root.join("new.txt"), "hello\n").unwrap();
        std::process::Command::new("git")
            .args(["init"])
            .current_dir(root)
            .output()
            .unwrap();
        std::process::Command::new("git")
            .args(["add", "tracked.txt"])
            .current_dir(root)
            .output()
            .unwrap();
        std::process::Command::new("git")
            .args(["commit", "-m", "init", "--no-gpg-sign"])
            .env("GIT_AUTHOR_NAME", "t")
            .env("GIT_AUTHOR_EMAIL", "t@t.com")
            .env("GIT_COMMITTER_NAME", "t")
            .env("GIT_COMMITTER_EMAIL", "t@t.com")
            .current_dir(root)
            .output()
            .unwrap();

        let combined =
            append_untracked_synthetic_diffs(root.to_str().unwrap(), String::new()).unwrap();
        assert!(combined.contains("new.txt"));
        assert!(combined.contains("+hello"));
    }

    #[test]
    fn git_diff_checkout_against_base_includes_untracked() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::write(root.join("tracked.txt"), "v1\n").unwrap();
        std::process::Command::new("git")
            .args(["init", "-b", "main"])
            .current_dir(root)
            .output()
            .unwrap();
        std::process::Command::new("git")
            .args(["add", "tracked.txt"])
            .current_dir(root)
            .output()
            .unwrap();
        std::process::Command::new("git")
            .args(["commit", "-m", "init", "--no-gpg-sign"])
            .env("GIT_AUTHOR_NAME", "t")
            .env("GIT_AUTHOR_EMAIL", "t@t.com")
            .env("GIT_COMMITTER_NAME", "t")
            .env("GIT_COMMITTER_EMAIL", "t@t.com")
            .current_dir(root)
            .output()
            .unwrap();
        std::process::Command::new("git")
            .args(["branch", "-M", "main"])
            .current_dir(root)
            .output()
            .unwrap();
        std::process::Command::new("git")
            .args(["checkout", "-b", "feature"])
            .current_dir(root)
            .output()
            .unwrap();
        std::fs::write(root.join("tracked.txt"), "v2\n").unwrap();
        std::fs::write(root.join("new.txt"), "new file\n").unwrap();

        let diff = git_diff_checkout_against_base(root.to_str().unwrap(), "main").unwrap();
        assert!(diff.contains("tracked.txt"));
        assert!(diff.contains("new.txt"));
    }

    #[test]
    fn parse_git_log_subject_with_special_chars() {
        // With \x1e delimiters, subjects containing characters that would
        // confuse a line-count parser (colons, parentheses, numbers) are
        // handled safely.
        // git's %s outputs only the first line of the subject, so embedded newlines
        // cannot occur in real output.
        let output = "abc123def5678901234567890abcdef12345678\x1eabc123\x1efix(auth): handle 401 errors\x1eAuthor Name\x1e2025-01-01T00:00:00Z\x1e1 hour ago\x1edef456\n 1 file changed, 5 insertions(+)\n";
        let commits = parse_git_log(output).unwrap();
        assert_eq!(commits.len(), 1);
        assert_eq!(commits[0].subject, "fix(auth): handle 401 errors");
        assert_eq!(commits[0].author, "Author Name");
        assert_eq!(commits[0].adds, 5);
    }

    /// One `git check-ignore -q <path>` call — the per-path behavior the batched
    /// `gitignored_paths` replaced. Used only to prove equivalence in the test below.
    fn per_path_ignored(repo_root: &str, path: &str) -> bool {
        let out = Command::new("git")
            .args(["check-ignore", "-q", path])
            .current_dir(repo_root)
            .output();
        matches!(out, Ok(o) if o.status.success())
    }

    #[test]
    fn gitignored_paths_batches_and_matches_per_path() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::process::Command::new("git")
            .args(["init"])
            .current_dir(root)
            .output()
            .unwrap();
        std::fs::write(root.join(".gitignore"), "ignored/\nsecret.txt\n").unwrap();
        std::fs::create_dir(root.join("ignored")).unwrap();
        std::fs::write(root.join("ignored/a.txt"), "x").unwrap();
        std::fs::write(root.join("secret.txt"), "x").unwrap();
        std::fs::write(root.join("visible.txt"), "x").unwrap();

        let root_str = root.to_str().unwrap();
        let paths = vec![
            "ignored/a.txt".to_string(),
            "secret.txt".to_string(),
            "visible.txt".to_string(),
        ];
        let ignored = gitignored_paths(root_str, &paths);

        // Exact ignored subset — not just "non-empty".
        assert!(ignored.contains("ignored/a.txt"));
        assert!(ignored.contains("secret.txt"));
        assert!(!ignored.contains("visible.txt"));
        assert_eq!(ignored.len(), 2);

        // Equivalence: the batched result agrees with the former per-path check on
        // every input — the optimization is behavior-preserving.
        for p in &paths {
            assert_eq!(
                ignored.contains(p),
                per_path_ignored(root_str, p),
                "batched disagrees with per-path for {p}"
            );
        }
    }

    #[test]
    fn gitignored_paths_handles_non_ascii_paths() {
        // `-z` disables `core.quotePath`, so a non-ASCII path echoes back verbatim.
        // Line-based parsing would receive `"caf\303\251.txt"` (quoted+escaped) and
        // fail the `contains` lookup — silently mis-flagging the file as not ignored.
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::process::Command::new("git")
            .args(["init"])
            .current_dir(root)
            .output()
            .unwrap();
        std::fs::write(root.join(".gitignore"), "*.txt\n").unwrap();
        std::fs::write(root.join("café.txt"), "x").unwrap();

        let ignored = gitignored_paths(root.to_str().unwrap(), &["café.txt".to_string()]);
        assert!(
            ignored.contains("café.txt"),
            "non-ASCII path must round-trip verbatim under -z; got {ignored:?}"
        );
    }
}
