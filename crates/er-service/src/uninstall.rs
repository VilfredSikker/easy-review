//! Uninstall Easy Review user data and (optionally) installed apps.
//!
//! Shared by the TUI (`er uninstall`) and Desktop settings. Removes config,
//! managed review storage, caches, and discovered binaries / app bundles.

use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UninstallKind {
    Config,
    Data,
    Cache,
    Binary,
    DesktopApp,
}

impl UninstallKind {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Config => "Config",
            Self::Data => "Review data",
            Self::Cache => "Cache",
            Self::Binary => "Terminal binary",
            Self::DesktopApp => "Desktop app",
        }
    }
}

#[derive(Debug, Clone)]
pub struct UninstallTarget {
    pub kind: UninstallKind,
    pub path: PathBuf,
    pub exists: bool,
}

impl UninstallTarget {
    pub fn description(&self) -> String {
        format!("{} — {}", self.kind.label(), self.path.display())
    }
}

#[derive(Debug, Clone, serde::Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct UninstallOptions {
    pub remove_config: bool,
    pub remove_data: bool,
    pub remove_cache: bool,
    pub remove_binaries: bool,
    pub remove_desktop_app: bool,
}

impl Default for UninstallOptions {
    fn default() -> Self {
        Self::full()
    }
}

impl UninstallOptions {
    pub const fn full() -> Self {
        Self {
            remove_config: true,
            remove_data: true,
            remove_cache: true,
            remove_binaries: true,
            remove_desktop_app: true,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct UninstallReport {
    pub removed: Vec<PathBuf>,
    pub failed: Vec<(PathBuf, String)>,
    pub deferred: Vec<PathBuf>,
    pub missing: Vec<PathBuf>,
}

impl UninstallReport {
    pub const fn is_success(&self) -> bool {
        self.failed.is_empty()
    }

    pub fn summary_lines(&self) -> Vec<String> {
        let mut lines = Vec::new();
        for p in &self.removed {
            lines.push(format!("removed  {}", p.display()));
        }
        for p in &self.deferred {
            lines.push(format!("deferred {}", p.display()));
        }
        for p in &self.missing {
            lines.push(format!("missing  {}", p.display()));
        }
        for (p, err) in &self.failed {
            lines.push(format!("failed   {}: {err}", p.display()));
        }
        lines
    }
}

pub fn config_dirs() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(dir) = er_store::config_home::global_config_dir() {
        out.push(dir);
    }
    // Also cover the platform config dir when it differs from XDG/HOME resolution
    // (e.g. macOS `~/Library/Application Support/er`).
    if let Some(platform) = dirs::config_dir().map(|d| d.join("er")) {
        if !out.iter().any(|d| paths_same(d, &platform)) {
            out.push(platform);
        }
    }
    out
}

/// Extra app-data dirs Tauri may create under the bundle identifier.
pub fn bundle_data_dirs() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(data) = dirs::data_dir() {
        out.push(data.join("com.reshape.easy-review"));
        out.push(data.join("Easy Review"));
    }
    if let Some(cache) = dirs::cache_dir() {
        out.push(cache.join("com.reshape.easy-review"));
        out.push(cache.join("Easy Review"));
    }
    out
}

/// Cache roots the npm launcher wrote its binary under (`easy-review/er-mcp/`).
pub fn cache_dirs() -> Vec<PathBuf> {
    let xdg = std::env::var("XDG_CACHE_HOME")
        .ok()
        .filter(|value| !value.is_empty());
    cache_dirs_from(xdg.as_deref().map(Path::new))
}

/// The launcher read `XDG_CACHE_HOME` on every platform, which
/// `dirs::cache_dir()` does not on macOS, so both roots may exist.
fn cache_dirs_from(xdg: Option<&Path>) -> Vec<PathBuf> {
    let mut out = Vec::new();
    // Only absolute roots: joining a relative `XDG_CACHE_HOME` would put an
    // uninstall target inside whatever directory the command ran from.
    if let Some(xdg) = xdg.filter(|dir| dir.is_absolute()) {
        out.push(xdg.join("easy-review"));
    }
    if let Some(cache) = dirs::cache_dir() {
        for dir in [cache.join("easy-review"), cache.join("er")] {
            if !out.contains(&dir) {
                out.push(dir);
            }
        }
    }
    out
}

/// Build the uninstall plan for the given options (lists expected roots even when
/// missing so dry-run / UI can show the full picture).
pub fn plan(opts: &UninstallOptions) -> Vec<UninstallTarget> {
    let mut targets = Vec::new();

    if opts.remove_config {
        for dir in config_dirs() {
            push_unique(&mut targets, UninstallKind::Config, dir);
        }
    }
    if opts.remove_data {
        // The base holds both the old data and `v1/`, so one target removes
        // everything the product wrote.
        for path in storage_targets(!opts.remove_config) {
            push_unique(&mut targets, UninstallKind::Data, path);
        }
        for dir in bundle_data_dirs() {
            push_unique(&mut targets, UninstallKind::Data, dir);
        }
    }
    if opts.remove_cache {
        for dir in cache_dirs() {
            push_unique(&mut targets, UninstallKind::Cache, dir);
        }
    }
    if opts.remove_binaries {
        for path in discover_binaries() {
            push_unique(&mut targets, UninstallKind::Binary, path);
        }
    }
    if opts.remove_desktop_app {
        for path in discover_desktop_apps() {
            push_unique(&mut targets, UninstallKind::DesktopApp, path);
        }
    }

    targets
}

fn storage_targets(keep_config: bool) -> Vec<PathBuf> {
    let base = er_store::root::storage_base();
    if !keep_config {
        return vec![base];
    }
    let root = er_store::root::storage_root();
    let config = er_store::config_home::managed_config_path();
    storage_targets_around_config(&base, &root, &config)
}

fn storage_targets_around_config(base: &Path, root: &Path, config: &Path) -> Vec<PathBuf> {
    let agents = er_store::config_home::agents_path(config);
    let mut dirs = vec![base];
    if root != base {
        dirs.push(root);
    }
    let mut keeps_any = false;
    let mut targets = Vec::new();
    for dir in dirs {
        let entries = match std::fs::read_dir(dir) {
            Ok(entries) => entries,
            Err(error) => {
                keeps_any |= error.kind() != std::io::ErrorKind::NotFound;
                continue;
            }
        };
        for path in entries.flatten().map(|entry| entry.path()) {
            if path == config || path == agents || is_config_file(&path) {
                keeps_any = true;
            } else if path != root {
                targets.push(path);
            }
        }
    }
    if !keeps_any {
        return vec![base.to_path_buf()];
    }
    targets.sort();
    targets
}

fn is_config_file(path: &Path) -> bool {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("");
    ["config.toml", er_store::config_home::AGENTS_FILE]
        .iter()
        .filter_map(|file| name.strip_prefix(file))
        .any(|rest| rest.is_empty() || rest.starts_with('.'))
}

pub fn existing_targets(opts: &UninstallOptions) -> Vec<UninstallTarget> {
    plan(opts)
        .into_iter()
        .filter(|t| t.exists || t.path.exists())
        .map(|mut t| {
            t.exists = true;
            t
        })
        .collect()
}

fn push_unique(targets: &mut Vec<UninstallTarget>, kind: UninstallKind, path: PathBuf) {
    if targets.iter().any(|t| paths_same(&t.path, &path)) {
        return;
    }
    let exists = path_exists(&path);
    targets.push(UninstallTarget { kind, path, exists });
}

fn path_exists(path: &Path) -> bool {
    // Use symlink_metadata so a dangling symlink still counts as present.
    std::fs::symlink_metadata(path).is_ok()
}

pub fn discover_binaries() -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut candidates = Vec::new();

