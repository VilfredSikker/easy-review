use crate::error::{failed, invalid, spawn_error, GitError};
use crate::proc::CommandTimeoutExt;
use anyhow::{Context, Result};
use std::path::Path;
use std::process::Command;
use std::time::{Duration, SystemTime};

pub use er_core::commit::CommitInfo;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Worktree {
    pub path: String,
    pub branch: String,
    pub head: String,
}

pub use er_core::status::FileStatus;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NumStat {
    pub path: String,
    pub old_path: Option<String>,
    pub added: u64,
    pub removed: u64,
    pub binary: bool,
}

const NUMSTAT_MAX_BYTES: usize = 16 * 1024 * 1024;
const BLOBS_PER_BATCH: usize = 256;
const LINE_COUNT_MAX_BLOB_BYTES: usize = 4 * 1024 * 1024;
const LINE_COUNT_BATCH_BYTES: usize = 32 * 1024 * 1024;
const BINARY_SNIFF_BYTES: usize = 8000;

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

pub fn canonical_dir(path: &str) -> std::io::Result<std::path::PathBuf> {
    std::fs::canonicalize(path)
}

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

pub(crate) fn detect_base_branch_in(repo_root: &str) -> Result<String, GitError> {
    detect_base_branch_impl(Some(repo_root))
}

#[expect(
    clippy::literal_string_with_formatting_args,
    reason = "\"@{upstream}\" is a literal git refspec, not a format arg"
)]
fn detect_base_branch_impl(repo_root: Option<&str>) -> Result<String, GitError> {
    let run = |args: &[&str]| -> Option<String> {
        let mut cmd = Command::new("git");
        cmd.args(args);
        if let Some(root) = repo_root {
            cmd.current_dir(root);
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

    let current = run(&["rev-parse", "--abbrev-ref", "HEAD"]).unwrap_or_default();

    if let Some(upstream) = run(&["rev-parse", "--abbrev-ref", "@{upstream}"]) {
        let branch = upstream
            .split_once('/')
            .map_or(upstream.as_str(), |(_, branch)| branch);
        if branch != current && !branch.is_empty() {
            if run(&["rev-parse", "--verify", branch]).is_some() {
                return Ok(branch.to_string());
            }
            if run(&["rev-parse", "--verify", &upstream]).is_some() {
                return Ok(upstream);
            }
        }
    }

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

    for candidate in &["origin/main", "origin/master", "origin/develop"] {
        if run(&["rev-parse", "--verify", candidate]).is_some() {
            return Ok(candidate.to_string());
        }
    }

    Ok("main".to_string())
}

pub(crate) fn patch_command(subcommand: &str, dir: &str) -> Command {
    let mut command = Command::new("git");
    command.current_dir(dir).args([
        "-c",
        "core.quotePath=false",
        subcommand,
        "--no-color",
        "--no-ext-diff",
        "--src-prefix=a/",
        "--dst-prefix=b/",
    ]);
    command
}

fn exit_failure(context: impl Into<String>, output: &std::process::Output) -> GitError {
    let stderr = String::from_utf8_lossy(&output.stderr);
    if stderr.trim().is_empty() {
        failed(context, &output.status.to_string())
    } else {
        failed(context, &stderr)
    }
}

fn nul_separated(bytes: &[u8]) -> Vec<String> {
    String::from_utf8_lossy(bytes)
        .split('\0')
        .filter(|name| !name.is_empty())
        .map(String::from)
        .collect()
}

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
        "branch" => vec![&merge_base_ref, &unified_arg],
        "unstaged" => vec![&unified_arg],
        "staged" => vec!["--staged", &unified_arg],
        _ => return Err(invalid(format!("Unknown diff mode: {mode}"))),
    };

    let output = patch_command("diff", repo_root)
        .args(&args)
        .output()
        .map_err(|e| spawn_error("Failed to run git diff", e))?;

    if !output.status.success() {
        return Err(exit_failure("git diff failed", &output));
    }
    let stdout = String::from_utf8_lossy(&output.stdout).to_string();

    if mode == "unstaged" {
        return append_untracked_synthetic_diffs(repo_root, stdout);
    }

    Ok(stdout)
}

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
        "branch" => vec![&merge_base_ref, &unified_arg, "--"],
        "unstaged" => vec![&unified_arg, "--"],
        "staged" => vec!["--staged", &unified_arg, "--"],
        _ => return Err(invalid(format!("Unknown diff mode: {mode}"))),
    };
    args.push(path);

    let output = patch_command("diff", repo_root)
        .args(&args)
        .output()
        .map_err(|e| spawn_error("Failed to run git diff for single file", e))?;

    if !output.status.success() {
        return Err(exit_failure(format!("git diff failed for {path}"), &output));
    }
    Ok(String::from_utf8_lossy(&output.stdout).to_string())
}

pub(crate) fn append_untracked_synthetic_diffs(
    repo_root: &str,
    combined: String,
) -> Result<String, GitError> {
    let untracked = untracked_files(repo_root)?;
    if untracked.is_empty() {
        return Ok(combined);
    }
    let mut combined = combined;
    let mut budget = UntrackedReadBudget::default();
    for path in untracked {
        let full_path = Path::new(repo_root).join(&path);
        let Ok(meta) = std::fs::symlink_metadata(&full_path) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            if let Ok(target) = std::fs::read_link(&full_path) {
                combined.push_str(&symlink_new_file_diff(&path, &target.to_string_lossy()));
            }
            continue;
        }
        if !meta.is_file() {
            continue;
        }
        let mode = regular_file_mode(&meta);
        if !budget.take(meta.len()) {
            combined.push_str(&unread_new_file_diff(&path, mode, &meta));
            continue;
        }
        let Some(bytes) = read_at_most(&full_path, meta.len()) else {
            combined.push_str(&unread_new_file_diff(&path, mode, &meta));
            continue;
        };
        match text_content(bytes) {
            Some(content) => combined.push_str(&synthetic_new_file_diff(&path, mode, &content)),
            None => combined.push_str(&binary_new_file_diff(&path, mode)),
        }
    }
    Ok(combined)
}

#[derive(Default)]
struct UntrackedReadBudget {
    files: usize,
    bytes: u64,
}

impl UntrackedReadBudget {
    fn take(&mut self, len: u64) -> bool {
        if len > UNTRACKED_READ_LIMIT
            || self.files >= UNTRACKED_READ_FILES
            || self.bytes.saturating_add(len) > UNTRACKED_READ_TOTAL
        {
            return false;
        }
        self.files += 1;
        self.bytes += len;
        true
    }
}

fn read_at_most(path: &Path, len: u64) -> Option<Vec<u8>> {
    use std::io::Read;
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .and_then(|file| file.take(len.saturating_add(1)).read_to_end(&mut bytes))
        .ok()?;
    (bytes.len() as u64 <= len).then_some(bytes)
}

fn text_content(bytes: Vec<u8>) -> Option<String> {
    let sniffed = bytes.len().min(BINARY_SNIFF_BYTES);
    if bytes[..sniffed].contains(&0) {
        return None;
    }
    String::from_utf8(bytes).ok()
}

// ADR 0086
fn untracked_files(repo_root: &str) -> Result<Vec<String>, GitError> {
    let output = Command::new("git")
        .args(["ls-files", "-z", "--others", "--exclude-standard"])
        .current_dir(repo_root)
        .output()
        .map_err(|e| spawn_error("Failed to list untracked files", e))?;

    Ok(nul_separated(&output.stdout))
}

const UNTRACKED_READ_LIMIT: u64 = 4 * 1024 * 1024;
const UNTRACKED_READ_FILES: usize = 2_000;
const UNTRACKED_READ_TOTAL: u64 = 64 * 1024 * 1024;

fn patch_name(side: &str, path: &str) -> String {
    if !path.contains(|c: char| matches!(c, '"' | '\\') || c.is_ascii_control()) {
        return format!("{side}/{path}");
    }
    let mut quoted = format!("\"{side}/");
    for c in path.chars() {
        match c {
            '"' | '\\' => quoted.extend(['\\', c]),
            c if c.is_ascii_control() => quoted.push_str(&format!("\\{:03o}", u32::from(c))),
            c => quoted.push(c),
        }
    }
    quoted.push('"');
    quoted
}

