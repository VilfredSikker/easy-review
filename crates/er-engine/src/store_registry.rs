pub use er_store::layout::{app_key, app_modified, app_path, read_found, store};
use er_store::{Registry, StoreError};

pub fn register_engine_kinds(registry: &mut Registry) -> Result<(), StoreError> {
    crate::ai::annotation_store::register(registry)?;
    crate::ai::checklist_store::register(registry)?;
    register_ai_kinds(registry)?;
    crate::session_store::register(registry)?;
    registry.register::<crate::projects_pins::ProjectsFile>()?;
    crate::release_update::register(registry)?;
    crate::tabs_record::register(registry)?;
    crate::pr_open_cache::register(registry)?;
    Ok(())
}

fn register_ai_kinds(registry: &mut Registry) -> Result<(), StoreError> {
    registry.register::<crate::ai::ErReview>()?;
    registry.register::<crate::ai::ExpertReview>()?;
    registry.register::<crate::ai::ProfessorReview>()?;
    registry.register::<crate::ai::TriageReview>()?;
    registry.register::<crate::ai::ArbiterReview>()?;
    registry.register::<crate::ai::ErTour>()?;
    registry.register::<crate::ai::ErDiagram>()?;
    registry.register::<crate::ai::ValidationReview>()?;
    registry.register::<crate::ai::ScopedReview>()?;
    registry.register::<crate::ai::ScopedProfessorReview>()?;
    registry.register::<crate::ai::ScopedExpertReview>()?;
    registry.register::<crate::ai::WorkflowRecord>()?;
    registry.register::<crate::ai::PanelRun>()?;
    registry.register::<crate::ai::accepted_findings::AcceptedFindings>()?;
    registry.register::<crate::config::RiskRulesArtifact>()?;
    registry.register_text("summary", "summary.md")?;
    Ok(())
}

#[cfg(test)]
pub(crate) fn registry() -> Registry {
    let mut registry = Registry::new();
    register_engine_kinds(&mut registry).unwrap();
    registry
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_production_kind_is_written_with_its_kind_and_payload() {
        let dir = tempfile::tempdir().unwrap();
        macro_rules! check {
            ($ty:ty, $slot:expr, $payload:expr) => {{
                let value: $ty = serde_json::from_value($payload).unwrap();
                crate::test_support::write_sidecar_slot(dir.path(), $slot, &value);
                let key = er_store::ArtifactKey::<$ty>::new(
                    er_store::Scope::dir(dir.path()).unwrap(),
                    $slot,
                )
                .unwrap();
                let raw: serde_json::Value = serde_json::from_slice(
                    &std::fs::read(er_store::ArtifactStore::new(dir.path()).path(&key)).unwrap(),
                )
                .unwrap();
                assert_eq!(raw["kind"], <$ty as er_store::Artifact>::KIND);
                assert_eq!(
                    raw["version"].as_u64(),
                    Some(u64::from(<$ty as er_store::Artifact>::VERSION))
                );
                assert_eq!(raw["payload"], serde_json::to_value(&value).unwrap());
            }};
        }
        check!(
            crate::ai::ErReview,
            (),
            serde_json::json!({"version": 1, "diff_hash": "h", "files": {}})
        );
        check!(
            crate::ai::ExpertReview,
            er_store::ExpertId::new("security").unwrap(),
            serde_json::json!({"version": 1, "expert_id": "security", "diff_hash": "h"})
        );
        check!(
            crate::ai::ProfessorReview,
            (),
            serde_json::json!({"version": 1, "diff_hash": "h"})
        );
        check!(
            crate::ai::TriageReview,
            (),
            serde_json::json!({"version": 1, "diff_hash": "h"})
        );
        check!(
            crate::ai::ErTour,
            (),
            serde_json::json!({"version": 1, "diff_hash": "h"})
        );
        check!(
            crate::ai::ErQuestions,
            (),
            serde_json::json!({"version": 1, "diff_hash": "h"})
        );
        check!(
            crate::ai::ErNotes,
            (),
            serde_json::json!({"version": 1, "diff_hash": "h"})
        );
        check!(
            crate::ai::ErGithubComments,
            (),
            serde_json::json!({"version": 1, "diff_hash": "h"})
        );
        check!(
            crate::ai::ArbiterReview,
            (),
            serde_json::json!({"version": 1, "diff_hash": "h"})
        );
        check!(
            crate::ai::ErOrder,
            (),
            serde_json::json!({"version": 1, "diff_hash": "h"})
        );
        check!(
            crate::ai::ErChecklist,
            (),
            serde_json::json!({"version": 1, "diff_hash": "h"})
        );
        check!(
            crate::ai::ValidationReview,
            (),
            serde_json::json!({"version": 1, "diff_hash": "h"})
        );
        check!(
            crate::ai::ScopedReview,
            (),
            serde_json::json!({"version": 1})
        );
        check!(
            crate::ai::ScopedProfessorReview,
            (),
            serde_json::json!({"version": 1})
        );
        check!(
            crate::ai::ScopedExpertReview,
            er_store::ExpertId::new("security").unwrap(),
            serde_json::json!({"version": 1, "expert_id": "security"})
        );
        check!(
            crate::ai::accepted_findings::AcceptedFindings,
            (),
            serde_json::json!({"version": 1, "findings": []})
        );
    }

    #[test]
    fn registering_a_kind_twice_fails() {
        let mut registry = registry();
        assert!(register_engine_kinds(&mut registry).is_err());
        assert!(crate::ai::annotation_store::register(&mut registry).is_err());
        assert!(crate::ai::checklist_store::register(&mut registry).is_err());
        assert!(register_ai_kinds(&mut registry).is_err());
        assert!(crate::session_store::register(&mut registry).is_err());
    }
}
