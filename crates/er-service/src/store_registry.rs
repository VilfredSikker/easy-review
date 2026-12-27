pub use er_store::audit::{AuditReport, UnaccountedFile};
pub use er_store::Registry;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrontEnd {
    Tui,
    Desktop,
    Mcp,
}

impl FrontEnd {
    fn audits_app_scope(self) -> bool {
        self == Self::Desktop
    }
}

pub fn registry() -> Registry {
    let mut registry = Registry::new();
    #[expect(
        clippy::expect_used,
        reason = "every kind is statically registered once; a duplicate fails the register test"
    )]
    {
        er_store::kinds::register(&mut registry).expect("the shared kinds register once");
        register_app_kinds(&mut registry).expect("the app kinds register once");
    }
    registry
}

pub fn register_app_kinds(registry: &mut Registry) -> Result<(), er_store::StoreError> {
    registry.register::<er_core::dispositions::FindingDispositions>()?;
    registry.register::<er_core::review_rounds::ReviewRounds>()?;
    registry.register::<er_core::projects_pins::ProjectsFile>()?;
    registry.register::<er_core::release_update::CheckCache>()?;
    registry.register::<er_core::tabs_record::TabsFile>()?;
    registry.register::<er_core::pr_open_cache::PersistedPrOpenFile>()?;
    Ok(())
}

#[cfg(test)]
static AUDIT_CALLS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

pub fn audit(front_end: FrontEnd, registry: &Registry) -> AuditReport {
    #[cfg(test)]
    AUDIT_CALLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    er_store::audit::audit(front_end.audits_app_scope(), registry)
}

pub fn startup_audit(front_end: FrontEnd, registry: &Registry) -> AuditReport {
    let report = audit(front_end, registry);
    for error in &report.errors {
        log::warn!("artifact audit: {error}");
    }
    for finding in &report.unaccounted {
        log::warn!(
            "artifact audit: {} has no registered kind",
            finding.scope.join(&finding.file).display()
        );
    }
    if !report.is_empty() {
        log::warn!(
            "artifact audit: {} file(s) outside the registry",
            report.unaccounted.len()
        );
    }
    report
}

pub fn expected_kinds() -> &'static [(&'static str, &'static str)] {
    &[
        ("questions.json", "questions"),
        ("notes.json", "notes"),
        ("browser-annotations.json", "browser_annotations"),
        ("github-comments.json", "github-comments"),
        ("session.json", "session"),
        ("reviewed.json", "reviewed"),
        ("order.json", "order"),
        ("checklist.json", "checklist"),
        ("review.json", "review"),
        ("experts/security.json", "expert"),
        ("professor.json", "professor"),
        ("triage.json", "triage"),
        ("arbiter.json", "arbiter"),
        ("tour.json", "tour"),
        ("diagrams/flows.json", "diagram"),
        ("validation.json", "validation"),
        ("scoped/general.json", "scoped-general"),
        ("scoped/professor.json", "scoped-professor"),
        ("scoped/experts/security.json", "scoped-expert"),
        ("workflow.json", "workflow"),
        ("panel-run.json", "panel-run"),
        ("risk-rules.json", "risk-rules"),
        ("knowledge.json", "knowledge"),
        ("activity.json", "activity"),
        ("arch-map.json", "arch-map"),
        ("accepted-findings.json", "accepted-findings"),
        ("accepted-validation.json", "accepted-validation"),
        ("finding-dispositions.json", "finding-dispositions"),
        ("review-rounds.json", "review-rounds"),
        ("summary.md", "summary"),
        ("projects.json", "projects"),
        ("update-check.json", "update-check"),
        ("tabs.json", "tabs"),
        ("pr-open-cache.json", "pr-open-cache"),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn the_shared_registry_has_the_moved_kinds() {
        let registry = registry();
        for (file, kind) in [
            ("tabs.json", "tabs"),
            ("pr-open-cache.json", "pr-open-cache"),
        ] {
            assert!(expected_kinds().contains(&(file, kind)), "{file}");
            assert_eq!(registry.kind_for(Path::new(file)), Some(kind), "{file}");
        }
    }

    #[test]
    fn the_registry_registers_every_kind() {
        let registry = registry();
        for &(file, kind) in expected_kinds() {
            assert_eq!(registry.kind_for(Path::new(file)), Some(kind), "{file}");
        }
    }

    #[test]
    fn registry_accepts_the_validation_and_scoped_kinds() {
        let registry = registry();
        for (file, kind) in [
            ("validation.json", "validation"),
            ("scoped/general.json", "scoped-general"),
            ("scoped/professor.json", "scoped-professor"),
            ("scoped/experts/security.json", "scoped-expert"),
        ] {
            assert_eq!(registry.kind_for(Path::new(file)), Some(kind), "{file}");
        }
    }

    fn audit_test_lock() -> std::sync::MutexGuard<'static, ()> {
        static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
        LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn audit_root(root: &Path, front_end: FrontEnd) -> AuditReport {
        er_store::root::with_test_storage_root(root, || audit(front_end, &registry()))
    }

    #[test]
    fn registering_the_app_kinds_twice_fails() {
        let mut registry = registry();
        assert!(register_app_kinds(&mut registry).is_err());
        assert!(er_store::kinds::register(&mut registry).is_err());
    }

    #[test]
    fn a_fresh_root_has_nothing_unaccounted() {
        let _serial = audit_test_lock();
        let root = tempfile::tempdir().unwrap();
        for front_end in [FrontEnd::Tui, FrontEnd::Desktop, FrontEnd::Mcp] {
            let report = audit_root(root.path(), front_end);
            assert!(
                report.is_empty(),
                "{front_end:?} reported {:?}",
                report.unaccounted
            );
            assert!(report.errors.is_empty(), "{:?}", report.errors);
        }
    }

    #[test]
    fn an_accounted_file_is_not_reported() {
        let _serial = audit_test_lock();
        let root = tempfile::tempdir().unwrap();
        let bucket = root.path().join("repos/acme/branches/main/view-buckets/b1");
        std::fs::create_dir_all(&bucket).unwrap();
        std::fs::write(bucket.join("review.json"), "{}").unwrap();
        let repo = root.path().join("repos/acme");
        std::fs::write(repo.join("risk-rules.json"), "{}").unwrap();

        assert!(audit_root(root.path(), FrontEnd::Tui).is_empty());
    }

    #[test]
    fn the_mcp_and_tui_audits_skip_app_scope() {
        let _serial = audit_test_lock();
        let root = tempfile::tempdir().unwrap();
        let app = root.path().join("app");
        std::fs::create_dir_all(&app).unwrap();
        std::fs::write(app.join("unknown.json"), "{}").unwrap();

        for front_end in [FrontEnd::Tui, FrontEnd::Mcp] {
            assert!(
                audit_root(root.path(), front_end).is_empty(),
                "{front_end:?} must not audit app scope"
            );
        }
        let desktop = audit_root(root.path(), FrontEnd::Desktop);
        assert_eq!(desktop.unaccounted.len(), 1);
        assert_eq!(desktop.unaccounted[0].scope, app);
    }

    #[test]
    fn a_debug_startup_runs_the_audit() {
        let _serial = audit_test_lock();
        let root = tempfile::tempdir().unwrap();
        let before = AUDIT_CALLS.load(std::sync::atomic::Ordering::Relaxed);
        let report = er_store::root::with_test_storage_root(root.path(), || {
            startup_audit(FrontEnd::Tui, &registry())
        });
        assert!(report.is_empty());
        assert_eq!(
            AUDIT_CALLS.load(std::sync::atomic::Ordering::Relaxed),
            before + 1
        );
    }
}