#[cfg(unix)]
fn regular_file_mode(meta: &std::fs::Metadata) -> &'static str {
    use std::os::unix::fs::PermissionsExt;
    if meta.permissions().mode() & 0o100 == 0 {
        "100644"
    } else {
        "100755"
    }
}

#[cfg(not(unix))]
fn regular_file_mode(_meta: &std::fs::Metadata) -> &'static str {
    "100644"
}

fn new_file_header(path: &str, mode: &str) -> String {
    let (old, new) = (patch_name("a", path), patch_name("b", path));
    format!("diff --git {old} {new}\nnew file mode {mode}\n")
}

fn binary_new_file_diff(path: &str, mode: &str) -> String {
    format!(
        "{}Binary files /dev/null and {} differ\n",
        new_file_header(path, mode),
        patch_name("b", path)
    )
}

fn symlink_new_file_diff(path: &str, target: &str) -> String {
    format!(
        "{}--- /dev/null\n+++ {}\n@@ -0,0 +1 @@\n+{target}\n\\ No newline at end of file\n",
        new_file_header(path, "120000"),
        patch_name("b", path)
    )
}

fn unread_new_file_diff(path: &str, mode: &str, meta: &std::fs::Metadata) -> String {
    let modified = meta
        .modified()
        .ok()
        .and_then(|at| at.duration_since(SystemTime::UNIX_EPOCH).ok())
        .map_or(0, |since| since.as_nanos());
    format!(
        "{}Untracked file left unread: {} bytes, modified {modified}\n",
        new_file_header(path, mode),
        meta.len()
    )
}

// ADR 0086
fn synthetic_new_file_diff(path: &str, mode: &str, content: &str) -> String {
    let lines: Vec<&str> = content.lines().collect();
    let count = lines.len();
    let mut diff = new_file_header(path, mode);
    diff.push_str("--- /dev/null\n");
    diff.push_str(&format!("+++ {}\n", patch_name("b", path)));
    diff.push_str(&format!("@@ -0,0 +1,{count} @@\n"));
    for line in &lines {
        diff.push_str(&format!("+{line}\n"));
    }
    diff
}

pub(crate) fn unmerged_files(repo_root: &str) -> Result<Vec<String>, GitError> {
    let output = Command::new("git")
        .args(["diff", "-z", "--name-only", "--diff-filter=U"])
        .current_dir(repo_root)
        .output()
        .map_err(|e| spawn_error("Failed to list unmerged files", e))?;

    Ok(nul_separated(&output.stdout))
}

pub(crate) fn is_merge_in_progress(repo_root: &str) -> bool {
    let output = Command::new("git")
        .args(["rev-parse", "--git-dir"])
        .current_dir(repo_root)
        .output();
    let git_dir = match output {
        Ok(out) if out.status.success() => String::from_utf8_lossy(&out.stdout).trim().to_string(),
        _ => return false,
    };

    let git_dir_path = if std::path::Path::new(&git_dir).is_absolute() {
        std::path::PathBuf::from(&git_dir)
    } else {
        std::path::Path::new(repo_root).join(&git_dir)
    };

    git_dir_path.join("MERGE_HEAD").exists()
}

pub(crate) fn git_diff_conflicts(repo_root: &str) -> Result<String, GitError> {
    let mut combined = String::new();
    let unified_arg = format!("--unified={}", crate::DEFAULT_CONTEXT_LINES);

    let staged_output = patch_command("diff", repo_root)
        .args(["--cached", "HEAD", &unified_arg])
        .output()
        .map_err(|e| spawn_error("Failed to run git diff --cached HEAD", e))?;

    let staged_stderr = String::from_utf8_lossy(&staged_output.stderr);
    if !staged_stderr.is_empty() && !staged_output.status.success() {
        return Err(failed("git diff --cached HEAD failed", &staged_stderr));
    }
    combined.push_str(&String::from_utf8_lossy(&staged_output.stdout));

    let unmerged = unmerged_files(repo_root)?;
    for file in &unmerged {
        let output = patch_command("diff", repo_root)
            .args(["HEAD", &unified_arg, "--", file])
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

pub(crate) fn git_push(repo_root: &str) -> Result<String, GitError> {
    git_push_within(repo_root, crate::proc::GIT_PUSH_TIMEOUT)
}

fn git_push_within(repo_root: &str, timeout: std::time::Duration) -> Result<String, GitError> {
    let output = crate::proc::run_group_with_timeout(
        Command::new("git").arg("push").current_dir(repo_root),
        timeout,
    )
    .map_err(|e| spawn_error(format!("Failed to run git push: {e}"), e))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(failed("git push failed", &stderr));
    }

    Ok(String::from_utf8_lossy(&output.stderr).trim().to_string())
}

pub(crate) fn git_diff_raw_range(
    from: &str,
    to: &str,
    repo_root: &str,
) -> Result<String, GitError> {
    let range = format!("{}..{}", from, to);
    let unified_arg = format!("--unified={}", crate::DEFAULT_CONTEXT_LINES);
    let output = patch_command("diff", repo_root)
        .args([&range, &unified_arg])
        .output()
        .map_err(|e| spawn_error("Failed to run git diff for range", e))?;

    if !output.status.success() {
        return Err(exit_failure(format!("git diff {range} failed"), &output));
    }
    Ok(String::from_utf8_lossy(&output.stdout).to_string())
}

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
    let output = patch_command("diff", root)
        .args([&merge_base, &unified_arg])
        .output()
        .map_err(|e| spawn_error("failed to run git diff <merge-base>", e))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(failed("git diff failed", &stderr));
    }
    let stdout = String::from_utf8_lossy(&output.stdout).to_string();
    append_untracked_synthetic_diffs(root, stdout)
}

pub(crate) fn git_diff_against_branch(
    root: &str,
    base: &str,
    branch: &str,
) -> Result<String, GitError> {
    let spec = format!("{base}...{branch}");
    let output = patch_command("diff", root)
        .arg(&spec)
        .output()
        .map_err(|e| spawn_error("failed to run git diff <base>...<branch>", e))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(failed("git diff failed", &stderr));
    }
    Ok(String::from_utf8_lossy(&output.stdout).to_string())
}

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

pub fn git_log_branch(
    base: &str,
    repo_root: &str,
    limit: usize,
    skip: usize,
) -> Result<Vec<CommitInfo>> {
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
        let output = Command::new("git")
            .args(["log", &limit_str, &skip_str, LOG_FORMAT, "--shortstat"])
            .current_dir(repo_root)
            .output()
            .context("Failed to run git log")?;

        return parse_git_log(&String::from_utf8_lossy(&output.stdout));
    }

    parse_git_log(&String::from_utf8_lossy(&output.stdout))
}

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

const LOG_FORMAT: &str = "--format=%H\x1e%h\x1e%s\x1e%an\x1e%aI\x1e%ar\x1e%P\x1e%(trailers:key=Er-Item,valueonly,unfold,separator=%x1f)";

const LOG_FIELDS: usize = {
    let bytes = LOG_FORMAT.as_bytes();
    let (mut at, mut fields) = (0, 1);
    while at < bytes.len() {
        if bytes[at] == b'\x1e' {
            fields += 1;
        }
        at += 1;
    }
    fields
};
const _: () = assert!(LOG_FIELDS == 8, "parse_git_log reads eight fields");

fn parse_git_log(output: &str) -> Result<Vec<CommitInfo>> {
    let mut commits = Vec::new();
    let mut lines = output.lines().peekable();

    while let Some(line) = lines.next() {
        if !line.contains('\x1e') {
            continue;
        }

        let parts: Vec<&str> = line.split('\x1e').collect();
        if parts.len() < LOG_FIELDS - 1 {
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
        let er_items = match parts.as_slice() {
            [.., field] if parts.len() == LOG_FIELDS => er_core::commit::er_items_from_field(field),
            _ => Vec::new(),
        };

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
            er_items,
        });
    }

    Ok(commits)
}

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