    if let Some(home) = dirs::home_dir() {
        candidates.push(home.join(".local/bin/er"));
        candidates.push(home.join(".cargo/bin/er"));
        #[cfg(windows)]
        {
            candidates.push(home.join(".local/bin/er.exe"));
            candidates.push(home.join(".cargo/bin/er.exe"));
        }
    }
    candidates.push(PathBuf::from("/usr/local/bin/er"));
    candidates.push(PathBuf::from("/opt/homebrew/bin/er"));

    if let Ok(exe) = std::env::current_exe() {
        if looks_like_product_binary(&exe) && is_install_location(&exe) {
            candidates.push(exe);
        }
    }

    for path in candidates {
        if path_exists(&path) && !found.iter().any(|p: &PathBuf| paths_same(p, &path)) {
            // Prefer the path as given for removal; canonicalize only for dedupe key.
            found.push(path);
        }
    }
    found
}

fn looks_like_product_binary(path: &Path) -> bool {
    let name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    // Installed product binary is always `er` (see er-tui [[bin]] name).
    name == "er" || name == "er.exe"
}

/// True for typical install dirs — not cargo `target/` build outputs.
fn is_install_location(path: &Path) -> bool {
    let s = path.to_string_lossy();
    if s.contains("/target/") || s.contains("\\target\\") {
        return false;
    }
    let Some(parent) = path.parent() else {
        return false;
    };
    let parent = parent.to_string_lossy();
    parent.ends_with("/.local/bin")
        || parent.ends_with("/.cargo/bin")
        || parent.ends_with("/usr/local/bin")
        || parent.ends_with("/opt/homebrew/bin")
        || parent.ends_with("\\.local\\bin")
        || parent.ends_with("\\.cargo\\bin")
}

