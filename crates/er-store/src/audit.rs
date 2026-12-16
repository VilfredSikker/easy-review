use std::path::{Path, PathBuf};

use crate::registry::{Pattern, Registry};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnaccountedFile {
    pub scope: PathBuf,
    pub file: PathBuf,
}

#[derive(Debug, Default)]
pub struct AuditReport {
    pub unaccounted: Vec<UnaccountedFile>,
    pub errors: Vec<String>,
}

impl AuditReport {
    pub fn is_empty(&self) -> bool {
        self.unaccounted.is_empty()
    }
}

pub fn audit(include_app: bool, registry: &Registry) -> AuditReport {
    let mut report = AuditReport::default();
    let root = crate::root::storage_root();
    for (dir, ignores) in audit_dirs(&root, include_app, &mut report.errors) {
        match registry.unaccounted(&dir, &ignores) {
            Ok(files) => report
                .unaccounted
                .extend(files.into_iter().map(|file| UnaccountedFile {
                    scope: dir.clone(),
                    file,
                })),
            Err(error) => report
                .errors
                .push(format!("audit {}: {error}", dir.display())),
        }
    }
    report
}

fn child_dirs(path: &Path, errors: &mut Vec<String>) -> Vec<PathBuf> {
    match std::fs::read_dir(path) {
        Ok(entries) => entries
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.is_dir())
            .collect(),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(error) => {
            errors.push(format!("audit {}: {error}", path.display()));
            Vec::new()
        }
    }
}

fn collect_repo_dirs(
    repo: &Path,
    base_ignores: &[Pattern],
    errors: &mut Vec<String>,
    out: &mut Vec<(PathBuf, Vec<Pattern>)>,
) {
    let mut repo_ignores = base_ignores.to_vec();
    repo_ignores.push(Pattern::new("branches/**"));
    repo_ignores.push(Pattern::new("prs/**"));
    out.push((repo.to_path_buf(), repo_ignores));
    for branch in child_dirs(&repo.join("branches"), errors) {
        for bucket in child_dirs(&branch.join("view-buckets"), errors) {
            out.push((bucket, base_ignores.to_vec()));
        }
    }
    for pr in child_dirs(&repo.join("prs"), errors) {
        out.push((pr, base_ignores.to_vec()));
    }
}

fn audit_dirs(
    root: &Path,
    include_app: bool,
    errors: &mut Vec<String>,
) -> Vec<(PathBuf, Vec<Pattern>)> {
    let base_ignores = crate::ignore_patterns();
    let mut out = Vec::new();
    for repo in child_dirs(&root.join("repos"), errors) {
        collect_repo_dirs(&repo, &base_ignores, errors, &mut out);
    }
    if include_app {
        let app = root.join("app");
        if app.is_dir() {
            out.push((app, base_ignores));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TestPayload;
    use crate::Artifact;

    fn audit_test_lock() -> std::sync::MutexGuard<'static, ()> {
        static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
        LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn test_registry() -> Registry {
        let mut registry = Registry::new();
        registry.register::<TestPayload>().unwrap();
        registry
            .register_text("risk-rules", "risk-rules.json")
            .unwrap();
        registry
    }

    fn audit_root(root: &Path, include_app: bool) -> AuditReport {
        crate::root::with_test_storage_root(root, || audit(include_app, &test_registry()))
    }

    #[test]
    fn a_fresh_root_has_nothing_unaccounted() {
        let _serial = audit_test_lock();
        let root = tempfile::tempdir().unwrap();
        for include_app in [false, true] {
            let report = audit_root(root.path(), include_app);
            assert!(
                report.is_empty(),
                "include_app {include_app} reported {:?}",
                report.unaccounted
            );
            assert!(report.errors.is_empty(), "{:?}", report.errors);
        }
    }

    #[test]
    fn an_unaccounted_file_is_reported_per_scope() {
        let _serial = audit_test_lock();
        let root = tempfile::tempdir().unwrap();
        let bucket = root.path().join("repos/acme/branches/main/view-buckets/b1");
        std::fs::create_dir_all(&bucket).unwrap();
        std::fs::write(bucket.join("stray.txt"), "x").unwrap();

        let report = audit_root(root.path(), false);
        assert_eq!(
            report.unaccounted,
            vec![UnaccountedFile {
                scope: bucket,
                file: PathBuf::from("stray.txt"),
            }]
        );
    }

    #[test]
    fn an_unaccounted_file_under_a_pr_bucket_is_reported() {
        let _serial = audit_test_lock();
        let root = tempfile::tempdir().unwrap();
        let pr = root.path().join("repos/acme/prs/pr-7");
        std::fs::create_dir_all(&pr).unwrap();
        std::fs::write(pr.join("stray.json"), "{}").unwrap();

        let report = audit_root(root.path(), false);
        assert_eq!(
            report.unaccounted,
            vec![UnaccountedFile {
                scope: pr,
                file: PathBuf::from("stray.json"),
            }]
        );
    }

    #[test]
    fn an_unreadable_audit_dir_is_reported() {
        let _serial = audit_test_lock();
        let root = tempfile::tempdir().unwrap();
        std::fs::write(root.path().join("repos"), "not a directory").unwrap();
        let report = audit_root(root.path(), false);
        assert!(report.is_empty());
        assert_eq!(report.errors.len(), 1, "{:?}", report.errors);
    }

    #[test]
    fn an_accounted_file_is_not_reported() {
        let _serial = audit_test_lock();
        let root = tempfile::tempdir().unwrap();
        let bucket = root.path().join("repos/acme/branches/main/view-buckets/b1");
        std::fs::create_dir_all(&bucket).unwrap();
        std::fs::write(bucket.join(TestPayload::FILE), "{}").unwrap();
        std::fs::write(bucket.join("review.tmp"), "{}").unwrap();
        let repo = root.path().join("repos/acme");
        std::fs::write(repo.join("risk-rules.json"), "{}").unwrap();

        assert!(audit_root(root.path(), false).is_empty());
    }

    #[test]
    fn app_scope_is_walked_only_when_included() {
        let _serial = audit_test_lock();
        let root = tempfile::tempdir().unwrap();
        let app = root.path().join("app");
        std::fs::create_dir_all(&app).unwrap();
        std::fs::write(app.join("unknown.json"), "{}").unwrap();

        assert!(audit_root(root.path(), false).is_empty());
        let with_app = audit_root(root.path(), true);
        assert_eq!(with_app.unaccounted.len(), 1);
        assert_eq!(with_app.unaccounted[0].scope, app);
    }
}