pub(crate) fn git_diff_commit(hash: &str, repo_root: &str) -> Result<String, GitError> {
    let unified_arg = format!("--unified={}", crate::DEFAULT_CONTEXT_LINES);
    let output = patch_command("diff", repo_root)
        .args([&format!("{}^..{}", hash, hash), &unified_arg])
        .output()
        .map_err(|e| spawn_error("Failed to run git diff for commit", e))?;

    if output.status.success() {
        return Ok(String::from_utf8_lossy(&output.stdout).to_string());
    }

    let output = patch_command("diff-tree", repo_root)
        .args(["-p", "--root", &unified_arg, hash])
        .output()
        .map_err(|e| spawn_error("Failed to run git diff-tree for root commit", e))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(failed(format!("git diff-tree failed for {hash}"), &stderr));
    }

    Ok(String::from_utf8_lossy(&output.stdout).to_string())
}

#[derive(Debug, Clone)]
pub struct WatchedFile {
    pub path: String,
    pub modified: SystemTime,
    pub size: u64,
}

pub(crate) fn join_within(root: &str, rel_path: &str) -> Result<std::path::PathBuf> {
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

pub fn discover_watched_files(repo_root: &str, patterns: &[String]) -> Result<Vec<WatchedFile>> {
    let mut files = Vec::new();
    let real_root = std::fs::canonicalize(repo_root).ok();
    for pattern in patterns {
        let normalized = if pattern.ends_with("/**") {
            format!("{}/*", pattern)
        } else if pattern.ends_with("/*") {
            format!("{}*/*", pattern)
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
            let Some(real_root) = real_root.as_deref() else {
                continue;
            };
            let Ok((_, metadata)) = watched_regular_file_in(real_root, repo_root, &rel_path) else {
                continue;
            };
            files.push(WatchedFile {
                path: rel_path,
                modified: metadata.modified().unwrap_or(SystemTime::UNIX_EPOCH),
                size: metadata.len(),
            });
        }
    }
    files.sort_by_key(|f| std::cmp::Reverse(f.modified));
    Ok(files)
}

pub(crate) fn gitignored_paths(
    repo_root: &str,
    paths: &[String],
) -> std::collections::HashSet<String> {
    if paths.is_empty() {
        return std::collections::HashSet::new();
    }
    crate::proc::run_with_input(
        Command::new("git")
            .args(["check-ignore", "-z", "--stdin"])
            .current_dir(repo_root),
        paths.join("\0").into_bytes(),
        crate::proc::GIT_LOCAL_TIMEOUT,
    )
    .map(|output| nul_separated(&output.stdout).into_iter().collect())
    .unwrap_or_default()
}

fn contained_path(repo_root: &str, rel_path: &str) -> Result<std::path::PathBuf> {
    contained_path_in(&std::fs::canonicalize(repo_root)?, repo_root, rel_path)
}

fn contained_path_in(
    real_root: &Path,
    repo_root: &str,
    rel_path: &str,
) -> Result<std::path::PathBuf> {
    let path = join_within(repo_root, rel_path)?;
    let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
        anyhow::bail!("Path names no file: {rel_path}");
    };
    let parent = std::fs::canonicalize(parent)?;
    if !parent.starts_with(real_root) {
        anyhow::bail!("Path escapes its root: {rel_path}");
    }
    Ok(parent.join(name))
}

// ADR 0097
pub(crate) fn watched_regular_file(
    repo_root: &str,
    rel_path: &str,
) -> Result<(std::path::PathBuf, std::fs::Metadata)> {
    let real_root = std::fs::canonicalize(repo_root)
        .with_context(|| format!("Failed to read watched file: {rel_path}"))?;
    watched_regular_file_in(&real_root, repo_root, rel_path)
}

fn watched_regular_file_in(
    real_root: &Path,
    repo_root: &str,
    rel_path: &str,
) -> Result<(std::path::PathBuf, std::fs::Metadata)> {
    let path = contained_path_in(real_root, repo_root, rel_path)
        .with_context(|| format!("Failed to read watched file: {rel_path}"))?;
    let meta = std::fs::symlink_metadata(&path)
        .with_context(|| format!("Failed to read watched file: {rel_path}"))?;
    if !meta.file_type().is_file() {
        anyhow::bail!("Watched file is not a regular file: {rel_path}");
    }
    Ok((path, meta))
}

const WATCHED_READ_LIMIT: u64 = 4 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RepoText {
    Missing,
    TooBig,
    Text(String),
}

pub fn read_repo_text(repo_root: &str, rel_path: &str, max_bytes: u64) -> Result<RepoText> {
    use std::io::Read;
    let not_found = |error: &anyhow::Error| {
        error
            .downcast_ref::<std::io::Error>()
            .is_some_and(|error| error.kind() == std::io::ErrorKind::NotFound)
    };
    let path = match contained_path(repo_root, rel_path) {
        Ok(path) => path,
        Err(error) if not_found(&error) => return Ok(RepoText::Missing),
        Err(error) => return Err(error).with_context(|| format!("Failed to read {rel_path}")),
    };
    match std::fs::symlink_metadata(&path) {
        Ok(meta) if meta.file_type().is_symlink() => {
            anyhow::bail!("{rel_path} is a link, not a file in the repository")
        }
        Ok(meta) if meta.is_file() => {}
        Ok(_) => return Ok(RepoText::Missing),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(RepoText::Missing),
        Err(error) => return Err(error).with_context(|| format!("Failed to read {rel_path}")),
    }
    let mut bytes = Vec::new();
    std::fs::File::open(&path)
        .and_then(|file| {
            file.take(max_bytes.saturating_add(1))
                .read_to_end(&mut bytes)
        })
        .with_context(|| format!("Failed to read {rel_path}"))?;
    if bytes.len() as u64 > max_bytes {
        return Ok(RepoText::TooBig);
    }
    String::from_utf8(bytes)
        .map(RepoText::Text)
        .with_context(|| format!("{rel_path} is not valid UTF-8"))
}

pub fn read_watched_file_content(repo_root: &str, rel_path: &str) -> Result<Option<String>> {
    use std::io::Read;
    let (full_path, meta) = watched_regular_file(repo_root, rel_path)?;
    if meta.len() > WATCHED_READ_LIMIT {
        anyhow::bail!(
            "Watched file is too large to show: {rel_path} ({} bytes)",
            meta.len()
        );
    }
    let mut bytes = Vec::new();
    std::fs::File::open(&full_path)
        .and_then(|file| file.take(WATCHED_READ_LIMIT).read_to_end(&mut bytes))
        .with_context(|| format!("Failed to read watched file: {}", rel_path))?;

    let check_len = bytes.len().min(8192);
    if bytes[..check_len].contains(&0) {
        return Ok(None);
    }

    String::from_utf8(bytes)
        .map(Some)
        .map_err(|_| anyhow::anyhow!("Watched file is not valid UTF-8: {}", rel_path))
}

pub fn delete_watched_file(repo_root: &str, rel_path: &str) -> Result<()> {
    std::fs::remove_file(contained_path(repo_root, rel_path)?)?;
    Ok(())
}

#[derive(Clone, Copy, Debug)]
pub struct LineEdit<'a> {
    pub line_start: usize,
    pub before: &'a [String],
    pub expected: &'a str,
    pub after: &'a [String],
    pub replacement: &'a str,
}

pub fn replace_worktree_lines(repo_root: &str, rel_path: &str, edit: &LineEdit<'_>) -> Result<()> {
    let path = join_within(repo_root, rel_path)?;
    let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
        anyhow::bail!("Fix path names no file: {rel_path}");
    };
    let root = std::fs::canonicalize(repo_root)?;
    let parent = std::fs::canonicalize(parent)?;
    if !parent.starts_with(&root) {
        anyhow::bail!("Fix path escapes its root: {rel_path}");
    }
    let file = parent.join(name);
    let meta = std::fs::symlink_metadata(&file)?;
    if !meta.file_type().is_file() {
        anyhow::bail!("{rel_path} is not a regular file");
    }
    let text = String::from_utf8(std::fs::read(&file)?)
        .map_err(|_| anyhow::anyhow!("{rel_path} is not valid UTF-8"))?;
    let line_start = edit.line_start;
    let rewritten = replaced_text(&text, edit)
        .ok_or_else(|| anyhow::anyhow!("The code at line {line_start} changed; run Validate"))?;
    let (tmp, handle) = create_sibling(&file)?;
    let written = write_durably(handle, &meta.permissions(), rewritten.as_bytes())
        .and_then(|()| std::fs::rename(&tmp, &file));
    if let Err(error) = written {
        let _ = std::fs::remove_file(&tmp);
        return Err(error.into());
    }
    let _ = sync_dir(&parent);
    Ok(())
}