pub fn discover_desktop_apps() -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut candidates = Vec::new();

    #[cfg(target_os = "macos")]
    {
        candidates.push(PathBuf::from("/Applications/Easy Review.app"));
        if let Some(home) = dirs::home_dir() {
            candidates.push(home.join("Applications/Easy Review.app"));
        }
    }

    #[cfg(target_os = "linux")]
    {
        if let Some(home) = dirs::home_dir() {
            candidates.push(home.join(".local/share/applications/easy-review.desktop"));
            candidates.push(home.join(".local/bin/easy-review"));
        }
        candidates.push(PathBuf::from("/usr/local/bin/easy-review"));
    }

    #[cfg(target_os = "windows")]
    {
        if let Some(local) = dirs::data_local_dir() {
            candidates.push(local.join("Easy Review"));
            candidates.push(local.join("Programs").join("Easy Review"));
        }
    }

    // If we're running inside a .app bundle outside cargo target/, include it.
    if let Ok(exe) = std::env::current_exe() {
        if let Some(app) = enclosing_app_bundle(&exe) {
            let app_s = app.to_string_lossy();
            if !app_s.contains("/target/") && !app_s.contains("\\target\\") {
                candidates.push(app);
            }
        }
    }

    for path in candidates {
        if path_exists(&path) && !found.iter().any(|p: &PathBuf| paths_same(p, &path)) {
            found.push(path);
        }
    }
    found
}

fn enclosing_app_bundle(exe: &Path) -> Option<PathBuf> {
    let mut cur = exe.parent()?;
    for _ in 0..8 {
        if cur
            .file_name()
            .and_then(|s| s.to_str())
            .is_some_and(|n| n.ends_with(".app"))
        {
            return Some(cur.to_path_buf());
        }
        cur = cur.parent()?;
    }
    None
}

fn canonicalize_best_effort(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| path.to_path_buf())
}

fn paths_same(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(ca), Ok(cb)) => ca == cb,
        _ => false,
    }
}

/// Remove the given targets. Paths that are the currently running executable or its
///
/// enclosing `.app` are returned in [`UninstallReport::deferred`] — callers must
/// [`schedule_deferred_removal`] then exit so the waiter can finish.
pub fn execute(targets: &[UninstallTarget]) -> UninstallReport {
    let mut report = UninstallReport::default();

    let current_exe = std::env::current_exe()
        .ok()
        .map(|p| canonicalize_best_effort(&p));
    let current_app = current_exe
        .as_ref()
        .and_then(|p| enclosing_app_bundle(p).map(|a| canonicalize_best_effort(&a)));

    for target in targets {
        if !path_exists(&target.path) {
            report.missing.push(target.path.clone());
            continue;
        }

        let path = &target.path;
        let is_self_binary = current_exe
            .as_ref()
            .is_some_and(|exe| paths_same(exe, path));
        let is_self_app = current_app
            .as_ref()
            .is_some_and(|app| paths_same(app, path));

        if is_self_binary || is_self_app {
            report.deferred.push(path.clone());
            continue;
        }

        match remove_path(path) {
            Ok(()) => report.removed.push(path.clone()),
            Err(e) => report.failed.push((path.clone(), e.to_string())),
        }
    }

    report
}

/// Remove a file, symlink, or directory without following directory symlinks.
fn remove_path(path: &Path) -> std::io::Result<()> {
    let meta = match std::fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };

    if meta.file_type().is_symlink() || meta.file_type().is_file() {
        std::fs::remove_file(path)
    } else if meta.is_dir() {
        std::fs::remove_dir_all(path)
    } else {
        // Fallback for unusual file types (fifo/socket): try unlink.
        std::fs::remove_file(path)
    }
}