fn write_durably(
    mut handle: std::fs::File,
    permissions: &std::fs::Permissions,
    bytes: &[u8],
) -> std::io::Result<()> {
    use std::io::Write;
    handle.set_permissions(permissions.clone())?;
    handle.write_all(bytes)?;
    handle.sync_all()
}

fn sync_dir(dir: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    std::fs::File::open(dir)?.sync_all()?;
    #[cfg(not(unix))]
    let _ = dir;
    Ok(())
}

fn code_lines(code: &str) -> Vec<&str> {
    let code = code.strip_suffix('\n').unwrap_or(code);
    code.split('\n').map(line_body).collect()
}

fn lines_match(lines: &[&str], at: usize, wanted: &[&str]) -> bool {
    let Some(end) = at.checked_add(wanted.len()) else {
        return false;
    };
    lines.get(at..end).is_some_and(|held| {
        held.iter()
            .map(|line| line_body(line))
            .eq(wanted.iter().copied())
    })
}

fn replaced_text(text: &str, edit: &LineEdit<'_>) -> Option<String> {
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let wanted = code_lines(edit.expected);
    let first = edit.line_start.checked_sub(1)?;
    let end = first.checked_add(wanted.len())?;
    let before: Vec<&str> = edit.before.iter().map(String::as_str).collect();
    let after: Vec<&str> = edit.after.iter().map(String::as_str).collect();
    if !lines_match(&lines, first, &wanted)
        || !lines_match(&lines, first.checked_sub(before.len())?, &before)
        || !lines_match(&lines, end, &after)
    {
        return None;
    }
    let replaced = &lines[first..end];
    let ending = replaced
        .iter()
        .chain(&lines)
        .find_map(|line| {
            line.strip_suffix('\n')
                .map(|rest| if rest.ends_with('\r') { "\r\n" } else { "\n" })
        })
        .unwrap_or("\n");
    let terminated = replaced.last().is_some_and(|line| line.ends_with('\n'));
    let new_lines = if edit.replacement.is_empty() {
        Vec::new()
    } else {
        code_lines(edit.replacement)
    };
    let mut out: String = lines[..first].concat();
    for (index, line) in new_lines.iter().enumerate() {
        out.push_str(line);
        if terminated || index + 1 < new_lines.len() {
            out.push_str(ending);
        }
    }
    out.push_str(&lines[end..].concat());
    Some(out)
}

fn line_body(line: &str) -> &str {
    let line = line.strip_suffix('\n').unwrap_or(line);
    line.strip_suffix('\r').unwrap_or(line)
}

static NEXT_SIBLING: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn sibling_name(file: &Path, nth: u64) -> std::path::PathBuf {
    let name = file
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("fix");
    file.with_file_name(format!(".{name}.er-fix.{}.{nth}", std::process::id()))
}

fn create_sibling(file: &Path) -> std::io::Result<(std::path::PathBuf, std::fs::File)> {
    let mut tries = 0;
    loop {
        let nth = NEXT_SIBLING.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let tmp = sibling_name(file, nth);
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)
        {
            Ok(handle) => return Ok((tmp, handle)),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists && tries < 16 => {
                tries += 1;
            }
            Err(error) => return Err(error),
        }
    }
}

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

pub(crate) fn git_read_blob(root: &str, spec: &str, max_bytes: usize) -> Result<Vec<u8>, GitError> {
    read_blob_with(blob_command(root, spec, false), max_bytes)
}

pub(crate) fn git_read_local_blob(
    root: &str,
    spec: &str,
    max_bytes: usize,
) -> Result<Vec<u8>, GitError> {
    read_blob_with(blob_command(root, spec, true), max_bytes)
}

fn blob_command(root: &str, spec: &str, local: bool) -> Command {
    let mut command = Command::new("git");
    command.current_dir(root).args(["cat-file", "blob", spec]);
    if local {
        command.env("GIT_NO_LAZY_FETCH", "1");
    }
    command
}

fn read_blob_with(mut command: Command, max_bytes: usize) -> Result<Vec<u8>, GitError> {
    let output = crate::proc::run_with_bounded_stdout(
        &mut command,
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
            .args(["ls-tree", "-z", "--name-only", rev, "--"])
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
    Ok(nul_separated(&output.stdout))
}

pub(crate) fn git_blob_oids_at(
    root: &str,
    rev: &str,
    paths: &[String],
) -> Result<std::collections::HashMap<String, String>, GitError> {
    Ok(git_tree_entries_at(root, rev, paths)?
        .into_iter()
        .map(|entry| (entry.path, entry.oid))
        .collect())
}

pub(crate) struct TreeEntry {
    pub(crate) path: String,
    pub(crate) kind: String,
    pub(crate) oid: String,
}

pub(crate) fn git_tree_entries_at(
    root: &str,
    rev: &str,
    paths: &[String],
) -> Result<Vec<TreeEntry>, GitError> {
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
                "--literal-pathspecs",
                "ls-tree",
                "-z",
                "--full-tree",
                rev,
                "--",
            ])
            .args(paths),
        std::time::Duration::from_secs(5),
        512 * 1024,
    )
    .map_err(|e| spawn_error("", e))?;
    if !output.status.success() {
        return Err(GitError::Failed {
            context: "Revision could not be listed".into(),
            stderr: String::new(),
        });
    }
    let text = String::from_utf8_lossy(&output.stdout);
    Ok(text
        .split('\0')
        .filter_map(|record| {
            let (meta, path) = record.split_once('\t')?;
            let mut columns = meta.split_whitespace().skip(1);
            Some(TreeEntry {
                path: path.to_string(),
                kind: columns.next()?.to_string(),
                oid: columns.next()?.to_string(),
            })
        })
        .collect())
}

fn checked_revision(rev: &str) -> Result<&str, GitError> {
    if rev.is_empty() || rev.starts_with('-') {
        return Err(invalid(format!("Invalid revision: {rev}")));
    }
    Ok(rev)
}

pub(crate) fn git_diff_numstat(
    root: &str,
    from: &str,
    to: &str,
    pathspecs: &[String],
) -> Result<Vec<NumStat>, GitError> {
    let output = crate::proc::run_with_bounded_stdout(
        Command::new("git")
            .current_dir(root)
            .args([
                "diff",
                "--numstat",
                "-z",
                "-M",
                "--no-ext-diff",
                "--no-textconv",
                "--no-relative",
                checked_revision(from)?,
                checked_revision(to)?,
                "--",
            ])
            .args(pathspecs),
        crate::proc::GIT_LOCAL_TIMEOUT,
        NUMSTAT_MAX_BYTES,
    )
    .map_err(|e| spawn_error("Failed to run git diff --numstat", e))?;
    if !output.status.success() {
        return Err(failed(format!("git diff --numstat {from} {to} failed"), ""));
    }
    parse_numstat(&output.stdout)
}

fn parse_numstat(bytes: &[u8]) -> Result<Vec<NumStat>, GitError> {
    let unreadable = || invalid("Unreadable git diff --numstat output");
    let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
    let mut fields = bytes.split(|byte| *byte == 0);
    let mut stats = Vec::new();
    while let Some(record) = fields.next().filter(|record| !record.is_empty()) {
        let mut columns = record.splitn(3, |byte| *byte == b'\t');
        let (Some(added), Some(removed), Some(path)) =
            (columns.next(), columns.next(), columns.next())
        else {
            return Err(unreadable());
        };
        let binary = added == b"-" && removed == b"-";
        let count = |column: &[u8]| {
            if binary {
                return Ok(0);
            }
            text(column).parse::<u64>().map_err(|_| unreadable())
        };
        let (old_path, path) = if path.is_empty() {
            let mut name = || fields.next().filter(|name| !name.is_empty());
            let (Some(old), Some(new)) = (name(), name()) else {
                return Err(unreadable());
            };
            (Some(text(old)), text(new))
        } else {
            (None, text(path))
        };
        stats.push(NumStat {
            path,
            old_path,
            added: count(added)?,
            removed: count(removed)?,
            binary,
        });
    }
    Ok(stats)
}

pub(crate) fn git_line_counts_of_blobs(
    root: &str,
    oids: &[&str],
) -> Result<std::collections::HashMap<String, Option<u64>>, GitError> {
    let mut counts = std::collections::HashMap::new();
    let mut batches: Vec<Vec<&str>> = Vec::new();
    let mut batch_bytes = 0;
    for chunk in oids.chunks(BLOBS_PER_BATCH) {
        let sizes = git_blob_sizes(root, chunk)?;
        for (oid, size) in chunk.iter().zip(sizes) {
            if size > LINE_COUNT_MAX_BLOB_BYTES {
                counts.insert((*oid).to_string(), None);
                continue;
            }
            match batches.last_mut() {
                Some(batch)
                    if batch.len() < BLOBS_PER_BATCH
                        && batch_bytes + size <= LINE_COUNT_BATCH_BYTES =>
                {
                    batch.push(oid);
                    batch_bytes += size;
                }
                _ => {
                    batches.push(vec![oid]);
                    batch_bytes = size;
                }
            }
        }
    }
    for batch in batches {
        let output = git_cat_file(root, "--batch", &batch)?;
        let mut rest = output.as_slice();
        for oid in batch {
            let (lines, tail) = read_batch_entry(rest).ok_or_else(|| unreadable_blob(oid))?;
            counts.insert(oid.to_string(), lines);
            rest = tail;
        }
    }
    Ok(counts)
}

fn git_blob_sizes(root: &str, oids: &[&str]) -> Result<Vec<usize>, GitError> {
    let output = git_cat_file(root, "--batch-check", oids)?;
    let text = String::from_utf8_lossy(&output);
    let mut lines = text.lines();
    oids.iter()
        .map(|oid| {
            lines
                .next()
                .and_then(|line| line.split(' ').nth(2)?.parse().ok())
                .ok_or_else(|| unreadable_blob(oid))
        })
        .collect()
}

fn git_cat_file(root: &str, mode: &str, oids: &[&str]) -> Result<Vec<u8>, GitError> {
    let mut input = oids.join("\n");
    input.push('\n');
    let output = crate::proc::run_with_input(
        Command::new("git")
            .current_dir(root)
            .args(["cat-file", mode]),
        input.into_bytes(),
        crate::proc::GIT_LOCAL_TIMEOUT,
    )
    .map_err(|e| spawn_error("Failed to run git cat-file", e))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(failed("git cat-file failed", &stderr));
    }
    Ok(output.stdout)
}

fn unreadable_blob(oid: &str) -> GitError {
    failed(format!("Blob could not be read: {oid}"), "")
}

fn read_batch_entry(bytes: &[u8]) -> Option<(Option<u64>, &[u8])> {
    let end = bytes.iter().position(|byte| *byte == b'\n')?;
    let header = std::str::from_utf8(bytes.get(..end)?).ok()?;
    let mut fields = header.split(' ').skip(1);
    let kind = fields.next()?;
    let size: usize = fields.next()?.parse().ok()?;
    let body = bytes.get(end + 1..)?;
    let content = body.get(..size)?;
    let tail = body.get(size + 1..)?;
    (kind == "blob").then(|| (line_count(content), tail))
}

fn line_count(content: &[u8]) -> Option<u64> {
    if content
        .iter()
        .take(BINARY_SNIFF_BYTES)
        .any(|byte| *byte == 0)
    {
        return None;
    }
    Some(content.split_inclusive(|byte| *byte == b'\n').count() as u64)
}

pub(crate) fn git_is_ancestor(root: &str, a: &str, b: &str) -> Result<bool, GitError> {
    let output = Command::new("git")
        .args([
            "merge-base",
            "--is-ancestor",
            checked_revision(a)?,
            checked_revision(b)?,
        ])
        .current_dir(root)
        .output_timed(crate::proc::GIT_LOCAL_TIMEOUT)
        .map_err(|e| spawn_error("Failed to run git merge-base", e))?;

    match output.status.code() {
        Some(0) => Ok(true),
        Some(1) => Ok(false),
        _ => {
            let stderr = String::from_utf8_lossy(&output.stderr);
            Err(failed("git merge-base --is-ancestor failed", &stderr))
        }
    }
}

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

pub(crate) fn git_diff_revs(root: &str, revs: &[&str]) -> Result<String, GitError> {
    let unified_arg = format!("--unified={}", crate::DEFAULT_CONTEXT_LINES);
    bounded_diff(
        patch_command("diff", root).args(revs).arg(&unified_arg),
        crate::proc::GIT_LAZY_DIFF_TIMEOUT,
    )
}

fn bounded_diff(command: &mut Command, timeout: Duration) -> Result<String, GitError> {
    let output = crate::proc::run_group_with_timeout(command, timeout)
        .map_err(|e| spawn_error("Failed to run git diff", e))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(failed("git diff failed", &stderr));
    }
    Ok(String::from_utf8_lossy(&output.stdout).to_string())
}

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

pub(crate) fn git_show_ref_verify(root: &str, refname: &str) -> Result<bool, GitError> {
    let output = Command::new("git")
        .args(["show-ref", "--verify", "--quiet", refname])
        .current_dir(root)
        .output()
        .map_err(|e| spawn_error("", e))?;
    Ok(output.status.success())
}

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

pub(crate) fn git_config_list_all(root: &str, env: &[(&str, &str)]) -> Result<String, GitError> {
    let output = Command::new("git")
        .args(["config", "--list", "--show-scope", "--includes", "-z"])
        .envs(env.iter().copied())
        .current_dir(root)
        .output()
        .map_err(|e| spawn_error("git config --list failed", e))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(failed("git config --list failed", &stderr));
    }
    Ok(String::from_utf8_lossy(&output.stdout).to_string())
}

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

#[cfg(test)]
mod tests {
    use super::*;

    fn checkout(files: &[(&str, &str)]) -> (tempfile::TempDir, String) {
        let dir = tempfile::tempdir().expect("tempdir");
        for (path, text) in files {
            let full = dir.path().join(path);
            std::fs::create_dir_all(full.parent().expect("parent")).expect("mkdir");
            std::fs::write(full, text).expect("write");
        }
        let root = dir.path().to_string_lossy().into_owned();
        (dir, root)
    }

    fn read(root: &str, path: &str) -> String {
        std::fs::read_to_string(Path::new(root).join(path)).expect("read")
    }

    fn bare<'a>(line_start: usize, expected: &'a str, replacement: &'a str) -> LineEdit<'a> {
        LineEdit {
            line_start,
            before: &[],
            expected,
            after: &[],
            replacement,
        }
    }