/// Schedule path removals after this process exits.
///
/// Waits until our PID is gone **or** the process start-time no longer matches
/// the token captured at schedule time (PID reuse), then `rm -rf`. A timeout
/// without either condition skips deletion so an unrelated process that reused
/// the PID is never waited out into a blind delete.
pub fn schedule_deferred_removal(paths: &[PathBuf]) -> std::io::Result<()> {
    if paths.is_empty() {
        return Ok(());
    }

    let pid = std::process::id();

    #[cfg(unix)]
    {
        let start = crate::os_launch::process_start_token(pid).unwrap_or_default();
        let start_q = shell_single_quote(&start);
        let quoted: Vec<String> = paths
            .iter()
            .map(|p| shell_single_quote(&p.to_string_lossy()))
            .collect();
        let joined = quoted.join(" ");
        // Exit the wait loop when: PID gone, start-time mismatch (reuse), or
        // timeout. Only delete when PID is gone or start-time mismatched —
        // never after a blind timeout while the original-looking PID still runs.
        let script = format!(
            "pid={pid}; start={start_q}; i=0; do_rm=0; \
             while kill -0 \"$pid\" 2>/dev/null; do \
               cur=$(ps -p \"$pid\" -o lstart= 2>/dev/null || true); \
               if [ -n \"$start\" ] && [ \"$cur\" != \"$start\" ]; then do_rm=1; break; fi; \
               i=$((i+1)); [ \"$i\" -gt 120 ] && break; sleep 0.5; \
             done; \
             if [ \"$do_rm\" -eq 1 ] || ! kill -0 \"$pid\" 2>/dev/null; then \
               rm -rf {joined}; \
             fi"
        );
        crate::os_launch::spawn_deferred_removal_sh(&script)?;
        Ok(())
    }

    #[cfg(windows)]
    {
        let list: Vec<String> = paths
            .iter()
            .map(|p| format!("\"{}\"", p.to_string_lossy().replace('"', "")))
            .collect();
        let joined = list.join(",");
        let script = format!(
            "$pid={pid}; \
             $proc = Get-Process -Id $pid -ErrorAction SilentlyContinue; \
             $start = if ($proc) {{ $proc.StartTime }} else {{ $null }}; \
             $doRm = $false; \
             for ($i=0; $i -lt 120; $i++) {{ \
               $p = Get-Process -Id $pid -ErrorAction SilentlyContinue; \
               if (-not $p) {{ $doRm = $true; break }}; \
               if ($start -and $p.StartTime -ne $start) {{ $doRm = $true; break }}; \
               Start-Sleep -Milliseconds 500 \
             }}; \
             if ($doRm) {{ \
               @({joined}) | ForEach-Object {{ if (Test-Path $_) {{ Remove-Item -LiteralPath $_ -Recurse -Force }} }} \
             }}"
        );
        crate::os_launch::spawn_deferred_removal_powershell(&script)?;
        Ok(())
    }
}

#[cfg(unix)]
fn shell_single_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UninstallTargetDto {
    pub kind: String,
    pub path: String,
    pub exists: bool,
    pub description: String,
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UninstallPreview {
    pub targets: Vec<UninstallTargetDto>,
    pub existing_count: usize,
}

#[derive(Debug, Clone, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UninstallResult {
    pub removed: Vec<String>,
    pub deferred: Vec<String>,
    pub missing: Vec<String>,
    pub failed: Vec<String>,
    /// Frontend should quit the app after a successful uninstall.
    pub should_quit: bool,
}

pub fn preview(opts: &UninstallOptions) -> UninstallPreview {
    let targets = plan(opts);
    let existing_count = targets.iter().filter(|t| t.exists).count();
    UninstallPreview {
        targets: targets
            .into_iter()
            .map(|t| UninstallTargetDto {
                kind: t.kind.label().to_string(),
                path: t.path.display().to_string(),
                exists: t.exists,
                description: t.description(),
            })
            .collect(),
        existing_count,
    }
}