    fn lines(text: &[&str]) -> Vec<String> {
        text.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn replace_worktree_lines_refuses_a_shifted_repeated_block() {
        let shifted = "fn z() {\n}\nfn a() {\n};\nfn b() {\n}\n";
        let (_dir, root) = checkout(&[("a.rs", shifted)]);
        let (before, after) = (lines(&["fn a() {"]), lines(&["fn b() {", "}"]));
        let edit = LineEdit {
            line_start: 2,
            before: &before,
            expected: "}",
            after: &after,
            replacement: "} // a",
        };
        let refused = replace_worktree_lines(&root, "a.rs", &edit).unwrap_err();
        assert!(refused.to_string().contains("line 2 changed"), "{refused}");
        assert_eq!(read(&root, "a.rs"), shifted);

        let held = "fn a() {\n}\nfn b() {\n}\n";
        let (_dir, root) = checkout(&[("a.rs", held)]);
        replace_worktree_lines(&root, "a.rs", &edit).expect("applied");
        assert_eq!(read(&root, "a.rs"), "fn a() {\n} // a\nfn b() {\n}\n");
    }

    #[test]
    fn replace_worktree_lines_refuses_when_trailing_context_moved() {
        let (_dir, root) = checkout(&[("a.rs", "one\ntwo\nthree\n")]);
        let after = lines(&["four"]);
        let edit = LineEdit {
            after: &after,
            ..bare(2, "two", "TWO")
        };
        assert!(replace_worktree_lines(&root, "a.rs", &edit).is_err());
        let before = lines(&["zero", "one"]);
        let edit = LineEdit {
            before: &before,
            ..bare(2, "two", "TWO")
        };
        assert!(replace_worktree_lines(&root, "a.rs", &edit).is_err());
        assert_eq!(read(&root, "a.rs"), "one\ntwo\nthree\n");
    }

    #[cfg(unix)]
    #[test]
    fn replace_worktree_lines_never_writes_through_a_planted_temp_symlink() {
        let (outer, _) = checkout(&[("victim.txt", "keep\n"), ("repo/a.rs", "one\n")]);
        let root = outer.path().join("repo");
        let victim = outer.path().join("victim.txt");
        let next = NEXT_SIBLING.load(std::sync::atomic::Ordering::Relaxed);
        for nth in next..next + 64 {
            std::os::unix::fs::symlink(&victim, sibling_name(&root.join("a.rs"), nth))
                .expect("plant");
        }
        let root = root.to_string_lossy().into_owned();

        let result = replace_worktree_lines(&root, "a.rs", &bare(1, "one", "two"));

        assert_eq!(std::fs::read_to_string(&victim).expect("victim"), "keep\n");
        match result {
            Ok(()) => assert_eq!(read(&root, "a.rs"), "two\n"),
            Err(_) => assert_eq!(read(&root, "a.rs"), "one\n"),
        }
    }

    #[test]
    fn replace_worktree_lines_replaces_the_anchored_lines() {
        let (_dir, root) = checkout(&[("src/a.rs", "one\ntwo\nthree\nfour\n")]);
        replace_worktree_lines(
            &root,
            "src/a.rs",
            &bare(2, "two\nthree", "TWO\nTHREE\nMORE\n"),
        )
        .expect("applied");
        assert_eq!(read(&root, "src/a.rs"), "one\nTWO\nTHREE\nMORE\nfour\n");
    }

    #[test]
    fn replace_worktree_lines_refuses_a_path_outside_the_root() {
        let (outer, _) = checkout(&[("secret.rs", "one\n"), ("repo/a.rs", "one\n")]);
        let root = outer.path().join("repo").to_string_lossy().into_owned();
        for path in ["../secret.rs", "/etc/hosts"] {
            assert!(replace_worktree_lines(&root, path, &bare(1, "one", "two")).is_err());
        }
        assert_eq!(read(&outer.path().to_string_lossy(), "secret.rs"), "one\n");
    }

    #[cfg(unix)]
    #[test]
    fn replace_worktree_lines_refuses_through_a_symlinked_dir() {
        let (outer, _) = checkout(&[("elsewhere/a.rs", "one\n"), ("repo/keep.rs", "x\n")]);
        let root = outer.path().join("repo");
        std::os::unix::fs::symlink(outer.path().join("elsewhere"), root.join("linked"))
            .expect("symlink");
        std::os::unix::fs::symlink(outer.path().join("elsewhere/a.rs"), root.join("file.rs"))
            .expect("symlink");
        let root = root.to_string_lossy().into_owned();
        let refused = replace_worktree_lines(&root, "linked/a.rs", &bare(1, "one", "two"));
        assert!(refused.is_err(), "{refused:?}");
        let refused = replace_worktree_lines(&root, "file.rs", &bare(1, "one", "two"));
        assert!(refused.is_err(), "{refused:?}");
        assert_eq!(
            read(&outer.path().to_string_lossy(), "elsewhere/a.rs"),
            "one\n"
        );
    }

    #[cfg(unix)]
    #[test]
    fn read_repo_text_refuses_a_link_out_of_the_repo() {
        let (outer, _) = checkout(&[("elsewhere/model.json", "{}"), ("repo/keep.rs", "x\n")]);
        let root = outer.path().join("repo");
        std::os::unix::fs::symlink(outer.path().join("elsewhere"), root.join("linked"))
            .expect("symlink");
        std::os::unix::fs::symlink(
            outer.path().join("elsewhere/model.json"),
            root.join("model.json"),
        )
        .expect("symlink");
        let root = root.to_string_lossy().into_owned();
        assert!(read_repo_text(&root, "model.json", 1024).is_err());
        assert!(read_repo_text(&root, "linked/model.json", 1024).is_err());
        assert_eq!(
            read_repo_text(&root, "keep.rs", 1024).expect("read"),
            RepoText::Text("x\n".to_string())
        );
        assert_eq!(
            read_repo_text(&root, "absent.json", 1024).expect("read"),
            RepoText::Missing
        );
        assert_eq!(
            read_repo_text(&root, "gone/absent.json", 1024).expect("read"),
            RepoText::Missing
        );
        assert_eq!(
            read_repo_text(&root, "keep.rs", 1).expect("read"),
            RepoText::TooBig
        );
    }

    #[test]
    fn replace_worktree_lines_with_empty_replacement_deletes() {
        let (_dir, root) = checkout(&[("a.rs", "one\ntwo\nthree\n"), ("b.rs", "one\ntwo")]);
        replace_worktree_lines(&root, "a.rs", &bare(2, "two\n", "")).expect("deleted");
        assert_eq!(read(&root, "a.rs"), "one\nthree\n");
        replace_worktree_lines(&root, "b.rs", &bare(2, "two", "")).expect("deleted");
        assert_eq!(read(&root, "b.rs"), "one\n");
    }

    #[test]
    fn replace_worktree_lines_refuses_on_drift_and_writes_nothing() {
        let (_dir, root) = checkout(&[("a.rs", "one\ntwo\nthree\n")]);
        let drift = replace_worktree_lines(&root, "a.rs", &bare(2, "three", "x")).unwrap_err();
        assert!(drift.to_string().contains("line 2 changed"), "{drift}");
        let past = replace_worktree_lines(&root, "a.rs", &bare(3, "three\nfour", "x")).unwrap_err();
        assert!(past.to_string().contains("line 3 changed"), "{past}");
        assert_eq!(read(&root, "a.rs"), "one\ntwo\nthree\n");
        let names: Vec<_> = std::fs::read_dir(&root)
            .expect("dir")
            .map(|entry| entry.expect("entry").file_name())
            .collect();
        assert_eq!(names.len(), 1, "{names:?}");
    }

    #[test]
    fn replace_worktree_lines_keeps_crlf_and_the_last_line_unterminated() {
        let (_dir, root) = checkout(&[("a.rs", "one\r\ntwo\r\nthree")]);
        replace_worktree_lines(&root, "a.rs", &bare(2, "two\nthree", "TWO\nTHREE"))
            .expect("applied");
        assert_eq!(read(&root, "a.rs"), "one\r\nTWO\r\nTHREE");
    }

    #[cfg(unix)]
    #[test]
    fn replace_worktree_lines_keeps_the_file_mode() {
        use std::os::unix::fs::PermissionsExt;
        let (_dir, root) = checkout(&[("run.sh", "echo one\n")]);
        let path = Path::new(&root).join("run.sh");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).expect("chmod");
        replace_worktree_lines(&root, "run.sh", &bare(1, "echo one", "echo two")).expect("applied");
        let mode = std::fs::metadata(&path).expect("meta").permissions().mode();
        assert_eq!(mode & 0o777, 0o755);
        assert_eq!(read(&root, "run.sh"), "echo two\n");
    }

    #[test]
    fn a_local_blob_read_never_fetches_from_a_promisor_remote() {
        let lazy = |command: &Command| {
            command
                .get_envs()
                .any(|(key, value)| key == "GIT_NO_LAZY_FETCH" && value == Some("1".as_ref()))
        };
        assert!(lazy(&blob_command("/repo", "abc", true)));
        assert!(!lazy(&blob_command("/repo", "abc", false)));
    }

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

    #[test]
    fn upstream_strip_simple_branch() {
        let upstream = "origin/main";
        let branch = upstream
            .split_once('/')
            .map_or(upstream, |(_, branch)| branch);
        assert_eq!(branch, "main");
    }

    #[test]
    fn upstream_strip_slashed_branch() {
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
        std::process::Command::new("git")
            .args(["branch", "stack/foo-bar", "HEAD"])
            .current_dir(root)
            .output()
            .unwrap();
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
        let dir = repo_with_refs("feature", &[], &[]);
        assert_eq!(
            detect_base_branch_in(dir.path().to_str().unwrap()).unwrap(),
            "main"
        );
    }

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
        assert_eq!(git_unpushed_shas(root_str, "HEAD", &[], 10).len(), 2);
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
    fn parse_git_log_reads_each_er_item_trailer() {
        let output = "abc1234def5678901234567890abcdef12345678\x1eabc1234\x1eFix\x1eWill\x1e2026-02-25T10:00:00+01:00\x1e2 hours ago\x1ep1\x1eq-1-0\x1fn-2-1\x1fq-1-0\n 1 file changed, 1 insertion(+)\n";
        let commits = parse_git_log(output).unwrap();
        assert_eq!(commits[0].er_items, ["q-1-0", "n-2-1"]);
        assert_eq!(commits[0].file_count, 1);
    }

    #[test]
    fn git_log_head_reads_er_item_trailers_from_the_message() {
        let dir = repo_with_refs("feature", &[], &[]);
        let root = dir.path();
        std::fs::write(root.join("t.txt"), "t\n").unwrap();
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
        git(&["add", "t.txt"]);
        git(&[
            "commit",
            "-q",
            "--no-gpg-sign",
            "-m",
            "Answer the question",
            "-m",
            "Why it changed.",
            "-m",
            "Er-Item: q-1-0\ner-item: n-2-1\nCo-Authored-By: A <a@b.c>",
        ]);
        commit_file(root, "u.txt", "u\n");
        let commits = git_log_head(root.to_str().unwrap(), 10).unwrap();
        assert!(commits[0].er_items.is_empty());
        assert_eq!(commits[1].er_items, ["q-1-0", "n-2-1"]);
        assert_eq!((commits[1].file_count, commits[1].adds), (1, 1));
    }

    #[test]
    fn a_subject_holding_the_field_separator_names_no_item() {
        let dir = repo_with_refs("feature", &[], &[]);
        let root = dir.path();
        std::fs::write(root.join("s.txt"), "s\n").unwrap();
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
        git(&["add", "s.txt"]);
        git(&[
            "commit",
            "-q",
            "--no-gpg-sign",
            "-m",
            "Fix\x1eq-evil",
            "-m",
            "Er-Item: q-1-0",
        ]);
        let commits = git_log_head(root.to_str().unwrap(), 1).unwrap();
        assert_eq!(commits.len(), 1);
        assert!(commits[0].er_items.is_empty(), "{:?}", commits[0].er_items);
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
        assert_eq!(strip_upstream("origin/"), "");
    }

    #[test]
    fn synthetic_new_file_diff_formats_unified_diff() {
        let diff = synthetic_new_file_diff("src/new.rs", "100644", "line one\nline two");
        assert!(diff.contains("diff --git a/src/new.rs b/src/new.rs"));
        assert!(diff.contains("new file mode 100644"));
        assert!(diff.contains("+line one"));
        assert!(diff.contains("+line two"));
    }

    #[cfg(unix)]
    #[test]
    fn a_push_past_its_limit_stops_the_hook_too() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("repo");
        let run = |args: &[&str]| {
            let out = Command::new("git")
                .args(["-c", "user.name=t", "-c", "user.email=t@example.invalid"])
                .args(["-c", "commit.gpgsign=false"])
                .args(args)
                .current_dir(dir.path())
                .output()
                .unwrap();
            assert!(out.status.success(), "{args:?}: {out:?}");
        };
        run(&["init", "-q", "--bare", "remote"]);
        run(&["init", "-q", "-b", "main", "repo"]);
        run(&["-C", "repo", "commit", "-q", "--allow-empty", "-m", "one"]);
        run(&["-C", "repo", "remote", "add", "origin", "../remote"]);
        run(&["-C", "repo", "push", "-q", "-u", "origin", "main"]);
        run(&["-C", "repo", "commit", "-q", "--allow-empty", "-m", "two"]);
        let hook = root.join(".git/hooks/pre-push");
        std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
        std::fs::write(&hook, "#!/bin/sh\ntouch started\nsleep 3\ntouch finished\n").unwrap();
        std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();

        let limit = std::time::Duration::from_millis(1500);
        let error = git_push_within(root.to_str().unwrap(), limit).unwrap_err();