/// Removes what `opts` names and schedules what is in use. The caller quits
/// the app when `should_quit` is set.
pub fn run(opts: &UninstallOptions) -> Result<UninstallResult, String> {
    let existing = existing_targets(opts);
    if existing.is_empty() {
        return Ok(UninstallResult::default());
    }
    let report = execute(&existing);
    if !report.deferred.is_empty() {
        if let Err(e) = schedule_deferred_removal(&report.deferred) {
            return Err(format!("Could not schedule removal of in-use paths: {e}"));
        }
    }
    let shown = |paths: &[PathBuf]| paths.iter().map(|p| p.display().to_string()).collect();
    Ok(UninstallResult {
        removed: shown(&report.removed),
        deferred: shown(&report.deferred),
        missing: shown(&report.missing),
        failed: report
            .failed
            .iter()
            .map(|(p, e)| format!("{}: {e}", p.display()))
            .collect(),
        // Must quit whenever deferred deletes were scheduled — otherwise the
        // waiter never sees this PID exit.
        should_quit: report.is_success() || !report.deferred.is_empty(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    #[test]
    fn execute_removes_directories() {
        let tmp = TempDir::new().unwrap();
        let dir = tmp.path().join("easy-review-data");
        fs::create_dir_all(dir.join("repos")).unwrap();
        fs::write(dir.join("repos/marker"), "x").unwrap();

        let targets = vec![UninstallTarget {
            kind: UninstallKind::Data,
            path: dir.clone(),
            exists: true,
        }];
        let report = execute(&targets);
        assert!(report.failed.is_empty(), "{:?}", report.failed);
        assert!(report.removed.iter().any(|p| p == &dir));
        assert!(!dir.exists());
    }

    #[test]
    fn execute_reports_missing() {
        let path = PathBuf::from("/tmp/er-uninstall-definitely-missing-xyz");
        let targets = vec![UninstallTarget {
            kind: UninstallKind::Cache,
            path: path.clone(),
            exists: false,
        }];
        let report = execute(&targets);
        assert!(report.missing.iter().any(|p| p == &path));
        assert!(report.removed.is_empty());
    }

    #[test]
    fn remove_path_unlinks_symlink_not_target() {
        let tmp = TempDir::new().unwrap();
        let target = tmp.path().join("real-dir");
        fs::create_dir_all(&target).unwrap();
        fs::write(target.join("keep.txt"), "safe").unwrap();
        let link = tmp.path().join("link-dir");
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&target, &link).unwrap();
            remove_path(&link).unwrap();
            assert!(!link.exists());
            assert!(
                target.join("keep.txt").exists(),
                "symlink target must survive"
            );
        }
        #[cfg(not(unix))]
        {
            let _ = (target, link);
        }
    }

    #[test]
    fn shell_quote_escapes_apostrophe() {
        assert_eq!(shell_single_quote("a'b"), "'a'\\''b'");
    }

    #[test]
    fn product_binary_name_is_er_only() {
        assert!(looks_like_product_binary(Path::new("/usr/local/bin/er")));
        assert!(!looks_like_product_binary(Path::new(
            "/usr/local/bin/er-tui"
        )));
        assert!(looks_like_product_binary(Path::new("/tmp/target/debug/er")));
        assert!(!is_install_location(Path::new("/tmp/target/debug/er")));
    }

    #[test]
    fn install_location_rejects_cargo_target() {
        assert!(!is_install_location(Path::new(
            "/Users/me/proj/target/tui/debug/er"
        )));
        assert!(is_install_location(Path::new("/Users/me/.local/bin/er")));
    }

    #[test]
    fn full_options_default_all_on() {
        let opts = UninstallOptions::default();
        assert!(opts.remove_config);
        assert!(opts.remove_data);
        assert!(opts.remove_cache);
        assert!(opts.remove_binaries);
        assert!(opts.remove_desktop_app);
    }

    #[test]
    fn launcher_cache_dirs_names_both_roots() {
        let Some(cache) = dirs::cache_dir() else {
            return;
        };
        let dirs = cache_dirs_from(Some(Path::new("/xdg-cache")));

        assert!(dirs.contains(&PathBuf::from("/xdg-cache/easy-review")));
        assert!(dirs.contains(&cache.join("easy-review")));

        let relative = cache_dirs_from(Some(Path::new("cache")));
        assert!(!relative.contains(&PathBuf::from("cache/easy-review")));
    }

    #[test]
    fn data_target_is_the_storage_base_so_old_and_v1_data_both_go() {
        let tmp = tempfile::TempDir::new().unwrap();
        er_store::root::with_test_storage_root(tmp.path(), || {
            let base = er_store::root::storage_base();

            let targets = plan(&UninstallOptions {
                remove_config: false,
                remove_data: true,
                remove_cache: false,
                remove_binaries: false,
                remove_desktop_app: false,
            });

            assert!(
                targets
                    .iter()
                    .any(|target| target.kind == UninstallKind::Data && target.path == base),
                "{targets:?}"
            );
        });
        // Without an override the v1 root is the base's child, so one data
        // target covers both generations of data.
        let data_dir = PathBuf::from("/data");
        assert_eq!(
            er_store::root::storage_root_from(None, Some(data_dir.clone()), None),
            er_store::root::storage_base_from(None, Some(data_dir), None).join("v1")
        );
    }

    fn storage_targets_under(root: &Path, opts: &UninstallOptions) -> Vec<UninstallTarget> {
        let mut targets = existing_targets(opts);
        targets.retain(|target| target.path.starts_with(root));
        targets
    }

    #[test]
    fn keeping_config_removes_the_review_data_around_it() {
        let tmp = TempDir::new().unwrap();
        let root = tmp.path().join("store");
        er_store::root::with_test_storage_root(&root, || {
            let config = er_store::config_home::managed_config_path();
            let agents = er_store::config_home::agents_path(&config);
            fs::create_dir_all(root.join("repos/acme/prs/pr-7")).unwrap();
            fs::write(root.join("repos/acme/prs/pr-7/notes.json"), "{}").unwrap();
            fs::write(root.join(".legacy-root-noticed"), "").unwrap();
            fs::write(&config, "theme = \"graphite\"").unwrap();
            fs::write(&agents, "[ai_hub]").unwrap();
            let backup = root.join("config.toml.invalid-17");
            fs::write(&backup, "x").unwrap();
            let keep = UninstallOptions {
                remove_config: false,
                remove_data: true,
                remove_cache: false,
                remove_binaries: false,
                remove_desktop_app: false,
            };

            let report = execute(&storage_targets_under(&root, &keep));

            assert!(report.failed.is_empty(), "{:?}", report.failed);
            assert_eq!(
                fs::read_to_string(&config).ok().as_deref(),
                Some("theme = \"graphite\"")
            );
            assert!(agents.exists(), "agents.toml was removed");
            assert!(backup.exists(), "the config backup was removed");
            assert!(!root.join("repos").exists(), "review data survived");
            assert!(!root.join(".legacy-root-noticed").exists());

            let full = UninstallOptions {
                remove_config: true,
                ..keep
            };
            execute(&storage_targets_under(&root, &full));
            assert!(!root.exists(), "a full uninstall left the storage root");
        });
    }

    #[test]
    fn keeping_config_covers_the_old_data_and_v1_apart() {
        let tmp = TempDir::new().unwrap();
        let base = tmp.path().join("easy-review");
        let root = base.join("v1");
        let config = root.join("config.toml");
        fs::create_dir_all(root.join("repos")).unwrap();
        fs::create_dir_all(base.join("repos")).unwrap();

        assert_eq!(
            storage_targets_around_config(&base, &root, &config),
            std::slice::from_ref(&base),
            "with no config to keep the whole base goes"
        );

        fs::write(&config, "").unwrap();
        fs::write(base.join("config.toml"), "").unwrap();
        fs::write(root.join("config.tomlish"), "").unwrap();
        assert_eq!(
            storage_targets_around_config(&base, &root, &config),
            [
                base.join("repos"),
                root.join("config.tomlish"),
                root.join("repos")
            ]
        );
    }

    #[test]
    fn plan_removes_launcher_caches_with_the_caches() {
        let roots = cache_dirs();
        assert!(!roots.is_empty(), "no launcher cache root to check");
        if let Some(cache) = dirs::cache_dir() {
            assert!(roots.contains(&cache.join("er")), "{roots:?}");
        }

        // Caches go even when review data is kept, so the launcher's cache
        // roots must be gated on remove_cache rather than remove_data.
        let opts = UninstallOptions {
            remove_data: false,
            ..UninstallOptions::default()
        };
        let targets = plan(&opts);
        for root in &roots {
            assert!(
                targets
                    .iter()
                    .any(|t| t.kind == UninstallKind::Cache && &t.path == root),
                "{root:?} missing from {targets:?}"
            );
        }

        let kept = plan(&UninstallOptions {
            remove_cache: false,
            ..UninstallOptions::default()
        });
        for root in &roots {
            assert!(
                !kept.iter().any(|t| &t.path == root),
                "{root:?} planned while caches are kept"
            );
        }
    }
}