        assert!(matches!(error, GitError::TimedOut { .. }), "{error:?}");
        assert!(error.to_string().contains("timed out"), "{error}");
        assert!(root.join("started").exists());
        std::thread::sleep(std::time::Duration::from_secs(3));
        assert!(!root.join("finished").exists(), "the hook ran on");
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
        let output = "abc123def5678901234567890abcdef12345678\x1eabc123\x1efix(auth): handle 401 errors\x1eAuthor Name\x1e2025-01-01T00:00:00Z\x1e1 hour ago\x1edef456\n 1 file changed, 5 insertions(+)\n";
        let commits = parse_git_log(output).unwrap();
        assert_eq!(commits.len(), 1);
        assert_eq!(commits[0].subject, "fix(auth): handle 401 errors");
        assert_eq!(commits[0].author, "Author Name");
        assert_eq!(commits[0].adds, 5);
    }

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

        assert!(ignored.contains("ignored/a.txt"));
        assert!(ignored.contains("secret.txt"));
        assert!(!ignored.contains("visible.txt"));
        assert_eq!(ignored.len(), 2);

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

    fn run_git(root: &std::path::Path, args: &[&str]) {
        let output = Command::new("git")
            .args(args)
            .current_dir(root)
            .output()
            .expect("git");
        assert!(output.status.success(), "git {args:?}: {output:?}");
    }

    fn entries(listing: &str) -> Vec<(String, String)> {
        let parts: Vec<&str> = listing.split('\0').collect();
        parts
            .chunks(2)
            .filter(|pair| pair.len() == 2)
            .map(|pair| (pair[0].to_string(), pair[1].to_string()))
            .collect()
    }

    fn isolated() -> [(&'static str, &'static str); 2] {
        [
            ("GIT_CONFIG_GLOBAL", "/dev/null"),
            ("GIT_CONFIG_NOSYSTEM", "1"),
        ]
    }

    #[test]
    fn config_listing_follows_include_if_with_its_scope() {
        let dir = tempfile::tempdir().expect("tempdir");
        let repo = dir.path().join("repo");
        std::fs::create_dir_all(&repo).expect("mkdir");
        run_git(&repo, &["init", "-q"]);
        let included = dir.path().join("credentials.cfg");
        std::fs::write(
            &included,
            "[http \"https://github.com/\"]\n\textraheader = AUTHORIZATION: basic x\n",
        )
        .expect("write");
        let gitdir = format!("includeIf.gitdir:{}/.git.path", repo.display());
        run_git(
            &repo,
            &["config", &gitdir, included.to_str().expect("utf8")],
        );

        let listing = git_config_list_all(repo.to_str().expect("utf8"), &isolated()).expect("list");
        assert!(
            entries(&listing)
                .iter()
                .any(|(scope, entry)| scope == "local"
                    && entry.starts_with("http.https://github.com/.extraheader\n")),
            "{listing:?}"
        );
    }

    #[test]
    fn config_listing_reads_worktree_and_environment_config() {
        let dir = tempfile::tempdir().expect("tempdir");
        let repo = dir.path();
        run_git(repo, &["init", "-q"]);
        run_git(repo, &["config", "extensions.worktreeConfig", "true"]);
        run_git(
            repo,
            &[
                "config",
                "--worktree",
                "http.extraheader",
                "AUTHORIZATION: x",
            ],
        );
        let mut env = isolated().to_vec();
        env.extend([
            ("GIT_CONFIG_COUNT", "1"),
            ("GIT_CONFIG_KEY_0", "credential.helper"),
            ("GIT_CONFIG_VALUE_0", "store"),
        ]);

        let listing = git_config_list_all(repo.to_str().expect("utf8"), &env).expect("list");
        let entries = entries(&listing);
        assert!(
            entries.iter().any(
                |(scope, entry)| scope == "worktree" && entry.starts_with("http.extraheader\n")
            ),
            "{listing:?}"
        );
        assert!(
            entries
                .iter()
                .any(|(scope, entry)| scope == "command" && entry == "credential.helper\nstore"),
            "{listing:?}"
        );
    }

    #[test]
    fn config_listing_fails_outside_a_readable_config() {
        let dir = tempfile::tempdir().expect("tempdir");
        run_git(dir.path(), &["init", "-q"]);
        std::fs::write(dir.path().join(".git/config"), "[broken").expect("write");
        assert!(git_config_list_all(dir.path().to_str().expect("utf8"), &isolated()).is_err());
    }

    fn untracked_repo() -> tempfile::TempDir {
        let dir = tempfile::tempdir().expect("tempdir");
        run_git(dir.path(), &["init", "-q"]);
        dir
    }

    fn untracked_diff(dir: &tempfile::TempDir) -> String {
        append_untracked_synthetic_diffs(dir.path().to_str().expect("utf8"), String::new())
            .expect("diff")
    }

    #[cfg(unix)]
    #[test]
    fn an_untracked_link_shows_its_target_text_and_never_the_targets_content() {
        let outside = tempfile::tempdir().expect("tempdir");
        let secret = outside.path().join("credentials");
        std::fs::write(&secret, "token = northwind-secret\n").expect("write");
        let dir = untracked_repo();
        std::os::unix::fs::symlink(&secret, dir.path().join("creds.txt")).expect("link");

        let diff = untracked_diff(&dir);

        assert!(!diff.contains("northwind-secret"), "{diff}");
        assert!(diff.contains("new file mode 120000"), "{diff}");
        assert!(diff.contains(&format!("+{}", secret.display())), "{diff}");
        let parsed = er_core::diff::parse_diff(&diff);
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].adds, 1);
    }

    #[cfg(unix)]
    #[test]
    fn an_untracked_file_keeps_the_mode_git_would_record() {
        use std::os::unix::fs::PermissionsExt;
        let dir = untracked_repo();
        let script = dir.path().join("deploy.sh");
        std::fs::write(&script, "#!/bin/sh\necho northwind\n").expect("write");
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).expect("chmod");
        std::fs::write(dir.path().join("notes.txt"), "ledger\n").expect("write");

        let diff = untracked_diff(&dir);

        let header = |path: &str| {
            let suffix = format!(" b/{path}");
            diff.lines()
                .skip_while(|line| !(line.starts_with("diff --git") && line.ends_with(&suffix)))
                .nth(1)
                .expect("mode line")
                .to_string()
        };
        assert_eq!(header("deploy.sh"), "new file mode 100755");
        assert_eq!(header("notes.txt"), "new file mode 100644");
        run_git(dir.path(), &["add", "deploy.sh"]);
        let staged = Command::new("git")
            .args(["diff", "--cached", "--", "deploy.sh"])
            .current_dir(dir.path())
            .output()
            .expect("git diff");
        assert!(String::from_utf8_lossy(&staged.stdout).contains("new file mode 100755"));
    }

    #[test]
    fn an_untracked_binary_or_non_utf8_file_is_listed_as_binary() {
        let dir = untracked_repo();
        std::fs::write(
            dir.path().join("logo.png"),
            [0x89, b'P', b'N', b'G', 0, 1, 2],
        )
        .expect("w");
        std::fs::write(
            dir.path().join("latin1.txt"),
            [b'c', b'a', b'f', 0xe9, b'\n'],
        )
        .expect("w");

        let diff = untracked_diff(&dir);

        for name in ["logo.png", "latin1.txt"] {
            assert!(
                diff.contains(&format!("Binary files /dev/null and b/{name} differ")),
                "{diff}"
            );
        }
        let parsed = er_core::diff::parse_diff(&diff);
        assert_eq!(parsed.len(), 2, "{diff}");
        assert!(parsed.iter().all(|file| file.status == FileStatus::Added));
    }

    #[test]
    fn untracked_files_past_the_read_budget_are_listed_unread() {
        let mut budget = UntrackedReadBudget::default();
        assert!(budget.take(UNTRACKED_READ_LIMIT));
        assert!(!budget.take(UNTRACKED_READ_LIMIT + 1));
        let mut bytes = UNTRACKED_READ_LIMIT;
        while bytes + UNTRACKED_READ_LIMIT <= UNTRACKED_READ_TOTAL {
            assert!(budget.take(UNTRACKED_READ_LIMIT));
            bytes += UNTRACKED_READ_LIMIT;
        }
        assert!(!budget.take(UNTRACKED_READ_LIMIT));
        assert!(budget.take(UNTRACKED_READ_TOTAL - bytes));

        let mut count = UntrackedReadBudget::default();
        for _ in 0..UNTRACKED_READ_FILES {
            assert!(count.take(1));
        }
        assert!(!count.take(1));
    }

    #[test]
    fn a_file_that_grew_past_its_stat_length_is_not_read() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("grows.txt");
        std::fs::write(&path, "abcd").expect("write");
        assert_eq!(read_at_most(&path, 4).as_deref(), Some(&b"abcd"[..]));
        assert_eq!(read_at_most(&path, 3), None);
    }

    #[cfg(unix)]
    #[test]
    fn a_diff_past_its_bound_is_a_timeout() {
        let error = bounded_diff(
            Command::new("sh").args(["-c", "sleep 5"]),
            Duration::from_millis(100),
        )
        .expect_err("bounded");
        assert!(matches!(error, GitError::TimedOut { .. }), "{error:?}");
    }

    #[test]
    fn a_failure_with_no_stderr_still_fails() {
        let output = Command::new("sh")
            .args(["-c", "exit 3"])
            .output()
            .expect("sh");
        let error = exit_failure("git diff failed", &output);
        assert!(
            matches!(&error, GitError::Failed { stderr, .. } if stderr.contains('3')),
            "{error:?}"
        );
    }

    #[test]
    fn a_diff_of_a_missing_base_is_an_error_not_an_empty_diff() {
        let dir = untracked_repo();
        let root = dir.path().to_str().expect("utf8");
        assert!(git_diff_raw("branch", "no-such-base", root, None).is_err());
        assert!(git_diff_raw_range("no-such-base", "HEAD", root).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn a_watched_link_or_a_path_through_a_linked_dir_is_not_read() {
        let outside = tempfile::tempdir().expect("tempdir");
        std::fs::write(outside.path().join("id_key"), "northwind-key\n").expect("write");
        let (dir, root) = checkout(&[("docs/plain.md", "hello\n")]);
        std::os::unix::fs::symlink(
            outside.path().join("id_key"),
            dir.path().join("docs/notes.md"),
        )
        .expect("link");
        std::os::unix::fs::symlink(outside.path(), dir.path().join("linked")).expect("link");

        assert_eq!(
            read_watched_file_content(&root, "docs/plain.md").expect("read"),
            Some("hello\n".to_string())
        );
        for rel in ["docs/notes.md", "linked/id_key"] {
            let error = read_watched_file_content(&root, rel).expect_err(rel);
            assert!(!format!("{error:#}").contains("northwind-key"), "{error:#}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn discovery_lists_no_watched_link_the_read_would_refuse() {
        let outside = tempfile::tempdir().expect("tempdir");
        std::fs::write(outside.path().join("id_key"), "northwind-key\n").expect("write");
        let (dir, root) = checkout(&[("docs/plain.md", "hello\n")]);
        std::os::unix::fs::symlink(
            outside.path().join("id_key"),
            dir.path().join("docs/notes.md"),
        )
        .expect("link");
        std::os::unix::fs::symlink(outside.path(), dir.path().join("linked")).expect("link");

        let found =
            discover_watched_files(&root, &["docs/*".into(), "linked/*".into()]).expect("discover");

        let paths: Vec<&str> = found.iter().map(|file| file.path.as_str()).collect();
        assert_eq!(paths, ["docs/plain.md"]);
    }

    #[test]
    fn a_watched_file_over_the_read_limit_is_refused() {
        let (dir, root) = checkout(&[]);
        let file = std::fs::File::create(dir.path().join("big.log")).expect("create");
        file.set_len(WATCHED_READ_LIMIT + 1).expect("grow");
        let error = read_watched_file_content(&root, "big.log").expect_err("too large");
        assert!(format!("{error:#}").contains("too large"), "{error:#}");
    }
}
